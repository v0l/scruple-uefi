#![allow(dead_code)]

#[path = "../../../crates/scruple-uefi/src/retry.rs"]
mod retry;

#[test]
fn backoff_doubles_up_to_the_cap() {
    let mut b = retry::Backoff::new(1_000, 60_000);
    let delays: Vec<u64> = (0..9).map(|_| b.next_delay_ms(0)).collect();
    assert_eq!(delays, vec![1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 60_000, 60_000, 60_000]);
}

#[test]
fn backoff_resets() {
    let mut b = retry::Backoff::new(1_000, 60_000);
    b.next_delay_ms(0);
    b.next_delay_ms(0);
    assert_eq!(b.attempts(), 2);
    b.reset();
    assert_eq!(b.attempts(), 0);
    assert_eq!(b.next_delay_ms(0), 1_000);
}

#[test]
fn backoff_jitter_stays_within_a_quarter() {
    for entropy in [0u64, 1, 999, u64::MAX, 123_456_789] {
        let mut b = retry::Backoff::new(1_000, 60_000);
        let d = b.next_delay_ms(entropy);
        assert!((1_000..=1_250).contains(&d), "{d}");
    }
}

#[test]
fn backoff_never_overflows() {
    let mut b = retry::Backoff::new(u64::MAX / 2, u64::MAX);
    for _ in 0..100 {
        b.next_delay_ms(u64::MAX);
    }
}
