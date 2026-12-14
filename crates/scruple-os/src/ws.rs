use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha1::{Digest, Sha1};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub fn handshake_request(host: &str, path: &str, key_seed: [u8; 16]) -> (Vec<u8>, String) {
    let key = STANDARD.encode(key_seed);
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    (req.into_bytes(), accept_for(&key))
}

pub fn accept_for(key: &str) -> String {
    let mut h = Sha1::new();
    h.update(key.as_bytes());
    h.update(GUID.as_bytes());
    STANDARD.encode(h.finalize())
}

pub fn handshake_response_len(buf: &[u8], expected_accept: &str) -> Option<Result<usize, ()>> {
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = core::str::from_utf8(&buf[..end]).unwrap_or("");
    let ok = head.starts_with("HTTP/1.1 101")
        && head
            .lines()
            .any(|l| l.to_ascii_lowercase().starts_with("sec-websocket-accept:") && l.contains(expected_accept));
    Some(if ok { Ok(end) } else { Err(()) })
}

pub fn encode_client_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | opcode);
    match payload.len() {
        n if n < 126 => out.push(0x80 | n as u8),
        n if n <= 0xFFFF => {
            out.push(0x80 | 126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    out
}

pub enum Frame {
    Text(String),
    Ping(Vec<u8>),
    Close,
    Invalid,
    Other,
}

const MAX_FRAME_BYTES: usize = 1 << 20;

pub fn decode_server_frame(buf: &mut Vec<u8>) -> Option<Frame> {
    if buf.len() < 2 {
        return None;
    }
    let opcode = buf[0] & 0x0F;
    let mut len = (buf[1] & 0x7F) as usize;
    let mut off = 2;
    if len == 126 {
        if buf.len() < 4 {
            return None;
        }
        len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
        off = 4;
    } else if len == 127 {
        if buf.len() < 10 {
            return None;
        }
        len = u64::from_be_bytes(buf[2..10].try_into().unwrap()) as usize;
        off = 10;
    }
    if len > MAX_FRAME_BYTES {
        buf.clear();
        return Some(Frame::Invalid);
    }
    if buf.len() < off + len {
        return None;
    }
    let payload: Vec<u8> = buf[off..off + len].to_vec();
    buf.drain(..off + len);
    Some(match opcode {
        0x1 => Frame::Text(String::from_utf8_lossy(&payload).into_owned()),
        0x8 => Frame::Close,
        0x9 => Frame::Ping(payload),
        _ => Frame::Other,
    })
}