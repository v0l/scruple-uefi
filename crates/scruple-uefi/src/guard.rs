use core::panic::PanicInfo;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use core::time::Duration;

use alloc::string::String;
use uefi::runtime::{self, ResetType, VariableAttributes, VariableVendor};
use uefi::{boot, cstr16, guid, Status};

const VENDOR: VariableVendor = VariableVendor(guid!("5c0f0000-6d69-6e65-7273-637275706c65"));
const WATCHDOG_CODE: u64 = 0x5C0F_0001;
const PANIC_READ_SECS: u64 = 120;

static WATCHDOG_SECS: AtomicU64 = AtomicU64::new(0);

fn attrs() -> VariableAttributes {
    VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS | VariableAttributes::RUNTIME_ACCESS
}

fn write_state(value: &str) {
    let _ = runtime::set_variable(cstr16!("ScrupleState"), &VENDOR, attrs(), value.as_bytes());
}

fn read_state() -> Option<String> {
    let (data, _) = runtime::get_variable_boxed(cstr16!("ScrupleState"), &VENDOR).ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}

pub fn start(watchdog_secs: u64) -> Option<String> {
    WATCHDOG_SECS.store(watchdog_secs, Ordering::Relaxed);
    let previous = read_state();
    match previous.as_deref() {
        None => crate::say!("guard: first boot, no earlier run recorded"),
        Some("clean") => crate::say!("guard: previous run exited cleanly"),
        Some("running") => crate::say!("guard: previous run did not finish cleanly (watchdog reset or power loss)"),
        Some(s) if s.starts_with("running:") => crate::say!("guard: previous run died during: {}", &s[8..]),
        Some(s) if s.starts_with("panic") => crate::say!("guard: previous run ended in a panic: {}", &s[5..].trim_start_matches(':')),
        Some(other) => crate::say!("guard: previous run state {other}"),
    }
    write_state("running");
    feed();
    if watchdog_secs > 0 {
        crate::say!("guard: watchdog armed for {watchdog_secs} s");
    }
    previous
}

static CRASH_AT: AtomicPtr<String> = AtomicPtr::new(core::ptr::null_mut());

pub fn set_crash_at(step: &str) {
    CRASH_AT.store(alloc::boxed::Box::into_raw(alloc::boxed::Box::new(String::from(step))), Ordering::Release);
}

pub fn breadcrumb(step: &str) {
    crate::bootlog::line(&alloc::format!("step: {step}"));
    let p = CRASH_AT.load(Ordering::Acquire);
    if !p.is_null() && unsafe { &*p } == step {
        crate::say!("crash test: hanging at '{step}', the watchdog should reset");
        loop {
            core::hint::spin_loop();
        }
    }
}

pub fn feed() {
    let secs = WATCHDOG_SECS.load(Ordering::Relaxed);
    let _ = boot::set_watchdog_timer(secs as usize, WATCHDOG_CODE, None);
}

pub fn step_done() {
    write_state("running");
}

pub fn risky<R>(step: &str, f: impl FnOnce() -> R) -> R {
    write_state(&alloc::format!("running:{step}"));
    breadcrumb(step);
    let out = f();
    step_done();
    out
}

pub fn clear_disabled() {
    let _ = runtime::delete_variable(cstr16!("ScrupleDisabled"), &VENDOR);
}

pub fn forget(feature: &str) {
    let left = crate::safe::without(&disabled_features(), feature);
    if left.is_empty() {
        clear_disabled();
    } else {
        let _ = runtime::set_variable(cstr16!("ScrupleDisabled"), &VENDOR, attrs(), left.as_bytes());
    }
}

pub fn disabled_features() -> String {
    match runtime::get_variable_boxed(cstr16!("ScrupleDisabled"), &VENDOR) {
        Ok((data, _)) => String::from_utf8_lossy(&data).into_owned(),
        Err(_) => String::new(),
    }
}

pub fn remember_crash(previous_state: Option<&str>) -> String {
    let before = disabled_features();
    let merged = crate::safe::merge(&before, previous_state);
    if merged != before {
        let _ = runtime::set_variable(cstr16!("ScrupleDisabled"), &VENDOR, attrs(), merged.as_bytes());
    }
    merged
}

pub fn reset_to_this_entry() {
    let current = runtime::get_variable_boxed(cstr16!("BootCurrent"), &runtime::VariableVendor::GLOBAL_VARIABLE).ok();
    let entry = current.and_then(|(data, _)| crate::bootnext::next_from_current(&data));
    let set = entry
        .map(|e| runtime::set_variable(cstr16!("BootNext"), &runtime::VariableVendor::GLOBAL_VARIABLE, attrs(), &e).is_ok())
        .unwrap_or(false);
    crate::say!("{}", crate::bootnext::summary(entry, set));
    runtime::reset(ResetType::COLD, Status::SUCCESS, None);
}

pub fn mark_clean_exit() {
    write_state("clean");
}

pub fn crash_test_already_fired() -> bool {
    runtime::get_variable_boxed(cstr16!("ScrupleCrashTest"), &VENDOR).is_ok()
}

pub fn mark_crash_test_fired() {
    let _ = runtime::set_variable(cstr16!("ScrupleCrashTest"), &VENDOR, attrs(), b"1");
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    crate::bootlog::line(&alloc::format!("PANIC {info}"));
    crate::dash_run::show_failure(&alloc::format!("panic: {info}"));
    let mut summary = String::from("panic:");
    if let Some(loc) = info.location() {
        summary.push_str(loc.file());
        summary.push(':');
        summary.push_str(&alloc::format!("{}", loc.line()));
    }
    write_state(&summary);
    crate::say!("rebooting in {PANIC_READ_SECS} seconds");
    boot::stall(Duration::from_secs(PANIC_READ_SECS));
    reset_to_this_entry();
    loop {
        unsafe { core::arch::asm!("hlt", options(nomem, nostack)) };
    }
}
