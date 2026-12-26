use super::*;
use codex_anywhere::probe::models::{self, Action, Options};
pub const READY_MENU: u32 = WM_APP + 5;
static DATA: Mutex<Option<(Target, std::result::Result<Options, &'static str>)>> = Mutex::new(None);
static VISIBLE: AtomicBool = AtomicBool::new(false);
static FAST: AtomicBool = AtomicBool::new(false);
static LEVEL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static OPENING: AtomicBool = AtomicBool::new(false);
unsafe fn panel(h: HWND) -> HWND {
    GetDlgItem(h, 27).unwrap_or_default()
}
pub unsafe fn position(h: HWND) {
    let Ok(anchor) = GetDlgItem(h, 19) else {
        return;
    };
    let card = panel(h);
    if card.0.is_null() {
        return;
    }
    let mut rect = RECT::default();
    let _ = GetWindowRect(anchor, &mut rect);
    let mut pt = POINT {
        x: rect.right,
        y: rect.top,
    };
    let _ = ScreenToClient(h, &mut pt);
    let list = GetDlgItem(card, 28).unwrap_or_default();
    let count = SendMessageW(list, LB_GETCOUNT, WPARAM(0), LPARAM(0)).0 as i32;
    let rows = count.clamp(1, ((pt.y - px(135)) / px(32)).clamp(1, 10));
    let width = px(272);
    let height = px(90) + rows * px(32);
    let _ = MoveWindow(list, px(10), px(78), width - px(20), rows * px(32), true);
    SetWindowRgn(
        card,
        CreateRoundRectRgn(0, 0, width + 1, height + 1, px(30), px(30)),
        true,
    );
    let _ = SetWindowPos(
        card,
        HWND_TOP,
        pt.x - width,
        pt.y - height - px(5),
        width,
        height,
        SWP_NOACTIVATE,
    );
}
pub unsafe extern "system" fn card_proc(
    card: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match m {
        WM_COMMAND | WM_HSCROLL | WM_NOTIFY | WM_DRAWITEM | WM_CTLCOLORSTATIC => {
            if let Ok(h) = GetParent(card) {
                return SendMessageW(h, m, w, l);
            }
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let mut p = PAINTSTRUCT::default();
            let dc = if m == WM_PAINT {
                BeginPaint(card, &mut p)
            } else {
                HDC(w.0 as _)
            };
            let mut r = RECT::default();
            let _ = GetClientRect(card, &mut r);
            let brush = CreateSolidBrush(COLORREF(0xe6e1df));
            FillRect(dc, &r, brush);
            let _ = DeleteObject(brush);
            let _ = InflateRect(&mut r, -1, -1);
            let old = SelectObject(dc, GetStockObject(WHITE_BRUSH));
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let _ = RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, px(28), px(28));
            SelectObject(dc, pen);
            SelectObject(dc, old);
            if m == WM_PAINT {
                let _ = EndPaint(card, &p);
            }
            return LRESULT(0);
        }
        _ => (),
    }
    DefSubclassProc(card, m, w, l)
}
pub unsafe fn init(h: HWND) -> Result<()> {
    let card = GetDlgItem(h, 27)?;
    SetWindowSubclass(card, Some(card_proc), 1, 0).ok()?;
    SetWindowSubclass(GetDlgItem(card, 25)?, Some(ui::track_input), 1, 0).ok()?;
    SetWindowRgn(
        card,
        CreateRoundRectRgn(0, 0, px(272) + 1, px(78) + 1, px(30), px(30)),
        false,
    );
    for (id, x, y, width, height) in [
        (23, 15, 8, 180, 29),
        (24, 206, 9, 52, 24),
        (25, 16, 36, 194, 38),
        (26, 220, 46, 42, 21),
    ] {
        let c = GetDlgItem(card, id)?;
        MoveWindow(c, px(x), px(y), px(width), px(height), false)?;
    }
    Ok(())
}
pub unsafe fn show(h: HWND, on: bool) {
    VISIBLE.store(on, Ordering::Relaxed);
    if on {
        position(h)
    }
    let _ = ShowWindow(panel(h), if on { SW_SHOWNA } else { SW_HIDE });
}
pub unsafe fn dismiss(h: HWND) {
    OPENING.store(false, Ordering::Relaxed);
    if visible() {
        show(h, false)
    }
}
pub unsafe fn outside(h: HWND, msg: &MSG) {
    if !visible() && !OPENING.load(Ordering::Relaxed) {
        return;
    }
    if msg.message == WM_KEYDOWN && msg.wParam.0 == 27 {
        dismiss(h)
    }
    if matches!(
        msg.message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN
    ) && msg.hwnd != panel(h)
        && !IsChild(panel(h), msg.hwnd).as_bool()
        && msg.hwnd != GetDlgItem(h, 19).unwrap_or_default()
    {
        dismiss(h)
    }
}
pub fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}
pub unsafe fn command(h: HWND, id: usize) {
    let action = match id {
        19 if visible() => {
            show(h, false);
            return;
        }
        19 => Action::Panel,
        23 => {
            dismiss(h);
            return;
        }
        24 => Action::Fast(!FAST.load(Ordering::Relaxed)),
        25 => {
            let pos = SendMessageW(
                GetDlgItem(panel(h), 25).unwrap_or_default(),
                WM_USER,
                WPARAM(0),
                LPARAM(0),
            )
            .0 as i32;
            if pos == LEVEL.load(Ordering::Relaxed) {
                return;
            }
            Action::Level(pos)
        }
        _ => return,
    };
    let Some(t) = TARGET.lock().unwrap().clone() else {
        status(h, "请先打开 Codex 对话");
        return;
    };
    if PAUSED.load(Ordering::SeqCst) {
        status(h, "请先继续同步");
        return;
    }
    if id == 19 && !WORKING.load(Ordering::SeqCst) && cached(&t) {
        show(h, true);
        return;
    }
    if !WORKING.load(Ordering::SeqCst) && matches!(action, Action::Level(_) | Action::Fast(_)) {
        queue(h, t, action);
        return;
    }
    if WORKING.swap(true, Ordering::SeqCst) {
        return;
    }
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    OPENING.store(true, Ordering::Relaxed);
    request(h, t, action)
}
unsafe fn request(h: HWND, t: Target, a: Action) {
    status(h, "正在读取 Codex 模型设置…");
    let handle = h.0 as usize;
    std::thread::spawn(move || {
        let data =
            std::panic::catch_unwind(|| models::run(t.clone(), a)).unwrap_or(Err("读取模型失败"));
        *DATA.lock().unwrap() = Some((t, data));
        let _ = PostMessageW(HWND(handle as _), READY_MENU, WPARAM(0), LPARAM(0));
    });
}
pub unsafe fn ready(h: HWND) {
    let Some((t, data)) = DATA.lock().unwrap().take() else {
        return;
    };
    APPLYING.store(false, Ordering::Relaxed);
    let wanted = OPENING.swap(false, Ordering::Relaxed);
    let msg = match data {
        Ok(o) if !wanted && (o.panel || !o.rows.is_empty()) => String::new(),
        Ok(o) if o.panel => {
            populate(h, t, o.rows);
            let mut title = [0u16; 160];
            let len = GetWindowTextW(GetDlgItem(h, 19).unwrap_or_default(), &mut title);
            let title = format!("{}", String::from_utf16_lossy(&title[..len as usize]));
            let _ = SetWindowTextW(
                GetDlgItem(panel(h), 23).unwrap_or_default(),
                &HSTRING::from(title),
            );
            if let Some(f) = o.fast {
                set_fast(h, f);
            }
            let _ = SetWindowTextW(
                GetDlgItem(panel(h), 24).unwrap_or_default(),
                if o.fast == Some(true) {
                    w!("快速  ✓")
                } else {
                    w!("快速")
                },
            );
            let bar = GetDlgItem(panel(h), 25).unwrap_or_default();
            use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
            let _ = EnableWindow(bar, o.level.is_some());
            let _ = EnableWindow(
                GetDlgItem(panel(h), 24).unwrap_or_default(),
                o.fast.is_some(),
            );
            let label = if let Some((p, n)) = o.level {
                SendMessageW(
                    bar,
                    WM_USER + 6,
                    WPARAM(1),
                    LPARAM(((n << 16) | 1) as isize),
                );
                LEVEL.store(p, Ordering::Relaxed);
                SendMessageW(bar, WM_USER + 5, WPARAM(1), LPARAM(p as isize));
                format!("{p}/{n}")
            } else {
                "—".into()
            };
            let _ = SetWindowTextW(
                GetDlgItem(panel(h), 26).unwrap_or_default(),
                &HSTRING::from(label),
            );
            show(h, true);
            String::new()
        }
        Ok(o) => {
            show(h, false);
            o.note
        }
        Err(err) => {
            show(h, false);
            err.into()
        }
    };
    status(h, &msg);
    *NOTICE.lock().unwrap() = msg;
    SetTimer(h, 2, 3000, None);
    WORKING.store(false, Ordering::SeqCst);
    refresh(h);
}
pub unsafe fn label(h: HWND, name: &str) {
    if !pending() {
        let mut text = [0u16; 160];
        let len = GetWindowTextW(GetDlgItem(h, 19).unwrap_or_default(), &mut text);
        if String::from_utf16_lossy(&text[..len as usize])
            != name.split_whitespace().collect::<Vec<_>>().join(" ")
        {
            *CACHE.lock().unwrap() = None;
            if visible() {
                dismiss(h)
            }
        }
    }
    set_label(h, name)
}
unsafe fn set_label(h: HWND, name: &str) {
    let Ok(button) = GetDlgItem(h, 19) else {
        return;
    };
    let mut buf = [0u16; 160];
    let len = GetWindowTextW(button, &mut buf);
    let mut value = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        value = "选择模型".into()
    }
    if String::from_utf16_lossy(&buf[..len as usize]) != value {
        let _ = SetWindowTextW(button, &HSTRING::from(value));
        let _ = InvalidateRect(button, None, true);
    }
}

pub const SYNC_TIMER: usize = 9;
struct Changes {
    target: Target,
    last_edit: std::time::Instant,
    actions: Vec<Action>,
}
static CHANGES: Mutex<Option<Changes>> = Mutex::new(None);
static APPLYING: AtomicBool = AtomicBool::new(false);
pub fn pending() -> bool {
    APPLYING.load(Ordering::Relaxed) || CHANGES.lock().unwrap().is_some()
}
fn update(actions: &mut Vec<Action>, action: Action) {
    actions.retain(|old| std::mem::discriminant(old) != std::mem::discriminant(&action));
    actions.push(action);
}
unsafe fn queue(h: HWND, t: Target, a: Action) {
    let card = panel(h);
    match &a {
        Action::Select(name) => {
            if !pending() {
                let mut text = [0u16; 160];
                let len = GetWindowTextW(GetDlgItem(h, 19).unwrap_or_default(), &mut text);
                if String::from_utf16_lossy(&text[..len as usize])
                    != name.split_whitespace().collect::<Vec<_>>().join(" ")
                {
                    *CACHE.lock().unwrap() = None;
                    if visible() {
                        dismiss(h)
                    }
                }
            }
            set_label(h, name);
            let _ = SetWindowTextW(
                GetDlgItem(card, 23).unwrap_or_default(),
                &HSTRING::from(name.as_str()),
            );
        }
        Action::Fast(on) => {
            set_fast(h, *on);
            let _ = SetWindowTextW(
                GetDlgItem(card, 24).unwrap_or_default(),
                if *on { w!("快速  ✓") } else { w!("快速") },
            );
        }
        Action::Level(p) => {
            LEVEL.store(*p, Ordering::Relaxed);
            let n = SendMessageW(
                GetDlgItem(card, 25).unwrap_or_default(),
                WM_USER + 2,
                WPARAM(0),
                LPARAM(0),
            )
            .0;
            let _ = SetWindowTextW(
                GetDlgItem(card, 26).unwrap_or_default(),
                &HSTRING::from(format!("{p}/{n}")),
            );
        }
        _ => return,
    }
    let mut changes = CHANGES.lock().unwrap();
    if changes.as_ref().is_some_and(|c| c.target != t) {
        *changes = None;
    }
    let now = std::time::Instant::now();
    let c = changes.get_or_insert_with(|| Changes {
        target: t,
        last_edit: now,
        actions: Vec::new(),
    });
    c.last_edit = now;
    update(&mut c.actions, a);
    drop(changes);
    status(h, "1 秒后同步模型设置…");
    SetTimer(h, SYNC_TIMER, 1000, None);
}
pub unsafe fn flush(h: HWND) {
    let _ = KillTimer(h, SYNC_TIMER);
    let mut slot = CHANGES.lock().unwrap();
    let Some(c) = slot.as_ref() else { return };
    if PAUSED.load(Ordering::SeqCst) || TARGET.lock().unwrap().as_ref() != Some(&c.target) {
        *slot = None;
        drop(slot);
        dismiss(h);
        status(h, "已取消待同步的模型设置");
        return;
    }
    let elapsed = c.last_edit.elapsed().as_millis();
    if elapsed < 1000 {
        SetTimer(h, SYNC_TIMER, (1000 - elapsed) as u32, None);
        return;
    }
    if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture()
        == GetDlgItem(panel(h), 25).unwrap_or_default()
        || WORKING.swap(true, Ordering::SeqCst)
    {
        SetTimer(h, SYNC_TIMER, 80, None);
        return;
    }
    let mut changes = slot.take().unwrap();
    drop(slot);
    changes.actions.sort_by_key(|a| match a {
        Action::Select(_) => 0,
        Action::Fast(_) => 1,
        _ => 2,
    });
    *CACHE.lock().unwrap() = None;
    APPLYING.store(true, Ordering::Relaxed);
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    dismiss(h);
    status(h, "正在同步模型设置…");
    let handle = h.0 as usize;
    std::thread::spawn(move || {
        let t = changes.target;
        let result = std::panic::catch_unwind(|| {
            let mut result = Options::default();
            for action in changes.actions {
                result = models::run(t.clone(), action)?;
            }
            Ok(result)
        })
        .unwrap_or(Err("模型设置同步失败"));
        *DATA.lock().unwrap() = Some((t, result));
        let _ = PostMessageW(HWND(handle as _), READY_MENU, WPARAM(0), LPARAM(0));
    });
}
#[test]
fn latest_per_setting() {
    let mut v = vec![Action::Fast(false), Action::Level(1)];
    update(&mut v, Action::Level(3));
    update(&mut v, Action::Fast(true));
    assert!(matches!(
        v.as_slice(),
        [Action::Level(3), Action::Fast(true)]
    ));
}
struct ModelList {
    target: Target,
    rows: Vec<(String, bool, bool)>,
    loaded: std::time::Instant,
}
static CACHE: Mutex<Option<ModelList>> = Mutex::new(None);
fn cached(t: &Target) -> bool {
    CACHE
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|c| &c.target == t && c.loaded.elapsed().as_secs() < 30)
}
unsafe fn populate(h: HWND, t: Target, rows: Vec<(String, bool, bool)>) {
    let list = GetDlgItem(panel(h), 28).unwrap_or_default();
    SendMessageW(list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
    SendMessageW(list, LB_SETITEMHEIGHT, WPARAM(0), LPARAM(px(32) as isize));
    for (name, _, _) in &rows {
        let s = HSTRING::from(name.as_str());
        SendMessageW(list, LB_ADDSTRING, WPARAM(0), LPARAM(s.as_ptr() as isize));
    }
    let current = rows.iter().position(|r| r.1);
    *CACHE.lock().unwrap() = Some(ModelList {
        target: t,
        rows,
        loaded: std::time::Instant::now(),
    });
    if let Some(i) = current {
        SendMessageW(list, LB_SETCURSEL, WPARAM(i), LPARAM(0));
    }
}
pub unsafe fn select(h: HWND, list: HWND) {
    let i = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
    let mut cache = CACHE.lock().unwrap();
    let Some(c) = cache.as_mut() else { return };
    let Some((name, selected, enabled)) = c.rows.get(i).cloned() else {
        return;
    };
    if !enabled || selected || WORKING.load(Ordering::SeqCst) || PAUSED.load(Ordering::SeqCst) {
        return;
    }
    if TARGET.lock().unwrap().as_ref() != Some(&c.target) {
        dismiss(h);
        return;
    }
    for (j, row) in c.rows.iter_mut().enumerate() {
        row.1 = j == i;
    }
    let target = c.target.clone();
    drop(cache);
    queue(h, target, Action::Select(name));
    let _ = InvalidateRect(list, None, true);
}
pub unsafe fn draw_row(d: &windows::Win32::UI::Controls::DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let mut r = d.rcItem;
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    let cache = CACHE.lock().unwrap();
    let Some((name, checked, enabled)) = cache.as_ref().and_then(|c| c.rows.get(d.itemID as usize))
    else {
        return;
    };
    if *checked {
        ui::pill(dc, r, px(16), 0xfbf2e8);
    }
    let old = SelectObject(
        dc,
        HFONT(SendMessageW(d.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
    );
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(
        dc,
        COLORREF(if !enabled {
            0x999999
        } else if *checked {
            0x884721
        } else {
            0x252525
        }),
    );
    r.left += px(11);
    r.right -= px(12);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    if *checked {
        crate::ui::draw_text(dc, &mut [0x2713], &mut r, flags | DT_RIGHT);
    }
    r.right -= px(22);
    crate::ui::draw_text(
        dc,
        &mut name.encode_utf16().collect::<Vec<_>>(),
        &mut r,
        flags | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
}

pub fn fast() -> bool {
    FAST.load(Ordering::Relaxed)
}
pub unsafe fn set_fast(h: HWND, on: bool) {
    if FAST.swap(on, Ordering::Relaxed) != on {
        if let Ok(button) = GetDlgItem(h, 19) {
            let _ = InvalidateRect(button, None, true);
        }
    }
}
