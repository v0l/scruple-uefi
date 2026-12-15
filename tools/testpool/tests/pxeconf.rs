#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/pxeconf.rs"]
mod pxeconf;

use pxeconf::*;

#[test]
fn the_config_is_asked_for_beside_the_boot_file() {
    assert_eq!(conf_path_beside("scruple-uefi.efi"), "scruple.conf");
    assert_eq!(conf_path_beside("miners/sat/scruple-uefi.efi"), "miners/sat/scruple.conf");
    assert_eq!(conf_path_beside("\\boot\\x64\\scruple-uefi.efi"), "/boot/x64/scruple.conf");
}

#[test]
fn a_dhcp_text_field_stops_at_the_first_nul() {
    let mut field = [0u8; 128];
    field[..16].copy_from_slice(b"scruple-uefi.efi");
    field[20] = b'x';
    assert_eq!(text_field(&field), "scruple-uefi.efi");
    assert_eq!(text_field(b"abc"), "abc");
    assert_eq!(text_field(&[0u8; 8]), "");
}

#[test]
fn a_zero_or_broadcast_server_address_is_not_a_tftp_server() {
    assert!(!usable_server([0, 0, 0, 0]));
    assert!(!usable_server([255, 255, 255, 255]));
    assert!(usable_server([10, 100, 2, 1]));
}

#[test]
fn the_source_label_names_the_server_and_path() {
    assert_eq!(label([10, 100, 2, 1], "scruple.conf"), "tftp://10.100.2.1/scruple.conf");
}
