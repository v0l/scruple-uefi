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

pub const NUVOTON_NAMES: [(u16, &str); 17] = [
    (0xB470, "NCT6775"),
    (0xC330, "NCT6776"),
    (0xC450, "NCT6106"),
    (0xC560, "NCT6779"),
    (0xC730, "NCT6683"),
    (0xC800, "NCT6791"),
    (0xC910, "NCT6792"),
    (0xD120, "NCT6793"),
    (0xD280, "NCT6116"),
    (0xD2A0, "NCT6122"),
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

pub const ITE_TACH: [(u8, u8); 5] = [(0x0D, 0x18), (0x0E, 0x19), (0x0F, 0x1A), (0x80, 0x81), (0x82, 0x83)];
pub const MAX_PLAUSIBLE_RPM: u32 = 20_000;

pub fn ite_tach_rpm(count: u16) -> Option<u32> {
    if count < 2 || count == 0xFFFF {
        return None;
    }
    let rpm = 1_350_000 / (count as u32 * 2);
    if rpm == 0 || rpm > MAX_PLAUSIBLE_RPM { None } else { Some(rpm) }
}

pub const NUVOTON_UNLOCK_REG: u8 = 0x28;
pub const NUVOTON_UNLOCK_BIT: u8 = 0x10;
pub const NUVOTON_BANK_REG: u8 = 0x4E;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Encoding {
    Count13,
    Rpm,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct FanLayout {
    pub regs: &'static [u16],
    pub encoding: Encoding,
    pub needs_unlock: bool,
}

const NCT6775_FANS: [u16; 5] = [0x630, 0x632, 0x634, 0x636, 0x638];
const NCT6779_FANS: [u16; 7] = [0x4C0, 0x4C2, 0x4C4, 0x4C6, 0x4C8, 0x4CA, 0x4CE];
const NCT6106_FANS: [u16; 3] = [0x20, 0x22, 0x24];
const NCT6116_FANS: [u16; 5] = [0x20, 0x22, 0x24, 0x26, 0x28];

pub fn nuvoton_layout(id: u16) -> Option<FanLayout> {
    let masked = id & 0xFFF8;
    let (regs, encoding, needs_unlock): (&'static [u16], Encoding, bool) = match masked {
        0xC330 => (&NCT6775_FANS, Encoding::Count13, false),
        0xC450 => (&NCT6106_FANS, Encoding::Count13, false),
        0xD280 | 0xD2A0 => (&NCT6116_FANS, Encoding::Count13, false),
        0xC560 => (&NCT6779_FANS, Encoding::Rpm, false),
        0xC800 | 0xC910 | 0xD120 | 0xD350 | 0xD420 | 0xD428 | 0xD450 | 0xD3A0 | 0xD800 => (&NCT6779_FANS, Encoding::Rpm, true),
        _ => return None,
    };
    Some(FanLayout { regs, encoding, needs_unlock })
}

pub fn decode_nuvoton_fan(encoding: Encoding, raw: u16) -> Option<u32> {
    let rpm = match encoding {
        Encoding::Rpm => raw as u32,
        Encoding::Count13 => {
            if raw & 0xff1f == 0xff1f {
                return None;
            }
            let count = ((raw & 0x1f) | ((raw & 0xff00) >> 3)) as u32;
            if count == 0 {
                return None;
            }
            1_350_000 / count
        }
    };
    if rpm == 0 || rpm > MAX_PLAUSIBLE_RPM { None } else { Some(rpm) }
}

pub fn unlock_value(current: u8) -> Option<u8> {
    if current & NUVOTON_UNLOCK_BIT != 0 { Some(current & !NUVOTON_UNLOCK_BIT) } else { None }
}

pub struct FanSummary {
    pub fastest: Option<u32>,
    pub connected: usize,
    pub listing: String,
}

pub fn summarize(rpms: &[Option<u32>]) -> FanSummary {
    let mut listing = String::new();
    let mut connected = 0;
    let mut fastest: Option<u32> = None;
    for (i, r) in rpms.iter().enumerate() {
        if let Some(v) = r {
            if !listing.is_empty() {
                listing.push_str(", ");
            }
            listing.push_str(&format!("fan{} {v} rpm", i + 1));
            connected += 1;
            fastest = Some(fastest.map_or(*v, |f| f.max(*v)));
        }
    }
    if listing.is_empty() {
        listing.push_str("no fan connected");
    }
    FanSummary { fastest, connected, listing }
}

pub fn none_line() -> String {
    format!("no Super I/O chip answered at ports {:#04x} or {:#04x}", PORTS[0], PORTS[1])
}
