use super::*;
use std::ptr::null_mut;
use std::sync::atomic::AtomicI32;
use windows::Win32::Graphics::GdiPlus as gp;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
static SCALE: AtomicI32 = AtomicI32::new(96);
pub fn px(x: i32) -> i32 {
    (x * SCALE.load(Ordering::Relaxed) + 48) / 96
}
pub unsafe fn init() {
    let _ = SetProcessDPIAware();
    let dc = GetDC(None);
    SCALE.store(GetDeviceCaps(dc, LOGPIXELSX).max(96), Ordering::Relaxed);
    ReleaseDC(None, dc);
}
pub unsafe fn font(size: i32) -> HFONT {
    CreateFontW(
        -px(size),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as _,
        OUT_DEFAULT_PRECIS.0 as _,
        CLIP_DEFAULT_PRECIS.0 as _,
        CLEARTYPE_QUALITY.0 as _,
        DEFAULT_PITCH.0 as _,
        w!("Microsoft YaHei UI"),
    )
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
unsafe fn bounds(h: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    r
}
unsafe fn place(h: HWND, id: i32, r: RECT) {
    if let Ok(c) = GetDlgItem(h, id) {
        let _ = MoveWindow(c, r.left, r.top, r.right - r.left, r.bottom - r.top, true);
    }
}
unsafe fn text(h: HWND) -> Vec<u16> {
    let mut v = vec![0; GetWindowTextLengthW(h) as usize + 1];
    let n = GetWindowTextW(h, &mut v);
    v.truncate(n as usize);
    v
}
fn column(r: RECT) -> (i32, i32, i32) {
    let width = (r.right - px(40)).clamp(px(360), px(810));
    ((r.right - width) / 2, width, r.bottom - px(132))
}
pub unsafe fn layout(h: HWND) {
    let Ok(_) = GetDlgItem(h, 18) else { return };
    let r = bounds(h);
    let (x, width, y) = column(r);
    place(h, 150, rect(r.right - px(401), px(6), px(63), px(30)));
    place(h, 18, rect(r.right - px(231), px(6), px(96), px(30)));
    for i in 0..3 {
        place(
            h,
            20 + i,
            rect(r.right - px(126 - i * 42), px(3), px(42), px(36)),
        );
    }
    let top = px(50);
    let attached = !images::files().is_empty();
    let extra = if attached { px(68) } else { 0 };
    let extra = extra + widgets::layout(h, x, width, y - extra);
    let room = (y - top - px(34) - extra).max(1);
    let available = (room - question_panel::layout(h, x, width, top + room, room)).max(1);

    scroll::layout(h, x, top, width, available);
    place(
        h,
        12,
        rect(x + px(4), y - px(29) - extra, width - px(8), px(24)),
    );
    place(h, 14, rect(x + px(16), y + px(13), width - px(32), px(47)));
    let by = y + px(67);
    place(h, 30, rect(x + px(7), by, px(32), px(32)));
    place(h, 31, rect(x + px(8), y - px(66), width - px(58), px(62)));
    place(h, 33, rect(x + width - px(44), y - px(50), px(36), px(29)));
    if let Ok(button) = GetDlgItem(h, 33) {
        let _ = ShowWindow(button, if attached { SW_SHOWNA } else { SW_HIDE });
    }
    if let Ok(button) = GetDlgItem(h, 31) {
        let _ = ShowWindow(button, if attached { SW_SHOWNA } else { SW_HIDE });
    }
    place(h, 13, rect(r.right - px(334), px(5), px(99), px(32)));
    place(h, 16, rect(x + width - px(44), by - px(1), px(34), px(34)));
    place(h, 15, rect(x + width - px(150), by, px(97), px(32)));
    place(h, 17, rect(x + width - px(264), by, px(108), px(32)));
    place(h, 19, rect(x + width - px(250), by, px(192), px(32)));
    menu::position(h);
    add_panel::position(h);
    widgets::position(h);
    let _ = InvalidateRect(h, None, true);
}
pub unsafe fn pill(dc: HDC, r: RECT, d: i32, color: u32) {
    let w = (r.right - r.left) as f32;
    let h = (r.bottom - r.top) as f32;
    let d = (d as f32).min(w).min(h);
    if d <= 0.0 {
        return;
    }
    graphics(dc, |g| {
        let mut path = null_mut();
        if gp::GdipCreatePath(gp::FillModeAlternate, &mut path) != gp::Ok {
            return;
        }
        let x = r.left as f32;
        let y = r.top as f32;
        for (left, top, start) in [
            (x, y, 180.),
            (x + w - d, y, 270.),
            (x + w - d, y + h - d, 0.),
            (x, y + h - d, 90.),
        ] {
            gp::GdipAddPathArc(path, left, top, d, d, start, 90.);
        }
        gp::GdipClosePathFigure(path);
        fill(color, |brush| {
            gp::GdipFillPath(g, brush, path);
        });
        gp::GdipDeletePath(path);
    });
}
pub unsafe fn graphics(dc: HDC, draw: impl FnOnce(*mut gp::GpGraphics)) {
    static TOKEN: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if *TOKEN.get_or_init(|| {
        let mut token = 0;
        let options = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        gp::GdiplusStartup(&mut token, &options, null_mut());
        token
    }) == 0
    {
        return;
    }
    let mut g = null_mut();
    if gp::GdipCreateFromHDC(dc, &mut g) == gp::Ok {
        gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias);
        draw(g);
        gp::GdipDeleteGraphics(g);
    }
}
fn argb(color: u32) -> u32 {
    0xff000000 | ((color & 255) << 16) | (color & 0xff00) | ((color >> 16) & 255)
}
unsafe fn fill(color: u32, draw: impl FnOnce(*mut gp::GpBrush)) {
    let mut brush = null_mut();
    if gp::GdipCreateSolidFill(argb(color), &mut brush) == gp::Ok {
        draw(brush.cast());
        gp::GdipDeleteBrush(brush.cast());
    }
}
pub unsafe fn paint(h: HWND) {
    let mut p = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut p);
    let r = bounds(h);
    let (x, w, y) = column(r);
    let size = px(26);
    let _ = DrawIconEx(
        dc,
        px(15),
        px(8),
        app_icon(size),
        size,
        size,
        0,
        None,
        DI_NORMAL,
    );
    let f = font(14);
    let old = SelectObject(dc, f);
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(dc, COLORREF(0x242220));
    let mut title: Vec<u16> = "Codex Anywhere".encode_utf16().collect();
    if r.right > px(510) {
        crate::ui::draw_text(
            dc,
            &mut title,
            &mut rect(px(47), 0, (w + 2 * x - px(452)).max(px(32)), px(42)),
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
        );
    }
    SelectObject(dc, old);
    let _ = DeleteObject(f);
    for (pad, shade) in [(5, 0xfcfcfc), (3, 0xf9f9f9), (1, 0xf5f5f5), (0, 0xe3e3e3)] {
        let a = px(pad);
        pill(
            dc,
            rect(x - a, y - a, w + 2 * a, px(109) + 2 * a),
            px(44) + 2 * a,
            shade,
        );
    }
    let edge = px(1);
    pill(
        dc,
        rect(x + edge, y + edge, w - 2 * edge, px(109) - 2 * edge),
        px(43),
        0xffffff,
    );
    let _ = EndPaint(h, &p);
}
unsafe fn line(dc: HDC, pts: &[(i32, i32)], weight: i32, color: u32) {
    stroke(dc, 0, 0, pts, weight as f32, color)
}
pub unsafe fn stroke(dc: HDC, left: i32, top: i32, pts: &[(i32, i32)], weight: f32, color: u32) {
    let scale = SCALE.load(Ordering::Relaxed) as f32 / 96.;
    let points: Vec<_> = pts
        .iter()
        .map(|&(x, y)| gp::PointF {
            X: left as f32 + x as f32 * scale,
            Y: top as f32 + y as f32 * scale,
        })
        .collect();
    graphics(dc, |g| {
        let mut pen = null_mut();
        if gp::GdipCreatePen1(argb(color), weight * scale, gp::UnitPixel, &mut pen) == gp::Ok {
            gp::GdipSetPenLineJoin(pen, gp::LineJoinRound);
            gp::GdipSetPenStartCap(pen, gp::LineCapRound);
            gp::GdipSetPenEndCap(pen, gp::LineCapRound);
            gp::GdipDrawLines(g, pen, points.as_ptr(), points.len() as i32);
            gp::GdipDeletePen(pen);
        }
    });
}
unsafe fn lightning(dc: HDC, r: RECT, color: u32) {
    let scale = SCALE.load(Ordering::Relaxed) as f32 / 96.;
    let cx = (r.left + r.right) as f32 * 0.5;
    let cy = (r.top + r.bottom) as f32 * 0.5;
    let points = [
        (3., -8.),
        (-6., 1.),
        (-1., 1.),
        (-3., 8.),
        (6., -2.),
        (1., -2.),
    ]
    .map(|(x, y)| gp::PointF {
        X: cx + x * scale,
        Y: cy + y * scale,
    });
    graphics(dc, |g| {
        fill(color, |brush| {
            gp::GdipFillPolygon(
                g,
                brush,
                points.as_ptr(),
                points.len() as i32,
                gp::FillModeAlternate,
            );
        })
    });
}
pub unsafe fn draw(l: LPARAM) {
    let d = &*(l.0 as *const DRAWITEMSTRUCT);
    if (101..=112).contains(&d.CtlID) {
        question_panel::draw(d);
        return;
    }
    if (130..=135).contains(&d.CtlID) || (140..148).contains(&d.CtlID) {
        widgets::draw(d);
        return;
    }
    if d.CtlID == 121 {
        add_panel::draw(d);
        return;
    }
    if d.CtlID == 28 {
        menu::draw_row(d);
        return;
    }
    let dc = d.hDC;
    let mut r = d.rcItem;
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    let pressed = d.itemState.0 & 1 != 0;
    if (20..=22).contains(&d.CtlID) {
        if pressed {
            pill(dc, r, px(10), 0xeeeeee)
        }
        let ink = 0x383531;
        match d.CtlID {
            20 => line(dc, &[(16, 18), (26, 18)], 1, ink),
            21 => {
                line(
                    dc,
                    &[(16, 13), (26, 13), (26, 23), (16, 23), (16, 13)],
                    1,
                    ink,
                );
            }
            _ => {
                line(dc, &[(16, 13), (26, 23)], 1, ink);
                line(dc, &[(26, 13), (16, 23)], 1, ink);
            }
        }
        return;
    }
    if d.CtlID == 33 {
        pill(dc, r, px(18), if pressed { 0xe5e5e5 } else { 0xf5f5f5 });
        stroke(
            dc,
            px(10),
            px(7),
            &[
                (0, 8),
                (3, 4),
                (6, 2),
                (10, 2),
                (13, 4),
                (16, 8),
                (13, 12),
                (10, 14),
                (6, 14),
                (3, 12),
                (0, 8),
            ],
            1.25,
            0x696969,
        );
        pill(dc, rect(px(15), px(12), px(6), px(6)), px(6), 0x696969);
        return;
    }
    if d.CtlID == 30 {
        if pressed {
            pill(dc, r, px(32), 0xeeeeee);
        }
        line(dc, &[(9, 16), (23, 16)], 2, 0x383531);
        line(dc, &[(16, 9), (16, 23)], 2, 0x383531);
        return;
    }
    if d.CtlID == 16 {
        pill(dc, r, r.right, if pressed { 0x525252 } else { 0x201e1c });
        if STOP_MODE.load(Ordering::SeqCst) {
            let side = px(12);
            pill(
                dc,
                rect((r.right - side) / 2, (r.bottom - side) / 2, side, side),
                px(4),
                0xffffff,
            );
            return;
        }
        line(dc, &[(17, 24), (17, 10)], 2, 0xffffff);
        line(dc, &[(11, 16), (17, 10), (23, 16)], 2, 0xffffff);
        return;
    }
    let old = SelectObject(
        dc,
        HFONT(SendMessageW(d.hwndItem, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
    );
    let mut v = text(d.hwndItem);
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(
        dc,
        COLORREF(if matches!(d.CtlID, 13 | 18 | 19) {
            0x605e5c
        } else {
            0x383531
        }),
    );
    let mut flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    if d.CtlID == 31 {
        pill(dc, r, px(18), 0xf7f5f2);
        let end = images::draft(dc, r);
        if end == px(6) {
            preview::icon(dc, px(10), px(22), preview::Icon::Image, 0x777777);
        }
        SetTextColor(dc, COLORREF(0x696969));
        r.left += px(34).max(end);
        r.right -= px(12);
        flags |= DT_END_ELLIPSIS;
    } else if d.CtlID == 23 {
        r.left += px(4);
        flags |= DT_END_ELLIPSIS;
    } else if d.CtlID == 24 {
        let on = String::from_utf16_lossy(&v).contains('✓');
        pill(dc, r, px(25), if on { 0xfaefe8 } else { 0xf4f4f4 });
        let enabled =
            windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(d.hwndItem).as_bool();
        lightning(
            dc,
            r,
            if !enabled {
                0xbdbdbd
            } else if on {
                0x975c32
            } else {
                0x686868
            },
        );
        SelectObject(dc, old);
        return;
    } else if d.CtlID == 19 {
        if pressed {
            pill(dc, r, px(32), 0xeeeeee)
        }
        let width = r.right;
        r.right -= px(26);
        if menu::fast() {
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &v, &mut size);
            let left = (r.right - size.cx - px(18)).max(px(3));
            lightning(
                dc,
                RECT {
                    left,
                    right: left + px(13),
                    ..r
                },
                0x201e1c,
            );
            r.left = left + px(18);
            SetTextColor(dc, COLORREF(0x262422));
        }
        flags |= DT_RIGHT | DT_END_ELLIPSIS;
        let x = width * 96 / SCALE.load(Ordering::Relaxed);
        line(dc, &[(x - 19, 14), (x - 15, 18), (x - 11, 14)], 1, 0x706b67);
    } else if d.CtlID == 150 {
        let active = remote::active();
        pill(dc, r, px(30), if active { 0xe4f6e9 } else { 0xf4f4f4 });
        if active {
            SetTextColor(dc, COLORREF(0x426e18));
        }
        flags |= DT_CENTER;
    } else if d.CtlID == 18 {
        pill(dc, r, px(30), if pressed { 0xe8e8e8 } else { 0xf5f5f5 });
        preview::icon(dc, px(10), px(7), preview::Icon::History, 0x545454);
        r.left += px(31);
    } else if d.CtlID == 13 {
        if pressed {
            pill(dc, r, px(32), 0xf2f2f2)
        }
        if PAUSED.load(Ordering::SeqCst) {
            line(dc, &[(10, 10), (19, 16), (10, 22), (10, 10)], 2, 0x383531)
        } else {
            for x in [11, 17] {
                line(dc, &[(x, 11), (x, 21)], 2, 0x383531)
            }
        }
        r.left += px(28);
    } else {
        pill(dc, r, px(32), if pressed { 0xdddddd } else { 0xf2f2f2 });
        flags |= DT_CENTER
    }
    crate::ui::draw_text(dc, &mut v, &mut r, flags);
    SelectObject(dc, old);
}

pub unsafe extern "system" fn composer(
    ed: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if (m == WM_PASTE || (m == WM_CHAR && w.0 == 22)) && images::paste(ed) {
        return LRESULT(0);
    }
    if matches!(m, WM_LBUTTONDOWN | WM_SETFOCUS | WM_KEYDOWN) {
        if let Ok(h) = GetParent(ed) {
            menu::dismiss(h);
        }
    }
    let result = DefSubclassProc(ed, m, w, l);
    if (m == WM_PAINT || m == WM_PRINTCLIENT) && GetWindowTextLengthW(ed) == 0 && !composing(ed) {
        let dc = if m == WM_PAINT {
            GetDC(ed)
        } else {
            HDC(w.0 as _)
        };
        let saved = SaveDC(dc);
        let _ = SelectObject(
            dc,
            HFONT(SendMessageW(ed, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _),
        );
        let _ = SetTextColor(dc, COLORREF(0x908c87));
        let _ = SetBkMode(dc, TRANSPARENT);
        let mut hint: Vec<u16> = widgets::hint().encode_utf16().collect();
        let mut r = bounds(ed);
        r.left = px(2);
        crate::ui::draw_text(
            dc,
            &mut hint,
            &mut r,
            DT_NOPREFIX | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let _ = RestoreDC(dc, saved);
        if m == WM_PAINT {
            ReleaseDC(ed, dc);
        }
    }
    result
}

/// Paint the standard trackbar while retaining its native input and accessibility.
pub unsafe fn slider(l: LPARAM) -> Option<LRESULT> {
    use windows::Win32::UI::Controls::*;
    let header = &*(l.0 as *const NMHDR);
    if header.idFrom != 25 || header.code != NM_CUSTOMDRAW {
        return None;
    }
    let d = &*(l.0 as *const NMCUSTOMDRAW);
    if d.dwDrawStage != CDDS_PREPAINT {
        return None;
    }
    let bar = header.hwndFrom;
    let dc = d.hdc;
    let area = bounds(bar);
    FillRect(dc, &area, GetSysColorBrush(COLOR_WINDOW));
    let cy = area.bottom / 2;
    let rad = px(10);
    let left = px(12);
    let right = area.right - left;
    let lo = SendMessageW(bar, TBM_GETRANGEMIN, WPARAM(0), LPARAM(0)).0 as i32;
    let hi = SendMessageW(bar, TBM_GETRANGEMAX, WPARAM(0), LPARAM(0)).0 as i32;
    let pos = SendMessageW(bar, WM_USER, WPARAM(0), LPARAM(0)).0 as i32;
    let cx = (left + (right - left) * (pos - lo) / (hi - lo).max(1)).clamp(left, right);
    let thickness = px(14);
    let y = cy - thickness / 2;
    pill(
        dc,
        rect(left - rad, y, right - left + 2 * rad, thickness),
        thickness,
        0xe9e6e2,
    );
    let enabled = windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(bar).as_bool();
    if enabled {
        pill(
            dc,
            rect(left - rad, y, cx - left + rad + thickness / 2, thickness),
            thickness,
            0xa56a45,
        );
        for i in lo..=hi.min(lo + 32) {
            let x = left + (right - left) * (i - lo) / (hi - lo).max(1);
            pill(
                dc,
                rect(x - px(2), cy - px(2), px(4), px(4)),
                px(4),
                if i <= pos { 0xdbeadf } else { 0xbfb8b2 },
            );
        }
        pill(
            dc,
            rect(cx - rad, cy - rad, rad * 2, rad * 2),
            2 * rad,
            0xbba58f,
        );
        pill(
            dc,
            rect(
                cx - rad + px(2),
                cy - rad + px(2),
                2 * (rad - px(2)),
                2 * (rad - px(2)),
            ),
            2 * rad,
            0xffffff,
        );
    }
    Some(LRESULT(CDRF_SKIPDEFAULT as isize))
}

fn nearest_level(x: i32, width: i32, inset: i32, lo: i32, hi: i32) -> i32 {
    let span = (width - 2 * inset).max(1);
    let distance = (x - inset).clamp(0, span);
    lo + (distance * (hi - lo).max(0) + span / 2) / span
}
#[test]
fn slider_accepts_off_center_clicks() {
    for (x, level) in [
        (-10, 1),
        (44, 1),
        (65, 2),
        (134, 2),
        (155, 3),
        (224, 3),
        (246, 4),
        (320, 4),
    ] {
        assert_eq!(nearest_level(x, 291, 18, 1, 4), level);
    }
    assert_eq!(nearest_level(165, 194, 12, 1, 6), 6);
    assert_eq!(nearest_level(80, 194, 12, 1, 1), 1);
}
unsafe fn preview_level(bar: HWND, x: i32) {
    use windows::Win32::UI::Controls::*;
    let lo = SendMessageW(bar, TBM_GETRANGEMIN, WPARAM(0), LPARAM(0)).0 as i32;
    let hi = SendMessageW(bar, TBM_GETRANGEMAX, WPARAM(0), LPARAM(0)).0 as i32;
    let level = nearest_level(x, bounds(bar).right, px(12), lo, hi);
    if SendMessageW(bar, WM_USER, WPARAM(0), LPARAM(0)).0 == level as isize {
        return;
    }
    SendMessageW(bar, TBM_SETPOS, WPARAM(1), LPARAM(level as isize));
    if let Ok(label) = GetParent(bar).and_then(|card| GetDlgItem(card, 26)) {
        let _ = SetWindowTextW(label, &HSTRING::from(format!("{level}/{hi}")));
    }
}
pub unsafe extern "system" fn track_input(
    bar: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let x = l.0 as i16 as i32;
    match m {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if !WORKING.load(Ordering::SeqCst) && IsWindowEnabled(bar).as_bool() {
                let _ = SetFocus(bar);
                SetCapture(bar);
                preview_level(bar, x);
            }
        }
        WM_MOUSEMOVE if GetCapture() == bar => preview_level(bar, x),
        WM_LBUTTONUP if GetCapture() == bar => {
            preview_level(bar, x);
            let _ = ReleaseCapture();
            if let Ok(card) = GetParent(bar) {
                SendMessageW(card, WM_HSCROLL, WPARAM(8), LPARAM(bar.0 as isize));
            }
        }
        _ => return DefSubclassProc(bar, m, w, l),
    }
    LRESULT(0)
}

// Empty Rust slices may carry a dangling 0x2 pointer. USER32 can still
// read the first character with DT_END_ELLIPSIS even when count is zero.
pub(crate) unsafe fn draw_text(
    dc: HDC,
    text: &mut [u16],
    area: &mut RECT,
    flags: DRAW_TEXT_FORMAT,
) -> i32 {
    if text.is_empty() {
        return 0;
    }
    DrawTextW(dc, text, area, flags)
}

#[test]
fn empty_caption_never_reaches_user32() {
    let mut rect = RECT {
        right: 120,
        bottom: 24,
        ..Default::default()
    };
    let mut empty = Vec::<u16>::new();
    assert_eq!(
        unsafe {
            draw_text(
                HDC::default(),
                &mut empty,
                &mut rect,
                DT_SINGLELINE | DT_END_ELLIPSIS | DT_VCENTER,
            )
        },
        0
    );
}
