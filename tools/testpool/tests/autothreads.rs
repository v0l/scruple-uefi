#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/autothreads.rs"]
mod autothreads;

use autothreads::*;

fn topo(logical: usize, per_core: usize, l3_mb: u64) -> Topology {
    Topology { logical, threads_per_core: per_core, l3_bytes: l3_mb * 1024 * 1024 }
}

#[test]
fn a_cpu_whose_cache_holds_every_scratchpad_tries_all_threads_first_and_the_core_count_second() {
    assert_eq!(candidates(&topo(12, 2, 32)), vec![12, 6]);
}

#[test]
fn a_cpu_with_too_little_cache_adds_the_cache_sized_count() {
    assert_eq!(candidates(&topo(16, 2, 16)), vec![16, 8]);
    assert_eq!(candidates(&topo(16, 2, 12)), vec![16, 8, 6]);
    assert_eq!(candidates(&topo(24, 2, 30)), vec![24, 15, 12]);
}

#[test]
fn candidates_are_unique_descending_and_never_zero_or_above_the_logical_count() {
    for logical in 1..=64usize {
        for per_core in 1..=4usize {
            for l3 in [0u64, 1, 2, 7, 16, 30, 64, 256] {
                let c = candidates(&topo(logical, per_core, l3));
                assert!(!c.is_empty());
                assert_eq!(c[0], logical, "{logical} {per_core} {l3}");
                for w in c.windows(2) {
                    assert!(w[0] > w[1], "{c:?}");
                }
                assert!(c.iter().all(|n| *n >= 1 && *n <= logical), "{c:?}");
            }
        }
    }
}

#[test]
fn a_cpu_without_hyperthreads_or_with_one_core_has_nothing_to_compare_when_the_cache_is_large() {
    assert_eq!(candidates(&topo(8, 1, 64)), vec![8]);
    assert_eq!(candidates(&topo(1, 1, 0)), vec![1]);
    assert!(Tuner::new(candidates(&topo(8, 1, 64))).is_none());
}

#[test]
fn an_unknown_cache_size_still_compares_threads_against_cores() {
    assert_eq!(candidates(&topo(12, 2, 0)), vec![12, 6]);
}

fn run(t: &mut Tuner, rates: &[(usize, u64)]) -> (Verdict, Vec<usize>) {
    let mut now = 0u64;
    let mut hashes = 0u64;
    let mut current = 0usize;
    let mut used = Vec::new();
    for _ in 0..10_000 {
        match t.step(now, hashes, true) {
            Move::Use(n) => {
                current = n;
                used.push(n);
            }
            Move::Finished(v) => return (v, used),
            Move::Wait => {}
        }
        let rate = rates.iter().find(|(n, _)| *n == current).map(|r| r.1).unwrap_or(0);
        now += 100;
        hashes += rate / 10;
    }
    panic!("the tuner never finished");
}

#[test]
fn the_tuner_tries_each_candidate_in_turn_and_picks_the_fastest() {
    let mut t = Tuner::new(vec![16, 8]).unwrap();
    let (v, used) = run(&mut t, &[(16, 2230), (8, 3250)]);
    assert_eq!(used, vec![16, 8]);
    assert_eq!(v.best, 8);
    assert_eq!(v.trials.len(), 2);
    assert!(v.trials[0].hps >= 2200 && v.trials[0].hps <= 2260, "{:?}", v.trials);
}

#[test]
fn the_most_threads_win_when_they_really_are_faster() {
    let mut t = Tuner::new(vec![12, 6]).unwrap();
    let (v, _) = run(&mut t, &[(12, 6000), (6, 3500)]);
    assert_eq!(v.best, 12);
}

#[test]
fn a_tie_within_two_percent_prefers_fewer_threads_because_they_run_cooler() {
    let mut t = Tuner::new(vec![16, 8]).unwrap();
    let (v, _) = run(&mut t, &[(16, 3000), (8, 2950)]);
    assert_eq!(v.best, 8);
    let mut t = Tuner::new(vec![16, 8]).unwrap();
    let (v, _) = run(&mut t, &[(16, 3000), (8, 2900)]);
    assert_eq!(v.best, 16);
}

#[test]
fn nothing_is_measured_while_not_mining_and_the_timer_starts_over_when_mining_resumes() {
    let mut t = Tuner::new(vec![16, 8]).unwrap();
    for i in 0..50 {
        assert_eq!(t.step(i * 1000, 0, false), Move::Wait);
    }
    assert_eq!(t.step(60_000, 0, true), Move::Use(16));
    assert_eq!(t.step(61_000, 100, true), Move::Wait);
    assert_eq!(t.step(62_000, 200, false), Move::Wait);
    assert_eq!(t.step(63_000, 200, true), Move::Use(16));
}

#[test]
fn a_run_that_hashes_nothing_falls_back_to_the_first_candidate() {
    let mut t = Tuner::new(vec![16, 8]).unwrap();
    let (v, _) = run(&mut t, &[]);
    assert_eq!(v.best, 16);
}

#[test]
fn the_warm_up_is_not_counted_in_the_rate() {
    let mut t = Tuner::new(vec![4, 2]).unwrap();
    let mut hashes = 0u64;
    let mut now = 0u64;
    assert_eq!(t.step(now, hashes, true), Move::Use(4));
    hashes = 1_000_000;
    now += WARMUP_MS;
    assert_eq!(t.step(now, hashes, true), Move::Wait);
    now += WINDOW_MS;
    hashes += 5_000;
    let m = t.step(now, hashes, true);
    assert_eq!(m, Move::Use(2));
}

#[test]
fn the_summary_lists_every_trial_and_the_choice() {
    let v = Verdict { best: 8, trials: vec![Trial { threads: 16, hps: 2230 }, Trial { threads: 8, hps: 3250 }] };
    assert_eq!(summary(&v), "16 threads 2230 H/s, 8 threads 3250 H/s, using 8");
}

#[test]
fn a_cache_leaf_decodes_to_its_size_level_and_sharing() {
    let eax = 3 | (3 << 5) | (15 << 14);
    let ebx = 63 | (15 << 22);
    let l3 = decode_cache(eax, ebx, 16383).unwrap();
    assert_eq!(l3.level, 3);
    assert_eq!(l3.kind, 3);
    assert_eq!(l3.sharing, 16);
    assert_eq!(l3.bytes, 16 * 1024 * 1024);
    assert!(decode_cache(0, 0, 0).is_none());
}

#[test]
fn the_total_l3_counts_one_cache_per_group_of_threads_that_share_it_and_ignores_other_levels() {
    let l2 = CacheLevel { kind: 3, level: 2, sharing: 2, bytes: 256 * 1024 };
    let l3 = CacheLevel { kind: 3, level: 3, sharing: 16, bytes: 16 * 1024 * 1024 };
    assert_eq!(l3_total_bytes(&[l2, l3], 16), 16 * 1024 * 1024);
    assert_eq!(l3_total_bytes(&[l2, l3], 32), 32 * 1024 * 1024);
    assert_eq!(l3_total_bytes(&[l2], 16), 0);
    assert_eq!(l3_total_bytes(&[], 16), 0);
}

#[test]
fn a_zen_ccx_that_shares_its_l3_between_six_threads_counts_each_group() {
    let l3 = CacheLevel { kind: 3, level: 3, sharing: 6, bytes: 16 * 1024 * 1024 };
    assert_eq!(l3_total_bytes(&[l3], 12), 32 * 1024 * 1024);
}

#[test]
fn smt_width_comes_from_the_thread_level_of_the_topology_leaf() {
    assert_eq!(threads_per_core(2, 0x0100), 2);
    assert_eq!(threads_per_core(1, 0x0100), 1);
    assert_eq!(threads_per_core(8, 0x0201), 1);
    assert_eq!(threads_per_core(0, 0x0100), 1);
}
