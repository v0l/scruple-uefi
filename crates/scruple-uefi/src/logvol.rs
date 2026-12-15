use alloc::format;
use alloc::string::String;

pub fn mbr_id(signature: [u8; 4], partition: u32) -> String {
    format!("{:08x}-{:02x}", u32::from_le_bytes(signature), partition)
}

pub fn gpt_id(guid_bytes: [u8; 16]) -> String {
    let d1 = u32::from_le_bytes([guid_bytes[0], guid_bytes[1], guid_bytes[2], guid_bytes[3]]);
    let d2 = u16::from_le_bytes([guid_bytes[4], guid_bytes[5]]);
    let d3 = u16::from_le_bytes([guid_bytes[6], guid_bytes[7]]);
    format!(
        "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        guid_bytes[8], guid_bytes[9], guid_bytes[10], guid_bytes[11], guid_bytes[12], guid_bytes[13], guid_bytes[14], guid_bytes[15]
    )
}

pub fn matches(wanted: &str, id: &str) -> bool {
    let w = wanted.trim();
    !w.is_empty() && w.eq_ignore_ascii_case(id)
}

pub fn pick<'a>(wanted: &str, ids: &'a [Option<String>]) -> Option<usize> {
    ids.iter().position(|id| id.as_deref().is_some_and(|i| matches(wanted, i)))
}

pub fn valid_spec(spec: &str) -> bool {
    let s = spec.trim();
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}
