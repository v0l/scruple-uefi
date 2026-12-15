use alloc::boxed::Box;
use alloc::string::String;
use core::sync::atomic::{AtomicPtr, Ordering};

use glass_bench_uefi::firmware::{Display, Options, start};
use glass_bench_uefi::plan::Wanted;
use glass_bench_uefi::run::Step;
use uefi::system;

use crate::conf::Config;
use crate::dash::MinerScreen;
use crate::stats;

const FRAME_EVERY_MS: f32 = 250.0;

pub struct Dashboard {
    display: Display,
    screen: MinerScreen,
    last_ms: f32,
    open: bool,
}

static INSTANCE: AtomicPtr<Dashboard> = AtomicPtr::new(core::ptr::null_mut());

pub fn install(cfg: &Config, force_blt: bool) -> bool {
    if !cfg.dashboard {
        return false;
    }
    let wanted = match cfg.setup_mode {
        Some((w, h)) => Wanted::Size(w, h),
        None => Wanted::Largest,
    };
    let display = match start(Options { wanted, force_blt, quit_after: None }) {
        Ok(d) => d,
        Err(_) => {
            say!("dashboard: no graphics output, showing the log on the console");
            return false;
        }
    };
    let screen = MinerScreen::new(display.w, display.h);
    stats::set_console(false);
    let boxed = Box::new(Dashboard { display, screen, last_ms: f32::MIN, open: true });
    INSTANCE.store(Box::into_raw(boxed), Ordering::Release);
    stats::set_busy_hook(dataset_progress);
    crate::guard::breadcrumb(crate::safe::STEP_FRAME);
    pump(true);
    crate::guard::breadcrumb("dashboard running");
    true
}

fn dataset_progress(pct: u64) {
    let _ = stats::with(|s| s.status = alloc::format!("building the 2 GB dataset {pct}%"));
    pump(true);
}

pub fn flush_log() {
    use glass_bench_uefi::seam::LogSink;
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let d = unsafe { &mut *p };
    for line in stats::drain_outbox() {
        d.display.log.line(&line);
    }
}

pub fn pump(force: bool) {
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let d = unsafe { &mut *p };
    if !d.open {
        return;
    }
    for line in stats::drain_outbox() {
        use glass_bench_uefi::seam::LogSink;
        d.display.log.line(&line);
    }
    let now = d.display.now_ms();
    if !force && now - d.last_ms < FRAME_EVERY_MS {
        return;
    }
    d.last_ms = now;
    let _ = stats::with(|s| d.screen.refresh(s));
    if d.display.step(&mut d.screen) == Step::Finished {
        d.close();
        uefi::println!("dashboard closed, still mining, power off to stop");
    }
}

pub fn to_console() {
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let d = unsafe { &mut *p };
    if d.open {
        d.close();
    }
}

impl Dashboard {
    fn close(&mut self) {
        self.open = false;
        self.display.blank();
        system::with_stdout(|o| {
            let _ = o.clear();
        });
        stats::set_console(true);
        let tail: alloc::vec::Vec<String> = stats::with(|s| s.last_log(25).into_iter().map(String::from).collect()).unwrap_or_default();
        for l in tail {
            uefi::println!("{l}");
        }
    }
}
