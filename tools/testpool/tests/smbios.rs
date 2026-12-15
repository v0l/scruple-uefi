#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/smbios.rs"]
mod smbios;

use smbios::*;

fn type1(manufacturer: &str, product: &str, version: &str) -> alloc::vec::Vec<u8> {
    let mut t = alloc::vec![1u8, 27, 1, 0, 1, 2, 3, 4];
    t.resize(27, 0);
    for s in [manufacturer, product, version, "serial"] {
        t.extend_from_slice(s.as_bytes());
        t.push(0);
    }
    t.push(0);
    t
}

fn end_of_table() -> alloc::vec::Vec<u8> {
    alloc::vec![127, 4, 0, 0, 0, 0]
}

#[test]
fn a_thinkpad_is_recognised_from_the_system_information_record() {
    let mut table = type1("LENOVO", "21K9000TGE", "ThinkPad P16s Gen 4");
    table.extend(end_of_table());
    let info = parse_system_info(&table).unwrap();
    assert_eq!(info.manufacturer, "LENOVO");
    assert_eq!(info.version, "ThinkPad P16s Gen 4");
    assert!(info.is_thinkpad());
}

#[test]
fn other_lenovo_machines_and_other_makers_are_not_thinkpads() {
    for (m, v) in [("LENOVO", "IdeaPad 5"), ("Dell Inc.", "ThinkPad clone"), ("QEMU", "pc-q35"), ("", "")] {
        let mut table = type1(m, "x", v);
        table.extend(end_of_table());
        assert!(!parse_system_info(&table).unwrap().is_thinkpad(), "{m} {v}");
    }
}

#[test]
fn records_before_the_system_information_are_skipped() {
    let mut table = alloc::vec![0u8, 6, 0, 0, 1, 2];
    table.extend_from_slice(b"vendor\0bios\0\0");
    table.extend(type1("LENOVO", "p", "ThinkPad T14"));
    table.extend(end_of_table());
    assert!(parse_system_info(&table).unwrap().is_thinkpad());
}

#[test]
fn a_table_with_no_system_record_or_with_garbage_gives_nothing() {
    assert_eq!(parse_system_info(&end_of_table()), None);
    assert_eq!(parse_system_info(&[]), None);
    assert_eq!(parse_system_info(&[1, 2, 3]), None);
    assert_eq!(parse_system_info(&[1, 200, 0, 0, 0, 0, 0, 0]), None);
}

#[test]
fn the_fan_registers_decode_low_byte_first_and_reject_a_floating_bus() {
    assert_eq!(fan_rpm_from_registers(0x40, 0x0b), Some(2880));
    assert_eq!(fan_rpm_from_registers(0, 0), Some(0));
    assert_eq!(fan_rpm_from_registers(0xff, 0xff), None);
}
