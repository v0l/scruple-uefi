#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod stats;
mod portio;
mod superio;
mod superio_io;
mod sysinfo;
mod clock;
mod autothreads;
mod app;
mod bootlog;
mod conf;
mod cpureport;
mod dash;
mod dash_run;
mod dash_text;
mod fan;
mod glass_setup;
mod guard;
mod import;
mod jit;
mod logvol;
mod link;
mod miner;
mod miner_math;
mod net;
mod netreport;
mod pool;
mod pxeconf;
mod redraw;
mod retry;
mod acpi;
mod acpitab;
mod debugnet;
mod debugsrv;
mod machine;
mod safe;
mod sensors;
mod setup;
mod sntp;
mod store;
mod thermal;
mod tls;
mod turbo;
mod worker;
mod volumes;
mod ws;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use smoltcp::iface::{Config, Interface, SocketSet};
use smoltcp::socket::{dhcpv4, dns, tcp, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{DnsQueryType, EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address};
use uefi::fs::FileSystem;
use uefi::prelude::*;
use uefi::proto::pi::mp::MpServices;
use uefi::{boot, cstr16};

use pool::ServerMsg;

const SLICE_HASHES: u64 = 1;

fn load_file_config() -> (conf::Config, String) {
    let candidates = volumes::conf_candidates();
    let scan = import::pick(&candidates);
    match scan.found {
        Some(f) => {
            say!("config: loaded scruple.conf from {}", f.label);
            (f.config, String::new())
        }
        None => {
            let why = if candidates.is_empty() { String::new() } else { import::failure_text(&scan.problems) };
            say!("config: no usable scruple.conf, using defaults");
            (conf::Config::default(), why)
        }
    }
}

fn load_config() -> (conf::Config, conf::Config, String) {
    let (file, notice) = load_file_config();
    let cfg = match store::load_text() {
        Some(text) => match conf::parse_over(file.clone(), &text) {
            Ok(saved) => {
                say!("config: using settings saved in NVRAM, keys it does not hold come from scruple.conf");
                saved
            }
            Err(e) => {
                say!("config: saved settings are invalid ({e}), using scruple.conf");
                file.clone()
            }
        },
        None => file.clone(),
    };
    (cfg, file, notice)
}

fn tsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

static CLOCK_OFFSET_MS: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);

fn rtc_unix_time() -> u64 {
    match uefi::runtime::get_time() {
        Ok(t) => clock::unix_seconds(t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second(), t.time_zone()),
        Err(_) => 0,
    }
}

fn unix_time() -> u64 {
    sntp::apply_offset(rtc_unix_time(), CLOCK_OFFSET_MS.load(core::sync::atomic::Ordering::Relaxed))
}

fn load_extra_roots() -> Vec<Vec<u8>> {
    let Ok(fs) = boot::get_image_file_system(boot::image_handle()) else {
        return Vec::new();
    };
    let mut fs = FileSystem::new(fs);
    match fs.read(uefi::fs::Path::new(cstr16!("\\pool-ca.der"))) {
        Ok(der) => {
            say!("tls: trusting extra root from pool-ca.der");
            alloc::vec![der]
        }
        Err(_) => Vec::new(),
    }
}

fn stage<R>(step: &str, f: impl FnOnce() -> R) -> R {
    let _ = stats::with(|s| s.status = alloc::format!("{step}..."));
    say!("step: {step}");
    let _ = dash_run::pump(true);
    guard::risky(step, f)
}

fn calibrate_tsc_hz() -> u64 {
    let a = tsc();
    boot::stall(Duration::from_millis(50));
    (tsc() - a) * 20
}

fn announce_turbo(cfg: &conf::Config, disabled: &str) {
    if safe::has(disabled, safe::TURBO) {
        say!("turbo: skipped, an earlier boot died while asking for it. Delete saved settings to try again");
        return;
    }
    let outcome = guard::risky(safe::STEP_TURBO, || {
        let plan = sensors::plan_turbo(cfg.turbo);
        if let Ok(ask) = &plan {
            sensors::set_turbo_ratio(ask.ratio);
            sensors::apply_turbo_here();
        }
        plan
    });
    match outcome {
        Ok(ask) => say!("turbo: {}", turbo::ask_text(&ask)),
        Err(skip) => say!("turbo: {}", turbo::skip_text(&skip)),
    }
}

fn start_aps(want: usize) -> usize {
    let handle = match boot::get_handle_for_protocol::<MpServices>() {
        Ok(h) => h,
        Err(_) => {
            say!("cpu: no MP services, mining on the boot processor only");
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
    say!("cpu: {} logical processors, enabled {}, using {}", count.total, count.enabled, total);
    worker::set_total(total);
    if total > 1 {
        let event = unsafe { boot::create_event(boot::EventType::empty(), boot::Tpl::APPLICATION, None, None) };
        match event {
            Ok(ev) => {
                let r = mp.startup_all_aps(false, worker::ap_main, core::ptr::null_mut(), Some(ev), None);
                if let Err(e) = r {
                    say!("cpu: starting application processors failed: {e:?}");
                }
            }
            Err(e) => say!("cpu: no event for AP startup: {e:?}"),
        }
        let deadline = tsc() + 2_000_000_000;
        while worker::alive_workers() + 1 < total && tsc() < deadline {
            core::hint::spin_loop();
        }
        say!("cpu: {} application processors running", worker::alive_workers());
    }
    total
}

#[derive(PartialEq)]
enum Phase {
    Idle,
    Resolving,
    Connecting,
    TlsHandshake,
    Upgrading,
    Hello,
    Mining,
}

const HANDSHAKE_TIMEOUT_MS: u64 = 30_000;
const NTP_TRY_MS: u64 = 2_000;
const NTP_MAX_TRIES: u32 = 2;
const NTP_TOTAL_MS: u64 = 20_000;

enum NtpStage {
    Waiting,
    Next,
    Resolving(smoltcp::socket::dns::QueryHandle),
    Send(Ipv4Address),
    Waiting2 { ip: Ipv4Address, nonce: u64, sent_at: Instant, local_ms: u64 },
    Done,
}
const SILENCE_TIMEOUT_MS: u64 = 45_000;
const STABLE_SESSION_MS: u64 = 30_000;

fn mask() -> [u8; 4] {
    (tsc() as u32).to_le_bytes()
}

enum Outcome {
    Restart(conf::Config),
    Done(Status),
}

fn publish_config(cfg: &conf::Config, status: &str) {
    say!("pool {}:{} path {} worker {}", cfg.pool_host, cfg.pool_port, cfg.ws_path, cfg.worker);
    let _ = stats::with(|s| {
        s.pool = alloc::format!("{}://{}:{}", if cfg.tls { "wss" } else { "ws" }, cfg.pool_host, cfg.pool_port);
        s.worker = cfg.worker.clone();
        s.address = cfg.address.clone();
        s.full_mem = cfg.full_mem;
        s.status = String::from(status);
    });
}

fn wait_for_settings(cfg: &mut conf::Config) {
    loop {
        guard::feed();
        dash_run::open_settings();
        if let Some(next) = dash_run::restart_with(dash_run::pump(false)) {
            if !next.address.is_empty() {
                *cfg = next;
                return;
            }
        }
        boot::stall(Duration::from_millis(15));
    }
}

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    say!("scruple-uefi: UEFI app, no kernel, no bootloader");
    let (loaded, _file_cfg, notice) = load_config();
    let log = bootlog::start(loaded.log_part.as_deref());
    for (i, id) in log.ids.iter().enumerate() {
        say!("volume {i}: id {}", id.as_deref().unwrap_or("none"));
    }
    match (log.chosen, &loaded.log_part) {
        (Some(i), _) => say!("bootlog: writing scruple-boot.log on volume {i}"),
        (None, Some(id)) => say!("bootlog: no volume has id {id} or it is not writable, no log file"),
        (None, None) => say!("bootlog: log_part is not set, no log file"),
    }
    if let Some(step) = &loaded.crash_at {
        guard::set_crash_at(step);
    }
    let previous = guard::start(loaded.watchdog_secs);
    let disabled = guard::remember_crash(previous.as_deref());
    let mut cfg = loaded;
    let needs_setup = cfg.address.is_empty();
    if !disabled.is_empty() {
        say!("safe mode: using [{disabled}] workarounds because an earlier boot died there");
        if safe::has(&disabled, safe::DASHBOARD) {
            cfg.dashboard = false;
        }
        if safe::has(&disabled, safe::THERMAL) {
            say!("safe mode: the temperature sensor stays off");
        }
    }
    guard::breadcrumb("config loaded");
    if let Some(step) = safe::crashed_step(previous.as_deref()) {
        say!("last boot died during: {step}");
    }
    publish_config(&cfg, if needs_setup { "waiting for settings" } else { "starting" });
    if cfg.dashboard || needs_setup {
        guard::risky(safe::STEP_DISPLAY, || {
            dash_run::install(&cfg, safe::has(&disabled, safe::BLT), needs_setup, &notice);
        });
    }
    guard::breadcrumb("display done");
    if needs_setup {
        if !dash_run::is_open() {
            say!("config: no address set and no screen to ask for one");
            say!("put address=... in scruple.conf on the boot volume and reboot");
            loop {
                guard::feed();
                boot::stall(Duration::from_secs(1));
            }
        }
        wait_for_settings(&mut cfg);
    }

    let tsc_hz = stage(safe::STEP_CLOCK, calibrate_tsc_hz);
    say!("tsc {} MHz", tsc_hz / 1_000_000);
    sensors::set_tsc_hz(tsc_hz);
    let boot_tsc = tsc();

    let mut dev = loop {
        match stage(safe::STEP_NET, net::SnpDevice::open) {
            Ok(d) => break d,
            Err(e) => {
                let text = e.report.clone().unwrap_or_else(|| alloc::format!("No network interface could be started ({:?}).\n\nPress any key to scan again, or power off.", e.status));
                say!("no usable network interface: {:?}", e.status);
                if !dash_run::is_open() {
                    say!("{text}");
                    loop {
                        guard::feed();
                        boot::stall(Duration::from_secs(1));
                    }
                }
                dash_run::wait_failure(&text);
                say!("scanning for a network interface again");
            }
        }
    };
    let mac = dev.mac();
    guard::breadcrumb("network device opened");
    say!(
        "nic {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} media_present={}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], dev.media_present()
    );

    announce_turbo(&cfg, &disabled);
    let ap_total = if safe::has(&disabled, safe::CORES) {
        say!("safe mode: mining on the boot processor only");
        worker::set_total(1);
        1
    } else {
        stage(safe::STEP_CORES, || start_aps(0))
    };
    guard::breadcrumb("cores started");
    loop {
        match mine(&cfg, &guard::disabled_features(), &mut dev, mac, boot_tsc, tsc_hz, ap_total) {
            Outcome::Done(status) => return status,
            Outcome::Restart(next) => {
                let _ = stats::with(|s| s.reset_session());
                cfg = next;
                if cfg.address.is_empty() {
                    publish_config(&cfg, "waiting for settings");
                    wait_for_settings(&mut cfg);
                }
            }
        }
    }
}

fn probe_hash(jit: bool) -> Result<String, jit::JitFailure> {
    match randomx_uefi::jit_probe(jit::KNOWN_KEY, jit::KNOWN_INPUT, jit) {
        randomx_uefi::JitProbe::NoCache => Err(jit::JitFailure::NoExecutableMemory),
        randomx_uefi::JitProbe::NoVm => Err(jit::JitFailure::VmNotCreated),
        randomx_uefi::JitProbe::Hash(h) => Ok(h),
    }
}

fn run_engine_test() -> Result<(), jit::JitFailure> {
    say!("jit: testing the mining engine");
    let first = guard::risky(safe::STEP_JIT, || probe_hash(true))?;
    let Err(failure) = jit::judge(Some(first.clone())) else {
        return Ok(());
    };
    let flags = randomx_uefi::recommended_flags() | randomx_uefi::FLAG_JIT;
    let again: Vec<String> = (0..3).filter_map(|_| probe_hash(true).ok()).collect();
    let interpreter: Vec<String> = (0..3).filter_map(|_| probe_hash(false).ok()).collect();
    say!("jit: wrong hash {first}, repeats {again:?}, interpreter {interpreter:?}, flags {flags:#x}");
    Err(jit::with_repeats(failure, again, interpreter, flags))
}

fn engine_check(disabled: &str) {
    let mut failure = jit::failure_from_record(disabled);
    loop {
        if failure.is_none() {
            match run_engine_test() {
                Ok(()) => {
                    say!("jit: the mining engine works");
                    return;
                }
                Err(f) => failure = Some(f),
            }
        }
        let f = failure.take().unwrap();
        let text = jit::failure_text(&f);
        say!("jit: {f:?}");
        if !dash_run::is_open() {
            say!("{text}");
            loop {
                guard::feed();
                boot::stall(Duration::from_secs(1));
            }
        }
        dash_run::wait_failure(&text);
        guard::forget(safe::JIT);
    }
}

fn mine(
    cfg: &conf::Config,
    disabled: &str,
    dev: &mut net::SnpDevice,
    mac: [u8; 6],
    boot_tsc: u64,
    tsc_hz: u64,
    ap_total: usize,
) -> Outcome {
    let now = || Instant::from_micros((((tsc() - boot_tsc) as u128 * 1_000_000) / tsc_hz as u128) as i64);
    publish_config(cfg, "starting");
    let workers = if cfg.threads == 0 { ap_total } else { cfg.threads.min(ap_total) }.max(1);
    worker::set_active(workers);
    let _ = stats::with(|s| {
        s.cores = workers;
        s.active = workers;
        s.status = String::from("selftest");
    });
    let info = machine::read();
    say!("machine: {} | {} | {}", info.machine, info.cpu, info.memory);
    let _ = stats::with(|s| {
        s.machine = info.machine.clone();
        s.cpu = info.cpu.clone();
        s.memory = info.memory.clone();
    });
    let _ = dash_run::pump(true);
    say!("randomx: ran {} static constructors", randomx_uefi::run_static_constructors());
    engine_check(disabled);
    say!("step: creating engine");
    let mut engine = miner::Engine::new(workers, cfg.full_mem);
    say!("step: starting network");
    guard::breadcrumb("engine created");
    let sensor = if !safe::has(disabled, safe::THERMAL) {
        guard::risky(safe::STEP_SENSOR, || match sensors::Sensor::detect() {
            Ok(s) => {
                if cfg.thermal {
                    say!("thermal: {} reads {:?} mC, holding {} C by reducing threads slowly, stop at {} C", s.name(), s.read_millicelsius(), cfg.temp_max, cfg.temp_crit);
                } else {
                    say!("thermal: {} reads {:?} mC, shown only, every thread keeps running", s.name(), s.read_millicelsius());
                }
                Some(s)
            }
            Err(why) => {
                say!("thermal: no sensor ({why}), mining without a temperature reading");
                None
            }
        })
    } else {
        say!("thermal: skipped, an earlier boot died while reading the sensor. Delete saved settings to try again");
        None
    };
    let mut clock_meter = if safe::has(disabled, safe::METER) {
        say!("clock: skipped, an earlier boot died while reading it. Delete saved settings to try again");
        None
    } else {
        guard::risky(safe::STEP_METER, || sensors::ClockMeter::detect(tsc_hz))
    };
    say!("clock: {}", if clock_meter.is_some() { "the processor clock is read once a second" } else { "no clock counters on this processor" });
    let mut last_clock = now();
    let mut heat = thermal::Controller::new(workers, cfg.temp_max, cfg.temp_crit);
    if !cfg.thermal {
        heat = heat.monitor_only();
    }
    let fake_t0 = tsc();
    if cfg.fake_temp.is_some() {
        say!("thermal: SIMULATED temperature ramp for testing");
    }
    if safe::has(disabled, safe::SUPERIO) {
        say!("superio: skipped, an earlier boot died while probing it. Delete saved settings to try again");
    } else {
        let lines = guard::risky(safe::STEP_SUPERIO, superio_io::probe_lines);
        for l in lines {
            say!("superio: {l}");
        }
    }
    let fan_outcome;
    let mut hw_fans: Option<superio_io::HwFans> = None;
    let fan = match cfg.fan_ec {
        _ if cfg.fake_fan.is_some() => {
            say!("fan: SIMULATED speed for testing");
            fan_outcome = sysinfo::FanOutcome::Simulated;
            None
        }
        Some(_) if safe::has(disabled, safe::FAN) => {
            say!("fan: skipped, an earlier boot died while reading it. Delete saved settings to try again");
            fan_outcome = sysinfo::FanOutcome::SkippedAfterCrash;
            None
        }
        Some((low, high)) => {
            let (opened, outcome) = guard::risky(safe::STEP_FAN, || match fan::Fan::open(low, high) {
                Ok(f) => {
                    say!("fan: embedded controller registers {low:#x}:{high:#x} read {:?} rpm", f.read_rpm());
                    (Some(f), sysinfo::FanOutcome::Reading { low, high })
                }
                Err(why) => {
                    say!("fan: no reading, {}", sysinfo::fan_note(&why));
                    (None, why)
                }
            });
            fan_outcome = if opened.is_none() && !safe::has(disabled, safe::SUPERIO) {
                match guard::risky(safe::STEP_SUPERIO, superio_io::HwFans::open) {
                    Some((hw, chip, base)) => {
                        let summary = superio::summarize(&hw.read());
                        say!("fan: {} hardware monitor at {base:#06x}, {}", chip.name, summary.listing);
                        let connected = summary.connected as u8;
                        hw_fans = Some(hw);
                        sysinfo::FanOutcome::HardwareMonitor { connected }
                    }
                    None => outcome,
                }
            } else {
                outcome
            };
            opened
        }
        None => {
            say!("fan: reading is off in the settings");
            fan_outcome = sysinfo::FanOutcome::Off;
            None
        }
    };
    let _ = stats::with(|s| {
        s.fan_note = sysinfo::fan_note(&fan_outcome);
        s.fan_present = sysinfo::fan_present(&fan_outcome);
    });
    let mut fan_rpm: Option<u32> = cfg.fake_fan;
    let mut last_fan = now();
    let mut last_heat = now();
    let mut tuner = if cfg.threads == 0 && !safe::has(disabled, safe::AUTOTHREADS) {
        let topo = guard::risky(safe::STEP_TOPOLOGY, || sensors::topology(workers));
        let list = autothreads::candidates(&topo);
        say!(
            "threads: {} logical, {} per core, {} MB of L3, candidates {:?}",
            topo.logical,
            topo.threads_per_core,
            topo.l3_bytes / (1024 * 1024),
            list
        );
        autothreads::Tuner::new(list)
    } else {
        None
    };
    let mut last_tune = now();
    let mut temp_mc: Option<i32> = None;
    let mut bsp = worker::WorkerState::new(0);

    let mut net_cfg = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    net_cfg.random_seed = tsc();
    let mut iface = Interface::new(net_cfg, &mut *dev, now());

    let mut sockets = SocketSet::new(vec![]);
    let mut dhcp_socket = dhcpv4::Socket::new();
    dhcp_socket.set_parameter_request_list(&[1, 3, 6, sntp::DHCP_OPT_NTP_SERVERS]);
    dhcp_socket.set_receive_packet_buffer(alloc::boxed::Box::leak(vec![0u8; 1500].into_boxed_slice()));
    let dhcp_handle = sockets.add(dhcp_socket);
    let dns_handle = sockets.add(dns::Socket::new(&[], vec![]));
    let udp_handle = sockets.add(udp::Socket::new(
        udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 4], vec![0u8; 512]),
        udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 4], vec![0u8; 512]),
    ));
    let tcp_handle = sockets.add(tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0u8; 16 * 1024]),
        tcp::SocketBuffer::new(vec![0u8; 16 * 1024]),
    ));
    let mut debug_server = if cfg.debug_port != 0 {
        say!("debug: http on port {}, /screen.bmp and /log", cfg.debug_port);
        Some(debugnet::DebugServer::new(&mut sockets, cfg.debug_port, cfg.clone()))
    } else {
        None
    };

    let mut link = link::Link::plain();
    let tls_config = if cfg.tls {
        match tls::client_config(unix_time, &load_extra_roots()) {
            Ok(c) => Some(c),
            Err(e) => {
                say!("tls: config error {e}");
                return Outcome::Done(Status::ABORTED);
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
    let mut last_wait_note = now();
    let mut ntp = if matches!(cfg.ntp, sntp::NtpSetting::Off) { NtpStage::Done } else { NtpStage::Waiting };
    let mut ntp_started = now();
    let mut ntp_tries = 0u32;
    let mut ntp_list: Vec<sntp::Candidate> = Vec::new();
    let mut ntp_index = 0usize;
    let mut dhcp_ntp: Vec<[u8; 4]> = Vec::new();
    let mut crash_armed = cfg.crash_test.is_some() && !guard::crash_test_already_fired();
    let mut hps = 0u64;
    let mut rate_t0 = tsc();
    let mut rate_h0 = 0u64;
    let host_header = alloc::format!("{}:{}", cfg.pool_host, cfg.pool_port);

    let mut phase = Phase::Idle;
    let mut phase_since = now();
    let mut retry_at = now();
    let mut last_rx = now();
    let mut backoff = retry::Backoff::new(1_000, 60_000);
    let mut reconnects = 0u64;
    let mut lease: Option<smoltcp::wire::Ipv4Cidr> = None;
    let mut fail: Option<String> = None;
    let mut current_header: Option<[u8; miner::HEADER_LEN]> = None;
    let mut current_diff: u64 = 0;

    macro_rules! set_phase {
        ($p:expr) => {{
            phase = $p;
            phase_since = now();
            let label = match phase {
                Phase::Idle => "waiting to connect",
                Phase::Resolving => "resolving the pool",
                Phase::Connecting => "connecting",
                Phase::TlsHandshake => "tls handshake",
                Phase::Upgrading => "websocket upgrade",
                Phase::Hello => "logging in",
                Phase::Mining => "mining",
            };
            let _ = stats::with(|s| s.status = String::from(label));
        }};
    }

    loop {
        let t = now();
        iface.poll(t, &mut *dev, &mut sockets);
        if let Some(server) = debug_server.as_mut() {
            server.poll(&mut sockets, t.total_millis() as u64);
            iface.poll(t, &mut *dev, &mut sockets);
            if server.flushed(&mut sockets) {
                match server.take_pending() {
                    Some(debugnet::Pending::Reboot) => {
                        say!("debug: resetting the machine now");
                        let _ = dash_run::pump(true);
                        guard::mark_clean_exit();
                        uefi::runtime::reset(uefi::runtime::ResetType::COLD, Status::SUCCESS, None);
                    }
                    Some(debugnet::Pending::Restart(next)) => {
                        engine.pause();
                        sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
                        iface.poll(now(), &mut *dev, &mut sockets);
                        return Outcome::Restart(next);
                    }
                    None => {}
                }
            }
        }
        guard::feed();
        if let Some(next) = dash_run::restart_with(dash_run::pump(false)) {
            engine.pause();
            sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
            iface.poll(now(), &mut *dev, &mut sockets);
            return Outcome::Restart(next);
        }
        if crash_armed {
            if let Some(ct) = cfg.crash_test {
                let (secs, hang) = match ct {
                    conf::CrashTest::Panic(s) => (s, false),
                    conf::CrashTest::Hang(s) => (s, true),
                };
                if (tsc() - boot_tsc) / tsc_hz >= secs {
                    crash_armed = false;
                    guard::mark_crash_test_fired();
                    if hang {
                        say!("crash test: hanging now, the watchdog should reset in {} s", cfg.watchdog_secs);
                        loop {
                            core::hint::spin_loop();
                        }
                    } else {
                        say!("crash test: panicking now");
                        panic!("crash test");
                    }
                }
            }
        }

        if lease.is_none() && (t - last_wait_note).total_millis() >= 5_000 {
            last_wait_note = t;
            say!(
                "waiting for DHCP lease, ethernet link {}",
                if dev.media_present() { "up" } else { "DOWN, check the cable and switch port" }
            );
        }

        if let Some(reason) = fail.take() {
            say!("session: {reason}");
            sockets.get_mut::<tcp::Socket>(tcp_handle).abort();
            link = link::Link::plain();
            rx.clear();
            engine.pause();
            current_header = None;
            current_diff = 0;
            dns_query = None;
            reconnects += 1;
            let delay = backoff.next_delay_ms(tsc());
            say!("session: reconnect {reconnects} in {delay} ms");
            retry_at = t + smoltcp::time::Duration::from_millis(delay);
            set_phase!(Phase::Idle);
            continue;
        }

        let mut connect_to: Option<Ipv4Address> = None;

        let dhcp_event = sockets.get_mut::<dhcpv4::Socket>(dhcp_handle).poll().map(|ev| match ev {
            dhcpv4::Event::Configured(l) => {
                let ntp_servers = match &l.packet {
                    Some(p) => sntp::dhcp_ntp_servers(p.options().map(|o| (o.kind, o.data))),
                    None => Vec::new(),
                };
                Some((l.address, l.router, l.dns_servers.clone(), ntp_servers))
            }
            dhcpv4::Event::Deconfigured => None,
        });
        if let Some(ev) = dhcp_event {
            match ev {
                Some((address, router, dns_servers, ntp_servers)) => {
                    say!("dhcp: {} router {:?} dns {:?} ntp {:?}", address, router, dns_servers, ntp_servers);
                    dhcp_ntp = ntp_servers;
                    let changed = lease.is_some() && lease != Some(address);
                    iface.update_ip_addrs(|a| {
                        a.clear();
                        let _ = a.push(IpCidr::Ipv4(address));
                    });
                    if let Some(r) = router {
                        let _ = iface.routes_mut().add_default_ipv4_route(r);
                    }
                    let servers: Vec<IpAddress> = dns_servers.iter().map(|s| IpAddress::Ipv4(*s)).collect();
                    sockets.get_mut::<dns::Socket>(dns_handle).update_servers(&servers);
                    lease = Some(address);
                    let _ = stats::with(|s| s.ip = alloc::format!("{}", address.address()));
                    if changed && phase != Phase::Idle {
                        fail = Some("address changed".into());
                        continue;
                    }
                }
                None => {
                    say!("dhcp: lost lease");
                    lease = None;
                    if phase != Phase::Idle {
                        fail = Some("lease lost".into());
                        continue;
                    }
                }
            }
        }

        if lease.is_some() && !matches!(ntp, NtpStage::Done) {
            if matches!(ntp, NtpStage::Waiting) {
                ntp_started = t;
                ntp_list = sntp::candidates(&cfg.ntp, &dhcp_ntp);
                ntp_index = 0;
                if ntp_list.is_empty() {
                    ntp = NtpStage::Done;
                } else {
                    ntp = NtpStage::Next;
                }
            }
            if matches!(ntp, NtpStage::Next) {
                match ntp_list.get(ntp_index).cloned() {
                    None => {
                        say!("ntp: no server answered, keeping the firmware clock");
                        ntp = NtpStage::Done;
                    }
                    Some(c) => {
                        ntp_tries = 0;
                        match c.target {
                            sntp::Target::Ip(o) => ntp = NtpStage::Send(Ipv4Address::new(o[0], o[1], o[2], o[3])),
                            sntp::Target::Host(ref h) => {
                                match sockets.get_mut::<dns::Socket>(dns_handle).start_query(iface.context(), h, DnsQueryType::A) {
                                    Ok(q) => {
                                        say!("ntp: resolving {h} ({})", c.label);
                                        ntp = NtpStage::Resolving(q);
                                    }
                                    Err(e) => {
                                        say!("ntp: dns error for {h}: {e:?}");
                                        ntp_index += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let NtpStage::Resolving(q) = ntp {
                match sockets.get_mut::<dns::Socket>(dns_handle).get_query_result(q) {
                    Ok(addrs) => match addrs.iter().find_map(|a| if let IpAddress::Ipv4(v) = a { Some(*v) } else { None }) {
                        Some(ip) => ntp = NtpStage::Send(ip),
                        None => {
                            say!("ntp: no IPv4 address, trying the next server");
                            ntp_index += 1;
                            ntp = NtpStage::Next;
                        }
                    },
                    Err(dns::GetQueryResultError::Pending) => {}
                    Err(e) => {
                        say!("ntp: dns failed {e:?}, trying the next server");
                        ntp_index += 1;
                        ntp = NtpStage::Next;
                    }
                }
            }
            if let NtpStage::Send(ip) = ntp {
                let port = ntp_list.get(ntp_index).map_or(123, |c| c.port);
                let u = sockets.get_mut::<udp::Socket>(udp_handle);
                if !u.is_open() {
                    let _ = u.bind(50000 + (tsc() % 10000) as u16);
                }
                let nonce = ((tsc() as u64) << 20) ^ tsc().rotate_left(17);
                match u.send_slice(&sntp::build_request(nonce), (IpAddress::Ipv4(ip), port)) {
                    Ok(()) => {
                        ntp_tries += 1;
                        ntp = NtpStage::Waiting2 { ip, nonce, sent_at: t, local_ms: rtc_unix_time() * 1000 };
                    }
                    Err(e) => {
                        say!("ntp: send to {ip} failed {e:?}, trying the next server");
                        ntp_index += 1;
                        ntp = NtpStage::Next;
                    }
                }
            }
            if let NtpStage::Waiting2 { ip, nonce, sent_at, local_ms } = ntp {
                let label = ntp_list.get(ntp_index).map_or("", |c| c.label);
                let u = sockets.get_mut::<udp::Socket>(udp_handle);
                let mut buf = [0u8; 128];
                let mut finished = false;
                while let Ok((n, _)) = u.recv_slice(&mut buf) {
                    match sntp::parse_response(&buf[..n], nonce) {
                        Ok(server_ms) => {
                            let rtt = (t - sent_at).total_millis();
                            let off = sntp::offset_ms(server_ms, rtt, local_ms);
                            CLOCK_OFFSET_MS.store(off, core::sync::atomic::Ordering::Relaxed);
                            say!("ntp: {ip} ({label}) answered, clock offset {off} ms (round trip {rtt} ms), unix {}", unix_time());
                            finished = true;
                            break;
                        }
                        Err(why) => say!("ntp: ignoring reply from {ip} ({why:?})"),
                    }
                }
                if finished {
                    u.close();
                    ntp = NtpStage::Done;
                } else if (t - sent_at).total_millis() >= NTP_TRY_MS {
                    if ntp_tries >= NTP_MAX_TRIES {
                        say!("ntp: no answer from {ip} ({label}), trying the next server");
                        ntp_index += 1;
                        ntp = NtpStage::Next;
                    } else {
                        ntp = NtpStage::Send(ip);
                    }
                }
            }
            if !matches!(ntp, NtpStage::Done) && (t - ntp_started).total_millis() > NTP_TOTAL_MS {
                say!("ntp: gave up after {} ms, keeping the firmware clock", NTP_TOTAL_MS);
                sockets.get_mut::<udp::Socket>(udp_handle).close();
                ntp = NtpStage::Done;
            }
        }

        if phase == Phase::Idle && lease.is_some() && t >= retry_at && matches!(ntp, NtpStage::Done) {
            match cfg.pool_host.parse::<Ipv4Address>() {
                Ok(ip) => connect_to = Some(ip),
                Err(_) => {
                    let q = sockets
                        .get_mut::<dns::Socket>(dns_handle)
                        .start_query(iface.context(), &cfg.pool_host, DnsQueryType::A);
                    match q {
                        Ok(h) => {
                            say!("dns: resolving {}", cfg.pool_host);
                            dns_query = Some(h);
                            set_phase!(Phase::Resolving);
                        }
                        Err(e) => {
                            fail = Some(alloc::format!("dns query error: {e:?}"));
                            continue;
                        }
                    }
                }
            }
        }

        if phase == Phase::Resolving {
            if let Some(h) = dns_query {
                match sockets.get_mut::<dns::Socket>(dns_handle).get_query_result(h) {
                    Ok(addrs) => {
                        if let Some(IpAddress::Ipv4(ip)) = addrs.iter().find(|a| matches!(a, IpAddress::Ipv4(_))) {
                            say!("dns: {} is {}", cfg.pool_host, ip);
                            connect_to = Some(*ip);
                        } else {
                            fail = Some("dns returned no IPv4 address".into());
                            continue;
                        }
                    }
                    Err(dns::GetQueryResultError::Pending) => {}
                    Err(e) => {
                        fail = Some(alloc::format!("dns failed: {e:?}"));
                        continue;
                    }
                }
            }
        }

        if let Some(ip) = connect_to {
            let s = sockets.get_mut::<tcp::Socket>(tcp_handle);
            let local_port = 49152 + (tsc() % 10000) as u16;
            match s.connect(iface.context(), (IpAddress::Ipv4(ip), cfg.pool_port), local_port) {
                Ok(()) => {
                    say!("tcp: connecting to {ip}:{}", cfg.pool_port);
                    set_phase!(Phase::Connecting);
                }
                Err(e) => {
                    fail = Some(alloc::format!("tcp connect error: {e:?}"));
                    continue;
                }
            }
        }

        let handshaking = matches!(phase, Phase::Resolving | Phase::Connecting | Phase::TlsHandshake | Phase::Upgrading);
        if handshaking && (t - phase_since).total_millis() > HANDSHAKE_TIMEOUT_MS {
            fail = Some("connection setup timed out".into());
            continue;
        }

        let s = sockets.get_mut::<tcp::Socket>(tcp_handle);

        if phase == Phase::Connecting && s.may_send() {
            if cfg.tls {
                match tls::TlsStream::new(tls_config.clone().unwrap(), cfg.sni.as_deref().unwrap_or(&cfg.pool_host)) {
                    Ok(t) => link = link::Link::tls(t),
                    Err(e) => {
                        fail = Some(alloc::format!("tls: {e}"));
                        continue;
                    }
                }
                say!("tls: handshake started with {}", cfg.sni.as_deref().unwrap_or(&cfg.pool_host));
            }
            set_phase!(Phase::TlsHandshake);
        }

        if phase != Phase::Idle && phase != Phase::Resolving {
            link.pump(s, &mut rx);
        }

        if let Some(e) = link.error() {
            fail = Some(alloc::format!("tls: {e}"));
            continue;
        }

        if phase == Phase::TlsHandshake && link.ready() {
            if cfg.tls {
                say!("tls: established");
            }
            let mut seed = [0u8; 16];
            seed[..8].copy_from_slice(&tsc().to_le_bytes());
            seed[8..].copy_from_slice(&(tsc() ^ 0x5bd1e995).to_le_bytes());
            let (req, accept) = ws::handshake_request(&host_header, &cfg.ws_path, seed);
            expected_accept = accept;
            link.send(&req);
            set_phase!(Phase::Upgrading);
        }

        if !s.is_open() && phase != Phase::Idle && phase != Phase::Resolving {
            fail = Some("pool connection lost".into());
            continue;
        }

        if phase == Phase::Upgrading {
            match ws::handshake_response_len(&rx, &expected_accept) {
                Some(Ok(n)) => {
                    rx.drain(..n);
                    say!("ws: upgraded");
                    set_phase!(Phase::Hello);
                }
                Some(Err(())) => {
                    fail = Some("ws handshake rejected".into());
                    continue;
                }
                None => {}
            }
        }

        if phase == Phase::Hello {
            let f = ws::encode_client_frame(0x1, pool::hello(&cfg.address, &cfg.worker, 0).as_bytes(), mask());
            link.send(&f);
            last_rx = t;
            set_phase!(Phase::Mining);
        }

        while let Some(frame) = ws::decode_server_frame(&mut rx) {
            last_rx = t;
            match frame {
                ws::Frame::Text(text) => match pool::parse(&text) {
                    Ok(ServerMsg::Welcome { pool_name, network }) => {
                        say!("pool: {pool_name} ({network})");
                    }
                    Ok(ServerMsg::Job { job, height, clean }) => {
                        say!("job {} h={height} clean={clean} nonces {}..={}", job.job_id, job.nonce_start, job.nonce_end);
                        let _ = stats::with(|s| {
                            s.height = height;
                            s.difficulty = job.share_difficulty;
                        });
                        engine.start_job(&job, |m| say!("{m}"));
                        let _ = stats::with(|s| s.status = String::from("mining"));
                        current_header = Some(job.header);
                        current_diff = job.share_difficulty;
                        last_rx = now();
                        rate_t0 = tsc();
                        rate_h0 = engine.hashes();
                    }
                    Ok(ServerMsg::SetDifficulty(d)) => {
                        match current_header.and_then(|h| miner::target_for_difficulty(d, &h)) {
                            Some(target) if d > 0 => {
                                engine.retarget(target);
                                current_diff = d;
                                say!("pool set share difficulty {d}");
                            }
                            _ => say!("ignored set_difficulty {d}"),
                        }
                    }
                    Ok(ServerMsg::Pong) => {}
                    Ok(ServerMsg::ShareAck { accepted: ok, block_found, reason, share_difficulty }) => {
                        if let (Some(d), Some(h)) = (share_difficulty, current_header) {
                            if d != current_diff {
                                if let Some(target) = miner::target_for_difficulty(d, &h) {
                                    engine.retarget(target);
                                    say!("pool share difficulty {current_diff} -> {d} (from share ack)");
                                    current_diff = d;
                                }
                            }
                        }
                        if ok {
                            accepted += 1;
                        } else {
                            rejected += 1;
                        }
                        let entry = stats::ShareEntry {
                            at_secs: unix_time(),
                            accepted: ok,
                            block: block_found,
                            difficulty: current_diff,
                            reason: reason.clone().unwrap_or_default(),
                        };
                        let _ = stats::with(|s| {
                            s.record_share(entry);
                            s.difficulty = current_diff;
                        });
                        say!("share ack accepted={ok} block={block_found} reason={reason:?} total_ok={accepted}");
                    }
                    Ok(ServerMsg::Error(e)) => say!("pool error {e}"),
                    Ok(ServerMsg::Ignored) => {}
                    Err(e) => say!("bad frame: {e}"),
                },
                ws::Frame::Ping(p) => {
                    link.send(&ws::encode_client_frame(0xA, &p, mask()));
                }
                ws::Frame::Close => {
                    fail = Some("pool closed the connection".into());
                    break;
                }
                ws::Frame::Invalid => {
                    fail = Some("pool sent an oversized frame".into());
                    break;
                }
                ws::Frame::Other => {}
            }
        }
        if fail.is_some() {
            continue;
        }

        if phase == Phase::Mining {
            if backoff.attempts() > 0 && (t - phase_since).total_millis() > STABLE_SESSION_MS {
                backoff.reset();
            }
            let _ = stats::with(|s| {
                s.uptime_secs = (tsc() - boot_tsc) / tsc_hz;
                s.unix_time = unix_time();
                s.reconnects = reconnects;
            });
            if (t - last_rx).total_millis() > SILENCE_TIMEOUT_MS {
                fail = Some("pool went silent".into());
                continue;
            }
            if dash_run::settings_open() {
                boot::stall(Duration::from_millis(2));
            } else {
                engine.bsp_slice(&mut bsp, SLICE_HASHES);
            }
            if let Some(tn) = tuner.as_mut() {
                if (t - last_tune).total_millis() >= 200 {
                    last_tune = t;
                    match tn.step(t.total_millis() as u64, engine.hashes(), phase == Phase::Mining) {
                        autothreads::Move::Wait => {}
                        autothreads::Move::Use(n) => {
                            say!("threads: trying {n}");
                            worker::set_active(n);
                            heat.set_total(n);
                            let _ = stats::with(|s| {
                                s.active = n;
                                s.cores = n;
                            });
                        }
                        autothreads::Move::Finished(v) => {
                            say!("threads: {}", autothreads::summary(&v));
                            worker::set_active(v.best);
                            heat.set_total(v.best);
                            let _ = stats::with(|s| {
                                s.active = v.best;
                                s.cores = v.best;
                            });
                            rate_t0 = tsc();
                            rate_h0 = engine.hashes();
                            tuner = None;
                        }
                    }
                }
            }
            if (t - last_clock).total_millis() >= 1_000 {
                last_clock = t;
                if let Some(meter) = clock_meter.as_mut() {
                    if let Some(r) = meter.sample() {
                        let _ = stats::with(|s| {
                            s.clock_value = cpureport::clock_value(&r);
                            s.clock_hint = cpureport::clock_hint(&r);
                        });
                    }
                }
            }
            if (t - last_fan).total_millis() >= 1_000 {
                last_fan = t;
                if let Some(f) = &fan {
                    fan_rpm = f.read_rpm();
                } else if let Some(hw) = &hw_fans {
                    fan_rpm = superio::summarize(&hw.read()).fastest;
                } else if let Some(base) = cfg.fake_fan {
                    fan_rpm = Some(base + ((tsc() - fake_t0) / tsc_hz % 20) as u32 * 50);
                }
            }
            if sensor.is_some() || cfg.fake_temp.is_some() {
                if (t - last_heat).total_millis() >= 1_000 {
                    last_heat = t;
                    temp_mc = match (cfg.fake_temp, &sensor) {
                        (Some((a, b, s)), _) => Some(thermal::triangle_mc(a, b, s, (tsc() - fake_t0) / tsc_hz)),
                        (None, Some(sn)) => sn.read_millicelsius(),
                        _ => None,
                    };
                    let before = heat.active();
                    let after = heat.update(temp_mc, t.total_millis() as u64);
                    if after != before {
                        worker::set_active(after);
                        say!("thermal: {:?} mC, mining threads {before} -> {after} of {}", temp_mc, heat.total());
                    }
                }
            }
            while let Some(hit) = engine.poll_hit() {
                say!("share found nonce={} hash={}", hit.nonce, miner::hex_encode(&hit.hash[..8]));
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
                let _ = stats::with(|s| {
                    s.hashes = h;
                    s.active = heat.active();
                    s.temp_c = temp_mc.map(|m| m as f32 / 1000.0);
                    s.fan_rpm = fan_rpm;
                    s.sensor = sensor.as_ref().map(|x| String::from(x.name())).unwrap_or_default();
                    s.sample(hps as f32, (tsc() - boot_tsc) / tsc_hz);
                });
                say!(
                    "hashrate {hps} H/s on {} cores total {h} mode {} temp {} threads {}",
                    engine.workers(),
                    if engine.is_full_mem() { "full" } else { "light" },
                    temp_mc.map_or(alloc::string::String::from("n/a"), |m| alloc::format!("{}C", m / 1000)),
                    heat.active()
                );
            }
        }

        if cfg.stop_after > 0 && accepted >= cfg.stop_after {
            let total = engine.hashes();
            say!("SELFTEST OK: accepted={accepted} rejected={rejected} hashes={total} cores={}", engine.workers());
            dash_run::flush_log();
            guard::mark_clean_exit();
            engine.stop();
            link.send(&ws::encode_client_frame(0x8, &1000u16.to_be_bytes(), mask()));
            link.close();
            for _ in 0..50 {
                let s = sockets.get_mut::<tcp::Socket>(tcp_handle);
                link.pump(s, &mut rx);
                iface.poll(now(), &mut *dev, &mut sockets);
                if link.flushed() {
                    break;
                }
            }
            sockets.get_mut::<tcp::Socket>(tcp_handle).close();
            iface.poll(now(), &mut *dev, &mut sockets);
            boot::stall(Duration::from_secs(1));
            return Outcome::Done(Status::SUCCESS);
        }
    }
}
