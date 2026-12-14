#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-os/src/conf.rs"]
mod conf;

#[path = "../../../crates/scruple-os/src/sntp.rs"]
mod sntp;

#[path = "../../../crates/scruple-os/src/setup.rs"]
mod setup;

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
    let text = conf::serialize(&c);
    assert_eq!(conf::parse(&text).unwrap(), c);
}

#[test]
fn serialize_roundtrips_the_defaults_with_an_address() {
    let mut c = conf::Config::default();
    c.address = "xsl1zzz".into();
    assert_eq!(conf::parse(&conf::serialize(&c)).unwrap(), c);
    let mut off = c.clone();
    off.ntp = sntp::NtpSetting::Off;
    assert_eq!(conf::parse(&conf::serialize(&off)).unwrap(), off);
    let mut auto = c;
    auto.ntp = sntp::NtpSetting::Auto;
    assert_eq!(conf::parse(&conf::serialize(&auto)).unwrap(), auto);
}

#[test]
fn every_field_has_a_row_and_each_row_reads_what_it_wrote() {
    let c = base();
    let mut form = Form::new(&c);
    assert!(form.rows().len() >= 12);
    for i in 0..form.rows().len() {
        let shown = form.value(i);
        form.begin_edit(i);
        form.clear_edit();
        form.type_text(&shown);
        assert_eq!(form.commit(), Ok(()), "row {} ({})", i, form.rows()[i].label);
        assert_eq!(form.value(i), shown, "row {}", i);
    }
    assert_eq!(form.config().unwrap(), c);
}

#[test]
fn editing_the_address_changes_only_the_address() {
    let c = base();
    let mut form = Form::new(&c);
    let i = form.index_of("address").unwrap();
    form.begin_edit(i);
    form.clear_edit();
    form.type_text("xsl1new");
    assert_eq!(form.commit(), Ok(()));
    let out = form.config().unwrap();
    assert_eq!(out.address, "xsl1new");
    assert_eq!(out.worker, c.worker);
    assert_eq!(out.pool_host, c.pool_host);
}

#[test]
fn bad_values_are_refused_with_a_reason_and_leave_the_form_unchanged() {
    let c = base();
    let mut form = Form::new(&c);
    for (key, bad) in [
        ("threads", "lots"),
        ("temp_max", "hot"),
        ("temp_crit", ""),
        ("watchdog", "-5"),
        ("pool", "host:notaport"),
        ("ntp", "host:notaport"),
        ("address", ""),
    ] {
        let i = form.index_of(key).unwrap();
        let before = form.value(i);
        form.begin_edit(i);
        form.clear_edit();
        form.type_text(bad);
        let r = form.commit();
        assert!(r.is_err(), "{key}={bad:?} should be refused");
        assert!(!r.unwrap_err().is_empty());
        assert_eq!(form.value(i), before, "{key} changed after a refused edit");
    }
    assert_eq!(form.config().unwrap(), c);
}

#[test]
fn toggles_flip_without_typing() {
    let c = base();
    let mut form = Form::new(&c);
    for key in ["full_mem", "jit", "thermal"] {
        let i = form.index_of(key).unwrap();
        assert!(form.rows()[i].toggle, "{key}");
        let before = form.value(i);
        form.toggle(i);
        assert_ne!(form.value(i), before, "{key}");
        form.toggle(i);
        assert_eq!(form.value(i), before, "{key}");
    }
}

#[test]
fn temperature_limit_must_stay_below_the_stop_temperature() {
    let c = base();
    let mut form = Form::new(&c);
    let max = form.index_of("temp_max").unwrap();
    form.begin_edit(max);
    form.clear_edit();
    form.type_text("99");
    assert!(form.commit().is_err());
    let crit = form.index_of("temp_crit").unwrap();
    form.begin_edit(crit);
    form.clear_edit();
    form.type_text("70");
    assert!(form.commit().is_err());
}

#[test]
fn backspace_and_cancel_behave() {
    let c = base();
    let mut form = Form::new(&c);
    let i = form.index_of("worker").unwrap();
    form.begin_edit(i);
    form.clear_edit();
    form.type_text("rig");
    form.type_text("x");
    form.backspace();
    form.backspace();
    form.type_text("ab");
    assert_eq!(form.commit(), Ok(()));
    assert_eq!(form.value(i), "riab");
    form.begin_edit(i);
    form.clear_edit();
    form.type_text("zzz");
    form.cancel_edit();
    assert_eq!(form.value(i), "riab");
}

#[test]
fn unprintable_keys_and_overlong_input_are_ignored() {
    let c = base();
    let mut form = Form::new(&c);
    let i = form.index_of("worker").unwrap();
    form.begin_edit(i);
    form.clear_edit();
    form.type_text("a\nb\tc\u{7}d");
    assert_eq!(form.commit(), Ok(()));
    assert_eq!(form.value(i), "abcd");
    form.begin_edit(i);
    form.clear_edit();
    form.type_text(&"x".repeat(500));
    assert_eq!(form.commit(), Ok(()));
    assert!(form.value(i).len() <= MAX_FIELD_LEN);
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
fn editing_starts_from_the_current_value() {
    let c = base();
    let mut form = Form::new(&c);
    let i = form.index_of("worker").unwrap();
    form.begin_edit(i);
    assert_eq!(form.buffer(), "rig");
    form.type_text("2");
    assert_eq!(form.commit(), Ok(()));
    assert_eq!(form.value(i), "rig2");
}

#[test]
fn navigation_wraps_and_clamps() {
    let c = base();
    let mut form = Form::new(&c);
    let n = form.rows().len();
    assert_eq!(form.selected(), 0);
    form.up();
    assert_eq!(form.selected(), n - 1);
    form.down();
    assert_eq!(form.selected(), 0);
    form.down();
    assert_eq!(form.selected(), 1);
}
