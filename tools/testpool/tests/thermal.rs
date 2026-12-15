#![allow(dead_code)]

#[path = "../../../crates/scruple-uefi/src/thermal.rs"]
mod thermal;

use thermal::*;

#[test]
fn amd_tctl_matches_the_kernel_formula() {
    assert_eq!(amd_decode(0x1B40_0000), Some(((0x1B40_0000u32 >> 21) as i32) * 125));
    assert_eq!(amd_decode(70 * 8 << 21), Some(70_000));
    assert_eq!(amd_decode((70 * 8 << 21) | (1 << 19)), Some(21_000));
    assert_eq!(amd_decode(0xFFFF_FFFF), None);
    assert_eq!(amd_decode(0), Some(0));
}

#[test]
fn intel_readout_counts_down_from_tjmax() {
    let status = (1u64 << 31) | (30u64 << 16);
    assert_eq!(intel_decode(status, 100), Some(70_000));
    assert_eq!(intel_decode(30u64 << 16, 100), None);
    assert_eq!(intel_tjmax(100u64 << 16), 100);
    assert_eq!(intel_tjmax(0), 100);
    assert_eq!(intel_tjmax(105u64 << 16), 105);
}

#[test]
fn implausible_readings_are_dropped() {
    assert_eq!(plausible(200_000), None);
    assert_eq!(plausible(-40_000), None);
    assert_eq!(plausible(65_000), Some(65_000));
    assert_eq!(amd_decode(0x7FF << 21), None);
}

#[test]
fn cool_cpu_keeps_every_thread() {
    let mut c = Controller::new(16, 85, 95);
    for _ in 0..20 {
        assert_eq!(c.update(Some(60_000)), 16);
    }
}

#[test]
fn a_monitor_only_controller_never_sheds_threads_whatever_the_reading() {
    let mut c = Controller::new(16, 85, 95).monitor_only();
    assert!(!c.enforcing());
    for mc in [60_000, 90_000, 99_000, 120_000] {
        assert_eq!(c.update(Some(mc)), 16);
    }
    assert_eq!(c.active(), 16);
    assert!(Controller::new(16, 85, 95).enforcing());
}

#[test]
fn hot_cpu_sheds_threads_but_keeps_one() {
    let mut c = Controller::new(16, 85, 95);
    let mut seen = vec![];
    for _ in 0..6 {
        seen.push(c.update(Some(90_000)));
    }
    assert_eq!(seen, vec![12, 8, 4, 1, 1, 1]);
}

#[test]
fn critical_temperature_stops_all_threads() {
    let mut c = Controller::new(16, 85, 95);
    assert_eq!(c.update(Some(95_000)), 0);
    assert_eq!(c.update(Some(99_000)), 0);
}

#[test]
fn recovery_waits_for_the_hysteresis_band() {
    let mut c = Controller::new(8, 85, 95);
    c.update(Some(96_000));
    assert_eq!(c.active(), 0);
    assert_eq!(c.update(Some(83_000)), 0);
    assert_eq!(c.update(Some(80_000)), 0);
    assert_eq!(c.update(Some(79_000)), 1);
    assert_eq!(c.update(Some(79_000)), 2);
    assert_eq!(c.update(Some(82_000)), 2);
}

#[test]
fn missing_reading_changes_nothing() {
    let mut c = Controller::new(8, 85, 95);
    c.update(Some(90_000));
    let a = c.active();
    assert_eq!(c.update(None), a);
}

#[test]
fn simulated_laptop_settles_below_the_limit() {
    let total = 16usize;
    let mut c = Controller::new(total, 85, 95);
    let mut temp_mc = 50_000i32;
    let mut worst = 0;
    for _ in 0..600 {
        let active = c.active() as i32;
        let target = 40_000 + active * 4_500;
        temp_mc += (target - temp_mc) / 4;
        worst = worst.max(temp_mc);
        c.update(Some(temp_mc));
    }
    assert!(worst < 95_000, "reached {worst}");
    assert!(temp_mc <= 86_000, "settled at {temp_mc}");
    assert!(c.active() >= 8, "only {} threads", c.active());
}

#[test]
fn triangle_rises_then_falls() {
    assert_eq!(triangle_mc(60, 100, 10, 0), 60_000);
    assert_eq!(triangle_mc(60, 100, 10, 5), 80_000);
    assert_eq!(triangle_mc(60, 100, 10, 10), 100_000);
    assert_eq!(triangle_mc(60, 100, 10, 15), 80_000);
    assert_eq!(triangle_mc(60, 100, 10, 20), 60_000);
}

#[test]
fn threshold_order_is_enforced() {
    let mut c = Controller::new(4, 90, 80);
    assert_eq!(c.update(Some(85_000)), 4);
}
