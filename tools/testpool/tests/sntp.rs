#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/sntp.rs"]
mod sntp;

use sntp::*;

fn reply(nonce: u64, unix_secs: u64, frac: u32) -> [u8; PACKET_LEN] {
    let mut p = [0u8; PACKET_LEN];
    p[0] = 0x24;
    p[1] = 2;
    p[24..32].copy_from_slice(&nonce.to_be_bytes());
    let ntp = (unix_secs + 2_208_988_800) as u32;
    p[40..44].copy_from_slice(&ntp.to_be_bytes());
    p[44..48].copy_from_slice(&frac.to_be_bytes());
    p
}

#[test]
fn dhcp_option_42_lists_every_usable_server_once() {
    let opts: Vec<(u8, &[u8])> = vec![
        (6, &[10, 0, 0, 1]),
        (42, &[10, 0, 0, 5, 10, 0, 0, 6, 10, 0, 0, 5]),
        (42, &[192, 168, 1, 1, 0, 0, 0, 0, 255, 255, 255, 255, 224, 0, 0, 1]),
    ];
    assert_eq!(
        dhcp_ntp_servers(opts.into_iter()),
        vec![[10, 0, 0, 5], [10, 0, 0, 6], [192, 168, 1, 1]]
    );
}

#[test]
fn dhcp_option_42_with_a_ragged_tail_keeps_the_whole_addresses() {
    let opts: Vec<(u8, &[u8])> = vec![(42, &[10, 0, 0, 5, 1, 2])];
    assert_eq!(dhcp_ntp_servers(opts.into_iter()), vec![[10, 0, 0, 5]]);
    assert!(dhcp_ntp_servers(std::iter::empty()).is_empty());
    let none: Vec<(u8, &[u8])> = vec![(42, &[])];
    assert!(dhcp_ntp_servers(none.into_iter()).is_empty());
}

#[test]
fn auto_tries_dhcp_first_then_ubuntu_then_google() {
    let c = candidates(&NtpSetting::Auto, &[[10, 0, 0, 5]]);
    let labels: Vec<&str> = c.iter().map(|x| x.label).collect();
    assert_eq!(labels, vec!["dhcp", "fallback", "fallback"]);
    assert_eq!(c[0].target, Target::Ip([10, 0, 0, 5]));
    assert_eq!(c[1].target, Target::Host("ntp.ubuntu.com".into()));
    assert_eq!(c[2].target, Target::Host("time.google.com".into()));
    assert!(c.iter().all(|x| x.port == 123));
}

#[test]
fn auto_without_dhcp_servers_uses_only_the_fallbacks() {
    let c = candidates(&NtpSetting::Auto, &[]);
    assert_eq!(c.len(), 2);
    assert!(c.iter().all(|x| x.label == "fallback"));
}

#[test]
fn a_configured_server_replaces_the_whole_chain() {
    let c = candidates(&NtpSetting::Host { host: "10.0.2.2".into(), port: 99 }, &[[1, 2, 3, 4]]);
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].target.clone(), c[0].port), (Target::Ip([10, 0, 2, 2]), 99));
    let c = candidates(&NtpSetting::Host { host: "time.example.org".into(), port: 123 }, &[]);
    assert_eq!(c[0].target, Target::Host("time.example.org".into()));
    assert!(candidates(&NtpSetting::Off, &[[1, 2, 3, 4]]).is_empty());
}

#[test]
fn ipv4_parser_is_strict() {
    assert_eq!(parse_ipv4("10.0.2.2"), Some([10, 0, 2, 2]));
    for bad in ["10.0.2", "10.0.2.2.2", "10.0.2.256", "a.b.c.d", "", "10..2.2", "1000.0.0.1", "ntp.ubuntu.com"] {
        assert_eq!(parse_ipv4(bad), None, "{bad}");
    }
}

#[test]
fn request_is_a_v4_client_packet_carrying_the_nonce() {
    let p = build_request(0x0102_0304_0506_0708);
    assert_eq!(p.len(), 48);
    assert_eq!(p[0], 0x23);
    assert_eq!(&p[40..48], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(p[1..40].iter().all(|b| *b == 0));
}

#[test]
fn valid_reply_gives_unix_milliseconds() {
    let r = reply(77, 1_800_000_000, 1 << 31);
    assert_eq!(parse_response(&r, 77), Ok(1_800_000_000_500));
}

#[test]
fn reply_with_the_wrong_originate_is_dropped() {
    let r = reply(77, 1_800_000_000, 0);
    assert_eq!(parse_response(&r, 78), Err(Reject::WrongOriginate));
}

#[test]
fn short_and_garbage_replies_are_rejected() {
    assert_eq!(parse_response(&[0u8; 10], 1), Err(Reject::TooShort));
    let mut r = reply(1, 1_800_000_000, 0);
    r[0] = 0x23;
    assert_eq!(parse_response(&r, 1), Err(Reject::NotServerMode));
    let mut r = reply(1, 1_800_000_000, 0);
    r[0] |= 0xC0;
    assert_eq!(parse_response(&r, 1), Err(Reject::Unsynchronised));
    let mut r = reply(1, 1_800_000_000, 0);
    r[1] = 0;
    assert_eq!(parse_response(&r, 1), Err(Reject::BadStratum));
    r[1] = 16;
    assert_eq!(parse_response(&r, 1), Err(Reject::BadStratum));
    let mut r = reply(1, 1_800_000_000, 0);
    r[40..48].fill(0);
    assert_eq!(parse_response(&r, 1), Err(Reject::NoTransmitTime));
}

#[test]
fn implausible_dates_are_rejected() {
    assert_eq!(parse_response(&reply(1, 1_000_000_000, 0), 1), Err(Reject::ImplausibleTime));
    assert_eq!(parse_response(&reply(1, 100, 0), 1), Err(Reject::ImplausibleTime));
}

#[test]
fn era_rollover_after_2036_is_handled() {
    let unix = 2_100_000_000u64;
    let ntp_secs = unix + 2_208_988_800;
    assert!(ntp_secs > u32::MAX as u64);
    let mut p = reply(5, 0, 0);
    p[0] = 0x24;
    p[40..44].copy_from_slice(&((ntp_secs & 0xFFFF_FFFF) as u32).to_be_bytes());
    assert_eq!(parse_response(&p, 5), Ok(unix * 1000));
}

#[test]
fn offset_adds_half_the_round_trip() {
    assert_eq!(offset_ms(10_000, 200, 9_000), 1_100);
    assert_eq!(offset_ms(10_000, 0, 10_000), 0);
    assert_eq!(offset_ms(9_000, 0, 10_000), -1_000);
}

#[test]
fn applying_an_offset_moves_the_clock_and_never_underflows() {
    assert_eq!(apply_offset(1_000, 86_400_000), 87_400);
    assert_eq!(apply_offset(1_000, -500_000), 500);
    assert_eq!(apply_offset(10, -50_000_000), 0);
}
