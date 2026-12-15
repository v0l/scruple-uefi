#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/fan.rs"]
mod fan;

#[path = "../../../crates/scruple-uefi/src/portio.rs"]
mod portio;

#[path = "../../../crates/scruple-uefi/src/sysinfo.rs"]
mod sysinfo;

use fan::*;

#[test]
fn the_registers_decode_low_byte_first() {
    assert_eq!(rpm_from_registers(0x40, 0x0b), Some(2880));
    assert_eq!(rpm_from_registers(0, 0), Some(0));
}

#[test]
fn a_floating_bus_or_an_absurd_value_is_not_a_reading() {
    assert_eq!(rpm_from_registers(0xff, 0xff), None);
    assert_eq!(rpm_from_registers(0x21, 0x4e), None);
    assert_eq!(rpm_from_registers(0x20, 0x4e), Some(MAX_PLAUSIBLE_RPM));
}
