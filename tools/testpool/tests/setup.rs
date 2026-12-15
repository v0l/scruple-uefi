#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/conf.rs"]
mod conf;

#[path = "../../../crates/scruple-uefi/src/logvol.rs"]
mod logvol;

#[path = "../../../crates/scruple-uefi/src/sntp.rs"]
mod sntp;

#[path = "../../../crates/scruple-uefi/src/setup.rs"]
mod setup;

use glass_bench_core::settings::{RowKind, Value};
use setup::*;

fn base() -> conf::Config {
    conf::parse("address=xsl1abc\npool=wss://scruple.eu\npath=/ws\nworker=rig\n").unwrap()
}

#[test]
fn serialize_roundtrips_every_field() {
    let mut c = base();
    c.threads = 6;
    c.full_mem = true;
    c.jit = false;
    c.thermal = false;
    c.temp_max = 80;
    c.temp_crit = 92;
    c.watchdog_secs = 45;
    c.sni = Some("pool.test".into());
    c.ntp = sntp::NtpSetting::Host { host: "10.0.0.9".into(), port: 124 };
    assert_eq!(conf::parse(&conf::serialize(&c)).unwrap(), c);
}

#[test]
fn every_text_path_is_a_text_row_and_every_toggle_path_a_toggle() {
    let s = Setup::new(&base());
    for p in TEXT_PATHS {
        let row = s.model().row(p).unwrap_or_else(|| panic!("no row {p}"));
        assert!(matches!(row.kind, RowKind::Text(_)), "{p}");
    }
    for p in ["mining/full_mem", "mining/jit", "mining/thermal"] {
        assert!(matches!(s.model().row(p).unwrap().kind, RowKind::Toggle(_)), "{p}");
    }
    for p in [SAVE, RESET] {
        assert!(matches!(s.model().row(p).unwrap().kind, RowKind::Action), "{p}");
    }
}

#[test]
fn the_pool_page_has_an_import_action_before_the_text_rows() {
    let s = Setup::new(&base());
    assert!(matches!(s.model().row(IMPORT).unwrap().kind, RowKind::Action));
}

#[test]
fn replacing_the_config_refreshes_every_shown_value() {
    let mut s = Setup::new(&base());
    let other = conf::parse("pool=wss://other.example:8443\npath=/x\naddress=xsl1imported\nworker=imported\nthreads=5\nfull_mem=true\n").unwrap();
    s.replace(&other);
    assert_eq!(s.text_of("pool/address"), "xsl1imported");
    assert_eq!(s.text_of("pool/worker"), "imported");
    assert_eq!(s.text_of("pool/pool"), "wss://other.example:8443");
    assert_eq!(s.text_of("mining/threads"), "5");
    assert_eq!(s.config().unwrap(), other);
}

#[test]
fn the_apply_category_offers_save_and_reset_only() {
    let s = Setup::new(&base());
    assert!(matches!(s.model().row(SAVE).unwrap().kind, RowKind::Action));
    assert!(matches!(s.model().row(RESET).unwrap().kind, RowKind::Action));
    assert!(s.model().row("actions/start").is_none());
}

#[test]
fn each_text_row_accepts_what_it_shows() {
    let c = base();
    let mut s = Setup::new(&c);
    for p in TEXT_PATHS {
        let shown = s.text_of(p);
        assert!(!shown.is_empty(), "{p} shows nothing");
        assert_eq!(s.edit(p, &shown), Ok(()), "{p}");
        assert_eq!(s.text_of(p), shown, "{p}");
    }
    assert_eq!(s.config().unwrap(), c);
}

#[test]
fn editing_the_address_changes_only_the_address() {
    let c = base();
    let mut s = Setup::new(&c);
    assert_eq!(s.edit("pool/address", "xsl1new"), Ok(()));
    let out = s.config().unwrap();
    assert_eq!(out.address, "xsl1new");
    assert_eq!(out.worker, c.worker);
    assert_eq!(out.pool_host, c.pool_host);
    assert_eq!(s.text_of("pool/address"), "xsl1new");
}

#[test]
fn the_biggest_possible_saved_config_still_fits_the_nvram_limit() {
    let mut c = base();
    c.pool_host = "h".repeat(60);
    c.ws_path = format!("/{}", "p".repeat(60));
    c.address = "x".repeat(MAX_FIELD_LEN);
    c.worker = "w".repeat(MAX_FIELD_LEN);
    c.sni = Some("s".repeat(60));
    c.log_part = Some("a".repeat(36));
    c.debug_port = 65535;
    c.debug_token = "t".repeat(conf::MAX_TOKEN_LEN);
    c.ntp = sntp::NtpSetting::Host { host: "n".repeat(60), port: 123 };
    let size = conf::serialize(&c).len();
    assert!(size <= MAX_SAVED_BYTES, "{size} bytes is over the {MAX_SAVED_BYTES} byte limit");
}

#[test]
fn a_posted_body_changes_only_the_keys_it_names_and_keeps_the_rest() {
    let base = conf::parse("address=xsl1abc\nworker=old\nthreads=4\ndebug_port=8080\ndebug_token=tokentoken1\n").unwrap();
    let next = conf::apply_body(&base, b"worker=rig7\nthreads=2\n").unwrap();
    assert_eq!(next.worker, "rig7");
    assert_eq!(next.threads, 2);
    assert_eq!(next.address, "xsl1abc");
    assert_eq!(next.debug_port, 8080);
    assert_eq!(next.debug_token, "tokentoken1");
}

#[test]
fn a_bad_or_empty_or_binary_body_is_refused_and_names_the_problem() {
    let base = conf::parse("address=xsl1abc\n").unwrap();
    assert!(conf::apply_body(&base, b"").is_err());
    assert!(conf::apply_body(&base, b"  \n").is_err());
    assert!(conf::apply_body(&base, &[0xff, 0xfe, 0x00]).is_err());
    assert!(conf::apply_body(&base, b"threads=lots\n").unwrap_err().contains("threads"));
    assert!(conf::apply_body(&base, b"nonsense=1\n").unwrap_err().contains("unknown key"));
}

#[test]
fn the_token_rules_are_length_and_printable_and_off_clears_it() {
    assert!(conf::valid_token("abcdefgh"));
    assert!(!conf::valid_token("short"));
    assert!(!conf::valid_token(&"x".repeat(conf::MAX_TOKEN_LEN + 1)));
    assert!(!conf::valid_token("has space1"));
    let c = conf::parse("address=a\ndebug_token=abcdefgh\n").unwrap();
    assert_eq!(c.debug_token, "abcdefgh");
    assert_eq!(conf::parse(&conf::serialize(&c)).unwrap().debug_token, "abcdefgh");
    assert_eq!(conf::parse("address=a\ndebug_token=off\n").unwrap().debug_token, "");
    assert!(conf::parse("address=a\ndebug_token=short\n").is_err());
    assert_eq!(conf::parse("address=a\n").unwrap().debug_token, "");
}

#[test]
fn the_debug_port_log_partition_and_fan_registers_are_editable_on_screen() {
    let c = base();
    let mut s = Setup::new(&c);
    assert_eq!(s.text_of("system/debug_port"), "off");
    assert_eq!(s.text_of("system/log_part"), "off");
    assert_eq!(s.text_of("mining/fan_ec"), "0x84:0x85");
    assert_eq!(s.edit("system/debug_port", "8080"), Ok(()));
    assert_eq!(s.edit("system/log_part", "81c60eff-03"), Ok(()));
    assert_eq!(s.edit("mining/fan_ec", "0x10:0x11"), Ok(()));
    let out = s.config().unwrap();
    assert_eq!(out.debug_port, 8080);
    assert_eq!(out.log_part.as_deref(), Some("81c60eff-03"));
    assert_eq!(out.fan_ec, Some((0x10, 0x11)));
    assert_eq!(s.edit("system/debug_port", "off"), Ok(()));
    assert_eq!(s.edit("system/log_part", "off"), Ok(()));
    assert_eq!(s.edit("mining/fan_ec", "off"), Ok(()));
    let out = s.config().unwrap();
    assert_eq!((out.debug_port, out.log_part, out.fan_ec), (0, None, None));
    assert!(s.edit("system/debug_port", "web").is_err());
    assert!(s.edit("system/log_part", "my usb").is_err());
    assert!(s.edit("mining/fan_ec", "fast").is_err());
}

#[test]
fn bad_values_are_refused_with_a_reason_and_change_nothing() {
    let c = base();
    let mut s = Setup::new(&c);
    for (path, bad) in [
        ("mining/threads", "lots"),
        ("mining/temp_max", "hot"),
        ("mining/temp_crit", ""),
        ("system/watchdog", "-5"),
        ("pool/pool", "host:notaport"),
        ("system/ntp", "host:notaport"),
        ("pool/address", ""),
        ("pool/address", "   "),
    ] {
        let before = s.text_of(path);
        let r = s.edit(path, bad);
        assert!(r.is_err(), "{path}={bad:?} should be refused");
        assert!(!r.unwrap_err().is_empty());
        assert_eq!(s.text_of(path), before, "{path}");
    }
    assert_eq!(s.config().unwrap(), c);
}

#[test]
fn toggles_update_the_config_and_the_model() {
    let c = base();
    let mut s = Setup::new(&c);
    for (path, key) in [("mining/full_mem", 0), ("mining/jit", 1), ("mining/thermal", 2)] {
        let was = match s.model().row(path).unwrap().kind {
            RowKind::Toggle(v) => v,
            _ => unreachable!(),
        };
        s.toggled(path, !was);
        assert_eq!(s.model().row(path).unwrap().kind, RowKind::Toggle(!was), "{path}");
        let cfg = s.config().unwrap();
        let now = [cfg.full_mem, cfg.jit, cfg.thermal][key];
        assert_eq!(now, !was, "{path}");
    }
}

#[test]
fn temperature_target_must_stay_below_the_stop_temperature() {
    let mut s = Setup::new(&base());
    assert!(s.edit("mining/temp_max", "99").is_err());
    assert!(s.edit("mining/temp_crit", "70").is_err());
    assert_eq!(s.text_of("mining/temp_max"), "80");
    assert_eq!(s.text_of("mining/temp_crit"), "95");
    assert_eq!(s.edit("mining/temp_crit", "100"), Ok(()));
    assert_eq!(s.edit("mining/temp_max", "99"), Ok(()));
}

#[test]
fn saved_text_is_small_enough_for_nvram() {
    let mut c = base();
    c.address = "x".repeat(MAX_FIELD_LEN);
    c.worker = "w".repeat(MAX_FIELD_LEN);
    c.sni = Some("s".repeat(MAX_FIELD_LEN));
    c.pool_host = "h".repeat(MAX_FIELD_LEN);
    assert!(conf::serialize(&c).len() <= MAX_SAVED_BYTES);
}

#[test]
fn model_text_values_are_in_sync_after_any_edit() {
    let mut s = Setup::new(&base());
    s.edit("pool/pool", "ws://10.1.1.1:9999").unwrap();
    assert_eq!(s.text_of("pool/pool"), "ws://10.1.1.1:9999");
    s.edit("system/ntp", "off").unwrap();
    assert_eq!(s.text_of("system/ntp"), "off");
    s.edit("system/ntp", "auto").unwrap();
    assert_eq!(s.text_of("system/ntp"), "auto");
    let _ = Value::Bool(true);
}
