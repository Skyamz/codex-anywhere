use super::*;
const HEADER: i32 = 56;
const ROW: i32 = 32;
pub fn append(
    rtf: &mut String,
    offset: &mut i32,
    marks: &mut Vec<preview::Mark>,
    data: &Value,
    live: bool,
) {
    let Some(files) = data["files"].as_array() else {
        return;
    };
    // Reserve one RichEdit paragraph per row so even tall cards scroll normally.
    marks.push(preview::Mark::Card(*offset + 1, data.clone().into(), live));
    for height in std::iter::once(HEADER + 8).chain(files.iter().map(|_| ROW)) {
        rtf.push_str(&format!(
            r"\par\pard\plain\fs21\sl-{}\slmult0 ",
            height * 15
        ));
        *offset += 1;
    }
}
fn height(data: &Value) -> i32 {
    px(HEADER) + data["files"].as_array().map_or(0, Vec::len) as i32 * px(ROW)
}
pub unsafe fn paint(dc: HDC, width: i32, y: i32, data: &Value, live: bool) {
    let bottom = height(data);
    if y + bottom < 0 {
        return;
    }
    let saved = SaveDC(dc);
    if saved == 0 {
        return;
    }
    let _ = SetViewportOrgEx(dc, px(4), y + px(4), None);
    draw(dc, rect(0, 0, width - px(16), bottom), data, live);
    let _ = RestoreDC(dc, saved);
}
fn rect(x: i32, y: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right,
        bottom,
    }
}
unsafe fn label(dc: HDC, mut area: RECT, value: &str, color: u32, right: bool) {
    SetTextColor(dc, COLORREF(color));
    let mut text: Vec<u16> = value.encode_utf16().collect();
    crate::ui::draw_text(
        dc,
        &mut text,
        &mut area,
        DT_SINGLELINE
            | DT_VCENTER
            | DT_NOPREFIX
            | DT_END_ELLIPSIS
            | if right { DT_RIGHT } else { DT_LEFT },
    );
}
unsafe fn draw(dc: HDC, r: RECT, data: &Value, live: bool) {
    let Some(files) = data["files"].as_array() else {
        return;
    };
    let w = r.right;
    let head = px(HEADER);
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    ui::pill(dc, r, px(22), 0xeaeaea);
    ui::pill(dc, rect(1, 1, w - 1, r.bottom - 1), px(22), 0xffffff);
    let f = ui::font(13);
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    preview::icon(dc, px(13), px(8), preview::Icon::Edit, 0x727272);
    let title = data["title"].as_str().unwrap_or_default();
    label(
        dc,
        rect(px(37), px(3), w - px(if live { 152 } else { 12 }), px(28)),
        title,
        0x242424,
        false,
    );
    if live {
        for (key, title, left, right) in [("undo", "撤销", 146, 94), ("view", "查看变更", 90, 8)]
        {
            let area = rect(w - px(left), px(12), w - px(right), px(44));
            ui::pill(dc, area, px(20), 0xf6f6f6);
            label(
                dc,
                rect(area.left + px(13), area.top, area.right, area.bottom),
                title,
                if data[key] == true {
                    0x242424
                } else {
                    0xbababa
                },
                false,
            );
        }
    }
    for (x, key, color) in [(13, "added", 0x33882c), (66, "removed", 0x3232c5)] {
        label(
            dc,
            rect(px(x), px(25), px(x + 52), head),
            data[key].as_str().unwrap_or_default(),
            color,
            false,
        );
    }
    for (i, file) in files.iter().enumerate() {
        let y = head + i as i32 * px(ROW);
        let bottom = y + px(ROW);
        if i == 0 {
            ui::pill(dc, rect(1, y, w - 1, y + 1), 1, 0xeaeaea);
        }
        preview::icon(dc, px(13), y + px(8), preview::Icon::File, 0x808080);
        for (j, left, right, color) in [
            (0, px(37), w - px(136), 0x666462),
            (1, w - px(133), w - px(74), 0x33882c),
            (2, w - px(72), w - px(13), 0x3232c5),
        ] {
            label(
                dc,
                rect(left, y, right, bottom),
                file[j].as_str().unwrap_or_default(),
                color,
                j != 0,
            );
        }
    }
    SelectObject(dc, old);
    let _ = DeleteObject(f);
}
thread_local! {static DOWN:std::cell::Cell<Option<(i32,i32)>>=const{std::cell::Cell::new(None)};}
pub fn actionable(width: i32, x: i32, y: i32, data: &Value) -> bool {
    if x < 0 || x >= width || y < 0 || y >= height(data) {
        return false;
    }
    if y >= px(HEADER) {
        return true;
    }
    (px(12)..px(44)).contains(&y)
        && ((data["undo"] == true && (width - px(146)..width - px(94)).contains(&x))
            || (data["view"] == true && (width - px(90)..width - px(8)).contains(&x)))
}
pub unsafe fn click(child: HWND, m: u32, l: LPARAM) -> bool {
    let mut r = RECT::default();
    let _ = GetClientRect(child, &mut r);
    r.right -= px(16);
    let x = l.0 as i16 as i32 - px(4);
    let local_y = (l.0 >> 16) as i16 as i32;
    let down = DOWN.take();
    for mark in links::marks() {
        let preview::Mark::Card(index, data, true) = mark else {
            continue;
        };
        let y = local_y - preview::point(child, index).y - px(4);
        if !actionable(r.right, x, y, &data) {
            continue;
        }
        if m == WM_LBUTTONDOWN {
            DOWN.set(Some((x, local_y)));
            return true;
        }
        if down.is_none_or(|(a, b)| (x - a).abs() > px(4) || (local_y - b).abs() > px(4)) {
            return false;
        }
        activate(child, r, x, y, (*data).clone());
        return true;
    }
    false
}
unsafe fn activate(child: HWND, r: RECT, x: i32, y: i32, data: Value) {
    let files = data["files"].as_array().unwrap();
    let key = if y >= px(HEADER) {
        files[((y - px(HEADER)) / px(ROW)) as usize][3]
            .as_str()
            .unwrap_or_default()
    } else if (r.right - px(146)..r.right - px(94)).contains(&x) && (px(12)..px(44)).contains(&y) {
        if data["undo"] != true
            || MessageBoxW(
                child,
                w!("确认在 Codex 中撤销这组文件变更？"),
                w!("撤销变更"),
                MB_YESNO | MB_DEFBUTTON2,
            ) != IDYES
        {
            return;
        }
        "undo"
    } else if data["view"] == true
        && (r.right - px(90)..r.right - px(8)).contains(&x)
        && (px(12)..px(44)).contains(&y)
    {
        "view"
    } else {
        return;
    };
    let Some(target) = TARGET.lock().unwrap().clone() else {
        return;
    };
    let Ok(h) = GetParent(child) else {
        return;
    };
    if PAUSED.load(Ordering::SeqCst) || WORKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let key = key.to_string();
    let handle = h.0 as usize;
    std::thread::spawn(move || {
        let message = codex_anywhere::probe::changes::activate(
            target,
            codex_anywhere::probe::changes::Action::Card(data, key),
        )
        .err()
        .unwrap_or("已请求 Codex 打开或更新变更");
        *RESULT.lock().unwrap() = Some((String::new(), false, message.into()));
        let _ = PostMessageW(HWND(handle as _), DONE, WPARAM(0), LPARAM(0));
    });
}
