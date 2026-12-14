use alloc::string::String;
use core::time::Duration;

use uefi::proto::console::text::{Color, Key, ScanCode};
use uefi::{boot, system};

use crate::conf::Config;
use crate::setup::Form;
use crate::store;

const ESC: u16 = 0x17;
const ENTER: u16 = 0x0D;
const BACKSPACE: u16 = 0x08;

fn with_out<R>(f: impl FnOnce(&mut uefi::proto::console::text::Output) -> R) -> R {
    let mut f = Some(f);
    system::with_stdout(|out| (f.take().unwrap())(out))
}

pub fn read_key() -> Option<Key> {
    system::with_stdin(|i| i.read_key().ok().flatten())
}

pub fn wait_for_key(timeout_ms: u64) -> Option<Key> {
    let mut waited = 0;
    while waited <= timeout_ms {
        if let Some(k) = read_key() {
            return Some(k);
        }
        boot::stall(Duration::from_millis(20));
        waited += 20;
    }
    None
}

fn draw(form: &Form, status: &str) {
    with_out(|out| {
        let _ = out.clear();
        let _ = out.set_color(Color::Yellow, Color::Black);
        let _ = out.output_string(uefi::cstr16!("scruple-os setup\r\n"));
        let _ = out.set_color(Color::LightGray, Color::Black);
        let _ = out.output_string(uefi::cstr16!("Up/Down move, Enter edit, Space toggle, S save and start, R reset, Esc start without saving\r\n\r\n"));
        for (i, row) in form.rows().iter().enumerate() {
            let selected = i == form.selected();
            let editing = form.editing() == Some(i);
            let value = if editing { alloc::format!("{}_", form.buffer()) } else { form.value(i) };
            let line = alloc::format!("{} {:<34} {}\r\n", if selected { ">" } else { " " }, row.label, value);
            let _ = out.set_color(if selected { Color::White } else { Color::LightGray }, if editing { Color::Blue } else { Color::Black });
            print_str(out, &line);
        }
        let _ = out.set_color(Color::LightGray, Color::Black);
        print_str(out, "\r\n");
        print_str(out, status);
    });
}

fn print_str(out: &mut uefi::proto::console::text::Output, s: &str) {
    let mut buf = alloc::vec::Vec::with_capacity(s.len() + 1);
    for c in s.chars() {
        let mut b = [0u16; 2];
        for u in c.encode_utf16(&mut b) {
            buf.push(*u);
        }
    }
    buf.push(0);
    if let Ok(cs) = uefi::CStr16::from_u16_with_nul(&buf) {
        let _ = out.output_string(cs);
    }
}

pub enum Outcome {
    Save(Config),
    StartAsIs,
    Reset,
}

pub fn run(start: &Config) -> Outcome {
    let mut form = Form::new(start);
    let mut status = String::new();
    loop {
        draw(&form, &status);
        let key = loop {
            if let Some(k) = wait_for_key(250) {
                break k;
            }
        };
        status.clear();
        if form.editing().is_some() {
            match key {
                Key::Printable(c) => {
                    let code = u16::from(c);
                    if code == ENTER {
                        match form.commit() {
                            Ok(()) => {}
                            Err(e) => status = alloc::format!("not saved: {e}"),
                        }
                    } else if code == BACKSPACE {
                        form.backspace();
                    } else {
                        let mut s = String::new();
                        s.push(char::from(c));
                        form.type_text(&s);
                    }
                }
                Key::Special(ScanCode::ESCAPE) => form.cancel_edit(),
                Key::Special(ScanCode::DELETE) => form.clear_edit(),
                _ => {}
            }
            continue;
        }
        match key {
            Key::Special(ScanCode::UP) => form.up(),
            Key::Special(ScanCode::DOWN) => form.down(),
            Key::Special(ScanCode::ESCAPE) => return Outcome::StartAsIs,
            Key::Printable(c) => {
                let code = u16::from(c);
                let ch = char::from(c).to_ascii_lowercase();
                if code == ENTER {
                    let i = form.selected();
                    if form.rows()[i].toggle {
                        form.toggle(i);
                    } else {
                        form.begin_edit(i);
                    }
                } else if ch == ' ' {
                    let i = form.selected();
                    if form.rows()[i].toggle {
                        form.toggle(i);
                    }
                } else if ch == 's' {
                    match form.config() {
                        Ok(c) => match store::save(&c) {
                            Ok(()) => return Outcome::Save(c),
                            Err(e) => status = alloc::format!("save failed: {e}"),
                        },
                        Err(e) => status = alloc::format!("cannot save: {e}"),
                    }
                } else if ch == 'r' {
                    return Outcome::Reset;
                }
            }
            _ => {}
        }
        let _ = ESC;
    }
}

pub fn prompt_for_setup(seconds: u64) -> bool {
    with_out(|out| {
        print_str(out, &alloc::format!("press S for setup, starting in {seconds} s\r\n"));
    });
    let mut left = seconds * 1000;
    while left > 0 {
        if let Some(Key::Printable(c)) = read_key() {
            if char::from(c).eq_ignore_ascii_case(&'s') {
                return true;
            }
        }
        boot::stall(Duration::from_millis(50));
        left = left.saturating_sub(50);
    }
    false
}
