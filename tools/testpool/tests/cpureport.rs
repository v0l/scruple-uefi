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
        misc_enable: None,
        perf_ctl: None,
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

#[test]
fn the_report_says_whether_the_bios_switched_turbo_or_speedstep_off_and_what_is_asked_for() {
    let raw = Raw { misc_enable: Some((1 << 38) | (1 << 16)), perf_ctl: Some(38 << 8), ..Raw::default() };
    let t = report(&raw);
    assert!(t.contains("turbo boost: disabled by the BIOS"), "{t}");
    assert!(t.contains("speedstep: enabled"), "{t}");
    assert!(t.contains("asked for by the control register: ratio 38 (3800 MHz)"), "{t}");
    let on = Raw { misc_enable: Some(1 << 16), ..Raw::default() };
    let t = report(&on);
    assert!(t.contains("turbo boost: allowed"), "{t}");
    let off = Raw { misc_enable: Some(0), ..Raw::default() };
    assert!(report(&off).contains("speedstep: disabled"), "{}", report(&off));
    assert!(!report(&Raw::default()).contains("turbo boost"));
}

#[test]
fn the_clock_card_shows_the_effective_clock_against_the_highest_the_cpu_allows() {
    let c = ClockReading { effective_mhz: 3792, top_mhz: Some(4700), base_mhz: Some(3800) };
    assert_eq!(clock_value(&c), "3792 MHz");
    assert_eq!(clock_hint(&c), "80% of 4700 MHz");
}

#[test]
fn the_hint_falls_back_to_the_base_clock_then_to_nothing_when_no_limit_is_known() {
    let base_only = ClockReading { effective_mhz: 3000, top_mhz: None, base_mhz: Some(3800) };
    assert_eq!(clock_hint(&base_only), "78% of base 3800 MHz");
    let none = ClockReading { effective_mhz: 3000, top_mhz: None, base_mhz: None };
    assert_eq!(clock_hint(&none), "");
    let zero = ClockReading { effective_mhz: 3000, top_mhz: Some(0), base_mhz: Some(0) };
    assert_eq!(clock_hint(&zero), "");
}

#[test]
fn without_a_top_clock_boosting_past_the_base_shows_above_one_hundred_percent() {
    let amd = ClockReading { effective_mhz: 3300, top_mhz: None, base_mhz: Some(2000) };
    assert_eq!(clock_hint(&amd), "165% of base 2000 MHz");
    assert_eq!(clock_value(&amd), "3300 MHz");
}

#[test]
fn a_clock_above_the_top_is_capped_at_one_hundred_percent() {
    let c = ClockReading { effective_mhz: 5200, top_mhz: Some(5100), base_mhz: Some(3800) };
    assert_eq!(clock_hint(&c), "100% of 5100 MHz");
}

#[test]
fn the_top_clock_is_the_highest_turbo_ratio_the_cpu_lists_and_never_below_the_base() {
    let raw = Raw { platform_info: Some(38 << 8), turbo_limits: Some(51 | (47u64 << 56)), ..Raw::default() };
    assert_eq!(top_and_base_mhz(&raw), (Some(5100), Some(3800)));
    let no_turbo = Raw { platform_info: Some(38 << 8), turbo_limits: Some(0), ..Raw::default() };
    assert_eq!(top_and_base_mhz(&no_turbo), (Some(3800), Some(3800)));
    assert_eq!(top_and_base_mhz(&Raw::default()), (None, None));
}

#[test]
fn the_counters_are_compared_with_the_previous_reading_and_survive_a_wrap() {
    let d = clocks_between((100, 200), (160, 300));
    assert_eq!((d.aperf, d.mperf), (60, 100));
    let wrapped = clocks_between((u64::MAX - 10, u64::MAX - 20), (5, 10));
    assert_eq!((wrapped.aperf, wrapped.mperf), (16, 31));
    assert_eq!(clocks_between((7, 7), (7, 7)).mperf, 0);
}

#[test]
fn a_meter_reading_from_two_samples_gives_the_average_clock_in_between() {
    let raw = Raw { platform_info: Some(38 << 8), turbo_limits: Some(51), tsc_hz: 3_800_000_000, clocks: Some(clocks_between((1_000, 5_000), (1_000 + 4_000, 5_000 + 5_000))), ..Raw::default() };
    let r = reading(&raw).unwrap();
    assert_eq!(r.effective_mhz, 3040);
    assert_eq!(clock_hint(&r), "59% of 5100 MHz");
    let idle = Raw { clocks: Some(clocks_between((1, 1), (1, 1))), ..raw };
    assert!(reading(&idle).is_none());
}

#[test]
fn measuring_needs_both_counters_and_a_tsc_rate() {
    let raw = Raw { platform_info: Some(38 << 8), tsc_hz: 3_800_000_000, clocks: Some(Clocks { aperf: 500, mperf: 1000 }), ..Raw::default() };
    let r = reading(&raw).unwrap();
    assert_eq!(r.effective_mhz, 1900);
    assert_eq!(r.base_mhz, Some(3800));
    assert!(reading(&Raw { clocks: None, ..raw }).is_none());
    assert!(reading(&Raw { tsc_hz: 0, ..raw }).is_none());
}
