#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/jit.rs"]
mod jit;

#[path = "../../../crates/scruple-uefi/src/safe.rs"]
mod safe;

use jit::*;

#[test]
fn every_failure_names_the_bios_execution_setting_or_an_unsupported_machine() {
    for f in [JitFailure::NoExecutableMemory, JitFailure::VmNotCreated, JitFailure::WrongHash { got: String::from("00aa"), again: vec![], interpreter: vec![], flags: 0x2a }, JitFailure::CrashedLastBoot] {
        let t = failure_text(&f);
        assert!(t.contains("not supported") || t.contains("BIOS") || t.contains("wrong results"), "{t}");
        assert!(t.contains("Press any key"), "{t}");
        assert!(t.lines().count() <= 14, "{t}");
    }
}

#[test]
fn the_interpreter_runs_say_whether_the_generated_code_or_the_hardware_is_at_fault() {
    let wrong = |i: Vec<String>| failure_text(&JitFailure::WrongHash { got: String::from("aaaa"), again: vec![], interpreter: i, flags: 0x2a });
    let right = wrong(vec![KNOWN_HASH.to_string(), KNOWN_HASH.to_string()]);
    assert!(right.contains("generated code is at fault"), "{right}");
    let bad = wrong(vec![String::from("bbbb"), KNOWN_HASH.to_string()]);
    assert!(bad.contains("hardware or memory"), "{bad}");
    let none = wrong(vec![]);
    assert!(!none.contains("at fault") && !none.contains("hardware or memory"), "{none}");
}

#[test]
fn only_the_wrong_hash_text_talks_about_memory_and_the_others_about_the_bios_setting() {
    let wh = failure_text(&JitFailure::WrongHash { got: String::from("aaaa"), again: vec![], interpreter: vec![], flags: 0x2a });
    assert!(wh.contains("overclock"), "{wh}");
    assert!(!wh.contains("No-Execute"), "{wh}");
    for f in [JitFailure::NoExecutableMemory, JitFailure::VmNotCreated, JitFailure::CrashedLastBoot] {
        let t = failure_text(&f);
        assert!(t.contains("No-Execute"), "{t}");
        assert!(!t.contains("overclock"), "{t}");
    }
}

#[test]
fn the_text_for_a_crash_in_the_last_boot_says_so_and_points_at_the_execute_setting() {
    let t = failure_text(&JitFailure::CrashedLastBoot);
    assert!(t.contains("stopped while testing") || t.contains("crashed"), "{t}");
    assert!(t.contains("No-Execute") || t.contains("NX") || t.contains("execute"), "{t}");
}

#[test]
fn a_wrong_hash_shows_the_first_bytes_so_the_report_can_be_compared() {
    let t = failure_text(&JitFailure::WrongHash { got: String::from("deadbeef0102030405"), again: vec![], interpreter: vec![], flags: 0x2a });
    assert!(t.contains("deadbeef01020304"), "{t}");
    assert!(!t.contains("0405"), "{t}");
    assert!(t.contains("639183aae1bf4c9a"), "{t}");
    assert!(t.contains("0x2a"), "{t}");
}

#[test]
fn repeat_runs_say_whether_the_wrong_result_is_stable_or_changing() {
    let same = failure_text(&JitFailure::WrongHash { got: String::from("aaaa"), again: vec![String::from("aaaa"), String::from("aaaa")], interpreter: vec![], flags: 0x2a });
    assert!(same.contains("same every time"), "{same}");
    let varies = failure_text(&JitFailure::WrongHash { got: String::from("aaaa"), again: vec![String::from("bbbb"), String::from("aaaa")], interpreter: vec![], flags: 0x2a });
    assert!(varies.contains("changes from run to run"), "{varies}");
    assert!(varies.contains("bbbb"), "{varies}");
    let none = failure_text(&JitFailure::WrongHash { got: String::from("aaaa"), again: vec![], interpreter: vec![], flags: 0x2a });
    assert!(!none.contains("every time") && !none.contains("changes"), "{none}");
}

#[test]
fn forgetting_one_feature_keeps_the_others_and_an_empty_result_is_empty() {
    assert_eq!(safe::without("fan,jit,thermal", safe::JIT), "fan,thermal");
    assert_eq!(safe::without("jit", safe::JIT), "");
    assert_eq!(safe::without("fan", safe::JIT), "fan");
    assert_eq!(safe::without("", safe::JIT), "");
    assert_eq!(safe::without("jit,jit", safe::JIT), "");
}

#[test]
fn a_crash_in_the_jit_step_is_remembered_and_forgotten_with_the_other_marks() {
    assert_eq!(safe::merge("", Some(&format!("running:{}", safe::STEP_JIT))), "jit");
    assert_eq!(safe::merge("fan", Some(&format!("running:{}", safe::STEP_JIT))), "fan,jit");
    assert!(safe::has("fan,jit", safe::JIT));
    assert!(!safe::has("fan", safe::JIT));
}

#[test]
fn a_remembered_jit_crash_becomes_the_crashed_failure_and_nothing_else_does() {
    assert_eq!(failure_from_record("jit"), Some(JitFailure::CrashedLastBoot));
    assert_eq!(failure_from_record("fan,jit"), Some(JitFailure::CrashedLastBoot));
    assert_eq!(failure_from_record("fan,thermal"), None);
    assert_eq!(failure_from_record(""), None);
}

#[test]
fn the_check_passes_only_when_the_hash_matches_the_known_vector() {
    assert_eq!(judge(Some(String::from(KNOWN_HASH))), Ok(()));
    assert_eq!(judge(Some(String::from("0000"))), Err(JitFailure::WrongHash { got: String::from("0000"), again: vec![], interpreter: vec![], flags: 0 }));
    assert_eq!(judge(None), Err(JitFailure::VmNotCreated));
}
