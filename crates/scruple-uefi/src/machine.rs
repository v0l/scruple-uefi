use alloc::string::String;
use alloc::vec::Vec;

use uefi::mem::memory_map::MemoryMap;
use uefi::table::cfg::ConfigTableEntry;

use crate::sysinfo::{self, Smbios};

pub struct Machine {
    pub machine: String,
    pub cpu: String,
    pub memory: String,
}

fn cpuid_brand() -> String {
    let max = unsafe { core::arch::x86_64::__cpuid(0x8000_0000).eax };
    if max < 0x8000_0004 {
        return String::new();
    }
    let mut leaves = [[0u32; 4]; 3];
    for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
        let r = unsafe { core::arch::x86_64::__cpuid(leaf) };
        leaves[i] = [r.eax, r.ebx, r.ecx, r.edx];
    }
    sysinfo::brand_from_cpuid(leaves)
}

fn usable_memory_mb() -> u64 {
    let Ok(map) = uefi::boot::memory_map(uefi::boot::MemoryType::LOADER_DATA) else {
        return 0;
    };
    let mut pages = 0u64;
    for d in map.entries() {
        use uefi::boot::MemoryType;
        if matches!(
            d.ty,
            MemoryType::CONVENTIONAL
                | MemoryType::LOADER_CODE
                | MemoryType::LOADER_DATA
                | MemoryType::BOOT_SERVICES_CODE
                | MemoryType::BOOT_SERVICES_DATA
                | MemoryType::ACPI_RECLAIM
        ) {
            pages += d.page_count;
        }
    }
    pages * 4096 / (1024 * 1024)
}

fn smbios() -> Option<Smbios> {
    let bytes = uefi::system::with_config_table(|tables| {
        for t in tables {
            let p = t.address as *const u8;
            if t.guid == ConfigTableEntry::SMBIOS3_GUID {
                let entry = unsafe { core::slice::from_raw_parts(p, 0x18) };
                if let Some((addr, len)) = sysinfo::table_bounds_v3(entry) {
                    return Some(unsafe { core::slice::from_raw_parts(addr as *const u8, len) }.to_vec());
                }
            }
        }
        for t in tables {
            let p = t.address as *const u8;
            if t.guid == ConfigTableEntry::SMBIOS_GUID {
                let entry = unsafe { core::slice::from_raw_parts(p, 0x1F) };
                if let Some((addr, len)) = sysinfo::table_bounds_v2(entry) {
                    return Some(unsafe { core::slice::from_raw_parts(addr as *const u8, len) }.to_vec());
                }
            }
        }
        None
    })?;
    Some(sysinfo::parse_structures(&bytes))
}

pub fn read() -> Machine {
    let brand = cpuid_brand();
    let usable = usable_memory_mb();
    let table = smbios();
    let (machine, cpu_line, memory) = match &table {
        Some(s) => {
            let mut name = Vec::new();
            for part in [s.vendor.as_str(), s.product.as_str()] {
                if !part.is_empty() {
                    name.push(part);
                }
            }
            let machine = name.join(" ");
            let cpu = match s.processors.first() {
                Some(p) => sysinfo::processor_line(p, &brand),
                None => brand.clone(),
            };
            (machine, cpu, sysinfo::memory_line(&s.memory, usable))
        }
        None => (String::new(), brand.clone(), sysinfo::memory_line(&[], usable)),
    };
    Machine { machine, cpu: cpu_line, memory }
}
