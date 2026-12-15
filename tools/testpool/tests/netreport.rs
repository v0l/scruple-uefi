#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/netreport.rs"]
mod netreport;

use alloc::string::ToString;
use netreport::*;

fn card(id: &str, location: &str) -> Card {
    Card { id: id.to_string(), location: location.to_string() }
}

#[test]
fn every_card_without_a_driver_is_listed_with_its_id_and_location() {
    let text = no_interface(&[card("15b3:6750", "0:01:00.0"), card("8086:153a", "0:00:19.0")]);
    assert!(text.contains("15b3:6750 at PCI 0:01:00.0"));
    assert!(text.contains("8086:153a at PCI 0:00:19.0"));
}

#[test]
fn the_report_says_what_to_look_for_in_the_firmware_setup() {
    let text = no_interface(&[card("8086:153a", "0:00:19.0")]);
    assert!(text.contains("network stack"));
    assert!(text.contains("restart"));
    assert!(text.contains("Press any key to scan again"));
}

#[test]
fn a_machine_with_no_network_card_says_so_instead_of_listing_nothing() {
    let text = no_interface(&[]);
    assert!(text.contains("No network cards were found"));
    assert!(!text.contains("network stack"));
}

#[test]
fn the_report_has_no_dashes_that_read_as_punctuation() {
    let text = no_interface(&[card("15b3:6750", "0:01:00.0")]);
    assert!(!text.contains('\u{2013}') && !text.contains('\u{2014}'));
}
