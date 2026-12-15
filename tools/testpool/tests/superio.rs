#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/superio.rs"]
mod superio;

use superio::*;

#[test]
fn the_ite_unlock_key_ends_in_55_on_the_first_port_and_aa_on_the_second() {
    assert_eq!(ite_enter(0x2E), [0x87, 0x01, 0x55, 0x55]);
    assert_eq!(ite_enter(0x4E), [0x87, 0x01, 0x55, 0xAA]);
}

#[test]
fn an_ite_id_is_recognised_by_its_family_range_and_named_from_the_number() {
    let c = classify_ite(0x8688).unwrap();
    assert_eq!((c.family, c.id, c.name.as_str()), (Family::Ite, 0x8688, "IT8688"));
    assert_eq!(classify_ite(0x8628).unwrap().name, "IT8628");
    assert_eq!(classify_ite(0x8795).unwrap().name, "IT8795");
}

#[test]
fn ids_that_are_not_an_ite_chip_are_refused() {
    for id in [0x0000, 0xFFFF, 0x1234, 0x7FFF, 0xB470, 0xD428] {
        assert_eq!(classify_ite(id), None, "{id:#06x}");
    }
}

#[test]
fn a_nuvoton_id_ignores_the_revision_bits_and_is_named_from_the_table() {
    assert_eq!(classify_nuvoton(0xD428, 0).unwrap().name, "NCT6798");
    assert_eq!(classify_nuvoton(0xD42B, 0).unwrap().name, "NCT6798");
    assert_eq!(classify_nuvoton(0xD350, 0).unwrap().name, "NCT6795");
    assert_eq!(classify_nuvoton(0xC560, 0).unwrap().name, "NCT6779");
    assert_eq!(classify_nuvoton(0xB470, 0).unwrap().name, "NCT6775");
    assert_eq!(classify_nuvoton(0xD420, 0).unwrap().name, "NCT6796");
}

#[test]
fn an_unknown_but_plausible_nuvoton_id_is_still_reported_with_its_number() {
    let c = classify_nuvoton(0xD9A0, 0).unwrap();
    assert_eq!(c.family, Family::Nuvoton);
    assert_eq!(c.name, "Nuvoton 0xd9a0");
}

#[test]
fn a_fintek_vendor_id_wins_and_noise_is_refused() {
    let c = classify_nuvoton(0x0905, FINTEK_VENDOR).unwrap();
    assert_eq!(c.family, Family::Fintek);
    assert_eq!(c.name, "Fintek 0x0905");
    for id in [0x0000, 0xFFFF, 0x1234, 0x8688, 0x0A00] {
        assert_eq!(classify_nuvoton(id, 0), None, "{id:#06x}");
    }
}

#[test]
fn a_register_base_must_be_a_real_io_port() {
    assert_eq!(base_from_regs(0x0A, 0x30), Some(0x0A30));
    assert_eq!(base_from_regs(0x02, 0x90), Some(0x0290));
    assert_eq!(base_from_regs(0x00, 0x00), None);
    assert_eq!(base_from_regs(0xFF, 0xFF), None);
    assert_eq!(base_from_regs(0x00, 0x20), None);
}

#[test]
fn the_ite_tach_counts_from_the_real_board_decode_to_the_rpm_seen_in_the_bios() {
    assert_eq!(ite_tach_rpm(0x0102), Some(2616));
    assert_eq!(ite_tach_rpm(0x03A8), Some(721));
}

#[test]
fn an_empty_or_stopped_tach_is_not_a_speed() {
    assert_eq!(ite_tach_rpm(0xFFFF), None);
    assert_eq!(ite_tach_rpm(0x0000), None);
    assert_eq!(ite_tach_rpm(0x0001), None);
}

#[test]
fn the_tach_register_pairs_are_five_distinct_low_high_pairs() {
    assert_eq!(ITE_TACH.len(), 5);
    let mut seen = alloc::vec::Vec::new();
    for (lo, hi) in ITE_TACH {
        assert_ne!(lo, hi);
        assert!(!seen.contains(&lo) && !seen.contains(&hi));
        seen.push(lo);
        seen.push(hi);
    }
    assert_eq!(ITE_TACH[0], (0x0D, 0x18));
}

#[test]
fn the_fan_summary_shows_the_fastest_fan_and_lists_every_connected_one() {
    let s = summarize(&[Some(2616), None, Some(721), None, None]);
    assert_eq!(s.fastest, Some(2616));
    assert_eq!(s.connected, 2);
    assert_eq!(s.listing, "fan1 2616 rpm, fan3 721 rpm");
    let none = summarize(&[None, None, None, None, None]);
    assert_eq!((none.fastest, none.connected), (None, 0));
    assert_eq!(none.listing, "no fan connected");
}

#[test]
fn the_report_names_the_port_the_chip_and_the_base_or_says_nothing_was_found() {
    let chip = classify_ite(0x8688).unwrap();
    let line = report_line(0x2E, &Found { chip, base: Some(0x0A30), active: Some(true) });
    assert_eq!(line, "port 0x2e: ITE IT8688 (id 0x8688), hardware monitor at 0x0a30, enabled");
    let chip = classify_nuvoton(0xD428, 0).unwrap();
    let line = report_line(0x4E, &Found { chip, base: None, active: None });
    assert_eq!(line, "port 0x4e: Nuvoton NCT6798 (id 0xd428), hardware monitor address unknown");
    assert_eq!(none_line(), "no Super I/O chip answered at ports 0x2e or 0x4e");
}
