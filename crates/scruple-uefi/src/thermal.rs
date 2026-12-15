pub const HYSTERESIS_MC: i32 = 5_000;
pub const SOAK_MS: u64 = 90_000;
pub const DOWN_MS: u64 = 20_000;
pub const UP_MS: u64 = 60_000;
pub const RESUME_BELOW_TARGET_MC: i32 = 3_000;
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
    target_mc: i32,
    crit_mc: i32,
    total: usize,
    active: usize,
    enforce: bool,
    over_since: Option<u64>,
    last_step_ms: u64,
    stopped: bool,
}

impl Controller {
    pub fn new(total: usize, target_c: i32, crit_c: i32) -> Self {
        let total = total.max(1);
        Self {
            target_mc: target_c * 1000,
            crit_mc: crit_c.max(target_c + 1) * 1000,
            total,
            active: total,
            enforce: true,
            over_since: None,
            last_step_ms: 0,
            stopped: false,
        }
    }

    pub fn monitor_only(mut self) -> Self {
        self.enforce = false;
        self
    }

    pub fn set_total(&mut self, total: usize) {
        self.total = total.max(1);
        self.active = self.total;
        self.over_since = None;
        self.stopped = false;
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

    pub fn update(&mut self, reading_mc: Option<i32>, now_ms: u64) -> usize {
        if !self.enforce {
            return self.active;
        }
        let Some(t) = reading_mc else {
            return self.active;
        };
        if t >= self.crit_mc {
            self.active = 0;
            self.stopped = true;
            self.over_since = None;
            self.last_step_ms = now_ms;
            return self.active;
        }
        if self.stopped {
            if t < self.target_mc - RESUME_BELOW_TARGET_MC && now_ms.saturating_sub(self.last_step_ms) >= UP_MS {
                self.stopped = false;
                self.active = 1;
                self.last_step_ms = now_ms;
            }
            return self.active;
        }
        if t > self.target_mc {
            let since = *self.over_since.get_or_insert(now_ms);
            let soaked = now_ms.saturating_sub(since) >= SOAK_MS;
            if soaked && self.active > 1 && now_ms.saturating_sub(self.last_step_ms) >= DOWN_MS {
                self.active -= 1;
                self.last_step_ms = now_ms;
            }
        } else {
            self.over_since = None;
            if t < self.target_mc - HYSTERESIS_MC
                && self.active < self.total
                && now_ms.saturating_sub(self.last_step_ms) >= UP_MS
            {
                self.active += 1;
                self.last_step_ms = now_ms;
            }
        }
        self.active
    }
}
