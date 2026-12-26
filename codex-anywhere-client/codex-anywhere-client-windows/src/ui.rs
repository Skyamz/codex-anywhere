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
    let Ok(_) = GetDlgItem(h, 16) else { return };
    let r = bounds(h);
    let (x, width, y) = column(r);
    place(h, 150, rect(r.right - px(214), px(6), px(76), px(30)));
    place(h, 151, rect(x + px(16), y + px(18), width - px(32), px(32)));
    for i in 0..3 {
        place(
            h,
            20 + i,
            rect(r.right - px(126 - i * 42), px(3), px(42), px(36)),
        );
    }
    let top = px(50);
    let available = (y - top - px(34)).max(1);
    let extra = 0;
    scroll::layout(h, x, top, width, available);
    place(
        h,
        12,
        rect(x + px(4), y - px(29) - extra, width - px(8), px(24)),
    );
    place(h, 14, rect(x + px(16), y + px(13), width - px(32), px(47)));
    let by = y + px(67);
    place(h, 16, rect(x + width - px(44), by - px(1), px(34), px(34)));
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
    let mut title: Vec<u16> = "Codex Anywhere · 客户端".encode_utf16().collect();
    {
        crate::ui::draw_text(
            dc,
            &mut title,
            &mut rect(px(47), 0, (w + 2 * x - px(268)).max(px(32)), px(42)),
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
pub unsafe fn draw(l: LPARAM) {
    let d = &*(l.0 as *const DRAWITEMSTRUCT);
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
    if d.CtlID == 150 {
        let active = client::online();
        pill(dc, r, px(30), if active { 0xe4f6e9 } else { 0xf4f4f4 });
        if active {
            SetTextColor(dc, COLORREF(0x426e18));
        }
        flags |= DT_CENTER;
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
        let mut hint: Vec<u16> = "和 Codex 一起工作".encode_utf16().collect();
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
