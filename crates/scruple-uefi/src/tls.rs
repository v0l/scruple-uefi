use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use rustls::client::UnbufferedClientConnection;
use rustls::pki_types::{ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, UnbufferedStatus};
use rustls::{ClientConfig, RootCertStore};

#[derive(Debug)]
pub struct FixedClock(pub fn() -> u64);

fn rdrand_fill(buf: &mut [u8]) -> Result<(), getrandom::Error> {
    for chunk in buf.chunks_mut(8) {
        let mut value: Option<u64> = None;
        for _ in 0..16 {
            let r: u64;
            let ok: u8;
            unsafe {
                core::arch::asm!("rdrand {r}", "setc {ok}", r = out(reg) r, ok = out(reg_byte) ok);
            }
            if ok != 0 {
                value = Some(r);
                break;
            }
        }
        match value {
            Some(v) => chunk.copy_from_slice(&v.to_le_bytes()[..chunk.len()]),
            None => return Err(getrandom::Error::UNSUPPORTED),
        }
    }
    Ok(())
}

getrandom::register_custom_getrandom!(rdrand_fill);

impl TimeProvider for FixedClock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(Duration::from_secs((self.0)())))
    }
}

pub fn client_config(clock: fn() -> u64, extra_roots: &[Vec<u8>]) -> Result<Arc<ClientConfig>, rustls::Error> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for der in extra_roots {
        roots
            .add(rustls::pki_types::CertificateDer::from(der.clone()))
            .map_err(|_| rustls::Error::General(alloc::string::String::from("bad root certificate")))?;
    }
    let provider = Arc::new(rustls_rustcrypto::provider());
    let cfg = ClientConfig::builder_with_details(provider, Arc::new(FixedClock(clock)))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

pub struct TlsStream {
    conn: UnbufferedClientConnection,
    incoming: Vec<u8>,
    outgoing: Vec<u8>,
    plaintext: Vec<u8>,
    pending_app: Vec<u8>,
    established: bool,
    closed: bool,
    failed: Option<alloc::string::String>,
}

impl TlsStream {
    pub fn new(config: Arc<ClientConfig>, server_name: &str) -> Result<Self, alloc::string::String> {
        let name = ServerName::try_from(alloc::string::String::from(server_name))
            .map_err(|e| alloc::format!("bad server name: {e:?}"))?;
        let conn = UnbufferedClientConnection::new(config, name).map_err(|e| alloc::format!("{e}"))?;
        let mut s = Self {
            conn,
            incoming: Vec::new(),
            outgoing: Vec::new(),
            plaintext: Vec::new(),
            pending_app: Vec::new(),
            established: false,
            closed: false,
            failed: None,
        };
        s.drive();
        Ok(s)
    }

    pub fn is_established(&self) -> bool {
        self.established
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn error(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.incoming.extend_from_slice(bytes);
        self.drive();
    }

    pub fn send(&mut self, bytes: &[u8]) {
        self.pending_app.extend_from_slice(bytes);
        self.drive();
    }

    pub fn take_outgoing(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.outgoing)
    }

    pub fn take_plaintext(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.plaintext)
    }

    pub fn close(&mut self) {
        let mut buf = vec![0u8; 64];
        loop {
            let UnbufferedStatus { mut state, discard } = self.conn.process_tls_records(&mut self.incoming);
            let mut progressed = false;
            match state.as_mut() {
                Ok(ConnectionState::WriteTraffic(w)) => {
                    if let Ok(n) = w.queue_close_notify(&mut buf) {
                        self.outgoing.extend_from_slice(&buf[..n]);
                    }
                }
                Ok(ConnectionState::EncodeTlsData(_)) | Ok(ConnectionState::TransmitTlsData(_)) => progressed = true,
                _ => {}
            }
            drop(state);
            self.incoming.drain(..discard);
            if !progressed {
                break;
            }
            self.drive();
        }
        self.closed = true;
    }

    fn drive(&mut self) {
        if self.failed.is_some() {
            return;
        }
        loop {
            let UnbufferedStatus { mut state, discard } = self.conn.process_tls_records(&mut self.incoming);
            let mut again = false;
            match state.as_mut() {
                Ok(ConnectionState::ReadTraffic(rt)) => {
                    while let Some(rec) = rt.next_record() {
                        match rec {
                            Ok(r) => {
                                self.plaintext.extend_from_slice(r.payload);
                                again = true;
                            }
                            Err(e) => {
                                self.failed = Some(alloc::format!("{e}"));
                                break;
                            }
                        }
                    }
                }
                Ok(ConnectionState::EncodeTlsData(enc)) => {
                    let mut tmp = vec![0u8; 16 * 1024];
                    loop {
                        match enc.encode(&mut tmp) {
                            Ok(n) => {
                                self.outgoing.extend_from_slice(&tmp[..n]);
                                break;
                            }
                            Err(EncodeError::InsufficientSize(sz)) => tmp.resize(sz.required_size, 0),
                            Err(EncodeError::AlreadyEncoded) => break,
                        }
                    }
                    again = true;
                }
                Ok(ConnectionState::TransmitTlsData(tx)) => {
                    if let Some(mut w) = tx.may_encrypt_app_data() {
                        self.established = true;
                        again |= Self::flush_app(&mut self.pending_app, &mut self.outgoing, &mut w);
                    }
                    tx_done(state);
                    self.incoming.drain(..discard);
                    continue;
                }
                Ok(ConnectionState::WriteTraffic(w)) => {
                    self.established = true;
                    again |= Self::flush_app(&mut self.pending_app, &mut self.outgoing, w);
                }
                Ok(ConnectionState::PeerClosed) | Ok(ConnectionState::Closed) => {
                    self.closed = true;
                }
                Ok(ConnectionState::BlockedHandshake) => {}
                Ok(_) => {}
                Err(e) => {
                    self.failed = Some(alloc::format!("{e}"));
                }
            }
            drop(state);
            self.incoming.drain(..discard);
            if !again && discard == 0 {
                break;
            }
            if self.failed.is_some() || self.closed {
                break;
            }
        }
    }

    fn flush_app(
        pending: &mut Vec<u8>,
        outgoing: &mut Vec<u8>,
        w: &mut rustls::unbuffered::WriteTraffic<'_, rustls::client::ClientConnectionData>,
    ) -> bool {
        if pending.is_empty() {
            return false;
        }
        let mut tmp = vec![0u8; pending.len() + 64];
        loop {
            match w.encrypt(pending, &mut tmp) {
                Ok(n) => {
                    outgoing.extend_from_slice(&tmp[..n]);
                    pending.clear();
                    return true;
                }
                Err(EncryptError::InsufficientSize(sz)) => tmp.resize(sz.required_size, 0),
                Err(EncryptError::EncryptExhausted) => return false,
            }
        }
    }
}

fn tx_done<'c, 'i, D>(state: Result<ConnectionState<'c, 'i, D>, rustls::Error>) {
    if let Ok(ConnectionState::TransmitTlsData(tx)) = state {
        tx.done();
    }
}
