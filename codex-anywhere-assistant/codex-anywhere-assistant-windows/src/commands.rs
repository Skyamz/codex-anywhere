use super::*;
use std::collections::{BTreeSet, VecDeque};
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub title: String,
    pub number: usize,
    pub group: Option<usize>,
    pub item: Option<usize>,
}
static OPEN: Mutex<BTreeSet<Key>> = Mutex::new(BTreeSet::new());
static REQUEST: Mutex<VecDeque<Key>> = Mutex::new(VecDeque::new());
pub fn request_group(title: String, number: usize, group: Option<usize>) {
    REQUEST.lock().unwrap().push_back(Key {
        title,
        number,
        group,
        item: None,
    });
}
pub fn pending() -> Option<Key> {
    REQUEST.lock().unwrap().pop_front()
}
pub fn render(
    turn: &Value,
    line: &str,
    group: Option<usize>,
    rtf: &mut String,
    offset: &mut i32,
    links: &mut links::Links,
) {
    let key = Key {
        title: turn["record_title"].as_str().unwrap_or_default().into(),
        number: turn["record_number"].as_u64().unwrap_or_default() as usize,
        group,
        item: None,
    };
    let state = OPEN.lock().unwrap();
    let open = state.contains(&key);
    let start = *offset;
    preview::paragraph(rtf, turn, line, start, &mut links.marks);
    *offset += line.encode_utf16().count() as i32;
    let rows = group
        .and_then(|i| turn["details"][i][1].as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let need = rows.is_empty()
        || rows.len() < codex_anywhere::probe::command_count(line).unwrap_or(0)
        || line.starts_with("正在");
    links.marks.push(preview::Mark::Command(
        start,
        *offset,
        key.clone(),
        open,
        need,
    ));
    if !open {
        return;
    }
    if rows.is_empty() {
        let msg = "未读取到明细，请在 Codex 显示原消息后重试";
        rtf.push_str(r"\par\pard\li800\sb50\sa50\sl-295 {\cf3\fs18 ");
        rtf.push_str(&escape(msg));
        rtf.push('}');
        *offset += 1 + msg.encode_utf16().count() as i32;
    }
    for (i, row) in rows.iter().enumerate() {
        let Some(text) = row.as_str() else { continue };
        let child = Key {
            item: Some(i),
            ..key.clone()
        };
        let full = state.contains(&child);
        let caption = if full {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            let mut chars = text
                .chars()
                .map(|c| if c.is_whitespace() { ' ' } else { c });
            let mut s: String = chars.by_ref().take(61).collect();
            if chars.next().is_some() {
                s.push('…');
            }
            s
        };
        rtf.push_str(r"\par\pard\li775\ri95\sb60\sa45\sl-295\slmult0 {\cf3\fs18 ");
        rtf.push_str(&escape(&caption).replace(r"\par ", r"\line "));
        rtf.push('}');
        let begin = *offset + 1;
        *offset = begin + caption.encode_utf16().count() as i32;
        links
            .marks
            .push(preview::Mark::Command(begin, *offset, child, full, false));
    }
}
thread_local! {static DOWN:std::cell::RefCell<Option<Key>>=const{std::cell::RefCell::new(None)};}
pub unsafe fn click(ed: HWND, m: u32, l: LPARAM) -> bool {
    let y = (l.0 >> 16) as i16 as i32;
    let down = DOWN.take();
    for mark in links::marks() {
        let preview::Mark::Command(start, end, key, open, need) = mark else {
            continue;
        };
        let a = preview::point(ed, start).y;
        if y < a || y >= preview::point(ed, end).y + px(26) {
            continue;
        }
        if m == WM_LBUTTONDOWN {
            DOWN.set(Some(key));
            return true;
        }
        if down.as_ref() != Some(&key) {
            return false;
        }
        if open {
            OPEN.lock().unwrap().remove(&key);
        } else {
            OPEN.lock().unwrap().insert(key.clone());
            if need {
                REQUEST.lock().unwrap().push_back(key);
            }
        }
        scroll::hold();
        if let Ok(h) = GetParent(ed) {
            if !PAUSED.load(Ordering::SeqCst) {
                refresh(h);
            }
        }
        return true;
    }
    false
}

#[test]
fn expanded_rows_shift_following_links() {
    let key = Key {
        title: "unit".into(),
        number: 6,
        group: Some(0),
        item: None,
    };
    let line = "已运行 2 条命令";
    let reply = format!("{line}\r\n下载");
    let t = serde_json::json!({"record_title":"unit","record_number":6,"reply":reply,"links":[[reply.find("下载").unwrap(),"下载"]],"details":[[line,["已运行 a","已在 1s 内运行 b"]]]});
    OPEN.lock().unwrap().insert(key.clone());
    let (_, _, links) = summary(&Value::Null, &[t]);
    OPEN.lock().unwrap().remove(&key);
    assert_eq!(
        links
            .marks
            .iter()
            .filter(|m| matches!(m, preview::Mark::Command(..)))
            .count(),
        3
    );
    assert!(
        links::offset_for_test(&links)
            == format!("{line}\n已运行 a\n已在 1s 内运行 b\n")
                .encode_utf16()
                .count() as i32
    );
}
