use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use glass_bench_core::samples::SampleRing;

pub const SERIES_LEN: usize = 120;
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
    pub jit: bool,
    pub sensor: String,
    best_hps: f32,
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
            jit: false,
            sensor: String::new(),
            best_hps: 0.0,
        }
    }

    pub fn sample(&mut self, hps: f32) {
        self.hashrate.push(hps);
        if hps > self.best_hps {
            self.best_hps = hps;
        }
        self.threads.push(self.active as f32);
        if let Some(t) = self.temp_c {
            self.temp.push(t);
        }
        if let Some(r) = self.fan_rpm {
            self.fan.push(r as f32);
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
    log_line(line);
}

#[cfg(not(target_os = "uefi"))]
pub fn emit(line: &str) {
    log_line(line);
}
