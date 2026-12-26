use super::*;
use codex_anywhere::probe::changes::{activate, Action};
use windows::Win32::UI::Controls::{RichEdit::*, NMHDR};

#[derive(Clone, PartialEq)]
pub struct Links {
    pub marks: Vec<preview::Mark>,
    sources: Vec<(std::sync::Arc<Value>, usize)>,
    ranges: Vec<(i32, i32, usize)>,
}
static CURRENT: Mutex<Links> = Mutex::new(Links::empty());

impl Links {
    pub const fn empty() -> Self {
        Self {
            marks: Vec::new(),
            sources: Vec::new(),
            ranges: Vec::new(),
        }
    }
    // Wrapping a row interleaves fragments from different cells. Keep each
    // clickable fragment separate and shift everything following this row.
    pub fn reflow(&mut self, base: i32, old: i32, new: i32, pieces: &[(i32, i32, i32)]) {
        let mut ranges = Vec::new();
        for (a, b, id) in self.ranges.drain(..) {
            if b <= base {
                ranges.push((a, b, id));
            } else if a >= base + old {
                ranges.push((a + new - old, b + new - old, id));
            } else {
                for &(src, len, dst) in pieces {
                    let lo = a.max(src);
                    let hi = b.min(src + len);
                    if lo < hi {
                        ranges.push((dst + lo - src, dst + hi - src, id));
                    }
                }
            }
        }
        self.ranges = ranges;
    }
    pub fn insert_space(&mut self, at: i32, length: i32) {
        for (start, end, _) in &mut self.ranges {
            if *start >= at {
                *start += length;
                *end += length;
            }
        }
    }
    pub fn append(&mut self, turn: &Value, base_offset: i32) {
        let Some(reply) = turn["reply"].as_str() else {
            return;
        };
        let Some(items) = turn["links"].as_array().filter(|items| !items.is_empty()) else {
            return;
        };
        let source =
            std::sync::Arc::new(serde_json::json!({"question":turn["question"],"links":items}));
        // UIA offsets are UTF-8 bytes. RichEdit counts UTF-16 units and one CR per paragraph.
        let mut position = base_offset;
        for (line_no, line) in reply
            .trim()
            .lines()
            .filter(|line| line.is_empty() || !clean(line).is_empty())
            .enumerate()
        {
            if line_no > 0 {
                position += 1;
            }
            let base = line.as_ptr() as usize - reply.as_ptr() as usize;
            for (index, item) in items.iter().enumerate() {
                let (Some(offset), Some(label)) = (item[0].as_u64(), item[1].as_str()) else {
                    continue;
                };
                let Some(at) = (offset as usize).checked_sub(base) else {
                    continue;
                };
                if label.is_empty() || !line.get(at..).is_some_and(|rest| rest.starts_with(label)) {
                    continue;
                }
                let start = position + line[..at].encode_utf16().count() as i32;
                self.ranges.push((
                    start,
                    start + label.encode_utf16().count() as i32,
                    self.sources.len(),
                ));
                self.sources.push((source.clone(), index));
            }
            position += line.encode_utf16().count() as i32;
        }
    }
}
pub fn changed(links: &Links) -> bool {
    *CURRENT.lock().unwrap() != *links
}
pub unsafe fn install(ed: HWND, links: Links) {
    let mask = SendMessageW(ed, EM_GETEVENTMASK, WPARAM(0), LPARAM(0));
    SendMessageW(
        ed,
        EM_SETEVENTMASK,
        WPARAM(0),
        LPARAM(mask.0 | ENM_LINK as isize),
    );
    let format = CHARFORMATW {
        cbSize: std::mem::size_of::<CHARFORMATW>() as u32,
        dwMask: CFM_LINK | CFM_UNDERLINE | CFM_COLOR,
        crTextColor: COLORREF(0xad5c16),
        dwEffects: CFE_LINK | CFE_UNDERLINE,
        ..Default::default()
    };
    for &(start, end, _) in &links.ranges {
        SendMessageW(ed, 0xb1, WPARAM(start as usize), LPARAM(end as isize));
        SendMessageW(
            ed,
            EM_SETCHARFORMAT,
            WPARAM(SCF_SELECTION as usize),
            LPARAM(&format as *const _ as isize),
        );
    }
    if let Ok(h) = GetParent(ed) {
        if changed(&links) {
            hint::hide(h);
        }
        if links.ranges.is_empty()
            && !links
                .marks
                .iter()
                .any(|m| matches!(m, preview::Mark::Symbol(..)))
        {
            let _ = KillTimer(h, hint::TIMER);
        } else {
            SetTimer(h, hint::TIMER, 100, None);
        }
    }
    *CURRENT.lock().unwrap() = links;
}
pub unsafe fn notify(h: HWND, l: LPARAM) -> bool {
    let header = &*(l.0 as *const NMHDR);
    if header.idFrom != 10 || header.code != EN_LINK {
        return false;
    }
    let event = &*(l.0 as *const ENLINK);
    if event.msg != WM_LBUTTONUP {
        return false;
    }
    let range = event.chrg;
    let links = CURRENT.lock().unwrap().clone();
    let Some(&(_, _, index)) = links
        .ranges
        .iter()
        .find(|&&(a, b, _)| a == range.cpMin && b == range.cpMax)
    else {
        return false;
    };
    let (source, index) = links.sources[index].clone();
    hint::hide(h);
    if let Some(path) = source["links"][index][1].as_str().and_then(local_zip) {
        if let Err(e) = save_zip(h, &path) {
            status(h, &format!("保存失败：{e}"));
        }
        return true;
    }
    let Some(target) = TARGET.lock().unwrap().clone() else {
        status(h, "请先打开 Codex 中的原对话");
        return true;
    };
    if PAUSED.load(Ordering::SeqCst) || WORKING.swap(true, Ordering::SeqCst) {
        return true;
    }
    let handle = h.0 as usize;
    std::thread::spawn(move || {
        let message = activate(target, Action::Link((*source).clone(), index))
            .err()
            .unwrap_or("已请求 Codex 打开链接");
        *RESULT.lock().unwrap() = Some((String::new(), false, message.into()));
        let _ = PostMessageW(HWND(handle as _), DONE, WPARAM(0), LPARAM(0));
    });
    true
}
#[test]
fn repeated_downloads() {
    let reply = "  测试😀\r\n正在执行  条命令\r\n下载 与 下载";
    let mut links = Links::empty();
    links.append(
        &serde_json::json!({"reply":reply,"links":[[reply.find("下载").unwrap(),"下载"],[reply.rfind("下载").unwrap(),"下载"]]}),
    0);
    assert_eq!(links.ranges, [(5, 7, 0), (10, 12, 1)]);
}

pub fn at(pos: i32) -> Option<(i32, i32, Value, usize)> {
    let links = CURRENT.lock().unwrap();
    let &(start, end, index) = links
        .ranges
        .iter()
        .find(|&&(start, end, _)| pos >= start && pos < end)?;
    let (source, i) = &links.sources[index];
    Some((start, end, (**source).clone(), *i))
}

pub fn interactive_marks() -> Vec<preview::Mark> {
    CURRENT
        .lock()
        .unwrap()
        .marks
        .iter()
        .filter(|m| {
            matches!(
                m,
                preview::Mark::Photo(..)
                    | preview::Mark::Viewed(..)
                    | preview::Mark::Card(_, _, true)
                    | preview::Mark::Command(..)
            )
        })
        .cloned()
        .collect()
}
pub fn marks() -> Vec<preview::Mark> {
    CURRENT.lock().unwrap().marks.clone()
}

pub fn local_zip(label: &str) -> Option<std::path::PathBuf> {
    let rest = label.strip_prefix("下载 v")?;
    let (version, suffix) = rest.split_once(' ').unwrap_or((rest, ""));
    if !matches!(suffix, "" | "Windows 版" | "Windows 64 位版")
        || version.split('.').count() != 3
        || !version
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let path = std::env::current_exe()
        .ok()?
        .with_file_name(format!("codex-anywhere-{version}-win64.zip"));
    path.is_file().then_some(path)
}
unsafe fn save_zip(h: HWND, path: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut buf = vec![0u16; 32768];
    for (out, c) in buf.iter_mut().zip(path.file_name().unwrap().encode_wide()) {
        *out = c;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrFilter: w!("ZIP (*.zip)\0*.zip\0"),
        lpstrDefExt: w!("zip"),
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT,
        ..Default::default()
    };
    if GetSaveFileNameW(&mut dialog).as_bool() {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let to = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
        if !to
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return Err(std::io::Error::other("请选择 .zip 文件名"));
        }
        if to.canonicalize().ok() != Some(path.canonicalize()?) {
            std::fs::copy(path, &to)?;
        }
        status(h, "文件已保存");
    } else if CommDlgExtendedError().0 != 0 {
        return Err(std::io::Error::other("无法打开保存窗口"));
    }
    Ok(())
}
#[test]
fn historical_links_keep_their_own_targets() {
    let mut l = Links::empty();
    for (q, start) in [("one", 3), ("two", 28)] {
        l.append(
            &serde_json::json!({"question":q,"reply":"😀下载","links":[[4,"下载"]]}),
            start,
        );
    }
    assert_eq!(l.ranges, [(5, 7, 0), (30, 32, 1)]);
    assert_eq!(l.sources[0].0["question"], "one");
    assert_eq!(l.sources[1].0["question"], "two");
    assert_eq!(l.sources[1].1, 0);
}

#[test]
fn missing_images_keep_download_offset() {
    let t = serde_json::json!({"reply":"标题\r\n下载","links":[[8,"下载"]],"inline":[[1,1,null],[0,0,null]]});
    let (_, _, l) = super::summary(&Value::Null, &[t]);
    let label = "图片待同步 · 请在 Codex 中显示完整图片"
        .encode_utf16()
        .count() as i32;
    let start = 3 + 2 * (label + 1) + 1;
    assert_eq!(l.ranges, [(start, start + 2, 0)]);
}

#[test]
fn inspected_gallery_survives_collapsed_activity() {
    for reply in ["已查看 4 张图像\r\n下载", "下载"] {
        let turn = serde_json::json!({"reply":reply,"links":[[reply.find("下载").unwrap(),"下载"]],"viewed":[{"label":"已查看 4 张图像","files":[null,null,null,null]}]});
        let (_, _, links) = super::summary(&Value::Null, &[turn]);
        let rows: Vec<_> = links
            .marks
            .iter()
            .filter_map(|m| {
                if let preview::Mark::Viewed(_, paths) = m {
                    Some(paths.len())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(rows, [3, 1]);
        let start = "已查看 4 张图像".encode_utf16().count() as i32 + 3;
        assert_eq!(links.ranges, [(start, start + 2, 0)]);
    }
}

#[cfg(test)]
pub fn offset_for_test(l: &Links) -> i32 {
    l.ranges[0].0
}

#[test]
fn wrapped_row_preserves_download_targets() {
    let label = "下载 Windows 版";
    let row = format!("{}\t✅通过", "第一列的文字".repeat(18));
    let reply = format!("{row}\n{label}");
    let turn = serde_json::json!({"reply":reply,"links":[[row.len()+1,label],[row.find("通过").unwrap(),"通过"]]});
    let mut links = Links::empty();
    links.append(&turn, 0);
    let mut offset = 0;
    preview::table_row(&mut String::new(), &turn, &row, &mut offset, &mut links);
    assert!(offset > row.encode_utf16().count() as i32);
    assert_eq!(
        links.ranges[1],
        (
            offset + 1,
            offset + 1 + label.encode_utf16().count() as i32,
            1
        )
    );
    assert!(links.ranges[0].1 < offset);
    assert_eq!(links.ranges[0].1 - links.ranges[0].0, 2);
}
