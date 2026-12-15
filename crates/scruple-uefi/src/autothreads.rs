use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const SCRATCHPAD_BYTES: u64 = 2 * 1024 * 1024;
pub const WARMUP_MS: u64 = 3_000;
pub const WINDOW_MS: u64 = 10_000;
pub const TIE_PERCENT: u64 = 98;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topology {
    pub logical: usize,
    pub threads_per_core: usize,
    pub l3_bytes: u64,
}

pub fn candidates(t: &Topology) -> Vec<usize> {
    let logical = t.logical.max(1);
    let per_core = t.threads_per_core.max(1);
    let cores = (logical / per_core).max(1);
    let cache_fit = if t.l3_bytes == 0 { logical } else { ((t.l3_bytes / SCRATCHPAD_BYTES) as usize).clamp(1, logical) };
    let mut list = alloc::vec![logical, cores, cache_fit];
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.dedup();
    list
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    pub threads: usize,
    pub hps: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub best: usize,
    pub trials: Vec<Trial>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    Wait,
    Use(usize),
    Finished(Verdict),
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Start,
    Warm { since: u64 },
    Measure { since: u64, hashes: u64 },
}

pub struct Tuner {
    candidates: Vec<usize>,
    index: usize,
    stage: Stage,
    trials: Vec<Trial>,
}

pub fn choose(trials: &[Trial], fallback: usize) -> usize {
    let best = trials.iter().map(|t| t.hps).max().unwrap_or(0);
    if best == 0 {
        return fallback;
    }
    trials
        .iter()
        .filter(|t| t.hps * 100 >= best * TIE_PERCENT)
        .map(|t| t.threads)
        .min()
        .unwrap_or(fallback)
}

pub fn summary(v: &Verdict) -> String {
    let parts: Vec<String> = v.trials.iter().map(|t| format!("{} threads {} H/s", t.threads, t.hps)).collect();
    format!("{}, using {}", parts.join(", "), v.best)
}

impl Tuner {
    pub fn new(candidates: Vec<usize>) -> Option<Tuner> {
        if candidates.len() < 2 {
            return None;
        }
        Some(Tuner { candidates, index: 0, stage: Stage::Start, trials: Vec::new() })
    }

    pub fn step(&mut self, now_ms: u64, hashes: u64, mining: bool) -> Move {
        if !mining {
            self.stage = Stage::Start;
            return Move::Wait;
        }
        match self.stage {
            Stage::Start => {
                self.stage = Stage::Warm { since: now_ms };
                Move::Use(self.candidates[self.index])
            }
            Stage::Warm { since } => {
                if now_ms.saturating_sub(since) >= WARMUP_MS {
                    self.stage = Stage::Measure { since: now_ms, hashes };
                }
                Move::Wait
            }
            Stage::Measure { since, hashes: h0 } => {
                let elapsed = now_ms.saturating_sub(since);
                if elapsed < WINDOW_MS {
                    return Move::Wait;
                }
                let hps = hashes.saturating_sub(h0) * 1000 / elapsed.max(1);
                self.trials.push(Trial { threads: self.candidates[self.index], hps });
                self.index += 1;
                if self.index >= self.candidates.len() {
                    let best = choose(&self.trials, self.candidates[0]);
                    return Move::Finished(Verdict { best, trials: core::mem::take(&mut self.trials) });
                }
                self.stage = Stage::Warm { since: now_ms };
                Move::Use(self.candidates[self.index])
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheLevel {
    pub kind: u32,
    pub level: u32,
    pub sharing: usize,
    pub bytes: u64,
}

pub fn decode_cache(eax: u32, ebx: u32, ecx: u32) -> Option<CacheLevel> {
    let kind = eax & 0x1f;
    if kind == 0 {
        return None;
    }
    let level = (eax >> 5) & 0x7;
    let sharing = (((eax >> 14) & 0xfff) + 1) as usize;
    let line = (ebx & 0xfff) as u64 + 1;
    let partitions = ((ebx >> 12) & 0x3ff) as u64 + 1;
    let ways = ((ebx >> 22) & 0x3ff) as u64 + 1;
    let sets = ecx as u64 + 1;
    Some(CacheLevel { kind, level, sharing, bytes: line * partitions * ways * sets })
}

pub fn l3_total_bytes(levels: &[CacheLevel], logical: usize) -> u64 {
    levels
        .iter()
        .filter(|c| c.level == 3 && c.kind != 2)
        .map(|c| c.bytes * logical.max(1).div_ceil(c.sharing.max(1)) as u64)
        .max()
        .unwrap_or(0)
}

pub fn threads_per_core(ebx: u32, ecx: u32) -> usize {
    let kind = (ecx >> 8) & 0xff;
    let width = (ebx & 0xffff) as usize;
    if kind == 1 && width > 0 { width } else { 1 }
}
