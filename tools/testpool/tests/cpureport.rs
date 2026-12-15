#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/cpureport.rs"]
mod cpureport;

use cpureport::*;

#[test]
fn the_effective_clock_is_the_tsc_scaled_by_the_actual_over_reference_cycles() {
    assert_eq!(effective_mhz(3_800_000_000, &Clocks { aperf: 1000, mperf: 1000 }), Some(3800));
    assert_eq!(effective_mhz(3_800_000_000, &Clocks { aperf: 500, mperf: 1000 }), Some(1900));
    assert_eq!(effective_mhz(3_800_000_000, &Clocks { aperf: 1000, mperf: 0 }), None);
    assert_eq!(effective_mhz(3_800_000_000, &Clocks { aperf: u64::MAX / 2, mperf: u64::MAX / 2 }), Some(3800));
}

#[test]
fn a_report_names_every_limit_that_can_hold_the_clock_down() {
    let raw = Raw {
        platform_info: Some(38 << 8),
        perf_status: Some(8 << 8),
        turbo_limits: Some(51 | (47u64 << 56)),
        therm_status: Some((1 << 31) | (58 << 16)),
        pkg_therm_status: Some((1 << 31) | (57 << 16)),
        temp_target: Some(100 << 16),
        hwp_enable: Some(1),
        hwp_cap: Some(51 | (38 << 8) | (8 << 16) | (8 << 24)),
        hwp_request: Some(8 | (8 << 8) | (255 << 24)),
        clocks: Some(Clocks { aperf: 210, mperf: 1000 }),
        tsc_hz: 3_800_000_000,
    };
    let t = report(&raw);
    for want in [
        "base clock: ratio 38 (3800 MHz)",
        "requested now (perf status): ratio 8 (800 MHz)",
        "turbo limit, 1 core active: ratio 51",
        "hardware p-states: on",
        "request: min 8 max 8",
        "core 0 sensor",
        "so 42 C",
        "package sensor: 43 C",
        "effective clock of the boot core while mining: 798 MHz",
    ] {
        assert!(t.contains(want), "missing {want:?} in\n{t}");
    }
}

#[test]
fn a_cpu_with_nothing_readable_still_gives_a_report_that_says_so() {
    let t = report(&Raw::default());
    assert!(t.contains("hardware p-states: not supported"), "{t}");
    assert!(t.contains("effective clock: not measurable"), "{t}");
    assert!(!t.contains("ratio"), "{t}");
}

#[test]
fn an_unset_temperature_target_means_a_hundred_degree_limit() {
    let raw = Raw { therm_status: Some((1 << 31) | (60 << 16)), ..Raw::default() };
    assert!(report(&raw).contains("so 40 C (tjmax 100)"));
}
