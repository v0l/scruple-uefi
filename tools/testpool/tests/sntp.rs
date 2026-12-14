#![allow(dead_code)]

#[path = "../../../crates/scruple-os/src/sntp.rs"]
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
