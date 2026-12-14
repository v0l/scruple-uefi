#![no_std]
#![no_main]

extern crate alloc;

mod clock;
mod conf;
mod link;
mod miner;
mod miner_math;
mod net;
mod pool;
mod tls;
mod worker;
mod ws;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use smoltcp::iface::{Config, Interface, SocketSet};
use smoltcp::socket::{dhcpv4, dns, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{DnsQueryType, EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address};
use uefi::fs::FileSystem;
use uefi::prelude::*;
use uefi::proto::pi::mp::MpServices;
use uefi::{boot, cstr16, println};

use pool::ServerMsg;

const SLICE_HASHES: u64 = 1;

fn load_config() -> conf::Config {
    let fs = match boot::get_image_file_system(boot::image_handle()) {
        Ok(fs) => fs,
        Err(e) => {
            println!("config: no boot filesystem ({e:?}), using defaults");
            return conf::Config::default();
        }
    };
    let mut fs = FileSystem::new(fs);
    let text = match fs.read_to_string(uefi::fs::Path::new(cstr16!("\\scruple.conf"))) {
        Ok(t) => t,
        Err(_) => {
            println!("config: no scruple.conf on boot volume, using defaults");
            return conf::Config::default();
        }
    };
    match conf::parse(&text) {
        Ok(c) => {
            println!("config: loaded scruple.conf");
            c
        }
        Err(e) => {
            println!("config: {e}; using defaults");
            conf::Config::default()
        }
    }
}

fn tsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

fn unix_time() -> u64 {
    match uefi::runtime::get_time() {
        Ok(t) => clock::unix_seconds(t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second(), t.time_zone()),
        Err(_) => 0,
    }
}

fn load_extra_roots() -> Vec<Vec<u8>> {
    let Ok(fs) = boot::get_image_file_system(boot::image_handle()) else {
        return Vec::new();
    };
    let mut fs = FileSystem::new(fs);
    match fs.read(uefi::fs::Path::new(cstr16!("\\pool-ca.der"))) {
        Ok(der) => {
            println!("tls: trusting extra root from pool-ca.der");
            alloc::vec![der]
        }
        Err(_) => Vec::new(),
    }
}

fn calibrate_tsc_hz() -> u64 {
    let a = tsc();
    boot::stall(Duration::from_millis(50));
    (tsc() - a) * 20
}

fn start_aps(want: usize) -> usize {
    let handle = match boot::get_handle_for_protocol::<MpServices>() {
        Ok(h) => h,
        Err(_) => {
            println!("cpu: no MP services, mining on the boot processor only");
            return 1;
        }
    };
    let mp = match boot::open_protocol_exclusive::<MpServices>(handle) {
        Ok(m) => m,
        Err(_) => return 1,
    };
    let count = match mp.get_number_of_processors() {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let total = if want == 0 { count.enabled } else { want.min(count.enabled) }.max(1);
    println!("cpu: {} logical processors, enabled {}, using {}", count.total, count.enabled, total);
    worker::set_total(total);
    if total > 1 {
        let event = unsafe { boot::create_event(boot::EventType::empty(), boot::Tpl::APPLICATION, None, None) };
        match event {
            Ok(ev) => {
                let r = mp.startup_all_aps(false, worker::ap_main, core::ptr::null_mut(), Some(ev), None);
                if let Err(e) = r {
                    println!("cpu: starting application processors failed: {e:?}");
                }
            }
            Err(e) => println!("cpu: no event for AP startup: {e:?}"),
        }
        let deadline = tsc() + 2_000_000_000;
        while worker::alive_workers() + 1 < total && tsc() < deadline {
            core::hint::spin_loop();
        }
        println!("cpu: {} application processors running", worker::alive_workers());
    }
    total
}

#[derive(PartialEq)]
enum Phase {
    Dhcp,
    Resolving,
    Connecting,
    TlsHandshake,
    Upgrading,
    Hello,
    Mining,
}

fn mask() -> [u8; 4] {
    (tsc() as u32).to_le_bytes()
}

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    println!("scruple-os: UEFI app, no kernel, no bootloader");
    let _ = boot::set_watchdog_timer(0, 0x10000, None);

    let cfg = load_config();
    println!("pool {}:{} path {} worker {}", cfg.pool_host, cfg.pool_port, cfg.ws_path, cfg.worker);

    let tsc_hz = calibrate_tsc_hz();
    println!("tsc {} MHz", tsc_hz / 1_000_000);
    let boot_tsc = tsc();
    let now = || Instant::from_micros((((tsc() - boot_tsc) as u128 * 1_000_000) / tsc_hz as u128) as i64);

    let mut dev = match net::SnpDevice::open() {
        Ok(d) => d,
        Err(e) => {
            println!("no usable network interface: {e:?}");
            println!("the firmware exposes no UEFI network driver for this card; see the nic lines above");
            println!("halting so this stays on screen, power off to leave");
            loop {
                boot::stall(Duration::from_secs(60));
            }
            #[allow(unreachable_code)]
            return Status::NOT_FOUND;
        }
    };
    let mac = dev.mac();
    println!(
        "nic {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} media_present={}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], dev.media_present()
    );

    let workers = start_aps(cfg.threads);
    let mut engine = miner::Engine::new(workers, cfg.full_mem);
    let mut bsp = worker::WorkerState::new(0);

    let mut net_cfg = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    net_cfg.random_seed = tsc();
    let mut iface = Interface::new(net_cfg, &mut dev, now());

    let mut sockets = SocketSet::new(vec![]);
    let dhcp_handle = sockets.add(dhcpv4::Socket::new());
    let dns_handle = sockets.add(dns::Socket::new(&[], vec![]));
    let tcp_handle = sockets.add(tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0u8; 16 * 1024]),
        tcp::SocketBuffer::new(vec![0u8; 16 * 1024]),
    ));

    let mut phase = Phase::Dhcp;
    let mut link = link::Link::plain();
    let tls_config = if cfg.tls {
        match tls::client_config(unix_time, &load_extra_roots()) {
            Ok(c) => Some(c),
            Err(e) => {
                println!("tls: config error {e}");
                return Status::ABORTED;
            }
        }
    } else {
        None
    };
    let mut rx: Vec<u8> = Vec::new();
    let mut expected_accept = String::new();
    let mut dns_query = None;
    let mut req_id = 1u64;
    let mut accepted = 0u64;
    let mut rejected = 0u64;
    let mut last_report = now();
    let mut hps = 0u64;
    let mut rate_t0 = tsc();
    let mut rate_h0 = 0u64;
    let host_header = alloc::format!("{}:{}", cfg.pool_host, cfg.pool_port);

    loop {
        let t = now();
        iface.poll(t, &mut dev, &mut sockets);

        let mut connect_to: Option<Ipv4Address> = None;

        if let Some(ev) = sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).poll() {
            match ev {
                dhcpv4::Event::Configured(lease) => {
                    println!("dhcp: {} router {:?} dns {:?}", lease.address, lease.router, lease.dns_servers);
                    iface.update_ip_addrs(|a| {
                        a.clear();
                        let _ = a.push(IpCidr::Ipv4(lease.address));
                    });
                    if let Some(r) = lease.router {
                        let _ = iface.routes_mut().add_default_ipv4_route(r);
                    }
                    let servers: Vec<IpAddress> = lease.dns_servers.iter().map(|s| IpAddress::Ipv4(*s)).collect();
                    sockets.get_mut::<dns::Socket>(dns_handle).update_servers(&servers);
                    if phase == Phase::Dhcp {
                        match cfg.pool_host.parse::<Ipv4Address>() {
                            Ok(ip) => connect_to = Some(ip),
                            Err(_) => {
                                let q = sockets
                                    .get_mut::<dns::Socket>(dns_handle)
                                    .start_query(iface.context(), &cfg.pool_host, DnsQueryType::A);
                                match q {
                                    Ok(h) => {
                                        println!("dns: resolving {}", cfg.pool_host);
                                        dns_query = Some(h);
                                        phase = Phase::Resolving;
                                    }
                                    Err(e) => println!("dns query error: {e:?}"),
                                }
                            }
                        }
                    }
                }
                dhcpv4::Event::Deconfigured => println!("dhcp: lost lease"),
            }
        }

        if phase == Phase::Resolving {
            if let Some(h) = dns_query {
                match sockets.get_mut::<dns::Socket>(dns_handle).get_query_result(h) {
                    Ok(addrs) => {
                        if let Some(IpAddress::Ipv4(ip)) = addrs.iter().find(|a| matches!(a, IpAddress::Ipv4(_))) {
                            println!("dns: {} is {}", cfg.pool_host, ip);
                            connect_to = Some(*ip);
                        }
                    }
                    Err(dns::GetQueryResultError::Pending) => {}
                    Err(e) => {
                        println!("dns failed: {e:?}");
                        return Status::NOT_FOUND;
                    }
                }
            }
        }

        if let Some(ip) = connect_to {
            let s = sockets.get_mut::<tcp::Socket>(tcp_handle);
            let local_port = 49152 + (tsc() % 10000) as u16;
            match s.connect(iface.context(), (IpAddress::Ipv4(ip), cfg.pool_port), local_port) {
                Ok(()) => {
                    println!("tcp: connecting to {ip}:{}", cfg.pool_port);
                    phase = Phase::Connecting;
                }
                Err(e) => println!("tcp connect error: {e:?}"),
            }
        }

        let s = sockets.get_mut::<tcp::Socket>(tcp_handle);

        if phase == Phase::Connecting && s.may_send() {
            if cfg.tls {
                match tls::TlsStream::new(tls_config.clone().unwrap(), cfg.sni.as_deref().unwrap_or(&cfg.pool_host)) {
                    Ok(t) => link = link::Link::tls(t),
                    Err(e) => {
                        println!("tls: {e}");
                        return Status::ABORTED;
                    }
                }
                println!("tls: handshake started with {}", cfg.sni.as_deref().unwrap_or(&cfg.pool_host));
            }
            phase = Phase::TlsHandshake;
        }

        link.pump(s, &mut rx);

        if let Some(e) = link.error() {
            println!("tls: {e}");
            engine.stop();
            return Status::ABORTED;
        }

        if phase == Phase::TlsHandshake && link.ready() {
            if cfg.tls {
                println!("tls: established");
            }
            let mut seed = [0u8; 16];
            seed[..8].copy_from_slice(&tsc().to_le_bytes());
            seed[8..].copy_from_slice(&(tsc() ^ 0x5bd1e995).to_le_bytes());
            let (req, accept) = ws::handshake_request(&host_header, &cfg.ws_path, seed);
            expected_accept = accept;
            link.send(&req);
            phase = Phase::Upgrading;
        }

        if !s.is_open() && phase != Phase::Dhcp && phase != Phase::Resolving {
            println!("pool connection lost");
            engine.stop();
            return Status::ABORTED;
        }

        if phase == Phase::Upgrading {
            match ws::handshake_response_len(&rx, &expected_accept) {
                Some(Ok(n)) => {
                    rx.drain(..n);
                    println!("ws: upgraded");
                    phase = Phase::Hello;
                }
                Some(Err(())) => {
                    println!("ws: handshake rejected");
                    return Status::ABORTED;
                }
                None => {}
            }
        }

        if phase == Phase::Hello {
            let f = ws::encode_client_frame(0x1, pool::hello(&cfg.address, &cfg.worker, 0).as_bytes(), mask());
            link.send(&f);
            phase = Phase::Mining;
        }

        while let Some(frame) = ws::decode_server_frame(&mut rx) {
            match frame {
                ws::Frame::Text(text) => match pool::parse(&text) {
                    Ok(ServerMsg::Welcome { pool_name, network }) => println!("pool: {pool_name} ({network})"),
                    Ok(ServerMsg::Job { job, height, clean }) => {
                        println!("job {} h={height} clean={clean} nonces {}..={}", job.job_id, job.nonce_start, job.nonce_end);
                        engine.start_job(&job, |m| println!("{m}"));
                        rate_t0 = tsc();
                        rate_h0 = engine.hashes();
                    }
                    Ok(ServerMsg::SetDifficulty(d)) => println!("pool set share difficulty {d}"),
                    Ok(ServerMsg::Pong) => {}
                    Ok(ServerMsg::ShareAck { accepted: ok, block_found, reason }) => {
                        if ok {
                            accepted += 1;
                        } else {
                            rejected += 1;
                        }
                        println!("share ack accepted={ok} block={block_found} reason={reason:?} total_ok={accepted}");
                    }
                    Ok(ServerMsg::Error(e)) => println!("pool error {e}"),
                    Ok(ServerMsg::Ignored) => {}
                    Err(e) => println!("bad frame: {e}"),
                },
                ws::Frame::Ping(p) => {
                    link.send(&ws::encode_client_frame(0xA, &p, mask()));
                }
                ws::Frame::Close => {
                    println!("pool closed connection");
                    engine.stop();
                    return Status::ABORTED;
                }
                ws::Frame::Other => {}
            }
        }

        if phase == Phase::Mining {
            engine.bsp_slice(&mut bsp, SLICE_HASHES);
            while let Some(hit) = engine.poll_hit() {
                println!("share found nonce={} hash={}", hit.nonce, miner::hex_encode(&hit.hash[..8]));
                let msg = pool::submit(req_id, engine.current_job_id(), &hit, hps);
                req_id += 1;
                link.send(&ws::encode_client_frame(0x1, msg.as_bytes(), mask()));
            }
            if (t - last_report).total_millis() >= 5_000 {
                last_report = t;
                let el = tsc() - rate_t0;
                let h = engine.hashes();
                if el > 0 {
                    hps = (h - rate_h0) * tsc_hz / el;
                    rate_t0 = tsc();
                    rate_h0 = h;
                }
                link.send(&ws::encode_client_frame(0x1, pool::ping(0, hps).as_bytes(), mask()));
                println!("hashrate {hps} H/s on {} cores total {h} mode {}", engine.workers(), if engine.is_full_mem() { "full" } else { "light" });
            }
        }

        if cfg.stop_after > 0 && accepted >= cfg.stop_after {
            let total = engine.hashes();
            println!("SELFTEST OK: accepted={accepted} rejected={rejected} hashes={total} cores={}", engine.workers());
            engine.stop();
            link.send(&ws::encode_client_frame(0x8, &1000u16.to_be_bytes(), mask()));
            link.close();
            for _ in 0..50 {
                let s = sockets.get_mut::<tcp::Socket>(tcp_handle);
                link.pump(s, &mut rx);
                iface.poll(now(), &mut dev, &mut sockets);
                if link.flushed() {
                    break;
                }
            }
            sockets.get_mut::<tcp::Socket>(tcp_handle).close();
            iface.poll(now(), &mut dev, &mut sockets);
            boot::stall(Duration::from_secs(1));
            return Status::SUCCESS;
        }
    }
}
