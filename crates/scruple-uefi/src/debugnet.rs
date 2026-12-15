use alloc::string::String;
use alloc::vec::Vec;

use smoltcp::iface::{SocketHandle, SocketSet};
use smoltcp::socket::tcp;

use crate::conf::{self, Config};
use crate::debugsrv::{self, Access, Method, Parsed, Request, Route, Sender};

const IDLE_TIMEOUT_MS: u64 = 15_000;

pub enum Pending {
    Restart(Config),
    Reboot,
}

enum State {
    Listening,
    Reading(Vec<u8>),
    Sending(Sender),
}

pub struct DebugServer {
    handle: SocketHandle,
    port: u16,
    state: State,
    since_ms: u64,
    current: Config,
    pending: Option<Pending>,
    response_queued: bool,
}

impl DebugServer {
    pub fn new(sockets: &mut SocketSet<'static>, port: u16, current: Config) -> DebugServer {
        let socket = tcp::Socket::new(
            tcp::SocketBuffer::new(alloc::vec![0u8; 4096]),
            tcp::SocketBuffer::new(alloc::vec![0u8; 16 * 1024]),
        );
        let handle = sockets.add(socket);
        let mut s = DebugServer { handle, port, state: State::Listening, since_ms: 0, current, pending: None, response_queued: false };
        s.listen(sockets);
        s
    }

    pub fn take_pending(&mut self) -> Option<Pending> {
        self.pending.take()
    }

    pub fn flushed(&self, sockets: &mut SocketSet<'static>) -> bool {
        let sock = sockets.get_mut::<tcp::Socket>(self.handle);
        self.response_queued && sock.send_queue() == 0
    }

    fn respond(&mut self, req: &Request) -> Sender {
        let route = debugsrv::route(&req.path);
        if debugsrv::access(&req.method, &route) == Access::WrongMethod {
            return text_response(405, String::from("method not allowed\n"));
        }
        match (&req.method, &route) {
            (Method::Post, Route::SafeClear) => {
                crate::say!("debug: safe mode record cleared over http, restarting the miner");
                crate::guard::clear_disabled();
                self.pending = Some(Pending::Restart(self.current.clone()));
                text_response(200, String::from("cleared, restarting the miner\n"))
            }
            (_, Route::Safe) => {
                let list = crate::guard::disabled_features();
                text_response(200, if list.is_empty() { String::from("none\n") } else { alloc::format!("{list}\n") })
            }
            (Method::Post, Route::Reboot) => {
                crate::say!("debug: reboot requested over http");
                self.pending = Some(Pending::Reboot);
                text_response(200, String::from("rebooting\n"))
            }
            (Method::Post, Route::Config) => match conf::apply_body(&self.current, &req.body) {
                Ok(next) => match crate::store::save(&next) {
                    Ok(()) => {
                        crate::say!("debug: config written over http, restarting the miner");
                        self.current = next.clone();
                        self.pending = Some(Pending::Restart(next));
                        text_response(200, String::from("saved, restarting the miner\n"))
                    }
                    Err(e) => text_response(500, alloc::format!("could not save: {e}\n")),
                },
                Err(e) => text_response(400, alloc::format!("{e}\n")),
            },
            (_, Route::Config) => text_response(200, conf::serialize(&self.current)),
            _ => answer(&req.path, &req.query),
        }
    }

    fn listen(&mut self, sockets: &mut SocketSet<'static>) {
        let sock = sockets.get_mut::<tcp::Socket>(self.handle);
        sock.abort();
        let _ = sock.listen(self.port);
        self.state = State::Listening;
    }

    pub fn poll(&mut self, sockets: &mut SocketSet<'static>, now_ms: u64) {
        let sock = sockets.get_mut::<tcp::Socket>(self.handle);
        let state = core::mem::replace(&mut self.state, State::Listening);
        match state {
            State::Listening => {
                if sock.is_active() {
                    self.since_ms = now_ms;
                    self.state = State::Reading(Vec::new());
                } else if !sock.is_listening() {
                    self.listen(sockets);
                }
            }
            State::Reading(mut buf) => {
                if now_ms.saturating_sub(self.since_ms) > IDLE_TIMEOUT_MS || !sock.is_active() {
                    self.listen(sockets);
                    return;
                }
                if sock.can_recv() {
                    let _ = sock.recv(|d| {
                        buf.extend_from_slice(d);
                        (d.len(), ())
                    });
                }
                match debugsrv::parse_request(&buf) {
                    Parsed::Incomplete => self.state = State::Reading(buf),
                    Parsed::Refused(code) => {
                        let body = alloc::format!("{code}\n").into_bytes();
                        let mut head = debugsrv::response_head(code, "text/plain", body.len());
                        head.extend_from_slice(&body);
                        self.since_ms = now_ms;
                        self.state = State::Sending(Sender::new(alloc::vec![head]));
                    }
                    Parsed::Ready(req) => {
                        self.since_ms = now_ms;
                        let sender = self.respond(&req);
                        self.response_queued = false;
                        self.state = State::Sending(sender);
                    }
                }
            }
            State::Sending(mut sender) => {
                if now_ms.saturating_sub(self.since_ms) > IDLE_TIMEOUT_MS * 4 || !sock.is_active() {
                    self.listen(sockets);
                    return;
                }
                while sock.can_send() {
                    let room = sock.send_capacity() - sock.send_queue();
                    if room == 0 {
                        break;
                    }
                    match sender.next_chunk(room.min(4096)) {
                        Some(chunk) => {
                            let _ = sock.send_slice(&chunk);
                            self.since_ms = now_ms;
                        }
                        None => {
                            self.response_queued = true;
                            sock.close();
                            self.state = State::Listening;
                            return;
                        }
                    }
                }
                self.state = State::Sending(sender);
            }
        }
    }
}

fn text_response(status: u16, body: String) -> Sender {
    let bytes = body.into_bytes();
    Sender::new(alloc::vec![debugsrv::response_head(status, "text/plain; charset=utf-8", bytes.len()), bytes])
}

fn answer(path: &str, query: &str) -> Sender {
    match debugsrv::route(path) {
        Route::Index => {
            let (w, h) = crate::dash_run::screen_size().unwrap_or((0, 0));
            text_response(200, debugsrv::index_text(w, h))
        }
        Route::Log => {
            let n = debugsrv::line_limit(query);
            let mut text = String::new();
            let _ = crate::stats::with(|s| {
                for l in s.last_log(n) {
                    text.push_str(l);
                    text.push('\n');
                }
            });
            text_response(200, text)
        }
        Route::Screen => match crate::dash_run::capture(debugsrv::scale_step(query)) {
            Some(c) => {
                let mut parts = alloc::vec![debugsrv::response_head(200, "image/bmp", debugsrv::bmp_len(c.w, c.h)), debugsrv::bmp_header(c.w, c.h)];
                for y in 0..c.h {
                    parts.push(debugsrv::bmp_row_for_send(&c.rgb, c.w, c.h, y));
                }
                Sender::new(parts)
            }
            None => text_response(503, String::from("no screen to capture\n")),
        },
        Route::AcpiList => text_response(200, crate::acpi::listing()),
        Route::Superio => text_response(200, crate::superio_io::dump()),
        Route::Cpu => text_response(200, crate::sensors::intel_report(crate::sensors::tsc_hz())),
        Route::AcpiTable(name) => match crate::acpi::table_by_name(&name) {
            Some(bytes) => Sender::new(alloc::vec![debugsrv::response_head(200, "application/octet-stream", bytes.len()), bytes]),
            None => text_response(404, String::from("no such table\n")),
        },
        Route::Config | Route::Reboot | Route::Safe | Route::SafeClear | Route::NotFound => text_response(404, String::from("not found\n")),
    }
}
