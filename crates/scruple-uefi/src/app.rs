use alloc::boxed::Box;
use alloc::string::String;

use glass_bench_core::input::{Event, KeyName};
use glass_bench_paint::Painter;
use glass_bench_soft::Soft;
use glass_bench_uefi::run::Screen;
use glass_bench_uefi::seam::LogSink;

use crate::conf::Config;
use crate::dash::MinerScreen;
use crate::glass_setup::{Outcome, Persist, SetupScreen};
use crate::stats::Stats;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Save(Config),
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dashboard,
    Settings,
}

pub fn wants_settings(events: &[Event]) -> bool {
    events.iter().any(|e| {
        matches!(e, Event::Text(t) if t.eq_ignore_ascii_case("s"))
            || matches!(e, Event::Key { key: KeyName::Char(c), down: true, .. } if c.eq_ignore_ascii_case(&'s'))
    })
}

pub struct AppScreen {
    pub dash: MinerScreen,
    settings: Option<SetupScreen>,
    mode: Mode,
    config: Config,
    size: (usize, usize),
    persist: fn() -> Box<dyn Persist>,
    notice: String,
    action: Action,
    cursor: Option<(f32, f32)>,
    switched: bool,
}

impl AppScreen {
    pub fn new(config: Config, w: usize, h: usize, start_in_settings: bool, persist: fn() -> Box<dyn Persist>, notice: &str) -> AppScreen {
        let mut app = AppScreen {
            dash: MinerScreen::new(w, h),
            settings: None,
            mode: Mode::Dashboard,
            config,
            size: (w, h),
            persist,
            notice: String::from(notice),
            action: Action::None,
            cursor: None,
            switched: true,
        };
        if start_in_settings {
            app.open_settings();
        }
        app
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn action(&self) -> &Action {
        &self.action
    }

    pub fn refresh(&mut self, stats: &Stats) {
        self.dash.refresh(stats);
    }

    pub fn open_settings(&mut self) {
        if self.mode == Mode::Settings {
            return;
        }
        let s = SetupScreen::new(&self.config, self.size.0, self.size.1)
            .with_persist((self.persist)())
            .with_notice(&self.notice);
        self.settings = Some(s);
        self.mode = Mode::Settings;
        self.switched = true;
    }

    fn close_settings(&mut self) {
        self.settings = None;
        self.mode = Mode::Dashboard;
        self.switched = true;
    }

    pub fn needs_setup(&self) -> bool {
        self.config.address.is_empty()
    }

    pub fn settle(&mut self, applied: Option<Config>) {
        self.action = Action::None;
        if let Some(c) = applied {
            self.config = c;
        }
        self.close_settings();
    }
}

impl Screen for AppScreen {
    fn frame(&mut self, events: &[Event], dt: f32, soft: &mut Soft) -> Painter {
        match self.mode {
            Mode::Dashboard => {
                if wants_settings(events) {
                    self.open_settings();
                    return self.frame(&[], dt, soft);
                }
                self.dash.frame(events, dt, soft)
            }
            Mode::Settings => {
                let Some(s) = self.settings.as_mut() else {
                    self.mode = Mode::Dashboard;
                    return self.dash.frame(events, dt, soft);
                };
                let painter = s.frame(events, dt, soft);
                match s.outcome().clone() {
                    Outcome::Pending => {}
                    Outcome::Save(c) => self.action = Action::Save(c),
                    Outcome::Reset => self.action = Action::Reset,
                    Outcome::Start => {
                        if self.needs_setup() {
                            self.settings = None;
                            self.mode = Mode::Dashboard;
                            self.open_settings();
                        } else {
                            self.close_settings();
                        }
                    }
                }
                painter
            }
        }
    }

    fn in_field(&self) -> bool {
        match (&self.mode, &self.settings) {
            (Mode::Settings, Some(s)) => s.in_field(),
            _ => false,
        }
    }

    fn set_cursor(&mut self, cursor: Option<(f32, f32)>) {
        self.cursor = cursor;
        self.dash.set_cursor(cursor);
        if let Some(s) = self.settings.as_mut() {
            s.set_cursor(cursor);
        }
    }

    fn finished(&self) -> bool {
        self.action != Action::None
    }

    fn request_finish(&mut self) {
        match (&self.mode, self.settings.as_mut()) {
            (Mode::Settings, Some(s)) => s.request_finish(),
            _ => {}
        }
    }

    fn take_repaint(&mut self) -> bool {
        let switched = core::mem::replace(&mut self.switched, false);
        match (&self.mode, self.settings.as_mut()) {
            (Mode::Settings, Some(s)) => s.take_repaint() || switched,
            _ => self.dash.take_repaint() || switched,
        }
    }

    fn next_wake(&self) -> Option<f32> {
        match (&self.mode, &self.settings) {
            (Mode::Settings, Some(s)) => s.next_wake(),
            _ => self.dash.next_wake(),
        }
    }

    fn notes(&mut self, log: &mut dyn LogSink) {
        if let Some(s) = self.settings.as_mut() {
            s.notes(log);
        }
    }

    fn heartbeat(&self) -> String {
        match (&self.mode, &self.settings) {
            (Mode::Settings, Some(s)) => s.heartbeat(),
            _ => self.dash.heartbeat(),
        }
    }
}
