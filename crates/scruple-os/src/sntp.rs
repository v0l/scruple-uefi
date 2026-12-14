pub const PACKET_LEN: usize = 48;
const NTP_TO_UNIX_SECS: u64 = 2_208_988_800;
const ERA_SECS: u64 = 1 << 32;
const MIN_PLAUSIBLE_UNIX: u64 = 1_577_836_800;
const MAX_PLAUSIBLE_UNIX: u64 = 4_102_444_800;

#[derive(Debug, PartialEq, Eq)]
pub enum Reject {
    TooShort,
    NotServerMode,
    Unsynchronised,
    BadStratum,
    WrongOriginate,
    NoTransmitTime,
    ImplausibleTime,
}

pub fn build_request(nonce: u64) -> [u8; PACKET_LEN] {
    let mut p = [0u8; PACKET_LEN];
    p[0] = 0x23;
    p[40..48].copy_from_slice(&nonce.to_be_bytes());
    p
}

pub fn parse_response(buf: &[u8], nonce: u64) -> Result<u64, Reject> {
    if buf.len() < PACKET_LEN {
        return Err(Reject::TooShort);
    }
    let li = buf[0] >> 6;
    let mode = buf[0] & 7;
    if mode != 4 {
        return Err(Reject::NotServerMode);
    }
    if li == 3 {
        return Err(Reject::Unsynchronised);
    }
    let stratum = buf[1];
    if stratum == 0 || stratum > 15 {
        return Err(Reject::BadStratum);
    }
    if buf[24..32] != nonce.to_be_bytes() {
        return Err(Reject::WrongOriginate);
    }
    let secs = u32::from_be_bytes([buf[40], buf[41], buf[42], buf[43]]) as u64;
    let frac = u32::from_be_bytes([buf[44], buf[45], buf[46], buf[47]]) as u64;
    if secs == 0 && frac == 0 {
        return Err(Reject::NoTransmitTime);
    }
    let ntp_secs = if secs < NTP_TO_UNIX_SECS { secs + ERA_SECS } else { secs };
    let unix_secs = ntp_secs - NTP_TO_UNIX_SECS;
    if !(MIN_PLAUSIBLE_UNIX..=MAX_PLAUSIBLE_UNIX).contains(&unix_secs) {
        return Err(Reject::ImplausibleTime);
    }
    Ok(unix_secs * 1000 + (frac * 1000 >> 32))
}

pub fn offset_ms(server_unix_ms: u64, round_trip_ms: u64, local_unix_ms: u64) -> i64 {
    (server_unix_ms + round_trip_ms / 2) as i64 - local_unix_ms as i64
}

pub fn apply_offset(local_unix_secs: u64, offset_ms: i64) -> u64 {
    let ms = local_unix_secs as i64 * 1000 + offset_ms;
    (ms.max(0) / 1000) as u64
}
