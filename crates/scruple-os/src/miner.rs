use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use randomx_uefi::{Cache, Dataset, Vm};

pub use crate::miner_math::{bits_to_target, effective_share_target, U256};
use crate::worker;

pub const HEADER_LEN: usize = 85;
pub const NONCE_OFFSET: usize = 77;
const TARGET_BITS_OFFSET: usize = 73;

pub struct Job {
    pub job_id: String,
    pub header: [u8; HEADER_LEN],
    pub seed: [u8; 32],
    pub share_target: U256,
    pub share_difficulty: u64,
    pub nonce_start: u64,
    pub nonce_end: u64,
}

pub fn target_for_difficulty(difficulty: u64, header: &[u8; HEADER_LEN]) -> Option<U256> {
    effective_share_target(difficulty.max(1), target_bits(header))
}

pub struct Hit {
    pub nonce: u64,
    pub hash: [u8; 32],
}

pub fn target_bits(header: &[u8; HEADER_LEN]) -> u32 {
    u32::from_le_bytes(header[TARGET_BITS_OFFSET..TARGET_BITS_OFFSET + 4].try_into().unwrap())
}

pub struct Engine {
    vms: Vec<Box<Vm>>,
    dataset: Option<Dataset>,
    cache: Option<Cache>,
    flags: u32,
    seed: Option<[u8; 32]>,
    workers: usize,
    full_mem: bool,
    gen: u64,
    job_id: String,
    target: [u8; 32],
}

impl Engine {
    pub fn new(workers: usize, full_mem: bool, jit: bool) -> Self {
        worker::set_total(workers);
        let mut flags = randomx_uefi::recommended_flags();
        if jit {
            flags |= randomx_uefi::FLAG_JIT;
        } else {
            flags &= !randomx_uefi::FLAG_JIT;
        }
        Self {
            vms: Vec::new(),
            dataset: None,
            cache: None,
            flags,
            seed: None,
            workers: worker::total(),
            full_mem,
            gen: 0,
            job_id: String::new(),
            target: [0; 32],
        }
    }

    pub fn workers(&self) -> usize {
        self.workers
    }

    pub fn is_full_mem(&self) -> bool {
        self.dataset.is_some()
    }

    pub fn ensure_seed(&mut self, seed: [u8; 32], mut log: impl FnMut(&str)) {
        if self.seed == Some(seed) {
            return;
        }
        worker::clear_vms();
        self.vms.clear();
        self.dataset = None;
        self.cache = None;
        let flags = self.flags;
        log(&alloc::format!(
            "randomx flags {flags:#x} jit={} hard_aes={}",
            flags & randomx_uefi::FLAG_JIT != 0,
            flags & randomx_uefi::FLAG_HARD_AES != 0
        ));
        log("building RandomX cache (256 MB)");
        crate::guard::feed();
        let Some(cache) = Cache::new(flags, &seed).or_else(|| {
            log("jit cache unavailable, falling back to the interpreter");
            self.flags &= !randomx_uefi::FLAG_JIT;
            Cache::new(self.flags, &seed)
        }) else {
            log("cannot allocate the RandomX cache");
            return;
        };
        let flags = self.flags;
        let mut dataset: Option<Dataset> = None;
        if self.full_mem {
            match Dataset::new(flags) {
                Some(d) => {
                    log("building RandomX dataset (2 GB) on all cores");
                    let mut last = 0;
                    worker::init_dataset(&cache, &d, |pct| {
                        if pct >= last + 25 {
                            last = pct;
                            log("dataset progress");
                        }
                    });
                    dataset = Some(d);
                }
                None => log("not enough memory for the 2 GB dataset, using light mode"),
            }
        }
        for _ in 0..self.workers {
            let vm = match &dataset {
                Some(d) => Vm::full(flags, d),
                None => Vm::light(flags, &cache),
            };
            match vm {
                Some(v) => self.vms.push(Box::new(v)),
                None => {
                    log("cannot create a RandomX VM");
                    return;
                }
            }
        }
        worker::install_vms(&mut self.vms);
        self.dataset = dataset;
        self.cache = Some(cache);
        self.seed = Some(seed);
    }

    pub fn start_job(&mut self, job: &Job, log: impl FnMut(&str)) {
        self.ensure_seed(job.seed, log);
        self.job_id = job.job_id.clone();
        self.target = job.share_target;
        self.gen = worker::publish_job(worker::JobData {
            header: job.header,
            share_target: job.share_target,
            nonce_start: job.nonce_start,
            nonce_end: job.nonce_end,
        });
    }

    pub fn current_job_id(&self) -> &str {
        &self.job_id
    }

    pub fn retarget(&mut self, target: [u8; 32]) {
        if self.job_id.is_empty() {
            return;
        }
        self.target = target;
        worker::set_share_target(target);
    }

    pub fn poll_hit(&mut self) -> Option<Hit> {
        while let Some(h) = worker::take_hit() {
            if h.gen == self.gen && h.hash <= self.target {
                return Some(Hit { nonce: h.nonce, hash: h.hash });
            }
        }
        None
    }

    pub fn hashes(&self) -> u64 {
        worker::total_hashes()
    }

    pub fn bsp_slice(&self, state: &mut worker::WorkerState, budget: u64) {
        worker::mine(state, budget);
    }
    pub fn stop(&mut self) {
        worker::quit();
    }

    pub fn pause(&mut self) {
        worker::pause();
        while worker::take_hit().is_some() {}
        self.job_id.clear();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        worker::clear_vms();
    }
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    s.as_bytes()
        .chunks(2)
        .map(|p| {
            let hi = (p[0] as char).to_digit(16)?;
            let lo = (p[1] as char).to_digit(16)?;
            Some((hi * 16 + lo) as u8)
        })
        .collect()
}
