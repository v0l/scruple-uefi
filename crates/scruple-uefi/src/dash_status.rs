use alloc::format;
use alloc::string::String;

use crate::stats::ShareEntry;

pub const GOOD: u32 = 0x3FB56B;
pub const WARN: u32 = 0xE0A93B;
pub const BAD: u32 = 0xD9534F;
pub const IDLE: u32 = 0x6F7B96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Good,
    Warn,
    Bad,
    Idle,
}

impl Level {
    pub fn rgb(self) -> u32 {
        match self {
            Level::Good => GOOD,
            Level::Warn => WARN,
            Level::Bad => BAD,
            Level::Idle => IDLE,
        }
    }
}

pub fn phase_level(status: &str) -> Level {
    let s = status.to_ascii_lowercase();
    if s == "mining" {
        Level::Good
    } else if s.contains("fail") || s.contains("error") || s.contains("too hot") || s.contains("stopped") {
        Level::Bad
    } else if s.is_empty() {
        Level::Idle
    } else {
        Level::Warn
    }
}

pub fn temp_level(temp_c: Option<f32>, target_c: i32, crit_c: i32) -> Level {
    match temp_c {
        None => Level::Idle,
        Some(t) if t >= crit_c as f32 => Level::Bad,
        Some(t) if t > target_c as f32 => Level::Warn,
        Some(_) => Level::Good,
    }
}

pub fn temp_fraction(temp_c: Option<f32>, crit_c: i32) -> f32 {
    match temp_c {
        Some(t) if crit_c > 0 => (t / crit_c as f32).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

pub fn rate_fraction(hps: f32, best: f32) -> f32 {
    if best <= 0.0 { 0.0 } else { (hps / best).clamp(0.0, 1.0) }
}

pub fn thread_fraction(active: usize, total: usize) -> f32 {
    if total == 0 { 0.0 } else { (active as f32 / total as f32).clamp(0.0, 1.0) }
}

pub fn share_level(accepted: u64, rejected: u64) -> Level {
    let total = accepted + rejected;
    if total == 0 {
        Level::Idle
    } else if rejected == 0 {
        Level::Good
    } else if rejected * 100 <= total * 5 {
        Level::Warn
    } else {
        Level::Bad
    }
}

pub fn share_badge(e: &ShareEntry) -> (&'static str, Level) {
    if e.block {
        ("BLOCK", Level::Good)
    } else if e.accepted {
        ("OK", Level::Good)
    } else {
        ("REJECTED", Level::Bad)
    }
}

pub fn share_detail(e: &ShareEntry, now_unix_secs: u64) -> String {
    let ago = crate::dash_text::duration_text(now_unix_secs.saturating_sub(e.at_secs));
    let reason = if e.reason.is_empty() { String::new() } else { format!("  {}", e.reason) };
    format!("{ago} ago  diff {}{reason}", e.difficulty)
}

pub fn event_level(line: &str) -> Level {
    let l = line.to_ascii_lowercase();
    if l.contains("rejected") || l.contains("accepted=false") || l.contains("failed") || l.contains("error") || l.contains("panic") {
        Level::Bad
    } else if l.starts_with("thermal:") || l.contains("lost") || l.contains("reconnect") || l.contains("timeout") || l.contains("skipped") {
        Level::Warn
    } else if l.contains("accepted=true") || l.starts_with("share found") {
        Level::Good
    } else {
        Level::Idle
    }
}
