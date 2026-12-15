#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/amdtemp.rs"]
mod amdtemp;

use amdtemp::*;

const fn reg(tenths_of_eighth: u32, range_sel: bool, tj_sel: u32) -> u32 {
    (tenths_of_eighth << 21) | ((range_sel as u32) << 19) | (tj_sel << 16)
}

#[test]
fn the_value_is_the_top_eleven_bits_in_eighths_of_a_degree() {
    assert_eq!(tctl_mc(reg(8 * 70, false, 0)), Some(70_000));
    assert_eq!(tctl_mc(reg(8 * 70 + 1, false, 0)), Some(70_125));
}

#[test]
fn the_range_bit_subtracts_forty_nine_degrees() {
    assert_eq!(tctl_mc(reg(8 * 119, true, 0)), Some(70_000));
}

#[test]
fn both_tj_select_bits_set_also_subtract_forty_nine_degrees_as_the_linux_driver_does() {
    assert_eq!(tctl_mc(reg(8 * 119, false, 3)), Some(70_000));
    assert_eq!(tctl_mc(reg(8 * 119, false, 1)), Some(119_000));
    assert_eq!(tctl_mc(reg(8 * 119, false, 2)), Some(119_000));
}

#[test]
fn a_floating_bus_read_is_no_reading() {
    assert_eq!(tctl_mc(0xFFFF_FFFF), None);
}

#[test]
fn a_reading_above_one_hundred_twenty_five_degrees_is_not_trusted() {
    assert_eq!(tctl_mc(reg(8 * 126, false, 0)), None);
    assert_eq!(tctl_mc(reg(8 * 125, false, 0)), Some(125_000));
}

#[test]
fn a_ccd_register_needs_its_valid_bit_and_always_subtracts_forty_nine_degrees() {
    assert_eq!(ccd_mc(0x800 | (8 * 119)), Some(70_000));
    assert_eq!(ccd_mc(8 * 119), None);
    assert_eq!(ccd_mc(0xFFFF_FFFF), None);
    assert_eq!(ccd_mc(0), None);
}

#[test]
fn the_ccd_registers_sit_at_the_family_offset_plus_four_per_die() {
    assert_eq!(ccd_address(0x1F0, 0), 0x0005_9800 + 0x1F0);
    assert_eq!(ccd_address(0x154, 3), 0x0005_9800 + 0x154 + 12);
}

#[test]
fn the_ccd_offset_comes_from_family_and_model_like_the_linux_table() {
    assert_eq!(ccd_offset(0x17, 0x01), Some((0x154, 4)));
    assert_eq!(ccd_offset(0x17, 0x71), Some((0x154, 8)));
    assert_eq!(ccd_offset(0x19, 0x21), Some((0x154, 8)));
    assert_eq!(ccd_offset(0x19, 0x61), Some((0x308, 8)));
    assert_eq!(ccd_offset(0x1A, 0x02), Some((0x1F0, 16)));
    assert_eq!(ccd_offset(0x1A, 0x44), Some((0x308, 8)));
    assert_eq!(ccd_offset(0x15, 0x60), None);
}

#[test]
fn the_hottest_valid_ccd_is_the_die_temperature_when_there_are_any() {
    assert_eq!(hottest(&[Some(60_000), None, Some(72_500), Some(70_000)]), Some(72_500));
    assert_eq!(hottest(&[None, None]), None);
    assert_eq!(hottest(&[]), None);
}

#[test]
fn the_report_lists_the_raw_register_its_flags_and_every_die() {
    let t = report(reg(8 * 119, true, 0), 0x17, 0x71, &[Some(65_000), None, Some(70_250)]);
    assert!(t.contains("raw tctl register: 0x"), "{t}");
    assert!(t.contains("range bit 19: set"), "{t}");
    assert!(t.contains("tj select bits 17:16: 0"), "{t}");
    assert!(t.contains("tctl: 70 C"), "{t}");
    assert!(t.contains("ccd0: 65.0 C"), "{t}");
    assert!(t.contains("ccd1: not present"), "{t}");
    assert!(t.contains("ccd2: 70.2 C"), "{t}");
    assert!(t.contains("hottest ccd: 70.2 C"), "{t}");
}
