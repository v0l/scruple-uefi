#![no_std]

extern crate alloc;

use core::ffi::c_void;
use core::ptr;

use uefi::boot::{self, AllocateType, MemoryType};

pub const HASH_SIZE: usize = 32;
pub const FLAG_LARGE_PAGES: u32 = 1;
pub const FLAG_HARD_AES: u32 = 2;
pub const FLAG_FULL_MEM: u32 = 4;
pub const FLAG_JIT: u32 = 8;
pub const FLAG_SECURE: u32 = 16;
pub const FLAG_ARGON2_SSSE3: u32 = 32;

const PAGE: usize = 4096;
const HEAP_HEADER: usize = 32;

#[repr(C)]
struct HeapHeader {
    base: *mut u8,
    pages: usize,
}

extern "C" {
    fn randomx_get_flags() -> u32;
    fn randomx_alloc_cache(flags: u32) -> *mut c_void;
    fn randomx_init_cache(cache: *mut c_void, key: *const u8, len: usize);
    fn randomx_release_cache(cache: *mut c_void);
    fn randomx_alloc_dataset(flags: u32) -> *mut c_void;
    fn randomx_dataset_item_count() -> u32;
    fn randomx_init_dataset(dataset: *mut c_void, cache: *mut c_void, start: u32, count: u32);
    fn randomx_get_dataset_memory(dataset: *mut c_void) -> *mut u8;
    fn randomx_release_dataset(dataset: *mut c_void);
    fn randomx_create_vm(flags: u32, cache: *mut c_void, dataset: *mut c_void) -> *mut c_void;
    fn randomx_destroy_vm(vm: *mut c_void);
    fn randomx_calculate_hash(vm: *mut c_void, input: *const u8, len: usize, out: *mut u8);
}

fn pages_for(size: usize) -> usize {
    size.div_ceil(PAGE).max(1)
}

fn alloc_pages(size: usize, ty: MemoryType) -> *mut u8 {
    match boot::allocate_pages(AllocateType::AnyPages, ty, pages_for(size)) {
        Ok(p) => p.as_ptr(),
        Err(_) => ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn uefi_alloc_data_pages(size: usize) -> *mut c_void {
    alloc_pages(size, MemoryType::LOADER_DATA) as *mut c_void
}

#[no_mangle]
pub extern "C" fn uefi_alloc_exec_pages(size: usize) -> *mut c_void {
    alloc_pages(size, MemoryType::LOADER_CODE) as *mut c_void
}

#[no_mangle]
pub extern "C" fn uefi_free_pages(p: *mut c_void, size: usize) {
    if let Some(nn) = ptr::NonNull::new(p as *mut u8) {
        let _ = unsafe { boot::free_pages(nn, pages_for(size)) };
    }
}

#[no_mangle]
pub extern "C" fn rx_heap_alloc(size: usize, align: usize) -> *mut c_void {
    let align = align.max(16);
    let total = size + align + HEAP_HEADER;
    let pages = pages_for(total);
    let base = alloc_pages(total, MemoryType::LOADER_DATA);
    if base.is_null() {
        return ptr::null_mut();
    }
    let start = (base as usize + HEAP_HEADER + align - 1) & !(align - 1);
    unsafe {
        let hdr = (start - HEAP_HEADER) as *mut HeapHeader;
        hdr.write(HeapHeader { base, pages });
    }
    start as *mut c_void
}

#[no_mangle]
pub extern "C" fn rx_heap_free(p: *mut c_void) {
    if p.is_null() {
        return;
    }
    unsafe {
        let hdr = ((p as usize) - HEAP_HEADER) as *const HeapHeader;
        let HeapHeader { base, pages } = hdr.read();
        if let Some(nn) = ptr::NonNull::new(base) {
            let _ = boot::free_pages(nn, pages);
        }
    }
}

#[no_mangle]
pub extern "C" fn rx_fatal_halt(msg: *const u8) -> ! {
    let mut len = 0;
    unsafe {
        while *msg.add(len) != 0 {
            len += 1;
        }
        let s = core::str::from_utf8_unchecked(core::slice::from_raw_parts(msg, len));
        panic!("randomx: {s}");
    }
}

pub fn recommended_flags() -> u32 {
    unsafe { randomx_get_flags() }
}

pub fn run_static_constructors() -> usize {
    let Ok(info) = boot::open_protocol_exclusive::<uefi::proto::loaded_image::LoadedImage>(boot::image_handle()) else {
        return 0;
    };
    let (base, _) = info.info();
    let base = base as *const u8;
    let mut ran = 0;
    unsafe {
        let e_lfanew = (base.add(0x3c) as *const u32).read_unaligned() as usize;
        let pe = base.add(e_lfanew);
        let sections = (pe.add(6) as *const u16).read_unaligned() as usize;
        let opt_size = (pe.add(20) as *const u16).read_unaligned() as usize;
        let table = pe.add(24 + opt_size);
        for i in 0..sections {
            let s = table.add(i * 40);
            let name = core::slice::from_raw_parts(s, 8);
            let end = name.iter().position(|b| *b == 0).unwrap_or(8);
            if &name[..end] != b".ctors" {
                continue;
            }
            let vsize = (s.add(8) as *const u32).read_unaligned() as usize;
            let va = (s.add(12) as *const u32).read_unaligned() as usize;
            let entries = base.add(va) as *const usize;
            for k in 0..vsize / core::mem::size_of::<usize>() {
                let f = entries.add(k).read_unaligned();
                if f != 0 && f != usize::MAX {
                    let func: extern "C" fn() = core::mem::transmute(f);
                    func();
                    ran += 1;
                }
            }
        }
    }
    ran
}

pub struct Cache {
    raw: *mut c_void,
    flags: u32,
}

unsafe impl Send for Cache {}
unsafe impl Sync for Cache {}

impl Cache {
    pub fn new(flags: u32, key: &[u8]) -> Option<Self> {
        let raw = unsafe { randomx_alloc_cache(flags) };
        if raw.is_null() {
            return None;
        }
        unsafe { randomx_init_cache(raw, key.as_ptr(), key.len()) };
        Some(Self { raw, flags })
    }

    pub fn flags(&self) -> u32 {
        self.flags
    }

    pub fn word(&self, index: usize) -> u64 {
        unsafe {
            let mem = *(self.raw as *const *const u64);
            mem.add(index).read_unaligned()
        }
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        unsafe { randomx_release_cache(self.raw) };
    }
}

pub struct Dataset {
    raw: *mut c_void,
}

unsafe impl Send for Dataset {}
unsafe impl Sync for Dataset {}

impl Dataset {
    pub fn new(flags: u32) -> Option<Self> {
        let raw = unsafe { randomx_alloc_dataset(flags) };
        if raw.is_null() {
            None
        } else {
            Some(Self { raw })
        }
    }

    pub fn item_count() -> u64 {
        unsafe { randomx_dataset_item_count() as u64 }
    }

    pub fn init_range(&self, cache: &Cache, start: u64, count: u64) {
        unsafe { randomx_init_dataset(self.raw, cache.raw, start as u32, count as u32) };
    }

    pub fn memory(&self) -> *mut u8 {
        unsafe { randomx_get_dataset_memory(self.raw) }
    }
}

impl Drop for Dataset {
    fn drop(&mut self) {
        unsafe { randomx_release_dataset(self.raw) };
    }
}

pub struct Vm {
    raw: *mut c_void,
}

unsafe impl Send for Vm {}

impl Vm {
    pub fn light(flags: u32, cache: &Cache) -> Option<Self> {
        let raw = unsafe { randomx_create_vm(flags & !FLAG_FULL_MEM, cache.raw, ptr::null_mut()) };
        if raw.is_null() {
            None
        } else {
            Some(Self { raw })
        }
    }

    pub fn full(flags: u32, dataset: &Dataset) -> Option<Self> {
        let raw = unsafe { randomx_create_vm(flags | FLAG_FULL_MEM, ptr::null_mut(), dataset.raw) };
        if raw.is_null() {
            None
        } else {
            Some(Self { raw })
        }
    }

    pub fn hash(&mut self, input: &[u8]) -> [u8; HASH_SIZE] {
        let mut out = [0u8; HASH_SIZE];
        unsafe { randomx_calculate_hash(self.raw, input.as_ptr(), input.len(), out.as_mut_ptr()) };
        out
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        unsafe { randomx_destroy_vm(self.raw) };
    }
}

const VECTORS: &[(&[u8], &[u8], &str)] = &[
    (b"test key 000", b"This is a test", "639183aae1bf4c9a35884cb46b09cad9175f04efd7684e7262a0ac1c2f0b4e3f"),
    (b"test key 000", b"Lorem ipsum dolor sit amet", "300a0adb47603dedb42228ccb2b211104f4da45af709cd7547cd049e9489c969"),
    (
        b"test key 000",
        b"sed do eiusmod tempor incididunt ut labore et dolore magna aliqua",
        "c36d4ed4191e617309867ed66a443be4075014e2b061bcdaf9ce7b721d2b77a8",
    ),
];

fn to_hex(bytes: &[u8]) -> alloc::string::String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = alloc::string::String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

pub fn selftest(flags: u32, mut log: impl FnMut(&str)) -> bool {
    let mut all_ok = true;
    if let Some(cache) = Cache::new(flags, b"test key 000") {
        let w0 = cache.word(0);
        let w1 = cache.word(1_568_413);
        let w2 = cache.word(33_554_431);
        let ok = w0 == 0x191e0e1d23c02186 && w1 == 0xf1b62fe6210bf8b1 && w2 == 0x1f47f056d05cd99b;
        all_ok &= ok;
        log(&alloc::format!("selftest cache words flags {flags:#x}: {} {w0:016x} {w1:016x} {w2:016x}", if ok { "ok" } else { "MISMATCH" }));
    }
    for (i, (key, input, want)) in VECTORS.iter().enumerate() {
        log(&alloc::format!("selftest {i}: building cache, flags {flags:#x}"));
        let Some(cache) = Cache::new(flags, key) else {
            log("selftest: cache allocation failed");
            return false;
        };
        log(&alloc::format!("selftest {i}: creating vm"));
        let Some(mut vm) = Vm::light(flags, &cache) else {
            log("selftest: vm creation failed");
            return false;
        };
        log(&alloc::format!("selftest {i}: hashing"));
        let got = to_hex(&vm.hash(input));
        let ok = got == *want;
        all_ok &= ok;
        log(&alloc::format!(
            "selftest vector {i} flags {flags:#x}: {} {}",
            if ok { "ok" } else { "MISMATCH" },
            &got[..16]
        ));
    }
    all_ok
}
