use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const MAX_TABLE_BYTES: u32 = 8 * 1024 * 1024;
const HEADER_LEN: usize = 36;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Root {
    Xsdt(u64),
    Rsdt(u32),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Header {
    pub signature: [u8; 4],
    pub length: u32,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Listed {
    pub signature: [u8; 4],
    pub length: u32,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le64(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

pub fn root_of(rsdp: &[u8]) -> Option<Root> {
    if rsdp.len() < 20 || &rsdp[..8] != b"RSD PTR " {
        return None;
    }
    if rsdp[15] >= 2 && rsdp.len() >= 36 {
        let x = le64(rsdp, 24);
        if x != 0 {
            return Some(Root::Xsdt(x));
        }
    }
    let r = le32(rsdp, 16);
    if r == 0 { None } else { Some(Root::Rsdt(r)) }
}

pub fn header_of(table: &[u8]) -> Option<Header> {
    if table.len() < 8 {
        return None;
    }
    Some(Header { signature: [table[0], table[1], table[2], table[3]], length: le32(table, 4) })
}

pub fn clamp_len(length: u32) -> Option<u32> {
    if (HEADER_LEN as u32..=MAX_TABLE_BYTES).contains(&length) { Some(length) } else { None }
}

pub fn entries_of(root_table: &[u8], root: Root) -> Vec<u64> {
    let width = match root {
        Root::Xsdt(_) => 8,
        Root::Rsdt(_) => 4,
    };
    if root_table.len() <= HEADER_LEN {
        return Vec::new();
    }
    root_table[HEADER_LEN..]
        .chunks_exact(width)
        .map(|c| if width == 8 { le64(c, 0) } else { le32(c, 0) as u64 })
        .filter(|a| *a != 0)
        .collect()
}

pub fn dsdt_of(fadt: &[u8]) -> Option<u64> {
    if fadt.len() >= 148 {
        let wide = le64(fadt, 140);
        if wide != 0 {
            return Some(wide);
        }
    }
    if fadt.len() >= 44 {
        let narrow = le32(fadt, 40);
        if narrow != 0 {
            return Some(narrow as u64);
        }
    }
    None
}

fn name_of(signature: &[u8; 4], nth: usize) -> String {
    let sig: String = signature.iter().map(|b| if b.is_ascii_graphic() { *b as char } else { '?' }).collect();
    if nth <= 1 { format!("{sig}.aml") } else { format!("{sig}{nth}.aml") }
}

pub fn listing_text(tables: &[Listed]) -> String {
    let mut seen: Vec<([u8; 4], usize)> = Vec::new();
    let mut out = String::from("ACPI tables\n\n");
    for t in tables {
        let n = match seen.iter_mut().find(|(s, _)| *s == t.signature) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                seen.push((t.signature, 1));
                1
            }
        };
        let sig: String = t.signature.iter().map(|b| if b.is_ascii_graphic() { *b as char } else { '?' }).collect();
        out.push_str(&format!("{sig} {} bytes  /acpi/{}\n", t.length, name_of(&t.signature, n)));
    }
    out
}

pub fn parse_name(name: &str) -> Option<([u8; 4], usize)> {
    let stem = name.strip_suffix(".aml")?;
    if stem.len() < 4 || !stem.is_char_boundary(4) {
        return None;
    }
    let (sig, rest) = stem.split_at(4);
    if !sig.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
        return None;
    }
    let nth = if rest.is_empty() {
        1
    } else {
        let n: usize = rest.parse().ok()?;
        if n < 2 {
            return None;
        }
        n
    };
    let b = sig.as_bytes();
    Some(([b[0], b[1], b[2], b[3]], nth))
}
