use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::conf::{self, Config};
use crate::sntp::NtpSetting;

pub const MAX_FIELD_LEN: usize = 128;
pub const MAX_SAVED_BYTES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub toggle: bool,
}

const ROWS: &[Row] = &[
    Row { key: "pool", label: "Pool (ws:// or wss://host:port)", toggle: false },
    Row { key: "path", label: "WebSocket path", toggle: false },
    Row { key: "address", label: "Payout address", toggle: false },
    Row { key: "worker", label: "Worker name", toggle: false },
    Row { key: "threads", label: "Threads (0 = all cores)", toggle: false },
    Row { key: "full_mem", label: "Full memory mode (2 GB)", toggle: true },
    Row { key: "jit", label: "RandomX JIT", toggle: true },
    Row { key: "thermal", label: "Temperature limit", toggle: true },
    Row { key: "temp_max", label: "Throttle above (C)", toggle: false },
    Row { key: "temp_crit", label: "Stop above (C)", toggle: false },
    Row { key: "ntp", label: "NTP (auto, off, or host[:port])", toggle: false },
    Row { key: "watchdog", label: "Watchdog seconds (0 = off)", toggle: false },
];

pub struct Form {
    base: Config,
    selected: usize,
    editing: Option<usize>,
    buffer: String,
}

fn truthy(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn clean(c: char) -> bool {
    !c.is_control() && c != '\u{7f}'
}

impl Form {
    pub fn new(config: &Config) -> Self {
        Self { base: config.clone(), selected: 0, editing: None, buffer: String::new() }
    }

    pub fn rows(&self) -> &'static [Row] {
        ROWS
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        ROWS.iter().position(|r| r.key == key)
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn editing(&self) -> Option<usize> {
        self.editing
    }

    pub fn buffer(&self) -> &str {
        &self.buffer
    }

    pub fn up(&mut self) {
        self.selected = if self.selected == 0 { ROWS.len() - 1 } else { self.selected - 1 };
    }

    pub fn down(&mut self) {
        self.selected = (self.selected + 1) % ROWS.len();
    }

    pub fn value(&self, i: usize) -> String {
        let c = &self.base;
        match ROWS[i].key {
            "pool" => alloc::format!("{}{}:{}", if c.tls { "wss://" } else { "ws://" }, c.pool_host, c.pool_port),
            "path" => c.ws_path.clone(),
            "address" => c.address.clone(),
            "worker" => c.worker.clone(),
            "threads" => c.threads.to_string(),
            "full_mem" => truthy(c.full_mem).to_string(),
            "jit" => truthy(c.jit).to_string(),
            "thermal" => truthy(c.thermal).to_string(),
            "temp_max" => c.temp_max.to_string(),
            "temp_crit" => c.temp_crit.to_string(),
            "ntp" => match &c.ntp {
                NtpSetting::Auto => "auto".to_string(),
                NtpSetting::Off => "off".to_string(),
                NtpSetting::Host { host, port } => alloc::format!("{host}:{port}"),
            },
            "watchdog" => c.watchdog_secs.to_string(),
            _ => String::new(),
        }
    }

    pub fn begin_edit(&mut self, i: usize) {
        self.selected = i;
        self.editing = Some(i);
        self.buffer = self.value(i);
    }

    pub fn clear_edit(&mut self) {
        self.buffer.clear();
    }

    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            if clean(ch) && self.buffer.len() + ch.len_utf8() <= MAX_FIELD_LEN {
                self.buffer.push(ch);
            }
        }
    }

    pub fn backspace(&mut self) {
        self.buffer.pop();
    }

    pub fn cancel_edit(&mut self) {
        self.editing = None;
        self.buffer.clear();
    }

    pub fn toggle(&mut self, i: usize) {
        match ROWS[i].key {
            "full_mem" => self.base.full_mem = !self.base.full_mem,
            "jit" => self.base.jit = !self.base.jit,
            "thermal" => self.base.thermal = !self.base.thermal,
            _ => {}
        }
    }

    pub fn commit(&mut self) -> Result<(), String> {
        let Some(i) = self.editing else {
            return Ok(());
        };
        let mut candidate = self.base.clone();
        apply(&mut candidate, ROWS[i].key, self.buffer.trim())?;
        if candidate.temp_max >= candidate.temp_crit {
            return Err("throttle temperature must be below the stop temperature".to_string());
        }
        self.base = candidate;
        self.editing = None;
        self.buffer.clear();
        Ok(())
    }

    pub fn config(&self) -> Result<Config, String> {
        let text = conf::serialize(&self.base);
        conf::parse(&text)
    }
}

fn apply(c: &mut Config, key: &str, value: &str) -> Result<(), String> {
    let mut text = String::new();
    text.push_str("address=placeholder\n");
    text.push_str(&alloc::format!("{key}={value}\n"));
    if value.is_empty() && !matches!(key, "sni") {
        return Err(alloc::format!("{key} cannot be empty"));
    }
    let parsed = conf::parse(&text)?;
    match key {
        "pool" => {
            c.tls = parsed.tls;
            c.pool_host = parsed.pool_host;
            c.pool_port = parsed.pool_port;
        }
        "path" => c.ws_path = parsed.ws_path,
        "address" => c.address = parsed.address,
        "worker" => c.worker = parsed.worker,
        "threads" => c.threads = parsed.threads,
        "temp_max" => c.temp_max = parsed.temp_max,
        "temp_crit" => c.temp_crit = parsed.temp_crit,
        "ntp" => c.ntp = parsed.ntp,
        "watchdog" => c.watchdog_secs = parsed.watchdog_secs,
        _ => {}
    }
    Ok(())
}

pub fn rows_missing_from(c: &Config) -> Vec<&'static str> {
    let form = Form::new(c);
    ROWS.iter().filter(|r| form.index_of(r.key).is_none()).map(|r| r.key).collect()
}
