use core::arch::x86_64::*;

fn key(a: u32, b: u32, c: u32, d: u32) -> __m128i {
    unsafe { _mm_set_epi32(a as i32, b as i32, c as i32, d as i32) }
}

pub fn has_aes() -> bool {
    let r = core::arch::x86_64::__cpuid(1);
    r.ecx & (1 << 25) != 0
}

pub fn fill_aes_1rx4(state: &mut [u8; 64], out: &mut [u8]) {
    assert!(out.len() % 64 == 0);
    unsafe {
        let k0 = key(0xb4f44917, 0xdbb5552b, 0x62716609, 0x6daca553);
        let k1 = key(0x0da1dc4e, 0x1725d378, 0x846a710d, 0x6d7caf07);
        let k2 = key(0x3e20e345, 0xf4c0794f, 0x9f947ec6, 0x3f1262f1);
        let k3 = key(0x49169154, 0x16314c88, 0xb1ba317c, 0x6aef8135);
        let p = state.as_mut_ptr() as *mut __m128i;
        let mut s0 = _mm_loadu_si128(p);
        let mut s1 = _mm_loadu_si128(p.add(1));
        let mut s2 = _mm_loadu_si128(p.add(2));
        let mut s3 = _mm_loadu_si128(p.add(3));
        let mut o = out.as_mut_ptr() as *mut __m128i;
        let end = out.as_mut_ptr().add(out.len()) as *mut __m128i;
        while o < end {
            s0 = _mm_aesdec_si128(s0, k0);
            s1 = _mm_aesenc_si128(s1, k1);
            s2 = _mm_aesdec_si128(s2, k2);
            s3 = _mm_aesenc_si128(s3, k3);
            _mm_storeu_si128(o, s0);
            _mm_storeu_si128(o.add(1), s1);
            _mm_storeu_si128(o.add(2), s2);
            _mm_storeu_si128(o.add(3), s3);
            o = o.add(4);
        }
        _mm_storeu_si128(p, s0);
        _mm_storeu_si128(p.add(1), s1);
        _mm_storeu_si128(p.add(2), s2);
        _mm_storeu_si128(p.add(3), s3);
    }
}

pub fn fill_aes_4rx4(state: &[u8; 64], out: &mut [u8]) {
    assert!(out.len() % 64 == 0);
    unsafe {
        let k0 = key(0x99e5d23f, 0x2f546d2b, 0xd1833ddb, 0x6421aadd);
        let k1 = key(0xa5dfcde5, 0x06f79d53, 0xb6913f55, 0xb20e3450);
        let k2 = key(0x171c02bf, 0x0aa4679f, 0x515e7baf, 0x5c3ed904);
        let k3 = key(0xd8ded291, 0xcd673785, 0xe78f5d08, 0x85623763);
        let k4 = key(0x229effb4, 0x3d518b6d, 0xe3d6a7a6, 0xb5826f73);
        let k5 = key(0xb272b7d2, 0xe9024d4e, 0x9c10b3d9, 0xc7566bf3);
        let k6 = key(0xf63befa7, 0x2ba9660a, 0xf765a38b, 0xf273c9e7);
        let k7 = key(0xc0b0762d, 0x0c06d1fd, 0x915839de, 0x7a7cd609);
        let p = state.as_ptr() as *const __m128i;
        let mut s0 = _mm_loadu_si128(p);
        let mut s1 = _mm_loadu_si128(p.add(1));
        let mut s2 = _mm_loadu_si128(p.add(2));
        let mut s3 = _mm_loadu_si128(p.add(3));
        let mut o = out.as_mut_ptr() as *mut __m128i;
        let end = out.as_mut_ptr().add(out.len()) as *mut __m128i;
        while o < end {
            s0 = _mm_aesdec_si128(s0, k0);
            s1 = _mm_aesenc_si128(s1, k0);
            s2 = _mm_aesdec_si128(s2, k4);
            s3 = _mm_aesenc_si128(s3, k4);
            s0 = _mm_aesdec_si128(s0, k1);
            s1 = _mm_aesenc_si128(s1, k1);
            s2 = _mm_aesdec_si128(s2, k5);
            s3 = _mm_aesenc_si128(s3, k5);
            s0 = _mm_aesdec_si128(s0, k2);
            s1 = _mm_aesenc_si128(s1, k2);
            s2 = _mm_aesdec_si128(s2, k6);
            s3 = _mm_aesenc_si128(s3, k6);
            s0 = _mm_aesdec_si128(s0, k3);
            s1 = _mm_aesenc_si128(s1, k3);
            s2 = _mm_aesdec_si128(s2, k7);
            s3 = _mm_aesenc_si128(s3, k7);
            _mm_storeu_si128(o, s0);
            _mm_storeu_si128(o.add(1), s1);
            _mm_storeu_si128(o.add(2), s2);
            _mm_storeu_si128(o.add(3), s3);
            o = o.add(4);
        }
    }
}

pub fn hash_aes_1rx4(input: &[u8]) -> [u8; 64] {
    assert!(input.len() % 64 == 0);
    unsafe {
        let mut s0 = key(0xd7983aad, 0xcc82db47, 0x9fa856de, 0x92b52c0d);
        let mut s1 = key(0xace78057, 0xf59e125a, 0x15c7b798, 0x338d996e);
        let mut s2 = key(0xe8a07ce4, 0x5079506b, 0xae62c7d0, 0x6a770017);
        let mut s3 = key(0x7e994948, 0x79a10005, 0x07ad828d, 0x630a240c);
        let mut p = input.as_ptr() as *const __m128i;
        let end = input.as_ptr().add(input.len()) as *const __m128i;
        while p < end {
            s0 = _mm_aesenc_si128(s0, _mm_loadu_si128(p));
            s1 = _mm_aesdec_si128(s1, _mm_loadu_si128(p.add(1)));
            s2 = _mm_aesenc_si128(s2, _mm_loadu_si128(p.add(2)));
            s3 = _mm_aesdec_si128(s3, _mm_loadu_si128(p.add(3)));
            p = p.add(4);
        }
        let x0 = key(0x06890201, 0x90dc56bf, 0x8b24949f, 0xf6fa8389);
        let x1 = key(0xed18f99b, 0xee1043c6, 0x51f4e03c, 0x61b263d1);
        s0 = _mm_aesenc_si128(s0, x0);
        s1 = _mm_aesdec_si128(s1, x0);
        s2 = _mm_aesenc_si128(s2, x0);
        s3 = _mm_aesdec_si128(s3, x0);
        s0 = _mm_aesenc_si128(s0, x1);
        s1 = _mm_aesdec_si128(s1, x1);
        s2 = _mm_aesenc_si128(s2, x1);
        s3 = _mm_aesdec_si128(s3, x1);
        let mut out = [0u8; 64];
        let o = out.as_mut_ptr() as *mut __m128i;
        _mm_storeu_si128(o, s0);
        _mm_storeu_si128(o.add(1), s1);
        _mm_storeu_si128(o.add(2), s2);
        _mm_storeu_si128(o.add(3), s3);
        out
    }
}
