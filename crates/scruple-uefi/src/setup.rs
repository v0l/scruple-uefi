use alloc::string::{String, ToString};
use alloc::vec::Vec;

use glass_bench_core::settings::{Category, Row, RowKind, Section, SettingsModel, Value};

use crate::conf::{self, Config};
use crate::sntp::NtpSetting;

pub const MAX_FIELD_LEN: usize = 128;
pub const MAX_SAVED_BYTES: usize = 1024;

pub const IMPORT: &str = "pool/import";
pub const SAVE: &str = "actions/save";
pub const RESET: &str = "actions/reset";

const POOL: &str = "pool/pool";
const PATH: &str = "pool/path";
const ADDRESS: &str = "pool/address";
const WORKER: &str = "pool/worker";
const THREADS: &str = "mining/threads";
const FULL_MEM: &str = "mining/full_mem";
const JIT: &str = "mining/jit";
const THERMAL: &str = "mining/thermal";
const TEMP_MAX: &str = "mining/temp_max";
const TEMP_CRIT: &str = "mining/temp_crit";
const NTP: &str = "system/ntp";
const WATCHDOG: &str = "system/watchdog";
const DEBUG_PORT: &str = "system/debug_port";
const DEBUG_TOKEN: &str = "system/debug_token";
const LOG_PART: &str = "system/log_part";
const FAN_EC: &str = "mining/fan_ec";

pub const TEXT_PATHS: [&str; 12] = [POOL, PATH, ADDRESS, WORKER, THREADS, TEMP_MAX, TEMP_CRIT, FAN_EC, WATCHDOG, DEBUG_PORT, DEBUG_TOKEN, LOG_PART];

pub struct Setup {
    base: Config,
    model: SettingsModel,
}

fn on(b: bool) -> Value {
    Value::Bool(b)
}

fn pool_text(c: &Config) -> String {
    alloc::format!("{}{}:{}", if c.tls { "wss://" } else { "ws://" }, c.pool_host, c.pool_port)
}

fn ntp_text(c: &Config) -> String {
    match &c.ntp {
        NtpSetting::Auto => "auto".to_string(),
        NtpSetting::Off => "off".to_string(),
        NtpSetting::Host { host, port } => alloc::format!("{host}:{port}"),
    }
}

fn fan_ec_text(c: &Config) -> String {
    match c.fan_ec {
        Some((low, high)) => alloc::format!("{low:#x}:{high:#x}"),
        None => "off".to_string(),
    }
}

fn debug_port_text(c: &Config) -> String {
    if c.debug_port == 0 { "off".to_string() } else { c.debug_port.to_string() }
}

fn debug_token_text(c: &Config) -> String {
    if c.debug_token.is_empty() { "off".to_string() } else { c.debug_token.clone() }
}

fn log_part_text(c: &Config) -> String {
    c.log_part.clone().unwrap_or_else(|| "off".to_string())
}

fn text_row(id: &str, label: &str, value: String) -> Row {
    Row::text(id, label, &value)
}

fn build_model(c: &Config) -> SettingsModel {
    SettingsModel::new(alloc::vec![
        Category::sections(
            "pool",
            "Pool",
            alloc::vec![
                Section::new(
                    "Import",
                    alloc::vec![Row::action("import", "Import scruple.conf from a drive").value("Import")],
                ),
                Section::new(
                "Connection",
                alloc::vec![
                    text_row("pool", "Pool", pool_text(c)),
                    text_row("path", "WebSocket path", c.ws_path.clone()),
                    text_row("address", "Payout address", c.address.clone()),
                    text_row("worker", "Worker name", c.worker.clone()),
                ],
            ),
            ],
        )
        .icon("pool")
        .summary("Where shares go"),
        Category::sections(
            "mining",
            "Mining",
            alloc::vec![
                Section::new(
                    "Performance",
                    alloc::vec![
                        text_row("threads", "Threads (0 is every core)", c.threads.to_string()),
                        Row::toggle("full_mem", "Full memory mode (2 GB)", c.full_mem),
                        Row::toggle("jit", "RandomX JIT", c.jit),
                    ],
                ),
                Section::new(
                    "Heat",
                    alloc::vec![
                        Row::toggle("thermal", "Reduce threads to hold a target temperature", c.thermal),
                        text_row("temp_max", "Target temperature (C)", c.temp_max.to_string()),
                        text_row("temp_crit", "Stop mining above (C)", c.temp_crit.to_string()),
                    ],
                ),
                Section::new(
                    "Fan",
                    alloc::vec![text_row("fan_ec", "Fan registers (LOW:HIGH, or off)", fan_ec_text(c))],
                ),
            ],
        )
        .icon("mining")
        .summary("Speed and temperature"),
        Category::sections(
            "system",
            "System",
            alloc::vec![
                Section::new(
                    "Clock and safety",
                    alloc::vec![
                        text_row("ntp", "NTP (auto, off or host[:port])", ntp_text(c)),
                        text_row("watchdog", "Watchdog seconds (0 is off)", c.watchdog_secs.to_string()),
                    ],
                ),
                Section::new(
                    "Debug",
                    alloc::vec![
                        text_row("debug_port", "Debug web port (screenshot and log, or off)", debug_port_text(c)),
                        text_row("debug_token", "Debug token for remote changes (or off)", debug_token_text(c)),
                        text_row("log_part", "Log to partition id (or off)", log_part_text(c)),
                    ],
                ),
            ],
        )
        .icon("system")
        .summary("Time and watchdog"),
        Category::new(
            "actions",
            "Apply",
            alloc::vec![
                Row::action("save", "Save and restart the miner").value("Save"),
                Row::action("reset", "Delete saved settings and restart").value("Reset"),
            ],
        )
        .icon("actions")
        .summary("Save and restart"),
    ])
}

fn apply_text(c: &mut Config, path: &str, value: &str) -> Result<(), String> {
    let key = path.rsplit('/').next().unwrap_or(path);
    if value.trim().is_empty() {
        return Err(alloc::format!("{key} cannot be empty"));
    }
    let text = alloc::format!("address=placeholder\n{key}={}\n", value.trim());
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
        "debug_port" => c.debug_port = parsed.debug_port,
        "debug_token" => c.debug_token = parsed.debug_token,
        "log_part" => c.log_part = parsed.log_part,
        "fan_ec" => c.fan_ec = parsed.fan_ec,
        _ => return Err(alloc::format!("{key} is not editable")),
    }
    if c.temp_max >= c.temp_crit {
        return Err("the target temperature must be below the stop temperature".to_string());
    }
    Ok(())
}

impl Setup {
    pub fn new(config: &Config) -> Self {
        Self { base: config.clone(), model: build_model(config) }
    }

    pub fn model(&self) -> &SettingsModel {
        &self.model
    }

    pub fn replace(&mut self, config: &Config) {
        self.base = config.clone();
        self.model = build_model(config);
    }

    pub fn into_model(self) -> SettingsModel {
        self.model
    }

    pub fn config(&self) -> Result<Config, String> {
        conf::parse(&conf::serialize(&self.base))
    }

    pub fn text_of(&self, path: &str) -> String {
        match self.model.row(path).map(|r| &r.kind) {
            Some(RowKind::Text(v)) => v.clone(),
            _ => String::new(),
        }
    }

    pub fn edit(&mut self, path: &str, value: &str) -> Result<(), String> {
        let mut candidate = self.base.clone();
        apply_text(&mut candidate, path, value)?;
        self.base = candidate;
        let shown = self.shown_text(path);
        self.model.set(path, Value::Text(shown));
        let rows: Vec<(&str, String)> = TEXT_PATHS.iter().map(|p| (*p, self.shown_text(p))).collect();
        for (p, v) in rows {
            self.model.set(p, Value::Text(v));
        }
        Ok(())
    }

    fn shown_text(&self, path: &str) -> String {
        match path {
            POOL => pool_text(&self.base),
            PATH => self.base.ws_path.clone(),
            ADDRESS => self.base.address.clone(),
            WORKER => self.base.worker.clone(),
            THREADS => self.base.threads.to_string(),
            TEMP_MAX => self.base.temp_max.to_string(),
            TEMP_CRIT => self.base.temp_crit.to_string(),
            NTP => ntp_text(&self.base),
            WATCHDOG => self.base.watchdog_secs.to_string(),
            DEBUG_PORT => debug_port_text(&self.base),
            DEBUG_TOKEN => debug_token_text(&self.base),
            LOG_PART => log_part_text(&self.base),
            FAN_EC => fan_ec_text(&self.base),
            _ => String::new(),
        }
    }

    pub fn toggled(&mut self, path: &str, value: bool) {
        match path {
            FULL_MEM => self.base.full_mem = value,
            JIT => self.base.jit = value,
            THERMAL => self.base.thermal = value,
            _ => return,
        }
        self.model.set(path, on(value));
    }
}
