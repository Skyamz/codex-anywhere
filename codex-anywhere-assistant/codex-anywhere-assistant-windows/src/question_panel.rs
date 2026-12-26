use super::*;
use codex_anywhere::probe::questions;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
static CARD: Mutex<Value> = Mutex::new(Value::Null);
static RESULT_CARD: Mutex<Option<&'static str>> = Mutex::new(None);
pub const FINISHED: u32 = WM_APP + 160;
pub fn visible() -> bool {
    !CARD.lock().unwrap().is_null()
}
pub unsafe fn create(h: HWND, instance: HINSTANCE, font: HFONT, small: HFONT) -> Result<()> {
    for id in 100..=112 {
        let (cls, style, f) = if id == 100 {
            (
                w!("EDIT"),
                WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32),
                font,
            )
        } else {
            (
                w!("BUTTON"),
                WINDOW_STYLE(BS_OWNERDRAW as u32) | WS_TABSTOP,
                small,
            )
        };
        let c = CreateWindowExW(
            Default::default(),
            cls,
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS | style,
            0,
            0,
            1,
            1,
            h,
            HMENU(id as _),
            instance,
            None,
        )?;
        SendMessageW(c, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(0));
    }
    Ok(())
}
pub unsafe fn update(h: HWND, mut card: Value) {
    if card["items"].as_array().is_some_and(|a| a.len() > 12) {
        card = Value::Null;
    }
    {
        let mut state = CARD.lock().unwrap();
        if *state == card {
            return;
        }
        *state = card.clone();
    }
    let mut title = card["prompt"].as_str().unwrap_or_default().to_owned();
    if let Some(note) = card["note"].as_str().filter(|v| !v.is_empty()) {
        title.push_str(&format!("\r\n补充回复：{note}"));
    }
    for id in 100..=112 {
        let Ok(c) = GetDlgItem(h, id) else { continue };
        let name = if id == 100 {
            Some(title.as_str()).filter(|s| !s.is_empty())
        } else {
            card["items"][(id - 101) as usize]["name"].as_str()
        };
        if let Some(s) = name {
            let _ = SetWindowTextW(c, &HSTRING::from(s));
            let _ = InvalidateRect(c, None, false);
        } else {
            let _ = ShowWindow(c, SW_HIDE);
        }
    }
    if !card.is_null() {
        menu::dismiss(h);
    }
    ui::layout(h);
}
pub unsafe fn layout(h: HWND, x: i32, width: i32, bottom: i32, room: i32) -> i32 {
    let card = CARD.lock().unwrap().clone();
    let Some(items) = card["items"].as_array() else {
        return 0;
    };
    let n = items.iter().filter(|e| e["option"] == true).count() as i32;
    let m = items.len() as i32 - n;
    if n == 0 || m == 0 {
        return 0;
    }
    let row = ((room - px(85)) / n).clamp(px(20), px(43));
    let title = (room - n * row - px(52)).clamp(px(26), px(65));
    let height = title + n * row + px(49);
    let top = bottom - height;
    let show = |id, x, y, w, b| {
        if let Ok(c) = GetDlgItem(h, id) {
            let _ = MoveWindow(c, x, y, w, b, true);
            let _ = ShowWindow(c, SW_SHOWNA);
        }
    };
    show(100, x + px(10), top + px(3), width - px(20), title - px(3));
    let mut y = top + title;
    let bw = ((width - px(8)) / m).min(px(88));
    let mut bx = x + width - bw * m;
    for (i, item) in items.iter().enumerate() {
        if item["option"] == true {
            show(101 + i as i32, x, y, width, row - px(2));
            y += row;
        } else {
            show(101 + i as i32, bx, bottom - px(43), bw - px(5), px(33));
            bx += bw;
        }
    }
    height
}
pub unsafe fn draw(d: &DRAWITEMSTRUCT) {
    let card = CARD.lock().unwrap().clone();
    let item = &card["items"][(d.CtlID - 101) as usize];
    let dc = d.hDC;
    let mut r = d.rcItem;
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    let option = item["option"] == true;
    let checked = item["selected"] == true;
    let primary = !option
        && item["enabled"] == true
        && matches!(
            item["name"].as_str(),
            Some(
                "发送"
                    | "提交"
                    | "下一步"
                    | "下一题"
                    | "继续"
                    | "Send"
                    | "Submit"
                    | "Next"
                    | "Continue"
            )
        );
    let ink = if primary {
        0xffffff
    } else if item["enabled"] != true {
        0xaaaaaa
    } else {
        0x201e1c
    };
    let fill = if primary {
        0x201e1c
    } else if checked || d.itemState.0 & 1 != 0 {
        0xefeeee
    } else {
        0xf9f8f7
    };
    ui::pill(dc, r, if option { px(15) } else { px(30) }, fill);
    if option {
        let cy = r.bottom / 2;
        for (size, color) in [
            (16, if checked { 0x201e1c } else { 0xbababa }),
            (13, 0xffffff),
            (8, if checked { 0x201e1c } else { 0xffffff }),
        ] {
            let radius = px(size) / 2;
            ui::pill(
                dc,
                RECT {
                    left: px(21) - radius,
                    top: cy - radius,
                    right: px(21) + radius,
                    bottom: cy + radius,
                },
                radius * 2,
                color,
            );
        }
        r.left += px(41);
        r.right -= px(10);
    }
    let old = SelectObject(
        dc,
        HFONT(SendMessageW(d.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
    );
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(ink));
    let mut text: Vec<u16> = item["name"]
        .as_str()
        .unwrap_or_default()
        .encode_utf16()
        .collect();
    let flags = DT_SINGLELINE
        | DT_VCENTER
        | DT_END_ELLIPSIS
        | DT_NOPREFIX
        | if option { DT_LEFT } else { DT_CENTER };
    crate::ui::draw_text(dc, &mut text, &mut r, flags);
    SelectObject(dc, old);
}
pub unsafe fn click(h: HWND, i: usize) {
    let card = CARD.lock().unwrap().clone();
    if PAUSED.load(Ordering::SeqCst) || card["items"][i]["enabled"] != true {
        return;
    }
    let Some(t) = TARGET.lock().unwrap().clone() else {
        return;
    };
    if WORKING.swap(true, Ordering::SeqCst) {
        return;
    }
    AUTO.store(false, Ordering::SeqCst);
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    let owner = h.0 as usize;
    std::thread::spawn(move || {
        *RESULT_CARD.lock().unwrap() = questions::click(owner, t, card, i).err();
        let _ = PostMessageW(HWND(owner as _), FINISHED, WPARAM(0), LPARAM(0));
    });
}
pub unsafe fn finish(h: HWND) {
    WORKING.store(false, Ordering::SeqCst);
    if let Some(e) = RESULT_CARD.lock().unwrap().take() {
        status(h, e);
        *NOTICE.lock().unwrap() = e.into();
        let _ = SetTimer(h, 2, 2500, None);
    }
    if !PAUSED.load(Ordering::SeqCst) {
        refresh(h);
    }
}
