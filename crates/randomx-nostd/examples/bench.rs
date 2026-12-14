use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use randomx_nostd::config::{DATASET_ITEMS, DATASET_SIZE};
use randomx_nostd::{Cache, DatasetRef, Vm};

const SEED: [u8; 32] = [0x42; 32];

fn header(nonce: u64) -> [u8; 85] {
    let mut h = [0xabu8; 85];
    h[77..85].copy_from_slice(&nonce.to_le_bytes());
    h
}

fn run_threads(threads: usize, secs: u64, work: impl Fn(usize, &AtomicBool, &AtomicU64) + Sync) -> f64 {
    let stop = AtomicBool::new(false);
    let count = AtomicU64::new(0);
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for i in 0..threads {
            let (stop, count, work) = (&stop, &count, &work);
            s.spawn(move || work(i, stop, count));
        }
        std::thread::sleep(Duration::from_secs(secs));
        stop.store(true, Ordering::SeqCst);
    });
    count.load(Ordering::SeqCst) as f64 / t0.elapsed().as_secs_f64()
}

fn nostd_full(threads: usize, secs: u64) {
    let t = Instant::now();
    let cache = Cache::new(&SEED);
    println!("nostd: cache {:.1}s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let mut mem = vec![0u64; (DATASET_SIZE / 8) as usize];
    let per = (DATASET_ITEMS as usize).div_ceil(threads);
    std::thread::scope(|s| {
        for (ci, chunk) in mem.chunks_mut(per * 8).enumerate() {
            let cache = &cache;
            s.spawn(move || {
                for (k, line) in chunk.chunks_mut(8).enumerate() {
                    line.copy_from_slice(&cache.dataset_item((ci * per + k) as u64));
                }
            });
        }
    });
    println!("nostd: dataset {:.1}s on {threads} threads", t.elapsed().as_secs_f64());
    let mem = Arc::new(mem);
    let hps = run_threads(threads, secs, |i, stop, count| {
        let mut vm = Vm::new(DatasetRef::Full(&mem));
        let mut n = i as u64;
        while !stop.load(Ordering::Relaxed) {
            std::hint::black_box(vm.hash(&header(n)));
            n += threads as u64;
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    println!("nostd full:   {hps:8.1} H/s on {threads} threads");
}

fn nostd_light(threads: usize, secs: u64) {
    let cache = Cache::new(&SEED);
    let hps = run_threads(threads, secs, |i, stop, count| {
        let mut vm = Vm::new(DatasetRef::Light(&cache));
        let mut n = i as u64;
        while !stop.load(Ordering::Relaxed) {
            std::hint::black_box(vm.hash(&header(n)));
            n += threads as u64;
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    println!("nostd light:  {hps:8.1} H/s on {threads} threads");
}

struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

#[cfg(feature = "native")]
fn native_full(threads: usize, secs: u64) {
    use randomx_rs::{RandomXCache, RandomXDataset, RandomXFlag, RandomXVM};
    let flags = RandomXFlag::get_recommended_flags();
    println!("native: flags {flags:?}");
    let t = Instant::now();
    let cache = RandomXCache::new(flags, &SEED).unwrap();
    let dataset = RandomXDataset::new(flags, cache, 0).unwrap();
    println!("native: cache+dataset {:.1}s (single threaded init)", t.elapsed().as_secs_f64());
    let dataset = Shared(dataset);
    let hps = run_threads(threads, secs, |i, stop, count| {
        let vm = RandomXVM::new(flags | RandomXFlag::FLAG_FULL_MEM, None, Some(dataset.0.clone())).unwrap();
        let mut n = i as u64;
        while !stop.load(Ordering::Relaxed) {
            std::hint::black_box(vm.calculate_hash(&header(n)).unwrap());
            n += threads as u64;
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    println!("native full:  {hps:8.1} H/s on {threads} threads");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let secs: u64 = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(20);
    let threads: usize = args
        .get(2)
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));
    let which = args.get(3).map(String::as_str).unwrap_or("all");
    println!("bench: {secs}s per run, {threads} threads, which={which}");
    if which == "all" || which == "nostd" {
        nostd_light(threads, secs);
        nostd_full(threads, secs);
    }
    #[cfg(feature = "native")]
    if which == "all" || which == "native" {
        native_full(threads, secs);
    }
}
