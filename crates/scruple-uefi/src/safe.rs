use alloc::string::String;

pub const STEP_SETUP: &str = "opening the setup screen";
pub const STEP_DISPLAY: &str = "opening the display";
pub const STEP_FRAME: &str = "drawing the first dashboard frame";
pub const STEP_SENSOR: &str = "reading the thermal sensor";
pub const STEP_FAN: &str = "reading the fan";
pub const STEP_CORES: &str = "starting the other cores";
pub const STEP_NET: &str = "opening the network card";
pub const STEP_CLOCK: &str = "timing the processor";
pub const STEP_SUPERIO: &str = "probing the Super I/O chip";
pub const STEP_JIT: &str = "testing the mining engine";
pub const STEP_METER: &str = "reading the processor clock";
pub const STEP_TURBO: &str = "asking for the turbo clock";
pub const STEP_TOPOLOGY: &str = "reading the cache layout";

pub const BLT: &str = "blt";
pub const SETUP: &str = "setup";
pub const DASHBOARD: &str = "dashboard";
pub const THERMAL: &str = "thermal";
pub const FAN: &str = "fan";
pub const CORES: &str = "cores";
pub const SUPERIO: &str = "superio";
pub const JIT: &str = "jit";
pub const METER: &str = "clockmeter";
pub const TURBO: &str = "turbo";
pub const AUTOTHREADS: &str = "autothreads";

const PCI_STEP_PREFIX: &str = "connecting pci ";
const PCI_SKIP_PREFIX: &str = "skip-pci-";

pub fn pci_id(vendor: u16, device: u16) -> String {
    alloc::format!("{vendor:04x}:{device:04x}")
}

pub fn pci_step(id: &str) -> String {
    alloc::format!("{PCI_STEP_PREFIX}{id}")
}

pub fn pci_skip_feature(id: &str) -> String {
    alloc::format!("{PCI_SKIP_PREFIX}{id}")
}

pub fn crashed_step(previous_state: Option<&str>) -> Option<&str> {
    previous_state.and_then(|s| s.strip_prefix("running:"))
}

pub fn has(list: &str, feature: &str) -> bool {
    list.split(',').any(|f| f == feature)
}

pub fn without(list: &str, feature: &str) -> String {
    let mut out = String::new();
    for f in list.split(',').filter(|f| !f.is_empty() && *f != feature) {
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(f);
    }
    out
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
        Some(STEP_SUPERIO) => add(existing, SUPERIO),
        Some(STEP_JIT) => add(existing, JIT),
        Some(STEP_METER) => add(existing, METER),
        Some(STEP_TURBO) => add(existing, TURBO),
        Some(STEP_TOPOLOGY) => add(existing, AUTOTHREADS),
        Some(s) if s.starts_with(PCI_STEP_PREFIX) => add(existing, &pci_skip_feature(&s[PCI_STEP_PREFIX.len()..])),
        _ => String::from(existing),
    }
}
