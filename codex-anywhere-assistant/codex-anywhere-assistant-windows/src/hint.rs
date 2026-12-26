use super::*;
use codex_anywhere::probe::changes::{activate, Action};
use std::sync::Arc;
use windows::Win32::UI::Controls::EM_CHARFROMPOS;
pub const TIMER: usize = 74;

struct Hover {
    start: i32,
    end: i32,
    target: Target,
    links: Value,
    index: usize,
    result: Arc<Mutex<Option<String>>>,
    popup: usize,
}
static ACTIVE: Mutex<Option<Hover>> = Mutex::new(None);
static ICON: Mutex<Option<(preview::Icon, usize)>> = Mutex::new(None);
pub unsafe fn hide(_h: HWND) {
    let popup = ICON.lock().unwrap().take();
    if let Some((_, win)) = popup {
        let _ = DestroyWindow(HWND(win as _));
    }
    let old = ACTIVE.lock().unwrap().take();
    if let Some(state) = old {
        if state.popup != 0 {
            let _ = DestroyWindow(HWND(state.popup as _));
        }
    }
}
pub unsafe fn begin(h: HWND, start: i32, end: i32, target: Target, links: Value, index: usize) {
    if PAUSED.load(Ordering::SeqCst) || WORKING.load(Ordering::SeqCst) {
        return;
    }
    if ACTIVE.lock().unwrap().as_ref().is_some_and(|s| {
        s.index == index
            && s.start == start
            && s.end == end
            && s.target == target
            && s.links == links
    }) {
        return;
    }
    hide(h);
    let result = Arc::new(Mutex::new(None));
    *ACTIVE.lock().unwrap() = Some(Hover {
        start,
        end,
        target: target.clone(),
        links: links.clone(),
        index,
        result: result.clone(),
        popup: 0,
    });

    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(180));
        if Arc::strong_count(&result) > 1 {
            if let Some(path) = links["links"][index][1].as_str().and_then(links::local_zip) {
                *result.lock().unwrap() = Some(format!("本地副本\r\n{}", path.display()));
                return;
            }
            if let Ok(path) = activate(target, Action::Hover(links, index)) {
                *result.lock().unwrap() = Some(path);
            }
        }
    });
}
pub unsafe fn tick(h: HWND) {
    let Ok(ed) = GetDlgItem(h, 10) else { return };
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    if WindowFromPoint(p) != ed || PAUSED.load(Ordering::SeqCst) {
        hide(h);
        return;
    }
    let mut local = p;
    let _ = ScreenToClient(ed, &mut local);
    if let Some(kind) = preview::icon_at(ed, local) {
        if ICON.lock().unwrap().is_some_and(|(old, _)| old == kind) {
            return;
        }
        hide(h);
        if let Ok(win) = show(h, p, kind.description(), Some(kind)) {
            *ICON.lock().unwrap() = Some((kind, win.0 as usize));
        }
        return;
    }
    if ICON.lock().unwrap().is_some() {
        hide(h);
    }
    let pos = SendMessageW(
        ed,
        EM_CHARFROMPOS,
        WPARAM(0),
        LPARAM(&local as *const _ as isize),
    )
    .0 as i32;
    let Some((start, end, links, index)) = links::at(pos) else {
        hide(h);
        return;
    };
    let Some(target) = TARGET.lock().unwrap().clone() else {
        hide(h);
        return;
    };
    begin(h, start, end, target, links, index);
    let mut lock = ACTIVE.lock().unwrap();
    let Some(state) = lock.as_mut() else { return };

    let text = state.result.lock().unwrap().take();
    if let Some(text) = text {
        let old = state.popup;
        drop(lock);
        if let Ok(win) = show(h, p, &text, None) {
            if old != 0 {
                let _ = DestroyWindow(HWND(old as _));
            }
            if let Some(state) = ACTIVE.lock().unwrap().as_mut() {
                state.popup = win.0 as usize;
            }
        }
    }
}
unsafe fn show(h: HWND, p: POINT, text: &str, symbol: Option<preview::Icon>) -> Result<HWND> {
    let width = px(if symbol.is_some() { 138 } else { 320 });
    let mut r = RECT {
        right: width - px(26),
        ..Default::default()
    };
    let dc = GetDC(h);
    let font = ui::font(13);
    let old = SelectObject(dc, font);
    let mut chars: Vec<u16> = text.encode_utf16().collect();
    crate::ui::draw_text(
        dc,
        &mut chars,
        &mut r,
        DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    ReleaseDC(h, dc);
    let _ = DeleteObject(font);
    let height = if symbol.is_some() {
        px(50)
    } else {
        r.bottom + px(18)
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info);
    let area = info.rcWork;
    let x = (p.x - width / 2).min(area.right - width).max(area.left);
    let y = if p.y - height - px(20) >= area.top {
        p.y - height - px(20)
    } else {
        p.y + px(24)
    };
    let win = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        w!("STATIC"),
        &HSTRING::from(text),
        WS_POPUP,
        x,
        y,
        width,
        height,
        h,
        None,
        None,
        None,
    )?;
    let _ = SetWindowSubclass(win, Some(paint), 1, symbol.map_or(0, |i| i as usize + 1));
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, px(24), px(24));
    SetWindowRgn(win, region, true);
    let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
    Ok(win)
}
unsafe extern "system" fn paint(
    win: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if m != WM_PAINT {
        return DefSubclassProc(win, m, w, l);
    }
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(win, &mut ps);
    let mut r = RECT::default();
    let _ = GetClientRect(win, &mut r);
    SetDCBrushColor(dc, COLORREF(0x201e1c));
    FillRect(dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
    let f = ui::font(13);
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0xffffff));
    let mut chars = vec![0; GetWindowTextLengthW(win) as usize + 1];
    let n = GetWindowTextW(win, &mut chars);
    use preview::Icon::*;
    if let Some(kind) = [History, Command, Image, Edit, Search, Think, Download, File]
        .into_iter()
        .find(|i| *i as usize + 1 == _data)
    {
        preview::draw_icon(dc, px(10), px(9), kind, 0xffffff, 2);
        r.left = px(52);
        crate::ui::draw_text(
            dc,
            &mut chars[..n as usize],
            &mut r,
            DT_SINGLELINE | DT_VCENTER,
        );
    } else {
        r.left += px(13);
        r.right -= px(13);
        r.top += px(9);
        crate::ui::draw_text(
            dc,
            &mut chars[..n as usize],
            &mut r,
            DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX,
        );
    }
    SelectObject(dc, old);
    let _ = DeleteObject(f);
    let _ = EndPaint(win, &ps);
    LRESULT(0)
}
