use alloc::vec::Vec;

use smoltcp::socket::tcp;

use crate::tls::TlsStream;

pub struct Link {
    tls: Option<TlsStream>,
    out_backlog: Vec<u8>,
}

impl Link {
    pub fn plain() -> Self {
        Self { tls: None, out_backlog: Vec::new() }
    }

    pub fn tls(stream: TlsStream) -> Self {
        Self { tls: Some(stream), out_backlog: Vec::new() }
    }

    pub fn is_tls(&self) -> bool {
        self.tls.is_some()
    }

    pub fn ready(&self) -> bool {
        match &self.tls {
            Some(t) => t.is_established(),
            None => true,
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.tls.as_ref().and_then(|t| t.error())
    }

    pub fn send(&mut self, data: &[u8]) {
        match &mut self.tls {
            Some(t) => t.send(data),
            None => self.out_backlog.extend_from_slice(data),
        }
    }

    pub fn pump(&mut self, sock: &mut tcp::Socket, plaintext_in: &mut Vec<u8>) {
        if sock.can_recv() {
            let _ = sock.recv(|data| {
                match &mut self.tls {
                    Some(t) => t.feed(data),
                    None => plaintext_in.extend_from_slice(data),
                }
                (data.len(), ())
            });
        }
        if let Some(t) = &mut self.tls {
            plaintext_in.extend_from_slice(&t.take_plaintext());
            self.out_backlog.extend_from_slice(&t.take_outgoing());
        }
        if !self.out_backlog.is_empty() && sock.can_send() {
            let n = sock.send_slice(&self.out_backlog).unwrap_or(0);
            self.out_backlog.drain(..n);
        }
    }

    pub fn close(&mut self) {
        if let Some(t) = &mut self.tls {
            t.close();
            self.out_backlog.extend_from_slice(&t.take_outgoing());
        }
    }

    pub fn flushed(&self) -> bool {
        self.out_backlog.is_empty()
    }
}
