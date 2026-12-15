use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use randomx_uefi::{Cache, Dataset, Vm};

const DATASET_ITEMS_FALLBACK: u64 = 34_078_719;

fn dataset_items() -> u64 {
    let n = Dataset::item_count();
    if n == 0 { DATASET_ITEMS_FALLBACK } else { n }
}

pub const MAX_WORKERS: usize = 256;
const RING: usize = 64;
const INIT_CHUNK: u64 = 2048;

pub const MODE_IDLE: u32 = 0;
pub const MODE_MINE: u32 = 1;
pub const MODE_DATASET: u32 = 2;
pub const MODE_QUIT: u32 = 3;

pub struct JobData {
    pub header: [u8; 85],
    pub share_target: [u8; 32],
    pub nonce_start: u64,
    pub nonce_end: u64,
}

struct Slot {
    state: AtomicU8,
    data: UnsafeCell<SlotData>,
}

#[derive(Clone, Copy)]
struct SlotData {
    gen: u64,
    nonce: u64,
    hash: [u8; 32],
}

unsafe impl Sync for Slot {}

struct Global {
    mode: AtomicU32,
    active: AtomicUsize,
    gen: AtomicU64,
    total: AtomicUsize,
    next_index: AtomicUsize,
    alive: AtomicUsize,
    busy: [AtomicBool; MAX_WORKERS],
    hashes: [AtomicU64; MAX_WORKERS],
    vms: [AtomicPtr<Vm>; MAX_WORKERS],
    job: UnsafeCell<Option<JobData>>,
    ring: [Slot; RING],
    head: AtomicUsize,
    tail: AtomicUsize,
    cache: AtomicPtr<Cache>,
    dataset: AtomicPtr<Dataset>,
    next_chunk: AtomicU64,
    items_done: AtomicU64,
}

unsafe impl Sync for Global {}

#[allow(clippy::declare_interior_mutable_const)]
const NEW_BOOL: AtomicBool = AtomicBool::new(false);
#[allow(clippy::declare_interior_mutable_const)]
const NEW_U64: AtomicU64 = AtomicU64::new(0);
#[allow(clippy::declare_interior_mutable_const)]
const NEW_PTR: AtomicPtr<Vm> = AtomicPtr::new(core::ptr::null_mut());
#[allow(clippy::declare_interior_mutable_const)]
const NEW_SLOT: Slot = Slot {
    state: AtomicU8::new(0),
    data: UnsafeCell::new(SlotData { gen: 0, nonce: 0, hash: [0; 32] }),
};

static G: Global = Global {
    mode: AtomicU32::new(MODE_IDLE),
    active: AtomicUsize::new(MAX_WORKERS),
    gen: AtomicU64::new(0),
    total: AtomicUsize::new(1),
    next_index: AtomicUsize::new(1),
    alive: AtomicUsize::new(0),
    busy: [NEW_BOOL; MAX_WORKERS],
    hashes: [NEW_U64; MAX_WORKERS],
    vms: [NEW_PTR; MAX_WORKERS],
    job: UnsafeCell::new(None),
    ring: [NEW_SLOT; RING],
    head: AtomicUsize::new(0),
    tail: AtomicUsize::new(0),
    cache: AtomicPtr::new(core::ptr::null_mut()),
    dataset: AtomicPtr::new(core::ptr::null_mut()),
    next_chunk: AtomicU64::new(0),
    items_done: AtomicU64::new(0),
};

pub struct Hit {
    pub gen: u64,
    pub nonce: u64,
    pub hash: [u8; 32],
}

pub struct WorkerState {
    index: usize,
    seen_gen: u64,
    k: u64,
}

impl WorkerState {
    pub fn new(index: usize) -> Self {
        Self { index, seen_gen: 0, k: 0 }
    }
}

fn pause_and_wait() {
    G.mode.store(MODE_IDLE, Ordering::SeqCst);
    let total = G.total.load(Ordering::SeqCst);
    for i in 0..total {
        while G.busy[i].load(Ordering::SeqCst) {
            core::hint::spin_loop();
        }
    }
}

pub fn set_active(active: usize) {
    G.active.store(active.min(MAX_WORKERS), Ordering::SeqCst);
}

pub fn active() -> usize {
    G.active.load(Ordering::SeqCst).min(G.total.load(Ordering::SeqCst))
}

pub fn set_total(total: usize) {
    G.total.store(total.clamp(1, MAX_WORKERS), Ordering::SeqCst);
}

pub fn total() -> usize {
    G.total.load(Ordering::SeqCst)
}

pub fn alive_workers() -> usize {
    G.alive.load(Ordering::SeqCst)
}

pub fn install_vms(vms: &mut [Box<Vm>]) {
    pause_and_wait();
    for (i, vm) in vms.iter_mut().enumerate() {
        G.vms[i].store(&mut **vm as *mut Vm, Ordering::SeqCst);
    }
}

pub fn clear_vms() {
    pause_and_wait();
    for p in G.vms.iter() {
        p.store(core::ptr::null_mut(), Ordering::SeqCst);
    }
}

pub fn publish_job(job: JobData) -> u64 {
    pause_and_wait();
    unsafe {
        *G.job.get() = Some(job);
    }
    let gen = G.gen.fetch_add(1, Ordering::SeqCst) + 1;
    G.head.store(0, Ordering::SeqCst);
    G.tail.store(0, Ordering::SeqCst);
    for s in G.ring.iter() {
        s.state.store(0, Ordering::SeqCst);
    }
    G.mode.store(MODE_MINE, Ordering::SeqCst);
    gen
}

pub fn set_share_target(target: [u8; 32]) {
    pause_and_wait();
    unsafe {
        if let Some(job) = (*G.job.get()).as_mut() {
            job.share_target = target;
        }
    }
    G.mode.store(MODE_MINE, Ordering::SeqCst);
}

pub fn pause() {
    pause_and_wait();
}

pub fn quit() {
    G.mode.store(MODE_QUIT, Ordering::SeqCst);
    while G.alive.load(Ordering::SeqCst) > 0 {
        core::hint::spin_loop();
    }
}

pub fn take_hit() -> Option<Hit> {
    let tail = G.tail.load(Ordering::SeqCst);
    let slot = &G.ring[tail % RING];
    if slot.state.load(Ordering::SeqCst) != 2 {
        return None;
    }
    let d = unsafe { *slot.data.get() };
    slot.state.store(0, Ordering::SeqCst);
    G.tail.store(tail + 1, Ordering::SeqCst);
    Some(Hit { gen: d.gen, nonce: d.nonce, hash: d.hash })
}

pub fn total_hashes() -> u64 {
    let total = G.total.load(Ordering::Relaxed);
    (0..total).map(|i| G.hashes[i].load(Ordering::Relaxed)).sum()
}

fn push_hit(gen: u64, nonce: u64, hash: [u8; 32]) {
    let idx = G.head.fetch_add(1, Ordering::SeqCst);
    let slot = &G.ring[idx % RING];
    if slot.state.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        unsafe {
            *slot.data.get() = SlotData { gen, nonce, hash };
        }
        slot.state.store(2, Ordering::SeqCst);
    }
}

pub fn mine(ws: &mut WorkerState, mut budget: u64) {
    if G.mode.load(Ordering::SeqCst) != MODE_MINE || ws.index >= G.active.load(Ordering::Relaxed) {
        return;
    }
    G.busy[ws.index].store(true, Ordering::SeqCst);
    if G.mode.load(Ordering::SeqCst) != MODE_MINE {
        G.busy[ws.index].store(false, Ordering::SeqCst);
        return;
    }
    let vm_ptr = G.vms[ws.index].load(Ordering::SeqCst);
    let job = unsafe { (*G.job.get()).as_ref() };
    if let (false, Some(job)) = (vm_ptr.is_null(), job) {
        let vm = unsafe { &mut *vm_ptr };
        let gen = G.gen.load(Ordering::SeqCst);
        if ws.seen_gen != gen {
            ws.seen_gen = gen;
            ws.k = 0;
        }
        let stride = G.total.load(Ordering::SeqCst) as u64;
        let mut header = job.header;
        while budget > 0 && G.mode.load(Ordering::SeqCst) == MODE_MINE {
            let nonce = match job.nonce_start.checked_add(ws.index as u64 + ws.k * stride) {
                Some(n) if n <= job.nonce_end => n,
                _ => break,
            };
            ws.k += 1;
            header[77..85].copy_from_slice(&nonce.to_le_bytes());
            let hash = vm.hash(&header);
            G.hashes[ws.index].fetch_add(1, Ordering::Relaxed);
            if hash <= job.share_target {
                push_hit(gen, nonce, hash);
            }
            budget -= 1;
        }
    }
    G.busy[ws.index].store(false, Ordering::SeqCst);
}

fn dataset_chunks(index: usize) {
    G.busy[index].store(true, Ordering::SeqCst);
    let cache = G.cache.load(Ordering::SeqCst);
    let dataset = G.dataset.load(Ordering::SeqCst);
    if !cache.is_null() && !dataset.is_null() {
        let cache = unsafe { &*cache };
        let dataset = unsafe { &*dataset };
        let total = dataset_items();
        loop {
            let chunk = G.next_chunk.fetch_add(1, Ordering::SeqCst);
            let start = chunk * INIT_CHUNK;
            if start >= total {
                break;
            }
            let end = (start + INIT_CHUNK).min(total);
            dataset.init_range(cache, start, end - start);
            G.items_done.fetch_add(end - start, Ordering::SeqCst);
        }
    }
    G.busy[index].store(false, Ordering::SeqCst);
}

pub fn init_dataset(cache: &Cache, dataset: &Dataset, mut progress: impl FnMut(u64)) {
    let mut last_report = 0;
    pause_and_wait();
    G.cache.store(cache as *const Cache as *mut Cache, Ordering::SeqCst);
    G.dataset.store(dataset as *const Dataset as *mut Dataset, Ordering::SeqCst);
    G.next_chunk.store(0, Ordering::SeqCst);
    G.items_done.store(0, Ordering::SeqCst);
    G.mode.store(MODE_DATASET, Ordering::SeqCst);
    let total = dataset_items();
    let mut last = 0;
    loop {
        dataset_chunks(0);
        crate::guard::feed();
        let done = G.items_done.load(Ordering::SeqCst);
        if done >= total {
            break;
        }
        let pct = done * 100 / total;
        if pct != last_report {
            last_report = pct;
            crate::stats::note_dataset_progress(pct);
        }
        if done >= last + total / 20 {
            last = done;
            progress(done * 100 / total);
        }
    }
    pause_and_wait();
    G.cache.store(core::ptr::null_mut(), Ordering::SeqCst);
    G.dataset.store(core::ptr::null_mut(), Ordering::SeqCst);
}

pub extern "efiapi" fn ap_main(_arg: *mut core::ffi::c_void) {
    let index = G.next_index.fetch_add(1, Ordering::SeqCst);
    G.alive.fetch_add(1, Ordering::SeqCst);
    crate::sensors::apply_turbo_here();
    let mut ws = WorkerState::new(index);
    loop {
        match G.mode.load(Ordering::SeqCst) {
            MODE_QUIT => break,
            MODE_MINE => mine(&mut ws, 1),
            MODE_DATASET => dataset_chunks(index),
            _ => core::hint::spin_loop(),
        }
    }
    G.alive.fetch_sub(1, Ordering::SeqCst);
}
