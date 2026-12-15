use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::safe;

pub const KNOWN_KEY: &[u8] = b"test key 000";
pub const KNOWN_INPUT: &[u8] = b"This is a test";
pub const KNOWN_HASH: &str = "639183aae1bf4c9a35884cb46b09cad9175f04efd7684e7262a0ac1c2f0b4e3f";

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum JitFailure {
    NoExecutableMemory,
    VmNotCreated,
    WrongHash { got: String, again: Vec<String>, interpreter: Vec<String>, flags: u32 },
    CrashedLastBoot,
}

pub fn judge(hash: Option<String>) -> Result<(), JitFailure> {
    match hash {
        None => Err(JitFailure::VmNotCreated),
        Some(h) if h == KNOWN_HASH => Ok(()),
        Some(h) => Err(JitFailure::WrongHash { got: h, again: Vec::new(), interpreter: Vec::new(), flags: 0 }),
    }
}

pub fn with_repeats(f: JitFailure, again: Vec<String>, interpreter: Vec<String>, flags: u32) -> JitFailure {
    match f {
        JitFailure::WrongHash { got, .. } => JitFailure::WrongHash { got, again, interpreter, flags },
        other => other,
    }
}

pub fn repeats_note(got: &str, again: &[String]) -> &'static str {
    if again.is_empty() {
        ""
    } else if again.iter().all(|a| a == got) {
        "The wrong result is the same every time."
    } else {
        "The result changes from run to run."
    }
}

pub fn verdict(interpreter: &[String]) -> &'static str {
    if interpreter.is_empty() {
        ""
    } else if interpreter.iter().all(|h| h == KNOWN_HASH) {
        "The plain interpreter is right, so the generated code is at fault."
    } else {
        "The plain interpreter is wrong too, so the cause is the hardware or memory, not the generated code."
    }
}

pub fn failure_from_record(disabled: &str) -> Option<JitFailure> {
    if safe::has(disabled, safe::JIT) { Some(JitFailure::CrashedLastBoot) } else { None }
}

pub fn failure_text(f: &JitFailure) -> String {
    let (headline, what, advice) = match f {
        JitFailure::NoExecutableMemory => (
            "This machine is not supported, or code execution is blocked in the BIOS.",
            String::from("The firmware would not give this program memory it can run code from."),
            "The miner needs to run code it generates itself. In the BIOS, look for an execute-disable, No-Execute (NX) or secure memory setting and allow execution, then start again.",
        ),
        JitFailure::VmNotCreated => (
            "This machine is not supported, or code execution is blocked in the BIOS.",
            String::from("The mining engine could not be created."),
            "The miner needs to run code it generates itself. In the BIOS, look for an execute-disable, No-Execute (NX) or secure memory setting and allow execution, then start again.",
        ),
        JitFailure::WrongHash { got, again, interpreter, flags } => {
            let shown: String = got.chars().take(16).collect();
            let short = |v: &[String]| -> String { v.iter().map(|a| format!(" {}", a.chars().take(16).collect::<String>())).collect() };
            let more = short(again);
            let plain = short(interpreter);
            (
                "The mining engine gives wrong results on this machine.",
                format!(
                    "First result {shown}, expected {}.\nRepeat runs:{}\n{}\nInterpreter runs:{}\n{}\nengine flags {flags:#x}",
                    &KNOWN_HASH[..16],
                    if more.is_empty() { String::from(" none") } else { more },
                    repeats_note(got, again),
                    if plain.is_empty() { String::from(" none") } else { plain },
                    verdict(interpreter)
                ),
                "If the results change from run to run, check the memory settings and any overclock or undervolt in the BIOS, then start again.",
            )
        }
        JitFailure::CrashedLastBoot => (
            "This machine is not supported, or code execution is blocked in the BIOS.",
            String::from("The machine stopped while testing the mining engine on the last start, so the test was not repeated."),
            "The miner needs to run code it generates itself. In the BIOS, look for an execute-disable, No-Execute (NX) or secure memory setting and allow execution, then start again.",
        ),
    };
    format!("{headline}\n\n{what}\n\n{advice}\n\nPress any key to test again, or power off.")
}
