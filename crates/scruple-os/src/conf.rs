use alloc::string::{String, ToString};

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
            worker: "scruple-os".to_string(),
            threads: 0,
            full_mem: false,
            jit: true,
            stop_after: 0,
        }
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut c = Config::default();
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
            "stop_after" => c.stop_after = v.parse().map_err(|_| alloc::format!("line {}: bad stop_after", n + 1))?,
            other => return Err(alloc::format!("line {}: unknown key {other}", n + 1)),
        }
    }
    if c.address.is_empty() {
        return Err("address is required".to_string());
    }
    Ok(c)
}
