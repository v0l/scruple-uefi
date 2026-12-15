use alloc::format;
use alloc::string::{String, ToString};

use crate::stats::ShareEntry;

pub const MAX_ROWS: usize = 24;
pub const DESIGN_HEIGHT_DP: f32 = 1080.0;
pub const MIN_WIDTH_DP: f32 = 1400.0;
const ROW_DP: f32 = 32.0;
const FIXED_DP: f32 = 720.0;

pub fn rows_for(height_dp: f32) -> usize {
    (((height_dp - FIXED_DP) / ROW_DP) as i32).clamp(2, MAX_ROWS as i32) as usize
}

pub fn hashrate_line(hps: u64, active: usize, available: usize, total: u64, full_mem: bool, temp_mc: Option<i32>) -> String {
    let temp = temp_mc.map_or(String::from("n/a"), |m| format!("{}C", m / 1000));
    let mode = if full_mem { "full" } else { "light" };
    let threads = |n: usize| if n == 1 { "thread" } else { "threads" };
    if active == available {
        format!("hashrate {hps} H/s on {active} {} total {total} mode {mode} temp {temp}", threads(active))
    } else {
        format!("hashrate {hps} H/s on {active} of {available} threads total {total} mode {mode} temp {temp}")
    }
}

pub fn rate_text(hps: f32) -> String {
    if hps >= 1_000_000.0 {
        format!("{:.2} MH/s", hps / 1_000_000.0)
    } else if hps >= 1_000.0 {
        format!("{:.2} kH/s", hps / 1_000.0)
    } else {
        format!("{:.0} H/s", hps)
    }
}

pub fn duration_text(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86_400, secs / 3_600 % 24, secs / 60 % 60, secs % 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m {s}s")
    } else {
        format!("{m}m {s}s")
    }
}

pub fn clock_text(unix: u64) -> String {
    let t = unix % 86_400;
    format!("{:02}:{:02}:{:02}", t / 3_600, t / 60 % 60, t % 60)
}

pub fn short_address(a: &str) -> String {
    if a.len() <= 20 || !a.is_ascii() {
        a.to_string()
    } else {
        format!("{}...{}", &a[..10], &a[a.len() - 6..])
    }
}

pub fn share_line(e: &ShareEntry, now_unix_secs: u64) -> String {
    let ago = now_unix_secs.saturating_sub(e.at_secs);
    let verdict = if e.block {
        "BLOCK"
    } else if e.accepted {
        "accepted"
    } else {
        "rejected"
    };
    let reason = if e.reason.is_empty() {
        String::new()
    } else {
        format!(" ({})", e.reason)
    };
    format!("{} ago  {verdict}  diff {}{reason}", duration_text(ago), e.difficulty)
}
