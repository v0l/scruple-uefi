use alloc::vec::Vec;
use blake2::{Blake2b512, Digest};

pub struct Blake2Generator {
    data: [u8; 64],
    index: usize,
}

impl Blake2Generator {
    pub fn new(seed: &[u8], nonce: u32) -> Self {
        let mut data = [0u8; 64];
        let n = seed.len().min(60);
        data[..n].copy_from_slice(&seed[..n]);
        data[60..64].copy_from_slice(&nonce.to_le_bytes());
        Self { data, index: 64 }
    }

    fn check(&mut self, need: usize) {
        if self.index + need > 64 {
            let h = Blake2b512::digest(self.data);
            self.data.copy_from_slice(&h);
            self.index = 0;
        }
    }

    pub fn byte(&mut self) -> u8 {
        self.check(1);
        let b = self.data[self.index];
        self.index += 1;
        b
    }

    pub fn u32(&mut self) -> u32 {
        self.check(4);
        let v = u32::from_le_bytes(self.data[self.index..self.index + 4].try_into().unwrap());
        self.index += 4;
        v
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum SsType {
    ISubR = 0,
    IXorR = 1,
    IAddRs = 2,
    IMulR = 3,
    IRorC = 4,
    IAddC7 = 5,
    IXorC7 = 6,
    IAddC8 = 7,
    IXorC8 = 8,
    IAddC9 = 9,
    IXorC9 = 10,
    IMulhR = 11,
    ISmulhR = 12,
    IMulRcp = 13,
    Invalid = -1,
}

impl SsType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::ISubR,
            1 => Self::IXorR,
            2 => Self::IAddRs,
            3 => Self::IMulR,
            4 => Self::IRorC,
            5 => Self::IAddC7,
            6 => Self::IXorC7,
            7 => Self::IAddC8,
            8 => Self::IXorC8,
            9 => Self::IAddC9,
            10 => Self::IXorC9,
            11 => Self::IMulhR,
            12 => Self::ISmulhR,
            13 => Self::IMulRcp,
            _ => Self::Invalid,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Instr {
    pub opcode: u8,
    pub dst: u8,
    pub src: u8,
    pub modv: u8,
    pub imm32: u32,
}

impl Instr {
    pub fn from_bytes(b: &[u8]) -> Self {
        Self {
            opcode: b[0],
            dst: b[1],
            src: b[2],
            modv: b[3],
            imm32: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
        }
    }
    pub fn mod_mem(&self) -> u32 {
        (self.modv % 4) as u32
    }
    pub fn mod_shift(&self) -> u32 {
        ((self.modv >> 2) % 4) as u32
    }
    pub fn mod_cond(&self) -> u32 {
        (self.modv >> 4) as u32
    }
}

pub struct SuperscalarProgram {
    pub instrs: Vec<Instr>,
    pub address_reg: usize,
}

pub fn reciprocal(divisor: u32) -> u64 {
    let p2exp63: u64 = 1 << 63;
    let q = p2exp63 / divisor as u64;
    let r = p2exp63 % divisor as u64;
    let shift = 64 - (divisor as u64).leading_zeros();
    (q << shift) + ((r << shift) / divisor as u64)
}

pub fn is_zero_or_pow2(x: u64) -> bool {
    x & x.wrapping_sub(1) == 0
}

const P0: u8 = 1;
const P1: u8 = 2;
const P5: u8 = 4;
const P01: u8 = P0 | P1;
const P05: u8 = P0 | P5;
const P015: u8 = P0 | P1 | P5;

#[derive(Clone, Copy)]
struct MacroOp {
    size: i32,
    latency: i32,
    uop1: u8,
    uop2: u8,
    dependent: bool,
}

impl MacroOp {
    const fn new(size: i32, latency: i32, uop1: u8, uop2: u8) -> Self {
        Self { size, latency, uop1, uop2, dependent: false }
    }
    fn simple(&self) -> bool {
        self.uop2 == 0
    }
    fn eliminated(&self) -> bool {
        self.uop1 == 0
    }
}

const ADD_RR: MacroOp = MacroOp::new(3, 1, P015, 0);
const SUB_RR: MacroOp = MacroOp::new(3, 1, P015, 0);
const XOR_RR: MacroOp = MacroOp::new(3, 1, P015, 0);
const IMUL_R1: MacroOp = MacroOp::new(3, 4, P1, P5);
const MUL_R: MacroOp = MacroOp::new(3, 4, P1, P5);
const MOV_RR: MacroOp = MacroOp::new(3, 0, 0, 0);
const LEA_SIB: MacroOp = MacroOp::new(4, 1, P01, 0);
const IMUL_RR: MacroOp = MacroOp::new(4, 3, P1, 0);
const ROR_RI: MacroOp = MacroOp::new(4, 1, P05, 0);
const ADD_RI: MacroOp = MacroOp::new(7, 1, P015, 0);
const XOR_RI: MacroOp = MacroOp::new(7, 1, P015, 0);
const MOV_RI64: MacroOp = MacroOp::new(10, 1, P015, 0);
const IMUL_RR_DEP: MacroOp = MacroOp { size: 4, latency: 3, uop1: P1, uop2: 0, dependent: true };

struct InstrInfo {
    ty: SsType,
    ops: &'static [MacroOp],
    latency: i32,
    result_op: usize,
    dst_op: usize,
    src_op: i32,
}

const OPS_ISUB: [MacroOp; 1] = [SUB_RR];
const OPS_IXOR: [MacroOp; 1] = [XOR_RR];
const OPS_IADDRS: [MacroOp; 1] = [LEA_SIB];
const OPS_IMUL: [MacroOp; 1] = [IMUL_RR];
const OPS_IROR: [MacroOp; 1] = [ROR_RI];
const OPS_ADD: [MacroOp; 1] = [ADD_RI];
const OPS_XOR: [MacroOp; 1] = [XOR_RI];
const OPS_IMULH: [MacroOp; 3] = [MOV_RR, MUL_R, MOV_RR];
const OPS_ISMULH: [MacroOp; 3] = [MOV_RR, IMUL_R1, MOV_RR];
const OPS_IMULRCP: [MacroOp; 2] = [MOV_RI64, IMUL_RR_DEP];

const fn lat(ops: &[MacroOp]) -> i32 {
    let mut i = 0;
    let mut t = 0;
    while i < ops.len() {
        t += ops[i].latency;
        i += 1;
    }
    t
}

static INFO_ISUB: InstrInfo = InstrInfo { ty: SsType::ISubR, ops: &OPS_ISUB, latency: 1, result_op: 0, dst_op: 0, src_op: 0 };
static INFO_IXOR: InstrInfo = InstrInfo { ty: SsType::IXorR, ops: &OPS_IXOR, latency: 1, result_op: 0, dst_op: 0, src_op: 0 };
static INFO_IADDRS: InstrInfo = InstrInfo { ty: SsType::IAddRs, ops: &OPS_IADDRS, latency: 1, result_op: 0, dst_op: 0, src_op: 0 };
static INFO_IMUL: InstrInfo = InstrInfo { ty: SsType::IMulR, ops: &OPS_IMUL, latency: 3, result_op: 0, dst_op: 0, src_op: 0 };
static INFO_IROR: InstrInfo = InstrInfo { ty: SsType::IRorC, ops: &OPS_IROR, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IADD7: InstrInfo = InstrInfo { ty: SsType::IAddC7, ops: &OPS_ADD, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IXOR7: InstrInfo = InstrInfo { ty: SsType::IXorC7, ops: &OPS_XOR, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IADD8: InstrInfo = InstrInfo { ty: SsType::IAddC8, ops: &OPS_ADD, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IXOR8: InstrInfo = InstrInfo { ty: SsType::IXorC8, ops: &OPS_XOR, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IADD9: InstrInfo = InstrInfo { ty: SsType::IAddC9, ops: &OPS_ADD, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IXOR9: InstrInfo = InstrInfo { ty: SsType::IXorC9, ops: &OPS_XOR, latency: 1, result_op: 0, dst_op: 0, src_op: -1 };
static INFO_IMULH: InstrInfo = InstrInfo { ty: SsType::IMulhR, ops: &OPS_IMULH, latency: lat(&OPS_IMULH), result_op: 1, dst_op: 0, src_op: 1 };
static INFO_ISMULH: InstrInfo = InstrInfo { ty: SsType::ISmulhR, ops: &OPS_ISMULH, latency: lat(&OPS_ISMULH), result_op: 1, dst_op: 0, src_op: 1 };
static INFO_IMULRCP: InstrInfo = InstrInfo { ty: SsType::IMulRcp, ops: &OPS_IMULRCP, latency: lat(&OPS_IMULRCP), result_op: 1, dst_op: 1, src_op: -1 };
static INFO_NOP: InstrInfo = InstrInfo { ty: SsType::Invalid, ops: &[], latency: 0, result_op: 0, dst_op: 0, src_op: 0 };

impl InstrInfo {
    fn size(&self) -> usize {
        self.ops.len()
    }
    fn _unused(&self) -> i32 {
        self.latency
    }
}

const BUF0: &[i32] = &[4, 8, 4];
const BUF1: &[i32] = &[7, 3, 3, 3];
const BUF2: &[i32] = &[3, 7, 3, 3];
const BUF3: &[i32] = &[4, 9, 3];
const BUF4: &[i32] = &[4, 4, 4, 4];
const BUF5: &[i32] = &[3, 3, 10];

#[derive(Clone, Copy)]
struct DecoderBuffer {
    index: i32,
    counts: &'static [i32],
}

const DB484: DecoderBuffer = DecoderBuffer { index: 0, counts: BUF0 };
const DB7333: DecoderBuffer = DecoderBuffer { index: 1, counts: BUF1 };
const DB3733: DecoderBuffer = DecoderBuffer { index: 2, counts: BUF2 };
const DB493: DecoderBuffer = DecoderBuffer { index: 3, counts: BUF3 };
const DB4444: DecoderBuffer = DecoderBuffer { index: 4, counts: BUF4 };
const DB3310: DecoderBuffer = DecoderBuffer { index: 5, counts: BUF5 };
const DB_DEFAULT: DecoderBuffer = DecoderBuffer { index: -1, counts: &[] };
const DEFAULT_BUFFERS: [DecoderBuffer; 4] = [DB484, DB7333, DB3733, DB493];

impl DecoderBuffer {
    fn fetch_next(&self, ty: SsType, cycle: i32, mul_count: i32, gen: &mut Blake2Generator) -> DecoderBuffer {
        if ty == SsType::IMulhR || ty == SsType::ISmulhR {
            return DB3310;
        }
        if mul_count < cycle + 1 {
            return DB4444;
        }
        if ty == SsType::IMulRcp {
            return if gen.byte() & 1 != 0 { DB484 } else { DB493 };
        }
        DEFAULT_BUFFERS[(gen.byte() & 3) as usize]
    }
}

#[derive(Clone, Copy)]
struct RegInfo {
    latency: i32,
    last_group: SsType,
    last_par: i32,
}

impl RegInfo {
    const fn new() -> Self {
        Self { latency: 0, last_group: SsType::Invalid, last_par: -1 }
    }
}

fn select_register(avail: &[usize], gen: &mut Blake2Generator) -> Option<usize> {
    if avail.is_empty() {
        return None;
    }
    let idx = if avail.len() > 1 { (gen.u32() as usize) % avail.len() } else { 0 };
    Some(avail[idx])
}

fn is_mul(t: SsType) -> bool {
    matches!(t, SsType::IMulR | SsType::IMulhR | SsType::ISmulhR | SsType::IMulRcp)
}

struct SsInstr {
    info: &'static InstrInfo,
    src: i32,
    dst: i32,
    modv: u8,
    imm32: u32,
    group: SsType,
    group_par: i32,
    can_reuse: bool,
    group_par_is_source: bool,
}

impl SsInstr {
    fn null() -> Self {
        Self { info: &INFO_NOP, src: -1, dst: -1, modv: 0, imm32: 0, group: SsType::Invalid, group_par: -1, can_reuse: false, group_par_is_source: false }
    }

    fn ty(&self) -> SsType {
        self.info.ty
    }

    fn create_for_slot(&mut self, gen: &mut Blake2Generator, slot: i32, fetch_type: i32, is_last: bool) {
        let info: &'static InstrInfo = match slot {
            3 => {
                if is_last {
                    [&INFO_ISUB, &INFO_IXOR, &INFO_IMULH, &INFO_ISMULH][(gen.byte() & 3) as usize]
                } else {
                    [&INFO_ISUB, &INFO_IXOR][(gen.byte() & 1) as usize]
                }
            }
            4 => {
                if fetch_type == 4 && !is_last {
                    &INFO_IMUL
                } else {
                    [&INFO_IROR, &INFO_IADDRS][(gen.byte() & 1) as usize]
                }
            }
            7 => [&INFO_IXOR7, &INFO_IADD7][(gen.byte() & 1) as usize],
            8 => [&INFO_IXOR8, &INFO_IADD8][(gen.byte() & 1) as usize],
            9 => [&INFO_IXOR9, &INFO_IADD9][(gen.byte() & 1) as usize],
            10 => &INFO_IMULRCP,
            _ => unreachable!(),
        };
        self.create(info, gen);
    }

    fn create(&mut self, info: &'static InstrInfo, gen: &mut Blake2Generator) {
        self.info = info;
        self.src = -1;
        self.dst = -1;
        self.can_reuse = false;
        self.group_par_is_source = false;
        match info.ty {
            SsType::ISubR => {
                self.modv = 0;
                self.imm32 = 0;
                self.group = SsType::IAddRs;
                self.group_par_is_source = true;
            }
            SsType::IXorR => {
                self.modv = 0;
                self.imm32 = 0;
                self.group = SsType::IXorR;
                self.group_par_is_source = true;
            }
            SsType::IAddRs => {
                self.modv = gen.byte();
                self.imm32 = 0;
                self.group = SsType::IAddRs;
                self.group_par_is_source = true;
            }
            SsType::IMulR => {
                self.modv = 0;
                self.imm32 = 0;
                self.group = SsType::IMulR;
                self.group_par_is_source = true;
            }
            SsType::IRorC => {
                self.modv = 0;
                loop {
                    self.imm32 = (gen.byte() & 63) as u32;
                    if self.imm32 != 0 {
                        break;
                    }
                }
                self.group = SsType::IRorC;
                self.group_par = -1;
            }
            SsType::IAddC7 | SsType::IAddC8 | SsType::IAddC9 => {
                self.modv = 0;
                self.imm32 = gen.u32();
                self.group = SsType::IAddC7;
                self.group_par = -1;
            }
            SsType::IXorC7 | SsType::IXorC8 | SsType::IXorC9 => {
                self.modv = 0;
                self.imm32 = gen.u32();
                self.group = SsType::IXorC7;
                self.group_par = -1;
            }
            SsType::IMulhR => {
                self.can_reuse = true;
                self.modv = 0;
                self.imm32 = 0;
                self.group = SsType::IMulhR;
                self.group_par = gen.u32() as i32;
            }
            SsType::ISmulhR => {
                self.can_reuse = true;
                self.modv = 0;
                self.imm32 = 0;
                self.group = SsType::ISmulhR;
                self.group_par = gen.u32() as i32;
            }
            SsType::IMulRcp => {
                self.modv = 0;
                loop {
                    self.imm32 = gen.u32();
                    if !is_zero_or_pow2(self.imm32 as u64) {
                        break;
                    }
                }
                self.group = SsType::IMulRcp;
                self.group_par = -1;
            }
            SsType::Invalid => {}
        }
    }

    fn select_destination(&mut self, cycle: i32, allow_chained_mul: bool, regs: &[RegInfo; 8], gen: &mut Blake2Generator) -> bool {
        let mut avail = [0usize; 8];
        let mut n = 0;
        for i in 0..8usize {
            if regs[i].latency <= cycle
                && (self.can_reuse || i as i32 != self.src)
                && (allow_chained_mul || self.group != SsType::IMulR || regs[i].last_group != SsType::IMulR)
                && (regs[i].last_group != self.group || regs[i].last_par != self.group_par)
                && (self.info.ty != SsType::IAddRs || i != crate::config::REGISTER_NEEDS_DISPLACEMENT)
            {
                avail[n] = i;
                n += 1;
            }
        }
        match select_register(&avail[..n], gen) {
            Some(r) => {
                self.dst = r as i32;
                true
            }
            None => false,
        }
    }

    fn select_source(&mut self, cycle: i32, regs: &[RegInfo; 8], gen: &mut Blake2Generator) -> bool {
        let mut avail = [0usize; 8];
        let mut n = 0;
        for i in 0..8usize {
            if regs[i].latency <= cycle {
                avail[n] = i;
                n += 1;
            }
        }
        if n == 2 && self.info.ty == SsType::IAddRs {
            let d = crate::config::REGISTER_NEEDS_DISPLACEMENT;
            if avail[0] == d || avail[1] == d {
                self.src = d as i32;
                self.group_par = d as i32;
                return true;
            }
        }
        match select_register(&avail[..n], gen) {
            Some(r) => {
                self.src = r as i32;
                if self.group_par_is_source {
                    self.group_par = self.src;
                }
                true
            }
            None => false,
        }
    }

    fn to_instr(&self) -> Instr {
        Instr {
            opcode: self.info.ty as i32 as u8,
            dst: self.dst as u8,
            src: if self.src >= 0 { self.src as u8 } else { self.dst as u8 },
            modv: self.modv,
            imm32: self.imm32,
        }
    }
}

const CYCLE_MAP_SIZE: usize = crate::config::SUPERSCALAR_LATENCY + 4;
const LOOK_FORWARD_CYCLES: i32 = 4;
const MAX_THROWAWAY_COUNT: i32 = 256;

type PortBusy = [[u8; 3]; CYCLE_MAP_SIZE];

fn schedule_uop(uop: u8, port_busy: &mut PortBusy, mut cycle: usize, commit: bool) -> i32 {
    while cycle < CYCLE_MAP_SIZE {
        if uop & P5 != 0 && port_busy[cycle][2] == 0 {
            if commit {
                port_busy[cycle][2] = uop;
            }
            return cycle as i32;
        }
        if uop & P0 != 0 && port_busy[cycle][0] == 0 {
            if commit {
                port_busy[cycle][0] = uop;
            }
            return cycle as i32;
        }
        if uop & P1 != 0 && port_busy[cycle][1] == 0 {
            if commit {
                port_busy[cycle][1] = uop;
            }
            return cycle as i32;
        }
        cycle += 1;
    }
    -1
}

fn schedule_mop(mop: &MacroOp, port_busy: &mut PortBusy, mut cycle: i32, dep_cycle: i32, commit: bool) -> i32 {
    if mop.dependent {
        cycle = cycle.max(dep_cycle);
    }
    if mop.eliminated() {
        return cycle;
    }
    if mop.simple() {
        return schedule_uop(mop.uop1, port_busy, cycle as usize, commit);
    }
    let mut c = cycle as usize;
    while c < CYCLE_MAP_SIZE {
        let c1 = schedule_uop(mop.uop1, port_busy, c, false);
        let c2 = schedule_uop(mop.uop2, port_busy, c, false);
        if c1 >= 0 && c1 == c2 {
            if commit {
                schedule_uop(mop.uop1, port_busy, c1 as usize, true);
                schedule_uop(mop.uop2, port_busy, c2 as usize, true);
            }
            return c1;
        }
        c += 1;
    }
    -1
}

pub fn generate_superscalar(gen: &mut Blake2Generator) -> SuperscalarProgram {
    use crate::config::{SUPERSCALAR_LATENCY, SUPERSCALAR_MAX_SIZE};
    let mut port_busy: PortBusy = [[0; 3]; CYCLE_MAP_SIZE];
    let mut registers = [RegInfo::new(); 8];
    let mut decode_buffer = DB_DEFAULT;
    let mut current = SsInstr::null();
    let mut macro_op_index: usize = 0;
    let mut cycle: i32 = 0;
    let mut dep_cycle: i32 = 0;
    let mut retire_cycle: i32 = 0;
    let mut ports_saturated = false;
    let mut program_size: usize = 0;
    let mut mul_count: i32 = 0;
    let mut throw_away_count: i32 = 0;
    let mut instrs: Vec<Instr> = Vec::with_capacity(SUPERSCALAR_MAX_SIZE);

    let mut decode_cycle: i32 = 0;
    while (decode_cycle as usize) < SUPERSCALAR_LATENCY && !ports_saturated && program_size < SUPERSCALAR_MAX_SIZE {
        decode_buffer = decode_buffer.fetch_next(current.ty(), decode_cycle, mul_count, gen);
        let mut buffer_index: usize = 0;
        while buffer_index < decode_buffer.counts.len() {
            let top_cycle = cycle;
            if macro_op_index >= current.info.size() {
                if ports_saturated || program_size >= SUPERSCALAR_MAX_SIZE {
                    break;
                }
                current.create_for_slot(
                    gen,
                    decode_buffer.counts[buffer_index],
                    decode_buffer.index,
                    decode_buffer.counts.len() == buffer_index + 1,
                );
                macro_op_index = 0;
            }
            let mop = current.info.ops[macro_op_index];
            let mut schedule_cycle = schedule_mop(&mop, &mut port_busy, cycle, dep_cycle, false);
            if schedule_cycle < 0 {
                ports_saturated = true;
                break;
            }
            if macro_op_index as i32 == current.info.src_op {
                let mut forward = 0;
                while forward < LOOK_FORWARD_CYCLES && !current.select_source(schedule_cycle, &registers, gen) {
                    schedule_cycle += 1;
                    cycle += 1;
                    forward += 1;
                }
                if forward == LOOK_FORWARD_CYCLES {
                    if throw_away_count < MAX_THROWAWAY_COUNT {
                        throw_away_count += 1;
                        macro_op_index = current.info.size();
                        continue;
                    }
                    current = SsInstr::null();
                    break;
                }
            }
            if macro_op_index == current.info.dst_op {
                let mut forward = 0;
                while forward < LOOK_FORWARD_CYCLES
                    && !current.select_destination(schedule_cycle, throw_away_count > 0, &registers, gen)
                {
                    schedule_cycle += 1;
                    cycle += 1;
                    forward += 1;
                }
                if forward == LOOK_FORWARD_CYCLES {
                    if throw_away_count < MAX_THROWAWAY_COUNT {
                        throw_away_count += 1;
                        macro_op_index = current.info.size();
                        continue;
                    }
                    current = SsInstr::null();
                    break;
                }
            }
            throw_away_count = 0;
            schedule_cycle = schedule_mop(&mop, &mut port_busy, schedule_cycle, schedule_cycle, true);
            if schedule_cycle < 0 {
                ports_saturated = true;
                break;
            }
            dep_cycle = schedule_cycle + mop.latency;
            if macro_op_index == current.info.result_op {
                let dst = current.dst as usize;
                retire_cycle = dep_cycle;
                registers[dst].latency = retire_cycle;
                registers[dst].last_group = current.group;
                registers[dst].last_par = current.group_par;
            }
            buffer_index += 1;
            macro_op_index += 1;
            if schedule_cycle as usize >= SUPERSCALAR_LATENCY {
                ports_saturated = true;
            }
            cycle = top_cycle;
            if macro_op_index >= current.info.size() {
                instrs.push(current.to_instr());
                program_size += 1;
                if is_mul(current.ty()) {
                    mul_count += 1;
                }
            }
        }
        cycle += 1;
        decode_cycle += 1;
    }

    let mut asic = [0i32; 8];
    for ins in instrs.iter() {
        let lat_dst = asic[ins.dst as usize] + 1;
        let lat_src = if ins.dst != ins.src { asic[ins.src as usize] + 1 } else { 0 };
        asic[ins.dst as usize] = lat_dst.max(lat_src);
    }
    let mut asic_max = 0;
    let mut address_reg = 0;
    for i in 0..8 {
        if asic[i] > asic_max {
            asic_max = asic[i];
            address_reg = i;
        }
    }
    SuperscalarProgram { instrs, address_reg }
}

pub fn execute_superscalar(r: &mut [u64; 8], prog: &SuperscalarProgram, rcp: &[u64]) {
    for ins in prog.instrs.iter() {
        let d = ins.dst as usize;
        let s = ins.src as usize;
        match SsType::from_u8(ins.opcode) {
            SsType::ISubR => r[d] = r[d].wrapping_sub(r[s]),
            SsType::IXorR => r[d] ^= r[s],
            SsType::IAddRs => r[d] = r[d].wrapping_add(r[s] << ins.mod_shift()),
            SsType::IMulR => r[d] = r[d].wrapping_mul(r[s]),
            SsType::IRorC => r[d] = r[d].rotate_right(ins.imm32),
            SsType::IAddC7 | SsType::IAddC8 | SsType::IAddC9 => {
                r[d] = r[d].wrapping_add(ins.imm32 as i32 as i64 as u64)
            }
            SsType::IXorC7 | SsType::IXorC8 | SsType::IXorC9 => r[d] ^= ins.imm32 as i32 as i64 as u64,
            SsType::IMulhR => r[d] = ((r[d] as u128 * r[s] as u128) >> 64) as u64,
            SsType::ISmulhR => r[d] = (((r[d] as i64 as i128) * (r[s] as i64 as i128)) >> 64) as u64,
            SsType::IMulRcp => r[d] = r[d].wrapping_mul(rcp[ins.imm32 as usize]),
            _ => {}
        }
    }
}
