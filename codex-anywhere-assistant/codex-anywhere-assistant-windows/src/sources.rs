use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

#[derive(Default)]
struct Turn {
    question: String,
    id: String,
    viewed: Vec<Source>,
    photos: Vec<Source>,
    reply: Vec<Source>,
    anchors: Vec<String>,
}
struct Source {
    path: PathBuf,
    when: u64,
    snapshot: Option<Vec<u8>>,
}
#[derive(Default)]
struct Index {
    title: String,
    file: PathBuf,
    thread: String,
    offset: u64,
    workspace: PathBuf,
    turns: Vec<Turn>,
    pending: Vec<usize>,
    call: String,
    checked: u64,
    located: u64,
}
static INDEX: Mutex<Option<Index>> = Mutex::new(None);

fn decode_uri(text: &str) -> Option<PathBuf> {
    let uri = text.starts_with("file:///");
    let raw = if uri {
        text.strip_prefix("file:///")?
    } else {
        text.strip_prefix('/').unwrap_or(text)
    };
    let mut src = raw.bytes();
    let mut buf = vec![];
    while let Some(c) = src.next() {
        if c == b'%' && uri {
            let high = (src.next()? as char).to_digit(16)?;
            let low = (src.next()? as char).to_digit(16)?;
            buf.push((high * 16 + low) as u8)
        } else {
            buf.push(c)
        }
    }
    let name = String::from_utf8(buf).ok()?.replace('/', "\\");
    if !name.as_bytes().first()?.is_ascii_alphabetic()
        || name.get(1..3)? != ":\\"
        || name[2..].contains(':')
        || name.contains('\0')
    {
        return None;
    }
    let p = PathBuf::from(name);
    if !matches!(
        p.extension()?.to_str()?.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
    ) {
        return None;
    }
    Some(p)
}
pub(crate) fn locate(title: &str) -> Option<(String, PathBuf)> {
    let root = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))?;
    let mut names = BTreeMap::new();
    for line in BufReader::new(File::open(root.join("session_index.jsonl")).ok()?)
        .lines()
        .map_while(Result::ok)
    {
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            if let (Some(id), Some(t)) = (v["id"].as_str(), v["thread_name"].as_str()) {
                names.insert(id.to_owned(), t.to_owned());
            }
        }
    }
    let mut ids = names.into_iter().filter(|(_, t)| t.trim() == title.trim());
    let (id, _) = ids.next()?;
    if ids.next().is_some()
        || id.len() != 36
        || !id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
    {
        return None;
    }
    let suffix = format!("-{id}.jsonl");
    fn find(p: &Path, level: u8, end: &str) -> Option<PathBuf> {
        for e in fs::read_dir(p).ok()?.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if level == 0
                && n.starts_with("rollout-")
                && n.ends_with(end)
                && e.file_type().ok()?.is_file()
            {
                return Some(e.path());
            }
            if level > 0 && n.bytes().all(|b| b.is_ascii_digit()) && e.file_type().ok()?.is_dir() {
                if let Some(f) = find(&e.path(), level - 1, end) {
                    return Some(f);
                }
            }
        }
        None
    }
    Some((id, find(&root.join("sessions"), 3, &suffix)?))
}
fn norm(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace("\\\n", "\n")
        .trim()
        .to_owned()
}
fn question(s: &str) -> String {
    if s.trim_start().starts_with("# Files mentioned by the user:") {
        if let Some((_, q)) = s.split_once("## My request:") {
            return norm(q);
        }
    }
    norm(s)
}
#[link(name = "crypt32")]
extern "system" {
    fn CryptStringToBinaryA(
        src: *const u8,
        n: u32,
        flags: u32,
        out: *mut u8,
        len: *mut u32,
        skip: *mut u32,
        kind: *mut u32,
    ) -> i32;
}
fn png(url: &str) -> Option<Vec<u8>> {
    let data = url.strip_prefix("data:image/png;base64,")?;
    if data.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut n = data.len() as u32;
    let mut out = vec![0; n as usize];
    if unsafe {
        CryptStringToBinaryA(
            data.as_ptr(),
            n,
            1,
            out.as_mut_ptr(),
            &mut n,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return None;
    }
    out.truncate(n as usize);
    out.starts_with(b"\x89PNG\r\n\x1a\n").then_some(out)
}
impl Index {
    fn update(&mut self) {
        let Ok(file) = File::open(&self.file) else {
            self.file.clear();
            return;
        };
        if file.metadata().is_ok_and(|m| m.len() < self.offset) {
            self.offset = 0;
            self.pending.clear();
            self.turns.clear();
            self.workspace.clear();
            self.call.clear();
        }
        let mut f = BufReader::new(file);
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut line = String::new();
        loop {
            line.clear();
            if f.read_line(&mut line).is_err() || !line.ends_with('\n') {
                break;
            }
            self.offset += line.len() as u64;
            let head = &line.as_bytes()[..line.len().min(1024)];
            let head = String::from_utf8_lossy(head);
            if !head.contains("session_meta")
                && !head.contains("custom_tool_call")
                && !(head.contains("item_completed")
                    && ["ImageView", "UserMessage", "AgentMessage"]
                        .iter()
                        .any(|s| head.contains(s)))
            {
                continue;
            }
            let Ok(e) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let p = &e["payload"];
            if e["type"] == "session_meta" {
                if p["id"] != self.thread {
                    self.file.clear();
                    return;
                }
                self.workspace = PathBuf::from(p["cwd"].as_str().unwrap_or(""));
                continue;
            }
            if p["type"] == "custom_tool_call" {
                self.call = p["call_id"].as_str().unwrap_or("").into();
                self.pending.clear();
                continue;
            }
            if p["type"] == "custom_tool_call_output"
                && p["call_id"] == self.call
                && !self.pending.is_empty()
            {
                let imgs: Vec<_> = p["output"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| o["type"] == "input_image")
                    .collect();
                if imgs.len() == self.pending.len() {
                    if let Some(t) = self.turns.last_mut() {
                        for (idx, img) in self.pending.iter().zip(imgs) {
                            let src = &mut t.viewed[*idx];
                            if !unchanged(src) {
                                src.snapshot = img["image_url"].as_str().and_then(png);
                            }
                        }
                    }
                }
                self.pending.clear();
                continue;
            }
            if p["thread_id"] != self.thread {
                continue;
            }
            let i = &p["item"];
            let when = p["completed_at_ms"].as_u64().unwrap_or_default();
            let id = p["turn_id"].as_str().unwrap_or("");
            if i["type"] == "UserMessage" {
                self.pending.clear();
                let mut t = Turn {
                    id: id.into(),
                    ..Default::default()
                };
                for c in i["content"].as_array().into_iter().flatten() {
                    if let Some(s) = c["text"].as_str() {
                        t.question = question(s);
                    }
                    if c["type"] == "local_image" {
                        if let Some(path) = c["path"].as_str().and_then(decode_uri) {
                            t.photos.push(Source {
                                path,
                                when,
                                snapshot: None,
                            });
                        }
                    }
                }
                self.turns.push(t);
                continue;
            }
            let Some(t) = self.turns.last_mut().filter(|t| t.id == id) else {
                continue;
            };
            if i["type"] == "ImageView" {
                if let Some(path) = i["path"].as_str().and_then(decode_uri) {
                    self.pending.push(t.viewed.len());
                    t.viewed.push(Source {
                        path,
                        when,
                        snapshot: None,
                    });
                }
            } else if i["type"] == "AgentMessage" {
                for c in i["content"].as_array().into_iter().flatten() {
                    let body = c["text"].as_str().unwrap_or("");
                    for (at, _) in body.match_indices("![") {
                        let part = &body[at + 2..];
                        let Some((_, dst)) = part.split_once("](") else {
                            continue;
                        };
                        let Some((raw, _)) = dst.split_once(')') else {
                            continue;
                        };
                        if let Some(path) = decode_uri(raw.trim_matches(['<', '>'])) {
                            if !self.workspace.as_os_str().is_empty()
                                && path.starts_with(&self.workspace)
                                && !path
                                    .components()
                                    .any(|c| c == std::path::Component::ParentDir)
                            {
                                t.anchors.push(
                                    body[..at]
                                        .lines()
                                        .rev()
                                        .map(|s| s.trim().trim_matches(['*', '#', ' ']))
                                        .find(|s| !s.is_empty())
                                        .unwrap_or("")
                                        .to_owned(),
                                );
                                t.reply.push(Source {
                                    path,
                                    when,
                                    snapshot: None,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}
fn unchanged(src: &Source) -> bool {
    let Ok(m) = fs::metadata(&src.path) else {
        return false;
    };
    m.is_file()
        && m.len() <= 64 * 1024 * 1024
        && m.modified()
            .ok()
            .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
            .is_some_and(|d| d.as_millis() <= src.when as u128 + 10)
}
fn bind(row: &mut Value, src: &Source, name: &str, dir: &Path) -> bool {
    if Path::new(name).file_name().and_then(|s| s.to_str()) != Some(name)
        || !super::images::supported(Path::new(name))
    {
        return false;
    }
    let dest = if name.ends_with(".original.png") {
        dir.join(name)
    } else {
        dir.join(name).with_extension("original.png")
    };
    let nested = src.path.parent() == Some(dir);
    let richer = src.path.with_extension("original.png");
    if nested
        && richer.is_file()
        && richer != dest
        && fs::metadata(&richer)
            .is_ok_and(|m| m.len() > fs::metadata(&dest).map_or(0, |old| old.len()))
    {
        let temp = dest.with_extension("part");
        if fs::copy(&richer, &temp).is_ok() {
            let _ = fs::rename(&temp, &dest);
        }
    }
    if row["image_sources"][name] == src.path.to_string_lossy().as_ref() && dest.is_file() {
        return false;
    }
    if name.ends_with(".original.png") && dest.exists() && row["image_sources"][name].is_string() {
        return false;
    }
    if !dest.exists() {
        let temp = dest.with_extension("part");
        let result = if let Some(bytes) = &src.snapshot {
            fs::write(&temp, bytes)
        } else if unchanged(src) {
            let richer = src.path.with_extension("original.png");
            let file = if src.path.parent() == Some(dir) && richer.is_file() {
                &richer
            } else {
                &src.path
            };
            fs::copy(file, &temp).map(|_| ())
        } else {
            return false;
        };
        if result.is_err() || fs::rename(temp, &dest).is_err() {
            return false;
        }
    }
    row["image_sources"][name] = json!(src.path);
    true
}
pub fn sync(title: &str, rows: &mut BTreeMap<usize, Value>) -> bool {
    let Ok(mut guard) = INDEX.lock() else {
        return false;
    };
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if guard.as_ref().is_none_or(|i| {
        i.title != title || i.file.as_os_str().is_empty() && now.saturating_sub(i.located) >= 3
    }) {
        let (thread, file) = locate(title).unwrap_or_default();
        *guard = Some(Index {
            title: title.into(),
            located: now,
            thread,
            file,
            ..Default::default()
        });
    }
    let idx = guard.as_mut().unwrap();
    if idx.checked == now {
        return false;
    }
    idx.checked = now;
    if idx.file.as_os_str().is_empty() {
        return false;
    }
    idx.update();
    if idx.file.as_os_str().is_empty() {
        return false;
    }
    let Some(dir) = super::images::folder() else {
        return false;
    };
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    reconcile(idx, rows, &dir)
}
fn restore_slot(
    row: &mut Value,
    src: &Source,
    slot: &mut Value,
    dir: &Path,
    fallback: impl FnOnce() -> String,
) -> bool {
    let name = slot
        .as_str()
        .filter(|name| {
            Path::new(name).file_name().and_then(|s| s.to_str()) == Some(*name)
                && super::images::supported(Path::new(name))
        })
        .map(str::to_owned)
        .unwrap_or_else(fallback);
    let changed = bind(row, src, &name, dir);
    let path = dir.join(&name);
    let file = if path.is_file() {
        path
    } else {
        path.with_extension("original.png")
    };
    if file.is_file() {
        if let Some(target) = file.file_name().and_then(|n| n.to_str()) {
            if slot.as_str() != Some(target) {
                *slot = json!(target);
                row["image_sources"][target] = json!(src.path);
                return true;
            }
        }
    }
    changed
}
fn reconcile(idx: &Index, rows: &mut BTreeMap<usize, Value>, dir: &Path) -> bool {
    let mut dirty = false;
    let mut by_key: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for t in &idx.turns {
        by_key
            .entry((t.question.clone(), t.photos.len()))
            .or_default()
            .push(t);
    }
    let key = |row: &Value| {
        (
            norm(row["turn"]["question"].as_str().unwrap_or("")),
            row["turn"]["images"].as_u64().unwrap_or_default() as usize,
        )
    };
    let mut counts = BTreeMap::new();
    for row in rows.values() {
        *counts.entry(key(row)).or_insert(0usize) += 1;
    }
    let mut seen = BTreeMap::new();
    for (n, row) in rows {
        let k = key(row);
        let Some(found) = by_key.get(&k) else {
            continue;
        };
        let ordinal = seen.entry(k.clone()).or_insert(0usize);
        let pos = *ordinal;
        *ordinal += 1;
        let t = if let Some(id) = row["source_turn"].as_str() {
            let Some(t) = found.iter().find(|t| t.id == id) else {
                continue;
            };
            *t
        } else {
            if counts[&k] != found.len() {
                continue;
            }
            let t = found[pos];
            if !t.id.is_empty() {
                row["source_turn"] = json!(t.id);
                dirty = true;
            }
            t
        };
        let token = if !t.id.is_empty()
            && t.id.len() <= 64
            && t.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            t.id.clone()
        } else {
            format!("{}-{n}", idx.thread)
        };
        // Rebuild slots even when a virtualized UI never exposed the image nodes.
        if !t.viewed.is_empty()
            && (row["viewed"].is_array()
                || t.viewed
                    .iter()
                    .any(|v| v.snapshot.is_some() || unchanged(v)))
        {
            let mut groups = row["viewed"].as_array().cloned().unwrap_or_default();
            let labels: Vec<_> = row["turn"]["activities"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| codex_anywhere::probe::image_activity(s))
                .collect();
            if groups.is_empty() {
                groups.push(json!({"files":[],"automatic":true}));
            }
            while groups.len() < labels.len() {
                groups.push(json!({"files":[],"automatic":true}));
            }
            let mut used = 0usize;
            for i in 0..groups.len() {
                let last = i + 1 == groups.len();
                let g = &mut groups[i];
                let len = g["files"].as_array().map_or(0, Vec::len);
                let count = labels
                    .get(i)
                    .and_then(|s| {
                        s.split(|c: char| !c.is_ascii_digit())
                            .find(|p| !p.is_empty())
                    })
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                let wanted = if last {
                    t.viewed.len().saturating_sub(used)
                } else {
                    count.min(t.viewed.len().saturating_sub(used))
                };
                if wanted > len {
                    if !g["files"].is_array() {
                        g["files"] = json!([]);
                    }
                    g["files"]
                        .as_array_mut()
                        .unwrap()
                        .resize(wanted, Value::Null);
                }
                used += len.max(wanted);
                if g["automatic"] == true {
                    g["label"] = json!(labels
                        .get(i)
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("已查看 {} 张图像", len.max(wanted))));
                }
            }
            if row["viewed"].as_array() != Some(&groups) {
                row["viewed"] = Value::Array(groups);
                dirty = true;
            }
        }
        if !t.reply.is_empty() {
            let body = super::clean(row["turn"]["reply"].as_str().unwrap_or("").trim());
            let mut inline = row["inline"].as_array().cloned().unwrap_or_default();
            for (i, anchor) in t.anchors.iter().enumerate() {
                if inline.iter().any(|e| e[0] == i) {
                    continue;
                }
                let line = if anchor.is_empty() {
                    0
                } else {
                    let mut hits = body.lines().enumerate().filter(|(_, s)| s.trim() == anchor);
                    let Some((j, _)) = hits.next() else { continue };
                    if hits.next().is_some() {
                        continue;
                    }
                    j + 1
                };
                inline.push(json!([i, line, null]));
            }
            if !inline.is_empty() && row["inline"].as_array() != Some(&inline) {
                row["inline"] = Value::Array(inline);
                dirty = true;
            }
        }
        if row["photos"].as_array().map_or(0, Vec::len) < t.photos.len() {
            let mut photos = row["photos"].as_array().cloned().unwrap_or_default();
            photos.resize(t.photos.len(), Value::Null);
            row["photos"] = Value::Array(photos);
            dirty = true;
        }
        let mut ordinal = 0;
        let mut groups = row["viewed"].clone();
        for g in groups.as_array_mut().into_iter().flatten() {
            for val in g["files"].as_array_mut().into_iter().flatten() {
                let index = ordinal;
                ordinal += 1;
                let Some(src) = t.viewed.get(index) else {
                    continue;
                };
                dirty |= restore_slot(row, src, val, dir, || {
                    format!("view-{token}-{index}.original.png")
                });
            }
        }
        if groups.is_array() {
            row["viewed"] = groups;
        }
        for (k, sources) in [("photos", &t.photos), ("inline", &t.reply)] {
            let mut vals = row[k].clone();
            for (j, v) in vals.as_array_mut().into_iter().flatten().enumerate() {
                let (index, v) = if k == "inline" {
                    (v[0].as_u64().unwrap_or(j as u64) as usize, &mut v[2])
                } else {
                    (j, v)
                };
                if let Some(src) = sources.get(index) {
                    dirty |= restore_slot(row, src, v, dir, || {
                        format!("{k}-{token}-{index}.original.png")
                    });
                }
            }
            if vals.is_array() {
                row[k] = vals;
            }
        }
    }
    dirty
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_paths() {
        assert_eq!(
            decode_uri("file:///C:/abc/%E5%9B%BE%20a.png").unwrap(),
            PathBuf::from(r"C:\abc\图 a.png")
        );
        assert!(decode_uri("https://test/image.png").is_none());
        assert!(decode_uri("file://server/file.png").is_none());
        assert!(decode_uri("C:/abc.exe").is_none());
    }
    #[test]
    fn prompts() {
        assert_eq!(norm("a\\\nb"), "a\nb");
        assert_eq!(
            question("# Files mentioned by the user:\n\n## My request:\n图\n"),
            "图"
        );
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn append_partial_record_restart_and_repeat_question() {
        let dir = std::env::temp_dir().join(format!(
            "anywhere-fresh-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("events.jsonl");
        let mut out = File::create(&file).unwrap();
        let mut idx = Index {
            file: file.clone(),
            thread: "test".into(),
            ..Default::default()
        };
        writeln!(
            out,
            "{}",
            json!({"type":"session_meta","payload":{"cwd":dir,"id":"test"}})
        )
        .unwrap();
        let event = |id: &str, item: Value| json!({"type":"event_msg","payload":{"type":"item_completed","thread_id":"test","turn_id":id,"completed_at_ms":4102444800000u64,"item":item}});
        let user = json!({"type":"UserMessage","content":[{"type":"text","text":"same prompt"}]});
        writeln!(out, "{}", event("one", user.clone())).unwrap();
        let image = dir.join("新 图.png");
        let bytes=png("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+sXioAAAAASUVORK5CYII=").unwrap();
        fs::write(&image, &bytes).unwrap();
        let item = event("one", json!({"type":"ImageView","path":image})).to_string();
        write!(out, "{}", &item[..20]).unwrap();
        idx.update();
        assert!(idx.turns[0].viewed.is_empty());
        writeln!(out, "{}", &item[20..]).unwrap();
        writeln!(out,"{}",event("one",json!({"type":"AgentMessage","content":[{"text":format!("**Example**\n![test]({})",image.display())}]}))).unwrap();
        idx.update();
        let row = json!({"turn":{"question":"same prompt","reply":"Example\nAfter","images":0}});
        let mut rows = BTreeMap::from([(1, row.clone())]);
        assert!(reconcile(&idx, &mut rows, &dir));
        assert_eq!(rows[&1]["inline"][0][1], 1);
        assert_eq!(
            fs::read(dir.join(rows[&1]["viewed"][0]["files"][0].as_str().unwrap())).unwrap(),
            bytes
        );
        assert!(!reconcile(&idx, &mut rows, &dir));
        writeln!(out, "{}", event("two", user)).unwrap();
        let image2 = dir.join("other.png");
        fs::write(&image2, &bytes).unwrap();
        writeln!(
            out,
            "{}",
            event("two", json!({"type":"ImageView","path":image2}))
        )
        .unwrap();
        let log = dir.join("history.json");
        fs::write(&log, serde_json::to_vec(&rows).unwrap()).unwrap();
        let mut rows: BTreeMap<usize, Value> =
            serde_json::from_slice(&fs::read(log).unwrap()).unwrap();
        rows.insert(2, row);
        let mut fresh = Index {
            file: file.clone(),
            thread: "test".into(),
            ..Default::default()
        };
        fresh.update();
        assert!(reconcile(&fresh, &mut rows, &dir));
        assert_eq!(rows[&1]["source_turn"], "one");
        assert_eq!(rows[&2]["source_turn"], "two");
        assert_ne!(
            rows[&1]["viewed"][0]["files"][0],
            rows[&2]["viewed"][0]["files"][0]
        );
        assert!(!reconcile(&fresh, &mut rows, &dir));
        rows.get_mut(&1).unwrap()["viewed"][0]["files"][0] = json!("lost-thumb.png");
        assert!(reconcile(&fresh, &mut rows, &dir));
        assert_eq!(rows[&1]["viewed"][0]["files"][0], "lost-thumb.original.png");
        assert_eq!(
            fs::read(dir.join("lost-thumb.original.png")).unwrap(),
            bytes
        );
        assert!(!reconcile(&fresh, &mut rows, &dir));
        drop(out);
        fs::remove_dir_all(dir).unwrap();
    }
}
