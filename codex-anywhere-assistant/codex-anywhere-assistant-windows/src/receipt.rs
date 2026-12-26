//! Read-only receipt for one Android submission. No history search by text.
use super::*;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};

pub(super) struct Receipt {
    file: PathBuf,
    thread: String,
    offset: u64,
    expected: String,
    photos: usize,
    previous: Value,
    since: Instant,
    pending_rows: Vec<Value>,
    turn: Option<String>,
    messages: Vec<(String, String)>,
    done: bool,
    invalid: bool,
    echo: bool,
    background_seen: bool,
    wake: Option<Instant>,
}
impl Receipt {
    pub(super) fn start(view: &Value, text: &str, photos: usize) -> Option<Self> {
        if text.trim().is_empty() && photos == 0 {
            return None;
        }
        let (thread, file) = crate::sources::locate(view["title"].as_str()?)?;
        let f = File::open(&file).ok()?;
        let offset = f.metadata().ok()?.len();
        let mut head = String::new();
        BufReader::new(f.take(1024 * 1024))
            .read_line(&mut head)
            .ok()?;
        let meta: Value = serde_json::from_str(&head).ok()?;
        if meta["type"] != "session_meta" || meta["payload"]["id"] != thread {
            return None;
        }
        Some(Self {
            thread,
            file,
            offset,
            expected: sync_text(text),
            photos,
            since: Instant::now(),
            pending_rows: view["turns"]
                .as_array()?
                .iter()
                .filter(|r| r["fromReceipt"] == true)
                .cloned()
                .collect(),
            previous: view["turns"]
                .as_array()?
                .last()
                .cloned()
                .unwrap_or(Value::Null),
            turn: None,
            messages: vec![],
            done: false,
            invalid: false,
            echo: true,
            background_seen: false,
            wake: None,
        })
    }
    fn consume(&mut self, e: &Value) {
        if self.invalid || self.done || e["type"] != "event_msg" {
            return;
        }
        let p = &e["payload"];
        let Some(turn) = p["turn_id"].as_str().filter(|t| !t.is_empty()) else {
            return;
        };
        if matches!(p["type"].as_str(), Some("task_complete" | "turn_aborted"))
            && self.turn.as_deref() == Some(turn)
        {
            self.done = true;
            return;
        }
        if p["type"] != "item_completed" || p["thread_id"] != self.thread {
            return;
        }
        let i = &p["item"];
        let Some(contents) = i["content"].as_array() else {
            return;
        };
        if i["type"] == "UserMessage" {
            let images = contents
                .iter()
                .filter(|c| c["type"] == "local_image")
                .count();
            let raw = contents
                .iter()
                .filter(|c| c["type"] == "text")
                .filter_map(|c| c["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let body = if images > 0
                && raw
                    .trim_start()
                    .starts_with("# Files mentioned by the user:")
            {
                raw.split_once("## My request:")
                    .map(|(_, s)| s.trim_start_matches(['\r', '\n']))
                    .unwrap_or(&raw)
            } else {
                &raw
            };
            if self.turn.is_some() || images != self.photos || sync_text(body) != self.expected {
                self.invalid = true;
            } else {
                self.turn = Some(turn.to_owned());
            }
        } else if self.turn.as_deref() == Some(turn)
            && i["type"] == "AgentMessage"
            && matches!(i["phase"].as_str(), Some("commentary" | "final_answer"))
        {
            let Some(id) = i["id"].as_str() else {
                return;
            };
            if self.messages.iter().any(|(k, _)| k == id) {
                return;
            }
            let text = contents
                .iter()
                .filter(|c| c["type"] == "Text")
                .filter_map(|c| c["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.is_empty() {
                self.messages.push((id.into(), clean(&text)));
            }
        }
    }
    pub(super) fn poll(&mut self) -> bool {
        if self.invalid {
            return false;
        }
        if self.done {
            return self.turn.is_some();
        }
        let Ok(mut file) = File::open(&self.file) else {
            return false;
        };
        if !file.metadata().is_ok_and(|m| m.len() >= self.offset)
            || file.seek(SeekFrom::Start(self.offset)).is_err()
        {
            self.invalid = true;
            return false;
        }
        let mut r = BufReader::new(file.take(32 * 1024 * 1024));
        let mut line = Vec::new();
        while let Ok(n) = r.read_until(b'\n', &mut line) {
            if n == 0 || !line.ends_with(b"\n") {
                break;
            }
            self.offset += n as u64;
            if line.len() <= 65536
                || String::from_utf8_lossy(&line[..128]).contains("event_msg")
                || String::from_utf8_lossy(&line[line.len() - 128..]).contains("event_msg")
            {
                if let Ok(e) = serde_json::from_slice::<Value>(&line) {
                    self.consume(&e);
                }
            }
            line.clear();
            if self.invalid || self.done {
                break;
            }
        }
        self.turn.is_some() && !self.invalid
    }
    // Once the editor has cleared or changed, even identical text is a new draft.
    pub(super) fn echo(&self) -> Option<&str> {
        (self.echo && !self.invalid && self.turn.is_some() && !self.expected.is_empty())
            .then_some(self.expected.as_str())
    }
    fn mask_echo(&mut self, v: &mut Value) {
        if let Some(raw) = v["draft"].as_str() {
            if self.echo() == Some(sync_text(raw).as_str()) {
                v["draft"] = json!("");
            } else {
                self.echo = false;
            }
        }
    }
    // Arm the cursor before submission even if Windows has not yet turned off
    // the display. Never substitute a logged answer on a normal foreground turn.
    pub(super) fn refresh(&mut self, view: &mut Value, background: bool) -> bool {
        if background {
            self.background_seen = true;
            self.wake = None;
        } else if !self.background_seen {
            if self.since.elapsed() > Duration::from_secs(15) && view["running"] != true {
                return false;
            }
            return true;
        } else {
            // The UIA tree can be one or two polls behind the power notification.
            let wake = self.wake.get_or_insert_with(Instant::now);
            if wake.elapsed() > Duration::from_secs(4) {
                return false;
            }
            let last = view["turns"].as_array().and_then(|rs| rs.last());
            if last.is_some_and(|r| {
                r["number"] != self.previous["number"]
                    && r["q"].as_str().map(sync_text).as_deref() == Some(&self.expected)
            }) {
                return false;
            }
        }
        self.overlay(view)
    }
    pub(super) fn overlay(&mut self, v: &mut Value) -> bool {
        if !self.poll() {
            return !self.invalid && self.since.elapsed() < Duration::from_secs(12);
        }
        let Some(rows) = v["turns"].as_array_mut() else {
            return false;
        };
        let last_number = rows.last().and_then(|r| r["number"].as_u64()).unwrap_or(0);
        rows.extend(
            self.pending_rows
                .iter()
                .filter(|r| r["number"].as_u64().unwrap_or(0) > last_number)
                .cloned(),
        );
        let last = rows.last().unwrap_or(&Value::Null);
        let old = last["number"] == self.previous["number"] && last["q"] == self.previous["q"];
        if !old && last["q"].as_str().map(sync_text).as_deref() != Some(&self.expected) {
            return false;
        }
        let reply = self
            .messages
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        if old {
            rows.push(json!({"fromReceipt":true,"q":self.expected,"a":reply,"number":self.previous["number"].as_u64().unwrap_or(0)+1}));
        } else if let Some(row) = rows.last_mut() {
            if row["a"].as_str().unwrap_or("").len() < reply.len() {
                row["a"] = json!(reply);
            }
        }
        self.mask_echo(v);
        if self.done
            && !old
            && v["running"] == true
            && v["turns"]
                .as_array()
                .and_then(|rs| rs.last())
                .is_some_and(|r| r["fromReceipt"] != true)
        {
            return false;
        }
        v["running"] = json!(!self.done);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn fixture() -> (Receipt, Value) {
        let f = std::env::temp_dir().join(format!("codex-anywhere-{}.jsonl", token()));
        std::fs::write(&f, b"old\n").unwrap();
        let row = json!({"number":2,"q":"test","a":"old"});
        (
            Receipt {
                file: f,
                thread: "a".into(),
                offset: 4,
                expected: "test".into(),
                photos: 0,
                since: Instant::now(),
                pending_rows: vec![],
                previous: row.clone(),
                turn: None,
                messages: vec![],
                done: false,
                invalid: false,
                echo: true,
                background_seen: false,
                wake: None,
            },
            json!({"turns":[row],"draft":"test"}),
        )
    }
    fn user(text: &str) -> Value {
        json!({"type":"event_msg","payload":{"type":"item_completed","thread_id":"a","turn_id":"new","item":{"type":"UserMessage","content":[{"type":"text","text":text}]}}})
    }
    #[test]
    fn receipt_requires_new_complete_matching_record() {
        let (mut r, mut v) = fixture();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&r.file)
            .unwrap();
        let mut other = user("test");
        other["payload"]["thread_id"] = json!("b");
        writeln!(file, "{other}").unwrap();
        write!(file, "{}", user("test\n")).unwrap();
        assert!(!r.poll());
        writeln!(file).unwrap();
        assert!(r.overlay(&mut v));
        assert_eq!(v["draft"], "");
        assert_eq!(v["running"], true);
        assert_eq!(v["turns"].as_array().unwrap().len(), 2);
        for (turn, phase) in [
            ("old", "commentary"),
            ("new", "private"),
            ("new", "final_answer"),
            ("new", "final_answer"),
        ] {
            let e = json!({"type":"event_msg","payload":{"type":"item_completed","thread_id":"a","turn_id":turn,"item":{"id":"id","type":"AgentMessage","phase":phase,"content":[{"type":"Text","text":phase}]}}});
            writeln!(file, "{e}").unwrap();
        }
        writeln!(
            file,
            "{}",
            json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":"new"}})
        )
        .unwrap();
        assert!(r.overlay(&mut v));
        assert_eq!(v["running"], false);
        assert_eq!(v["turns"][1]["a"], "final_answer");
        drop(file);
        std::fs::remove_file(&r.file).unwrap();
    }
    #[test]
    fn locked_echo_expires_on_new_edit_or_clear() {
        for next in ["", "another"] {
            let (mut r, mut view) = fixture();
            assert!(r.echo().is_none());
            r.consume(&user("test"));
            r.mask_echo(&mut view);
            assert_eq!(view["draft"], "");
            assert_eq!(r.echo(), Some("test"));
            view["draft"] = json!(next);
            r.mask_echo(&mut view);
            assert_eq!(view["draft"], next);
            view["draft"] = json!("test");
            r.mask_echo(&mut view);
            assert_eq!(view["draft"], "test");
            std::fs::remove_file(&r.file).unwrap();
        }
    }
    #[test]
    fn display_off_mid_reply_then_wake_without_losing_answer() {
        let (mut r, mut v) = fixture();
        v["running"] = json!(true);
        r.consume(&user("test"));
        r.messages.push(("1".into(), "visible progress".into()));
        assert!(r.refresh(&mut v, false));
        assert_eq!(v["turns"].as_array().unwrap().len(), 1);
        let mut stale = v.clone();
        assert!(r.refresh(&mut v, true));
        assert_eq!(v["turns"][1]["a"], "visible progress");
        r.messages.push(("2".into(), "finished".into()));
        r.done = true;
        assert!(r.refresh(&mut stale, false));
        assert_eq!(stale["turns"][1]["a"], "visible progress\n\nfinished");
        let mut fresh = json!({"turns":[{"q":"test","a":"real UIA","number":3}]});
        assert!(!r.refresh(&mut fresh, false));
        assert_eq!(fresh["turns"][0]["a"], "real UIA");
        std::fs::remove_file(r.file).unwrap();
    }
    #[test]
    fn locked_two_consecutive_sends_while_uia_is_stale() {
        let (mut first, mut view) = fixture();
        let original = view.clone();
        first.consume(&user("test"));
        first.done = true;
        first.messages.push(("a".into(), "reply one".into()));
        assert!(first.overlay(&mut view));
        let (mut second, _) = fixture();
        second.previous = view["turns"][1].clone();
        second.pending_rows.push(second.previous.clone());
        second.expected = "next".into();
        second.consume(&user("next"));
        let mut next = original.clone();
        next["draft"] = json!("next");
        assert!(second.overlay(&mut next));
        assert_eq!(next["running"], true);
        assert_eq!(next["draft"], "");
        second.done = true;
        second.messages.push(("b".into(), "reply two".into()));
        let mut done = original;
        done["draft"] = json!("next");
        assert!(second.overlay(&mut done));
        assert_eq!(done["running"], false);
        assert_eq!(done["turns"].as_array().unwrap().len(), 3);
        assert_eq!(done["turns"][1]["a"], "reply one");
        assert_eq!(done["turns"][2]["a"], "reply two");
        assert_eq!(done["turns"][2]["number"], 4);
        for file in [first.file, second.file] {
            std::fs::remove_file(file).unwrap();
        }
    }
    #[test]
    fn photo_receipt_requires_correct_image_count_and_caption() {
        for (count, caption, matched) in [
            (2, "description", true),
            (1, "description", false),
            (2, "other", false),
            (2, "", true),
        ] {
            let (mut r, _) = fixture();
            r.photos = 2;
            r.expected = if caption.is_empty() {
                String::new()
            } else {
                "description".into()
            };
            let mut event = user(&format!(
                "\n# Files mentioned by the user:\n\n## My request:\n{caption}\n"
            ));
            let parts = event["payload"]["item"]["content"].as_array_mut().unwrap();
            for _ in 0..count {
                parts.push(json!({"type":"local_image"}));
            }
            r.consume(&event);
            assert_eq!(r.poll(), matched);
            std::fs::remove_file(r.file).unwrap();
        }
    }
    #[test]
    fn receipt_rejects_mismatch_and_truncation() {
        let (mut r, _) = fixture();
        r.consume(&user("different"));
        r.consume(&user("test"));
        assert!(!r.poll());
        r.invalid = false;
        std::fs::write(&r.file, b"").unwrap();
        assert!(!r.poll());
        std::fs::remove_file(&r.file).unwrap();
    }
    #[test]
    #[ignore = "requires explicitly selected local recording"]
    fn replay_receipt() {
        let title = std::env::var("REPLAY_TITLE").unwrap();
        let text = std::env::var("REPLAY_TEXT").unwrap();
        let mut view = json!({"title":title,"turns":[],"draft":text});
        let mut r = Receipt::start(&view, &text, 0).unwrap();
        r.offset = std::env::var("REPLAY_OFFSET").unwrap().parse().unwrap();
        assert!(r.overlay(&mut view));
        assert!(r.done);
        assert_eq!(r.messages.len(), 2);
        assert_eq!(view["draft"], "");
        assert_eq!(view["running"], false);
        assert_eq!(view["turns"][0]["q"], text);
        assert!(view["turns"][0]["a"].as_str().unwrap().len() > 30);
    }
}
