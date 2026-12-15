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
fn the_hashrate_line_names_the_threads_that_are_running_and_how_many_exist() {
    assert_eq!(
        hashrate_line(3249, 8, 16, 97875, true, Some(60_400)),
        "hashrate 3249 H/s on 8 of 16 threads total 97875 mode full temp 60C"
    );
    assert_eq!(
        hashrate_line(5600, 12, 12, 1, false, None),
        "hashrate 5600 H/s on 12 threads total 1 mode light temp n/a"
    );
    assert!(!hashrate_line(1, 1, 4, 1, true, None).contains("cores"));
    assert_eq!(hashrate_line(29, 1, 1, 503, false, Some(61_000)), "hashrate 29 H/s on 1 thread total 503 mode light temp 61C");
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
    assert_eq!(rows_for(700.0), 2);
    assert!(rows_for(1100.0) > rows_for(900.0));
    assert_eq!(rows_for(100_000.0), MAX_ROWS);
}

#[test]
fn the_design_canvas_is_large_so_the_text_is_small_and_more_fits() {
    assert!(DESIGN_HEIGHT_DP >= 1000.0);
    assert!(MIN_WIDTH_DP >= 1200.0);
}

#[test]
fn a_full_hd_screen_is_drawn_at_scale_one_and_shows_more_rows_than_the_old_canvas_did() {
    let factor = |w: f32, h: f32, design: f32, min_w: f32| (h / design).min(w / min_w);
    let old = factor(1920.0, 1080.0, 800.0, 1100.0);
    let now = factor(1920.0, 1080.0, DESIGN_HEIGHT_DP, MIN_WIDTH_DP);
    assert!(now < old, "{now} should be smaller than {old}");
    assert!((now - 1.0).abs() < 0.01, "{now}");
    let rows = |h: f32, f: f32| rows_for(h / f);
    assert!(rows(1080.0, now) > rows(1080.0, old), "{} vs {}", rows(1080.0, now), rows(1080.0, old));
}

#[test]
fn small_and_large_screens_keep_the_same_layout_in_dp_so_nothing_is_cut_off() {
    for (w, h) in [(1280.0f32, 720.0f32), (1366.0, 768.0), (1920.0, 1080.0), (2560.0, 1440.0), (3840.0, 2160.0)] {
        let f = (h / DESIGN_HEIGHT_DP).min(w / MIN_WIDTH_DP);
        assert!(f > 0.3, "{w}x{h} {f}");
        let (wdp, hdp) = (w / f, h / f);
        assert!(wdp >= MIN_WIDTH_DP - 0.5 && hdp >= DESIGN_HEIGHT_DP - 0.5, "{w}x{h} gives {wdp}x{hdp}");
    }
}

#[test]
fn the_rows_for_every_supported_height_never_exceed_what_the_snapshot_keeps() {
    for h in (300..4000).step_by(50) {
        let rows = rows_for(h as f32);
        assert!((2..=MAX_ROWS).contains(&rows), "height {h} gave {rows}");
    }
}
