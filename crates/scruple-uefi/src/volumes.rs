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

fn pxe_source() -> Option<crate::pxeconf::PxeSource> {
    use uefi::proto::network::pxe::BaseCode;
    let device = boot_device()?;
    let pxe = crate::net::open_shared::<BaseCode>(device).ok()?;
    if !pxe.mode().started() {
        return None;
    }
    let packet = if pxe.mode().dhcp_ack_received() { pxe.mode().dhcp_ack() } else { pxe.mode().proxy_offer() };
    let v4: &uefi_raw::protocol::network::pxe::PxeBaseCodeDhcpV4Packet = packet.as_ref();
    let server = v4.bootp_si_addr;
    if !crate::pxeconf::usable_server(server) {
        return None;
    }
    Some(crate::pxeconf::PxeSource { server, boot_file: crate::pxeconf::text_field(&v4.bootp_boot_file) })
}

fn read_tftp_conf() -> Option<Candidate> {
    use uefi::proto::network::pxe::BaseCode;
    let src = pxe_source()?;
    let path = crate::pxeconf::conf_path_beside(&src.boot_file);
    let label = crate::pxeconf::label(src.server, &path);
    say!("import: booted over PXE from {}.{}.{}.{} ({}), asking for {path}", src.server[0], src.server[1], src.server[2], src.server[3], src.boot_file);
    let device = boot_device()?;
    let mut pxe = match crate::net::open_shared::<BaseCode>(device) {
        Ok(p) => p,
        Err(_) => return None,
    };
    let mut name_bytes: Vec<u8> = path.bytes().collect();
    name_bytes.push(0);
    let name = uefi::CStr8::from_bytes_with_nul(&name_bytes).ok()?;
    let server = core::net::IpAddr::V4(core::net::Ipv4Addr::from(src.server));
    let size = match pxe.tftp_get_file_size(&server, name) {
        Ok(s) => s as usize,
        Err(e) => {
            say!("import: {label}: no file ({:?})", e.status());
            return None;
        }
    };
    if size == 0 || size > MAX_CONF_BYTES {
        say!("import: {label}: {size} bytes, the limit is {MAX_CONF_BYTES}");
        return None;
    }
    let mut buf = alloc::vec![0u8; size];
    match pxe.tftp_read_file(&server, name, Some(&mut buf)) {
        Ok(n) => {
            buf.truncate(n as usize);
            let text = String::from_utf8_lossy(&buf).into_owned();
            say!("import: {label} has scruple.conf ({} bytes)", text.len());
            Some(Candidate { label, text })
        }
        Err(e) => {
            say!("import: {label}: read failed ({:?})", e.status());
            None
        }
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
    if out.is_empty() {
        if let Some(c) = read_tftp_conf() {
            out.push(c);
        }
    }
    out
}
