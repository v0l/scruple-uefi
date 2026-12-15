use alloc::format;
use alloc::string::String;

use crate::cpureport::BUS_MHZ;

const MISC_EIST: u64 = 1 << 16;
const MISC_TURBO_OFF: u64 = 1 << 38;
const PERF_CTL_RATIO: u64 = 0xff << 8;
const PERF_CTL_TURBO_DISENGAGE: u64 = 1 << 32;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Ask {
    pub ratio: u64,
    pub mhz: u64,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Skip {
    BiosTurboOff,
    NoSpeedStep,
    NoTurboLimit,
}

pub fn plan(turbo: bool, speedstep_cpuid: bool, misc_enable: u64, platform_info: u64, turbo_limits: u64) -> Result<Ask, Skip> {
    if !speedstep_cpuid || misc_enable & MISC_EIST == 0 {
        return Err(Skip::NoSpeedStep);
    }
    if misc_enable & MISC_TURBO_OFF != 0 {
        return Err(Skip::BiosTurboOff);
    }
    let base = (platform_info >> 8) & 0xff;
    let top = turbo_limits & 0xff;
    let ratio = if turbo {
        if top == 0 {
            return Err(Skip::NoTurboLimit);
        }
        top.max(base)
    } else {
        if base == 0 {
            return Err(Skip::NoTurboLimit);
        }
        base
    };
    Ok(Ask { ratio, mhz: ratio * BUS_MHZ })
}

pub fn perf_ctl_with(current: u64, ratio: u64) -> u64 {
    (current & !PERF_CTL_RATIO & !PERF_CTL_TURBO_DISENGAGE) | ((ratio & 0xff) << 8)
}

pub fn skip_text(s: &Skip) -> String {
    String::from(match s {
        Skip::BiosTurboOff => "turbo boost is switched off in the BIOS, so the clock stays at base",
        Skip::NoSpeedStep => "this CPU has no SpeedStep control (or the BIOS disabled it), clock left alone",
        Skip::NoTurboLimit => "the CPU lists no turbo ratio, clock left alone",
    })
}

pub fn ask_text(a: &Ask) -> String {
    format!("asking for ratio {} ({} MHz)", a.ratio, a.mhz)
}
