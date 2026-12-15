use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use uefi::boot;
use uefi::cstr16;
use uefi::proto::device_path::media::PartitionSignature;
use uefi::proto::device_path::{DevicePath, DevicePathNodeEnum};
use uefi::proto::media::file::{File, FileAttribute, FileMode, RegularFile};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::Handle;

use crate::logvol;

const NAME: &uefi::CStr16 = cstr16!("\\scruple-boot.log");
const MAX_BYTES: u64 = 256 * 1024;
const BUFFER_LINES: usize = 400;

struct State {
    volume: Option<Handle>,
    pending: Vec<String>,
}

struct Slot(UnsafeCell<State>);

unsafe impl Sync for Slot {}

static SLOT: Slot = Slot(UnsafeCell::new(State { volume: None, pending: Vec::new() }));
static BUSY: AtomicBool = AtomicBool::new(false);
static WRITTEN: AtomicU64 = AtomicU64::new(0);

pub fn volume_id(handle: Handle) -> Option<String> {
    let path = boot::open_protocol_exclusive::<DevicePath>(handle).ok()?;
    let mut id = None;
    for node in path.node_iter() {
        if let Ok(DevicePathNodeEnum::MediaHardDrive(hd)) = node.as_enum() {
            id = match hd.partition_signature() {
                PartitionSignature::Mbr(sig) => Some(logvol::mbr_id(sig, hd.partition_number())),
                PartitionSignature::Guid(g) => Some(logvol::gpt_id(g.to_bytes())),
                _ => None,
            };
        }
    }
    id
}

fn reset_if_large(handle: Handle) -> bool {
    let Ok(mut proto) = boot::open_protocol_exclusive::<SimpleFileSystem>(handle) else { return false };
    let Ok(mut root) = proto.open_volume() else { return false };
    let Ok(opened) = root.open(NAME, FileMode::CreateReadWrite, FileAttribute::empty()) else { return false };
    let Some(mut file) = opened.into_regular_file() else { return false };
    if file.set_position(RegularFile::END_OF_FILE).is_err() {
        return false;
    }
    match file.get_position() {
        Ok(size) if size > MAX_BYTES => {
            let _ = file.set_position(0);
            file.delete().is_ok()
        }
        Ok(_) => true,
        Err(_) => false,
    }
}

fn append_lines(handle: Handle, lines: &[&str]) -> bool {
    let Ok(mut proto) = boot::open_protocol_exclusive::<SimpleFileSystem>(handle) else { return false };
    let Ok(mut root) = proto.open_volume() else { return false };
    let Ok(opened) = root.open(NAME, FileMode::CreateReadWrite, FileAttribute::empty()) else { return false };
    let Some(mut file) = opened.into_regular_file() else { return false };
    if file.set_position(RegularFile::END_OF_FILE).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    for l in lines {
        buf.extend_from_slice(l.as_bytes());
        buf.push(b'\n');
    }
    if file.write(&buf).is_err() {
        return false;
    }
    let _ = file.flush();
    WRITTEN.fetch_add(buf.len() as u64, Ordering::Relaxed);
    true
}

pub struct Choice {
    pub ids: Vec<Option<String>>,
    pub chosen: Option<usize>,
}

pub fn start(wanted: Option<&str>) -> Choice {
    let handles: Vec<Handle> = boot::find_handles::<SimpleFileSystem>().unwrap_or_default();
    let ids: Vec<Option<String>> = handles.iter().map(|h| volume_id(*h)).collect();
    let chosen = wanted.and_then(|w| logvol::pick(w, &ids));
    if let Some(i) = chosen {
        let handle = handles[i];
        if reset_if_large(handle) {
            let state = unsafe { &mut *SLOT.0.get() };
            let mut lines: Vec<&str> = state.pending.iter().map(String::as_str).collect();
            lines.push("---- boot ----");
            if append_lines(handle, &lines) {
                state.pending.clear();
                state.volume = Some(handle);
                return Choice { ids, chosen: Some(i) };
            }
        }
    }
    Choice { ids, chosen: None }
}

pub fn line(text: &str) {
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let state = unsafe { &mut *SLOT.0.get() };
    match state.volume {
        Some(handle) => {
            if WRITTEN.load(Ordering::Relaxed) < MAX_BYTES && !append_lines(handle, &[text]) {
                state.volume = None;
            }
        }
        None => {
            if state.pending.len() < BUFFER_LINES {
                state.pending.push(String::from(text));
            }
        }
    }
    BUSY.store(false, Ordering::Release);
}
