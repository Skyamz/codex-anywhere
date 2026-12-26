use super::*;
use std::sync::atomic::AtomicI32;
use windows::Win32::UI::{
    Controls::RichEdit::{EM_GETSCROLLPOS, EM_SETSCROLLPOS},
    Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
};

static FOLLOW: AtomicBool = AtomicBool::new(true);
static GRAB: AtomicI32 = AtomicI32::new(0);
const RAIL: i32 = 32;
const SETTLED: u32 = WM_APP + 82;

fn info(ed: HWND) -> SCROLLINFO {
    let mut s = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        ..Default::default()
    };
    unsafe {
        let _ = GetScrollInfo(ed, SB_VERT, &mut s);
    }
    s
}
fn limit(s: &SCROLLINFO) -> i32 {
    (s.nMax - s.nPage as i32 + 1).max(0)
}
fn thumb(s: &SCROLLINFO, height: i32) -> (i32, i32) {
    let max = limit(s);
    if max <= 1 || s.nPage == 0 || height <= 0 {
        return (0, 0);
    }
    let size = ((height as i64 * s.nPage as i64) / (s.nMax as i64 + 1)) as i32;
    let size = size.clamp(px(20), px(36)).min((height / 4).max(1));
    let top = (s.nPos.clamp(0, max) as i64 * (height - size) as i64 / max as i64) as i32;
    (top, size)
}
unsafe fn redraw(ed: HWND) {
    if let Ok(rail) = GetParent(ed).and_then(|h| GetDlgItem(h, RAIL)) {
        let _ = InvalidateRect(rail, None, false);
    }
}
pub unsafe fn save(ed: HWND) -> POINT {
    let mut p = POINT::default();
    SendMessageW(
        ed,
        EM_GETSCROLLPOS,
        WPARAM(0),
        LPARAM(&mut p as *mut _ as isize),
    );
    p
}
unsafe fn seek(ed: HWND, p: POINT) {
    SendMessageW(
        ed,
        EM_SETSCROLLPOS,
        WPARAM(0),
        LPARAM(&p as *const _ as isize),
    );
}
pub unsafe fn restore(ed: HWND, p: POINT, new_turn: bool) {
    if new_turn {
        FOLLOW.store(true, Ordering::Relaxed);
    }
    if FOLLOW.load(Ordering::Relaxed) {
        SendMessageW(ed, WM_VSCROLL, WPARAM(SB_BOTTOM.0 as usize), LPARAM(0));
    } else {
        seek(ed, p);
    }
    // RichEdit can finish wrapping after WM_SIZE or WM_SETREDRAW returns.
    let _ = PostMessageW(ed, SETTLED, WPARAM(0), LPARAM(0));
    redraw(ed);
}
pub unsafe fn layout(h: HWND, x: i32, y: i32, width: i32, height: i32) {
    let (Ok(ed), Ok(rail)) = (GetDlgItem(h, 10), GetDlgItem(h, RAIL)) else {
        return;
    };
    let pos = save(ed);
    let body = width - px(12);
    preview::set_width(body);
    // Keep RichEdit's scroll range and keyboard handling, clipping its native gutter.
    let _ = MoveWindow(
        ed,
        x,
        y,
        body + GetSystemMetrics(SM_CXVSCROLL),
        height,
        true,
    );
    let region = CreateRectRgn(0, 0, body, height);
    if SetWindowRgn(ed, region, true) == 0 {
        let _ = DeleteObject(region);
    }
    let _ = MoveWindow(rail, x + body, y, px(12), height, true);
    restore(ed, pos, false);
}
unsafe fn moved(ed: HWND) {
    let s = info(ed);
    FOLLOW.store(s.nPage == 0 || s.nPos >= limit(&s) - 2, Ordering::Relaxed);
    redraw(ed);
}
unsafe fn clickable(ed: HWND, p: POINT) -> bool {
    use preview::{point, Mark};
    use windows::Win32::UI::Controls::EM_CHARFROMPOS;
    let pos = SendMessageW(
        ed,
        EM_CHARFROMPOS,
        WPARAM(0),
        LPARAM(&p as *const _ as isize),
    )
    .0 as i32;
    if let Some((start, end, _, _)) = links::at(pos) {
        let a = point(ed, start);
        let b = point(ed, end);
        if p.y >= a.y
            && p.y < b.y + px(32)
            && (p.y >= a.y + px(24) || p.x >= a.x)
            && (p.y < b.y || p.x < b.x)
        {
            return true;
        }
    }
    let mut area = RECT::default();
    let _ = GetClientRect(ed, &mut area);
    let inside = |r: RECT| (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y);
    for mark in links::interactive_marks().into_iter().rev() {
        let i = match &mark {
            Mark::Command(i, ..) | Mark::Photo(i, ..) | Mark::Viewed(i, ..) | Mark::Card(i, ..) => {
                *i
            }
            _ => continue,
        };
        let y = point(ed, i).y;
        if y > p.y {
            continue;
        }
        return match mark {
            Mark::Command(_, end, ..) => p.y < point(ed, end).y + px(26),
            Mark::Photo(_, _, right, size) => inside(images::bounds(area.right, y, right, size)),
            Mark::Viewed(_, paths) => paths
                .iter()
                .enumerate()
                .any(|(i, path)| path.is_some() && inside(images::tile(area.right, y, i))),
            Mark::Card(_, data, true) => {
                card::actionable(area.right - px(16), p.x - px(4), p.y - y - px(4), &data)
            }
            _ => false,
        };
    }
    false
}
unsafe fn pointer(ed: HWND, p: POINT) {
    let id = if clickable(ed, p) {
        IDC_HAND
    } else {
        IDC_ARROW
    };
    if let Ok(cursor) = LoadCursorW(None, id) {
        SetCursor(cursor);
    }
}
pub unsafe extern "system" fn editor(
    ed: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if m == WM_SETCURSOR && l.0 as u16 == HTCLIENT as u16 {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() && ScreenToClient(ed, &mut p).as_bool() {
            pointer(ed, p);
            return LRESULT(1);
        }
    }
    if matches!(m, WM_LBUTTONDOWN | WM_LBUTTONUP)
        && (commands::click(ed, m, l) || images::click(ed, m, l) || card::click(ed, m, l))
    {
        return LRESULT(0);
    }
    if matches!(m, WM_PAINT | WM_PRINTCLIENT) && preview::paint(ed, m, w) {
        return LRESULT(0);
    }
    if m == SETTLED {
        if FOLLOW.load(Ordering::Relaxed) {
            DefSubclassProc(ed, WM_VSCROLL, WPARAM(SB_BOTTOM.0 as usize), LPARAM(0));
        }
        redraw(ed);
        return LRESULT(0);
    }
    let result = DefSubclassProc(ed, m, w, l);
    if m == WM_MOUSEMOVE && GetCapture() == ed {
        pointer(
            ed,
            POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            },
        );
    }
    if m == WM_VSCROLL && w.0 == SB_BOTTOM.0 as usize {
        FOLLOW.store(true, Ordering::Relaxed);
        redraw(ed);
    } else if matches!(m, WM_MOUSEWHEEL | WM_VSCROLL | WM_KEYDOWN | WM_LBUTTONUP) {
        moved(ed);
    }
    result
}
pub unsafe extern "system" fn rail_proc(
    rail: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let Ok(ed) = GetParent(rail).and_then(|h| GetDlgItem(h, 10)) else {
        return DefSubclassProc(rail, m, w, l);
    };
    if m == WM_MOUSEWHEEL {
        return SendMessageW(ed, m, w, l);
    }
    if m == WM_LBUTTONUP && GetCapture() == rail {
        let _ = ReleaseCapture();
        return LRESULT(0);
    }
    let drag = m == WM_MOUSEMOVE && GetCapture() == rail;
    if m != WM_PAINT && m != WM_LBUTTONDOWN && !drag {
        return DefSubclassProc(rail, m, w, l);
    }
    let mut r = RECT::default();
    let _ = GetClientRect(rail, &mut r);
    let s = info(ed);
    let (top, size) = thumb(&s, r.bottom);
    if m == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(rail, &mut ps);
        FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
        if size > 0 {
            let width = px(5);
            let left = (r.right - width) / 2;
            ui::pill(
                dc,
                RECT {
                    left,
                    top,
                    right: left + width,
                    bottom: top + size,
                },
                width,
                if GetCapture() == rail {
                    0x989898
                } else {
                    0xd0d0d0
                },
            );
        }
        let _ = EndPaint(rail, &ps);
    } else if size > 0 && r.bottom > size {
        let y = (l.0 >> 16) as i16 as i32;
        if !drag {
            SetCapture(rail);
            let grab = if (top..top + size).contains(&y) {
                y - top
            } else {
                size / 2
            };
            GRAB.store(grab, Ordering::Relaxed);
        }
        let span = r.bottom - size;
        let target = (y - GRAB.load(Ordering::Relaxed)).clamp(0, span);
        seek(
            ed,
            POINT {
                x: 0,
                y: (target as i64 * limit(&s) as i64 / span as i64) as i32,
            },
        );
        moved(ed);
    }
    LRESULT(0)
}
#[test]
fn follow_stream_and_preserve_reading_position() {
    unsafe {
        windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll")).unwrap();
        let ed = CreateWindowExW(
            Default::default(),
            w!("RICHEDIT50W"),
            w!(""),
            WS_POPUP
                | WS_VSCROLL
                | WINDOW_STYLE(
                    ES_MULTILINE as u32
                        | ES_AUTOVSCROLL as u32
                        | windows::Win32::UI::Controls::RichEdit::ES_DISABLENOSCROLL,
                ),
            0,
            0,
            360,
            180,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = SetWindowSubclass(ed, Some(editor), 1, 0);
        let append = |count, new_turn| {
            let p = save(ed);
            let text = "line\r\n".repeat(count);
            display(ed, &text);
            restore(ed, p, new_turn);
        };
        append(40, true);
        let initial = save(ed).y;
        assert!(initial > 0);
        append(60, false);
        assert!(save(ed).y > initial);
        SendMessageW(ed, WM_VSCROLL, WPARAM(SB_PAGEUP.0 as usize), LPARAM(0));
        let reading = save(ed).y;
        append(80, false);
        assert_eq!(save(ed).y, reading);
        SendMessageW(ed, WM_VSCROLL, WPARAM(SB_BOTTOM.0 as usize), LPARAM(0));
        append(100, false);
        assert!(save(ed).y > reading);
        let _ = DestroyWindow(ed);
    }
}

pub fn hold() {
    FOLLOW.store(false, Ordering::Relaxed);
}
