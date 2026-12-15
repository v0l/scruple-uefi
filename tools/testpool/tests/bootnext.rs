#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/bootnext.rs"]
mod bootnext;

use bootnext::*;

#[test]
fn the_entry_that_booted_us_is_copied_as_the_next_boot_entry() {
    assert_eq!(next_from_current(&[0x05, 0x00]), Some([0x05, 0x00]));
    assert_eq!(next_from_current(&[0x0A, 0x01]), Some([0x0A, 0x01]));
}

#[test]
fn a_current_value_of_the_wrong_size_is_refused_so_nothing_odd_is_written() {
    assert_eq!(next_from_current(&[]), None);
    assert_eq!(next_from_current(&[1]), None);
    assert_eq!(next_from_current(&[1, 0, 0]), None);
}

#[test]
fn the_boot_option_name_is_four_upper_case_hex_digits() {
    assert_eq!(option_name(&[0x05, 0x00]), Some(alloc::string::String::from("Boot0005")));
    assert_eq!(option_name(&[0xAB, 0x01]), Some(alloc::string::String::from("Boot01AB")));
    assert_eq!(option_name(&[1]), None);
}

#[test]
fn the_summary_names_the_entry_or_says_why_nothing_was_set() {
    assert_eq!(summary(Some([5, 0]), true), "boot: reset will return to Boot0005");
    assert_eq!(summary(Some([5, 0]), false), "boot: could not set BootNext for Boot0005, a reset follows the firmware boot order");
    assert_eq!(summary(None, false), "boot: firmware gave no BootCurrent, a reset follows the firmware boot order");
}
