use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::Mutex,
    time::Instant,
};

fn extract(bytes: &[u8]) -> Value {
    for line in bytes.rsplit(|b| *b == b'\n') {
        if !line.windows(13).any(|s| s == b"\"token_count\"") {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let p = &v["payload"];
        if p["type"] != "token_count" {
            continue;
        }
        let limits = &p["rate_limits"];
        let mut windows = vec![];
        if limits["limit_id"] == "codex" || limits["limit_id"].is_null() {
            for k in ["primary", "secondary"] {
                let w = &limits[k];
                if let (Some(used), Some(mins), Some(reset)) = (
                    w["used_percent"].as_f64(),
                    w["window_minutes"].as_u64(),
                    w["resets_at"].as_u64(),
                ) {
                    if (0.0..=100.0).contains(&used) && mins > 0 {
                        windows.push(json!({"remaining":100.0-used,"minutes":mins,"reset":reset}));
                    }
                }
            }
        }
        let mut out = json!({"windows":windows,"at":v["timestamp"]});
        let info = &p["info"];
        if let (Some(max), Some(last)) = (
            info["model_context_window"].as_u64(),
            info["last_token_usage"]["total_tokens"].as_u64(),
        ) {
            if max > 0 {
                out["context"] = json!(max.saturating_sub(last));
            }
        }
        if out["context"].is_number() || !windows.is_empty() {
            return out;
        }
    }
    Value::Null
}
fn read(title: &str) -> Option<Value> {
    let (_, path) = crate::sources::locate(title)?;
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(4194304)))
        .ok()?;
    let mut buf = vec![];
    file.take(4194304).read_to_end(&mut buf).ok()?;
    Some(extract(&buf))
}
pub fn current(title: &str) -> Value {
    static CACHE: Mutex<Option<(String, Instant, Value)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    if let Some((key, at, v)) = cache.as_ref() {
        if key == title && at.elapsed().as_secs() < 20 {
            return v.clone();
        }
    }
    let v = read(title).unwrap_or(Value::Null);
    *cache = Some((title.to_owned(), Instant::now(), v.clone()));
    v
}
#[test]
fn limits() {
    let row = json!({"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":94,"window_minutes":10080,"resets_at":200}},"info":{"last_token_usage":{"total_tokens":10},"model_context_window":100}}});
    let v = extract(format!("{}\n{{", row).as_bytes());
    assert_eq!(v["windows"][0]["remaining"], 6.0);
    assert_eq!(v["context"], 90);
}
#[test]
#[ignore="read-only Codex check"]
fn live_quota(){
 let v=codex_anywhere::probe::live();
 let u=&v["windows"][0]["uia"];
 let q=current(u["title"].as_str().unwrap());
 println!("rows={} windows={} context={}",u["activeRows"].as_array().unwrap().len(),q["windows"].as_array().map_or(0,Vec::len),q["context"]);
 assert!(q["windows"].is_array());
}
