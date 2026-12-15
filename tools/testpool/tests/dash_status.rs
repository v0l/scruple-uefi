#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/stats.rs"]
mod stats;

#[path = "../../../crates/scruple-uefi/src/dash_text.rs"]
mod dash_text;

#[path = "../../../crates/scruple-uefi/src/dash_status.rs"]
mod dash_status;

use dash_status::*;
use stats::ShareEntry;

fn entry(accepted: bool, block: bool, reason: &str) -> ShareEntry {
    ShareEntry { at_secs: 1000, accepted, block, difficulty: 65536, reason: reason.into() }
}

#[test]
fn the_pool_phase_is_green_only_while_mining_and_red_on_failure_words() {
    assert_eq!(phase_level("mining"), Level::Good);
    assert_eq!(phase_level("Mining"), Level::Good);
    assert_eq!(phase_level("tls handshake"), Level::Warn);
    assert_eq!(phase_level("waiting to connect"), Level::Warn);
    assert_eq!(phase_level("connection failed"), Level::Bad);
    assert_eq!(phase_level("stopped, too hot"), Level::Bad);
    assert_eq!(phase_level(""), Level::Idle);
}

#[test]
fn the_temperature_level_follows_the_target_and_the_stop_limit() {
    assert_eq!(temp_level(None, 80, 95), Level::Idle);
    assert_eq!(temp_level(Some(60.0), 80, 95), Level::Good);
    assert_eq!(temp_level(Some(80.0), 80, 95), Level::Good);
    assert_eq!(temp_level(Some(81.0), 80, 95), Level::Warn);
    assert_eq!(temp_level(Some(95.0), 80, 95), Level::Bad);
    assert_eq!(temp_level(Some(120.0), 80, 95), Level::Bad);
}

#[test]
fn every_fraction_stays_between_zero_and_one_for_any_input() {
    for t in [-20.0f32, 0.0, 40.0, 95.0, 300.0] {
        for crit in [0, 1, 95, 110] {
            let f = temp_fraction(Some(t), crit);
            assert!((0.0..=1.0).contains(&f), "{t} {crit} {f}");
        }
    }
    assert_eq!(temp_fraction(None, 95), 0.0);
    assert_eq!(rate_fraction(5.0, 0.0), 0.0);
    assert_eq!(rate_fraction(10.0, 5.0), 1.0);
    assert!((rate_fraction(2.0, 4.0) - 0.5).abs() < 1e-6);
    assert_eq!(thread_fraction(8, 16), 0.5);
    assert_eq!(thread_fraction(3, 0), 0.0);
    assert_eq!(thread_fraction(20, 16), 1.0);
}

#[test]
fn the_share_card_is_amber_for_a_few_rejects_and_red_when_many_fail() {
    assert_eq!(share_level(0, 0), Level::Idle);
    assert_eq!(share_level(100, 0), Level::Good);
    assert_eq!(share_level(100, 5), Level::Warn);
    assert_eq!(share_level(100, 6), Level::Bad);
    assert_eq!(share_level(0, 1), Level::Bad);
}

#[test]
fn a_share_row_shows_a_verdict_badge_and_the_age_difficulty_and_reason() {
    assert_eq!(share_badge(&entry(true, false, "")), ("OK", Level::Good));
    assert_eq!(share_badge(&entry(true, true, "")), ("BLOCK", Level::Good));
    assert_eq!(share_badge(&entry(false, false, "stale")), ("REJECTED", Level::Bad));
    assert_eq!(share_detail(&entry(true, false, ""), 1065), "1m 5s ago  diff 65536");
    assert_eq!(share_detail(&entry(false, false, "stale"), 1005), "0m 5s ago  diff 65536  stale");
    assert_eq!(share_detail(&entry(true, false, ""), 10), "0m 0s ago  diff 65536");
}

#[test]
fn the_colours_are_distinct_hex_values_the_badge_treats_as_a_tint() {
    let all = [GOOD, WARN, BAD, IDLE];
    for (i, a) in all.iter().enumerate() {
        assert!(*a >= 1 && *a <= 0xFFFFFF);
        for b in &all[i + 1..] {
            assert_ne!(a, b);
        }
    }
    assert_eq!(Level::Good.rgb(), GOOD);
    assert_eq!(Level::Bad.rgb(), BAD);
}

#[test]
fn event_lines_are_graded_by_what_they_say() {
    assert_eq!(event_level("share ack accepted=false reason=stale"), Level::Bad);
    assert_eq!(event_level("tls: handshake failed"), Level::Bad);
    assert_eq!(event_level("thermal: Some(86000) mC, mining threads 16 -> 15 of 16"), Level::Warn);
    assert_eq!(event_level("dhcp: lost lease"), Level::Warn);
    assert_eq!(event_level("share ack accepted=true block=false reason=None"), Level::Good);
    assert_eq!(event_level("share found nonce=5 hash=00ff"), Level::Good);
    assert_eq!(event_level("hashrate 3750 H/s on 16 threads"), Level::Idle);
}
