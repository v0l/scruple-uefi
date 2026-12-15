use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use glass_bench_core::samples::SampleRing;

pub const SAMPLE_SECS: u64 = 10;
pub const SERIES_LEN: usize = 180;
pub const WINDOW_SECS: u64 = SAMPLE_SECS * SERIES_LEN as u64;
pub const LOG_LINES: usize = 200;
pub const SHARES_KEPT: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct ShareEntry {
    pub at_secs: u64,
    pub accepted: bool,
    pub block: bool,
    pub difficulty: u64,
    pub reason: String,
}

pub struct Stats {
    pub hashrate: SampleRing,
    pub temp: SampleRing,
    pub fan: SampleRing,
    pub threads: SampleRing,
    pub shares: VecDeque<ShareEntry>,
    pub log: VecDeque<String>,
    pub accepted: u64,
    pub rejected: u64,
    pub blocks: u64,
    pub hashes: u64,
    pub cores: usize,
    pub active: usize,
    pub temp_c: Option<f32>,
    pub fan_rpm: Option<u32>,
    pub status: String,
    pub pool: String,
    pub address: String,
    pub worker: String,
    pub ip: String,
    pub height: u64,
    pub difficulty: u64,
    pub reconnects: u64,
    pub uptime_secs: u64,
    pub unix_time: u64,
    pub full_mem: bool,
    pub sensor: String,
    pub machine: String,
    pub cpu: String,
    pub memory: String,
    pub fan_note: String,
    pub fan_present: bool,
    pub clock_value: String,
    pub clock_hint: String,
    pub temp_target_c: i32,
    pub temp_crit_c: i32,
    best_hps: f32,
    pending: Pending,
    last_push_secs: Option<u64>,
}

#[derive(Default, Clone, Copy)]
struct Pending {
    hps: f32,
    hps_n: u32,
    temp: f32,
    temp_n: u32,
    fan: f32,
    fan_n: u32,
    threads: f32,
    threads_n: u32,
}

impl Pending {
    fn mean(sum: f32, n: u32) -> Option<f32> {
        if n == 0 { None } else { Some(sum / n as f32) }
    }
}

impl Default for Stats {
    fn default() -> Self {
        Self::new()
    }
}

impl Stats {
    pub fn new() -> Stats {
        Stats {
            hashrate: SampleRing::new(SERIES_LEN),
            temp: SampleRing::new(SERIES_LEN),
            fan: SampleRing::new(SERIES_LEN),
            threads: SampleRing::new(SERIES_LEN),
            shares: VecDeque::new(),
            log: VecDeque::new(),
            accepted: 0,
            rejected: 0,
            blocks: 0,
            hashes: 0,
            cores: 0,
            active: 0,
            temp_c: None,
            fan_rpm: None,
            status: String::from("starting"),
            pool: String::new(),
            address: String::new(),
            worker: String::new(),
            ip: String::new(),
            height: 0,
            difficulty: 0,
            reconnects: 0,
            uptime_secs: 0,
            unix_time: 0,
            full_mem: false,
            sensor: String::new(),
            machine: String::new(),
            cpu: String::new(),
            memory: String::new(),
            fan_note: String::new(),
            fan_present: false,
            clock_value: String::new(),
            clock_hint: String::new(),
            temp_target_c: 0,
            temp_crit_c: 0,
            best_hps: 0.0,
            pending: Pending::default(),
            last_push_secs: None,
        }
    }

    pub fn reset_session(&mut self) {
        self.accepted = 0;
        self.rejected = 0;
        self.blocks = 0;
        self.hashes = 0;
        self.shares.clear();
        self.hashrate.clear();
        self.temp.clear();
        self.fan.clear();
        self.threads.clear();
        self.best_hps = 0.0;
        self.pending = Pending::default();
        self.last_push_secs = None;
        self.height = 0;
        self.difficulty = 0;
        self.reconnects = 0;
        self.temp_c = None;
        self.fan_rpm = None;
        self.clock_value.clear();
        self.clock_hint.clear();
    }

    pub fn sample(&mut self, hps: f32, now_secs: u64) {
        if hps > self.best_hps {
            self.best_hps = hps;
        }
        self.pending.hps += hps;
        self.pending.hps_n += 1;
        self.pending.threads += self.active as f32;
        self.pending.threads_n += 1;
        if let Some(t) = self.temp_c {
            self.pending.temp += t;
            self.pending.temp_n += 1;
        }
        if let Some(r) = self.fan_rpm {
            self.pending.fan += r as f32;
            self.pending.fan_n += 1;
        }
        let due = match self.last_push_secs {
            None => true,
            Some(last) => now_secs.saturating_sub(last) >= SAMPLE_SECS,
        };
        if !due {
            return;
        }
        self.last_push_secs = Some(now_secs);
        let p = core::mem::take(&mut self.pending);
        if let Some(v) = Pending::mean(p.hps, p.hps_n) {
            self.hashrate.push(v);
        }
        if let Some(v) = Pending::mean(p.threads, p.threads_n) {
            self.threads.push(v);
        }
        if let Some(v) = Pending::mean(p.temp, p.temp_n) {
            self.temp.push(v);
        }
        if let Some(v) = Pending::mean(p.fan, p.fan_n) {
            self.fan.push(v);
        }
    }

    pub fn current_hashrate(&self) -> f32 {
        self.hashrate.latest().unwrap_or(0.0)
    }

    pub fn best_hashrate(&self) -> f32 {
        self.best_hps
    }

    pub fn average_hashrate(&self) -> f32 {
        let v = self.hashrate.ordered();
        if v.is_empty() {
            return 0.0;
        }
        v.iter().sum::<f32>() / v.len() as f32
    }

    pub fn record_share(&mut self, entry: ShareEntry) {
        if entry.accepted {
            self.accepted += 1;
        } else {
            self.rejected += 1;
        }
        if entry.block {
            self.blocks += 1;
        }
        self.shares.push_front(entry);
        while self.shares.len() > SHARES_KEPT {
            self.shares.pop_back();
        }
    }

    pub fn push_log(&mut self, line: &str) {
        self.log.push_back(String::from(line));
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }

    pub fn last_log(&self, n: usize) -> Vec<&str> {
        let skip = self.log.len().saturating_sub(n);
        self.log.iter().skip(skip).map(String::as_str).collect()
    }
}

struct Shared {
    busy: AtomicBool,
    stats: UnsafeCell<Option<Stats>>,
    outbox: UnsafeCell<Vec<String>>,
    console: AtomicBool,
}

unsafe impl Sync for Shared {}

static SHARED: Shared = Shared {
    busy: AtomicBool::new(false),
    stats: UnsafeCell::new(None),
    outbox: UnsafeCell::new(Vec::new()),
    console: AtomicBool::new(true),
};

fn locked<R>(f: impl FnOnce(&mut Stats, &mut Vec<String>) -> R) -> Option<R> {
    if SHARED
        .busy
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return None;
    }
    let out = unsafe {
        let stats = (*SHARED.stats.get()).get_or_insert_with(Stats::new);
        f(stats, &mut *SHARED.outbox.get())
    };
    SHARED.busy.store(false, Ordering::Release);
    Some(out)
}

pub fn with<R>(f: impl FnOnce(&mut Stats) -> R) -> Option<R> {
    locked(|s, _| f(s))
}

static BUSY_HOOK: core::sync::atomic::AtomicPtr<()> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

pub fn set_busy_hook(f: fn(u64)) {
    BUSY_HOOK.store(f as *mut (), Ordering::Release);
}

pub fn note_dataset_progress(pct: u64) {
    let p = BUSY_HOOK.load(Ordering::Acquire);
    if !p.is_null() {
        let f: fn(u64) = unsafe { core::mem::transmute(p) };
        f(pct);
    }
}

pub fn console_enabled() -> bool {
    SHARED.console.load(Ordering::Relaxed)
}

pub fn set_console(on: bool) {
    SHARED.console.store(on, Ordering::Relaxed);
}

pub fn log_line(line: &str) {
    let console = console_enabled();
    let _ = locked(|s, out| {
        s.push_log(line);
        if !console {
            out.push(String::from(line));
        }
    });
}

pub fn drain_outbox() -> Vec<String> {
    locked(|_, out| core::mem::take(out)).unwrap_or_default()
}

#[macro_export]
macro_rules! say {
    ($($arg:tt)*) => {{
        let line = alloc::format!($($arg)*);
        $crate::stats::emit(&line);
    }};
}

#[cfg(target_os = "uefi")]
pub fn emit(line: &str) {
    if console_enabled() {
        uefi::println!("{}", line);
    }
    crate::bootlog::line(line);
    log_line(line);
}

#[cfg(not(target_os = "uefi"))]
pub fn emit(line: &str) {
    log_line(line);
}
