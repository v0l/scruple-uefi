#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/redraw.rs"]
mod redraw;

use alloc::string::String;
use redraw::{dashboard_wake, Watch};

#[derive(Clone, PartialEq)]
struct Shown {
    status: String,
    hps: f32,
    uptime: u64,
    log: alloc::vec::Vec<String>,
}

fn shown() -> Shown {
    Shown { status: "mining".into(), hps: 3800.0, uptime: 12, log: alloc::vec!["pool: connected".into()] }
}

fn draws_over(watch: &mut Watch<Shown>, polls: usize, value: &Shown) -> usize {
    let mut draws = 0;
    for _ in 0..polls {
        watch.observe(value.clone());
        if watch.take() {
            draws += 1;
        }
    }
    draws
}

#[test]
fn a_still_dashboard_draws_once_and_then_idles() {
    let mut w = Watch::new();
    assert_eq!(draws_over(&mut w, 400, &shown()), 1);
}

#[test]
fn a_new_step_name_repaints_at_once() {
    let mut w = Watch::new();
    draws_over(&mut w, 10, &shown());
    let mut s = shown();
    s.status = "opening the network card...".into();
    s.log.push("step: opening the network card".into());
    assert_eq!(draws_over(&mut w, 10, &s), 1);
}

#[test]
fn a_hashrate_update_repaints_once() {
    let mut w = Watch::new();
    draws_over(&mut w, 10, &shown());
    let mut s = shown();
    s.hps = 3900.0;
    assert_eq!(draws_over(&mut w, 10, &s), 1);
}

#[test]
fn the_uptime_tick_repaints_once_a_second_and_no_more() {
    let mut w = Watch::new();
    let mut draws = 0;
    for second in 0..5u64 {
        let mut s = shown();
        s.uptime = 12 + second;
        draws += draws_over(&mut w, 20, &s);
    }
    assert_eq!(draws, 5);
}

#[test]
fn the_dashboard_wakes_once_a_second_for_the_clock_and_every_frame_while_animating() {
    assert_eq!(dashboard_wake(false), Some(1.0));
    assert_eq!(dashboard_wake(true), Some(0.0));
}

#[test]
fn a_forced_repaint_draws_even_when_nothing_changed() {
    let mut w = Watch::new();
    draws_over(&mut w, 5, &shown());
    w.force();
    assert_eq!(draws_over(&mut w, 5, &shown()), 1);
}
