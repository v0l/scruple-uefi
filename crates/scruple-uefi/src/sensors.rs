use core::arch::asm;
use core::arch::x86_64::{__cpuid, __cpuid_count};

use crate::thermal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    AmdSmn,
    IntelDts { tjmax: u32 },
}

pub struct Sensor {
    source: Source,
}

fn vendor() -> [u8; 12] {
    let r = unsafe { __cpuid(0) };
    let mut v = [0u8; 12];
    v[0..4].copy_from_slice(&r.ebx.to_le_bytes());
    v[4..8].copy_from_slice(&r.edx.to_le_bytes());
    v[8..12].copy_from_slice(&r.ecx.to_le_bytes());
    v
}

pub struct ClockMeter {
    last: (u64, u64),
    tsc_hz: u64,
    top_and_base: (Option<u64>, Option<u64>),
}

impl ClockMeter {
    pub fn detect(tsc_hz: u64) -> Option<ClockMeter> {
        let intel = &vendor() == b"GenuineIntel";
        let amd = &vendor() == b"AuthenticAMD";
        if !(intel || amd) || tsc_hz == 0 {
            return None;
        }
        let max_leaf = unsafe { __cpuid(0).eax };
        if max_leaf < 6 || unsafe { __cpuid(1).edx } & (1 << 5) == 0 {
            return None;
        }
        if unsafe { __cpuid_count(6, 0).ecx } & 1 == 0 {
            return None;
        }
        let top_and_base = if intel {
            let raw = crate::cpureport::Raw { platform_info: Some(rdmsr(0xCE)), turbo_limits: Some(rdmsr(0x1AD)), ..Default::default() };
            crate::cpureport::top_and_base_mhz(&raw)
        } else {
            (None, Some(tsc_hz / 1_000_000))
        };
        Some(ClockMeter { last: (rdmsr(0xE8), rdmsr(0xE7)), tsc_hz, top_and_base })
    }

    pub fn sample(&mut self) -> Option<crate::cpureport::ClockReading> {
        let now = (rdmsr(0xE8), rdmsr(0xE7));
        let clocks = crate::cpureport::clocks_between(self.last, now);
        self.last = now;
        let effective_mhz = crate::cpureport::effective_mhz(self.tsc_hz, &clocks)?;
        Some(crate::cpureport::ClockReading { effective_mhz, top_mhz: self.top_and_base.0, base_mhz: self.top_and_base.1 })
    }
}

fn hypervisor_present() -> bool {
    unsafe { __cpuid(1).ecx & (1 << 31) != 0 }
}

unsafe fn outl(port: u16, value: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags));
}

unsafe fn inl(port: u16) -> u32 {
    let v: u32;
    asm!("in eax, dx", in("dx") port, out("eax") v, options(nomem, nostack, preserves_flags));
    v
}

fn pci_cfg_read(bus: u8, dev: u8, func: u8, reg: u8) -> u32 {
    let addr = 0x8000_0000u32 | ((bus as u32) << 16) | ((dev as u32) << 11) | ((func as u32) << 8) | (reg as u32 & 0xfc);
    unsafe {
        outl(0xCF8, addr);
        inl(0xCFC)
    }
}

fn pci_cfg_write(bus: u8, dev: u8, func: u8, reg: u8, value: u32) {
    let addr = 0x8000_0000u32 | ((bus as u32) << 16) | ((dev as u32) << 11) | ((func as u32) << 8) | (reg as u32 & 0xfc);
    unsafe {
        outl(0xCF8, addr);
        outl(0xCFC, value);
    }
}

const SMN_INDEX: u8 = 0x60;
const SMN_DATA: u8 = 0x64;
const THM_TCON_CUR_TMP: u32 = 0x0005_9800;

fn smn_read(addr: u32) -> u32 {
    pci_cfg_write(0, 0, 0, SMN_INDEX, addr);
    let v = pci_cfg_read(0, 0, 0, SMN_DATA);
    pci_cfg_write(0, 0, 0, SMN_INDEX, 0);
    v
}

fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags));
    }
    ((hi as u64) << 32) | lo as u64
}

fn wrmsr(msr: u32, value: u64) {
    unsafe {
        asm!("wrmsr", in("ecx") msr, in("eax") value as u32, in("edx") (value >> 32) as u32, options(nomem, nostack, preserves_flags));
    }
}

static TURBO_RATIO: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub fn plan_turbo(want_turbo: bool) -> Result<crate::turbo::Ask, crate::turbo::Skip> {
    if &vendor() != b"GenuineIntel" {
        return Err(crate::turbo::Skip::NoSpeedStep);
    }
    let max_leaf = unsafe { __cpuid(0).eax };
    let msr_ok = unsafe { __cpuid(1).edx } & (1 << 5) != 0;
    let eist = unsafe { __cpuid(1).ecx } & (1 << 7) != 0;
    if !msr_ok || max_leaf < 6 {
        return Err(crate::turbo::Skip::NoSpeedStep);
    }
    crate::turbo::plan(want_turbo, eist, rdmsr(0x1A0), rdmsr(0xCE), rdmsr(0x1AD))
}

pub fn set_turbo_ratio(ratio: u64) {
    TURBO_RATIO.store(ratio, core::sync::atomic::Ordering::SeqCst);
}

pub fn apply_turbo_here() {
    let ratio = TURBO_RATIO.load(core::sync::atomic::Ordering::SeqCst);
    if ratio != 0 {
        wrmsr(0x199, crate::turbo::perf_ctl_with(rdmsr(0x199), ratio));
    }
}

pub fn topology(logical: usize) -> crate::autothreads::Topology {
    let max_leaf = unsafe { __cpuid(0).eax };
    let is_amd = &vendor() == b"AuthenticAMD";
    let cache_leaf = if is_amd { 0x8000_001D } else { 4 };
    let top = if is_amd { unsafe { __cpuid(0x8000_0000).eax } } else { max_leaf };
    let mut levels = alloc::vec::Vec::new();
    if top >= cache_leaf {
        for i in 0..16 {
            let r = unsafe { __cpuid_count(cache_leaf, i) };
            match crate::autothreads::decode_cache(r.eax, r.ebx, r.ecx) {
                Some(c) => levels.push(c),
                None => break,
            }
        }
    }
    let mut per_core = 1;
    if max_leaf >= 0xB {
        let r = unsafe { __cpuid_count(0xB, 0) };
        per_core = crate::autothreads::threads_per_core(r.ebx, r.ecx);
    }
    crate::autothreads::Topology { logical, threads_per_core: per_core, l3_bytes: crate::autothreads::l3_total_bytes(&levels, logical) }
}

static TSC_HZ: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub fn set_tsc_hz(hz: u64) {
    TSC_HZ.store(hz, core::sync::atomic::Ordering::Relaxed);
}

pub fn tsc_hz() -> u64 {
    TSC_HZ.load(core::sync::atomic::Ordering::Relaxed)
}

pub fn intel_report(tsc_hz: u64) -> alloc::string::String {
    let vendor = {
        let r = unsafe { __cpuid(0) };
        let mut v = [0u8; 12];
        v[..4].copy_from_slice(&r.ebx.to_le_bytes());
        v[4..8].copy_from_slice(&r.edx.to_le_bytes());
        v[8..].copy_from_slice(&r.ecx.to_le_bytes());
        v
    };
    if &vendor != b"GenuineIntel" {
        return alloc::string::String::from("clock report is only built for Intel CPUs\n");
    }
    let max_leaf = unsafe { __cpuid(0).eax };
    let leaf1 = unsafe { __cpuid(1) };
    let leaf6 = if max_leaf >= 6 { Some(unsafe { __cpuid_count(6, 0) }) } else { None };
    let has_msr = leaf1.edx & (1 << 5) != 0;
    let has_hwp = leaf6.map(|l| l.eax & (1 << 7) != 0).unwrap_or(false);
    let has_pkg_therm = leaf6.map(|l| l.eax & (1 << 6) != 0).unwrap_or(false);
    let has_aperf = leaf6.map(|l| l.ecx & 1 != 0).unwrap_or(false);
    let read = |ok: bool, msr: u32| if has_msr && ok { Some(rdmsr(msr)) } else { None };
    let hwp_on = read(has_hwp, 0x770);
    let hwp_enabled = hwp_on.map(|v| v & 1 != 0).unwrap_or(false);
    let before = read(has_aperf, 0xE8).zip(read(has_aperf, 0xE7));
    let t0 = unsafe { core::arch::x86_64::_rdtsc() };
    while unsafe { core::arch::x86_64::_rdtsc() } - t0 < tsc_hz / 50 {
        core::hint::spin_loop();
    }
    let after = read(has_aperf, 0xE8).zip(read(has_aperf, 0xE7));
    let clocks = match (before, after) {
        (Some((a0, m0)), Some((a1, m1))) => Some(crate::cpureport::Clocks { aperf: a1.wrapping_sub(a0), mperf: m1.wrapping_sub(m0) }),
        _ => None,
    };
    crate::cpureport::report(&crate::cpureport::Raw {
        platform_info: read(true, 0xCE),
        perf_status: read(true, 0x198),
        turbo_limits: read(true, 0x1AD),
        therm_status: read(true, 0x19C),
        pkg_therm_status: read(has_pkg_therm, 0x1B1),
        temp_target: read(true, 0x1A2),
        hwp_enable: hwp_on,
        hwp_cap: read(hwp_enabled, 0x771),
        hwp_request: read(hwp_enabled, 0x774),
        misc_enable: read(true, 0x1A0),
        perf_ctl: read(true, 0x199),
        clocks,
        tsc_hz,
    })
}

pub fn cpu_report() -> alloc::string::String {
    if &vendor() == b"AuthenticAMD" {
        amd_report()
    } else {
        intel_report(tsc_hz())
    }
}

pub fn amd_report() -> alloc::string::String {
    let leaf1 = unsafe { __cpuid(1) };
    let base = (leaf1.eax >> 8) & 0xf;
    let ext_family = (leaf1.eax >> 20) & 0xff;
    let family = if base == 0xf { base + ext_family } else { base };
    let model = ((leaf1.eax >> 4) & 0xf) | (((leaf1.eax >> 16) & 0xf) << 4);
    let raw = smn_read(THM_TCON_CUR_TMP);
    let dies: alloc::vec::Vec<Option<i32>> = match crate::amdtemp::ccd_offset(family, model) {
        Some((offset, count)) => (0..count).map(|d| crate::amdtemp::ccd_mc(smn_read(crate::amdtemp::ccd_address(offset, d)))).collect(),
        None => alloc::vec::Vec::new(),
    };
    crate::amdtemp::report(raw, family, model, &dies)
}

impl Sensor {
    pub fn detect() -> Result<Sensor, &'static str> {
        if hypervisor_present() {
            return Err("running under a hypervisor, no real sensors");
        }
        let v = vendor();
        if &v == b"AuthenticAMD" {
            let id = pci_cfg_read(0, 0, 0, 0);
            if id & 0xffff != 0x1022 {
                return Err("AMD host bridge not found at 00:00.0");
            }
            let raw = smn_read(THM_TCON_CUR_TMP);
            if crate::amdtemp::tctl_mc(raw).is_none() {
                return Err("AMD thermal register returned nothing trusted");
            }
            return Ok(Sensor { source: Source::AmdSmn });
        }
        if &v == b"GenuineIntel" {
            let max_leaf = unsafe { __cpuid(0).eax };
            if max_leaf < 6 {
                return Err("CPU has no thermal leaf");
            }
            let dts = unsafe { __cpuid_count(6, 0).eax } & 1 != 0;
            if !dts {
                return Err("CPU reports no digital thermal sensor");
            }
            let tjmax = thermal::intel_tjmax(rdmsr(0x1A2));
            let status = rdmsr(0x19C);
            if thermal::intel_decode(status, tjmax).is_none() {
                return Err("Intel thermal status not valid");
            }
            return Ok(Sensor { source: Source::IntelDts { tjmax } });
        }
        Err("unknown CPU vendor")
    }

    pub fn name(&self) -> &'static str {
        match self.source {
            Source::AmdSmn => "AMD SMN Tctl",
            Source::IntelDts { .. } => "Intel DTS",
        }
    }

    pub fn read_millicelsius(&self) -> Option<i32> {
        match self.source {
            Source::AmdSmn => crate::amdtemp::tctl_mc(smn_read(THM_TCON_CUR_TMP)),
            Source::IntelDts { tjmax } => thermal::intel_decode(rdmsr(0x19C), tjmax),
        }
    }
}
