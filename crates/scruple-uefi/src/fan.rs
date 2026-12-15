use core::arch::asm;

use alloc::string::String;

use crate::smbios::{self, SystemInfo};

const EC_DATA: u16 = 0x62;
const EC_CMD: u16 = 0x66;
const READ_COMMAND: u8 = 0x80;
const OBF: u8 = 1 << 0;
const IBF: u8 = 1 << 1;
const FAN_LOW: u8 = 0x84;
const FAN_HIGH: u8 = 0x85;
const SPINS: u32 = 100_000;

unsafe fn inb(port: u16) -> u8 {
    let v: u8;
    asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags));
    v
}

unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}

fn wait_clear(flag: u8) -> bool {
    for _ in 0..SPINS {
        if unsafe { inb(EC_CMD) } & flag == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn wait_set(flag: u8) -> bool {
    for _ in 0..SPINS {
        if unsafe { inb(EC_CMD) } & flag != 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn ec_read(register: u8) -> Option<u8> {
    if !wait_clear(IBF) {
        return None;
    }
    unsafe { outb(EC_CMD, READ_COMMAND) };
    if !wait_clear(IBF) {
        return None;
    }
    unsafe { outb(EC_DATA, register) };
    if !wait_set(OBF) {
        return None;
    }
    Some(unsafe { inb(EC_DATA) })
}

pub struct Fan {
    pub machine: String,
}

fn system_info() -> Option<SystemInfo> {
    use uefi::table::cfg::ConfigTableEntry;
    uefi::system::with_config_table(|entries| {
        for e in entries {
            if e.guid == ConfigTableEntry::SMBIOS3_GUID {
                return smbios3_system(e.address as *const u8);
            }
        }
        None
    })
}

fn smbios3_system(entry: *const u8) -> Option<SystemInfo> {
    if entry.is_null() {
        return None;
    }
    let (len, addr) = unsafe {
        let len = u32::from_le_bytes([*entry.add(0x0c), *entry.add(0x0d), *entry.add(0x0e), *entry.add(0x0f)]);
        let mut a = [0u8; 8];
        for (i, b) in a.iter_mut().enumerate() {
            *b = *entry.add(0x10 + i);
        }
        (len as usize, u64::from_le_bytes(a) as *const u8)
    };
    if addr.is_null() || len == 0 || len > 1 << 20 {
        return None;
    }
    let table = unsafe { core::slice::from_raw_parts(addr, len) };
    smbios::parse_system_info(table)
}

impl Fan {
    pub fn detect() -> Result<Fan, String> {
        if unsafe { core::arch::x86_64::__cpuid(1).ecx } & (1 << 31) != 0 {
            return Err(String::from("running under a hypervisor"));
        }
        let info = system_info().ok_or_else(|| String::from("no SMBIOS system record"))?;
        if !info.is_thinkpad() {
            return Err(alloc::format!("{} {} has no known fan register", info.manufacturer, info.version));
        }
        let fan = Fan { machine: info.version };
        match fan.read_rpm() {
            Some(_) => Ok(fan),
            None => Err(String::from("the embedded controller did not answer")),
        }
    }

    pub fn read_rpm(&self) -> Option<u32> {
        let low = ec_read(FAN_LOW)?;
        let high = ec_read(FAN_HIGH)?;
        smbios::fan_rpm_from_registers(low, high)
    }
}
