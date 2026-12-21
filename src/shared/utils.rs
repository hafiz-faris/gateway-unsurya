use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub fn build_cache_key(channel: &str, message: &str) -> String {
    format!("cache:{}:{}", channel.trim().to_lowercase(), message.trim().to_lowercase())
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

pub fn format_rupiah(amount: i64) -> String {
    let s = amount.abs().to_string();
    let mut out = String::new();
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(ch);
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if amount < 0 {
        format!("-Rp{formatted}")
    } else {
        format!("Rp{formatted}")
    }
}

pub fn parse_stream_entries(_val: redis::Value) -> Vec<(String, HashMap<String, String>)> {
    Vec::new() 
}

pub fn value_to_string(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(bytes) => String::from_utf8(bytes.clone()).ok(),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}



pub fn build_cache_key(channel: &str, message: &str) -> String {
    format!(
        "cache:{}:{}",
        channel.trim().to_lowercase(),
        message.trim().to_lowercase()
    )
}


pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}


pub fn format_rupiah(amount: i64) -> String {
    let s = amount.abs().to_string();
    let mut out = String::new();
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if amount < 0 {
        format!("-Rp{formatted}")
    } else {
        format!("Rp{formatted}")
    }
}


pub fn parse_stream_entries(val: redis::Value) -> Vec<(String, HashMap<String, String>)> {
    let mut result = Vec::new();
    let redis::Value::Array(streams) = val else {
        return result;
    };

    for stream in streams {
        let redis::Value::Array(stream_parts) = stream else {
            continue;
        };
        if stream_parts.len() < 2 {
            continue;
        }
        let redis::Value::Array(entries) = &stream_parts[1] else {
            continue;
        };
        for entry in entries {
            let redis::Value::Array(entry_parts) = entry else {
                continue;
            };
            if entry_parts.len() < 2 {
                continue;
            }
            let Some(id) = value_to_string(&entry_parts[0]) else {
                continue;
            };
            let mut map = HashMap::new();
            if let redis::Value::Array(kv_list) = &entry_parts[1] {
                let mut i = 0;
                while i + 1 < kv_list.len() {
                    if let (Some(k), Some(v)) =
                        (value_to_string(&kv_list[i]), value_to_string(&kv_list[i + 1]))
                    {
                        map.insert(k, v);
                    }
                    i += 2;
                }
            }
            result.push((id, map));
        }
    }

    result
}


pub fn value_to_string(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(bytes) => String::from_utf8(bytes.clone()).ok(),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}

