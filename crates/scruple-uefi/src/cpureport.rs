use alloc::format;
use alloc::string::String;

#[derive(Default, Clone, Copy)]
pub struct Raw {
    pub platform_info: Option<u64>,
    pub perf_status: Option<u64>,
    pub turbo_limits: Option<u64>,
    pub therm_status: Option<u64>,
    pub pkg_therm_status: Option<u64>,
    pub temp_target: Option<u64>,
    pub hwp_enable: Option<u64>,
    pub hwp_cap: Option<u64>,
    pub hwp_request: Option<u64>,
    pub misc_enable: Option<u64>,
    pub perf_ctl: Option<u64>,
    pub clocks: Option<Clocks>,
    pub tsc_hz: u64,
}

#[derive(Clone, Copy)]
pub struct Clocks {
    pub aperf: u64,
    pub mperf: u64,
}

pub const BUS_MHZ: u64 = 100;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct ClockReading {
    pub effective_mhz: u64,
    pub top_mhz: Option<u64>,
    pub base_mhz: Option<u64>,
}

pub fn clocks_between(before: (u64, u64), now: (u64, u64)) -> Clocks {
    Clocks { aperf: now.0.wrapping_sub(before.0), mperf: now.1.wrapping_sub(before.1) }
}

pub fn top_and_base_mhz(raw: &Raw) -> (Option<u64>, Option<u64>) {
    let base = raw.platform_info.map(|p| ((p >> 8) & 0xff) * BUS_MHZ).filter(|m| *m != 0);
    let turbo = raw.turbo_limits.map(|t| (t & 0xff) * BUS_MHZ).filter(|m| *m != 0);
    let top = match (turbo, base) {
        (Some(t), Some(b)) => Some(t.max(b)),
        (Some(t), None) => Some(t),
        (None, b) => b,
    };
    (top, base)
}

pub fn reading(raw: &Raw) -> Option<ClockReading> {
    if raw.tsc_hz == 0 {
        return None;
    }
    let effective_mhz = effective_mhz(raw.tsc_hz, raw.clocks.as_ref()?)?;
    let (top_mhz, base_mhz) = top_and_base_mhz(raw);
    Some(ClockReading { effective_mhz, top_mhz, base_mhz })
}

pub fn clock_value(c: &ClockReading) -> String {
    format!("{} MHz", c.effective_mhz)
}

pub fn clock_hint(c: &ClockReading) -> String {
    let top = c.top_mhz.filter(|m| *m != 0);
    let base = c.base_mhz.filter(|m| *m != 0);
    match (top, base) {
        (Some(top), _) => format!("{}% of {top} MHz", (c.effective_mhz * 100 / top).min(100)),
        (None, Some(base)) => format!("{}% of base {base} MHz", c.effective_mhz * 100 / base),
        (None, None) => String::new(),
    }
}

pub fn effective_mhz(tsc_hz: u64, c: &Clocks) -> Option<u64> {
    if c.mperf == 0 {
        return None;
    }
    Some((tsc_hz as u128 * c.aperf as u128 / c.mperf as u128 / 1_000_000) as u64)
}

fn ratio_line(label: &str, ratio: u64) -> String {
    format!("{label}: ratio {ratio} ({} MHz)\n", ratio * BUS_MHZ)
}

pub fn report(raw: &Raw) -> String {
    let mut out = String::new();
    if let Some(p) = raw.platform_info {
        out.push_str(&ratio_line("base clock", (p >> 8) & 0xff));
        let lowest = (p >> 40) & 0xff;
        if lowest != 0 {
            out.push_str(&ratio_line("lowest clock", lowest));
        }
    }
    if let Some(m) = raw.misc_enable {
        out.push_str(&format!("turbo boost: {}\n", if m & (1 << 38) != 0 { "disabled by the BIOS" } else { "allowed" }));
        out.push_str(&format!("speedstep: {}\n", if m & (1 << 16) != 0 { "enabled" } else { "disabled" }));
    }
    if let Some(c) = raw.perf_ctl {
        out.push_str(&ratio_line("asked for by the control register", (c >> 8) & 0xff));
    }
    if let Some(s) = raw.perf_status {
        out.push_str(&ratio_line("requested now (perf status)", (s >> 8) & 0xff));
    }
    if let Some(t) = raw.turbo_limits {
        out.push_str(&ratio_line("turbo limit, 1 core active", t & 0xff));
        out.push_str(&ratio_line("turbo limit, 8 cores active", (t >> 56) & 0xff));
    }
    match (raw.hwp_enable, raw.hwp_cap, raw.hwp_request) {
        (Some(e), cap, req) => {
            let on = e & 1 != 0;
            out.push_str(&format!("hardware p-states: {}\n", if on { "on" } else { "off" }));
            if let Some(c) = cap {
                out.push_str(&format!(
                    "  capability: highest {} guaranteed {} efficient {} lowest {}\n",
                    c & 0xff,
                    (c >> 8) & 0xff,
                    (c >> 16) & 0xff,
                    (c >> 24) & 0xff
                ));
            }
            if let Some(r) = req {
                out.push_str(&format!(
                    "  request: min {} max {} desired {} energy bias {}\n",
                    r & 0xff,
                    (r >> 8) & 0xff,
                    (r >> 16) & 0xff,
                    (r >> 24) & 0xff
                ));
            }
        }
        _ => out.push_str("hardware p-states: not supported\n"),
    }
    let tjmax = raw.temp_target.map(|t| ((t >> 16) & 0xff) as i64).filter(|t| *t != 0).unwrap_or(100);
    if let Some(s) = raw.therm_status {
        let valid = s & (1 << 31) != 0;
        let readout = ((s >> 16) & 0x7f) as i64;
        out.push_str(&format!("core 0 sensor: {} C below the limit {readout}, valid {valid}, so {} C (tjmax {tjmax})\n", readout, tjmax - readout));
        out.push_str(&format!("  throttling now: {}, since reset: {}\n", s & 1 != 0, s & 2 != 0));
    }
    if let Some(s) = raw.pkg_therm_status {
        let valid = s & (1 << 31) != 0;
        let readout = ((s >> 16) & 0x7f) as i64;
        out.push_str(&format!("package sensor: {} C, valid {valid}\n", tjmax - readout));
    }
    match raw.clocks.as_ref().and_then(|c| effective_mhz(raw.tsc_hz, c)) {
        Some(mhz) => out.push_str(&format!("effective clock of the boot core while mining: {mhz} MHz (tsc {} MHz)\n", raw.tsc_hz / 1_000_000)),
        None => out.push_str("effective clock: not measurable on this CPU\n"),
    }
    out
}
