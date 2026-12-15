#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/conf.rs"]
mod conf;

#[path = "../../../crates/scruple-uefi/src/logvol.rs"]
mod logvol;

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
fn the_screen_mode_parses_and_survives_a_save_and_load() {
    let c = conf::parse("address=xsl1abc\nmode=1920x1080\n").unwrap();
    assert_eq!(c.screen_mode, Some((1920, 1080)));
    let back = conf::parse(&conf::serialize(&c)).unwrap();
    assert_eq!(back.screen_mode, Some((1920, 1080)));
    assert_eq!(conf::parse("address=xsl1abc").unwrap().screen_mode, None);
    assert!(!conf::serialize(&conf::parse("address=xsl1abc").unwrap()).contains("mode="));
}

#[test]
fn a_bad_screen_mode_is_rejected_with_its_line_number() {
    for bad in ["mode=1920", "mode=axb", "mode=0x600", "mode=800x0", "mode=800x600x2"] {
        let e = conf::parse(&format!("address=xsl1abc\n{bad}\n")).unwrap_err();
        assert!(e.contains("line 2") && e.contains("mode"), "{bad}: {e}");
    }
}

#[test]
fn the_removed_text_prompt_keys_are_no_longer_accepted() {
    assert!(conf::parse("address=xsl1abc\nsetup_wait=4\n").is_err());
    assert!(conf::parse("address=xsl1abc\nsetup_mode=800x600\n").is_err());
}

#[test]
fn every_saved_field_survives_a_serialize_and_parse_round_trip() {
    let c = conf::parse(
        "pool=wss://scruple.eu\npath=/ws\naddress=xsl1abc\nworker=rig\nthreads=3\nfull_mem=true\njit=false\nthermal=false\ntemp_max=70\ntemp_crit=80\nwatchdog=0\nntp=off\ndashboard=false\nmode=1280x720\n",
    )
    .unwrap();
    assert_eq!(conf::parse(&conf::serialize(&c)).unwrap(), c);
}

#[test]
fn the_thermal_limit_is_off_by_default_the_target_is_eighty_and_the_old_key_still_reads() {
    let c = conf::parse("address=xsl1abc\n").unwrap();
    assert!(!c.thermal);
    assert_eq!(c.temp_max, 80);
    assert_eq!(c.temp_crit, 95);
    assert_eq!(conf::parse("address=xsl1abc\ntemp_target=75\n").unwrap().temp_max, 75);
    assert_eq!(conf::parse("address=xsl1abc\ntemp_max=70\n").unwrap().temp_max, 70);
    assert!(conf::serialize(&c).contains("temp_target=80"));
    assert!(conf::parse("address=xsl1abc\ntemp_target=hot\n").is_err());
}

#[test]
fn the_debug_port_is_off_by_default_and_survives_a_round_trip() {
    assert_eq!(conf::parse("address=xsl1abc\n").unwrap().debug_port, 0);
    let c = conf::parse("address=xsl1abc\ndebug_port=8080\n").unwrap();
    assert_eq!(c.debug_port, 8080);
    assert_eq!(conf::parse(&conf::serialize(&c)).unwrap().debug_port, 8080);
    assert!(conf::serialize(&conf::parse("address=xsl1abc\n").unwrap()).contains("debug_port=0"));
    assert!(conf::parse("address=xsl1abc\ndebug_port=http\n").is_err());
    assert!(conf::parse("address=xsl1abc\ndebug_port=70000\n").is_err());
}

#[test]
fn a_saved_config_only_overrides_the_keys_it_contains_the_file_fills_the_rest() {
    let file = conf::parse("address=xsl1file\nworker=filew\ndebug_port=8080\nlog_part=81c60eff-03\nthreads=4\n").unwrap();
    let saved_by_an_old_build = "pool=wss://scruple.eu:443\npath=/ws\naddress=xsl1saved\nworker=savedw\nthreads=0\n";
    let merged = conf::parse_over(file.clone(), saved_by_an_old_build).unwrap();
    assert_eq!(merged.address, "xsl1saved");
    assert_eq!(merged.worker, "savedw");
    assert_eq!(merged.threads, 0);
    assert_eq!(merged.debug_port, 8080, "a key the saved copy never stored must come from the file");
    assert_eq!(merged.log_part.as_deref(), Some("81c60eff-03"));
}

#[test]
fn a_new_save_states_off_explicitly_so_the_file_cannot_turn_it_back_on() {
    let file = conf::parse("address=xsl1file\ndebug_port=8080\nlog_part=81c60eff-03\nfan_ec=0x10:0x11\n").unwrap();
    let mut chosen = file.clone();
    chosen.debug_port = 0;
    chosen.log_part = None;
    chosen.fan_ec = None;
    let saved = conf::serialize(&chosen);
    assert!(saved.contains("debug_port=0") && saved.contains("log_part=off") && saved.contains("fan_ec=off"));
    let merged = conf::parse_over(file, &saved).unwrap();
    assert_eq!(merged.debug_port, 0);
    assert_eq!(merged.log_part, None);
    assert_eq!(merged.fan_ec, None);
}

#[test]
fn a_saved_config_with_no_address_still_needs_one_from_somewhere() {
    let file = conf::parse("address=xsl1file\n").unwrap();
    assert_eq!(conf::parse_over(file, "worker=w\n").unwrap().address, "xsl1file");
    assert!(conf::parse_over(conf::Config::default(), "worker=w\n").is_err());
}

#[test]
fn log_part_accepts_off_and_a_bad_id_is_refused() {
    assert_eq!(conf::parse("address=a\nlog_part=off\n").unwrap().log_part, None);
    assert_eq!(conf::parse("address=a\nlog_part=81c60eff-03\n").unwrap().log_part.as_deref(), Some("81c60eff-03"));
    assert!(conf::parse("address=a\nlog_part=my usb\n").is_err());
}

#[test]
fn an_old_file_that_still_has_a_jit_line_loads_and_the_key_is_not_written_back() {
    for v in ["true", "false", "no"] {
        let c = conf::parse(&format!("address=xsl1abc\njit={v}\n")).unwrap();
        assert!(!conf::serialize(&c).contains("jit"), "{v}");
    }
    assert!(conf::serialize(&conf::parse("address=xsl1abc\n").unwrap()).lines().all(|l| !l.starts_with("jit")));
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
