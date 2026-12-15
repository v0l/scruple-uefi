#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/sysinfo.rs"]
mod sysinfo;

use sysinfo::*;

fn structure(kind: u8, formatted: &[u8], strings: &[&str]) -> Vec<u8> {
    let mut out = vec![kind, (formatted.len() + 4) as u8, 0, 0];
    out.extend_from_slice(formatted);
    if strings.is_empty() {
        out.extend_from_slice(&[0, 0]);
    } else {
        for s in strings {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        out.push(0);
    }
    out
}

fn processor(name_index: u8, cores: u8, threads: u8, mhz: u16) -> Vec<u8> {
    let mut f = vec![0u8; 0x30 - 4];
    f[0x10 - 4] = name_index;
    f[0x14 - 4] = (mhz & 0xff) as u8;
    f[0x15 - 4] = (mhz >> 8) as u8;
    f[0x23 - 4] = cores;
    f[0x25 - 4] = threads;
    f
}

fn memory(size_mb: u16, speed: u16, kind: u8) -> Vec<u8> {
    let mut f = vec![0u8; 0x22 - 4];
    f[0x0C - 4] = (size_mb & 0xff) as u8;
    f[0x0D - 4] = (size_mb >> 8) as u8;
    f[0x10 - 4] = 1;
    f[0x12 - 4] = kind;
    f[0x15 - 4] = (speed & 0xff) as u8;
    f[0x16 - 4] = (speed >> 8) as u8;
    f
}

#[test]
fn the_summary_line_skips_what_is_unknown() {
    assert_eq!(summary_line("LENOVO ThinkPad", "Ryzen, 8 cores", "32 GB DDR5-5600"), "LENOVO ThinkPad  |  Ryzen, 8 cores  |  32 GB DDR5-5600");
    assert_eq!(summary_line("", "Ryzen", ""), "Ryzen");
    assert_eq!(summary_line("", "", ""), "");
}

#[test]
fn the_fan_card_and_graph_show_only_when_a_reading_works_or_is_simulated() {
    assert!(fan_present(&FanOutcome::Reading { low: 0x84, high: 0x85 }));
    assert!(fan_present(&FanOutcome::Simulated));
    assert!(fan_present(&FanOutcome::HardwareMonitor { connected: 2 }));
    for hidden in [
        FanOutcome::Off,
        FanOutcome::SkippedAfterCrash,
        FanOutcome::Hypervisor,
        FanOutcome::NoReply,
        FanOutcome::Implausible { low: 0xff, high: 0xff },
    ] {
        assert!(!fan_present(&hidden));
    }
}

#[test]
fn every_fan_outcome_has_a_short_reason_for_the_dashboard() {
    for o in [
        FanOutcome::Reading { low: 0x84, high: 0x85 },
        FanOutcome::HardwareMonitor { connected: 1 },
        FanOutcome::HardwareMonitor { connected: 5 },
        FanOutcome::Simulated,
        FanOutcome::Off,
        FanOutcome::SkippedAfterCrash,
        FanOutcome::Hypervisor,
        FanOutcome::NoReply,
        FanOutcome::Implausible { low: 0xff, high: 0xff },
    ] {
        let t = fan_note(&o);
        assert!(!t.is_empty() && t.len() <= 40, "{t}");
    }
    assert_eq!(fan_note(&FanOutcome::Implausible { low: 0xff, high: 0xff }), "EC gave 0xff 0xff");
}

#[test]
fn the_cpu_brand_string_is_rebuilt_from_the_three_cpuid_leaves_without_padding() {
    let text = b"  AMD Ryzen 7 PRO 7840U   w/ Radeon 780M Graphics\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
    let mut padded = [0u8; 48];
    padded[..text.len().min(48)].copy_from_slice(&text[..text.len().min(48)]);
    let mut leaves = [[0u32; 4]; 3];
    for (i, chunk) in padded.chunks(4).enumerate() {
        leaves[i / 4][i % 4] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    assert_eq!(brand_from_cpuid(leaves), "AMD Ryzen 7 PRO 7840U w/ Radeon 780M Graphic");
}

#[test]
fn processor_and_memory_structures_are_read_with_their_strings() {
    let mut table = Vec::new();
    table.extend(structure(1, &[1, 2, 0, 0], &["LENOVO", "ThinkPad P16s"]));
    table.extend(structure(4, &processor(1, 8, 16, 5100), &["AMD Ryzen 7 PRO 7840U"]));
    table.extend(structure(17, &memory(16384, 5600, 0x22), &["DIMM A"]));
    table.extend(structure(17, &memory(16384, 5600, 0x22), &["DIMM B"]));
    table.extend(structure(17, &memory(0, 0, 0x22), &["DIMM C"]));
    table.extend(structure(127, &[], &[]));
    let s = parse_structures(&table);
    assert_eq!(s.vendor, "LENOVO");
    assert_eq!(s.product, "ThinkPad P16s");
    assert_eq!(s.processors.len(), 1);
    assert_eq!(s.processors[0].name, "AMD Ryzen 7 PRO 7840U");
    assert_eq!((s.processors[0].cores, s.processors[0].threads, s.processors[0].max_mhz), (8, 16, 5100));
    assert_eq!(s.memory.len(), 3);
    assert_eq!(s.memory[2].size_mb, 0);
}

#[test]
fn the_memory_line_adds_up_fitted_modules_and_skips_empty_slots() {
    let mut table = Vec::new();
    table.extend(structure(17, &memory(16384, 5600, 0x22), &["A"]));
    table.extend(structure(17, &memory(16384, 5600, 0x22), &["B"]));
    table.extend(structure(17, &memory(0, 0, 0x22), &["C"]));
    let s = parse_structures(&table);
    assert_eq!(memory_line(&s.memory, 31000), "32 GB DDR5-5600 (2 x 16 GB)");
}

#[test]
fn mixed_modules_are_counted_not_multiplied() {
    let mut table = Vec::new();
    table.extend(structure(17, &memory(8192, 3200, 0x1A), &["A"]));
    table.extend(structure(17, &memory(4096, 2666, 0x1A), &["B"]));
    let s = parse_structures(&table);
    assert_eq!(memory_line(&s.memory, 11000), "12 GB DDR4-3200 (2 modules)");
}

#[test]
fn with_no_smbios_memory_the_usable_size_from_the_memory_map_is_shown() {
    assert_eq!(memory_line(&[], 7936), "7.8 GB usable");
    assert_eq!(memory_line(&[], 512), "512 MB usable");
}

#[test]
fn a_processor_with_extended_core_counts_uses_the_wide_fields() {
    let mut f = processor(1, 255, 255, 3000);
    f[0x2A - 4] = 24;
    f[0x2E - 4] = 48;
    let s = parse_structures(&structure(4, &f, &["Big CPU"]));
    assert_eq!((s.processors[0].cores, s.processors[0].threads), (24, 48));
}

#[test]
fn a_truncated_or_garbage_table_never_panics_and_yields_what_it_could_read() {
    let mut table = structure(1, &[1, 2, 0, 0], &["A", "B"]);
    table.extend_from_slice(&[4, 0xFF, 0, 0, 1, 2]);
    let s = parse_structures(&table);
    assert_eq!(s.vendor, "A");
    assert!(s.processors.is_empty());
    let s = parse_structures(&[]);
    assert!(s.memory.is_empty());
    let s = parse_structures(&[17, 3, 0]);
    assert!(s.memory.is_empty());
}

#[test]
fn the_processor_line_names_cores_and_threads_and_falls_back_to_cpuid() {
    let p = Processor { name: String::new(), cores: 8, threads: 16, max_mhz: 0 };
    assert_eq!(processor_line(&p, "CPUID Name"), "CPUID Name, 8 cores 16 threads");
    let p = Processor { name: "Chip".into(), cores: 4, threads: 4, max_mhz: 0 };
    assert_eq!(processor_line(&p, "x"), "Chip, 4 cores");
}

#[test]
fn entry_points_give_the_table_address_and_length() {
    let mut v2 = vec![0u8; 0x1F];
    v2[..4].copy_from_slice(b"_SM_");
    v2[0x16..0x18].copy_from_slice(&1234u16.to_le_bytes());
    v2[0x18..0x1C].copy_from_slice(&0xBF00_0000u32.to_le_bytes());
    assert_eq!(table_bounds_v2(&v2), Some((0xBF00_0000, 1234)));
    let mut v3 = vec![0u8; 0x18];
    v3[..5].copy_from_slice(b"_SM3_");
    v3[0x0C..0x10].copy_from_slice(&4321u32.to_le_bytes());
    v3[0x10..0x18].copy_from_slice(&0x1_2345_6000u64.to_le_bytes());
    assert_eq!(table_bounds_v3(&v3), Some((0x1_2345_6000, 4321)));
    assert_eq!(table_bounds_v2(b"nope"), None);
    assert_eq!(table_bounds_v3(&v2), None);
}
