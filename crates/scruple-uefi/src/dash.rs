use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use glass_bench_core::Rect;
use glass_bench_core::input::Event;
use glass_bench_core::nav::NavStack;
use glass_bench_paint::Painter;
use glass_bench_soft::Soft;
use glass_bench_ui::{ChartData, ChartKind, Skin, backdrop_gradient, chart_layout, trend_chart};
use glass_bench_uefi::run::Screen;
use glass_bench_uefi::seam::LogSink;
use glass_bench_widgets::{Align, Id, Look, Query, Responses, Role, Space, Tree, Ui};

use crate::dash_text::{DESIGN_HEIGHT_DP, MAX_ROWS, MIN_WIDTH_DP, clock_text, duration_text, rate_text, rows_for, share_line, short_address};
use crate::redraw::Watch;
use crate::stats::{ShareEntry, Stats};

const MAIN: u32 = 0;
const SHARE_ROWS: usize = MAX_ROWS;
const LOG_ROWS: usize = MAX_ROWS;

const HASH_CHART: Id = Id::new("dash-hashrate");
const TEMP_CHART: Id = Id::new("dash-temp");
const FAN_CHART: Id = Id::new("dash-fan");
const SHARE_LIST: Id = Id::new("dash-shares");
const EVENT_LIST: Id = Id::new("dash-events");

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub status: String,
    pub pool: String,
    pub worker: String,
    pub address: String,
    pub ip: String,
    pub hashrate: Vec<f32>,
    pub temp: Vec<f32>,
    pub fan: Vec<f32>,
    pub hps: f32,
    pub best: f32,
    pub average: f32,
    pub accepted: u64,
    pub rejected: u64,
    pub blocks: u64,
    pub hashes: u64,
    pub cores: usize,
    pub active: usize,
    pub temp_c: Option<f32>,
    pub fan_rpm: Option<u32>,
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
    pub shares: Vec<ShareEntry>,
    pub log: Vec<String>,
}

impl Snapshot {
    pub fn of(s: &Stats) -> Snapshot {
        Snapshot {
            status: s.status.clone(),
            pool: s.pool.clone(),
            worker: s.worker.clone(),
            address: s.address.clone(),
            ip: s.ip.clone(),
            hashrate: s.hashrate.ordered(),
            temp: s.temp.ordered(),
            fan: s.fan.ordered(),
            hps: s.current_hashrate(),
            best: s.best_hashrate(),
            average: s.average_hashrate(),
            accepted: s.accepted,
            rejected: s.rejected,
            blocks: s.blocks,
            hashes: s.hashes,
            cores: s.cores,
            active: s.active,
            temp_c: s.temp_c,
            fan_rpm: s.fan_rpm,
            height: s.height,
            difficulty: s.difficulty,
            reconnects: s.reconnects,
            uptime_secs: s.uptime_secs,
            unix_time: s.unix_time,
            full_mem: s.full_mem,
            sensor: s.sensor.clone(),
            machine: s.machine.clone(),
            cpu: s.cpu.clone(),
            memory: s.memory.clone(),
            fan_note: s.fan_note.clone(),
            fan_present: s.fan_present,
            clock_value: s.clock_value.clone(),
            clock_hint: s.clock_hint.clone(),
            shares: s.shares.iter().take(SHARE_ROWS).cloned().collect(),
            log: s.last_log(LOG_ROWS).into_iter().map(String::from).collect(),
        }
    }
}

pub struct MinerScreen {
    ui: Ui,
    nav: NavStack<u32>,
    pub snapshot: Snapshot,
    watch: Watch<Snapshot>,
    cursor: Option<(f32, f32)>,
    size: (f32, f32),
    height_dp: f32,
    frames: u64,
    quit: bool,
}

impl MinerScreen {
    pub fn new(w: usize, h: usize) -> MinerScreen {
        let scale = glass_bench_core::Scale::fit(w as f32, h as f32, DESIGN_HEIGHT_DP, MIN_WIDTH_DP);
        MinerScreen {
            height_dp: scale.height_dp,
            ui: Ui::new(Look::cinema().with_quality(glass_bench_paint::Quality::Low), scale),
            nav: NavStack::new(MAIN),
            snapshot: Snapshot::default(),
            watch: Watch::new(),
            cursor: None,
            size: (w as f32, h as f32),
            frames: 0,
            quit: false,
        }
    }

    pub fn refresh(&mut self, stats: &Stats) {
        self.watch.observe(Snapshot::of(stats));
        if let Some(s) = self.watch.current() {
            if *s != self.snapshot {
                self.snapshot = s.clone();
            }
        }
    }

    pub fn take_repaint(&mut self) -> bool {
        self.watch.take()
    }

    pub fn animating(&self) -> bool {
        self.ui.is_animating()
    }

    fn stat(t: &mut Tree, title: &str, value: &str, hint: &str) {
        t.col().gap(Space::Xs).pad(Space::Md).align(Align::Stretch).flex(1.0).surface(glass_bench_widgets::Surface::Raised);
        t.label(title).role(Role::Hint).wrap_lines(1);
        t.label(value).role(Role::Title).wrap_lines(1);
        if !hint.is_empty() {
            t.label(hint).role(Role::Hint).wrap_lines(1);
        }
        t.end();
    }

    fn build(&self, t: &mut Tree, wide: bool) {
        let s = &self.snapshot;
        let rows = rows_for(self.height_dp);
        t.col().gap(Space::Sm).pad(Space::Md).align(Align::Stretch);
        t.row().gap(Space::Md).align(Align::Center);
        t.label("scruple-uefi").role(Role::Title).flex(1.0);
        t.label(&s.status).role(Role::Hint);
        t.label(&clock_text(s.unix_time)).role(Role::Hint);
        t.end();
        t.label(&format!("{}  as {}  {}", s.pool, s.worker, short_address(&s.address)))
            .role(Role::Hint)
            .wrap_lines(1);
        let machine = crate::sysinfo::summary_line(&s.machine, &s.cpu, &s.memory);
        if !machine.is_empty() {
            t.label(&machine).role(Role::Hint).dim().wrap_lines(2);
        }

        t.row().gap(Space::Sm).align(Align::Stretch);
        Self::stat(t, "Hashrate", &rate_text(s.hps), &format!("best {}", rate_text(s.best)));
        Self::stat(
            t,
            "Shares",
            &format!("{} ok", s.accepted),
            &format!("{} rej, {} blk", s.rejected, s.blocks),
        );
        let temp = s.temp_c.map_or("n/a".to_string(), |c| format!("{c:.0} C"));
        Self::stat(t, "Temperature", &temp, if s.sensor.is_empty() { "no sensor" } else { &s.sensor });
        if !s.clock_value.is_empty() {
            Self::stat(t, "Clock", &s.clock_value, &s.clock_hint);
        }
        if s.fan_present {
            let fan = s.fan_rpm.map_or("n/a".to_string(), |r| format!("{r} rpm"));
            Self::stat(t, "Fan", &fan, &s.fan_note);
        }
        Self::stat(
            t,
            "Threads",
            &format!("{} / {}", s.active, s.cores),
            &if s.full_mem { "full memory" } else { "light" }.to_string(),
        );
        t.end();

        let chart_h = (self.height_dp * 0.26).max(100.0);
        t.row().gap(Space::Sm).align(Align::Stretch);
        let mut titles = alloc::vec![("Hashrate (H/s), last 30 minutes", 2.0), ("Temperature (C)", 1.0)];
        if s.fan_present {
            titles.push(("Fan (rpm)", 1.0));
        }
        for (title, flex) in titles {
            t.col().align(Align::Stretch).flex(flex);
            t.label(title).role(Role::Hint).wrap_lines(1);
            t.end();
        }
        t.end();
        t.row().gap(Space::Sm).align(Align::Stretch);
        t.custom(HASH_CHART, 0.0, chart_h).flex(2.0);
        t.custom(TEMP_CHART, 0.0, chart_h).flex(1.0);
        if s.fan_present {
            t.custom(FAN_CHART, 0.0, chart_h).flex(1.0);
        }
        t.end();

        t.row().gap(Space::Sm).align(Align::Stretch).flex(1.0);
        t.col().gap(Space::Xs).pad(Space::Md).align(Align::Stretch).flex(1.0).surface(glass_bench_widgets::Surface::Raised);
        t.label("Share log").role(Role::Hint);
        if s.shares.is_empty() {
            t.label("no shares yet").role(Role::Hint).dim();
        }
        t.scroll(SHARE_LIST).align(Align::Stretch).flex(1.0);
        t.col().gap(Space::Xs).align(Align::Stretch);
        for e in s.shares.iter().take(rows) {
            t.label(&share_line(e, s.unix_time)).role(Role::Hint).wrap_lines(1);
        }
        t.end();
        t.end();
        t.end();
        t.col().gap(Space::Xs).pad(Space::Md).align(Align::Stretch).flex(1.0).surface(glass_bench_widgets::Surface::Raised);
        t.label("Events").role(Role::Hint);
        t.scroll(EVENT_LIST).align(Align::Stretch).flex(1.0);
        t.col().gap(Space::Xs).align(Align::Stretch);
        for l in s.log.iter().rev().take(rows) {
            t.label(l).role(Role::Hint).wrap_lines(1);
        }
        t.end();
        t.end();
        t.end();
        t.end();

        t.label(&format!(
            "up {}   height {}   difficulty {}   avg {}   reconnects {}   ip {}   S for settings",
            duration_text(s.uptime_secs),
            s.height,
            s.difficulty,
            rate_text(s.average),
            s.reconnects,
            if s.ip.is_empty() { "none" } else { &s.ip },
        ))
        .role(Role::Hint)
        .wrap_lines(1);
        t.end();
    }

    fn paint(&mut self) -> Painter {
        let (w, h) = self.size;
        let mut p = Painter::new(w, h);
        let th = self.ui.look.theme;
        backdrop_gradient(&mut p, Rect::new(0.0, 0.0, w, h), th.ink, th.accent.alpha(0.35), th.ink, 100.0);
        self.ui.paint(&mut p);
        let skin = Skin::new(th).with_pointer(self.cursor.is_some());
        let k = self.ui.scale.factor;
        p.push_scale_about(0.0, 0.0, k);
        let none: [&str; 0] = [];
        for (id, values) in [
            (HASH_CHART, &self.snapshot.hashrate),
            (TEMP_CHART, &self.snapshot.temp),
            (FAN_CHART, &self.snapshot.fan),
        ] {
            if id == FAN_CHART && !self.snapshot.fan_present {
                continue;
            }
            let area = self.ui.responses.get(id).rect;
            if area.w > 8.0 && area.h > 8.0 && !values.is_empty() {
                let data = ChartData::new(values, &none).tight();
                let layout = chart_layout(&th, ChartKind::Line, &data, area);
                trend_chart(&mut p, &skin, &layout, &data);
            }
        }
        p.pop_transform();
        if let Some((x, y)) = self.cursor {
            p.fill(Rect::new(x - 1.0, y - 9.0, 2.0, 18.0), 0.0, th.paper);
            p.fill(Rect::new(x - 9.0, y - 1.0, 18.0, 2.0), 0.0, th.paper);
        }
        p
    }
}

impl Screen for MinerScreen {
    fn frame(&mut self, events: &[Event], dt: f32, soft: &mut Soft) -> Painter {
        let wide = self.size.0 >= self.size.1;
        let mut ui = core::mem::replace(
            &mut self.ui,
            Ui::new(Look::cinema(), glass_bench_core::Scale::fit(1.0, 1.0, 1.0, 1.0)),
        );
        let mut nav = core::mem::replace(&mut self.nav, NavStack::new(MAIN));
        let mut build = |t: &mut Tree, _r: &Responses, _q: &Query| self.build(t, wide);
        ui.frame(&mut nav, events, dt, soft, &mut build);
        self.ui = ui;
        self.nav = nav;
        self.frames += 1;
        self.paint()
    }

    fn in_field(&self) -> bool {
        false
    }

    fn set_cursor(&mut self, cursor: Option<(f32, f32)>) {
        self.cursor = cursor;
    }

    fn finished(&self) -> bool {
        self.quit
    }

    fn request_finish(&mut self) {}

    fn take_repaint(&mut self) -> bool {
        MinerScreen::take_repaint(self)
    }

    fn next_wake(&self) -> Option<f32> {
        crate::redraw::dashboard_wake(self.animating())
    }

    fn notes(&mut self, _log: &mut dyn LogSink) {}

    fn heartbeat(&self) -> String {
        format!("dashboard frames {} status {}", self.frames, self.snapshot.status)
    }
}
