use alloc::format;
use alloc::string::String;

pub const PORTS: [u16; 2] = [0x2E, 0x4E];
pub const FINTEK_VENDOR: u16 = 0x1934;
pub const NUVOTON_ENTER: [u8; 2] = [0x87, 0x87];
pub const NUVOTON_EXIT: u8 = 0xAA;
pub const ITE_EXIT_REG: u8 = 0x02;
pub const ITE_EXIT_VALUE: u8 = 0x02;
pub const REG_LDN: u8 = 0x07;
pub const REG_ID_HIGH: u8 = 0x20;
pub const REG_ID_LOW: u8 = 0x21;
pub const REG_VENDOR_HIGH: u8 = 0x23;
pub const REG_VENDOR_LOW: u8 = 0x24;
pub const REG_ACTIVE: u8 = 0x30;
pub const REG_BASE_HIGH: u8 = 0x60;
pub const REG_BASE_LOW: u8 = 0x61;
pub const ITE_HWM_LDN: u8 = 0x04;
pub const NUVOTON_HWM_LDN: u8 = 0x0B;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Family {
    Ite,
    Nuvoton,
    Fintek,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Chip {
    pub family: Family,
    pub id: u16,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Found {
    pub chip: Chip,
    pub base: Option<u16>,
    pub active: Option<bool>,
}

const NUVOTON_NAMES: [(u16, &str); 14] = [
    (0xB470, "NCT6775"),
    (0xC330, "NCT6776"),
    (0xC560, "NCT6779"),
    (0xC730, "NCT6683"),
    (0xC800, "NCT6791"),
    (0xC910, "NCT6792"),
    (0xD120, "NCT6793"),
    (0xD350, "NCT6795"),
    (0xD420, "NCT6796"),
    (0xD428, "NCT6798"),
    (0xD450, "NCT6797"),
    (0xD590, "NCT6687"),
    (0xD800, "NCT6799"),
    (0xD3A0, "NCT6796"),
];

pub fn ite_enter(port: u16) -> [u8; 4] {
    [0x87, 0x01, 0x55, if port == 0x2E { 0x55 } else { 0xAA }]
}

pub fn classify_ite(id: u16) -> Option<Chip> {
    if id & 0xF000 != 0x8000 || id == 0x8000 {
        return None;
    }
    Some(Chip { family: Family::Ite, id, name: format!("IT{id:04X}") })
}

pub fn classify_nuvoton(id: u16, vendor: u16) -> Option<Chip> {
    if vendor == FINTEK_VENDOR && id != 0 && id != 0xFFFF {
        return Some(Chip { family: Family::Fintek, id, name: format!("Fintek {id:#06x}") });
    }
    let high = (id >> 8) as u8;
    if !(0xB4..=0xD9).contains(&high) {
        return None;
    }
    let masked = id & 0xFFF8;
    let name = NUVOTON_NAMES
        .iter()
        .find(|(known, _)| *known == masked)
        .map(|(_, n)| String::from(*n))
        .unwrap_or_else(|| format!("Nuvoton {id:#06x}"));
    Some(Chip { family: Family::Nuvoton, id, name })
}

pub fn base_from_regs(high: u8, low: u8) -> Option<u16> {
    let base = ((high as u16) << 8) | low as u16;
    if base < 0x0100 || base == 0xFFFF { None } else { Some(base) }
}

fn family_name(f: Family) -> &'static str {
    match f {
        Family::Ite => "ITE",
        Family::Nuvoton => "Nuvoton",
        Family::Fintek => "Fintek",
    }
}

pub fn report_line(port: u16, found: &Found) -> String {
    let who = match found.chip.family {
        Family::Nuvoton | Family::Fintek if found.chip.name.starts_with(family_name(found.chip.family)) => {
            format!("{} (id {:#06x})", found.chip.name, found.chip.id)
        }
        f => format!("{} {} (id {:#06x})", family_name(f), found.chip.name, found.chip.id),
    };
    let where_ = match (found.base, found.active) {
        (Some(b), Some(true)) => format!("hardware monitor at {b:#06x}, enabled"),
        (Some(b), Some(false)) => format!("hardware monitor at {b:#06x}, disabled"),
        (Some(b), None) => format!("hardware monitor at {b:#06x}"),
        (None, _) => String::from("hardware monitor address unknown"),
    };
    format!("port {port:#04x}: {who}, {where_}")
}

pub fn none_line() -> String {
    format!("no Super I/O chip answered at ports {:#04x} or {:#04x}", PORTS[0], PORTS[1])
}
