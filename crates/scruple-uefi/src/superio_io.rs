use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::portio::{inb, outb};
use crate::superio::{self, Chip, Family, Found};

fn read_reg(port: u16, reg: u8) -> u8 {
    unsafe {
        outb(port, reg);
        inb(port + 1)
    }
}

fn write_reg(port: u16, reg: u8, value: u8) {
    unsafe {
        outb(port, reg);
        outb(port + 1, value);
    }
}

fn read_id(port: u16) -> u16 {
    ((read_reg(port, superio::REG_ID_HIGH) as u16) << 8) | read_reg(port, superio::REG_ID_LOW) as u16
}

fn read_vendor(port: u16) -> u16 {
    ((read_reg(port, superio::REG_VENDOR_HIGH) as u16) << 8) | read_reg(port, superio::REG_VENDOR_LOW) as u16
}

fn hwm_of(port: u16, ldn: u8) -> (Option<u16>, Option<bool>) {
    write_reg(port, superio::REG_LDN, ldn);
    let base = superio::base_from_regs(read_reg(port, superio::REG_BASE_HIGH), read_reg(port, superio::REG_BASE_LOW));
    let active = read_reg(port, superio::REG_ACTIVE) & 1 != 0;
    (base, Some(active))
}

fn try_ite(port: u16) -> Option<Found> {
    for b in superio::ite_enter(port) {
        unsafe { outb(port, b) };
    }
    let found = superio::classify_ite(read_id(port)).map(|chip| {
        let (base, active) = hwm_of(port, superio::ITE_HWM_LDN);
        Found { chip, base, active }
    });
    write_reg(port, superio::ITE_EXIT_REG, superio::ITE_EXIT_VALUE);
    found
}

fn try_nuvoton(port: u16) -> Option<Found> {
    for b in superio::NUVOTON_ENTER {
        unsafe { outb(port, b) };
    }
    let found = superio::classify_nuvoton(read_id(port), read_vendor(port)).map(|chip| {
        let ldn = if chip.family == Family::Fintek { superio::ITE_HWM_LDN } else { superio::NUVOTON_HWM_LDN };
        let (base, active) = hwm_of(port, ldn);
        Found { chip, base, active }
    });
    unsafe { outb(port, superio::NUVOTON_EXIT) };
    found
}

pub fn probe() -> Vec<(u16, Found)> {
    let mut out = Vec::new();
    for port in superio::PORTS {
        if let Some(f) = try_ite(port) {
            out.push((port, f));
        } else if let Some(f) = try_nuvoton(port) {
            out.push((port, f));
        }
    }
    out
}

pub fn probe_lines() -> Vec<String> {
    let found = probe();
    if found.is_empty() {
        return alloc::vec![superio::none_line()];
    }
    found.iter().map(|(p, f)| superio::report_line(*p, f)).collect()
}

fn hwm_read(base: u16, reg: u8) -> u8 {
    unsafe {
        outb(base + 5, reg);
        inb(base + 6)
    }
}

fn hwm_write(base: u16, reg: u8, value: u8) {
    unsafe {
        outb(base + 5, reg);
        outb(base + 6, value);
    }
}

fn dump_bank(base: u16, out: &mut String) {
    for row in 0..16u8 {
        out.push_str(&format!("{:02x}:", row * 16));
        for col in 0..16u8 {
            out.push_str(&format!(" {:02x}", hwm_read(base, row * 16 + col)));
        }
        out.push('\n');
    }
}

pub fn dump() -> String {
    let mut out = String::new();
    let found = probe();
    if found.is_empty() {
        out.push_str(&superio::none_line());
        out.push('\n');
        return out;
    }
    for (port, f) in &found {
        out.push_str(&superio::report_line(*port, f));
        out.push('\n');
        let Some(base) = f.base else {
            continue;
        };
        if f.active != Some(true) {
            out.push_str("hardware monitor is disabled, not reading it\n");
            continue;
        }
        match f.chip.family {
            Family::Ite => {
                out.push_str("bank 0 (hwm index at base+5, data at base+6)\n");
                dump_bank(base, &mut out);
            }
            Family::Nuvoton => {
                let saved = hwm_read(base, 0x4E);
                for bank in 0..8u8 {
                    hwm_write(base, 0x4E, bank);
                    out.push_str(&format!("bank {bank}\n"));
                    dump_bank(base, &mut out);
                }
                hwm_write(base, 0x4E, saved);
            }
            Family::Fintek => out.push_str("register dump for this family is not implemented\n"),
        }
    }
    out
}

pub fn chip_of(found: &[(u16, Found)]) -> Option<&Chip> {
    found.first().map(|(_, f)| &f.chip)
}

pub struct HwFans {
    base: u16,
}

impl HwFans {
    pub fn open() -> Option<(HwFans, Chip, u16)> {
        let found = probe();
        for (_, f) in found {
            if f.chip.family != Family::Ite || f.active != Some(true) {
                continue;
            }
            let Some(base) = f.base else {
                continue;
            };
            let fans = HwFans { base };
            if fans.read().iter().any(|r| r.is_some()) {
                return Some((fans, f.chip, base));
            }
        }
        None
    }

    pub fn read(&self) -> [Option<u32>; 5] {
        let mut out = [None; 5];
        for (i, (lo, hi)) in superio::ITE_TACH.iter().enumerate() {
            let count = ((hwm_read(self.base, *hi) as u16) << 8) | hwm_read(self.base, *lo) as u16;
            out[i] = superio::ite_tach_rpm(count);
        }
        out
    }
}
