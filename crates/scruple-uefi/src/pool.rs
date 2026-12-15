use alloc::format;
use alloc::string::{String, ToString};

use serde_json::{json, Value};

use crate::miner::{
    effective_share_target, hex_decode, hex_encode, bits_to_target, target_bits, Hit, Job, HEADER_LEN,
};

pub const PROTOCOL: &str = "scruple-pool-v1";

pub fn hello(address: &str, worker: &str, hps: u64) -> String {
    json!({
        "type": "hello",
        "protocol": PROTOCOL,
        "address": address,
        "worker": worker,
        "agent": "scruple-uefi/0.2",
        "reported_hps": hps,
    })
    .to_string()
}

pub fn submit(req_id: u64, job_id: &str, hit: &Hit, hps: u64) -> String {
    json!({
        "type": "submit",
        "req_id": req_id,
        "job_id": job_id,
        "nonce": hit.nonce,
        "hash_hex": hex_encode(&hit.hash),
        "reported_hps": hps,
    })
    .to_string()
}

pub fn ping(ts: u64, hps: u64) -> String {
    json!({"type": "ping", "ts": ts, "reported_hps": hps}).to_string()
}

pub enum ServerMsg {
    Welcome { pool_name: String, network: String },
    Job { job: Job, height: u64, clean: bool },
    SetDifficulty(u64),
    ShareAck { accepted: bool, block_found: bool, reason: Option<String>, share_difficulty: Option<u64> },
    Pong,
    Error(String),
    Ignored,
}

pub fn parse(text: &str) -> Result<ServerMsg, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("bad json: {e}"))?;
    match v["type"].as_str().unwrap_or("") {
        "welcome" => {
            if v["protocol"] != PROTOCOL {
                return Err(format!("unsupported protocol {}", v["protocol"]));
            }
            Ok(ServerMsg::Welcome {
                pool_name: v["pool_name"].as_str().unwrap_or("").to_string(),
                network: v["network"].as_str().unwrap_or("").to_string(),
            })
        }
        "job" => {
            let job = parse_job(&v)?;
            Ok(ServerMsg::Job {
                job,
                height: v["height"].as_u64().unwrap_or(0),
                clean: v["clean_jobs"].as_bool().unwrap_or(false),
            })
        }
        "set_difficulty" => Ok(ServerMsg::SetDifficulty(v["share_difficulty"].as_u64().unwrap_or(0))),
        "share_ack" => Ok(ServerMsg::ShareAck {
            accepted: v["accepted"].as_bool().unwrap_or(false),
            block_found: v["block_found"].as_bool().unwrap_or(false),
            reason: v["reason"].as_str().map(String::from),
            share_difficulty: v["share_difficulty"].as_u64().filter(|d| *d > 0),
        }),
        "pong" => Ok(ServerMsg::Pong),
        "error" => Ok(ServerMsg::Error(format!(
            "{}: {}",
            v["code"].as_str().unwrap_or(""),
            v["message"].as_str().unwrap_or("")
        ))),
        _ => Ok(ServerMsg::Ignored),
    }
}

fn parse_job(v: &Value) -> Result<Job, String> {
    let job_id = v["job_id"].as_str().ok_or("job_id")?;
    if job_id.trim().is_empty() {
        return Err("job_id cannot be empty".into());
    }
    let nonce_start = v["nonce_start"].as_u64().ok_or("nonce_start")?;
    let nonce_end = v["nonce_end"].as_u64().ok_or("nonce_end")?;
    if nonce_start > nonce_end {
        return Err(format!("invalid nonce range {nonce_start}..={nonce_end}"));
    }
    let share_difficulty = v["share_difficulty"].as_u64().ok_or("share_difficulty")?;
    if share_difficulty == 0 {
        return Err("share_difficulty must be >= 1".into());
    }
    let header: [u8; HEADER_LEN] = hex_decode(v["header_hex"].as_str().unwrap_or(""))
        .ok_or("header_hex")?
        .try_into()
        .map_err(|_| "header_hex must be 85 bytes")?;
    let bits = target_bits(&header);
    if let Some(n) = v["network_target_bits"].as_u64() {
        if n as u32 != bits {
            return Err(format!("network_target_bits {n:#x} mismatches header {bits:#x}"));
        }
    }
    let net_target = bits_to_target(bits).ok_or("invalid target_bits")?;
    let seed: [u8; 32] = hex_decode(v["seed_hash"].as_str().unwrap_or(""))
        .ok_or("seed_hash")?
        .try_into()
        .map_err(|_| "seed_hash must be 32 bytes")?;
    let share_target = effective_share_target(share_difficulty, bits).ok_or("invalid target_bits")?;
    let declared = v["share_target_hex"].as_str().unwrap_or("").trim();
    if !declared.is_empty() {
        let raw: [u8; 32] = hex_decode(declared)
            .ok_or("share_target_hex")?
            .try_into()
            .map_err(|_| "share_target_hex must be 32 bytes")?;
        if raw.max(net_target) != share_target {
            return Err("share_target_hex mismatches share_difficulty".into());
        }
    }
    Ok(Job {
        job_id: job_id.to_string(),
        header,
        seed,
        share_target,
        share_difficulty,
        nonce_start,
        nonce_end,
    })
}
