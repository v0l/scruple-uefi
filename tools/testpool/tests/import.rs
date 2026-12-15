#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/conf.rs"]
mod conf;

#[path = "../../../crates/scruple-uefi/src/logvol.rs"]
mod logvol;

#[path = "../../../crates/scruple-uefi/src/sntp.rs"]
mod sntp;

#[path = "../../../crates/scruple-uefi/src/import.rs"]
mod import;

use import::*;

fn candidate(label: &str, text: &str) -> Candidate {
    Candidate { label: label.into(), text: text.into() }
}

const GOOD: &str = "pool=wss://scruple.eu\npath=/ws\naddress=xsl1abc\nworker=rig\n";

#[test]
fn the_first_usable_file_wins_and_names_its_drive() {
    let scan = pick(&[candidate("the boot volume", GOOD), candidate("drive 1", "address=xsl1other\n")]);
    let found = scan.found.unwrap();
    assert_eq!(found.label, "the boot volume");
    assert_eq!(found.config.address, "xsl1abc");
    assert!(scan.problems.is_empty());
}

#[test]
fn a_broken_file_on_the_boot_volume_does_not_hide_a_good_one_on_a_usb_stick() {
    let scan = pick(&[candidate("the boot volume", "address=\n"), candidate("drive 1", GOOD)]);
    assert_eq!(scan.found.unwrap().label, "drive 1");
    assert_eq!(scan.problems.len(), 1);
    assert!(scan.problems[0].starts_with("the boot volume:"));
}

#[test]
fn no_files_at_all_says_where_to_put_one() {
    let scan = pick(&[]);
    assert!(scan.found.is_none());
    let text = failure_text(&scan.problems);
    assert!(text.contains("no scruple.conf found") && text.contains("FAT32"));
}

#[test]
fn files_that_all_fail_say_why_for_each_drive() {
    let scan = pick(&[candidate("drive 1", "bogus=1\naddress=x\n"), candidate("drive 2", "address=\n")]);
    assert!(scan.found.is_none());
    let text = failure_text(&scan.problems);
    assert!(text.contains("drive 1: line 1: unknown key bogus"), "{text}");
    assert!(text.contains("drive 2:"), "{text}");
}

#[test]
fn an_imported_config_keeps_every_field_the_file_set() {
    let text = "pool=wss://scruple.eu:8443\npath=/ws\naddress=xsl1abc\nworker=rig\nthreads=3\nfull_mem=true\njit=false\nntp=off\n";
    let found = pick(&[candidate("drive 1", text)]).found.unwrap().config;
    assert_eq!((found.pool_host.as_str(), found.pool_port, found.tls), ("scruple.eu", 8443, true));
    assert_eq!((found.threads, found.full_mem, found.jit), (3, true, false));
    assert_eq!(found.worker, "rig");
}

#[test]
fn the_size_limit_is_a_sane_bound_for_a_config_file() {
    assert!(MAX_CONF_BYTES >= 4 * 1024 && MAX_CONF_BYTES <= 1024 * 1024);
}
