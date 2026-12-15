use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const THM_BASE: u32 = 0x0005_9800;
const RANGE_SEL: u32 = 1 << 19;
const TJ_SEL_MASK: u32 = 0b11 << 16;
const CCD_VALID: u32 = 1 << 11;
const CCD_MASK: u32 = 0x7ff;
pub const MAX_TRUSTED_MC: i32 = 125_000;

pub fn tctl_mc(raw: u32) -> Option<i32> {
    if raw == 0xFFFF_FFFF {
        return None;
    }
    let mut mc = ((raw >> 21) as i32) * 125;
    if raw & RANGE_SEL != 0 || raw & TJ_SEL_MASK == TJ_SEL_MASK {
        mc -= 49_000;
    }
    if (-20_000..=MAX_TRUSTED_MC).contains(&mc) { Some(mc) } else { None }
}

pub fn ccd_mc(raw: u32) -> Option<i32> {
    if raw == 0xFFFF_FFFF || raw & CCD_VALID == 0 {
        return None;
    }
    let mc = (raw & CCD_MASK) as i32 * 125 - 49_000;
    if (-20_000..=MAX_TRUSTED_MC).contains(&mc) { Some(mc) } else { None }
}

pub fn ccd_address(offset: u32, die: u32) -> u32 {
    THM_BASE + offset + die * 4
}

pub fn ccd_offset(family: u32, model: u32) -> Option<(u32, u32)> {
    match family {
        0x17 => match model {
            0x01 | 0x08 | 0x11 | 0x18 => Some((0x154, 4)),
            0x31 | 0x60 | 0x68 | 0x71 => Some((0x154, 8)),
            0xa0..=0xaf => Some((0x300, 8)),
            _ => None,
        },
        0x19 => match model {
            0x01 | 0x08 | 0x21 | 0x50..=0x5f => Some((0x154, 8)),
            0x40..=0x4f => Some((0x300, 8)),
            0x60..=0x7f => Some((0x308, 8)),
            0x10..=0x1f | 0xa0..=0xaf => Some((0x300, 12)),
            _ => None,
        },
        0x1A => match model {
            0x00..=0x1f => Some((0x1F0, 16)),
            0x40..=0x4f => Some((0x308, 8)),
            _ => None,
        },
        _ => None,
    }
}

pub fn hottest(dies: &[Option<i32>]) -> Option<i32> {
    dies.iter().flatten().copied().max()
}

fn degrees(mc: i32) -> String {
    format!("{}.{} C", mc / 1000, (mc.abs() % 1000) / 100)
}

pub fn report(raw: u32, family: u32, model: u32, dies: &[Option<i32>]) -> String {
    let mut out = String::new();
    out.push_str(&format!("raw tctl register: {raw:#010x}\n"));
    out.push_str(&format!("range bit 19: {}\n", if raw & RANGE_SEL != 0 { "set" } else { "clear" }));
    out.push_str(&format!("tj select bits 17:16: {}\n", (raw >> 16) & 3));
    out.push_str(&format!("family {family:#x} model {model:#x}\n"));
    match tctl_mc(raw) {
        Some(mc) if mc % 1000 == 0 => out.push_str(&format!("tctl: {} C\n", mc / 1000)),
        Some(mc) => out.push_str(&format!("tctl: {}\n", degrees(mc))),
        None => out.push_str("tctl: no trusted reading\n"),
    }
    for (i, d) in dies.iter().enumerate() {
        match d {
            Some(mc) => out.push_str(&format!("ccd{i}: {}\n", degrees(*mc))),
            None => out.push_str(&format!("ccd{i}: not present\n")),
        }
    }
    if let Some(h) = hottest(dies) {
        out.push_str(&format!("hottest ccd: {}\n", degrees(h)));
    }
    let _: Vec<()> = Vec::new();
    out
}
