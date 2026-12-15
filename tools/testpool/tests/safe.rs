#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/safe.rs"]
mod safe;

use safe::*;

fn after(existing: &str, step: &str) -> alloc::string::String {
    merge(existing, Some(&alloc::format!("running:{step}")))
}

#[test]
fn a_first_graphics_crash_switches_to_the_firmware_blt_route_and_keeps_the_screens() {
    for step in [STEP_SETUP, STEP_DISPLAY, STEP_FRAME] {
        assert_eq!(after("", step), "blt", "{step}");
    }
}

#[test]
fn a_second_graphics_crash_on_the_blt_route_disables_that_screen() {
    assert_eq!(after("blt", STEP_SETUP), "blt,setup");
    assert_eq!(after("blt", STEP_DISPLAY), "blt,dashboard");
    assert_eq!(after("blt", STEP_FRAME), "blt,dashboard");
}

#[test]
fn a_crash_in_the_sensor_or_the_fan_disables_only_that_feature() {
    assert_eq!(after("", STEP_SENSOR), "thermal");
    assert_eq!(after("", STEP_FAN), "fan");
}

#[test]
fn a_crash_probing_the_super_io_chip_skips_the_probe_next_boot() {
    assert_eq!(after("", STEP_SUPERIO), "superio");
    assert_eq!(after("fan", STEP_SUPERIO), "fan,superio");
    assert!(has("superio", SUPERIO));
    assert_eq!(after("", STEP_METER), "clockmeter");
    assert!(has("fan,clockmeter", METER));
    assert_eq!(after("", STEP_TOPOLOGY), "autothreads");
    assert_eq!(after("", STEP_TURBO), "turbo");
}

#[test]
fn a_crash_starting_the_other_cores_leaves_the_boot_processor_mining() {
    assert_eq!(after("", STEP_CORES), "cores");
}

#[test]
fn a_crash_connecting_one_pci_network_device_skips_only_that_device_next_boot() {
    let step = pci_step(&pci_id(0x15b3, 0x6340));
    assert_eq!(after("", &step), "skip-pci-15b3:6340");
    let both = after(&after("", &step), &pci_step(&pci_id(0x8086, 0x1533)));
    assert_eq!(both, "skip-pci-15b3:6340,skip-pci-8086:1533");
    assert_eq!(after(&both, &step), both);
    assert!(has(&both, &pci_skip_feature("15b3:6340")));
    assert!(!has(&both, &pci_skip_feature("8086:1539")));
}

#[test]
fn features_accumulate_without_repeating() {
    let a = after("", STEP_FAN);
    let b = after(&a, STEP_SENSOR);
    assert_eq!(b, "fan,thermal");
    assert_eq!(after(&b, STEP_FAN), "fan,thermal");
    assert!(has(&b, FAN) && has(&b, THERMAL) && !has(&b, DASHBOARD) && !has(&b, BLT));
}

#[test]
fn a_third_graphics_crash_changes_nothing_more() {
    let all = after(&after("", STEP_DISPLAY), STEP_DISPLAY);
    assert_eq!(all, "blt,dashboard");
    assert_eq!(after(&all, STEP_DISPLAY), all);
}

#[test]
fn other_endings_change_nothing() {
    for s in [None, Some("clean"), Some("running"), Some("running:engine created"), Some("panic:src/main.rs:1")] {
        assert_eq!(merge("fan", s), "fan", "{s:?}");
        assert_eq!(merge("", s), "", "{s:?}");
    }
}

#[test]
fn the_feature_test_matches_whole_names_only() {
    assert!(!has("", DASHBOARD));
    assert!(!has("dashboardx", DASHBOARD));
    assert!(has("blt,dashboard", DASHBOARD));
}
