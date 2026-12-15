use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::conf::{self, Config};

pub const MAX_CONF_BYTES: usize = 16 * 1024;

pub struct Candidate {
    pub label: String,
    pub text: String,
}

pub struct Found {
    pub label: String,
    pub config: Config,
}

pub struct Scan {
    pub found: Option<Found>,
    pub problems: Vec<String>,
}

pub fn pick(candidates: &[Candidate]) -> Scan {
    let mut problems = Vec::new();
    for c in candidates {
        match conf::parse(&c.text) {
            Ok(config) => {
                return Scan { found: Some(Found { label: c.label.clone(), config }), problems };
            }
            Err(e) => problems.push(format!("{}: {e}", c.label)),
        }
    }
    Scan { found: None, problems }
}

pub fn failure_text(problems: &[String]) -> String {
    if problems.is_empty() {
        return String::from("no scruple.conf found on any drive, put it in the root of a FAT32 USB stick");
    }
    let mut out = String::from("scruple.conf is not usable: ");
    for (i, p) in problems.iter().enumerate() {
        if i > 0 {
            out.push_str("; ");
        }
        out.push_str(p);
    }
    out
}
