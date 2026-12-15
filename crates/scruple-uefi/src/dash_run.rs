use alloc::boxed::Box;
use alloc::string::String;
use core::sync::atomic::{AtomicPtr, Ordering};

use glass_bench_uefi::firmware::{Display, Options, start};
use glass_bench_uefi::plan::Wanted;
use glass_bench_uefi::run::{Screen, Step};
use glass_bench_core::Rect;
use glass_bench_core::input::Event;
use glass_bench_paint::{Color, Painter, TextStyle};
use glass_bench_soft::Soft;
use uefi::system;

use crate::app::{Action, AppScreen};
use crate::conf::Config;
use crate::glass_setup::Persist;
use crate::stats;
use crate::store;

const FRAME_EVERY_MS: f32 = 50.0;
const SETTINGS_FRAME_EVERY_MS: f32 = 4.0;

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
    let mut display = match start(Options { wanted, force_blt, quit_after: None }) {
        Ok(d) => d,
        Err(_) => {
            say!("display: no graphics output, showing the log on the console");
            return false;
        }
    };
    let screen = AppScreen::new(cfg.clone(), display.w, display.h, settings_first, persist, notice);
    stats::set_console(false);
    display.set_overlay(false);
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

pub fn screen_size() -> Option<(usize, usize)> {
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    let d = unsafe { &*p };
    Some((d.display.w, d.display.h))
}

pub fn capture(step: usize) -> Option<glass_bench_uefi::firmware::Capture> {
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    let d = unsafe { &mut *p };
    d.display.capture(step)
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

struct FailureScreen {
    text: String,
    size: (f32, f32),
    dismissed: bool,
    fresh: bool,
}

impl Screen for FailureScreen {
    fn frame(&mut self, events: &[Event], _dt: f32, _soft: &mut Soft) -> Painter {
        if !events.is_empty() {
            self.dismissed = true;
        }
        let (w, h) = self.size;
        let scale = (w / 1280.0).max(1.0);
        let mut p = Painter::new(w, h);
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, Color::BLACK);
        let white = Color::WHITE;
        let mut title = TextStyle::new(28.0 * scale, 700, white);
        title.max_width = Some(w - 48.0);
        p.text(24.0, 24.0, "scruple-uefi stopped", title);
        let mut body = TextStyle::new(20.0 * scale, 400, white);
        body.max_width = Some(w - 48.0);
        p.text(24.0, 24.0 + 64.0 * scale, &self.text, body);
        p
    }
    fn in_field(&self) -> bool {
        false
    }
    fn set_cursor(&mut self, _cursor: Option<(f32, f32)>) {}
    fn finished(&self) -> bool {
        self.dismissed
    }
    fn request_finish(&mut self) {
        self.dismissed = true;
    }
    fn take_repaint(&mut self) -> bool {
        core::mem::replace(&mut self.fresh, false)
    }
    fn notes(&mut self, _log: &mut dyn glass_bench_uefi::seam::LogSink) {}
    fn heartbeat(&self) -> String {
        String::new()
    }
}

pub fn show_failure(text: &str) {
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        system::with_stdout(|o| {
            let _ = o.clear();
            let _ = o.enable_cursor(false);
        });
        uefi::println!("scruple-uefi stopped");
        uefi::println!("{text}");
        return;
    }
    system::with_stdout(|o| {
        let _ = o.enable_cursor(false);
    });
    {
        let d = unsafe { &mut *p };
        d.open = false;
        let mut screen = FailureScreen { text: String::from(text), size: (d.display.w as f32, d.display.h as f32), dismissed: false, fresh: true };
        d.display.step(&mut screen);
    }
}

pub fn wait_failure(text: &str) {
    show_failure(text);
    let p = INSTANCE.load(Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let d = unsafe { &mut *p };
    let mut screen = FailureScreen { text: String::from(text), size: (d.display.w as f32, d.display.h as f32), dismissed: false, fresh: true };
    while d.display.step(&mut screen) != Step::Finished {
        crate::guard::feed();
        for line in stats::drain_outbox() {
            use glass_bench_uefi::seam::LogSink;
            d.display.log.line(&line);
        }
        uefi::boot::stall(core::time::Duration::from_millis(20));
    }
    d.display.blank();
    d.open = true;
    d.screen.settle(None);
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
