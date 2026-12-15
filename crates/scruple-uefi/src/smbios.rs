use alloc::string::String;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SystemInfo {
    pub manufacturer: String,
    pub product: String,
    pub version: String,
}

impl SystemInfo {
    pub fn is_thinkpad(&self) -> bool {
        self.manufacturer.to_ascii_uppercase().contains("LENOVO") && self.version.to_ascii_uppercase().contains("THINKPAD")
    }
}

fn string_at(strings: &[u8], index: u8) -> String {
    if index == 0 {
        return String::new();
    }
    strings
        .split(|b| *b == 0)
        .nth(index as usize - 1)
        .map(|s| String::from_utf8_lossy(s).trim().into())
        .unwrap_or_default()
}

pub fn parse_system_info(table: &[u8]) -> Option<SystemInfo> {
    let mut at = 0usize;
    while at + 4 <= table.len() {
        let kind = table[at];
        let len = table[at + 1] as usize;
        if len < 4 || at + len > table.len() {
            return None;
        }
        let mut end = at + len;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        let strings = table.get(at + len..end).unwrap_or(&[]);
        if kind == 1 && len >= 8 {
            let field = |off: usize| table.get(at + off).copied().unwrap_or(0);
            return Some(SystemInfo {
                manufacturer: string_at(strings, field(4)),
                product: string_at(strings, field(5)),
                version: string_at(strings, field(6)),
            });
        }
        if kind == 127 {
            return None;
        }
        at = end + 2;
    }
    None
}

pub fn fan_rpm_from_registers(low: u8, high: u8) -> Option<u32> {
    let rpm = ((high as u32) << 8) | low as u32;
    if rpm == 0xFFFF { None } else { Some(rpm) }
}
