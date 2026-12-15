#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/acpitab.rs"]
mod acpitab;

use acpitab::*;

fn rsdp(revision: u8, rsdt: u32, xsdt: u64) -> Vec<u8> {
    let mut v = vec![0u8; if revision >= 2 { 36 } else { 20 }];
    v[..8].copy_from_slice(b"RSD PTR ");
    v[15] = revision;
    v[16..20].copy_from_slice(&rsdt.to_le_bytes());
    if revision >= 2 {
        v[20..24].copy_from_slice(&36u32.to_le_bytes());
        v[24..32].copy_from_slice(&xsdt.to_le_bytes());
    }
    v
}

fn table(sig: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = vec![0u8; 36];
    v[..4].copy_from_slice(sig);
    v.extend_from_slice(body);
    let len = v.len() as u32;
    v[4..8].copy_from_slice(&len.to_le_bytes());
    v
}

#[test]
fn an_rsdp_gives_the_xsdt_address_when_the_revision_has_one_and_the_rsdt_otherwise() {
    assert_eq!(root_of(&rsdp(2, 0x1000, 0x2_0000_0000)), Some(Root::Xsdt(0x2_0000_0000)));
    assert_eq!(root_of(&rsdp(0, 0x1000, 0)), Some(Root::Rsdt(0x1000)));
    assert_eq!(root_of(&rsdp(2, 0x1000, 0)), Some(Root::Rsdt(0x1000)));
}

#[test]
fn a_bad_signature_or_a_short_rsdp_is_refused() {
    let mut r = rsdp(2, 1, 2);
    r[0] = b'X';
    assert_eq!(root_of(&r), None);
    assert_eq!(root_of(&[0u8; 10]), None);
}

#[test]
fn the_table_header_gives_signature_and_length() {
    let t = table(b"DSDT", &[1, 2, 3]);
    assert_eq!(header_of(&t), Some(Header { signature: *b"DSDT", length: 39 }));
    assert_eq!(header_of(&t[..7]), None);
}

#[test]
fn an_xsdt_lists_eight_byte_addresses_and_an_rsdt_four_byte_ones() {
    let mut body = Vec::new();
    body.extend_from_slice(&0x1111u64.to_le_bytes());
    body.extend_from_slice(&0x2222u64.to_le_bytes());
    let x = table(b"XSDT", &body);
    assert_eq!(entries_of(&x, Root::Xsdt(0)), vec![0x1111, 0x2222]);
    let mut body = Vec::new();
    body.extend_from_slice(&0x3333u32.to_le_bytes());
    let r = table(b"RSDT", &body);
    assert_eq!(entries_of(&r, Root::Rsdt(0)), vec![0x3333]);
}

#[test]
fn the_fadt_names_the_dsdt_by_its_wide_field_first_and_the_narrow_one_otherwise() {
    let mut body = vec![0u8; 244 - 36];
    body[40 - 36..44 - 36].copy_from_slice(&0xAAAAu32.to_le_bytes());
    body[140 - 36..148 - 36].copy_from_slice(&0x1_0000_BBBBu64.to_le_bytes());
    let fadt = table(b"FACP", &body);
    assert_eq!(dsdt_of(&fadt), Some(0x1_0000_BBBB));
    let mut body = vec![0u8; 244 - 36];
    body[40 - 36..44 - 36].copy_from_slice(&0xAAAAu32.to_le_bytes());
    let fadt = table(b"FACP", &body);
    assert_eq!(dsdt_of(&fadt), Some(0xAAAA));
    let short = table(b"FACP", &vec![0u8; 8]);
    assert_eq!(dsdt_of(&short), None);
}

#[test]
fn the_listing_text_has_one_line_per_table_with_signature_size_and_the_download_name() {
    let t = vec![
        Listed { signature: *b"DSDT", length: 12345 },
        Listed { signature: *b"SSDT", length: 99 },
        Listed { signature: *b"SSDT", length: 120 },
    ];
    let text = listing_text(&t);
    assert!(text.contains("DSDT 12345 bytes  /acpi/DSDT.aml"));
    assert!(text.contains("SSDT 99 bytes  /acpi/SSDT.aml"));
    assert!(text.contains("SSDT 120 bytes  /acpi/SSDT2.aml"));
}

#[test]
fn a_download_name_picks_the_nth_table_of_a_signature() {
    assert_eq!(parse_name("DSDT.aml"), Some((*b"DSDT", 1)));
    assert_eq!(parse_name("SSDT2.aml"), Some((*b"SSDT", 2)));
    assert_eq!(parse_name("SSDT10.aml"), Some((*b"SSDT", 10)));
    assert_eq!(parse_name("dsdt.aml"), None);
    assert_eq!(parse_name("../x.aml"), None);
    assert_eq!(parse_name("SSDT0.aml"), None);
    assert_eq!(parse_name("DSDT"), None);
}

#[test]
fn a_hostile_table_length_is_clamped_to_something_sane() {
    assert_eq!(clamp_len(36), Some(36));
    assert_eq!(clamp_len(35), None);
    assert_eq!(clamp_len(u32::MAX), None);
    assert_eq!(clamp_len(4 * 1024 * 1024), Some(4 * 1024 * 1024));
}
