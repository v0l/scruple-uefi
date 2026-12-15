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
fn triangle_rises_then_falls() {
    assert_eq!(triangle_mc(60, 100, 10, 0), 60_000);
    assert_eq!(triangle_mc(60, 100, 10, 5), 80_000);
    assert_eq!(triangle_mc(60, 100, 10, 10), 100_000);
    assert_eq!(triangle_mc(60, 100, 10, 15), 80_000);
    assert_eq!(triangle_mc(60, 100, 10, 20), 60_000);
}

fn run(c: &mut Controller, reading_c: i32, seconds: u64, from_ms: &mut u64) -> Vec<usize> {
    let mut seen = vec![];
    for _ in 0..seconds {
        *from_ms += 1000;
        seen.push(c.update(Some(reading_c * 1000), *from_ms));
    }
    seen
}

#[test]
fn below_the_target_every_thread_keeps_running_for_ever() {
    let mut c = Controller::new(16, 80, 95);
    let mut t = 0;
    let seen = run(&mut c, 60, 600, &mut t);
    assert!(seen.iter().all(|a| *a == 16));
}

#[test]
fn going_over_the_target_waits_for_the_heat_to_soak_before_the_first_thread_goes() {
    let mut c = Controller::new(16, 80, 95);
    let mut t = 0;
    let seen = run(&mut c, 88, SOAK_MS / 1000, &mut t);
    assert!(seen.iter().all(|a| *a == 16), "dropped during the soak: {seen:?}");
    let after = run(&mut c, 88, 1, &mut t);
    assert_eq!(after, vec![15]);
}

#[test]
fn staying_over_the_target_sheds_one_thread_at_a_time_never_a_quarter_at_once() {
    let mut c = Controller::new(16, 80, 95);
    let mut t = 0;
    let seen = run(&mut c, 88, 200, &mut t);
    let mut last = 16;
    for a in &seen {
        assert!(last - *a <= 1, "dropped from {last} to {a}");
        last = *a;
    }
    assert!(*seen.last().unwrap() < 16);
    assert!(*seen.last().unwrap() >= 1);
}

#[test]
fn the_pace_down_is_one_thread_per_interval() {
    let mut c = Controller::new(16, 80, 95);
    let mut t = 0;
    run(&mut c, 88, SOAK_MS / 1000 + 1, &mut t);
    assert_eq!(c.active(), 15);
    run(&mut c, 88, DOWN_MS / 1000 - 1, &mut t);
    assert_eq!(c.active(), 15);
    run(&mut c, 88, 1, &mut t);
    assert_eq!(c.active(), 14);
}

#[test]
fn a_hot_cpu_never_goes_below_one_thread_until_the_critical_limit() {
    let mut c = Controller::new(4, 80, 95);
    let mut t = 0;
    let seen = run(&mut c, 94, 2000, &mut t);
    assert_eq!(*seen.last().unwrap(), 1);
    assert!(seen.iter().all(|a| *a >= 1));
}

#[test]
fn the_critical_temperature_stops_everything_at_once() {
    let mut c = Controller::new(16, 80, 95);
    assert_eq!(c.update(Some(95_000), 1000), 0);
    assert_eq!(c.update(Some(99_000), 2000), 0);
}

#[test]
fn after_a_critical_stop_threads_come_back_one_at_a_time_once_it_is_cool_enough() {
    let mut c = Controller::new(8, 80, 95);
    let mut t = 0;
    c.update(Some(96_000), 1000);
    t += 1000;
    assert_eq!(c.active(), 0);
    let warm = run(&mut c, 79, 120, &mut t);
    assert!(warm.iter().all(|a| *a == 0), "restarted while still within three degrees of the target: {warm:?}");
    let cool = run(&mut c, 70, 700, &mut t);
    let mut last = 0;
    for a in &cool {
        assert!(*a <= last + 1, "jumped from {last} to {a}");
        last = *a;
    }
    assert_eq!(*cool.last().unwrap(), 8);
}

#[test]
fn between_the_band_and_the_target_nothing_changes() {
    let mut c = Controller::new(8, 80, 95);
    let mut t = 0;
    run(&mut c, 88, 120, &mut t);
    let held = c.active();
    assert!(held < 8);
    let seen = run(&mut c, 78, 300, &mut t);
    assert!(seen.iter().all(|a| *a == held), "moved inside the dead band: {seen:?}");
}

#[test]
fn the_pace_up_is_slower_than_the_pace_down() {
    assert!(UP_MS > DOWN_MS);
    let mut c = Controller::new(16, 80, 95);
    let mut t = 0;
    run(&mut c, 88, 400, &mut t);
    let low = c.active();
    assert!(low <= 14, "{low}");
    let mut steps = Vec::new();
    let mut last = low;
    for _ in 0..(UP_MS / 1000) * 3 + 2 {
        let a = run(&mut c, 60, 1, &mut t)[0];
        if a != last {
            steps.push((t, a));
            last = a;
        }
    }
    assert_eq!(steps.len(), 3, "{steps:?}");
    for pair in steps.windows(2) {
        assert_eq!(pair[1].0 - pair[0].0, UP_MS, "{steps:?}");
        assert_eq!(pair[1].1, pair[0].1 + 1);
    }
}

#[test]
fn a_missing_reading_changes_nothing() {
    let mut c = Controller::new(8, 80, 95);
    let mut t = 0;
    run(&mut c, 88, 120, &mut t);
    let a = c.active();
    assert_eq!(c.update(None, t + 1000), a);
}

#[test]
fn a_monitor_only_controller_never_sheds_threads_whatever_the_reading() {
    let mut c = Controller::new(16, 80, 95).monitor_only();
    assert!(!c.enforcing());
    for (i, mc) in [60_000, 90_000, 99_000, 120_000].into_iter().enumerate() {
        assert_eq!(c.update(Some(mc), 100_000 * (i as u64 + 1)), 16);
    }
    assert!(Controller::new(16, 80, 95).enforcing());
}

fn settle(total: usize, target_c: i32, crit_c: i32, k_mc_per_thread: i32, base_mc: i32) -> (i32, usize, i32, Vec<usize>) {
    let mut c = Controller::new(total, target_c, crit_c);
    let mut temp_mc = 40_000i32;
    let mut worst = 0;
    let mut now = 0u64;
    let mut trace = vec![];
    for _ in 0..3600 {
        now += 1000;
        let goal = base_mc + c.active() as i32 * k_mc_per_thread;
        temp_mc += (goal - temp_mc) / 20;
        worst = worst.max(temp_mc);
        trace.push(c.update(Some(temp_mc), now));
    }
    (temp_mc, c.active(), worst, trace)
}

#[test]
fn a_laptop_that_runs_hot_settles_near_the_target_with_most_threads_still_working() {
    let (temp, active, worst, trace) = settle(16, 80, 95, 3_000, 40_000);
    assert!((74_000..=82_000).contains(&temp), "settled at {temp}");
    assert!(active >= 8, "only {active} threads");
    assert!(worst < 95_000, "reached {worst}");
    assert!(trace.iter().all(|a| *a >= 1), "stopped completely");
    let late = &trace[trace.len() - 600..];
    let changes = late.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes <= 4, "kept hunting, {changes} changes in the last ten minutes");
}

#[test]
fn a_cooler_that_cannot_hold_the_target_even_at_one_thread_hits_the_stop_and_comes_back_slowly() {
    let (_, _, worst, trace) = settle(16, 80, 95, 4_500, 40_000);
    assert!(worst >= 95_000, "the plant should have reached the stop limit");
    assert!(trace.iter().any(|a| *a == 0));
    let mut last = trace[0];
    let mut resumed = false;
    for a in &trace {
        if *a > 0 && last == 0 {
            resumed = true;
            assert_eq!(*a, 1, "resumed with {a} threads at once");
        }
        last = *a;
    }
    assert!(resumed);
}

#[test]
fn a_machine_that_stays_under_the_target_at_full_load_never_loses_a_thread() {
    let (temp, active, _, trace) = settle(16, 80, 95, 2_000, 40_000);
    assert!(temp < 80_000);
    assert_eq!(active, 16);
    assert!(trace.iter().all(|a| *a == 16));
}

#[test]
fn a_very_weak_cooler_settles_on_few_threads_but_not_on_zero() {
    let (_, active, worst, _) = settle(16, 80, 95, 9_000, 50_000);
    assert!(active >= 1);
    assert!(worst < 95_000 || active >= 1);
}

#[test]
fn the_target_is_never_above_the_stop_temperature() {
    let mut c = Controller::new(4, 90, 80);
    let mut t = 0;
    let seen = run(&mut c, 85, 100, &mut t);
    assert!(seen.iter().all(|a| *a == 4 || *a == 0), "{seen:?}");
}
