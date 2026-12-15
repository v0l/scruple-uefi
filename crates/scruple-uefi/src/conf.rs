use alloc::string::{String, ToString};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashTest {
    Panic(u64),
    Hang(u64),
}

pub fn parse_crash_test(v: &str) -> Option<CrashTest> {
    let (kind, secs) = v.split_once(':')?;
    let secs: u64 = secs.trim().parse().ok()?;
    match kind.trim() {
        "panic" => Some(CrashTest::Panic(secs)),
        "hang" => Some(CrashTest::Hang(secs)),
        _ => None,
    }
}

fn parse_register(s: &str) -> Option<u8> {
    let s = s.trim();
    match s.strip_prefix("0x") {
        Some(h) => u8::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

pub fn parse_fan_ec(v: &str) -> Result<Option<(u8, u8)>, String> {
    if matches!(v.trim(), "off" | "none" | "0" | "false") {
        return Ok(None);
    }
    let bad = || String::from("fan_ec is LOW:HIGH register numbers such as 0x84:0x85, or off");
    let (low, high) = v.split_once(':').ok_or_else(bad)?;
    match (parse_register(low), parse_register(high)) {
        (Some(l), Some(h)) => Ok(Some((l, h))),
        _ => Err(bad()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub pool_host: String,
    pub pool_port: u16,
    pub tls: bool,
    pub sni: Option<String>,
    pub ws_path: String,
    pub address: String,
    pub worker: String,
    pub threads: usize,
    pub full_mem: bool,
    pub jit: bool,
    pub thermal: bool,
    pub temp_max: i32,
    pub temp_crit: i32,
    pub fake_temp: Option<(i32, i32, u64)>,
    pub fake_fan: Option<u32>,
    pub fan_ec: Option<(u8, u8)>,
    pub log_part: Option<String>,
    pub debug_port: u16,
    pub debug_token: String,
    pub crash_at: Option<String>,
    pub watchdog_secs: u64,
    pub ntp: crate::sntp::NtpSetting,
    pub crash_test: Option<CrashTest>,
    pub screen_mode: Option<(usize, usize)>,
    pub dashboard: bool,
    pub stop_after: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pool_host: "10.0.2.2".to_string(),
            pool_port: 9090,
            tls: false,
            sni: None,
            ws_path: "/".to_string(),
            address: String::new(),
            worker: "scruple-uefi".to_string(),
            threads: 0,
            full_mem: false,
            jit: true,
            thermal: false,
            temp_max: 80,
            temp_crit: 95,
            fake_temp: None,
            fake_fan: None,
            fan_ec: Some((0x84, 0x85)),
            log_part: None,
            debug_port: 0,
            debug_token: String::new(),
            crash_at: None,
            watchdog_secs: 120,
            ntp: crate::sntp::NtpSetting::Auto,
            crash_test: None,
            screen_mode: None,
            dashboard: true,
            stop_after: 0,
        }
    }
}

pub fn serialize(c: &Config) -> String {
    use crate::sntp::NtpSetting;
    let mut s = String::new();
    let scheme = if c.tls { "wss://" } else { "ws://" };
    s.push_str(&alloc::format!("pool={scheme}{}:{}\n", c.pool_host, c.pool_port));
    s.push_str(&alloc::format!("path={}\n", c.ws_path));
    if let Some(sni) = &c.sni {
        s.push_str(&alloc::format!("sni={sni}\n"));
    }
    s.push_str(&alloc::format!("address={}\n", c.address));
    s.push_str(&alloc::format!("worker={}\n", c.worker));
    s.push_str(&alloc::format!("threads={}\n", c.threads));
    s.push_str(&alloc::format!("full_mem={}\n", c.full_mem));
    s.push_str(&alloc::format!("jit={}\n", c.jit));
    s.push_str(&alloc::format!("thermal={}\n", c.thermal));
    s.push_str(&alloc::format!("temp_target={}\n", c.temp_max));
    s.push_str(&alloc::format!("temp_crit={}\n", c.temp_crit));
    s.push_str(&alloc::format!("watchdog={}\n", c.watchdog_secs));
    if let Some((w, h)) = c.screen_mode {
        s.push_str(&alloc::format!("mode={w}x{h}\n"));
    }
    s.push_str(&alloc::format!("dashboard={}\n", c.dashboard));
    match &c.log_part {
        Some(id) => s.push_str(&alloc::format!("log_part={id}\n")),
        None => s.push_str("log_part=off\n"),
    }
    s.push_str(&alloc::format!("debug_port={}\n", c.debug_port));
    s.push_str(&alloc::format!("debug_token={}\n", if c.debug_token.is_empty() { "off" } else { &c.debug_token }));
    match c.fan_ec {
        Some((low, high)) => s.push_str(&alloc::format!("fan_ec={low:#x}:{high:#x}\n")),
        None => s.push_str("fan_ec=off\n"),
    }
    match &c.ntp {
        NtpSetting::Auto => s.push_str("ntp=auto\n"),
        NtpSetting::Off => s.push_str("ntp=off\n"),
        NtpSetting::Host { host, port } => s.push_str(&alloc::format!("ntp={host}:{port}\n")),
    }
    s
}

pub const MIN_TOKEN_LEN: usize = 8;
pub const MAX_TOKEN_LEN: usize = 64;

pub fn valid_token(v: &str) -> bool {
    (MIN_TOKEN_LEN..=MAX_TOKEN_LEN).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_graphic())
}

pub fn apply_body(base: &Config, body: &[u8]) -> Result<Config, String> {
    let text = core::str::from_utf8(body).map_err(|_| String::from("the body is not text"))?;
    if text.trim().is_empty() {
        return Err(String::from("the body is empty"));
    }
    parse_over(base.clone(), text)
}

pub fn parse(text: &str) -> Result<Config, String> {
    parse_over(Config::default(), text)
}

pub fn parse_over(base: Config, text: &str) -> Result<Config, String> {
    let mut c = base;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| alloc::format!("line {}: expected key=value", n + 1))?;
        let (k, v) = (k.trim(), v.trim());
        match k {
            "pool" => {
                let (tls, v) = match v.strip_prefix("wss://") {
                    Some(rest) => (true, rest),
                    None => (false, v.strip_prefix("ws://").unwrap_or(v)),
                };
                let default_port = if tls { 443 } else { 80 };
                let (host, port) = match v.rsplit_once(':') {
                    Some((h, p)) => (h, p.parse::<u16>().map_err(|_| alloc::format!("line {}: bad port", n + 1))?),
                    None => (v, default_port),
                };
                if host.is_empty() {
                    return Err(alloc::format!("line {}: empty pool host", n + 1));
                }
                c.tls = tls;
                c.pool_host = host.to_string();
                c.pool_port = port;
            }
            "path" => c.ws_path = v.to_string(),
            "sni" => c.sni = Some(v.to_string()),
            "address" => c.address = v.to_string(),
            "worker" => c.worker = v.to_string(),
            "threads" => c.threads = v.parse().map_err(|_| alloc::format!("line {}: bad threads", n + 1))?,
            "full_mem" => c.full_mem = matches!(v, "1" | "true" | "yes"),
            "jit" => c.jit = !matches!(v, "0" | "false" | "no"),
            "thermal" => c.thermal = !matches!(v, "0" | "false" | "no"),
            "temp_max" | "temp_target" => c.temp_max = v.parse().map_err(|_| alloc::format!("line {}: bad {k}", n + 1))?,
            "ntp" => {
                if matches!(v, "off" | "none" | "0" | "false") {
                    c.ntp = crate::sntp::NtpSetting::Off;
                } else if matches!(v, "auto" | "") {
                    c.ntp = crate::sntp::NtpSetting::Auto;
                } else {
                    let (host, port) = match v.rsplit_once(':') {
                        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| alloc::format!("line {}: bad ntp port", n + 1))?),
                        None => (v, 123),
                    };
                    if host.is_empty() {
                        return Err(alloc::format!("line {}: empty ntp host", n + 1));
                    }
                    c.ntp = crate::sntp::NtpSetting::Host { host: host.to_string(), port };
                }
            }
            "watchdog" => c.watchdog_secs = v.parse().map_err(|_| alloc::format!("line {}: bad watchdog seconds", n + 1))?,
            "crash_test" => {
                c.crash_test = Some(
                    parse_crash_test(v)
                        .ok_or_else(|| alloc::format!("line {}: crash_test is panic:SECS or hang:SECS", n + 1))?,
                )
            }
            "crash_at" => c.crash_at = Some(v.to_string()),
            "log_part" => {
                if matches!(v, "off" | "none") {
                    c.log_part = None;
                } else if crate::logvol::valid_spec(v) {
                    c.log_part = Some(v.trim().to_string());
                } else {
                    return Err(alloc::format!("line {}: log_part is a partition id like 81c60eff-02, or off", n + 1));
                }
            }
            "debug_token" => {
                c.debug_token = if matches!(v, "off" | "none") {
                    String::new()
                } else if valid_token(v) {
                    v.to_string()
                } else {
                    return Err(alloc::format!("line {}: debug_token is {MIN_TOKEN_LEN} to {MAX_TOKEN_LEN} characters with no spaces, or off", n + 1));
                }
            }
            "debug_port" => {
                c.debug_port = if matches!(v, "off" | "none") {
                    0
                } else {
                    v.parse().map_err(|_| alloc::format!("line {}: debug_port is a port number, or off", n + 1))?
                }
            }
            "fan_ec" => c.fan_ec = parse_fan_ec(v).map_err(|e| alloc::format!("line {}: {e}", n + 1))?,
            "fake_fan" => c.fake_fan = Some(v.parse().map_err(|_| alloc::format!("line {}: bad fake_fan", n + 1))?),
            "fake_temp" => {
                let mut it = v.split(':');
                let parse = |s: Option<&str>| s.and_then(|x| x.trim().parse::<i64>().ok());
                match (parse(it.next()), parse(it.next()), parse(it.next())) {
                    (Some(a), Some(b), Some(s)) if s > 0 => c.fake_temp = Some((a as i32, b as i32, s as u64)),
                    _ => return Err(alloc::format!("line {}: fake_temp is start:peak:seconds", n + 1)),
                }
            }
            "temp_crit" => c.temp_crit = v.parse().map_err(|_| alloc::format!("line {}: bad temp_crit", n + 1))?,
            "mode" => {
                let (w, h) = v.split_once('x').ok_or_else(|| alloc::format!("line {}: mode is WIDTHxHEIGHT", n + 1))?;
                match (w.trim().parse::<usize>(), h.trim().parse::<usize>()) {
                    (Ok(w), Ok(h)) if w > 0 && h > 0 => c.screen_mode = Some((w, h)),
                    _ => return Err(alloc::format!("line {}: mode is WIDTHxHEIGHT", n + 1)),
                }
            }
            "dashboard" => c.dashboard = !matches!(v, "0" | "false" | "no" | "off"),
            "stop_after" => c.stop_after = v.parse().map_err(|_| alloc::format!("line {}: bad stop_after", n + 1))?,
            other => return Err(alloc::format!("line {}: unknown key {other}", n + 1)),
        }
    }
    if c.address.is_empty() {
        return Err("address is required".to_string());
    }
    Ok(c)
}
