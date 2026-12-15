use alloc::format;
use alloc::string::String;

pub const CONF_NAME: &str = "scruple.conf";

pub struct PxeSource {
    pub server: [u8; 4],
    pub boot_file: String,
}

pub fn text_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub fn usable_server(server: [u8; 4]) -> bool {
    server != [0, 0, 0, 0] && server != [255, 255, 255, 255]
}

pub fn conf_path_beside(boot_file: &str) -> String {
    let unified = boot_file.replace('\\', "/");
    match unified.rfind('/') {
        Some(i) => format!("{}/{CONF_NAME}", &unified[..i]),
        None => String::from(CONF_NAME),
    }
}

pub fn label(server: [u8; 4], path: &str) -> String {
    format!("tftp://{}.{}.{}.{}/{path}", server[0], server[1], server[2], server[3])
}
