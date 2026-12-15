use alloc::string::String;

pub const STEP_SETUP: &str = "opening the setup screen";
pub const STEP_DISPLAY: &str = "opening the display";
pub const STEP_FRAME: &str = "drawing the first dashboard frame";
pub const STEP_SENSOR: &str = "reading the thermal sensor";
pub const STEP_FAN: &str = "reading the fan";
pub const STEP_CORES: &str = "starting the other cores";
pub const STEP_NET: &str = "opening the network card";
pub const STEP_CLOCK: &str = "timing the processor";

pub const BLT: &str = "blt";
pub const SETUP: &str = "setup";
pub const DASHBOARD: &str = "dashboard";
pub const THERMAL: &str = "thermal";
pub const FAN: &str = "fan";
pub const CORES: &str = "cores";

pub fn crashed_step(previous_state: Option<&str>) -> Option<&str> {
    previous_state.and_then(|s| s.strip_prefix("running:"))
}

pub fn has(list: &str, feature: &str) -> bool {
    list.split(',').any(|f| f == feature)
}

fn add(list: &str, feature: &str) -> String {
    if has(list, feature) {
        return String::from(list);
    }
    let mut out = String::from(list);
    if !out.is_empty() {
        out.push(',');
    }
    out.push_str(feature);
    out
}

fn graphics_escalation(list: &str, then_disable: &str) -> String {
    if has(list, BLT) {
        add(list, then_disable)
    } else {
        add(list, BLT)
    }
}

pub fn merge(existing: &str, previous_state: Option<&str>) -> String {
    match crashed_step(previous_state) {
        Some(STEP_SETUP) => graphics_escalation(existing, SETUP),
        Some(STEP_DISPLAY) | Some(STEP_FRAME) => graphics_escalation(existing, DASHBOARD),
        Some(STEP_SENSOR) => add(existing, THERMAL),
        Some(STEP_FAN) => add(existing, FAN),
        Some(STEP_CORES) => add(existing, CORES),
        _ => String::from(existing),
    }
}
