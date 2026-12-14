use alloc::vec;
use alloc::vec::Vec;

use argon2::{Algorithm, Argon2, Block, Params, Version};

use crate::config::*;
use crate::superscalar::{
    execute_superscalar, generate_superscalar, reciprocal, Blake2Generator, SsType, SuperscalarProgram,
};

pub struct Cache {
    pub memory: Vec<Block>,
    pub programs: Vec<SuperscalarProgram>,
    pub reciprocals: Vec<u64>,
    pub key: Vec<u8>,
}

impl Cache {
    pub fn new(key: &[u8]) -> Self {
        let params = Params::new(ARGON_MEMORY_KIB, ARGON_ITERATIONS, 1, None).expect("argon params");
        let argon = Argon2::new(Algorithm::Argon2d, Version::V0x13, params);
        let mut memory = vec![Block::default(); ARGON_MEMORY_KIB as usize];
        argon.fill_memory(key, ARGON_SALT, &mut memory).expect("argon fill");

        let mut gen = Blake2Generator::new(key, 0);
        let mut programs = Vec::with_capacity(CACHE_ACCESSES);
        let mut reciprocals = Vec::new();
        for _ in 0..CACHE_ACCESSES {
            let mut prog = generate_superscalar(&mut gen);
            for ins in prog.instrs.iter_mut() {
                if SsType::from_u8(ins.opcode) == SsType::IMulRcp {
                    let rcp = reciprocal(ins.imm32);
                    ins.imm32 = reciprocals.len() as u32;
                    reciprocals.push(rcp);
                }
            }
            programs.push(prog);
        }
        Self { memory, programs, reciprocals, key: key.to_vec() }
    }

    pub fn word(&self, i: usize) -> u64 {
        self.memory[i / 128].as_ref()[i % 128]
    }

    fn line(&self, index: usize) -> &[u64] {
        let block = &self.memory[index / 16];
        let off = (index % 16) * 8;
        &block.as_ref()[off..off + 8]
    }

    pub fn dataset_item(&self, item: u64) -> [u64; 8] {
        const MUL0: u64 = 6364136223846793005;
        const ADD: [u64; 7] = [
            9298411001130361340,
            12065312585734608966,
            9306329213124626780,
            5281919268842080866,
            10536153434571861004,
            3398623926847679864,
            9549104520008361294,
        ];
        let mut r = [0u64; 8];
        r[0] = (item.wrapping_add(1)).wrapping_mul(MUL0);
        for i in 0..7 {
            r[i + 1] = r[0] ^ ADD[i];
        }
        let mut register_value = item;
        let mask = (CACHE_SIZE / CACHE_LINE - 1) as u64;
        for prog in self.programs.iter() {
            let line = self.line((register_value & mask) as usize);
            execute_superscalar(&mut r, prog, &self.reciprocals);
            for q in 0..8 {
                r[q] ^= line[q];
            }
            register_value = r[prog.address_reg];
        }
        r
    }
}
