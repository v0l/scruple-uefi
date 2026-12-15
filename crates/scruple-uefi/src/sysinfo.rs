use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub struct MemoryDevice {
    pub size_mb: u32,
    pub speed_mts: u32,
    pub kind: u8,
    pub locator: String,
}

pub struct Processor {
    pub name: String,
    pub cores: u32,
    pub threads: u32,
    pub max_mhz: u32,
}

pub struct Smbios {
    pub processors: Vec<Processor>,
    pub memory: Vec<MemoryDevice>,
    pub product: String,
    pub vendor: String,
}

pub fn brand_from_cpuid(leaves: [[u32; 4]; 3]) -> String {
    let mut bytes = Vec::with_capacity(48);
    for leaf in leaves {
        for reg in leaf {
            bytes.extend_from_slice(&reg.to_le_bytes());
        }
    }
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    collapse_spaces(&text)
}

pub fn collapse_spaces(s: &str) -> String {
    let mut out = String::new();
    for word in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn string_at(strings: &[u8], index: u8) -> String {
    if index == 0 {
        return String::new();
    }
    let mut n = 1u8;
    for part in strings.split(|b| *b == 0) {
        if n == index {
            return collapse_spaces(&String::from_utf8_lossy(part));
        }
        n += 1;
    }
    String::new()
}

fn le16(b: &[u8], at: usize) -> u32 {
    if at + 2 > b.len() { 0 } else { u16::from_le_bytes([b[at], b[at + 1]]) as u32 }
}

fn le32(b: &[u8], at: usize) -> u32 {
    if at + 4 > b.len() { 0 } else { u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) }
}

pub fn parse_structures(table: &[u8]) -> Smbios {
    let mut out = Smbios { processors: Vec::new(), memory: Vec::new(), product: String::new(), vendor: String::new() };
    let mut at = 0usize;
    while at + 4 <= table.len() {
        let kind = table[at];
        let len = table[at + 1] as usize;
        if len < 4 || at + len > table.len() {
            break;
        }
        let formatted = &table[at..at + len];
        let mut end = at + len;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        let strings = &table[at + len..end.min(table.len())];
        match kind {
            1 if len >= 8 => {
                out.vendor = string_at(strings, formatted[4]);
                out.product = string_at(strings, formatted[5]);
            }
            4 if len >= 0x18 => {
                let mut cores = formatted.get(0x23).copied().unwrap_or(0) as u32;
                let mut threads = formatted.get(0x25).copied().unwrap_or(0) as u32;
                if len >= 0x30 {
                    if cores == 255 {
                        cores = le16(formatted, 0x2A);
                    }
                    if threads == 255 {
                        threads = le16(formatted, 0x2E);
                    }
                }
                out.processors.push(Processor {
                    name: string_at(strings, formatted[0x10]),
                    cores,
                    threads,
                    max_mhz: le16(formatted, 0x14),
                });
            }
            17 if len >= 0x15 => {
                let raw = le16(formatted, 0x0C);
                let size_mb = match raw {
                    0 | 0xFFFF => 0,
                    0x7FFF => le32(formatted, 0x1C),
                    r if r & 0x8000 != 0 => (r & 0x7FFF) / 1024,
                    r => r,
                };
                let speed = if len >= 0x5C && le16(formatted, 0x54) != 0 { le32(formatted, 0x54) } else { le16(formatted, 0x15) };
                out.memory.push(MemoryDevice {
                    size_mb,
                    speed_mts: speed,
                    kind: formatted.get(0x12).copied().unwrap_or(0),
                    locator: string_at(strings, formatted[0x10]),
                });
            }
            127 => break,
            _ => {}
        }
        at = end + 2;
    }
    out
}

pub fn memory_kind(kind: u8) -> &'static str {
    match kind {
        0x12 => "DDR",
        0x13 => "DDR2",
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1E => "LPDDR4",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        _ => "",
    }
}

pub fn summary_line(machine: &str, cpu: &str, memory: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for p in [machine, cpu, memory] {
        if !p.is_empty() {
            parts.push(p);
        }
    }
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str("  |  ");
        }
        out.push_str(p);
    }
    out
}

pub fn fan_present(outcome: &FanOutcome) -> bool {
    matches!(outcome, FanOutcome::Reading { .. } | FanOutcome::HardwareMonitor { .. } | FanOutcome::Simulated)
}

pub fn fan_note(outcome: &FanOutcome) -> String {
    match outcome {
        FanOutcome::Reading { low, high } => format!("EC {low:#04x}:{high:#04x}"),
        FanOutcome::HardwareMonitor { connected: 1 } => String::from("Super I/O, 1 fan"),
        FanOutcome::HardwareMonitor { connected } => format!("Super I/O, {connected} fans"),
        FanOutcome::Simulated => String::from("simulated"),
        FanOutcome::Off => String::from("off in settings"),
        FanOutcome::SkippedAfterCrash => String::from("skipped, last boot died here"),
        FanOutcome::Hypervisor => String::from("no EC in a VM"),
        FanOutcome::NoReply => String::from("EC silent at those registers"),
        FanOutcome::Implausible { low, high } => format!("EC gave {low:#04x} {high:#04x}"),
    }
}

pub enum FanOutcome {
    Reading { low: u8, high: u8 },
    HardwareMonitor { connected: u8 },
    Simulated,
    Off,
    SkippedAfterCrash,
    Hypervisor,
    NoReply,
    Implausible { low: u8, high: u8 },
}

pub fn size_text(mb: u64) -> String {
    if mb >= 1024 && mb % 1024 == 0 {
        format!("{} GB", mb / 1024)
    } else if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

pub fn processor_line(p: &Processor, fallback_name: &str) -> String {
    let name = if p.name.is_empty() { fallback_name } else { &p.name };
    let mut text = String::from(name);
    if p.cores > 0 {
        if p.threads > 0 && p.threads != p.cores {
            text.push_str(&format!(", {} cores {} threads", p.cores, p.threads));
        } else {
            text.push_str(&format!(", {} cores", p.cores));
        }
    }
    text
}

pub fn memory_line(devices: &[MemoryDevice], usable_mb: u64) -> String {
    let fitted: Vec<&MemoryDevice> = devices.iter().filter(|d| d.size_mb > 0).collect();
    if fitted.is_empty() {
        return format!("{} usable", size_text(usable_mb));
    }
    let total: u64 = fitted.iter().map(|d| d.size_mb as u64).sum();
    let mut text = size_text(total);
    let kind = memory_kind(fitted[0].kind);
    if !kind.is_empty() {
        text.push(' ');
        text.push_str(kind);
    }
    let speed = fitted.iter().map(|d| d.speed_mts).max().unwrap_or(0);
    if speed > 0 {
        text.push_str(&format!("-{speed}"));
    }
    let same = fitted.iter().all(|d| d.size_mb == fitted[0].size_mb);
    if same {
        text.push_str(&format!(" ({} x {})", fitted.len(), size_text(fitted[0].size_mb as u64)));
    } else {
        text.push_str(&format!(" ({} modules)", fitted.len()));
    }
    text
}

pub fn table_bounds_v2(entry: &[u8]) -> Option<(u64, usize)> {
    if entry.len() < 0x1F || &entry[0..4] != b"_SM_" {
        return None;
    }
    let len = le16(entry, 0x16) as usize;
    let addr = le32(entry, 0x18) as u64;
    if addr == 0 || len == 0 { None } else { Some((addr, len)) }
}

pub fn table_bounds_v3(entry: &[u8]) -> Option<(u64, usize)> {
    if entry.len() < 0x18 || &entry[0..5] != b"_SM3_" {
        return None;
    }
    let len = le32(entry, 0x0C) as usize;
    let addr = u64::from_le_bytes([entry[0x10], entry[0x11], entry[0x12], entry[0x13], entry[0x14], entry[0x15], entry[0x16], entry[0x17]]);
    if addr == 0 || len == 0 { None } else { Some((addr, len)) }
}
