#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/conf.rs"]
mod conf;

#[path = "../../../crates/scruple-uefi/src/sntp.rs"]
mod sntp;

#[path = "../../../crates/scruple-uefi/src/ws.rs"]
mod ws;

#[path = "../../../crates/scruple-uefi/src/miner_math.rs"]
mod miner_math;

#[test]
fn parses_full_config() {
    let c = conf::parse("# c\npool = ws://pool.example:9443\npath=/ws\naddress=xsl1abc\nworker=rig\nthreads=4\nfull_mem=true\nstop_after=3\n").unwrap();
    assert_eq!(c.pool_host, "pool.example");
    assert_eq!(c.pool_port, 9443);
    assert_eq!(c.ws_path, "/ws");
    assert_eq!(c.address, "xsl1abc");
    assert_eq!(c.worker, "rig");
    assert_eq!(c.threads, 4);
    assert!(c.full_mem);
    assert_eq!(c.stop_after, 3);
}

#[test]
fn empty_file_is_rejected_for_missing_address() {
    assert!(conf::parse("").is_err());
}

#[test]
fn defaults_apply_when_only_address_is_given() {
    let c = conf::parse("address=xsl1abc").unwrap();
    assert_eq!(c.worker, "scruple-uefi");
    assert_eq!(c.pool_port, 9090);
    assert!(c.address == "xsl1abc");
}

#[test]
fn rejects_bad_lines() {
    assert!(conf::parse("pool=host:notaport").is_err());
    assert!(conf::parse("bogus=1").is_err());
    assert!(conf::parse("no equals sign").is_err());
    assert!(conf::parse("address=").is_err());
}

#[test]
fn websocket_accept_matches_rfc6455_example() {
    assert_eq!(ws::accept_for("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

#[test]
fn ntp_setting_defaults_and_overrides() {
    use sntp::NtpSetting;
    let base = "address=a\n";
    assert_eq!(conf::parse(base).unwrap().ntp, NtpSetting::Auto);
    assert_eq!(conf::parse(&format!("{base}ntp=auto\n")).unwrap().ntp, NtpSetting::Auto);
    assert_eq!(
        conf::parse(&format!("{base}ntp=10.0.2.2:12345\n")).unwrap().ntp,
        NtpSetting::Host { host: "10.0.2.2".into(), port: 12345 }
    );
    assert_eq!(
        conf::parse(&format!("{base}ntp=time.example.org\n")).unwrap().ntp,
        NtpSetting::Host { host: "time.example.org".into(), port: 123 }
    );
    assert_eq!(conf::parse(&format!("{base}ntp=off\n")).unwrap().ntp, NtpSetting::Off);
    assert!(conf::parse(&format!("{base}ntp=host:notaport\n")).is_err());
    assert!(conf::parse(&format!("{base}ntp=:123\n")).is_err());
}

#[test]
fn websocket_frame_roundtrip() {
    let payload = b"{\"type\":\"ping\"}";
    let mut raw = ws::encode_client_frame(1, payload, [1, 2, 3, 4]);
    assert_eq!(raw[0], 0x81);
    assert_eq!(raw[1] & 0x80, 0x80);
    let mask = [raw[2], raw[3], raw[4], raw[5]];
    let body: alloc::vec::Vec<u8> = raw[6..].iter().enumerate().map(|(i, b)| b ^ mask[i % 4]).collect();
    assert_eq!(body, payload);
    let mut server = alloc::vec![0x81u8, payload.len() as u8];
    server.extend_from_slice(payload);
    match ws::decode_server_frame(&mut server) {
        Some(ws::Frame::Text(t)) => assert_eq!(t.as_bytes(), payload),
        _ => panic!("expected text frame"),
    }
    assert!(server.is_empty());
    raw.clear();
}

#[test]
fn oversized_frame_length_is_rejected_without_panicking() {
    for announced in [u64::MAX, u64::MAX - 1, u64::MAX - 9, 1 << 40, 5_000_000] {
        let mut buf = alloc::vec![0x81u8, 127];
        buf.extend_from_slice(&announced.to_be_bytes());
        buf.extend_from_slice(b"xx");
        assert!(matches!(ws::decode_server_frame(&mut buf), Some(ws::Frame::Invalid)), "announced {announced}");
    }
}

#[test]
fn partial_frames_wait_for_more_bytes() {
    let mut buf = alloc::vec![0x81u8, 5, b'h', b'e'];
    assert!(ws::decode_server_frame(&mut buf).is_none());
    buf.extend_from_slice(b"llo");
    assert!(matches!(ws::decode_server_frame(&mut buf), Some(ws::Frame::Text(t)) if t == "hello"));
}

#[test]
fn share_target_math_matches_scruple() {
    use scruple::pow::{effective_share_target, U256};
    for (diff, bits) in [(1u64, 0x2000ffffu32), (3, 0x2000ffff), (1000, 0x1f0fffff), (u64::MAX, 0x1d00ffff)] {
        let want = effective_share_target(diff, bits).unwrap().to_be_bytes();
        let got = miner_math::effective_share_target(diff, bits).unwrap();
        assert_eq!(got, want, "diff {diff} bits {bits:#x}");
        let _ = U256::ONE;
    }
}
