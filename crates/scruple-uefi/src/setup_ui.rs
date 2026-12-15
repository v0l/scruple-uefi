use alloc::boxed::Box;
use alloc::string::String;
use core::time::Duration;

use glass_bench_uefi::firmware::{Options, start};
use glass_bench_uefi::plan::Wanted;
use uefi::proto::console::text::Key;
use uefi::{boot, println, system};

use crate::conf::Config;
use crate::glass_setup::{Outcome, Persist, SetupScreen};
use crate::store;

struct NvramPersist;

impl Persist for NvramPersist {
    fn save(&mut self, config: &Config) -> Result<(), String> {
        store::save(config)
    }
}

pub fn prompt_for_setup(seconds: u64) -> bool {
    println!("press S for setup, starting in {seconds} s");
    let mut left = seconds * 1000;
    while left > 0 {
        if let Some(Key::Printable(c)) = system::with_stdin(|i| i.read_key().ok().flatten()) {
            if char::from(c).eq_ignore_ascii_case(&'s') {
                return true;
            }
        }
        boot::stall(Duration::from_millis(50));
        left = left.saturating_sub(50);
    }
    false
}

pub enum Done {
    Save(Config),
    Start,
    Reset,
    NoScreen,
}

pub fn run(start_from: &Config, force_blt: bool) -> Done {
    let wanted = match start_from.setup_mode {
        Some((w, h)) => Wanted::Size(w, h),
        None => Wanted::Largest,
    };
    let mut display = match start(Options { wanted, force_blt, quit_after: None }) {
        Ok(d) => d,
        Err(_) => {
            println!("setup: no graphics output, starting with the current settings");
            return Done::NoScreen;
        }
    };
    let mut screen = SetupScreen::new(start_from, display.w, display.h).with_persist(Box::new(NvramPersist));
    display.run(&mut screen);
    display.blank();
    system::with_stdout(|o| {
        let _ = o.clear();
    });
    match screen.outcome().clone() {
        Outcome::Save(c) => Done::Save(c),
        Outcome::Reset => Done::Reset,
        Outcome::Start | Outcome::Pending => Done::Start,
    }
}
