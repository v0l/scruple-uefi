use alloc::vec::Vec;

use uefi::table::cfg::ConfigTableEntry;

use crate::acpitab::{self, Listed, Root};

pub struct Table {
    pub signature: [u8; 4],
    pub bytes: Vec<u8>,
}

unsafe fn read_table(addr: u64) -> Option<Vec<u8>> {
    if addr == 0 {
        return None;
    }
    let head = core::slice::from_raw_parts(addr as *const u8, 8);
    let h = acpitab::header_of(head)?;
    let len = acpitab::clamp_len(h.length)?;
    Some(core::slice::from_raw_parts(addr as *const u8, len as usize).to_vec())
}

fn rsdp_root() -> Option<Root> {
    uefi::system::with_config_table(|tables| {
        for guid in [ConfigTableEntry::ACPI2_GUID, ConfigTableEntry::ACPI_GUID] {
            for t in tables {
                if t.guid == guid {
                    let bytes = unsafe { core::slice::from_raw_parts(t.address as *const u8, 36) };
                    if let Some(r) = acpitab::root_of(bytes) {
                        return Some(r);
                    }
                }
            }
        }
        None
    })
}

pub fn tables() -> Vec<Table> {
    let mut out = Vec::new();
    let Some(root) = rsdp_root() else {
        return out;
    };
    let root_addr = match root {
        Root::Xsdt(a) => a,
        Root::Rsdt(a) => a as u64,
    };
    let Some(root_table) = (unsafe { read_table(root_addr) }) else {
        return out;
    };
    let mut dsdt = None;
    for addr in acpitab::entries_of(&root_table, root) {
        let Some(bytes) = (unsafe { read_table(addr) }) else {
            continue;
        };
        let Some(h) = acpitab::header_of(&bytes) else {
            continue;
        };
        if &h.signature == b"FACP" {
            dsdt = acpitab::dsdt_of(&bytes);
        }
        out.push(Table { signature: h.signature, bytes });
    }
    if let Some(addr) = dsdt {
        if let Some(bytes) = unsafe { read_table(addr) } {
            out.push(Table { signature: *b"DSDT", bytes });
        }
    }
    out
}

pub fn listing() -> alloc::string::String {
    let t = tables();
    if t.is_empty() {
        return alloc::string::String::from("no ACPI tables found in the firmware configuration table\n");
    }
    let listed: Vec<Listed> = t.iter().map(|x| Listed { signature: x.signature, length: x.bytes.len() as u32 }).collect();
    acpitab::listing_text(&listed)
}

pub fn table_by_name(name: &str) -> Option<Vec<u8>> {
    let (sig, nth) = acpitab::parse_name(name)?;
    tables().into_iter().filter(|t| t.signature == sig).nth(nth - 1).map(|t| t.bytes)
}
