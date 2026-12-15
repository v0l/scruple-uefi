#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/stats.rs"]
mod stats;

use stats::*;

fn share(accepted: bool, block: bool) -> ShareEntry {
    ShareEntry {
        at_secs: 5,
        accepted,
        block,
        difficulty: 100,
        reason: alloc::string::String::new(),
    }
}

#[test]
fn the_share_list_keeps_only_the_newest_entries_and_counts_every_one() {
    let mut s = Stats::new();
    for i in 0..(SHARES_KEPT + 15) {
        let mut e = share(i % 5 != 0, false);
        e.at_secs = i as u64;
        s.record_share(e);
    }
    assert_eq!(s.shares.len(), SHARES_KEPT);
    assert_eq!(s.shares.front().unwrap().at_secs, (SHARES_KEPT + 14) as u64);
    assert_eq!(s.accepted + s.rejected, (SHARES_KEPT + 15) as u64);
    assert_eq!(s.rejected, 11);
}

#[test]
fn a_block_is_counted_separately_from_accepted_shares() {
    let mut s = Stats::new();
    s.record_share(share(true, true));
    s.record_share(share(true, false));
    assert_eq!((s.accepted, s.blocks), (2, 1));
}

#[test]
fn the_log_is_bounded_and_returns_the_newest_lines_in_order() {
    let mut s = Stats::new();
    for i in 0..(LOG_LINES + 30) {
        s.push_log(&alloc::format!("line {i}"));
    }
    assert_eq!(s.log.len(), LOG_LINES);
    let last = s.last_log(3);
    assert_eq!(last, ["line 227", "line 228", "line 229"]);
    assert_eq!(s.last_log(1000).len(), LOG_LINES);
}

#[test]
fn the_graph_window_is_thirty_minutes() {
    assert_eq!(WINDOW_SECS, 30 * 60);
    assert_eq!(WINDOW_SECS, SAMPLE_SECS * SERIES_LEN as u64);
}

#[test]
fn samples_between_two_graph_points_are_averaged_into_one_point() {
    let mut s = Stats::new();
    s.active = 4;
    s.sample(100.0, 0);
    s.sample(300.0, 4);
    s.sample(200.0, 8);
    s.sample(600.0, 10);
    assert_eq!(s.hashrate.ordered(), [100.0, 366.66666]);
    assert_eq!(s.threads.ordered(), [4.0, 4.0]);
}

#[test]
fn the_best_hashrate_sees_every_sample_not_only_the_pushed_ones() {
    let mut s = Stats::new();
    s.sample(100.0, 0);
    s.sample(900.0, 3);
    s.sample(200.0, 11);
    assert_eq!(s.best_hashrate(), 900.0);
}

#[test]
fn one_graph_point_is_added_per_ten_seconds_however_often_samples_arrive() {
    let mut s = Stats::new();
    for t in 0..600u64 {
        s.sample(50.0, t);
    }
    assert_eq!(s.hashrate.ordered().len(), 60);
    assert_eq!(s.current_hashrate(), 50.0);
    assert_eq!(s.average_hashrate(), 50.0);
}

#[test]
fn temperature_and_fan_series_only_grow_when_a_reading_exists() {
    let mut s = Stats::new();
    s.sample(1.0, 0);
    assert!(s.temp.ordered().is_empty());
    assert!(s.fan.ordered().is_empty());
    s.temp_c = Some(61.5);
    s.fan_rpm = Some(3200);
    s.sample(1.0, 10);
    assert_eq!(s.temp.ordered(), [61.5]);
    assert_eq!(s.fan.ordered(), [3200.0]);
}

#[test]
fn the_series_never_grow_past_the_thirty_minute_window() {
    let mut s = Stats::new();
    for i in 0..(SERIES_LEN as u64 * 3) {
        s.sample(i as f32, i * SAMPLE_SECS);
    }
    assert_eq!(s.hashrate.ordered().len(), SERIES_LEN);
    assert_eq!(s.current_hashrate(), (SERIES_LEN * 3 - 1) as f32);
}

#[test]
fn say_reaches_the_shared_log_and_the_outbox_when_the_console_is_off() {
    set_console(false);
    emit("first");
    emit("second");
    let out = drain_outbox();
    assert!(out.contains(&"first".into()) && out.contains(&"second".into()));
    let lines = with(|s| s.last_log(2).iter().map(|l| l.to_string()).collect::<Vec<_>>()).unwrap();
    assert_eq!(lines, ["first", "second"]);
    assert!(drain_outbox().is_empty());
    set_console(true);
}
