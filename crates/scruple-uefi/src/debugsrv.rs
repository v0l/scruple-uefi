use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const MAX_HEAD_BYTES: usize = 4096;
pub const MAX_BODY_BYTES: usize = 2048;
pub const MAX_STEP: usize = 16;
pub const DEFAULT_LOG_LINES: usize = 200;
pub const MAX_LOG_LINES: usize = 2000;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub path: String,
    pub query: String,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Incomplete,
    Ready(Request),
    Refused(u16),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Index,
    Screen,
    Log,
    AcpiList,
    Superio,
    Cpu,
    Config,
    Reboot,
    Safe,
    SafeClear,
    AcpiTable(String),
    NotFound,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Access {
    Open,
    WrongMethod,
}

pub fn access(method: &Method, route: &Route) -> Access {
    match (method, route) {
        (_, Route::NotFound) => Access::Open,
        (Method::Get, Route::Reboot) | (Method::Get, Route::SafeClear) => Access::WrongMethod,
        (Method::Get, _) => Access::Open,
        (Method::Post, Route::Config) | (Method::Post, Route::Reboot) | (Method::Post, Route::SafeClear) => Access::Open,
        (Method::Post, _) => Access::WrongMethod,
    }
}

fn header_value<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) { Some(v.trim()) } else { None }
    })
}

pub fn parse_request(buf: &[u8]) -> Parsed {
    let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        if buf.len() > MAX_HEAD_BYTES {
            return Parsed::Refused(431);
        }
        let line_end = buf.windows(2).position(|w| w == b"\r\n");
        if let Some(end) = line_end {
            let Ok(line) = core::str::from_utf8(&buf[..end]) else {
                return Parsed::Refused(400);
            };
            let mut parts = line.split(' ');
            let (Some(_), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next()) else {
                return Parsed::Refused(400);
            };
            if !version.starts_with("HTTP/") || !target.starts_with('/') {
                return Parsed::Refused(400);
            }
        }
        return Parsed::Incomplete;
    };
    if head_end > MAX_HEAD_BYTES {
        return Parsed::Refused(431);
    }
    let Ok(head) = core::str::from_utf8(&buf[..head_end]) else {
        return Parsed::Refused(400);
    };
    let line = head.lines().next().unwrap_or("");
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next()) else {
        return Parsed::Refused(400);
    };
    if !version.starts_with("HTTP/") || !target.starts_with('/') {
        return Parsed::Refused(400);
    }
    let method = match method {
        "GET" => Method::Get,
        "POST" => Method::Post,
        _ => return Parsed::Refused(405),
    };
    let mut body = Vec::new();
    if method == Method::Post {
        let len = match header_value(head, "content-length") {
            Some(v) => match v.parse::<usize>() {
                Ok(n) => n,
                Err(_) => return Parsed::Refused(400),
            },
            None => 0,
        };
        if len > MAX_BODY_BYTES {
            return Parsed::Refused(413);
        }
        let start = head_end + 4;
        if buf.len() < start + len {
            return Parsed::Incomplete;
        }
        body.extend_from_slice(&buf[start..start + len]);
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    Parsed::Ready(Request { method, path: String::from(path), query: String::from(query), body })
}

pub fn route(path: &str) -> Route {
    match path {
        "/" => Route::Index,
        "/screen.bmp" => Route::Screen,
        "/log" => Route::Log,
        "/config" => Route::Config,
        "/reboot" => Route::Reboot,
        "/acpi" => Route::AcpiList,
        "/superio" => Route::Superio,
        "/cpu" => Route::Cpu,
        "/safe" => Route::Safe,
        "/safe/clear" => Route::SafeClear,
        _ => match path.strip_prefix("/acpi/") {
            Some(name) if !name.contains('/') && !name.is_empty() => Route::AcpiTable(String::from(name)),
            _ => Route::NotFound,
        },
    }
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| kv.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
}

pub fn scale_step(query: &str) -> usize {
    match query_value(query, "scale").and_then(|v| v.parse::<usize>().ok()) {
        Some(0) | None => 1,
        Some(n) => n.min(MAX_STEP),
    }
}

pub fn line_limit(query: &str) -> usize {
    match query_value(query, "n").and_then(|v| v.parse::<usize>().ok()) {
        Some(0) | None => DEFAULT_LOG_LINES,
        Some(n) => n.min(MAX_LOG_LINES),
    }
}

pub fn bmp_row_bytes(w: usize) -> usize {
    (w * 3).div_ceil(4) * 4
}

pub fn bmp_len(w: usize, h: usize) -> usize {
    54 + bmp_row_bytes(w) * h
}

pub fn bmp_header(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(54);
    v.extend_from_slice(b"BM");
    v.extend_from_slice(&(bmp_len(w, h) as u32).to_le_bytes());
    v.extend_from_slice(&[0, 0, 0, 0]);
    v.extend_from_slice(&54u32.to_le_bytes());
    v.extend_from_slice(&40u32.to_le_bytes());
    v.extend_from_slice(&(w as i32).to_le_bytes());
    v.extend_from_slice(&(h as i32).to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&24u16.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&((bmp_row_bytes(w) * h) as u32).to_le_bytes());
    v.extend_from_slice(&2835u32.to_le_bytes());
    v.extend_from_slice(&2835u32.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v
}

pub fn bmp_row(rgb: &[u8], w: usize, y: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(bmp_row_bytes(w));
    let row = &rgb[y * w * 3..(y + 1) * w * 3];
    for px in row.chunks_exact(3) {
        out.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    while out.len() < bmp_row_bytes(w) {
        out.push(0);
    }
    out
}

pub fn bmp_row_for_send(rgb: &[u8], w: usize, h: usize, sent_rows: usize) -> Vec<u8> {
    bmp_row(rgb, w, h - 1 - sent_rows)
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

pub fn response_head(status: u16, content_type: &str, length: usize) -> Vec<u8> {
    format!(
        "HTTP/1.0 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        reason(status)
    )
    .into_bytes()
}

pub fn index_text(w: usize, h: usize) -> String {
    format!(
        "scruple-uefi debug\n\nscreen {w}x{h}\n\n/screen.bmp  the screen as a bitmap, add ?scale=2 to keep every second pixel\n/log         the recent log, add ?n=500 for more lines\n/acpi        the firmware ACPI tables, each downloadable as raw AML\n/superio     the Super I/O chip found and its hardware monitor registers\n/cpu         the CPU clock, turbo limits, power state control and temperature limits (Intel)\n/config      GET the running config, POST scruple.conf lines to save them and restart the miner\n/reboot      POST to reset the machine\n/safe        GET the features safe mode switched off after a crash, POST /safe/clear to forget them and restart the miner\n"
    )
}

pub struct Sender {
    parts: Vec<Vec<u8>>,
    part: usize,
    at: usize,
}

impl Sender {
    pub fn new(parts: Vec<Vec<u8>>) -> Sender {
        Sender { parts, part: 0, at: 0 }
    }

    pub fn next_chunk(&mut self, max: usize) -> Option<Vec<u8>> {
        while self.part < self.parts.len() && self.at >= self.parts[self.part].len() {
            self.part += 1;
            self.at = 0;
        }
        let p = self.parts.get(self.part)?;
        let end = (self.at + max).min(p.len());
        let out = p[self.at..end].to_vec();
        self.at = end;
        Some(out)
    }
}
