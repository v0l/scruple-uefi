use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use uefi::boot;
use uefi::cstr16;
use uefi::fs::FileSystem;
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::Handle;

use crate::import::{Candidate, MAX_CONF_BYTES};

fn boot_device() -> Option<Handle> {
    let image = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?;
    image.device()
}

fn read_conf(handle: Handle) -> Result<Option<String>, String> {
    let proto = boot::open_protocol_exclusive::<SimpleFileSystem>(handle)
        .map_err(|e| format!("cannot open the volume ({:?})", e.status()))?;
    let mut fs = FileSystem::new(proto);
    match fs.read_to_string(uefi::fs::Path::new(cstr16!("\\scruple.conf"))) {
        Ok(text) if text.len() > MAX_CONF_BYTES => Err(format!("scruple.conf is {} bytes, the limit is {MAX_CONF_BYTES}", text.len())),
        Ok(text) => Ok(Some(text)),
        Err(_) => Ok(None),
    }
}

pub fn conf_candidates() -> Vec<Candidate> {
    let mut handles = boot::find_handles::<SimpleFileSystem>().unwrap_or_default();
    let boot_handle = boot_device();
    if let Some(b) = boot_handle {
        handles.sort_by_key(|h| if *h == b { 0 } else { 1 });
    }
    say!("import: {} readable volume(s)", handles.len());
    let mut out = Vec::new();
    let mut drive = 0;
    for h in handles {
        let label = if Some(h) == boot_handle {
            String::from("the boot volume")
        } else {
            drive += 1;
            format!("drive {drive}")
        };
        match read_conf(h) {
            Ok(Some(text)) => {
                say!("import: {label} has scruple.conf ({} bytes)", text.len());
                out.push(Candidate { label, text });
            }
            Ok(None) => say!("import: {label} has no scruple.conf"),
            Err(why) => say!("import: {label}: {why}"),
        }
    }
    out
}
