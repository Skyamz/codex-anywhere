use super::*;
use codex_anywhere::probe::composer_actions::{self, Action};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
pub const READY: u32 = WM_APP + 175;
static STATE: Mutex<Value> = Mutex::new(Value::Null);
type Reply = std::result::Result<Vec<(String, bool)>, &'static str>;
static DATA: Mutex<Option<(Target, Value, Reply)>> = Mutex::new(None);
fn field(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}
pub fn hint() -> String {
    let v = STATE.lock().unwrap();
    let text = field(&v, "hint");
    if text.is_empty() {
        if field(&v, "chip").is_empty() {
            "和 Codex 一起工作".into()
        } else {
            "描述你的目标".into()
        }
    } else {
        text
    }
}
fn drafting(v: &Value) -> bool {
    !field(v, "hint").is_empty() || !field(v, "chip").is_empty()
}
fn label(v: &Value) -> String {
    let goal = field(v, "goal");
    if !goal.is_empty() {
        goal
    } else if drafting(v) {
        "目标模式   描述目标后发送以启动".into()
    } else {
        String::new()
    }
}
pub unsafe fn update(h: HWND, v: Value) {
    let old = {
        let mut current = STATE.lock().unwrap();
        if *current == v {
            return;
        }
        std::mem::replace(&mut *current, v.clone())
    };
    if old["mode"] != v["mode"] {
        dismiss(h);
    }
    let mut needs_layout = drafting(&old) != drafting(&v);
    for (i, key) in ["mode", "goal", "clear", "toggle", "edit", "chip"]
        .iter()
        .enumerate()
    {
        let name = if i == 1 { label(&v) } else { field(&v, key) };
        let prior = if i == 1 {
            label(&old)
        } else {
            field(&old, key)
        };
        if name == prior {
            continue;
        }
        if let Ok(c) = GetDlgItem(h, 130 + i as i32) {
            let _ = SetWindowTextW(c, &HSTRING::from(name.as_str()));
            let _ = InvalidateRect(c, None, false);
        }
        needs_layout |= prior.is_empty() != name.is_empty();
    }
    if old["hint"] != v["hint"] || old["chip"] != v["chip"] {
        let _ = InvalidateRect(GetDlgItem(h, 14).unwrap_or_default(), None, true);
    }
    if needs_layout {
        ui::layout(h);
    }
}
pub unsafe fn layout(h: HWND, x: i32, width: i32, y: i32) -> i32 {
    let v = STATE.lock().unwrap().clone();
    let show = |id, visible, left, top, w, height| {
        if let Ok(c) = GetDlgItem(h, id) {
            if visible {
                let _ = MoveWindow(c, left, top, w, height, true);
            }
            let _ = ShowWindow(c, if visible { SW_SHOWNA } else { SW_HIDE });
        }
    };
    show(
        130,
        !field(&v, "mode").is_empty(),
        x + px(42),
        y + px(67)
            + if images::files().is_empty() {
                0
            } else {
                px(68)
            },
        (width - px(293)).clamp(px(80), px(155)),
        px(32),
    );
    let shown = !label(&v).is_empty();
    let top = y - px(40);
    let mut right = x + width - px(10);
    for (id, key) in [
        (135, "chip"),
        (134, "edit"),
        (133, "toggle"),
        (132, "clear"),
    ] {
        let active =
            shown && !field(&v, key).is_empty() && (id == 135 || !field(&v, "goal").is_empty());
        let button_width = if id == 135 { px(86) } else { px(32) };
        if active {
            right -= button_width;
        }
        show(id, active, right, top, button_width, px(34));
    }
    show(131, shown, x + px(9), top, right - x - px(9), px(34));
    if shown {
        px(43)
    } else {
        0
    }
}
unsafe fn message(h: HWND, text: &str) {
    status(h, text);
    *NOTICE.lock().unwrap() = text.into();
    let _ = SetTimer(h, 2, 3100, None);
}
unsafe fn start(h: HWND, t: Target, v: Value, action: Action) {
    if PAUSED.load(Ordering::SeqCst) || menu::pending() || WORKING.swap(true, Ordering::SeqCst) {
        message(h, "请先恢复同步或等待当前操作完成");
        return;
    }
    AUTO.store(false, Ordering::SeqCst);
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    let owner = h.0 as usize;
    std::thread::spawn(move || {
        let r = composer_actions::run(owner, &t, &v, action);
        *DATA.lock().unwrap() = Some((t, v, r));
        let _ = PostMessageW(HWND(owner as _), READY, WPARAM(0), LPARAM(0));
    });
}
pub unsafe fn command(h: HWND, id: usize) {
    let Some(t) = TARGET.lock().unwrap().clone() else {
        return;
    };
    let v = STATE.lock().unwrap().clone();
    if id == 130 && !OPTIONS.lock().unwrap().is_empty() {
        dismiss(h);
        return;
    }
    if id == 131 {
        let _ = MessageBoxW(h, &HSTRING::from(label(&v)), w!("当前目标"), MB_OK);
        return;
    }
    let action = match id {
        130 => Action::List,
        132 => {
            if MessageBoxW(
                h,
                &HSTRING::from(format!("清除当前目标？\n\n{}", label(&v))),
                w!("清除目标"),
                MB_YESNO | MB_DEFBUTTON2,
            ) != IDYES
            {
                return;
            }
            Action::Goal("clear")
        }
        133 => Action::Goal("toggle"),
        134 => Action::Goal("edit"),
        135 => {
            let name = field(&v, "chip");
            if name.is_empty()
                || MessageBoxW(
                    h,
                    &HSTRING::from(format!("在 Codex 中执行「{name}」？")),
                    w!("目标模式"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) != IDYES
            {
                return;
            }
            Action::Goal("chip")
        }
        _ => return,
    };
    start(h, t, v, action)
}
pub unsafe fn ready(h: HWND) {
    WORKING.store(false, Ordering::SeqCst);
    let Some((t, v, result)) = DATA.lock().unwrap().take() else {
        return;
    };
    if PAUSED.load(Ordering::SeqCst) || TARGET.lock().unwrap().as_ref() != Some(&t) {
        return;
    }
    let rows = match result {
        Err(e) => {
            message(h, e);
            return;
        }
        Ok(r) => r,
    };
    if rows.is_empty() {
        refresh(h);
        return;
    }
    if v["mode"] != STATE.lock().unwrap()["mode"] {
        return;
    }
    if rows.len() > 8 {
        message(h, "请在 Codex 中查看权限列表");
        return;
    }
    let panel = GetDlgItem(h, 136).unwrap_or_default();
    for i in 0..8 {
        let c = GetDlgItem(panel, 140 + i).unwrap_or_default();
        if let Some((name, _)) = rows.get(i as usize) {
            let _ = SetWindowTextW(c, &HSTRING::from(name.as_str()));
            let _ = ShowWindow(c, SW_SHOWNA);
        } else {
            let _ = ShowWindow(c, SW_HIDE);
        }
    }
    *OPTIONS.lock().unwrap() = rows;
    position(h);
    let _ = ShowWindow(panel, SW_SHOWNA);
    let _ = InvalidateRect(panel, None, true);
}
static OPTIONS: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
pub unsafe fn init(h: HWND, instance: HINSTANCE, font: HFONT) -> Result<()> {
    let panel = CreateWindowExW(
        Default::default(),
        w!("STATIC"),
        w!("更改权限"),
        WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
        0,
        0,
        1,
        1,
        h,
        HMENU(136 as _),
        instance,
        None,
    )?;
    SetWindowSubclass(panel, Some(menu::card_proc), 1, 0).ok()?;
    for id in 140..148 {
        let c = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!(""),
            WS_CHILD | WINDOW_STYLE(BS_OWNERDRAW as u32),
            0,
            0,
            1,
            1,
            panel,
            HMENU(id as _),
            instance,
            None,
        )?;
        SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
    }
    Ok(())
}
pub unsafe fn dismiss(h: HWND) {
    OPTIONS.lock().unwrap().clear();
    if let Ok(p) = GetDlgItem(h, 136) {
        let _ = ShowWindow(p, SW_HIDE);
    }
}
pub unsafe fn outside(h: HWND, msg: &MSG) {
    if OPTIONS.lock().unwrap().is_empty() {
        return;
    }
    let Ok(p) = GetDlgItem(h, 136) else { return };
    if (msg.message == WM_KEYDOWN && msg.wParam.0 == 27)
        || (matches!(
            msg.message,
            WM_LBUTTONDOWN | WM_NCLBUTTONDOWN | WM_RBUTTONDOWN
        ) && !IsChild(p, msg.hwnd).as_bool()
            && msg.hwnd != p
            && msg.hwnd != GetDlgItem(h, 130).unwrap_or_default())
    {
        dismiss(h);
    }
}
pub unsafe fn position(h: HWND) {
    let n = OPTIONS.lock().unwrap().len() as i32;
    if n == 0 {
        return;
    }
    let Ok(p) = GetDlgItem(h, 136) else { return };
    let mut r = RECT::default();
    let _ = GetWindowRect(GetDlgItem(h, 14).unwrap_or_default(), &mut r);
    let mut pt = POINT {
        x: r.left,
        y: r.top,
    };
    let _ = ScreenToClient(h, &mut pt);
    let width = (r.right - r.left + px(24)).min(px(424));
    let row = ((pt.y - px(76)) / n).clamp(px(32), px(53));
    let height = row * n + px(12);
    for i in 0..n {
        let c = GetDlgItem(p, 140 + i).unwrap_or_default();
        let _ = MoveWindow(c, px(6), px(6) + row * i, width - px(12), row, true);
        let _ = InvalidateRect(c, None, true);
    }
    SetWindowRgn(
        p,
        CreateRoundRectRgn(0, 0, width + 1, height + 1, px(28), px(28)),
        true,
    );
    let _ = SetWindowPos(
        p,
        HWND_TOP,
        pt.x - px(12),
        pt.y - height - px(18),
        width,
        height,
        SWP_NOACTIVATE,
    );
}
pub unsafe fn select(h: HWND, index: usize) {
    let Some(t) = TARGET.lock().unwrap().clone() else {
        return;
    };
    let v = STATE.lock().unwrap().clone();
    let current = field(&v, "mode");
    let item = OPTIONS.lock().unwrap().get(index).cloned();
    let Some((ref name, true)) = item else { return };
    dismiss(h);
    if name == &current || name.starts_with(&format!("{current} ")) {
        return;
    }
    if MessageBoxW(
        h,
        &HSTRING::from(format!(
            "当前权限为「{current}」。确认切换到以下设置？\n\n{name}"
        )),
        w!("更改 Codex 权限"),
        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
    ) == IDYES
    {
        start(h, t, v, Action::Choose(name.clone()));
    }
}
pub unsafe fn draw(d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let mut r = d.rcItem;
    let v = STATE.lock().unwrap().clone();
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    let color = 0x797674;
    if d.CtlID >= 140 {
        let Some((name, enabled)) = OPTIONS
            .lock()
            .unwrap()
            .get((d.CtlID - 140) as usize)
            .cloned()
        else {
            return;
        };
        let current = field(&v, "mode");
        let active =
            !current.is_empty() && (name == current || name.starts_with(&format!("{current} ")));
        if active || d.itemState.0 & 1 != 0 {
            ui::pill(dc, r, px(18), 0xf4f4f4);
        }
        let old = SelectObject(
            dc,
            HFONT(SendMessageW(d.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
        );
        SetBkMode(dc, TRANSPARENT);
        let (title, desc) = name.split_once(' ').unwrap_or((&name, ""));
        if active {
            ui::stroke(
                dc,
                px(9),
                r.bottom / 2 - px(6),
                &[(1, 6), (5, 10), (13, 1)],
                1.6,
                0x383531,
            );
        }
        r.left = px(35);
        r.right -= px(7);
        let flags = DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS;
        let mut area = r;
        area.bottom = r.bottom / 2 + px(3);
        SetTextColor(
            dc,
            COLORREF(if !enabled {
                0xbbbbbb
            } else if title.contains("完全") {
                0x324bbc
            } else {
                0x242424
            }),
        );
        crate::ui::draw_text(
            dc,
            &mut title.encode_utf16().collect::<Vec<_>>(),
            &mut area,
            flags,
        );
        area.top = r.bottom / 2 - px(3);
        area.bottom = r.bottom;
        SetTextColor(dc, COLORREF(0x858585));
        crate::ui::draw_text(
            dc,
            &mut desc.encode_utf16().collect::<Vec<_>>(),
            &mut area,
            flags,
        );
        SelectObject(dc, old);
        return;
    }
    if d.CtlID != 130 || d.itemState.0 & 1 != 0 {
        ui::pill(
            dc,
            r,
            px(14),
            if d.itemState.0 & 1 != 0 {
                0xefefef
            } else {
                0xfafafa
            },
        );
    }
    let glyph = |p: &[(i32, i32)]| ui::stroke(dc, px(7), px(8), p, 1.25, color);
    match d.CtlID {
        132 => {
            glyph(&[(2, 5), (16, 5)]);
            glyph(&[(5, 5), (6, 16), (13, 16), (14, 5)]);
            glyph(&[(7, 5), (7, 3), (12, 3), (12, 5)]);
            glyph(&[(8, 8), (8, 13)]);
            glyph(&[(11, 8), (11, 13)]);
            return;
        }
        133 => {
            glyph(&[
                (9, 2),
                (13, 3),
                (16, 7),
                (16, 11),
                (13, 15),
                (9, 16),
                (5, 15),
                (2, 11),
                (2, 7),
                (5, 3),
                (9, 2),
            ]);
            if field(&v, "toggle").contains("暂停") || field(&v, "toggle").starts_with("Pause") {
                glyph(&[(7, 6), (7, 12)]);
                glyph(&[(11, 6), (11, 12)]);
            } else {
                glyph(&[(7, 6), (12, 9), (7, 12), (7, 6)]);
            }
            return;
        }
        134 => {
            preview::icon(dc, px(8), px(9), preview::Icon::Edit, color);
            return;
        }
        _ => {}
    }
    let old = SelectObject(
        dc,
        HFONT(SendMessageW(d.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
    );
    SetBkMode(dc, TRANSPARENT);
    let flags = DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS;
    let write = |s: &str, mut area: RECT, ink, align| {
        if s.is_empty() {
            return 0;
        }
        SetTextColor(dc, COLORREF(ink));
        let mut txt = s.encode_utf16().collect::<Vec<_>>();
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &txt, &mut size);
        crate::ui::draw_text(dc, &mut txt, &mut area, flags | align);
        size.cx
    };
    if d.CtlID == 135 {
        write(&field(&v, "chip"), r, color, DT_CENTER);
    } else if d.CtlID == 130 {
        r.left += px(3);
        let width = write(&field(&v, "mode"), r, 0x62605e, DT_LEFT);
        ui::stroke(
            dc,
            r.left + width + px(6),
            px(14),
            &[(0, 0), (4, 4), (8, 0)],
            1.25,
            color,
        );
    } else {
        glyph(&[
            (10, 2),
            (6, 3),
            (3, 6),
            (2, 10),
            (4, 14),
            (8, 16),
            (12, 16),
            (15, 13),
            (16, 9),
        ]);
        glyph(&[(9, 6), (6, 8), (6, 11), (9, 13), (12, 11)]);
        glyph(&[(9, 9), (16, 2), (15, 6), (12, 6), (12, 3), (16, 2)]);
        r.left = px(32);
        r.right -= px(9);
        let text = label(&v);
        let (body, clock) = composer_actions::split_clock(&text);
        if !clock.is_empty() {
            r.right -= write(&format!(" · {clock}"), r, color, DT_RIGHT) + px(4);
        }
        let (heading, detail) = body.split_once(' ').unwrap_or((body, ""));
        r.left += write(heading, r, 0x282522, DT_LEFT) + px(7);
        if r.right > r.left {
            write(detail, r, color, DT_LEFT);
        }
    }
    SelectObject(dc, old);
}

#[test]
fn goal_strip_transitions() {
    use serde_json::json;
    unsafe {
        let h = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            720,
            540,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        for id in 130..=135 {
            CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!(""),
                WS_CHILD,
                0,
                0,
                1,
                1,
                h,
                HMENU(id as _),
                None,
                None,
            )
            .unwrap();
        }
        let set = |data: Value| {
            update(h, data);
            layout(h, 10, 700, 410)
        };
        let visible =
            |id| GetWindowLongW(GetDlgItem(h, id).unwrap(), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
        let text = |id| {
            let mut b = [0; 160];
            let n = GetWindowTextW(GetDlgItem(h, id).unwrap(), &mut b);
            String::from_utf16_lossy(&b[..n as usize])
        };
        assert!(set(json!({"mode":"帮我批准","chip":"明确目标","hint":"描述你的目标"})) > 0);
        assert!(visible(135) && visible(131) && !visible(133));
        let mut view = json!({"mode":"帮我批准","goal":"进行中的目标 检查测试 20s","clear":"清除目标","toggle":"暂停目标","edit":"编辑目标"});
        assert!(set(view.clone()) > 0);
        assert!((130..=134).all(visible) && !visible(135));
        assert_eq!(text(130), "帮我批准");
        assert!(text(131).ends_with("20s"));
        view["goal"] = json!("进行中的目标 检查测试 21s");
        set(view.clone());
        assert!(text(131).ends_with("21s"));
        view["toggle"] = json!("继续目标");
        view["goal"] = json!("已暂停的目标 检查测试 21s");
        set(view);
        assert_eq!(text(133), "继续目标");
        assert_eq!(set(Value::Null), 0);
        assert!(!(130..=135).any(visible));
        DestroyWindow(h).unwrap();
    }
}
