pub type U256 = [u8; 32];

pub fn bits_to_target(bits: u32) -> Option<U256> {
    let exp = (bits >> 24) as usize;
    let mant = bits & 0x00ff_ffff;
    if exp == 0 || exp > 32 || mant == 0 || mant & 0x0080_0000 != 0 {
        return None;
    }
    let mut out = [0u8; 32];
    let start = 32usize.saturating_sub(exp);
    let m = [(mant >> 16) as u8, (mant >> 8) as u8, mant as u8];
    for (i, b) in m.iter().enumerate() {
        if start + i < 32 {
            out[start + i] = *b;
        }
    }
    Some(out)
}

pub fn difficulty_to_target(difficulty: u64) -> U256 {
    if difficulty <= 1 {
        return [0xff; 32];
    }
    let mut out = [0u8; 32];
    let mut rem: u128 = 0;
    for i in 0..32 {
        rem = (rem << 8) | 0xff;
        out[i] = (rem / difficulty as u128) as u8;
        rem %= difficulty as u128;
    }
    out
}

pub fn effective_share_target(difficulty: u64, target_bits: u32) -> Option<U256> {
    let net = bits_to_target(target_bits)?;
    Some(difficulty_to_target(difficulty.max(1)).max(net))
}
