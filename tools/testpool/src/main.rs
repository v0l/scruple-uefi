use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use scruple::codec::Decoder;
use scruple::pool::{PoolClientMsg, PoolServerMsg, PROTOCOL_VERSION};
use scruple::pow::{effective_share_target, RandomXEngine, U256};
use scruple::types::BlockHeader;
use tungstenite::{accept, Message};

const SHARE_DIFFICULTY: u64 = 3;
const RAISED_DIFFICULTY: u64 = 40;
const TARGET_BITS: u32 = 0x2000_ffff;
const NONCE_RANGE: u64 = 1 << 32;

fn template(job_no: u64) -> BlockHeader {
    BlockHeader {
        version: 1,
        prev_hash: [job_no as u8; 32],
        merkle_root: [0xab; 32],
        timestamp: 1_700_000_000 + job_no,
        target_bits: TARGET_BITS,
        nonce: 0,
    }
}

fn job_msg(job_no: u64, header: &BlockHeader, seed: [u8; 32], slice: u64) -> PoolServerMsg {
    let target = effective_share_target(SHARE_DIFFICULTY, header.target_bits).unwrap();
    PoolServerMsg::Job {
        job_id: format!("j-{job_no}"),
        height: 100 + job_no,
        header_hex: hex::encode(header.to_bytes()),
        seed_hash: hex::encode(seed),
        network_target_bits: Some(header.target_bits),
        share_target_hex: hex::encode(target.to_be_bytes()),
        share_difficulty: SHARE_DIFFICULTY,
        nonce_start: slice * NONCE_RANGE,
        nonce_end: (slice + 1) * NONCE_RANGE - 1,
        clean_jobs: true,
    }
}

fn send<S: std::io::Read + std::io::Write>(ws: &mut tungstenite::WebSocket<S>, msg: &PoolServerMsg) {
    ws.send(Message::Text(serde_json::to_string(msg).unwrap())).unwrap();
}

fn serve<S: std::io::Read + std::io::Write>(stream: S, seed: [u8; 32], engine: &mut RandomXEngine, drop_after: u64, raise_after: u64, raise_via_ack: bool) {
    let mut ws = match accept(stream) {
        Ok(ws) => ws,
        Err(e) => {
            println!("handshake failed: {e}");
            return;
        }
    };
    println!("client connected");
    let header = template(1);
    let mut accepted = 0u64;
    let mut rejected = 0u64;
    let mut difficulty = SHARE_DIFFICULTY;
    let mut above_target = 0u64;
    let mut raised_at: Option<std::time::Instant> = None;
    let mut announced = false;
    loop {
        let raw = match ws.read() {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) | Err(_) => {
                println!("client closed accepted={accepted} rejected={rejected}");
                return;
            }
            Ok(_) => continue,
        };
        let msg: PoolClientMsg = match serde_json::from_str(&raw) {
            Ok(m) => m,
            Err(e) => {
                println!("bad client frame {e}");
                continue;
            }
        };
        match msg {
            PoolClientMsg::Hello { protocol, address, worker, agent, .. } => {
                println!("hello proto={protocol} addr={address} worker={worker} agent={agent}");
                assert_eq!(protocol, PROTOCOL_VERSION);
                send(
                    &mut ws,
                    &PoolServerMsg::Welcome {
                        protocol: PROTOCOL_VERSION.into(),
                        pool_name: "testpool".into(),
                        network: "devnet".into(),
                        fee_bps: 0,
                        maturity: 6,
                        min_payout_grains: 0,
                        worker_id: "w-1".into(),
                        share_difficulty: SHARE_DIFFICULTY,
                    },
                );
                send(&mut ws, &job_msg(1, &header, seed, 0));
            }
            PoolClientMsg::Submit { req_id, job_id, nonce, hash_hex, .. } => {
                let mut h = header.clone();
                h.nonce = nonce;
                let hash = engine.hash_header(seed, &h).unwrap();
                let target: U256 = effective_share_target(difficulty, TARGET_BITS).unwrap();
                let meets = U256::from_be_bytes(&hash) <= target;
                let valid = meets && hex::encode(hash) == hash_hex && job_id == "j-1";
                if !meets {
                    if raised_at.map_or(false, |t| t.elapsed() > Duration::from_secs(2)) {
                        above_target += 1;
                    }
                }
                if valid {
                    accepted += 1;
                } else {
                    rejected += 1;
                }
                println!("share nonce={nonce} {}", if valid { "ACCEPTED" } else { "REJECTED" });
                if drop_after > 0 && accepted >= drop_after {
                    println!("DROPPING connection after {accepted} shares");
                    return;
                }
                if raise_after > 0 && difficulty == SHARE_DIFFICULTY && accepted >= raise_after {
                    difficulty = RAISED_DIFFICULTY;
                    raised_at = Some(std::time::Instant::now());
                    println!("RAISING difficulty to {difficulty}");
                }
                send(
                    &mut ws,
                    &PoolServerMsg::ShareAck {
                        req_id,
                        accepted: valid,
                        block_found: false,
                        share_difficulty: Some(difficulty),
                        pending_grains: None,
                        paid_grains: None,
                        accepted_shares: Some(accepted),
                        rejected_shares: Some(rejected),
                        reason: if valid { None } else { Some("low difficulty share (above target)".into()) },
                    },
                );
                if raise_after > 0 && difficulty == RAISED_DIFFICULTY && !raise_via_ack && !announced {
                    announced = true;
                    send(&mut ws, &PoolServerMsg::SetDifficulty { share_difficulty: difficulty });
                }
                if difficulty == RAISED_DIFFICULTY {
                    println!("ABOVE_TARGET_LATE {above_target}");
                }
            }
            PoolClientMsg::Ping { ts, reported_hps } => {
                println!("ping reported_hps={reported_hps}");
                send(&mut ws, &PoolServerMsg::Pong { ts, pool_hps: Some(reported_hps), workers: Some(1), pending_grains: None });
            }
        }
    }
}

fn tls_config(ca_out: &str, host: &str) -> Arc<ServerConfig> {
    let ca_key = KeyPair::generate().unwrap();
    let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.distinguished_name.push(DnType::CommonName, "poc test ca");
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_cert = ca_params.self_signed(&ca_key).unwrap();
    let issuer = Issuer::new(ca_params, ca_key);
    let leaf_key = KeyPair::generate().unwrap();
    let mut leaf_params = CertificateParams::new(vec![host.to_string()]).unwrap();
    if let Some(year) = std::env::var("CERT_FROM_YEAR").ok().and_then(|v| v.parse::<i32>().ok()) {
        leaf_params.not_before = rcgen::date_time_ymd(year, 1, 1);
    }
    let leaf = leaf_params.signed_by(&leaf_key, &issuer).unwrap();
    std::fs::write(ca_out, ca_cert.der().as_ref()).unwrap();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
    Arc::new(
        ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![leaf.der().clone()], key)
            .unwrap(),
    )
}

fn ntp_server(bind: String, mode: String) {
    let sock = std::net::UdpSocket::bind(&bind).unwrap();
    println!("fake ntp listening on udp://{bind} mode {mode}");
    let mut buf = [0u8; 512];
    loop {
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        if n < 48 {
            continue;
        }
        println!("NTP request from {from}");
        if mode == "silent" {
            continue;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
        let ntp_secs = now.as_secs() + 2_208_988_800;
        let frac = ((now.subsec_nanos() as u64) << 32) / 1_000_000_000;
        let mut r = [0u8; 48];
        r[0] = 0x24;
        r[1] = 2;
        r[24..32].copy_from_slice(&buf[40..48]);
        if mode == "wrong-originate" {
            r[24] ^= 0xff;
        }
        r[40..44].copy_from_slice(&(ntp_secs as u32).to_be_bytes());
        r[44..48].copy_from_slice(&(frac as u32).to_be_bytes());
        let _ = sock.send_to(&r, from);
        println!("NTP answered");
    }
}

fn main() {
    if let (Ok(bind), Ok(mode)) = (std::env::var("NTP_BIND"), std::env::var("NTP_MODE")) {
        std::thread::spawn(move || ntp_server(bind, mode));
    }
    let mut args = std::env::args().skip(1);
    let bind = args.next().unwrap_or_else(|| "0.0.0.0:9090".into());
    let tls = match (args.next(), args.next()) {
        (Some(ca_out), Some(host)) => Some(tls_config(&ca_out, &host)),
        _ => None,
    };
    let seed = [0x42u8; 32];
    let drop_after: u64 = std::env::var("DROP_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let raise_after: u64 = std::env::var("RAISE_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let raise_via_ack = std::env::var("RAISE_VIA").map_or(false, |v| v == "ack");
    let _ = Decoder::new(&[]);
    let listener = TcpListener::bind(&bind).unwrap();
    println!("testpool listening on {}://{bind}", if tls.is_some() { "wss" } else { "ws" });
    let mut engine = RandomXEngine::new();
    for stream in listener.incoming() {
        let stream = stream.unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(600))).ok();
        match &tls {
            Some(cfg) => {
                let conn = ServerConnection::new(cfg.clone()).unwrap();
                serve(StreamOwned::new(conn, stream), seed, &mut engine, drop_after, raise_after, raise_via_ack);
            }
            None => serve(stream, seed, &mut engine, drop_after, raise_after, raise_via_ack),
        }
    }
}
