use core::arch::asm;

pub fn set_mxcsr(v: u32) {
    unsafe {
        asm!("ldmxcsr [{0}]", in(reg) &v, options(nostack, readonly));
    }
}

pub fn get_mxcsr() -> u32 {
    let mut v: u32 = 0;
    unsafe {
        asm!("stmxcsr [{0}]", in(reg) &mut v, options(nostack));
    }
    v
}

pub type F128 = [u64; 2];

macro_rules! binop {
    ($name:ident, $ins:literal) => {
        #[inline(always)]
        pub fn $name(a: &mut F128, b: &F128) {
            unsafe {
                asm!(
                    "movups xmm0, [{a}]",
                    concat!($ins, " xmm0, [{b}]"),
                    "movups [{a}], xmm0",
                    a = in(reg) a.as_mut_ptr(),
                    b = in(reg) b.as_ptr(),
                    out("xmm0") _,
                    options(nostack)
                );
            }
        }
    };
}

binop!(addpd, "addpd");
binop!(subpd, "subpd");
binop!(mulpd, "mulpd");
binop!(divpd, "divpd");

#[inline(always)]
pub fn sqrtpd(a: &mut F128) {
    unsafe {
        asm!(
            "movups xmm0, [{a}]",
            "sqrtpd xmm0, xmm0",
            "movups [{a}], xmm0",
            a = in(reg) a.as_mut_ptr(),
            out("xmm0") _,
            options(nostack)
        );
    }
}
