#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/cpureport.rs"]
mod cpureport;

#[path = "../../../crates/scruple-uefi/src/turbo.rs"]
mod turbo;

use turbo::*;

const MISC_EIST: u64 = 1 << 16;
const MISC_TURBO_OFF: u64 = 1 << 38;
const BASE_38: u64 = 38 << 8;
const TURBO_51: u64 = 51 | (47u64 << 56);

#[test]
fn with_turbo_wanted_the_highest_listed_ratio_is_asked_for() {
    assert_eq!(plan(true, true, MISC_EIST, BASE_38, TURBO_51), Ok(Ask { ratio: 51, mhz: 5100 }));
}

#[test]
fn with_turbo_not_wanted_the_base_ratio_is_asked_for_so_switching_it_off_takes_effect() {
    assert_eq!(plan(false, true, MISC_EIST, BASE_38, TURBO_51), Ok(Ask { ratio: 38, mhz: 3800 }));
}

#[test]
fn a_bios_that_switched_turbo_off_is_reported_and_nothing_is_written() {
    assert_eq!(plan(true, true, MISC_EIST | MISC_TURBO_OFF, BASE_38, TURBO_51), Err(Skip::BiosTurboOff));
}

#[test]
fn without_speedstep_the_register_does_nothing_so_nothing_is_written() {
    assert_eq!(plan(true, true, 0, BASE_38, TURBO_51), Err(Skip::NoSpeedStep));
    assert_eq!(plan(true, false, MISC_EIST, BASE_38, TURBO_51), Err(Skip::NoSpeedStep));
}

#[test]
fn a_cpu_that_lists_no_turbo_ratio_is_left_alone() {
    assert_eq!(plan(true, true, MISC_EIST, BASE_38, 0), Err(Skip::NoTurboLimit));
    assert_eq!(plan(true, true, MISC_EIST, 0, 0), Err(Skip::NoTurboLimit));
}

#[test]
fn a_turbo_ratio_below_the_base_never_lowers_the_request() {
    assert_eq!(plan(true, true, MISC_EIST, 38 << 8, 30), Ok(Ask { ratio: 38, mhz: 3800 }));
}

#[test]
fn without_a_base_ratio_the_turbo_ratio_still_works() {
    assert_eq!(plan(true, true, MISC_EIST, 0, 47), Ok(Ask { ratio: 47, mhz: 4700 }));
    assert_eq!(plan(false, true, MISC_EIST, 0, 47), Err(Skip::NoTurboLimit));
}

#[test]
fn the_register_value_keeps_the_other_bits_and_clears_turbo_disengage() {
    let current = (1u64 << 32) | (0x12 << 16) | (38 << 8) | 0x05;
    let v = perf_ctl_with(current, 51);
    assert_eq!((v >> 8) & 0xff, 51);
    assert_eq!(v & 0xff, 0x05);
    assert_eq!((v >> 16) & 0xff, 0x12);
    assert_eq!(v & (1 << 32), 0);
}

#[test]
fn every_skip_has_a_short_reason_that_names_the_bios_where_it_helps() {
    for s in [Skip::BiosTurboOff, Skip::NoSpeedStep, Skip::NoTurboLimit] {
        let t = skip_text(&s);
        assert!(!t.is_empty() && t.len() <= 90, "{t}");
    }
    assert!(skip_text(&Skip::BiosTurboOff).contains("BIOS"));
    assert!(skip_text(&Skip::NoSpeedStep).contains("SpeedStep"));
}

#[test]
fn the_ask_reads_back_as_text() {
    assert_eq!(ask_text(&Ask { ratio: 51, mhz: 5100 }), "asking for ratio 51 (5100 MHz)");
}
