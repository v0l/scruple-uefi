use core::arch::asm;

use alloc::string::String;

const EC_DATA: u16 = 0x62;
const EC_CMD: u16 = 0x66;
const READ_COMMAND: u8 = 0x80;
const OBF: u8 = 1 << 0;
const IBF: u8 = 1 << 1;
const SPINS: u32 = 100_000;
pub const MAX_PLAUSIBLE_RPM: u32 = 20_000;

unsafe fn inb(port: u16) -> u8 {
    let v: u8;
    asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags));
    v
}

unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}

fn wait_flag(flag: u8, want_set: bool) -> bool {
    for _ in 0..SPINS {
        if (unsafe { inb(EC_CMD) } & flag != 0) == want_set {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn ec_read(register: u8) -> Option<u8> {
    if !wait_flag(IBF, false) {
        return None;
    }
    unsafe { outb(EC_CMD, READ_COMMAND) };
    if !wait_flag(IBF, false) {
        return None;
    }
    unsafe { outb(EC_DATA, register) };
    if !wait_flag(OBF, true) {
        return None;
    }
    Some(unsafe { inb(EC_DATA) })
}

pub fn rpm_from_registers(low: u8, high: u8) -> Option<u32> {
    let rpm = ((high as u32) << 8) | low as u32;
    if rpm == 0xFFFF || rpm > MAX_PLAUSIBLE_RPM { None } else { Some(rpm) }
}

pub struct Fan {
    low: u8,
    high: u8,
}

impl Fan {
    pub fn open(low: u8, high: u8) -> Result<Fan, crate::sysinfo::FanOutcome> {
        use crate::sysinfo::FanOutcome;
        if unsafe { core::arch::x86_64::__cpuid(1).ecx } & (1 << 31) != 0 {
            return Err(FanOutcome::Hypervisor);
        }
        let fan = Fan { low, high };
        let (lo, hi) = match (ec_read(low), ec_read(high)) {
            (Some(l), Some(h)) => (l, h),
            _ => return Err(FanOutcome::NoReply),
        };
        match rpm_from_registers(lo, hi) {
            Some(_) => Ok(fan),
            None => Err(FanOutcome::Implausible { low: lo, high: hi }),
        }
    }

    pub fn read_rpm(&self) -> Option<u32> {
        let low = ec_read(self.low)?;
        let high = ec_read(self.high)?;
        rpm_from_registers(low, high)
    }
}
