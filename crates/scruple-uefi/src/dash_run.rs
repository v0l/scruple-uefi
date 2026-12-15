use alloc::boxed::Box;
use alloc::string::String;
use core::sync::atomic::{AtomicPtr, Ordering};

use glass_bench_uefi::firmware::{Display, Options, start};
use glass_bench_uefi::plan::Wanted;
use glass_bench_uefi::run::Step;
use uefi::system;

use crate::app::{Action, AppScreen};
use crate::conf::Config;
use crate::glass_setup::Persist;
use crate::stats;
use crate::store;

const FRAME_EVERY_MS: f32 = 250.0;
const SETTINGS_FRAME_EVERY_MS: f32 = 30.0;

struct NvramPersist;

impl Persist for NvramPersist {
    fn save(&mut self, config: &Config) -> Result<(), String> {
        store::save(config)
    }

    fn import(&mut self) -> Result<(String, Config), String> {
        let candidates = crate::volumes::conf_candidates();
        let scan = crate::import::pick(&candidates);
        match scan.found {
            Some(f) => Ok((f.label, f.config)),
            None => Err(crate::import::failure_text(&scan.problems)),
        }
    }
}

fn persist() -> Box<dyn Persist> {
    Box::new(NvramPersist)
}

pub struct Dashboard {
    display: Display,
    screen: AppScreen,
    last_ms: f32,
    open: bool,
}

static INSTANCE: AtomicPtr<Dashboard> = AtomicPtr::new(core::ptr::null_mut());

pub fn install(cfg: &Config, force_blt: bool, settings_first: bool, notice: &str) -> bool {
    let wanted = match cfg.screen_mode {
        Some((w, h)) => Wanted::Size(w, h),
        None => Wanted::Largest,
    };
    let display = match start(Options { wanted, force_blt, quit_after: None }) {
        Ok(d) => d,
        Err(_) => {
            say!("display: no graphics output, showing the log on the console");
            return false;
        }
    };
    let screen = AppScreen::new(cfg.clone(), display.w, display.h, settings_first, persist, notice);
    stats::set_console(false);
    let boxed = Box::new(Dashboard { display, screen, last_ms: f32::MIN, open: true });
    INSTANCE.store(Box::into_raw(boxed), Ordering::Release);
    stats::set_busy_hook(dataset_progress);
    crate::guard::breadcrumb(crate::safe::STEP_FRAME);
    pump(true);
    crate::guard::breadcrumb("dashboard running");
    true
}

pub fn is_open() -> bool {
    let p = INSTANCE.load(Ordering::Acquire);
    !p.is_null() && unsafe { (*p).open }
}

fn dataset_progress(pct: u64) {
    let _ = stats::with(|s| s.status = alloc::format!("building the 2 GB dataset {pct}%"));
    let _ = pump(true);
}

pub fn restart_with(action: Action) -> Option<Config> {
    let next = match action {
        Action::None => return None,
        Action::Save(c) => {
            say!("config: saved to NVRAM, restarting the miner");
            c
        }
        Action::Reset => match store::reset() {
            Ok(()) => {
                crate::guard::clear_disabled();
                say!("config: saved settings deleted, restarting the miner");
                crate::load_config().1
            }
            Err(e) => {
                say!("config: reset failed: {e}");
                with_instance(|d| d.screen.settle(None));
                return None;
            }
        },
    };
    with_instance(|d| d.screen.settle(Some(next.clone())));
    Some(next)
}

fn with_instance(f: impl FnOnce(&mut Dashboard)) {
    let p = INSTANCE.load(Ordering::Acquire);
    if !p.is_null() {
        f(unsafe { &mut *p });
    }
}

pub fn open_settings() {
    with_instance(|d| d.screen.open_settings());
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

pub fn pump(force: bool) -> Action {
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return Action::None;
    }
    let d = unsafe { &mut *p };
    if !d.open {
        return Action::None;
    }
    for line in stats::drain_outbox() {
        use glass_bench_uefi::seam::LogSink;
        d.display.log.line(&line);
    }
    let now = d.display.now_ms();
    let every = match d.screen.mode() {
        crate::app::Mode::Settings => SETTINGS_FRAME_EVERY_MS,
        crate::app::Mode::Dashboard => FRAME_EVERY_MS,
    };
    if !force && now - d.last_ms < every {
        return Action::None;
    }
    d.last_ms = now;
    let _ = stats::with(|s| d.screen.refresh(s));
    if d.display.step(&mut d.screen) == Step::Finished {
        let action = d.screen.action().clone();
        if action == Action::None {
            d.close();
        }
        return action;
    }
    Action::None
}

pub fn settings_open() -> bool {
    let p = INSTANCE.load(Ordering::Acquire);
    !p.is_null() && unsafe { (*p).screen.mode() == crate::app::Mode::Settings }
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
