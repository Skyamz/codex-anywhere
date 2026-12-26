use super::*;
use codex_anywhere::probe::add_menu::{self, Row};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
pub const READY: u32 = WM_APP + 171;
static OPEN: AtomicBool = AtomicBool::new(false);
static ROWS: Mutex<Vec<Row>> = Mutex::new(Vec::new());
static DATA: Mutex<Option<(Target, bool, std::result::Result<Vec<Row>, &'static str>)>> =
    Mutex::new(None);
unsafe fn panel(h: HWND) -> HWND {
    GetDlgItem(h, 120).unwrap_or_default()
}
unsafe fn list(h: HWND) -> HWND {
    GetDlgItem(panel(h), 121).unwrap_or_default()
}
pub unsafe fn init(h: HWND, instance: HINSTANCE, font: HFONT) -> Result<()> {
    let card = CreateWindowExW(
        Default::default(),
        w!("STATIC"),
        w!(""),
        WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
        0,
        0,
        1,
        1,
        h,
        HMENU(120 as _),
        instance,
        None,
    )?;
    SetWindowSubclass(card, Some(menu::card_proc), 1, 0).ok()?;
    let l = CreateWindowExW(
        Default::default(),
        w!("LISTBOX"),
        w!("添加"),
        WS_CHILD
            | WS_VISIBLE
            | WS_VSCROLL
            | WINDOW_STYLE((LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32),
        0,
        0,
        1,
        1,
        card,
        HMENU(121 as _),
        instance,
        None,
    )?;
    SendMessageW(l, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
    SendMessageW(l, LB_SETITEMHEIGHT, WPARAM(0), LPARAM(px(31) as isize));
    SetWindowSubclass(l, Some(list_proc), 1, 0).ok()?;
    Ok(())
}
pub unsafe fn position(h: HWND) {
    if !OPEN.load(Ordering::SeqCst) {
        return;
    }
    let card = panel(h);
    let l = list(h);
    let mut a = RECT::default();
    let _ = GetWindowRect(GetDlgItem(h, 14).unwrap_or_default(), &mut a);
    let mut pt = POINT {
        x: a.left,
        y: a.top,
    };
    let _ = ScreenToClient(h, &mut pt);
    let width = a.right - a.left + px(32);
    let count = SendMessageW(l, LB_GETCOUNT, WPARAM(0), LPARAM(0)).0 as i32;
    let height = count.clamp(1, ((pt.y - px(79)) / px(31)).clamp(1, 10)) * px(31) + px(14);
    let _ = MoveWindow(l, px(7), px(7), width - px(14), height - px(14), true);
    SetWindowRgn(
        card,
        CreateRoundRectRgn(0, 0, width + 1, height + 1, px(28), px(28)),
        true,
    );
    let _ = SetWindowPos(
        card,
        HWND_TOP,
        pt.x - px(16),
        pt.y - px(18) - height,
        width,
        height,
        SWP_NOACTIVATE,
    );
}
pub unsafe fn dismiss(h: HWND) {
    if OPEN.swap(false, Ordering::SeqCst) {
        let _ = ShowWindow(panel(h), SW_HIDE);
    }
}
pub unsafe fn toggle(h: HWND) {
    if OPEN.load(Ordering::SeqCst) {
        dismiss(h);
        return;
    }
    menu::dismiss(h);
    run(h, None);
}
unsafe fn run(h: HWND, action: Option<Row>) {
    let Some(t) = TARGET.lock().unwrap().clone() else {
        status(h, "请先打开 Codex 对话");
        return;
    };
    if PAUSED.load(Ordering::SeqCst) || menu::pending() || WORKING.swap(true, Ordering::SeqCst) {
        status(h, "请等待同步完成后重试");
        return;
    }
    let opening = action.is_none();
    OPEN.store(opening, Ordering::SeqCst);
    AUTO.store(false, Ordering::SeqCst);
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    let owner = h.0 as usize;
    status(
        h,
        if opening {
            "正在读取添加菜单…"
        } else {
            "正在同步选择…"
        },
    );
    std::thread::spawn(move || {
        let r = add_menu::run(owner, &t, action);
        *DATA.lock().unwrap() = Some((t, opening, r));
        let _ = PostMessageW(HWND(owner as _), READY, WPARAM(0), LPARAM(0));
    });
}
pub unsafe fn ready(h: HWND) {
    WORKING.store(false, Ordering::SeqCst);
    let Some((t, opening, result)) = DATA.lock().unwrap().take() else {
        return;
    };
    status(h, "");
    if PAUSED.load(Ordering::SeqCst) || TARGET.lock().unwrap().as_ref() != Some(&t) {
        dismiss(h);
        return;
    }
    match result {
        Ok(rows) if opening && OPEN.load(Ordering::SeqCst) => {
            let l = list(h);
            SendMessageW(l, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for row in &rows {
                let text = HSTRING::from(row.name.as_str());
                SendMessageW(l, LB_ADDSTRING, WPARAM(0), LPARAM(text.as_ptr() as _));
            }
            let i = rows.iter().position(|r| r.enabled).unwrap_or(0);
            *ROWS.lock().unwrap() = rows;
            position(h);
            SendMessageW(l, LB_SETCURSEL, WPARAM(i), LPARAM(0));
            SendMessageW(l, LB_SETTOPINDEX, WPARAM(0), LPARAM(0));
            let _ = ShowWindow(panel(h), SW_SHOWNA);
        }
        Err(e) => {
            dismiss(h);
            status(h, e);
            *NOTICE.lock().unwrap() = e.into();
            let _ = SetTimer(h, 2, 3200, None);
        }
        _ => {}
    }
}
unsafe fn choose(h: HWND, l: HWND) {
    let i = SendMessageW(l, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
    let row = ROWS.lock().unwrap().get(i).cloned();
    if let Some(row) = row.filter(|r| r.enabled && !r.heading) {
        dismiss(h);
        run(h, Some(row));
    }
}
unsafe extern "system" fn list_proc(
    l: HWND,
    m: u32,
    w: WPARAM,
    p: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let r = DefSubclassProc(l, m, w, p);
    if m == WM_MOUSEMOVE || m == WM_LBUTTONUP {
        let item = SendMessageW(l, LB_ITEMFROMPOINT, WPARAM(0), p).0 as usize;
        if item >> 16 == 0 {
            SendMessageW(l, LB_SETCURSEL, WPARAM(item), LPARAM(0));
            if m == WM_LBUTTONUP {
                if let Ok(h) = GetParent(l).and_then(|c| GetParent(c)) {
                    choose(h, l);
                }
            }
        }
    }
    r
}
pub unsafe fn handle(h: HWND, msg: &MSG) -> bool {
    if msg.message == WM_KEYDOWN
        && msg.wParam.0 == 0x55
        && windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(17) < 0
    {
        if msg.lParam.0 & (1 << 30) == 0 {
            dismiss(h);
            images::pick_files(h);
        }
        return true;
    }
    if !OPEN.load(Ordering::SeqCst) {
        return false;
    }
    let l = list(h);
    if msg.message == WM_KEYDOWN {
        match msg.wParam.0 {
            27 => {
                dismiss(h);
                return true;
            }
            13 if IsWindowVisible(l).as_bool() => {
                choose(h, l);
                return true;
            }
            38 | 40 if IsWindowVisible(l).as_bool() => {
                SendMessageW(l, WM_KEYDOWN, msg.wParam, msg.lParam);
                return true;
            }
            _ => dismiss(h),
        }
    }
    if matches!(
        msg.message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN
    ) && msg.hwnd != panel(h)
        && msg.hwnd != l
        && msg.hwnd != GetDlgItem(h, 30).unwrap_or_default()
    {
        dismiss(h);
    }
    false
}
pub unsafe fn draw(d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let mut r = d.rcItem;
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    let Some(row) = ROWS.lock().unwrap().get(d.itemID as usize).cloned() else {
        return;
    };
    if row.enabled && d.itemState.0 & 1 != 0 {
        ui::pill(dc, r, px(24), 0xf2f2f2);
    }
    let old = SelectObject(
        dc,
        HFONT(SendMessageW(d.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
    );
    SetBkMode(dc, TRANSPARENT);
    let ink = if row.heading {
        0x918c88
    } else if row.enabled {
        0x373330
    } else {
        0xbebebe
    };
    let mut title = row.name.as_str();
    let mut desc = "";
    r.left += px(9);
    r.right -= px(10);
    if !row.heading {
        use preview::Icon;
        let (icon, color) = match title.split_whitespace().next().unwrap_or("") {
            "目标" | "Goal" => (Icon::Search, ink),
            "计划" | "Plan" => (Icon::Think, ink),
            "绘图" | "Draw" => (Icon::Edit, 0xb09a00),
            "附加应用快照" => (Icon::Image, ink),
            "PDF" => (Icon::File, 0x5253dd),
            "Documents" => (Icon::File, 0xd17b42),
            "Presentations" => (Icon::File, 0x4184e2),
            "Spreadsheets" => (Icon::File, 0x619030),
            _ => (Icon::File, ink),
        };
        if title.starts_with("文件和文件夹") || title.starts_with("Files and folders") {
            ui::stroke(
                dc,
                r.left,
                r.top + px(7),
                &[
                    (11, 6),
                    (11, 13),
                    (10, 15),
                    (8, 16),
                    (6, 16),
                    (4, 15),
                    (3, 13),
                    (3, 5),
                    (4, 3),
                    (6, 2),
                    (8, 3),
                    (9, 5),
                    (9, 12),
                    (8, 13),
                    (7, 13),
                    (6, 12),
                    (6, 6),
                ],
                1.35,
                ink,
            );
        } else {
            preview::icon(dc, r.left, r.top + px(8), icon, color);
        }
        r.left += px(22);
        if let Some((a, _)) = title.split_once(" Ctrl+") {
            title = a;
            desc = &row.name[a.len() + 1..];
        } else if let Some(prefix) = [
            "Template Creator",
            "Plugin Management",
            "Files and folders",
            "Attach app snapshot",
        ]
        .into_iter()
        .find(|p| title.starts_with(p))
        {
            desc = title[prefix.len()..].trim_start();
            title = prefix;
        } else if matches!(
            row.group.as_str(),
            "添加" | "Add" | "插件" | "Plugins" | "应用" | "Apps"
        ) {
            if let Some((a, b)) = title.split_once(' ') {
                title = a;
                desc = b;
            }
        }
    }
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
    SetTextColor(dc, COLORREF(ink));
    let mut name = title.encode_utf16().collect::<Vec<_>>();
    crate::ui::draw_text(dc, &mut name, &mut r, flags);
    if !desc.is_empty() {
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &name, &mut size);
        r.left += size.cx + px(10);
        SetTextColor(dc, COLORREF(0xa4a09e));
        if r.left < r.right {
            crate::ui::draw_text(
                dc,
                &mut desc.encode_utf16().collect::<Vec<_>>(),
                &mut r,
                flags
                    | if desc.starts_with("Ctrl+") {
                        DT_RIGHT
                    } else {
                        DT_LEFT
                    },
            );
        }
    }
    SelectObject(dc, old);
}
