pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as i64;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn unix_seconds(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8, tz_minutes: Option<i16>) -> u64 {
    let days = days_from_civil(year as i64, month as u32, day as u32);
    let local = days * 86_400 + hour as i64 * 3_600 + minute as i64 * 60 + second as i64;
    let utc = local - tz_minutes.unwrap_or(0) as i64 * 60;
    utc.max(0) as u64
}
