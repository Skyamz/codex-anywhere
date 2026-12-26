#![windows_subsystem = "windows"]
use codex_anywhere::probe::{interrupt, responding, submit_with_files, target, Target};
mod add_panel;
mod background;
mod card;
mod commands;
mod hint;
mod history;
mod images;
mod links;
mod menu;
mod mirror;
mod preview;
mod question_panel;
mod remote;
mod scroll;
mod sources;
mod quota;
mod ui;
mod viewer;
mod widgets;
use codex_anywhere::probe::sync_text;
use mirror::{plan, Plan};
use ui::px;
static SENT: Mutex<Option<mirror::Sent>> = Mutex::new(None);
static BASE: Mutex<Option<String>> = Mutex::new(None);
static REMOTE: Mutex<Option<String>> = Mutex::new(None);
static SKIP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<String>> = Mutex::new(None);
static CHOICE: AtomicBool = AtomicBool::new(false);
static AUTO: AtomicBool = AtomicBool::new(false);
unsafe fn choices(h: HWND, visible: bool) {
    if CHOICE.swap(visible, Ordering::SeqCst) != visible {
        if let Ok(label) = GetDlgItem(h, 19) {
            let _ = ShowWindow(label, if visible { SW_HIDE } else { SW_SHOWNA });
        }
        for id in [15, 17] {
            let _ = ShowWindow(
                GetDlgItem(h, id).unwrap_or_default(),
                if visible { SW_SHOWNA } else { SW_HIDE },
            );
        }
    }
}
unsafe fn pull(h: HWND, remote: String) {
    let ed = GetDlgItem(h, 14).unwrap_or_default();
    let mut start = 0u32;
    let mut end = 0u32;
    SendMessageW(
        ed,
        0xb0,
        WPARAM((&mut start as *mut u32) as usize),
        LPARAM((&mut end as *mut u32) as isize),
    );
    let old_len = GetWindowTextLengthW(ed) as u32;
    let new = remote.replace('\n', "\r\n");
    let n = new.encode_utf16().count() as u32;
    let _ = SetWindowTextW(ed, &HSTRING::from(new));
    let (a, b) = if start == end && end == old_len {
        (n, n)
    } else {
        (start.min(n), end.min(n))
    };
    SendMessageW(ed, 0xb1, WPARAM(a as usize), LPARAM(b as isize));
    *BASE.lock().unwrap() = Some(remote);
    choices(h, false);
}
unsafe fn reconcile(h: HWND, remote: Option<String>, changed: bool) -> bool {
    if let Some(draft) = remote.as_deref() {
        let mut sent = SENT.lock().unwrap();
        if sent.as_ref().is_some_and(|s| s.stale(draft)) {
            return false;
        }
        *sent = None;
    }
    let local = sync_text(&input(h));
    let mut base = BASE.lock().unwrap().clone();
    if changed {
        if base.as_ref() == Some(&local) && !local.is_empty() && remote.as_deref() == Some("") {
            pull(h, String::new());
        }
        *BASE.lock().unwrap() = None;
        base = None;
    }
    *REMOTE.lock().unwrap() = remote.clone();
    let Some(r) = remote else {
        choices(h, false);
        return false;
    };
    match plan(base.as_deref(), &sync_text(&input(h)), &r) {
        Plan::Same => {
            *BASE.lock().unwrap() = Some(r);
            choices(h, false)
        }
        Plan::Pull => pull(h, r),
        Plan::Push => {
            let client_active = TARGET
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(Target::foreground);
            if client_active
                && IsWindowVisible(h).as_bool()
                && !codex_anywhere::probe::background_input()
                && NOTICE.lock().unwrap().is_empty()
            {
                transfer(h, false, true)
            }
        }
        Plan::Conflict => {
            choices(h, true);
            status(h, "草稿不同，请选择保留哪一边");
            return true;
        }
    }
    false
}
const DONE: u32 = WM_APP + 3;
static TARGET: Mutex<Option<Target>> = Mutex::new(None);
static WORKING: AtomicBool = AtomicBool::new(false);
static NOTICE: Mutex<String> = Mutex::new(String::new());
static RESULT: Mutex<Option<(String, bool, String)>> = Mutex::new(None);
unsafe fn input(h: HWND) -> String {
    let e = GetDlgItem(h, 14).unwrap_or_default();
    let mut buf = vec![0; GetWindowTextLengthW(e) as usize + 1];
    let n = GetWindowTextW(e, &mut buf);
    String::from_utf16_lossy(&buf[..n as usize])
}
unsafe fn clear_sent(h: HWND, submitted: &str) {
    *SENT.lock().unwrap() = Some(mirror::Sent::new(sync_text(submitted)));
    *REMOTE.lock().unwrap() = Some(String::new());
    *BASE.lock().unwrap() = Some(String::new());
    if let Some(next) = mirror::after_send(&input(h), submitted) {
        let ed = GetDlgItem(h, 14).unwrap_or_default();
        let _ = SetWindowTextW(ed, &HSTRING::from(next));
        SendMessageW(ed, 0xb1, WPARAM(i32::MAX as usize), LPARAM(-1));
        let _ = InvalidateRect(ed, None, true);
    }
}
unsafe fn status(h: HWND, s: &str) {
    let _ = SetWindowTextW(GetDlgItem(h, 12).unwrap_or_default(), &HSTRING::from(s));
}
static STOP_MODE: AtomicBool = AtomicBool::new(false);
unsafe fn set_stop_mode(h: HWND, active: bool) {
    if STOP_MODE.swap(active, Ordering::SeqCst) != active {
        if let Ok(button) = GetDlgItem(h, 16) {
            let _ = SetWindowTextW(
                button,
                if active {
                    w!("停止生成")
                } else {
                    w!("发送")
                },
            );
            let _ = InvalidateRect(button, None, false);
        }
    }
}
unsafe fn request_stop(h: HWND) {
    if PAUSED.load(Ordering::SeqCst) {
        status(h, "请先继续同步，确认目标对话");
        return;
    }
    let Some(dest) = TARGET.lock().unwrap().clone() else {
        return;
    };
    if WORKING.swap(true, Ordering::SeqCst) {
        return;
    }
    AUTO.store(false, Ordering::SeqCst);
    PENDING.lock().unwrap().take();
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    status(h, "正在请求停止…");
    let owner = h.0 as usize;
    std::thread::spawn(move || {
        let msg = interrupt(owner, dest).err().unwrap_or("已请求停止");
        *RESULT.lock().unwrap() = Some((String::new(), false, msg.into()));
        let _ = PostMessageW(HWND(owner as _), DONE, WPARAM(0), LPARAM(0));
    });
}
unsafe fn transfer(h: HWND, send: bool, auto: bool) {
    if send && question_panel::visible() {
        status(h, "请在问题卡上确认选项");
        return;
    }
    if send && STOP_MODE.load(Ordering::SeqCst) {
        status(h, "正在回复，点击右侧方块可停止");
        return;
    }
    if menu::pending() {
        if send {
            status(h, "模型设置同步中，请稍后发送")
        }
        return;
    }
    if PAUSED.load(Ordering::SeqCst) {
        status(h, "请先继续同步，确认目标对话");
        return;
    }
    if send && CHOICE.load(Ordering::SeqCst) {
        status(h, "请先解决草稿冲突");
        return;
    }
    if WORKING.swap(true, Ordering::SeqCst) {
        if send && AUTO.load(Ordering::SeqCst) {
            *PENDING.lock().unwrap() = Some(input(h));
        }
        return;
    }
    AUTO.store(auto, Ordering::SeqCst);
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    let base = if !send && !auto {
        REMOTE.lock().unwrap().clone()
    } else {
        BASE.lock().unwrap().clone()
    };
    let files = images::files();
    let text = input(h);
    let dest = TARGET.lock().unwrap().clone();
    if !auto {
        status(h, "正在核对 Codex 输入框…");
    }
    let handle = h.0 as usize;
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            dest.ok_or("请等待 Codex 连接").and_then(|t| {
                submit_with_files(
                    if auto { 0 } else { handle },
                    t,
                    &sync_text(&text),
                    send,
                    base.as_deref(),
                    &files,
                )
            })
        })
        .unwrap_or(Err("请检查 Codex 输入框"));
        let msg = match result {
            Ok(()) if send => "已点击发送，等待回复…",
            Ok(()) => "",
            Err(e) => e,
        };
        *RESULT.lock().unwrap() = Some((text, result.is_ok() && send, msg.into()));
        let _ = PostMessageW(HWND(handle as _), DONE, WPARAM(0), LPARAM(0));
    });
}

use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use windows::{
    core::{w, Result, HSTRING},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
const TRAY: u32 = WM_APP + 1;
const READY: u32 = WM_APP + 2;
static BUSY: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static REPORT: Mutex<(
    String,
    String,
    Option<Target>,
    Option<String>,
    String,
    Option<bool>,
    links::Links,
    Vec<String>,
    bool,
    Value,
    Value,
)> = Mutex::new((
    String::new(),
    String::new(),
    None,
    None,
    String::new(),
    None,
    links::Links::empty(),
    Vec::new(),
    false,
    Value::Null,
    Value::Null,
));
static LAST: Mutex<String> = Mutex::new(String::new());
fn escape(text: &str) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for c in text.encode_utf16() {
        match c {
            13 => (),
            10 => s.push_str(r"\par "),
            9 => s.push_str(r"\u9?"),
            32..=126 if !matches!(c, 92 | 123 | 125) => s.push(c as u8 as char),
            _ => {
                let _ = write!(s, r"\u{}?", c as i16);
            }
        }
    }
    s
}
fn summary(v: &Value, records: &[Value]) -> (String, String, links::Links) {
    let u = &v["windows"][0]["uia"];
    let t = &u["turn"];
    let q = t["question"].as_str().unwrap_or_default().trim();
    let a = clean(t["reply"].as_str().unwrap_or_default().trim());
    let active = responding(u);
    let mut rtf = String::from(
        r"{\rtf1\ansi\deff0\uc1{\fonttbl{\f0\fnil\fcharset134 Microsoft YaHei UI;}{\f1\fnil Segoe UI Symbol;}}{\colortbl;\red35\green36\blue38;\red28\green29\blue32;\red112\green114\blue119;\red64\green71\blue79;\red13\green137\blue84;\red202\green53\blue43;}\viewkind4\f0\fs21\cf1 ",
    );
    let mut offset = 0;
    let mut links = links::Links::empty();
    let mut turns = records;
    if turns.is_empty() && (!q.is_empty() || !a.is_empty()) {
        turns = std::slice::from_ref(t)
    }
    for (i, turn) in turns.iter().enumerate() {
        if i > 0 {
            rtf += r"\par ";
            offset += 1;
        }
        let mut question = turn["question"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned();
        let shown = images::append(turn, "photos", &mut rtf, &mut offset, &mut links.marks);
        if let Some(images) = turn["images"]
            .as_u64()
            .map(|n| n.saturating_sub(shown as u64))
            .filter(|n| *n > 0)
        {
            question = format!("[图片 × {images}] {question}");
        }
        if !question.is_empty() {
            let question = preview::question_text(&question);
            let multiline = question.contains('\n')
                || question
                    .chars()
                    .map(|c| if c.is_ascii() { 1 } else { 2 })
                    .sum::<usize>()
                    > 48;
            rtf += if multiline { r"\pard\ql" } else { r"\pard\qr" };
            rtf += r"\li1200\ri300\sb405\sa240\sl-340\slmult0 {\cf2 ";
            let length = question.encode_utf16().filter(|c| *c != 13).count() as i32;
            links
                .marks
                .push(preview::Mark::Bubble(offset, offset + length));
            rtf += &escape(&question).replace(r"\par ", r"\line ");
            rtf += r"}\par ";
            offset += length + 1;
        }
        rtf += r"\pard\ql\li40\ri60\sb80\sa55\sl-345\slmult0 ";
        links.append(turn, offset);
        let text = clean(turn["reply"].as_str().unwrap_or_default().trim());
        let mut cmd_index = 0;
        if !text
            .lines()
            .any(|line| codex_anywhere::probe::command_count(line).is_some())
        {
            let base = offset;
            for (i, group) in turn["details"].as_array().into_iter().flatten().enumerate() {
                let Some(label) = group[0].as_str() else {
                    continue;
                };
                commands::render(turn, label, Some(i), &mut rtf, &mut offset, &mut links);
                rtf += r"\par ";
                offset += 1;
            }
            links.insert_space(base, offset - base);
        }
        let mut inline: Vec<_> = turn["inline"].as_array().into_iter().flatten().collect();
        inline.sort_by_key(|e| e[0].as_u64());
        let mut pics = inline.iter().peekable();
        let mut started = false;
        let mut groups = turn["viewed"]
            .as_array()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .into_iter();
        // Completed Codex replies collapse the activity transcript.
        if !text.lines().any(codex_anywhere::probe::image_activity) {
            let base = offset;
            for group in groups.by_ref() {
                let Some(label) = group["label"].as_str() else {
                    continue;
                };
                preview::paragraph(&mut rtf, turn, label, offset, &mut links.marks);
                offset += label.encode_utf16().count() as i32;
                images::viewed(group, &mut rtf, &mut offset, &mut links);
                rtf += r"\par ";
                offset += 1;
            }
            links.insert_space(base, offset - base);
        }
        let mut lines = text.lines().peekable();
        let mut index = 0;
        loop {
            while let Some(pic) = pics
                .next_if(|p| p[1].as_u64().unwrap_or_default() <= index || lines.peek().is_none())
            {
                let before = offset;
                let one = serde_json::json!({"illustrations":[pic[2]]});
                if images::append(
                    &one,
                    "illustrations",
                    &mut rtf,
                    &mut offset,
                    &mut links.marks,
                ) == 0
                {
                    let label = "图片待同步 · 请在 Codex 中显示完整图片";
                    rtf.push_str(r"\par\pard\li415\sb80\sa70\sl-345 {\cf3\fs18 ");
                    rtf += &escape(label);
                    rtf.push('}');
                    links
                        .marks
                        .push(preview::Mark::Symbol(offset + 1, preview::Icon::Image));
                    offset += 1 + label.encode_utf16().count() as i32;
                }
                links.insert_space(before, offset - before + i32::from(!started));
                started = true;
            }
            let Some(line) = lines.next() else { break };
            if started {
                rtf += r"\par ";
                offset += 1;
            }
            let command = codex_anywhere::probe::command_count(line).is_some();
            let summary = (line.starts_with("用时 ") || line.starts_with("Worked for "))
                && turn["details"].is_null();
            if line.contains('\t') {
                preview::table_row(&mut rtf, turn, line, &mut offset, &mut links);
            } else if command || summary {
                let start = offset;
                commands::render(
                    turn,
                    line,
                    command.then_some(cmd_index),
                    &mut rtf,
                    &mut offset,
                    &mut links,
                );
                let end = start + line.encode_utf16().count() as i32;
                links.insert_space(end, offset - end);
                if command {
                    cmd_index += 1;
                }
            } else {
                preview::paragraph(&mut rtf, turn, line, offset, &mut links.marks);
                offset += line.encode_utf16().count() as i32;
            }
            if codex_anywhere::probe::image_activity(line) {
                if let Some(group) = groups.next() {
                    let before = offset;
                    images::viewed(group, &mut rtf, &mut offset, &mut links);
                    links.insert_space(before, offset - before);
                }
            }
            started = true;
            index += 1;
        }
        if inline.is_empty() {
            images::append(
                turn,
                "illustrations",
                &mut rtf,
                &mut offset,
                &mut links.marks,
            );
        }
        card::append(
            &mut rtf,
            &mut offset,
            &mut links.marks,
            &turn["changes"],
            i + 1 == turns.len()
                && turn["question"] == t["question"]
                && turn["changes"] == t["changes"]
                && u["away"] != true,
        );
    }
    if turns.is_empty() && !active {
        rtf += r"\cf3 ";
        rtf += &escape(if v["found"] == true {
            "等待对话内容…"
        } else {
            "请打开 Codex 对话窗口"
        })
    }
    // RichEdit applies paragraph indentation when it reads the closing paragraph mark.
    rtf.push_str(r"\par\pard\fs1\sl-10 }");
    (
        format!("{q}\0{rtf}"),
        if active && a.is_empty() {
            "正在处理…".into()
        } else {
            String::new()
        },
        links,
    )
}
#[test]
fn processing_status_only_before_visible_output() {
    let mut report = serde_json::json!({"windows":[{"uia":{
        "actions":[{"action":"stop","offscreen":false}],
        "turn":{"reply":"","activities":["正在思考"]}
    }}]});
    assert_eq!(summary(&report, &[]).1, "正在处理…");
    for label in ["正在思考", "正在执行 2 条命令", "回复正文"] {
        report["windows"][0]["uia"]["turn"]["reply"] = label.into();
        let (body, status, _) = summary(&report, &[]);
        assert!(body.contains(&escape(label)));
        assert!(status.is_empty());
    }
}
unsafe fn display(ed: HWND, body: &str) {
    if body.starts_with(r"{\rtf") {
        // EM_SETTEXTEX accepts ASCII RTF with escaped UTF-16 code units.
        let opts = [0u32, 0u32];
        // RichEdit sometimes consumes the tab before an emoji containing VS16.
        // In the preview only, render the base glyph with a zero-width word
        // joiner in place of VS16. Both occupy exactly one UTF-16 position.
        let bytes = std::ffi::CString::new(body.replace(r"\u-497?", r"\u8288?")).unwrap();
        SendMessageW(
            ed,
            WM_USER + 97,
            WPARAM(opts.as_ptr() as usize),
            LPARAM(bytes.as_ptr() as isize),
        );
    } else {
        let _ = SetWindowTextW(ed, &HSTRING::from(body));
    }
}
unsafe fn refresh(h: HWND) {
    if WORKING.load(Ordering::SeqCst) || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = h.0 as usize;
    std::thread::spawn(move || {
        let s = std::panic::catch_unwind(|| {
            let v = codex_anywhere::probe::live();
            let saved = history::sync(&v["windows"][0]["uia"]);
            remote::publish(&v, saved.as_deref().unwrap_or_default());
            let (a, mut b, links) = summary(&v, saved.as_deref().unwrap_or_default());
            if saved.is_err() {
                b = "聊天日志写入失败，请检查本地存储".into();
            }
            (
                a,
                b,
                target(&v),
                remote::mirror_draft(&v),
                v["windows"][0]["uia"]["model"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                v["windows"][0]["uia"]["fast"].as_bool(),
                links,
                serde_json::from_value(v["windows"][0]["uia"]["files"].clone()).unwrap_or_default(),
                responding(&v["windows"][0]["uia"]),
                v["windows"][0]["uia"]["question_card"].clone(),
                v["windows"][0]["uia"]["widget"].clone(),
            )
        })
        .unwrap_or_else(|_| {
            (
                "读取失败，正在重试".into(),
                "读取失败".into(),
                None,
                None,
                String::new(),
                None,
                links::Links::empty(),
                Vec::new(),
                false,
                Value::Null,
                Value::Null,
            )
        });
        *REPORT.lock().unwrap() = s;
        let _ = PostMessageW(HWND(handle as _), READY, WPARAM(0), LPARAM(0));
    });
}
// Owned by the process. Reuse the correctly sized resource across repaint and restore.
unsafe fn app_icon(size: i32) -> HICON {
    static ICONS: Mutex<Vec<(i32, usize)>> = Mutex::new(Vec::new());
    let mut icons = ICONS.lock().unwrap();
    if let Some((_, handle)) = icons.iter().find(|(n, _)| *n == size) {
        return HICON(*handle as _);
    }
    let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
    let icon = LoadImageW(
        instance,
        windows::core::PCWSTR(101usize as _),
        IMAGE_ICON,
        size,
        size,
        LR_DEFAULTCOLOR,
    )
    .map(|handle| HICON(handle.0))
    .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
    icons.push((size, icon.0 as usize));
    icon
}
unsafe fn tray(h: HWND, op: NOTIFY_ICON_MESSAGE) -> bool {
    let mut n = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: app_icon(GetSystemMetrics(SM_CXSMICON)),
        ..Default::default()
    };
    for (d, c) in n
        .szTip
        .iter_mut()
        .zip("Codex Anywhere · 单击恢复".encode_utf16())
    {
        *d = c
    }
    Shell_NotifyIconW(op, &n).as_bool()
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCCALCSIZE if w.0 != 0 => {
            let data = l.0 as *mut NCCALCSIZE_PARAMS;
            let top = (*data).rgrc[0].top;
            DefWindowProcW(h, m, w, l);
            (*data).rgrc[0].top = top
                + if IsZoomed(h).as_bool() {
                    GetSystemMetrics(SM_CYFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER)
                } else {
                    1
                };
        }
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            let _ = ScreenToClient(h, &mut pt);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            if pt.x < 0 || pt.x >= r.right || pt.y >= r.bottom {
                return DefWindowProcW(h, m, w, l);
            }
            return LRESULT(if pt.y < px(4) && !IsZoomed(h).as_bool() {
                HTTOP
            } else if pt.y < px(42) {
                HTCAPTION
            } else {
                HTCLIENT
            } as isize);
        }
        WM_COMMAND if (101..=112).contains(&w.0) => question_panel::click(h, w.0 - 101),
        question_panel::FINISHED => question_panel::finish(h),
        WM_COMMAND if w.0 == 18 => {
            if PAUSED.load(Ordering::SeqCst)
                || menu::pending()
                || WORKING.swap(true, Ordering::SeqCst)
            {
                return LRESULT(0);
            }
            SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
            status(h, "正在补全历史，Codex 将自动滚动…");
            let handle = h.0 as usize;
            std::thread::spawn(move || {
                let message = match history::import() {
                    Ok(count) => format!("已保存 {count} 轮对话"),
                    Err(_) => "读取历史失败，请检查 Codex 会话和日志目录".into(),
                };
                *RESULT.lock().unwrap() = Some((String::new(), false, message));
                let _ = PostMessageW(HWND(handle as _), DONE, WPARAM(0), LPARAM(0));
            });
        }
        WM_COMMAND if (130..=135).contains(&w.0) => widgets::command(h, w.0),
        WM_COMMAND if (140..148).contains(&w.0) => widgets::select(h, w.0 - 140),
        widgets::READY => widgets::ready(h),
        WM_COMMAND if w.0 == 150 => remote::menu(h),
        remote::NOTICE => remote::notice(h),
        remote::ACTION => remote::dispatch(h),
        WM_COMMAND if w.0 == 30 => add_panel::toggle(h),
        add_panel::READY => add_panel::ready(h),
        WM_ACTIVATE if w.0 & 65535 == 0 => {
            add_panel::dismiss(h);
            widgets::dismiss(h);
            return DefWindowProcW(h, m, w, l);
        }
        WM_COMMAND if w.0 == 31 => images::menu(h),
        WM_COMMAND if w.0 == 33 => images::preview(h),
        WM_COMMAND if w.0 == 20 => {
            let _ = ShowWindow(h, SW_MINIMIZE);
        }
        WM_COMMAND if w.0 == 21 => {
            let _ = ShowWindow(
                h,
                if IsZoomed(h).as_bool() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            );
        }
        WM_COMMAND if w.0 == 22 => {
            let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        WM_GETMINMAXINFO => {
            let a = &mut *(l.0 as *mut MINMAXINFO);
            a.ptMinTrackSize = POINT {
                x: px(460),
                y: px(430),
            };
        }
        WM_PAINT => ui::paint(h),
        WM_NOTIFY if links::notify(h, l) => return LRESULT(1),
        WM_NOTIFY => return ui::slider(l).unwrap_or_else(|| DefWindowProcW(h, m, w, l)),
        WM_DRAWITEM => ui::draw(l),
        WM_SIZE if w.0 != SIZE_MINIMIZED as usize => ui::layout(h),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            if m == WM_CTLCOLOREDIT {
                return DefWindowProcW(h, m, w, l);
            }
            let dc = HDC(w.0 as _);
            let _ = SetTextColor(dc, COLORREF(0x707070));
            let _ = SetBkMode(dc, TRANSPARENT);
            return LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize);
        }
        WM_TIMER if w.0 == hint::TIMER => hint::tick(h),
        WM_TIMER if w.0 == menu::SYNC_TIMER => menu::flush(h),
        WM_TIMER if w.0 == 2 => {
            let _ = KillTimer(h, 2);
            NOTICE.lock().unwrap().clear();
        }
        WM_TIMER if w.0 == 1 && !PAUSED.load(Ordering::SeqCst) => refresh(h),
        WM_COMMAND if w.0 & 65535 == 28 && w.0 >> 16 == 1 => menu::select(h, HWND(l.0 as _)),
        WM_COMMAND if matches!(w.0, 19 | 23 | 24) => menu::command(h, w.0),
        WM_HSCROLL if l.0 != 0 && GetDlgCtrlID(HWND(l.0 as _)) == 25 && (w.0 & 65535) == 8 => {
            menu::command(h, 25)
        }
        menu::READY_MENU => menu::ready(h),
        WM_COMMAND if w.0 == 13 => {
            let paused = !PAUSED.fetch_xor(true, Ordering::SeqCst);
            let _ = SetWindowTextW(
                GetDlgItem(h, 13).unwrap_or_default(),
                if paused {
                    w!("继续同步")
                } else {
                    w!("暂停同步")
                },
            );
            if paused {
                remote::stop();
                remote::label(h);
                question_panel::update(h, Value::Null);
            }
            if !paused {
                refresh(h)
            } else {
                let _ = SetWindowTextW(GetDlgItem(h, 12).unwrap_or_default(), w!("同步已暂停"));
            }
        }
        viewer::FALLBACK => {
            viewer::fallback(h);
            return LRESULT(0);
        }
        READY => {
            BUSY.store(false, Ordering::SeqCst);
            if !PAUSED.load(Ordering::SeqCst) {
                if SKIP.swap(false, Ordering::SeqCst)
                    || WORKING.load(Ordering::SeqCst)
                    || (!IsWindowVisible(h).as_bool() && !remote::active())
                {
                    return LRESULT(0);
                }
                let (body, status, dest, remote, model, fast, links, files, active, card, widget) =
                    REPORT.lock().unwrap().clone();
                if !menu::pending() {
                    if let Some(f) = fast {
                        menu::set_fast(h, f);
                    } else if model.is_empty() {
                        menu::set_fast(h, false);
                    }
                    menu::label(h, &model);
                }
                let changed = dest != *TARGET.lock().unwrap();
                if changed && !WORKING.load(Ordering::SeqCst) && remote.is_some() {
                    let q = body.split_once('\0').map(|(q, _)| q).unwrap_or_default();
                    let draft = sync_text(&input(h));
                    let previous = LAST
                        .lock()
                        .unwrap()
                        .split_once('\0')
                        .map(|(q, _)| q.to_owned());
                    if previous.as_deref().is_some_and(|old| old != q)
                        && !q.is_empty()
                        && draft.trim() == q.trim()
                        && BASE.lock().unwrap().as_deref() == Some(draft.as_str())
                        && remote
                            .as_deref()
                            .is_some_and(|r| r.is_empty() || r == draft)
                        && !composing(GetDlgItem(h, 14).unwrap_or_default())
                    {
                        clear_sent(h, &input(h));
                    }
                }
                set_stop_mode(h, active && dest.is_some());
                if changed {
                    add_panel::dismiss(h);
                    widgets::dismiss(h);
                }
                *TARGET.lock().unwrap() = dest;
                widgets::update(h, widget);
                question_panel::update(h, card);
                images::update(h, files);
                // Keep validation state fresh in the tray. Do not render the chat
                // or push a local draft from a hidden window.
                if !IsWindowVisible(h).as_bool() {
                    if !composing(GetDlgItem(h, 14).unwrap_or_default()) {
                        reconcile(h, remote, changed);
                    }
                    return LRESULT(0);
                }
                let mut last = LAST.lock().unwrap();
                if *last != body || links::changed(&links) {
                    let ed = GetDlgItem(h, 10).unwrap_or_default();
                    let (question, reply) = body.split_once('\0').unwrap_or(("", body.as_str()));
                    let prev = last.split_once('\0').map(|x| x.0);
                    let position = scroll::save(ed);
                    SendMessageW(ed, WM_SETREDRAW, WPARAM(0), LPARAM(0));
                    display(ed, reply);
                    links::install(ed, links);
                    SendMessageW(ed, 0x00b1, WPARAM(i32::MAX as usize), LPARAM(-1));
                    SendMessageW(ed, WM_SETREDRAW, WPARAM(1), LPARAM(0));
                    scroll::restore(ed, position, prev != Some(question) || changed);
                    let _ = InvalidateRect(ed, None, false);
                    *last = body;
                }

                let conflict = if composing(GetDlgItem(h, 14).unwrap_or_default()) {
                    false
                } else {
                    reconcile(h, remote, changed)
                };
                if !menu::pending()
                    && !conflict
                    && !WORKING.load(Ordering::SeqCst)
                    && NOTICE.lock().unwrap().is_empty()
                {
                    self::status(h, &status)
                }
            }
        }
        WM_COMMAND if w.0 == 16 && STOP_MODE.load(Ordering::SeqCst) => request_stop(h),
        WM_COMMAND if w.0 == 15 || w.0 == 16 => transfer(h, w.0 == 16, false),
        WM_COMMAND if w.0 == 17 => {
            if !PAUSED.load(Ordering::SeqCst) {
                let r = REMOTE.lock().unwrap().clone();
                if let Some(r) = r {
                    pull(h, r)
                }
            }
        }
        WM_COMMAND if w.0 & 65535 == 14 && w.0 >> 16 == 0x300 => {
            let _ = InvalidateRect(HWND(l.0 as _), None, true);
            NOTICE.lock().unwrap().clear();
        }
        DONE => {
            if let Some((text, sent, msg)) = RESULT.lock().unwrap().take() {
                if msg.is_empty() || sent {
                    *BASE.lock().unwrap() = Some(if sent {
                        String::new()
                    } else {
                        sync_text(&text)
                    });
                    choices(h, false);
                }
                if sent {
                    clear_sent(h, &text);
                    images::update(h, Vec::new());
                }
                status(h, &msg);
                *NOTICE.lock().unwrap() = msg;
                let _ = SetTimer(h, 2, if sent { 1700 } else { 6000 }, None);
            }
            WORKING.store(false, Ordering::SeqCst);
            let pending = PENDING.lock().unwrap().take();
            if pending.as_deref() == Some(input(h).as_str()) && NOTICE.lock().unwrap().is_empty() {
                transfer(h, true, false)
            }
        }
        WM_SIZE if w.0 == SIZE_MINIMIZED as usize => {
            widgets::dismiss(h);
            add_panel::dismiss(h);
            menu::dismiss(h);
            if tray(h, NIM_ADD) {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
        msg if msg >= 0xc000
            && msg == RegisterWindowMessageW(w!("TaskbarCreated"))
            && !IsWindowVisible(h).as_bool() =>
        {
            if !tray(h, NIM_ADD) {
                let _ = ShowWindow(h, SW_RESTORE);
            }
        }
        TRAY if l.0 as u32 == WM_LBUTTONUP || l.0 as u32 == WM_RBUTTONUP => {
            tray(h, NIM_DELETE);
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
            if !PAUSED.load(Ordering::SeqCst) {
                refresh(h);
            }
        }
        WM_POWERBROADCAST => {
            codex_anywhere::probe::display_power::receive(w, l);
            return LRESULT(1);
        }
        WM_DESTROY => {
            remote::stop();
            tray(h, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
unsafe fn composing(ed: HWND) -> bool {
    use windows::Win32::UI::Input::Ime::*;
    let context = ImmGetContext(ed);
    if context.0.is_null() {
        return false;
    }
    let active = ImmGetCompositionStringW(context, GCS_COMPSTR, None, 0) > 0;
    let _ = ImmReleaseContext(ed, context);
    active
}
fn send_on_enter(shift: bool, ime: bool, repeated: bool, nonempty: bool) -> bool {
    !shift && !ime && !repeated && nonempty
}
#[test]
fn enter_shortcut() {
    assert!(send_on_enter(false, false, false, true));
    assert!(!send_on_enter(true, false, false, true));
    assert!(!send_on_enter(false, true, false, true));
    assert!(!send_on_enter(false, false, true, true));
    assert!(!send_on_enter(false, false, false, false));
}
unsafe fn app() -> Result<()> {
    use windows::Win32::UI::Controls::*;
    InitCommonControls();
    ui::init();
    windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll"))?;
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    viewer::register(instance)?;
    let class = w!("CodexAnywhere.Probe");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hIcon: app_icon(GetSystemMetrics(SM_CXICON)),
        hInstance: instance,
        lpszClassName: class,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: GetSysColorBrush(COLOR_WINDOW),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(windows::core::Error::from_win32());
    }
    let h = CreateWindowExW(
        Default::default(),
        class,
        w!("Codex Anywhere"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        px(680),
        px(680).min(GetSystemMetrics(SM_CYSCREEN) - px(90)),
        None,
        None,
        instance,
        None,
    )?;
    for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        SendMessageW(
            h,
            WM_SETICON,
            WPARAM(kind as usize),
            LPARAM(app_icon(GetSystemMetrics(metric)).0 as _),
        );
    }
    let font = ui::font(14);
    let small = ui::font(13);
    let hint = ui::font(12);
    for (id, cls, title, style) in [
        (150, w!("BUTTON"), w!("远程"), BS_OWNERDRAW as u32),
        (18, w!("BUTTON"), w!("补全历史"), BS_OWNERDRAW as u32),
        (
            10,
            w!("RICHEDIT50W"),
            w!(""),
            ES_MULTILINE as u32
                | ES_READONLY as u32
                | WS_VSCROLL.0
                | windows::Win32::UI::Controls::RichEdit::ES_DISABLENOSCROLL
                | ES_AUTOVSCROLL as u32,
        ),
        (32, w!("STATIC"), w!(""), 0x100 /* SS_NOTIFY */),
        (130, w!("BUTTON"), w!("更改权限"), BS_OWNERDRAW as u32),
        (131, w!("BUTTON"), w!(""), BS_OWNERDRAW as u32),
        (132, w!("BUTTON"), w!(""), BS_OWNERDRAW as u32),
        (133, w!("BUTTON"), w!(""), BS_OWNERDRAW as u32),
        (134, w!("BUTTON"), w!(""), BS_OWNERDRAW as u32),
        (135, w!("BUTTON"), w!(""), BS_OWNERDRAW as u32),
        (30, w!("BUTTON"), w!("添加文件等内容"), BS_OWNERDRAW as u32),
        (33, w!("BUTTON"), w!("预览图片"), BS_OWNERDRAW as u32),
        (31, w!("BUTTON"), w!(""), BS_OWNERDRAW as u32),
        (20, w!("BUTTON"), w!("最小化"), BS_OWNERDRAW as u32),
        (21, w!("BUTTON"), w!("最大化或还原"), BS_OWNERDRAW as u32),
        (22, w!("BUTTON"), w!("关闭"), BS_OWNERDRAW as u32),
        (12, w!("STATIC"), w!(""), 0),
        (
            14,
            w!("EDIT"),
            w!(""),
            ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32,
        ),
        (15, w!("BUTTON"), w!("用助手草稿"), BS_OWNERDRAW as u32),
        (17, w!("BUTTON"), w!("用 Codex 草稿"), BS_OWNERDRAW as u32),
        (16, w!("BUTTON"), w!("发送"), BS_OWNERDRAW as u32),
        (13, w!("BUTTON"), w!("暂停同步"), BS_OWNERDRAW as u32),
        (27, w!("STATIC"), w!(""), WS_CLIPCHILDREN.0),
        (23, w!("BUTTON"), w!("选择模型…"), BS_OWNERDRAW as u32),
        (24, w!("BUTTON"), w!("快速"), BS_OWNERDRAW as u32),
        (
            25,
            w!("msctls_trackbar32"),
            w!("推理强度"),
            WS_TABSTOP.0 | 1,
        ),
        (26, w!("STATIC"), w!("推理强度"), 0),
        (
            28,
            w!("LISTBOX"),
            w!("可用模型"),
            WS_VSCROLL.0
                | WS_TABSTOP.0
                | (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32,
        ),
        (19, w!("BUTTON"), w!("选择模型"), BS_OWNERDRAW as u32),
    ] {
        let child = CreateWindowExW(
            Default::default(),
            cls,
            title,
            WS_CHILD
                | WS_CLIPSIBLINGS
                | (if (130..=135).contains(&id)
                    || id == 33
                    || id == 31
                    || id == 15
                    || id == 17
                    || id == 27
                {
                    WINDOW_STYLE(0)
                } else {
                    WS_VISIBLE
                })
                | WINDOW_STYLE(style),
            0,
            0,
            8,
            8,
            if id == 28 || (23..=26).contains(&id) {
                GetDlgItem(h, 27)?
            } else {
                h
            },
            HMENU(id as _),
            instance,
            None,
        )?;
        SendMessageW(
            child,
            WM_SETFONT,
            WPARAM(
                if id == 12 {
                    hint
                } else if id == 14 || id == 18 || id == 10 {
                    font
                } else {
                    small
                }
                .0 as usize,
            ),
            LPARAM(1),
        );
    }
    question_panel::create(h, instance, font, small)?;
    SendMessageW(
        GetDlgItem(h, 10)?,
        WM_USER + 67,
        WPARAM(0),
        LPARAM(0xffffff),
    );
    SendMessageW(
        GetDlgItem(h, 10)?,
        WM_USER + 53,
        WPARAM(0),
        LPARAM(i32::MAX as isize),
    );
    menu::init(h)?;
    add_panel::init(h, instance, small)?;
    widgets::init(h, instance, small)?;
    let _ = SetWindowSubclass(GetDlgItem(h, 10)?, Some(scroll::editor), 1, 0);
    let _ = SetWindowSubclass(GetDlgItem(h, 32)?, Some(scroll::rail_proc), 1, 0);

    let _ = SetWindowSubclass(GetDlgItem(h, 14)?, Some(ui::composer), 1, 0);
    let _ = SetWindowPos(
        h,
        None,
        0,
        0,
        0,
        0,
        SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    let _power = codex_anywhere::probe::display_power::subscribe(h);
    ui::layout(h);
    let start_hidden = std::env::args_os().any(|arg| arg == "--tray") && tray(h, NIM_ADD);
    if !start_hidden {
        let _ = ShowWindow(h, SW_SHOW);
    }
    refresh(h);
    if !start_hidden {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(GetDlgItem(h, 14)?);
    }
    SetTimer(h, 1, 350, None);

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        menu::outside(h, &msg);
        widgets::outside(h, &msg);
        if add_panel::handle(h, &msg) {
            continue;
        }
        if msg.hwnd == GetDlgItem(h, 14)? && msg.message == WM_KEYDOWN && msg.wParam.0 == 13 {
            let shift = windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(16) < 0;
            let ime = composing(msg.hwnd);
            if send_on_enter(
                shift,
                ime,
                msg.lParam.0 & (1 << 30) != 0,
                !input(h).trim().is_empty() || !images::files().is_empty(),
            ) {
                transfer(h, true, false);
            }
            if !shift && !ime {
                continue;
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    let _ = DeleteObject(font);
    let _ = DeleteObject(small);
    let _ = DeleteObject(hint);

    Ok(())
}
fn main() {
    // Old shortcuts can launch the separate client, never host a session in its place.
    if std::env::args_os().any(|a| a == "--client") {
        let started = std::env::current_exe().ok().and_then(|exe| {
            let client = exe.with_file_name("codex-anywhere-client.exe");
            if client == exe {
                return None;
            }
            std::process::Command::new(client).spawn().ok()
        });
        if started.is_none() {
            unsafe {
                MessageBoxW(
                    None,
                    w!("请单独运行 codex-anywhere-client.exe，或将它放在助手旁边。"),
                    w!("Windows 客户端已独立"),
                    MB_OK,
                );
            }
        }
        return;
    }
    unsafe {
        if let Err(e) = app() {
            MessageBoxW(
                None,
                &HSTRING::from(e.to_string()),
                w!("Codex Anywhere"),
                MB_ICONERROR,
            );
        }
    }
}

fn clean(text: &str) -> String {
    text.lines()
        .filter(|line| {
            let key: String = line.chars().filter(|c| !c.is_whitespace()).collect();
            !matches!(
                key.as_str(),
                "正在执行条命令"
                    | "已运行条命令"
                    | "已执行条命令"
                    | "正在执行"
                    | "已运行"
                    | "条命令"
            )
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}
#[test]
fn clean_joined() {
    assert_eq!(clean("正文\r\n正在执行  条命令"), "正文")
}

#[test]
fn composer_after_submission() {
    unsafe {
        let h = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            320,
            120,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let ed = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_MULTILINE as u32),
            0,
            0,
            300,
            100,
            h,
            HMENU(14 as _),
            None,
            None,
        )
        .unwrap();
        for (initial, expected) in [
            ("测试消息", ""),
            ("测试消息下一条", "下一条"),
            ("新草稿", "新草稿"),
        ] {
            SetWindowTextW(ed, &HSTRING::from(initial)).unwrap();
            *RESULT.lock().unwrap() = Some(("测试消息".into(), true, String::new()));
            proc(h, DONE, WPARAM(0), LPARAM(0));
            assert_eq!(input(h), expected);
            reconcile(h, Some("测试消息".into()), false);
            assert_eq!(input(h), expected);
        }
        SetWindowTextW(ed, w!("发送失败保留")).unwrap();
        *RESULT.lock().unwrap() = Some(("发送失败保留".into(), false, "失败".into()));
        proc(h, DONE, WPARAM(0), LPARAM(0));
        assert_eq!(input(h), "发送失败保留");
        // A stop acknowledgement must never take the send-success path.
        let button = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("发送"),
            WS_CHILD,
            0,
            0,
            34,
            34,
            h,
            HMENU(16 as _),
            None,
            None,
        )
        .unwrap();
        let label = || {
            let mut buf = [0u16; 32];
            let n = GetWindowTextW(button, &mut buf);
            String::from_utf16_lossy(&buf[..n as usize])
        };
        set_stop_mode(h, true);
        assert_eq!(label(), "停止生成");
        SetWindowTextW(ed, w!("中断时的下一条草稿")).unwrap();
        transfer(h, true, false);
        assert!(!WORKING.load(Ordering::SeqCst));
        *RESULT.lock().unwrap() = Some((String::new(), false, "已请求停止".into()));
        proc(h, DONE, WPARAM(0), LPARAM(0));
        set_stop_mode(h, false);
        assert_eq!(label(), "发送");
        assert_eq!(input(h), "中断时的下一条草稿");
        DestroyWindow(h).unwrap();
    }
}

#[test]
fn long_table_keeps_image_gaps_and_link_positions() {
    use windows::Win32::UI::Controls::RichEdit::*;
    unsafe {
        windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll")).unwrap();
        let ed = CreateWindowExW(
            Default::default(),
            w!("RICHEDIT50W"),
            w!(""),
            WS_POPUP | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32),
            0,
            0,
            840,
            620,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        SendMessageW(ed, WM_USER + 53, WPARAM(0), LPARAM(i32::MAX as _));
        let row = "切换会话后恢复未发送附件\t⚠️ 未通过";
        let mut text = String::new();
        for n in 0..900 {
            text.push_str(&format!("{n}\t✅ 通过\t{row}\n"));
        }
        let caption = "目标运行状态条预览";
        let download = "下载 Windows 版";
        let mut rtf = String::from(
            r"{\rtf1\ansi\deff0\uc1{\fonttbl{\f0\fnil\fcharset134 Microsoft YaHei UI;}}\viewkind4\f0\fs21 ",
        );
        rtf.push_str(&escape(&text));
        for label in [caption, download] {
            rtf.push_str(r"\pard\plain\fs21\sl-2500\slmult0 \par\pard\sl-345 ");
            rtf.push_str(&escape(label));
            rtf.push_str(r"\par ");
        }
        rtf.push('}');
        assert!(!rtf.contains(r"\tab "));
        let first = text.encode_utf16().count();
        let second = first + 2 + caption.encode_utf16().count();
        let expected = format!("{text}\n{caption}\n\n{download}")
            .replace('\n', "\r")
            .replace('\u{fe0f}', "\u{2060}")
            .encode_utf16()
            .collect::<Vec<_>>();
        let mut chars = vec![0u16; expected.len() + 8];
        let opts = GETTEXTEX {
            cb: (chars.len() * 2) as _,
            codepage: 1200,
            ..Default::default()
        };
        for width in [840, 570, 1000, 700] {
            MoveWindow(ed, 0, 0, width, 620, false).unwrap();
            display(ed, &rtf);
            let len = SendMessageW(
                ed,
                EM_GETTEXTEX,
                WPARAM(&opts as *const _ as _),
                LPARAM(chars.as_mut_ptr() as _),
            )
            .0 as usize;
            assert_eq!(len, expected.len());
            assert!(chars[..len] == expected);
            SendMessageW(ed, WM_VSCROLL, WPARAM(SB_BOTTOM.0 as _), LPARAM(0));
            for pos in [first, second] {
                let y = preview::point(ed, pos as i32).y;
                let next = preview::point(ed, pos as i32 + 1).y;
                assert!(
                    next - y >= 150,
                    "image paragraph collapsed at {pos}: {y} to {next}"
                );
            }
        }
        DestroyWindow(ed).unwrap();
    }
}

#[test]
fn table_alignment() {
    unsafe {
        if std::env::var_os("TABLE_CAPTURE").is_some() {
            ui::init();
        }
        windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll")).unwrap();
        let text="使用场景\t是否需要 Tailscale\n手机和电脑连接同一个 Wi-Fi\t不需要\n电脑接网线，手机连接同一路由器\t不需要\n电脑连接手机热点\t不需要\n手机使用 5G，电脑在家\t需要其他联网方案\n手机和电脑处于不同城市\t需要其他联网方案\n\n测试项目\t结果\n手机浏览器界面\t✅通过\n二维码配对\t✅本机通过\n模拟指令发送、回复、中断\t✅通过\nCloudflare 公网隧道\t❌HTTP 429 限流\n手机使用移动网络访问\t⏳尚未验证\n后续文字";
        let report = serde_json::json!({"windows":[{"uia":{"turn":{"reply":text,"headers":["使用场景","测试项目"]}}}]});
        for width in [610, 360, 780] {
            let w = px(width);
            let h = px(640);
            let ed = CreateWindowExW(
                Default::default(),
                w!("RICHEDIT50W"),
                w!(""),
                WS_POPUP | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32),
                0,
                0,
                w,
                h,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = SetWindowSubclass(ed, Some(scroll::editor), 1, 0);
            preview::set_width(w);
            let (body, _, links) = summary(&report, &[]);
            display(ed, body.split_once('\0').unwrap().1);
            let mut rows = 0;
            for mark in &links.marks {
                if let preview::Mark::Row {
                    start,
                    end,
                    columns,
                    ..
                } = mark
                {
                    rows += 1;
                    let positions: Vec<_> =
                        (*start..=*end).map(|i| preview::point(ed, i)).collect();
                    let tab = px(columns[0]);
                    assert!(
                        positions.iter().any(|p| (p.x - tab).abs() < px(5)),
                        "width {width}, row {rows}, tab {tab}, {positions:?}"
                    );
                    assert!(positions
                        .iter()
                        .all(|p| p.x < tab - px(6) || p.x >= tab - px(4)));
                }
            }
            assert_eq!(rows, 12);
            if std::env::var_os("TABLE_CAPTURE").is_some() {
                links::install(ed, links);
                let screen = GetDC(None);
                let dc = CreateCompatibleDC(screen);
                let bmp = CreateCompatibleBitmap(screen, w, h);
                let old = SelectObject(dc, bmp);
                SendMessageW(
                    ed,
                    WM_PRINTCLIENT,
                    WPARAM(dc.0 as _),
                    LPARAM(PRF_CLIENT as _),
                );
                SelectObject(dc, old);
                let mut data = vec![0u8; (w * h * 4) as usize];
                GetBitmapBits(bmp, data.len() as _, data.as_mut_ptr() as _);
                std::fs::write(format!("../../work/table-{w}-{h}.raw"), data).unwrap();
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(dc);
                ReleaseDC(None, screen);
            }
            DestroyWindow(ed).unwrap();
        }
    }
}
