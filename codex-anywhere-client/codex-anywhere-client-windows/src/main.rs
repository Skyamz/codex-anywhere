#![windows_subsystem = "windows"]
mod client;
mod preview;
mod scroll;
mod ui;
use ui::px;
unsafe fn input(h: HWND) -> String {
    let e = GetDlgItem(h, 14).unwrap_or_default();
    let mut buf = vec![0; GetWindowTextLengthW(e) as usize + 1];
    let n = GetWindowTextW(e, &mut buf);
    String::from_utf16_lossy(&buf[..n as usize])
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
fn summary(records: &[Value]) -> (String, Vec<preview::Mark>) {
    let mut rtf = String::from(
        r"{\rtf1\ansi\deff0\uc1{\fonttbl{\f0\fnil\fcharset134 Microsoft YaHei UI;}{\f1\fnil Segoe UI Symbol;}}{\colortbl;\red35\green36\blue38;\red28\green29\blue32;\red112\green114\blue119;\red64\green71\blue79;\red13\green137\blue84;\red202\green53\blue43;}\viewkind4\f0\fs21\cf1 ",
    );
    let mut offset = 0;
    let mut marks = Vec::new();
    let turns = records;
    for (i, turn) in turns.iter().enumerate() {
        if i > 0 {
            rtf += r"\par ";
            offset += 1;
        }
        let question = turn["question"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned();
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
            marks.push(preview::Mark::Bubble(offset, offset + length));
            rtf += &escape(&question).replace(r"\par ", r"\line ");
            rtf += r"}\par ";
            offset += length + 1;
        }
        rtf += r"\pard\ql\li40\ri60\sb80\sa55\sl-345\slmult0 ";
        let text = clean(turn["reply"].as_str().unwrap_or_default().trim());
        for (i, line) in text.lines().enumerate() {
            if i > 0 {
                rtf += r"\par ";
                offset += 1;
            }
            if line.contains('\t') {
                preview::table_row(&mut rtf, turn, line, &mut offset, &mut marks);
            } else {
                preview::paragraph(&mut rtf, turn, line, offset, &mut marks);
                offset += line.encode_utf16().count() as i32;
            }
        }
    }
    rtf.push('}');
    (rtf, marks)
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
        client::READY => client::ready(h),
        WM_COMMAND if matches!(w.0, 16 | 150) => client::action(h, w.0 == 150),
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
        WM_TIMER if w.0 == 1 => client::poll(h, None),
        WM_SIZE if w.0 == SIZE_MINIMIZED as usize => {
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
            client::poll(h, None);
        }
        WM_DESTROY => {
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
unsafe fn app() -> Result<()> {
    use windows::Win32::UI::Controls::*;
    InitCommonControls();
    ui::init();
    windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll"))?;
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let class = w!("CodexAnywhere.Client");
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
        w!("Codex Anywhere · Windows 客户端"),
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
        (
            151,
            w!("EDIT"),
            w!(""),
            (ES_PASSWORD | ES_AUTOHSCROLL) as u32,
        ),
        (150, w!("BUTTON"), w!("远程"), BS_OWNERDRAW as u32),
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
        (16, w!("BUTTON"), w!("发送"), BS_OWNERDRAW as u32),
    ] {
        let child = CreateWindowExW(
            Default::default(),
            cls,
            title,
            WS_CHILD
                | WS_CLIPSIBLINGS
                | if id == 151 {
                    WINDOW_STYLE(0)
                } else {
                    WS_VISIBLE
                }
                | WINDOW_STYLE(style),
            0,
            0,
            8,
            8,
            h,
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
    ui::layout(h);
    let start_hidden = std::env::args_os().any(|arg| arg == "--tray") && tray(h, NIM_ADD);
    if !start_hidden {
        let _ = ShowWindow(h, SW_SHOW);
    }
    client::init(h);
    SetTimer(h, 1, 750, None);

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        if msg.message == WM_KEYDOWN
            && msg.wParam.0 == 13
            && (msg.hwnd == GetDlgItem(h, 151)? || msg.hwnd == GetDlgItem(h, 14)?)
        {
            if windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(16) >= 0
                && !composing(msg.hwnd)
            {
                if msg.lParam.0 & (1 << 30) == 0 && !STOP_MODE.load(Ordering::SeqCst) {
                    client::action(h, false);
                }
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
fn transcript_preserves_tables_unicode_and_escape_sequences() {
    let (body, marks) = summary(&[
        serde_json::json!({"question":"hello {test}", "reply":"名称\t状态\n组一\t✅ 成功", "headers":["名称"]}),
    ]);
    assert!(body.contains(r"hello \u123?test\u125?"));
    assert_eq!(
        marks
            .iter()
            .filter(|m| matches!(m, preview::Mark::Row { .. }))
            .count(),
        2
    );
    assert!(marks.iter().any(|m| matches!(m, preview::Mark::Bubble(..))));
}
