#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/stats.rs"]
mod stats;

#[path = "../../../crates/scruple-uefi/src/dash_text.rs"]
mod dash_text;

use dash_text::*;
use stats::ShareEntry;

fn entry(accepted: bool, block: bool, reason: &str) -> ShareEntry {
    ShareEntry { at_secs: 1000, accepted, block, difficulty: 7, reason: reason.into() }
}

#[test]
fn hashrates_switch_unit_at_a_thousand_and_a_million() {
    assert_eq!(rate_text(0.0), "0 H/s");
    assert_eq!(rate_text(999.4), "999 H/s");
    assert_eq!(rate_text(1_000.0), "1.00 kH/s");
    assert_eq!(rate_text(3_810.0), "3.81 kH/s");
    assert_eq!(rate_text(2_500_000.0), "2.50 MH/s");
}

#[test]
fn durations_show_the_two_or_three_largest_units() {
    assert_eq!(duration_text(0), "0m 0s");
    assert_eq!(duration_text(75), "1m 15s");
    assert_eq!(duration_text(3_725), "1h 2m 5s");
    assert_eq!(duration_text(90_061), "1d 1h 1m");
}

#[test]
fn the_clock_wraps_at_midnight() {
    assert_eq!(clock_text(0), "00:00:00");
    assert_eq!(clock_text(86_399), "23:59:59");
    assert_eq!(clock_text(86_400 + 3_661), "01:01:01");
}

#[test]
fn long_addresses_are_shortened_and_short_ones_kept() {
    assert_eq!(short_address("xsl1abc"), "xsl1abc");
    let long = "xsl1pgpd4yaxrw59n46mqzqm4mautvp4mkdlsylaql42036lvjyzc3suq4qrh98";
    assert_eq!(short_address(long), "xsl1pgpd4y...qrh98".replace("qrh98", &long[long.len() - 6..]));
    assert_eq!(short_address("é".repeat(30).as_str()), "é".repeat(30));
}

#[test]
fn a_share_line_names_the_verdict_age_difficulty_and_reason() {
    assert_eq!(share_line(&entry(true, false, ""), 1005), "0m 5s ago  accepted  diff 7");
    assert_eq!(share_line(&entry(false, false, "stale"), 1065), "1m 5s ago  rejected  diff 7 (stale)");
    assert_eq!(share_line(&entry(true, true, ""), 1000), "0m 0s ago  BLOCK  diff 7");
}

#[test]
fn a_share_from_the_future_does_not_underflow() {
    assert_eq!(share_line(&entry(true, false, ""), 10), "0m 0s ago  accepted  diff 7");
}

#[test]
fn the_log_row_count_follows_the_screen_height_within_its_limits() {
    assert_eq!(rows_for(0.0), 2);
    assert_eq!(rows_for(600.0), 2);
    assert!(rows_for(1100.0) > rows_for(900.0));
    assert_eq!(rows_for(100_000.0), MAX_ROWS);
}

#[test]
fn the_rows_for_every_supported_height_never_exceed_what_the_snapshot_keeps() {
    for h in (300..4000).step_by(50) {
        let rows = rows_for(h as f32);
        assert!((2..=MAX_ROWS).contains(&rows), "height {h} gave {rows}");
    }
}
