pub const HYSTERESIS_MC: i32 = 5_000;
pub const MIN_PLAUSIBLE_MC: i32 = -20_000;
pub const MAX_PLAUSIBLE_MC: i32 = 150_000;

pub fn plausible(mc: i32) -> Option<i32> {
    if (MIN_PLAUSIBLE_MC..=MAX_PLAUSIBLE_MC).contains(&mc) {
        Some(mc)
    } else {
        None
    }
}

pub fn amd_decode(raw: u32) -> Option<i32> {
    if raw == 0xFFFF_FFFF {
        return None;
    }
    let mut mc = ((raw >> 21) as i32) * 125;
    if raw & (1 << 19) != 0 {
        mc -= 49_000;
    }
    plausible(mc)
}

pub fn intel_tjmax(temperature_target: u64) -> u32 {
    let t = ((temperature_target >> 16) & 0xff) as u32;
    if t == 0 {
        100
    } else {
        t
    }
}

pub fn intel_decode(therm_status: u64, tjmax: u32) -> Option<i32> {
    if therm_status & (1 << 31) == 0 {
        return None;
    }
    let readout = ((therm_status >> 16) & 0x7f) as i32;
    plausible((tjmax as i32 - readout) * 1000)
}

pub fn triangle_mc(start_c: i32, peak_c: i32, half_period_s: u64, elapsed_s: u64) -> i32 {
    let half = half_period_s.max(1);
    let phase = elapsed_s % (2 * half);
    let up = if phase < half { phase } else { 2 * half - phase } as i32;
    let span = peak_c - start_c;
    (start_c * 1000) + span * 1000 * up / half as i32
}

pub struct Controller {
    max_mc: i32,
    crit_mc: i32,
    total: usize,
    active: usize,
    enforce: bool,
}

impl Controller {
    pub fn new(total: usize, max_c: i32, crit_c: i32) -> Self {
        let total = total.max(1);
        Self { max_mc: max_c * 1000, crit_mc: crit_c.max(max_c) * 1000, total, active: total, enforce: true }
    }

    pub fn monitor_only(mut self) -> Self {
        self.enforce = false;
        self
    }

    pub fn enforcing(&self) -> bool {
        self.enforce
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn update(&mut self, reading_mc: Option<i32>) -> usize {
        if !self.enforce {
            return self.active;
        }
        let Some(t) = reading_mc else {
            return self.active;
        };
        if t >= self.crit_mc {
            self.active = 0;
        } else if t > self.max_mc {
            let step = (self.total / 4).max(1);
            self.active = self.active.saturating_sub(step).max(1);
        } else if t < self.max_mc - HYSTERESIS_MC && self.active < self.total {
            self.active += 1;
        }
        self.active
    }
}
