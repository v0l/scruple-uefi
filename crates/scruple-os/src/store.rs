use alloc::string::String;

use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{cstr16, guid};

use crate::conf::{self, Config};
use crate::setup::MAX_SAVED_BYTES;

const VENDOR: VariableVendor = VariableVendor(guid!("5c0f0000-6d69-6e65-7273-637275706c65"));

fn attrs() -> VariableAttributes {
    VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS | VariableAttributes::RUNTIME_ACCESS
}

pub fn load_text() -> Option<String> {
    let (data, _) = runtime::get_variable_boxed(cstr16!("ScrupleConfig"), &VENDOR).ok()?;
    if data.len() > MAX_SAVED_BYTES {
        return None;
    }
    String::from_utf8(data.into_vec()).ok()
}

pub fn load() -> Option<Result<Config, String>> {
    load_text().map(|t| conf::parse(&t))
}

pub fn save(config: &Config) -> Result<(), String> {
    let text = conf::serialize(config);
    if text.len() > MAX_SAVED_BYTES {
        return Err(alloc::format!("settings are {} bytes, limit is {MAX_SAVED_BYTES}", text.len()));
    }
    runtime::set_variable(cstr16!("ScrupleConfig"), &VENDOR, attrs(), text.as_bytes())
        .map_err(|e| alloc::format!("firmware refused the write: {:?}", e.status()))?;
    match load_text() {
        Some(back) if back == text => Ok(()),
        Some(_) => Err(String::from("firmware stored different data than was written")),
        None => Err(String::from("firmware accepted the write but the value is not there")),
    }
}

pub fn reset() -> Result<(), String> {
    match runtime::delete_variable(cstr16!("ScrupleConfig"), &VENDOR) {
        Ok(()) => Ok(()),
        Err(e) if e.status() == uefi::Status::NOT_FOUND => Ok(()),
        Err(e) => Err(alloc::format!("firmware refused the delete: {:?}", e.status())),
    }
}
