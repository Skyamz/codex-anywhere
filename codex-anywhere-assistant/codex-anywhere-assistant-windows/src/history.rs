use codex_anywhere::probe;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::Mutex,
    thread,
    time::Duration,
    time::{SystemTime, UNIX_EPOCH},
};

static LOG: Mutex<Option<Log>> = Mutex::new(None);
struct Log {
    title: String,
    path: PathBuf,
    records: BTreeMap<usize, Value>,
    dirty: bool,
    draft: Vec<String>,
}
fn directory() -> io::Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
    let dir = PathBuf::from(root).join("codex-anywhere").join("logs");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Log {
    fn open(title: &str) -> io::Result<Self> {
        // Stable filename even if the title contains characters disallowed on Windows.
        let id = title.bytes().fold(14695981039346656037u64, |hash, b| {
            (hash ^ b as u64).wrapping_mul(1099511628211)
        });
        let path = directory()?.join(format!("{id:016x}.jsonl"));
        let mut log = Self {
            title: title.to_owned(),
            path,
            records: BTreeMap::new(),
            dirty: false,
            draft: vec![],
        };
        if log.path.try_exists()? {
            for line in fs::read_to_string(&log.path)?.lines() {
                let mut row: Value = serde_json::from_str(line)?;
                if row["title"] != title {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let number = row["number"].as_u64().ok_or(io::ErrorKind::InvalidData)? as usize;
                row.as_object_mut().unwrap().remove("title");
                log.records.insert(number, row);
            }
        }
        Ok(log)
    }
    fn put(&mut self, number: usize, turn: &Value) {
        if number == 0 || (turn["question"] == "" && turn["reply"] == "" && turn["images"] == 0) {
            return;
        }
        let prev = self.records.get(&number);
        // Virtualized UIA snapshots may omit the file panel.
        let mut stable = turn.clone();
        if let Some(old) =
            prev.filter(|r| same_question(&r["turn"], turn) && r["turn"]["reply"] == turn["reply"])
        {
            for k in ["links", "headers", "headings"] {
                if old["turn"][k]
                    .as_array()
                    .is_some_and(|v| v.len() > turn[k].as_array().map_or(0, Vec::len))
                {
                    stable[k] = old["turn"][k].clone();
                }
            }
        }
        let turn = &stable;
        let mut merged;
        let turn = if let Some(old) = prev.filter(|row| {
            same_question(&row["turn"], turn)
                && turn["changes"].is_null()
                && row["turn"]["changes"].is_object()
        }) {
            merged = turn.clone();
            merged["changes"] = old["turn"]["changes"].clone();
            &merged
        } else {
            turn
        };
        if let Some(old) = prev {
            if old["turn"] == *turn {
                return;
            }
            if old["turn"]["question"] == turn["question"]
                && turn["reply"] == ""
                && old["turn"]["reply"] != ""
            {
                return;
            }
        }
        let first = prev
            .and_then(|p| p["logged_at"].as_u64())
            .unwrap_or_else(now);
        let mut row = json!({"number":number,"logged_at":first,"updated_at":now(),"turn":turn});
        if let Some(old) = prev.filter(|r| same_question(&r["turn"], turn)) {
            if old["source_turn"].is_string() {
                row["source_turn"] = old["source_turn"].clone();
            }
            if old["image_sources"].is_object() {
                row["image_sources"] = old["image_sources"].clone();
            }
            for key in ["photos", "illustrations", "inline", "viewed", "details"] {
                if old[key].is_array() {
                    row[key] = old[key].clone();
                }
            }
        }
        merge_commands(&mut row, &turn["commands"]);
        self.records.insert(number, row);
        self.dirty = true;
    }
    fn flush(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let temp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        let mut out = io::BufWriter::new(fs::File::create(&temp)?);
        for row in self.records.values() {
            let mut record = row.clone();
            record["title"] = json!(self.title);
            serde_json::to_writer(&mut out, &record)?;
            out.write_all(b"\n")?;
        }
        out.flush()?;
        drop(out);
        fs::rename(temp, &self.path)?;
        self.dirty = false;
        Ok(())
    }
    fn merge_tail(&mut self, u: &Value) {
        let Some(turns) = u["turns"].as_array() else {
            return;
        };
        if turns.is_empty() || u["away"] == true {
            return;
        }
        let total = u["total"].as_u64().unwrap_or_default() as usize;
        // Navigation markers are downsampled by Codex. Anchor updates to the
        // longest overlap of actual questions, even when the marker count changes.
        let tail = self.records.keys().next_back().copied().unwrap_or(0);
        let overlap = (1..=turns.len().min(self.records.len()))
            .rev()
            .find(|&n| {
                self.records
                    .values()
                    .rev()
                    .take(n)
                    .zip(turns[..n].iter().rev())
                    .all(|(row, t)| same_question(&row["turn"], t))
            })
            .unwrap_or(0);
        let end = if overlap > 0 {
            tail + turns.len() - overlap
        } else if self
            .records
            .values()
            .next_back()
            .is_some_and(|r| same_question(&r["turn"], turns.last().unwrap()))
        {
            tail
        } else {
            total.max(tail + turns.len())
        };
        for (i, t) in turns.iter().enumerate() {
            let index = end.saturating_sub(turns.len() - 1 - i);
            if index > 0
                && self
                    .records
                    .get(&index)
                    .is_none_or(|r| same_question(&r["turn"], t))
            {
                self.put(index, t);
            }
        }
    }
}
fn available(name: &Value) -> bool {
    name.as_str().is_some_and(|s| {
        std::path::Path::new(s).file_name().and_then(|n| n.to_str()) == Some(s)
            && super::images::folder().is_some_and(|dir| dir.join(s).is_file())
    })
}
fn same_question(a: &Value, b: &Value) -> bool {
    a["question"] == b["question"] && a["images"] == b["images"]
}
pub fn sync(u: &Value) -> io::Result<Vec<Value>> {
    let mut state = LOG.lock().unwrap();
    let title = u["title"].as_str().unwrap_or_default();
    if !title.is_empty()
        && u["documents"] == 1
        && u["turns"].as_array().is_some_and(|a| !a.is_empty())
    {
        if state.as_ref().is_none_or(|s| s.title != title) {
            *state = Some(Log::open(title)?);
        }
        let log = state.as_mut().unwrap();
        let tail = log.records.keys().next_back().copied().unwrap_or_default();
        log.merge_tail(u);
        if let Some(key) = super::commands::pending() {
            if key.title == title {
                if let Some(row) = log.records.get_mut(&key.number) {
                    if let (Some(hwnd), Some(q)) = (
                        u["pictureWindow"].as_u64(),
                        row["turn"]["question"].as_str(),
                    ) {
                        if let Some(groups) =
                            probe::read_commands(hwnd as usize, title, q, key.group)
                        {
                            merge_commands(row, &groups);
                            log.dirty = true;
                        }
                    }
                }
            }
        }
        if u["away"] != true {
            if let Some((n, row)) = log.records.iter_mut().next_back() {
                if *n > tail
                    && !log.draft.is_empty()
                    && row["turn"]["images"].as_u64() == Some(log.draft.len() as u64)
                    && u["files"].as_array().is_some_and(Vec::is_empty)
                {
                    let paths = super::images::archive(&log.draft);
                    if !paths.is_empty() {
                        row["photos"] = json!(paths);
                        log.dirty = true;
                    }
                }
            }
            log.draft = serde_json::from_value(u["files"].clone()).unwrap_or_default();
        }
        // Backfill one visible attachment at a time, preserving its source order.
        for pic in u["pictures"].as_array().into_iter().flatten() {
            let mut matches = log
                .records
                .values_mut()
                .filter(|r| same_question(&r["turn"], pic));
            let Some(row) = matches.next() else { continue };
            if matches.next().is_some() {
                continue;
            }
            let Some(i) = pic["index"].as_u64().map(|i| i as usize) else {
                continue;
            };
            if i >= pic["images"].as_u64().unwrap_or(0) as usize || available(&row["photos"][i]) {
                continue;
            }
            let id = json!([row["number"], i]);
            let Some(paths) = super::images::visible(u, &[&pic["rect"]], &id) else {
                continue;
            };
            if !row["photos"].is_array() {
                row["photos"] = json!([]);
            }
            let photos = row["photos"].as_array_mut().unwrap();
            if photos.len() <= i {
                photos.resize(i + 1, Value::Null);
            }
            photos[i] = json!(paths[0]);
            log.dirty = true;
        }
        let mut slots = BTreeMap::new();
        for pic in u["viewed"].as_array().into_iter().flatten() {
            let group = pic["group"].as_u64().unwrap_or_default() as usize;
            let count = slots.entry((pic["turn"].as_u64(), group)).or_insert(0usize);
            let slot = *count;
            *count += 1;
            let mut matches = log
                .records
                .values_mut()
                .rev()
                .filter(|r| same_question(&r["turn"], pic));
            let Some(row) = matches.next() else {
                continue;
            };
            if matches.next().is_some() {
                continue;
            }
            let id = json!(["viewed", row["number"], group, slot]);
            if !row["viewed"].is_array() {
                row["viewed"] = json!([]);
            }
            let groups = row["viewed"].as_array_mut().unwrap();
            if groups.len() <= group {
                groups.resize(group + 1, Value::Null);
            }
            let entry = &mut groups[group];
            // Once UIA exposes this group, its label supersedes the synthesized count.
            if entry["automatic"] == true {
                entry.as_object_mut().unwrap().remove("automatic");
                log.dirty = true;
            }
            if entry["label"] != pic["label"] {
                entry["label"] = pic["label"].clone();
                log.dirty = true;
            }
            if !entry["files"].is_array() {
                entry["files"] = json!([]);
            }
            let files = entry["files"].as_array_mut().unwrap();
            if files.len() <= slot {
                files.resize(slot + 1, Value::Null);
                log.dirty = true;
            }
            if available(&files[slot]) || pic["offscreen"] == true {
                continue;
            }
            if let Some(paths) = super::images::visible(u, &[&pic["rect"]], &id) {
                files[slot] = json!(paths[0]);
                log.dirty = true;
            }
        }
        // Images may still be visible in an earlier turn, even while a new reply streams.
        for pic in u["illustrations"].as_array().into_iter().flatten() {
            let Some(prefix) = pic["prefix"].as_str() else {
                continue;
            };
            let mut candidates = log.records.values_mut().rev().filter(|r| {
                same_question(&r["turn"], pic)
                    && r["turn"]["reply"]
                        .as_str()
                        .is_some_and(|text| text.starts_with(prefix))
            });
            let Some(row) = candidates.next() else {
                continue;
            };
            if candidates.next().is_some() {
                continue;
            }
            if row["inline"]
                .as_array()
                .is_some_and(|a| a.iter().any(|e| e[0] == pic["ordinal"] && available(&e[2])))
            {
                continue;
            }
            let id = json!([row["number"], pic["ordinal"]]);
            let line = super::clean(prefix.trim()).lines().count();
            if !row["inline"].is_array() {
                row["inline"] = json!([]);
            }
            let list = row["inline"].as_array_mut().unwrap();
            let pos = list.iter().position(|entry| entry[0] == pic["ordinal"]);
            let name = if pic["offscreen"] == true {
                None
            } else {
                super::images::visible(u, &[&pic["rect"]], &id).and_then(|v| v.into_iter().next())
            };
            if name.is_none() && pos.is_some() {
                continue;
            }
            let item = json!([pic["ordinal"], line, name]);
            if let Some(i) = pos {
                list[i] = item;
            } else {
                list.push(item);
            }
            log.dirty = true;
        }
        log.dirty |= super::sources::sync(title, &mut log.records);
        log.flush()?;
    } else if u["documents"] == 1 {
        return Ok(vec![]);
    }
    if state.is_none() && u.is_null() {
        let latest = fs::read_dir(directory()?)?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
        if let Some(file) = latest {
            let data = fs::read_to_string(file.path())?;
            if let Some(line) = data.lines().next() {
                let row: Value = serde_json::from_str(line)?;
                if let Some(title) = row["title"].as_str() {
                    *state = Some(Log::open(title)?);
                }
            }
        }
    }
    Ok(state
        .as_ref()
        .map(|log| {
            log.records
                .values()
                .map(|r| {
                    let mut t = r["turn"].clone();
                    t["record_number"] = r["number"].clone();
                    t["record_title"] = json!(log.title);
                    t["details"] = r["details"].clone();
                    for k in ["photos", "illustrations", "inline", "viewed"] {
                        if r[k].is_array() {
                            t[k] = r[k].clone();
                        }
                    }
                    t
                })
                .collect()
        })
        .unwrap_or_default())
}
pub fn import() -> io::Result<usize> {
    import_active(&|| true)
}
pub fn import_active(active: &dyn Fn() -> bool) -> io::Result<usize> {
    let report = probe::live();
    let u = &report["windows"][0]["uia"];
    let title = u["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(io::ErrorKind::NotFound)?;
    let total = u["total"].as_u64().unwrap_or_default() as usize;
    sync(u)?;
    let mut state = LOG.lock().unwrap();
    let log = state
        .as_mut()
        .filter(|s| s.title == title)
        .ok_or(io::ErrorKind::NotFound)?;
    let mut collected = Vec::new();
    let result: io::Result<()> = (|| {
        for number in 1..=total {
            if !active() || !probe::jump(title, number) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            thread::sleep(Duration::from_millis(560));
            let snapshot = probe::live();
            let d = &snapshot["windows"][0]["uia"];
            if d["title"] != title {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if let Some(items) = d["turns"].as_array() {
                // Codex keeps the live turn mounted below every virtualized page.
                let page = if d["away"] == true
                    && items.last().is_some_and(|t| same_question(t, &u["turn"]))
                {
                    &items[..items.len() - 1]
                } else {
                    items.as_slice()
                };
                stitch(&mut collected, page);
            }
        }
        Ok(())
    })();
    if total > 0 && active() {
        probe::jump(title, 0);
    }
    result?;
    if total == 0 {
        return Ok(log.records.len());
    }
    thread::sleep(Duration::from_millis(550));
    let last = probe::live();
    let d = &last["windows"][0]["uia"];
    if d["title"] != title {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if let Some(items) = d["turns"].as_array() {
        stitch(&mut collected, items);
    }
    // Only replace the saved order if the import also contains the saved messages.
    let mut retained = BTreeMap::new();
    let mut existing = log.records.values().peekable();
    for (i, t) in collected.iter().enumerate() {
        if existing
            .peek()
            .is_some_and(|r| same_question(&r["turn"], t))
        {
            let mut row = existing.next().unwrap().clone();
            row["number"] = json!(i + 1);
            retained.insert(i + 1, row);
        }
    }
    if existing.next().is_some()
        || collected.len() < total
        || collected.len() > total.max(log.records.len()) + 1
    {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    log.records = retained;
    log.dirty = true;
    for (i, turn) in collected.iter().enumerate() {
        log.put(i + 1, turn);
    }
    log.flush()?;
    Ok(log.records.len())
}
fn stitch(rows: &mut Vec<Value>, page: &[Value]) {
    if page.is_empty() {
        return;
    }
    let overlap = (1..=rows.len().min(page.len()))
        .rev()
        .find(|&n| {
            rows[rows.len() - n..]
                .iter()
                .zip(page)
                .all(|(a, b)| same_question(a, b))
        })
        .unwrap_or(0);
    if overlap == 0
        && rows
            .windows(page.len())
            .any(|w| w.iter().zip(page).all(|(a, b)| same_question(a, b)))
    {
        return;
    }
    let start = rows.len() - overlap;
    for (row, new) in rows[start..].iter_mut().zip(page) {
        if new["reply"].as_str().unwrap_or_default().len()
            >= row["reply"].as_str().unwrap_or_default().len()
        {
            *row = new.clone()
        }
    }
    rows.extend_from_slice(&page[overlap..]);
}
#[test]
fn overlapping_pages_and_variable_marker_count() {
    let page = |names: &[&str]| {
        names
            .iter()
            .map(|q| json!({"question":q,"reply":"answer"}))
            .collect::<Vec<_>>()
    };
    let mut rows = page(&["a", "b", "c"]);
    stitch(&mut rows, &page(&["b", "c", "d"]));
    assert_eq!(rows, page(&["a", "b", "c", "d"]));
    let mut log = Log {
        title: String::new(),
        path: PathBuf::new(),
        records: BTreeMap::new(),
        dirty: false,
        draft: vec![],
    };
    log.merge_tail(&json!({"turns":rows,"total":4}));
    log.merge_tail(&json!({"turns":page(&["c","d"]),"total":3}));
    assert_eq!(log.records.len(), 4);
    assert_eq!(log.records[&3]["turn"]["question"], "c");
    log.merge_tail(&json!({"turns":page(&["c","d","d"]),"total":4}));
    assert_eq!(log.records.len(), 5);
}

#[test]
fn card_stays_with_original_turn() {
    let mut log = Log {
        title: String::new(),
        path: PathBuf::new(),
        records: BTreeMap::new(),
        dirty: false,
        draft: vec![],
    };
    let first = json!({"question":"first","reply":"done","changes":{"title":"edited","files":[["a.rs","+1","-0","a"]]}});
    log.put(1, &first);
    log.merge_tail(&json!({"turns":[{"question":"first","reply":"updated"},{"question":"next","reply":"answer"}]}));
    let records: Vec<_> = log
        .records
        .values()
        .map(|r| {
            let mut t = r["turn"].clone();
            for k in ["photos", "illustrations", "inline", "viewed"] {
                if r[k].is_array() {
                    t[k] = r[k].clone();
                }
            }
            t
        })
        .collect();
    assert_eq!(records[0]["changes"], first["changes"]);
    assert!(records[1]["changes"].is_null());
    let (_, _, links) = super::summary(&json!({}), &records);
    assert!(matches!(
        links.marks.as_slice(),
        [
            super::preview::Mark::Bubble(..),
            super::preview::Mark::Card(_, _, false),
            super::preview::Mark::Bubble(..)
        ]
    ));
}

fn merge_commands(row: &mut Value, groups: &Value) {
    let Some(items) = groups.as_array().filter(|v| !v.is_empty()) else {
        return;
    };
    let mut out = items.clone();
    for (i, g) in out.iter_mut().enumerate() {
        let prev = &row["details"][i][1];
        if prev
            .as_array()
            .is_some_and(|p| p.len() > g[1].as_array().map_or(0, Vec::len))
        {
            g[1] = prev.clone();
        }
    }
    if let Some(old) = row["details"].as_array() {
        out.extend(old.iter().skip(items.len()).cloned());
    }
    row["details"] = Value::Array(out);
}

#[test]
fn command_rows_survive_collapse() {
    let mut row = json!({});
    merge_commands(
        &mut row,
        &json!([["已运行 2 条命令", ["已运行 a", "已在 1s 内运行 b"]]]),
    );
    merge_commands(&mut row, &json!([["已运行 2 条命令", []]]));
    merge_commands(&mut row, &json!([]));
    assert_eq!(row["details"][0][1].as_array().unwrap().len(), 2);
}

pub fn inspected_source(name: &str) -> Option<Value> {
    let lock = LOG.lock().ok()?;
    let log = lock.as_ref()?;
    for r in log.records.values() {
        for (group, g) in r["viewed"].as_array().into_iter().flatten().enumerate() {
            let Some(files) = g["files"].as_array() else {
                continue;
            };
            if let Some(slot) = files.iter().position(|f| f == name) {
                return Some(
                    json!({"title":log.title,"question":r["turn"]["question"],"images":r["turn"]["images"],"group":group,"slot":slot,"count":files.len()}),
                );
            }
        }
    }
    None
}

pub fn original_path(name: &str) -> Option<String> {
    let guard = LOG.lock().ok()?;
    let log = guard.as_ref()?;
    let media = super::images::folder()?;
    let mut key = name.to_string();
    let mut result = None;
    for _ in 0..12 {
        let Some(value) = log
            .records
            .values()
            .find_map(|row| row["image_sources"][&key].as_str())
        else {
            break;
        };
        let p = std::path::Path::new(value);
        result = Some(value.to_owned());
        if p.parent() != Some(&media) {
            break;
        }
        let Some(n) = p.file_name().and_then(|v| v.to_str()) else {
            break;
        };
        if n == key {
            break;
        }
        key = n.to_owned();
    }
    result
}

#[test]
fn missing_controls_on_refresh_do_not_erase_saved_details() {
    let mut log = Log {
        title: "fresh".into(),
        path: PathBuf::new(),
        records: BTreeMap::new(),
        dirty: false,
        draft: vec![],
    };
    let start = json!({"question":"q","images":0,"reply":"download","links":[[0,"download"]],"commands":[["已运行 1 条命令",["已运行 a"]],["已运行 1 条命令",["已运行 b"]]],"changes":{"files":[]}});
    log.put(1, &start);
    log.put(1,&json!({"question":"q","images":0,"reply":"download","links":[],"commands":[["已运行 1 条命令",[]]]}));
    assert_eq!(log.records[&1]["turn"]["links"], start["links"]);
    assert_eq!(log.records[&1]["details"], start["commands"]);
    assert_eq!(log.records[&1]["turn"]["changes"], start["changes"]);
    log.put(
        1,
        &json!({"question":"q","images":0,"reply":"new","links":[]}),
    );
    assert_eq!(log.records[&1]["turn"]["links"], json!([]));
}
