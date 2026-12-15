#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/logvol.rs"]
mod logvol;

use alloc::string::{String, ToString};
use logvol::*;

#[test]
fn an_mbr_partition_id_is_the_disk_signature_and_partition_number_like_blkid_partuuid() {
    assert_eq!(mbr_id([0xff, 0x0e, 0xc6, 0x81], 2), "81c60eff-02");
    assert_eq!(mbr_id([0xff, 0x0e, 0xc6, 0x81], 1), "81c60eff-01");
}

#[test]
fn a_gpt_partition_id_is_the_partition_guid_in_text_form() {
    let bytes = [0x78, 0x56, 0x34, 0x12, 0xbc, 0x9a, 0xf0, 0xde, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
    assert_eq!(gpt_id(bytes), "12345678-9abc-def0-0123-456789abcdef");
}

#[test]
fn the_wanted_id_matches_without_regard_to_case_or_padding_spaces() {
    assert!(matches("81C60EFF-02", "81c60eff-02"));
    assert!(matches("  81c60eff-02 ", "81c60eff-02"));
    assert!(!matches("81c60eff-01", "81c60eff-02"));
    assert!(!matches("", "81c60eff-02"));
}

#[test]
fn the_volume_chosen_is_the_one_with_the_id_and_never_a_guess() {
    let ids: alloc::vec::Vec<Option<String>> = alloc::vec![None, Some("11111111-01".to_string()), Some("81c60eff-02".to_string())];
    assert_eq!(pick("81c60eff-02", &ids), Some(2));
    assert_eq!(pick("81c60eff-09", &ids), None);
    assert_eq!(pick("", &ids), None);
}

#[test]
fn a_spec_that_is_not_hex_and_dashes_is_refused() {
    assert!(valid_spec("81c60eff-02"));
    assert!(valid_spec("12345678-9abc-def0-0123-456789abcdef"));
    assert!(!valid_spec(""));
    assert!(!valid_spec("my usb"));
    assert!(!valid_spec("/dev/sdi2"));
}
