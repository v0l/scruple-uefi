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
    file: Option<RegularFile>,
    pending: Vec<String>,
}

struct Slot(UnsafeCell<State>);

unsafe impl Sync for Slot {}

static SLOT: Slot = Slot(UnsafeCell::new(State { file: None, pending: Vec::new() }));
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

fn open_log(handle: Handle) -> Option<RegularFile> {
    let mut proto = boot::open_protocol_exclusive::<SimpleFileSystem>(handle).ok()?;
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
        return root
            .open(NAME, FileMode::CreateReadWrite, FileAttribute::empty())
            .ok()?
            .into_regular_file();
    }
    Some(file)
}

fn append(file: &mut RegularFile, text: &str) -> bool {
    let mut buf = Vec::with_capacity(text.len() + 1);
    buf.extend_from_slice(text.as_bytes());
    buf.push(b'\n');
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
        if let Some(mut file) = open_log(handles[i]) {
            let state = unsafe { &mut *SLOT.0.get() };
            for line in state.pending.drain(..) {
                append(&mut file, &line);
            }
            state.file = Some(file);
            line("---- boot ----");
            return Choice { ids, chosen: Some(i) };
        }
    }
    Choice { ids, chosen: None }
}

pub fn line(text: &str) {
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let state = unsafe { &mut *SLOT.0.get() };
    match state.file.as_mut() {
        Some(file) => {
            if WRITTEN.load(Ordering::Relaxed) < MAX_BYTES && !append(file, text) {
                state.file = None;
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
