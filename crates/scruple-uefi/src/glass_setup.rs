use alloc::format;
use alloc::string::{String, ToString};

use glass_bench_core::input::Event;
use glass_bench_core::nav::NavStack;
use glass_bench_paint::Painter;
use glass_bench_soft::Soft;
use glass_bench_uefi::run::Screen;
use glass_bench_uefi::seam::LogSink;
use glass_bench_widgets::settings::PITCH_DP;
use glass_bench_widgets::{
    Align, Id, Look, Query, Responses, Role, SettingsChange, SettingsScreen, Space, Tree, Ui,
};

use crate::conf::Config;
use crate::setup::{IMPORT, RESET, SAVE, Setup};

const CATEGORIES: u32 = 0;
const PAGE: u32 = 1;
const EDIT: u32 = 2;

fn field_id() -> Id {
    Id::new("setup-edit-field")
}

fn ok_id() -> Id {
    Id::new("setup-edit-ok")
}

fn cancel_id() -> Id {
    Id::new("setup-edit-cancel")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Begin(String),
    Commit,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Save(Config),
    Start,
    Reset,
}

pub trait Persist {
    fn save(&mut self, config: &Config) -> Result<(), String>;
    fn import(&mut self) -> Result<(String, Config), String>;
}

pub struct SetupScreen {
    ui: Ui,
    nav: NavStack<u32>,
    screen: SettingsScreen,
    setup: Setup,
    editing: Option<String>,
    error: String,
    status: String,
    outcome: Outcome,
    cursor: Option<(f32, f32)>,
    size: (f32, f32),
    frames: u64,
    opened: bool,
    want_categories: Option<usize>,
    return_to: Option<String>,
    pending: Option<Pending>,
    want_rows: bool,
    last_focus: Option<Id>,
    persist: Option<alloc::boxed::Box<dyn Persist>>,
}

impl SetupScreen {
    pub fn new(config: &Config, w: usize, h: usize) -> SetupScreen {
        let setup = Setup::new(config);
        let mut screen = SettingsScreen::new(setup.model().clone());
        screen.set_columns(w >= h);
        SetupScreen {
            ui: Ui::new(
                Look::cinema().with_quality(glass_bench_paint::Quality::Low),
                glass_bench_core::Scale::fit(w as f32, h as f32, 800.0, 1100.0),
            ),
            nav: NavStack::new(CATEGORIES),
            screen,
            setup,
            editing: None,
            error: String::new(),
            status: String::new(),
            outcome: Outcome::Pending,
            cursor: None,
            size: (w as f32, h as f32),
            frames: 0,
            opened: false,
            want_categories: None,
            return_to: None,
            pending: None,
            want_rows: false,
            last_focus: None,
            persist: None,
        }
    }

    pub fn with_persist(mut self, persist: alloc::boxed::Box<dyn Persist>) -> SetupScreen {
        self.persist = Some(persist);
        self
    }

    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn with_notice(mut self, notice: &str) -> SetupScreen {
        self.status = String::from(notice);
        self
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn editing(&self) -> Option<&str> {
        self.editing.as_deref()
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    pub fn page_title(&self) -> &str {
        self.screen.title()
    }

    fn begin_edit(&mut self, path: &str) {
        self.pending = Some(Pending::Begin(path.to_string()));
    }

    fn apply_pending(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        match p {
            Pending::Begin(path) => {
                self.editing = Some(path.clone());
                self.error.clear();
                let current = self.setup.text_of(&path);
                self.ui.field_mut(field_id()).set_text(&current);
                self.ui.set_focus(field_id());
                self.nav.push(EDIT);
            }
            Pending::Commit => self.finish_edit(true),
            Pending::Cancel => self.finish_edit(false),
        }
    }

    fn finish_edit(&mut self, commit: bool) {
        let Some(path) = self.editing.clone() else {
            return;
        };
        self.ui.text.blur();
        if commit {
            let text = self.ui.field_text(field_id()).to_string();
            match self.setup.edit(&path, &text) {
                Ok(()) => {
                    self.screen.model = self.setup.model().clone();
                    self.editing = None;
                    self.error.clear();
                    self.nav.pop();
                    self.return_to = Some(path);
                }
                Err(e) => self.error = e,
            }
        } else {
            self.editing = None;
            self.error.clear();
            self.nav.pop();
            self.return_to = Some(path);
        }
    }

    fn focus_rows(&mut self) {
        let first = self
            .screen
            .rows()
            .into_iter()
            .find(|(_, row)| row.focusable())
            .map(|(path, _)| glass_bench_widgets::settings::row_id(&path));
        if let Some(id) = first {
            self.ui.set_focus(id);
        }
    }

    fn focus_categories(&mut self) {
        let i = self.screen.active_category();
        self.ui.set_focus(glass_bench_widgets::settings::category_id(i));
    }

    fn hop_columns(&mut self, events: &[Event]) {
        if self.editing.is_some() || *self.nav.current() == EDIT {
            return;
        }
        for e in events {
            let Event::Key { key, down: true, .. } = e else {
                continue;
            };
            let focus = self.ui.focus();
            let in_categories = (0..self.screen.category_count())
                .any(|i| focus == Some(glass_bench_widgets::settings::category_id(i)));
            match key {
                glass_bench_core::input::KeyName::Right if in_categories => {
                    let i = (0..self.screen.category_count())
                        .find(|i| focus == Some(glass_bench_widgets::settings::category_id(*i)))
                        .unwrap_or(0);
                    let id = self.setup.model().categories()[i].id.clone();
                    self.screen.open(&id);
                    if *self.nav.current() != PAGE {
                        self.nav.push(PAGE);
                    }
                    self.want_rows = true;
                }
                glass_bench_core::input::KeyName::Left if !in_categories && focus.is_some() => {
                    let was = self.screen.active_category();
                    self.screen.back();
                    self.screen.set_peek(was);
                    if *self.nav.current() == PAGE {
                        self.nav.pop();
                    }
                    self.want_categories = Some(was);
                }
                _ => {}
            }
        }
    }

    fn handle_changes(&mut self) {
        let events: alloc::vec::Vec<SettingsChange> = self.screen.events.drain(..).collect();
        for e in events {
            match e {
                SettingsChange::Opened(_) => {
                    self.opened = true;
                }
                SettingsChange::Changed { path, value } => {
                    if let glass_bench_core::settings::Value::Bool(b) = value {
                        self.setup.toggled(&path, b);
                    }
                }
                SettingsChange::EditText(path) => self.begin_edit(&path),
                SettingsChange::Run(path) => self.run_action(&path),
            }
        }
    }

    fn run_import(&mut self) {
        let result = match self.persist.as_mut() {
            Some(p) => p.import(),
            None => Err(String::from("importing is not available here")),
        };
        match result {
            Ok((from, config)) => {
                self.setup.replace(&config);
                self.screen.model = self.setup.model().clone();
                self.status = format!("imported scruple.conf from {from}. Apply to save and start");
            }
            Err(why) => self.status = why,
        }
    }

    fn run_action(&mut self, path: &str) {
        if path == IMPORT {
            self.run_import();
        } else if path == SAVE {
            match self.setup.config() {
                Ok(c) => {
                    let saved = match self.persist.as_mut() {
                        Some(p) => p.save(&c),
                        None => Ok(()),
                    };
                    match saved {
                        Ok(()) => self.outcome = Outcome::Save(c),
                        Err(e) => self.status = format!("save failed: {e}"),
                    }
                }
                Err(e) => self.status = format!("cannot save: {e}"),
            }
        } else if path == RESET {
            self.outcome = Outcome::Reset;
        }
    }

    fn build(&mut self, screen: u32, t: &mut Tree, r: &Responses, q: &Query) {
        if screen == EDIT {
            let editing = self.editing.clone().unwrap_or_default();
            if r.acted(ok_id()) || r.activated(field_id()) {
                self.pending = Some(Pending::Commit);
            }
            if r.acted(cancel_id()) {
                self.pending = Some(Pending::Cancel);
            }
            let label = self
                .setup
                .model()
                .row(&editing)
                .map(|row| row.label.clone())
                .unwrap_or_default();
            t.col().gap(Space::Md).pad(Space::Lg).align(Align::Stretch);
            t.label(&label).role(Role::Title);
            t.field(field_id(), "");
            if !self.error.is_empty() {
                t.label(&self.error).role(Role::Hint);
            }
            t.row().gap(Space::Sm).align(Align::Center);
            t.button(ok_id(), "Done");
            t.button(cancel_id(), "Cancel");
            t.end();
            t.end();
            return;
        }
        if screen == CATEGORIES {
            self.screen.page = glass_bench_widgets::settings::Page::Categories;
        }
        self.screen.apply(r);
        self.handle_changes();
        t.col().gap(Space::Sm).pad(Space::Sm).align(Align::Stretch);
        t.label("scruple-uefi setup").role(Role::Title);
        if !self.status.is_empty() {
            t.label(&self.status).role(Role::Hint);
        }
        let rows = self.screen.row_count();
        let window = q.window(self.screen.list, rows, self.screen.pitch());
        let _ = PITCH_DP;
        self.screen.build(t, window);
        t.end();
    }
}

impl Screen for SetupScreen {
    fn frame(&mut self, events: &[Event], dt: f32, soft: &mut Soft) -> Painter {
        crate::guard::feed();
        self.hop_columns(events);
        let screen = *self.nav.current();
        let mut ui = core::mem::replace(
            &mut self.ui,
            Ui::new(Look::cinema(), glass_bench_core::Scale::fit(1.0, 1.0, 1.0, 1.0)),
        );
        let mut nav = core::mem::replace(&mut self.nav, NavStack::new(CATEGORIES));
        let mut build = |t: &mut Tree, r: &Responses, q: &Query| self.build(screen, t, r, q);
        let info = ui.frame(&mut nav, events, dt, soft, &mut build);
        self.ui = ui;
        self.nav = nav;
        self.apply_pending();
        if let Some(path) = self.return_to.take() {
            self.ui.set_focus(glass_bench_widgets::settings::row_id(&path));
        }
        if self.want_rows {
            self.want_rows = false;
            self.focus_rows();
        }
        if let Some(i) = self.want_categories.take() {
            self.ui.set_focus(glass_bench_widgets::settings::category_id(i));
        }
        if self.opened {
            self.opened = false;
            self.nav.push(PAGE);
        }
        if info.back == Some(glass_bench_widgets::BackKind::Exit) {
            self.outcome = Outcome::Start;
        }
        if screen == EDIT && *self.nav.current() != EDIT && self.editing.is_some() {
            self.editing = None;
        }
        self.frames += 1;
        self.paint()
    }

    fn in_field(&self) -> bool {
        self.editing.is_some()
    }

    fn set_cursor(&mut self, cursor: Option<(f32, f32)>) {
        self.cursor = cursor;
    }

    fn finished(&self) -> bool {
        self.outcome != Outcome::Pending
    }

    fn request_finish(&mut self) {
        if self.editing.is_some() {
            self.pending = Some(Pending::Cancel);
        } else if *self.nav.current() == CATEGORIES {
            self.outcome = Outcome::Start;
        }
    }

    fn notes(&mut self, log: &mut dyn LogSink) {
        let focus = self.ui.focus();
        if focus != self.last_focus {
            self.last_focus = focus;
            log.line(&format!("focus: {}", self.focus_name(focus)));
        }
    }

    fn heartbeat(&self) -> String {
        format!("setup frames {} page {:?}", self.frames, self.screen.title())
    }
}

impl SetupScreen {
    pub fn take_repaint(&mut self) -> bool {
        false
    }

    pub fn next_wake(&self) -> Option<f32> {
        if self.ui.is_animating() {
            Some(0.0)
        } else if self.editing.is_some() {
            Some(0.5)
        } else {
            None
        }
    }
}

impl SetupScreen {
    fn focus_name(&self, focus: Option<Id>) -> String {
        let Some(f) = focus else {
            return "none".to_string();
        };
        for i in 0..self.screen.category_count() {
            if f == glass_bench_widgets::settings::category_id(i) {
                return format!("category {i}");
            }
        }
        for (path, _) in self.screen.rows() {
            if f == glass_bench_widgets::settings::row_id(&path) {
                return format!("row {path}");
            }
        }
        if f == field_id() {
            return "edit field".to_string();
        }
        if f == ok_id() {
            return "edit done".to_string();
        }
        if f == cancel_id() {
            return "edit cancel".to_string();
        }
        "other".to_string()
    }

    fn paint(&mut self) -> Painter {
        let (w, h) = self.size;
        let mut p = Painter::new(w, h);
        let th = self.ui.look.theme;
        glass_bench_ui::backdrop_gradient(
            &mut p,
            glass_bench_core::Rect::new(0.0, 0.0, w, h),
            th.ink,
            th.accent.alpha(0.35),
            th.ink,
            100.0,
        );
        self.ui.paint(&mut p);
        if let Some((x, y)) = self.cursor {
            p.fill(glass_bench_core::Rect::new(x - 1.0, y - 9.0, 2.0, 18.0), 0.0, th.paper);
            p.fill(glass_bench_core::Rect::new(x - 9.0, y - 1.0, 18.0, 2.0), 0.0, th.paper);
        }
        p
    }
}
