use alloc::vec::Vec;
use std::string::String;

use crate::config::*;
use crate::{Cache, DatasetRef, Vm};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

fn hash_with(key: &[u8], input: &[u8]) -> String {
    let cache = Cache::new(key);
    let mut vm = Vm::new(DatasetRef::Light(&cache));
    hex(&vm.hash(input))
}

#[test]
fn cache_words_match_reference() {
    let cache = Cache::new(b"test key 000");
    assert_eq!(cache.word(0), 0x191e0e1d23c02186);
    assert_eq!(cache.word(1568413), 0xf1b62fe6210bf8b1);
    assert_eq!(cache.word(33554431), 0x1f47f056d05cd99b);
}

#[test]
fn reciprocals_match_reference() {
    use crate::superscalar::reciprocal;
    assert_eq!(reciprocal(65537), 18446462603027742720);
    assert_eq!(reciprocal(15000001), 10316166306300415204);
    assert_eq!(reciprocal(3845182035), 10302264209224146340);
    assert_eq!(reciprocal(0xffffffff), 9223372039002259456);
}

#[test]
fn dataset_items_match_reference() {
    let cache = Cache::new(b"test key 000");
    assert_eq!(cache.dataset_item(0)[0], 0x680588a85ae222db);
    assert_eq!(cache.dataset_item(10_000_000)[0], 0x7943a1f6186ffb72);
    assert_eq!(cache.dataset_item(20_000_000)[0], 0x9035244d718095e1);
    assert_eq!(cache.dataset_item(30_000_000)[0], 0x145a5091f7853099);
}

#[test]
fn hashes_match_official_vectors() {
    let cache = Cache::new(b"test key 000");
    let mut vm = Vm::new(DatasetRef::Light(&cache));
    assert_eq!(
        hex(&vm.hash(b"This is a test")),
        "639183aae1bf4c9a35884cb46b09cad9175f04efd7684e7262a0ac1c2f0b4e3f"
    );
    assert_eq!(
        hex(&vm.hash(b"Lorem ipsum dolor sit amet")),
        "300a0adb47603dedb42228ccb2b211104f4da45af709cd7547cd049e9489c969"
    );
    assert_eq!(
        hex(&vm.hash(b"sed do eiusmod tempor incididunt ut labore et dolore magna aliqua")),
        "c36d4ed4191e617309867ed66a443be4075014e2b061bcdaf9ce7b721d2b77a8"
    );
    assert_eq!(
        hash_with(b"test key 001", b"sed do eiusmod tempor incididunt ut labore et dolore magna aliqua"),
        "e9ff4503201c0c2cca26d285c93ae883f9b1d30c9eb240b820756f2d5a7905fc"
    );
    let input = unhex("0b0b98bea7e805e0010a2126d287a2a0cc833d312cb786385a7c2f9de69d25537f584a9bc9977b00000000666fd8753bf61a8631f12984e3fd44f4014eca629276817b56f32e9b68bd82f416");
    assert_eq!(
        hash_with(b"test key 001", &input),
        "c56414121acda1713c2f2a819d8ae38aed7c80c35c2a769298d34f03833cd5f1"
    );
}

#[test]
fn isub_r_edge_case_vector() {
    let mut key = unhex("7797373ea4633194640bf8d8c3b66724d6aa7bd2dc20e009df2f8f1710abe8");
    key.push(0);
    let input = unhex("1010e1eaf8cf067b37b5f0ee031ab23ed1755e090a3af4415830145853e2be3e1f6821fed84dae58d00e00da5214d6c1f2d0622e0abd51f9373d04e0b0f8e6d6514d90689721c4aac5a9bb0d");
    let cache = Cache::new(&key[..31]);
    let mut vm = Vm::new(DatasetRef::Light(&cache));
    assert_eq!(
        hex(&vm.hash(&input)),
        "78af2a1864c42abce36d2e8983e13df99b2af0ce1362999af09fab004d4435a8"
    );
}

#[test]
fn matches_randomx_rs_on_scruple_headers() {
    use randomx_rs::{RandomXCache, RandomXFlag, RandomXVM};
    let seed = [0x5au8; 32];
    let flags = RandomXFlag::get_recommended_flags();
    let rs_cache = RandomXCache::new(flags, &seed).unwrap();
    let rs_vm = RandomXVM::new(flags, Some(rs_cache), None).unwrap();

    let cache = Cache::new(&seed);
    let mut vm = Vm::new(DatasetRef::Light(&cache));
    let mut header = [0u8; BLOCK_HEADER_LEN];
    for nonce in [0u64, 1, 2, 17, 4242, u64::MAX] {
        header[NONCE_OFFSET..].copy_from_slice(&nonce.to_le_bytes());
        header[1] = nonce as u8;
        let want = rs_vm.calculate_hash(&header).unwrap();
        assert_eq!(vm.hash(&header).to_vec(), want, "nonce {nonce}");
    }
}

#[test]
fn full_dataset_path_matches_light_path() {
    let cache = Cache::new(b"test key 000");
    let mut light = Vm::new(DatasetRef::Light(&cache));
    let want = light.hash(b"This is a test");

    let mut mem = alloc::vec![0u64; (DATASET_SIZE / 8) as usize];
    for item in 0..DATASET_ITEMS {
        let line = cache.dataset_item(item);
        let base = item as usize * 8;
        mem[base..base + 8].copy_from_slice(&line);
    }
    let mut full = Vm::new(DatasetRef::Full(&mem));
    assert_eq!(full.hash(b"This is a test"), want);
}

const BLOCK_HEADER_LEN: usize = 85;
const NONCE_OFFSET: usize = 77;
