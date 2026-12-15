use alloc::format;
use alloc::string::String;

pub fn next_from_current(current: &[u8]) -> Option<[u8; 2]> {
    if current.len() == 2 { Some([current[0], current[1]]) } else { None }
}

pub fn option_name(entry: &[u8]) -> Option<String> {
    let [lo, hi] = next_from_current(entry)?;
    Some(format!("Boot{:04X}", u16::from_le_bytes([lo, hi])))
}

pub fn summary(entry: Option<[u8; 2]>, set: bool) -> String {
    match (entry.and_then(|e| option_name(&e)), set) {
        (Some(name), true) => format!("boot: reset will return to {name}"),
        (Some(name), false) => format!("boot: could not set BootNext for {name}, a reset follows the firmware boot order"),
        (None, _) => String::from("boot: firmware gave no BootCurrent, a reset follows the firmware boot order"),
    }
}
