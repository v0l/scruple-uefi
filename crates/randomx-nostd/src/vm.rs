use alloc::vec;
use alloc::vec::Vec;

use blake2::digest::{Update, VariableOutput};
use blake2::{Blake2b512, Blake2bVar, Digest};

use crate::aes;
use crate::cache::Cache;
use crate::config::*;
use crate::fp::{self, F128};
use crate::superscalar::Instr;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Op {
    IAddRs,
    IAddM,
    ISubR,
    ISubM,
    IMulR,
    IMulM,
    IMulhR,
    IMulhM,
    ISmulhR,
    ISmulhM,
    INegR,
    IXorR,
    IXorM,
    IRorR,
    IRolR,
    ISwapR,
    FSwapR,
    FAddR,
    FAddM,
    FSubR,
    FSubM,
    FScalR,
    FMulR,
    FDivM,
    FSqrtR,
    CBranch,
    CFround,
    IStore,
    Nop,
}

#[derive(Clone, Copy)]
struct Ibc {
    op: Op,
    dst: u8,
    src: u8,
    src_is_imm: bool,
    src_is_zero: bool,
    imm: u64,
    shift: u32,
    target: i32,
    mem_mask: u32,
}

impl Ibc {
    const NOP: Ibc = Ibc {
        op: Op::Nop,
        dst: 0,
        src: 0,
        src_is_imm: false,
        src_is_zero: false,
        imm: 0,
        shift: 0,
        target: 0,
        mem_mask: 0,
    };
}

const fn ceil_table() -> [u32; 30] {
    let f = [
        FREQ_IADD_RS, FREQ_IADD_M, FREQ_ISUB_R, FREQ_ISUB_M, FREQ_IMUL_R, FREQ_IMUL_M, FREQ_IMULH_R,
        FREQ_IMULH_M, FREQ_ISMULH_R, FREQ_ISMULH_M, FREQ_IMUL_RCP, FREQ_INEG_R, FREQ_IXOR_R, FREQ_IXOR_M,
        FREQ_IROR_R, FREQ_IROL_R, FREQ_ISWAP_R, FREQ_FSWAP_R, FREQ_FADD_R, FREQ_FADD_M, FREQ_FSUB_R,
        FREQ_FSUB_M, FREQ_FSCAL_R, FREQ_FMUL_R, FREQ_FDIV_M, FREQ_FSQRT_R, FREQ_CBRANCH, FREQ_CFROUND,
        FREQ_ISTORE, FREQ_NOP,
    ];
    let mut out = [0u32; 30];
    let mut acc = 0;
    let mut i = 0;
    while i < 30 {
        acc += f[i];
        out[i] = acc;
        i += 1;
    }
    out
}

const CEIL: [u32; 30] = ceil_table();

fn sext(x: u32) -> u64 {
    x as i32 as i64 as u64
}

fn small_positive_float_bits(entropy: u64) -> u64 {
    let mut exponent = entropy >> 59;
    let mantissa = entropy & MANTISSA_MASK;
    exponent += EXPONENT_BIAS;
    exponent &= EXPONENT_MASK;
    exponent <<= MANTISSA_SIZE;
    exponent | mantissa
}

fn static_exponent(entropy: u64) -> u64 {
    let mut exponent = CONST_EXPONENT_BITS;
    exponent |= (entropy >> (64 - STATIC_EXPONENT_BITS)) << DYNAMIC_EXPONENT_BITS;
    exponent << MANTISSA_SIZE
}

fn float_mask(entropy: u64) -> u64 {
    const MASK22: u64 = (1u64 << 22) - 1;
    (entropy & MASK22) | static_exponent(entropy)
}

pub enum DatasetRef<'a> {
    Light(&'a Cache),
    Full(&'a [u64]),
}

pub struct Vm<'a> {
    dataset: DatasetRef<'a>,
    scratchpad: Vec<u8>,
    r: [u64; 8],
    f: [F128; 4],
    e: [F128; 4],
    a: [F128; 4],
    prog_buf: Vec<u8>,
    bytecode: Vec<Ibc>,
    e_mask: [u64; 2],
    read_reg: [usize; 4],
    dataset_offset: u64,
    ma: u32,
    mx: u32,
}

impl<'a> Vm<'a> {
    pub fn new(dataset: DatasetRef<'a>) -> Self {
        assert!(aes::has_aes(), "AES-NI is required");
        Self {
            dataset,
            scratchpad: vec![0u8; SCRATCHPAD_L3],
            r: [0; 8],
            f: [[0; 2]; 4],
            e: [[0; 2]; 4],
            a: [[0; 2]; 4],
            prog_buf: vec![0u8; 128 + PROGRAM_SIZE * 8],
            bytecode: vec![Ibc::NOP; PROGRAM_SIZE],
            e_mask: [0; 2],
            read_reg: [0; 4],
            dataset_offset: 0,
            ma: 0,
            mx: 0,
        }
    }

    pub fn hash(&mut self, input: &[u8]) -> [u8; 32] {
        let saved = fp::get_mxcsr();
        let out = self.hash_inner(input);
        fp::set_mxcsr(saved);
        out
    }

    fn hash_inner(&mut self, input: &[u8]) -> [u8; 32] {
        let mut temp: [u8; 64] = Blake2b512::digest(input).into();
        aes::fill_aes_1rx4(&mut temp, &mut self.scratchpad);
        fp::set_mxcsr(MXCSR_DEFAULT);
        for _ in 0..PROGRAM_COUNT - 1 {
            self.run(&temp);
            temp = Blake2b512::digest(self.register_file()).into();
        }
        self.run(&temp);
        let a_hash = aes::hash_aes_1rx4(&self.scratchpad);
        for i in 0..4 {
            self.a[i] = [
                u64::from_le_bytes(a_hash[i * 16..i * 16 + 8].try_into().unwrap()),
                u64::from_le_bytes(a_hash[i * 16 + 8..i * 16 + 16].try_into().unwrap()),
            ];
        }
        let mut h = Blake2bVar::new(32).unwrap();
        h.update(&self.register_file());
        let mut out = [0u8; 32];
        h.finalize_variable(&mut out).unwrap();
        out
    }

    fn register_file(&self) -> [u8; 256] {
        let mut b = [0u8; 256];
        for i in 0..8 {
            b[i * 8..i * 8 + 8].copy_from_slice(&self.r[i].to_le_bytes());
        }
        let mut off = 64;
        for group in [&self.f, &self.e, &self.a] {
            for v in group.iter() {
                b[off..off + 8].copy_from_slice(&v[0].to_le_bytes());
                b[off + 8..off + 16].copy_from_slice(&v[1].to_le_bytes());
                off += 16;
            }
        }
        b
    }

    fn entropy(&self, i: usize) -> u64 {
        u64::from_le_bytes(self.prog_buf[i * 8..i * 8 + 8].try_into().unwrap())
    }

    fn run(&mut self, seed: &[u8; 64]) {
        aes::fill_aes_4rx4(seed, &mut self.prog_buf);
        self.initialize();
        self.execute();
    }

    fn initialize(&mut self) {
        for i in 0..4 {
            self.a[i] = [
                small_positive_float_bits(self.entropy(2 * i)),
                small_positive_float_bits(self.entropy(2 * i + 1)),
            ];
        }
        self.ma = (self.entropy(8) & CACHE_LINE_ALIGN_MASK as u64) as u32;
        self.mx = self.entropy(10) as u32;
        let mut ar = self.entropy(12);
        self.read_reg[0] = (ar & 1) as usize;
        ar >>= 1;
        self.read_reg[1] = 2 + (ar & 1) as usize;
        ar >>= 1;
        self.read_reg[2] = 4 + (ar & 1) as usize;
        ar >>= 1;
        self.read_reg[3] = 6 + (ar & 1) as usize;
        self.dataset_offset = (self.entropy(13) % (DATASET_EXTRA_ITEMS + 1)) * CACHE_LINE as u64;
        self.e_mask = [float_mask(self.entropy(14)), float_mask(self.entropy(15))];
    }

    fn compile(&mut self) {
        let mut usage = [-1i32; 8];
        for i in 0..PROGRAM_SIZE {
            let ins = Instr::from_bytes(&self.prog_buf[128 + i * 8..128 + i * 8 + 8]);
            self.bytecode[i] = compile_instr(&ins, i as i32, &mut usage);
        }
    }

    fn load64(&self, off: usize) -> u64 {
        unsafe { (self.scratchpad.as_ptr().add(off) as *const u64).read_unaligned() }
    }

    fn store64(&mut self, off: usize, v: u64) {
        unsafe { (self.scratchpad.as_mut_ptr().add(off) as *mut u64).write_unaligned(v) }
    }

    fn cvt(&self, off: usize) -> F128 {
        let lo = unsafe { (self.scratchpad.as_ptr().add(off) as *const i32).read_unaligned() };
        let hi = unsafe { (self.scratchpad.as_ptr().add(off + 4) as *const i32).read_unaligned() };
        [(lo as f64).to_bits(), (hi as f64).to_bits()]
    }

    fn mask_exp_mantissa(&self, x: F128) -> F128 {
        [
            (x[0] & DYNAMIC_MANTISSA_MASK) | self.e_mask[0],
            (x[1] & DYNAMIC_MANTISSA_MASK) | self.e_mask[1],
        ]
    }

    fn dataset_read(&mut self, address: u64) {
        match &self.dataset {
            DatasetRef::Light(cache) => {
                let item = cache.dataset_item(address / CACHE_LINE as u64);
                for q in 0..8 {
                    self.r[q] ^= item[q];
                }
            }
            DatasetRef::Full(mem) => {
                let base = (address / 8) as usize;
                for q in 0..8 {
                    self.r[q] ^= mem[base + q];
                }
            }
        }
    }

    fn execute(&mut self) {
        self.compile();
        self.r = [0; 8];
        let mut sp_addr0 = self.mx;
        let mut sp_addr1 = self.ma;
        for _ in 0..PROGRAM_ITERATIONS {
            let sp_mix = self.r[self.read_reg[0]] ^ self.r[self.read_reg[1]];
            sp_addr0 ^= sp_mix as u32;
            sp_addr0 &= SCRATCHPAD_L3_MASK64;
            sp_addr1 ^= (sp_mix >> 32) as u32;
            sp_addr1 &= SCRATCHPAD_L3_MASK64;
            for i in 0..8 {
                self.r[i] ^= self.load64(sp_addr0 as usize + 8 * i);
            }
            for i in 0..4 {
                self.f[i] = self.cvt(sp_addr1 as usize + 8 * i);
            }
            for i in 0..4 {
                let v = self.cvt(sp_addr1 as usize + 8 * (4 + i));
                self.e[i] = self.mask_exp_mantissa(v);
            }
            self.execute_bytecode();
            self.mx ^= (self.r[self.read_reg[2]] ^ self.r[self.read_reg[3]]) as u32;
            self.mx &= CACHE_LINE_ALIGN_MASK;
            self.dataset_read(self.dataset_offset + self.ma as u64);
            core::mem::swap(&mut self.mx, &mut self.ma);
            for i in 0..8 {
                self.store64(sp_addr1 as usize + 8 * i, self.r[i]);
            }
            for i in 0..4 {
                self.f[i][0] ^= self.e[i][0];
                self.f[i][1] ^= self.e[i][1];
            }
            for i in 0..4 {
                self.store64(sp_addr0 as usize + 16 * i, self.f[i][0]);
                self.store64(sp_addr0 as usize + 16 * i + 8, self.f[i][1]);
            }
            sp_addr0 = 0;
            sp_addr1 = 0;
        }
    }

    fn src_value(&self, ibc: &Ibc) -> u64 {
        if ibc.src_is_imm {
            ibc.imm
        } else if ibc.src_is_zero {
            0
        } else {
            self.r[ibc.src as usize]
        }
    }

    fn mem_addr(&self, ibc: &Ibc) -> usize {
        (self.src_value(ibc).wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize
    }

    fn execute_bytecode(&mut self) {
        let mut pc: i32 = 0;
        while (pc as usize) < PROGRAM_SIZE {
            let ibc = self.bytecode[pc as usize];
            let d = ibc.dst as usize;
            match ibc.op {
                Op::IAddRs => {
                    let s = self.r[ibc.src as usize];
                    self.r[d] = self.r[d].wrapping_add((s << ibc.shift).wrapping_add(ibc.imm));
                }
                Op::IAddM => {
                    let v = self.load64(self.mem_addr(&ibc));
                    self.r[d] = self.r[d].wrapping_add(v);
                }
                Op::ISubR => {
                    let s = self.src_value(&ibc);
                    self.r[d] = self.r[d].wrapping_sub(s);
                }
                Op::ISubM => {
                    let v = self.load64(self.mem_addr(&ibc));
                    self.r[d] = self.r[d].wrapping_sub(v);
                }
                Op::IMulR => {
                    let s = self.src_value(&ibc);
                    self.r[d] = self.r[d].wrapping_mul(s);
                }
                Op::IMulM => {
                    let v = self.load64(self.mem_addr(&ibc));
                    self.r[d] = self.r[d].wrapping_mul(v);
                }
                Op::IMulhR => {
                    let s = self.r[ibc.src as usize];
                    self.r[d] = ((self.r[d] as u128 * s as u128) >> 64) as u64;
                }
                Op::IMulhM => {
                    let v = self.load64(self.mem_addr(&ibc));
                    self.r[d] = ((self.r[d] as u128 * v as u128) >> 64) as u64;
                }
                Op::ISmulhR => {
                    let s = self.r[ibc.src as usize] as i64 as i128;
                    self.r[d] = (((self.r[d] as i64 as i128) * s) >> 64) as u64;
                }
                Op::ISmulhM => {
                    let v = self.load64(self.mem_addr(&ibc)) as i64 as i128;
                    self.r[d] = (((self.r[d] as i64 as i128) * v) >> 64) as u64;
                }
                Op::INegR => self.r[d] = (!self.r[d]).wrapping_add(1),
                Op::IXorR => {
                    let s = self.src_value(&ibc);
                    self.r[d] ^= s;
                }
                Op::IXorM => {
                    let v = self.load64(self.mem_addr(&ibc));
                    self.r[d] ^= v;
                }
                Op::IRorR => {
                    let s = self.src_value(&ibc);
                    self.r[d] = self.r[d].rotate_right((s & 63) as u32);
                }
                Op::IRolR => {
                    let s = self.src_value(&ibc);
                    self.r[d] = self.r[d].rotate_left((s & 63) as u32);
                }
                Op::ISwapR => {
                    let s = ibc.src as usize;
                    self.r.swap(d, s);
                }
                Op::FSwapR => {
                    let v = if d < 4 { &mut self.f[d] } else { &mut self.e[d - 4] };
                    v.swap(0, 1);
                }
                Op::FAddR => {
                    let s = self.a[ibc.src as usize];
                    fp::addpd(&mut self.f[d], &s);
                }
                Op::FAddM => {
                    let v = self.cvt(self.mem_addr(&ibc));
                    fp::addpd(&mut self.f[d], &v);
                }
                Op::FSubR => {
                    let s = self.a[ibc.src as usize];
                    fp::subpd(&mut self.f[d], &s);
                }
                Op::FSubM => {
                    let v = self.cvt(self.mem_addr(&ibc));
                    fp::subpd(&mut self.f[d], &v);
                }
                Op::FScalR => {
                    self.f[d][0] ^= 0x80F0000000000000;
                    self.f[d][1] ^= 0x80F0000000000000;
                }
                Op::FMulR => {
                    let s = self.a[ibc.src as usize];
                    fp::mulpd(&mut self.e[d], &s);
                }
                Op::FDivM => {
                    let raw = self.cvt(self.mem_addr(&ibc));
                    let v = self.mask_exp_mantissa(raw);
                    fp::divpd(&mut self.e[d], &v);
                }
                Op::FSqrtR => fp::sqrtpd(&mut self.e[d]),
                Op::CBranch => {
                    self.r[d] = self.r[d].wrapping_add(ibc.imm);
                    if (self.r[d] & ibc.mem_mask as u64) == 0 {
                        pc = ibc.target;
                    }
                }
                Op::CFround => {
                    let mode = self.r[ibc.src as usize].rotate_right(ibc.imm as u32) % 4;
                    fp::set_mxcsr(MXCSR_DEFAULT | ((mode as u32) << 13));
                }
                Op::IStore => {
                    let addr = (self.r[d].wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                    self.store64(addr, self.r[ibc.src as usize]);
                }
                Op::Nop => {}
            }
            pc += 1;
        }
    }
}

fn mem_mask_for(ins: &Instr) -> u32 {
    if ins.mod_mem() != 0 {
        SCRATCHPAD_L1_MASK
    } else {
        SCRATCHPAD_L2_MASK
    }
}

fn compile_instr(ins: &Instr, i: i32, usage: &mut [i32; 8]) -> Ibc {
    let opcode = ins.opcode as u32;
    let dst = (ins.dst % 8) as usize;
    let src = (ins.src % 8) as usize;
    let mut ibc = Ibc::NOP;
    ibc.dst = dst as u8;
    ibc.src = src as u8;

    let m_variant = |ibc: &mut Ibc| {
        ibc.imm = sext(ins.imm32);
        if src != dst {
            ibc.mem_mask = mem_mask_for(ins);
        } else {
            ibc.src_is_zero = true;
            ibc.mem_mask = SCRATCHPAD_L3_MASK;
        }
    };
    let r_variant_imm = |ibc: &mut Ibc, signext: bool| {
        if src == dst {
            ibc.src_is_imm = true;
            ibc.imm = if signext { sext(ins.imm32) } else { ins.imm32 as u64 };
        }
    };

    if opcode < CEIL[0] {
        ibc.op = Op::IAddRs;
        ibc.shift = ins.mod_shift();
        ibc.imm = if dst != REGISTER_NEEDS_DISPLACEMENT { 0 } else { sext(ins.imm32) };
        usage[dst] = i;
    } else if opcode < CEIL[1] {
        ibc.op = Op::IAddM;
        m_variant(&mut ibc);
        usage[dst] = i;
    } else if opcode < CEIL[2] {
        ibc.op = Op::ISubR;
        r_variant_imm(&mut ibc, true);
        usage[dst] = i;
    } else if opcode < CEIL[3] {
        ibc.op = Op::ISubM;
        m_variant(&mut ibc);
        usage[dst] = i;
    } else if opcode < CEIL[4] {
        ibc.op = Op::IMulR;
        r_variant_imm(&mut ibc, true);
        usage[dst] = i;
    } else if opcode < CEIL[5] {
        ibc.op = Op::IMulM;
        m_variant(&mut ibc);
        usage[dst] = i;
    } else if opcode < CEIL[6] {
        ibc.op = Op::IMulhR;
        usage[dst] = i;
    } else if opcode < CEIL[7] {
        ibc.op = Op::IMulhM;
        m_variant(&mut ibc);
        usage[dst] = i;
    } else if opcode < CEIL[8] {
        ibc.op = Op::ISmulhR;
        usage[dst] = i;
    } else if opcode < CEIL[9] {
        ibc.op = Op::ISmulhM;
        m_variant(&mut ibc);
        usage[dst] = i;
    } else if opcode < CEIL[10] {
        let divisor = ins.imm32;
        if !crate::superscalar::is_zero_or_pow2(divisor as u64) {
            ibc.op = Op::IMulR;
            ibc.src_is_imm = true;
            ibc.imm = crate::superscalar::reciprocal(divisor);
            usage[dst] = i;
        }
    } else if opcode < CEIL[11] {
        ibc.op = Op::INegR;
        usage[dst] = i;
    } else if opcode < CEIL[12] {
        ibc.op = Op::IXorR;
        r_variant_imm(&mut ibc, true);
        usage[dst] = i;
    } else if opcode < CEIL[13] {
        ibc.op = Op::IXorM;
        m_variant(&mut ibc);
        usage[dst] = i;
    } else if opcode < CEIL[14] {
        ibc.op = Op::IRorR;
        r_variant_imm(&mut ibc, false);
        usage[dst] = i;
    } else if opcode < CEIL[15] {
        ibc.op = Op::IRolR;
        r_variant_imm(&mut ibc, false);
        usage[dst] = i;
    } else if opcode < CEIL[16] {
        if src != dst {
            ibc.op = Op::ISwapR;
            usage[dst] = i;
            usage[src] = i;
        }
    } else if opcode < CEIL[17] {
        ibc.op = Op::FSwapR;
    } else if opcode < CEIL[18] {
        ibc.op = Op::FAddR;
        ibc.dst = (ins.dst % 4) as u8;
        ibc.src = (ins.src % 4) as u8;
    } else if opcode < CEIL[19] {
        ibc.op = Op::FAddM;
        ibc.dst = (ins.dst % 4) as u8;
        ibc.mem_mask = mem_mask_for(ins);
        ibc.imm = sext(ins.imm32);
    } else if opcode < CEIL[20] {
        ibc.op = Op::FSubR;
        ibc.dst = (ins.dst % 4) as u8;
        ibc.src = (ins.src % 4) as u8;
    } else if opcode < CEIL[21] {
        ibc.op = Op::FSubM;
        ibc.dst = (ins.dst % 4) as u8;
        ibc.mem_mask = mem_mask_for(ins);
        ibc.imm = sext(ins.imm32);
    } else if opcode < CEIL[22] {
        ibc.op = Op::FScalR;
        ibc.dst = (ins.dst % 4) as u8;
    } else if opcode < CEIL[23] {
        ibc.op = Op::FMulR;
        ibc.dst = (ins.dst % 4) as u8;
        ibc.src = (ins.src % 4) as u8;
    } else if opcode < CEIL[24] {
        ibc.op = Op::FDivM;
        ibc.dst = (ins.dst % 4) as u8;
        ibc.mem_mask = mem_mask_for(ins);
        ibc.imm = sext(ins.imm32);
    } else if opcode < CEIL[25] {
        ibc.op = Op::FSqrtR;
        ibc.dst = (ins.dst % 4) as u8;
    } else if opcode < CEIL[26] {
        ibc.op = Op::CBranch;
        ibc.target = usage[dst];
        let shift = ins.mod_cond() + JUMP_OFFSET;
        let mut imm = sext(ins.imm32) | (1u64 << shift);
        if JUMP_OFFSET > 0 || shift > 0 {
            imm &= !(1u64 << (shift - 1));
        }
        ibc.imm = imm;
        ibc.mem_mask = CONDITION_MASK << shift;
        for u in usage.iter_mut() {
            *u = i;
        }
    } else if opcode < CEIL[27] {
        ibc.op = Op::CFround;
        ibc.imm = (ins.imm32 & 63) as u64;
    } else if opcode < CEIL[28] {
        ibc.op = Op::IStore;
        ibc.imm = sext(ins.imm32);
        ibc.mem_mask = if ins.mod_cond() < STORE_L3_CONDITION {
            mem_mask_for(ins)
        } else {
            SCRATCHPAD_L3_MASK
        };
    }
    ibc
}
