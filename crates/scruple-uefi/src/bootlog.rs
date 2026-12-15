use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use uefi::boot;
use uefi::cstr16;
use uefi::proto::media::file::{File, FileAttribute, FileMode, RegularFile};
use uefi::proto::media::fs::SimpleFileSystem;

const NAME: &uefi::CStr16 = cstr16!("\\scruple-boot.log");
const MAX_BYTES: u64 = 256 * 1024;

struct Slot(UnsafeCell<Option<RegularFile>>);

unsafe impl Sync for Slot {}

static FILE: Slot = Slot(UnsafeCell::new(None));
static BUSY: AtomicBool = AtomicBool::new(false);
static WRITTEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn open_on(handle: uefi::Handle) -> Option<RegularFile> {
    let proto = boot::open_protocol_exclusive::<SimpleFileSystem>(handle).ok()?;
    let mut proto = proto;
    let mut root = proto.open_volume().ok()?;
    let mut file = root
        .open(NAME, FileMode::CreateReadWrite, FileAttribute::empty())
        .ok()?
        .into_regular_file()?;
    file.set_position(RegularFile::END_OF_FILE).ok()?;
    let size = file.get_position().ok()?;
    if size > MAX_BYTES {
        file.set_position(0).ok()?;
        file.delete().ok()?;
        let fresh = root
            .open(NAME, FileMode::CreateReadWrite, FileAttribute::empty())
            .ok()?
            .into_regular_file()?;
        return Some(fresh);
    }
    Some(file)
}

pub fn start() -> Option<usize> {
    let handles: Vec<uefi::Handle> = boot::find_handles::<SimpleFileSystem>().unwrap_or_default();
    let boot_handle = boot::open_protocol_exclusive::<uefi::proto::loaded_image::LoadedImage>(boot::image_handle())
        .ok()
        .and_then(|i| i.device());
    let mut ordered = handles;
    if let Some(b) = boot_handle {
        ordered.sort_by_key(|h| if *h == b { 0 } else { 1 });
    }
    for (i, h) in ordered.into_iter().enumerate() {
        if let Some(file) = open_on(h) {
            unsafe { *FILE.0.get() = Some(file) };
            line("---- boot ----");
            return Some(i);
        }
    }
    None
}

pub fn line(text: &str) {
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let slot = unsafe { &mut *FILE.0.get() };
    if let Some(file) = slot.as_mut() {
        if WRITTEN.load(Ordering::Relaxed) < MAX_BYTES {
            let mut buf = Vec::with_capacity(text.len() + 1);
            buf.extend_from_slice(text.as_bytes());
            buf.push(b'\n');
            if file.write(&buf).is_ok() {
                let _ = file.flush();
                WRITTEN.fetch_add(buf.len() as u64, Ordering::Relaxed);
            } else {
                *slot = None;
            }
        }
    }
    BUSY.store(false, Ordering::Release);
}
