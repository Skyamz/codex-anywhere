use super::*;
use std::cell::Cell;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;

pub(super) struct Pairing {
    pub(super) link: String,
    code: qrcode::QrCode,
    route: Route,
}
impl Pairing {
    pub(super) fn new(link: String, route: Route) -> std::result::Result<Self, &'static str> {
        let code = qrcode::QrCode::new(link.as_bytes()).map_err(|_| "配对码生成失败")?;
        Ok(Self { link, code, route })
    }
}

thread_local! { static WINDOW:Cell<HWND>=Cell::new(HWND::default()); }
const COPY: usize = 1;
const REVOKE: usize = 2;
const WIDTH: i32 = 374;
const HEIGHT: i32 = 492;
fn data() -> Option<Arc<Pairing>> {
    let s = current()?;
    if !s.live.load(Ordering::SeqCst) {
        return None;
    }
    let value = s.pair.lock().unwrap().clone();
    value
}
pub(super) fn close() {
    WINDOW.with(|cell| unsafe {
        let h = cell.get();
        if !h.0.is_null() {
            let _ = DestroyWindow(h);
        }
    });
}

pub(super) unsafe fn show(owner: HWND) -> Result<()> {
    let old = WINDOW.with(Cell::get);
    if !old.0.is_null() {
        let _ = ShowWindow(old, SW_RESTORE);
        let _ = SetForegroundWindow(old);
        return Ok(());
    }
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let class = w!("CodexAnywhere.Pair");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc_pair),
        hInstance: instance,
        lpszClassName: class,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hIcon: app_icon(px(32)),
        hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
        ..Default::default()
    });
    let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut work = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(
        MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
        &mut work,
    )
    .ok()?;
    let bounds = work.rcWork;
    let mut frame = RECT::default();
    AdjustWindowRect(&mut frame, style, false)?;
    let border = frame.bottom - frame.top;
    let height = px(HEIGHT)
        .min(bounds.bottom - bounds.top - border - 12)
        .max(1);
    let width = height * WIDTH / HEIGHT;
    let w = width + frame.right - frame.left;
    let h = height + border;
    let x = (bounds.left + bounds.right - w) / 2;
    let y = (bounds.top + bounds.bottom - h) / 2;
    let win = CreateWindowExW(
        Default::default(),
        class,
        w!("Codex Anywhere  ·  扫码配对"),
        style,
        x,
        y,
        w,
        h,
        owner,
        None,
        instance,
        None,
    )?;
    WINDOW.with(|c| c.set(win));
    let u = |n: i32| n * height / HEIGHT;
    for (id, name, left) in [(COPY, "复制配对链接", 22), (REVOKE, "停止共享", 194)] {
        if let Err(err) = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            &HSTRING::from(name),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            u(left),
            u(429),
            u(158),
            u(42),
            win,
            HMENU(id as _),
            instance,
            None,
        ) {
            close();
            return Err(err);
        }
    }
    if data().is_some_and(|p| p.route == Route::Tail) {
        SetTimer(win, 2, 1000, None);
    }
    let _ = ShowWindow(win, SW_SHOW);
    let _ = SetForegroundWindow(win);
    Ok(())
}

unsafe fn caption(dc: HDC, value: &str, area: RECT, size: i32, color: u32) {
    let font = ui::font(size);
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(color));
    let mut rect = area;
    ui::draw_text(
        dc,
        &mut value.encode_utf16().collect::<Vec<_>>(),
        &mut rect,
        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    let _ = DeleteObject(font);
}
unsafe fn draw_code(dc: HDC, code: &qrcode::QrCode, area: RECT) {
    let n = code.width() as i32;
    // Integer module pitch and four white modules of quiet zone on each side.
    let pitch = (area.right - area.left).min(area.bottom - area.top) / (n + 8);
    if pitch < 1 {
        return;
    }
    let x = (area.left + area.right - n * pitch) / 2;
    let y = (area.top + area.bottom - n * pitch) / 2;
    let brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
    for row in 0..n {
        for col in 0..n {
            if code[(col as usize, row as usize)] == qrcode::Color::Dark {
                let left = x + col * pitch;
                let top = y + row * pitch;
                FillRect(
                    dc,
                    &RECT {
                        left,
                        top,
                        right: left + pitch,
                        bottom: top + pitch,
                    },
                    brush,
                );
            }
        }
    }
}
unsafe fn paint(h: HWND, dc: HDC) {
    let mut r = RECT::default();
    if GetClientRect(h, &mut r).is_err() {
        return;
    }
    FillRect(dc, &r, HBRUSH(GetStockObject(WHITE_BRUSH).0));
    let Some(p) = data() else {
        return;
    };
    let u = |v: i32| v * r.bottom / HEIGHT;
    let area = |a, b| RECT {
        left: u(12),
        right: r.right - u(12),
        top: u(a),
        bottom: u(b),
    };
    let (title, kind) = match p.route {
        Route::Tail => ("安卓扫码 · 电脑粘贴配对链接", "Tailscale"),
        Route::Android => ("打开手机助手扫码", "Android · 局域网"),
        Route::Lan => ("用手机相机扫码", "浏览器 · 局域网"),
        _ => ("用手机相机扫码", "浏览器 · 公网"),
    };
    let session = current();
    let test = session.as_ref().is_some_and(|s| s.bound.is_none());
    let title = if test && p.route == Route::Tail { "跨网测试 · 仅模拟消息" } else { title };
    let subtitle = if p.route == Route::Tail {
        format!("{kind}  ·  {}", session.as_ref().map_or("已停止", |s| s.connection_label()))
    } else { format!("{kind}  ·  共享当前对话") };
    caption(dc, title, area(14, 49), 20, 0x222120);
    caption(
        dc,
        &subtitle,
        area(50, 75),
        13,
        0x706254,
    );
    draw_code(dc, &p.code, area(77, 355));
    let address = p.link.split_once("/#").map_or("", |(a, _)| a);
    caption(dc, address, area(355, 381), 14, 0x624f36);
    let note = if session.as_ref().is_some_and(|s| s.sidebar.load(Ordering::SeqCst)) {
        "已允许跨对话访问，请勿分享二维码"
    } else if test && p.route == Route::Tail {
        "安卓 1.4.0 扫码 · 关闭即结束 · 最长 15 分钟"
    } else { "扫码后可操作当前对话，请勿分享二维码" };
    caption(dc, note, area(384, 410), 13, 0x78716c);
}
unsafe extern "system" fn proc_pair(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            paint(h, dc);
            let _ = EndPaint(h, &ps);
        }
        WM_PRINTCLIENT => paint(h, HDC(w.0 as _)),
        WM_DRAWITEM => {
            let d = &*(l.0 as *const DRAWITEMSTRUCT);
            let copy = d.CtlID == COPY as u32;
            let pressed = d.itemState.0 & 1 != 0;
            let color = match (copy, pressed) {
                (true, false) => 0x242322,
                (true, true) => 0x484745,
                (false, false) => 0xf5f5f5,
                _ => 0xe8e8e8,
            };
            FillRect(d.hDC, &d.rcItem, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            ui::pill(d.hDC, d.rcItem, px(24), color);
            let mut buf = [0u16; 64];
            let n = GetWindowTextW(d.hwndItem, &mut buf);
            caption(
                d.hDC,
                &String::from_utf16_lossy(&buf[..n as usize]),
                d.rcItem,
                14,
                if copy { 0xffffff } else { 0x242322 },
            );
            return LRESULT(1);
        }
        WM_COMMAND if w.0 == COPY => {
            if let Some(p) = data() {
                let ok = copy_link(h, &p.link);
                if let Ok(button) = GetDlgItem(h, COPY as i32) {
                    let _ = SetWindowTextW(
                        button,
                        if ok {
                            w!("已复制")
                        } else {
                            w!("复制失败，重试")
                        },
                    );
                    let _ = InvalidateRect(button, None, true);
                    SetTimer(h, 1, 1800, None);
                }
            }
        }
        WM_TIMER if w.0 == 2 => {
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            r.bottom = r.bottom * 76 / HEIGHT;
            let _ = InvalidateRect(h, Some(&r), false);
        }
        WM_TIMER if w.0 == 1 => {
            let _ = KillTimer(h, 1);
            if let Ok(button) = GetDlgItem(h, COPY as i32) {
                let _ = SetWindowTextW(button, w!("复制配对链接"));
                let _ = InvalidateRect(button, None, true);
            }
        }
        WM_COMMAND if w.0 == REVOKE => {
            if let Some(s) = current() {
                stop();
                label(HWND(s.owner as _));
            }
        }
        WM_KEYDOWN if w.0 == 27 => close(),
        WM_NCDESTROY => {
            WINDOW.with(|c| c.set(HWND::default()));
            return DefWindowProcW(h, m, w, l);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

#[test]
#[ignore = "opens a native demo window; requires JDK 17 and the Android source tree"]
fn native_qr_roundtrip() {
    use std::io::Write;
    unsafe {
        ui::init();
        let owner = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("Mock host"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let mut routes = vec![Route::Android, Route::Lan];
        if std::env::var_os("ANYWHERE_CHECK_TAIL_QR").is_some() {
            routes.push(Route::Tail)
        }
        for route in routes {
            let s = Session::new(0, None);
            if matches!(route, Route::Android | Route::Tail) {
                android::enable(&s);
            }
            *SESSION.lock().unwrap() = Some(s.clone());
            let server = s.clone();
            let th = std::thread::spawn(move || serve(server, route).unwrap());
            let start = Instant::now();
            while data().is_none() {
                assert!(start.elapsed() < Duration::from_secs(6));
                std::thread::sleep(Duration::from_millis(60));
            }
            let pair_data = data().unwrap();
            let expected_ip = if route == Route::Tail {
                tail_ip().unwrap()
            } else if local_test(route) {
                std::net::Ipv4Addr::LOCALHOST
            } else {
                lan_ip().unwrap()
            };
            assert!(pair_data
                .link
                .starts_with(&format!("http://{expected_ip}:")));
            notice(owner);
            let win = WINDOW.with(Cell::get);
            assert!(IsWindowVisible(win).as_bool());
            pair(owner, &s);
            assert_eq!(WINDOW.with(Cell::get), win);
            let mut rect = RECT::default();
            GetClientRect(win, &mut rect).unwrap();
            let (w, h) = (rect.right, rect.bottom);
            let dc = GetDC(win);
            let mem = CreateCompatibleDC(dc);
            let bm = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(mem, bm);
            SendMessageW(win, WM_PRINTCLIENT, WPARAM(mem.0 as usize), LPARAM(0));
            let mut input = Vec::new();
            input.extend_from_slice(&w.to_be_bytes());
            input.extend_from_slice(&h.to_be_bytes());
            input.extend_from_slice(&(pair_data.link.len() as u32).to_be_bytes());
            input.extend_from_slice(pair_data.link.as_bytes());
            for y in 0..h {
                for x in 0..w {
                    input.push(GetPixel(mem, x, y).0 as u8);
                }
            }
            SelectObject(mem, old);
            let _ = DeleteObject(bm);
            let _ = DeleteDC(mem);
            ReleaseDC(win, dc);
            SendMessageW(win, WM_CLOSE, WPARAM(0), LPARAM(0));
            assert!(WINDOW.with(Cell::get).0.is_null() && active());
            pair(owner, &s);
            let reopened = WINDOW.with(Cell::get);
            assert!(IsWindowVisible(reopened).as_bool());
            assert!(Arc::ptr_eq(&data().unwrap(), &pair_data));
            SendMessageW(reopened, WM_COMMAND, WPARAM(REVOKE), LPARAM(0));
            assert!(!active() && WINDOW.with(Cell::get).0.is_null());
            th.join().unwrap();
            let mut child = crate::background::command("java")
                .args([
                    "-cp",
                    "../../codex-anywhere-client/codex-anywhere-client-android/app/libs/zxing-core-3.5.3.jar",
                    "../../codex-anywhere-client/codex-anywhere-client-android/tests/NativeQr.java",
                ])
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(&input).unwrap();
            assert!(child.wait().unwrap().success());
        }
        DestroyWindow(owner).unwrap();
    }
}

// Run explicitly in a separate test process. No desktop target or Codex worker.
#[test]
#[ignore = "interactive Tailscale phone check; expires after 15 minutes"]
fn phone_tail_check() {
    let s = Session::new(0, None);
    android::enable(&s);
    {
        let mut snap = s.snapshot.lock().unwrap();
        snap.body["title"] = json!("Tailscale 跨网测试");
        snap.body["widget"] = json!({"mode":"模拟会话"});
        snap.body["turns"] = json!([{"q":"如何验证跨网收发？","a":"已连接模拟会话。请发一条测试消息，等待模拟回复，也可以在回复时点击停止。此处不会操作真实 Codex。"}]);
    }
    *SESSION.lock().unwrap() = Some(s.clone());
    let server = s.clone();
    let worker = std::thread::spawn(move || {
        if let Err(e) = serve(server.clone(), Route::Tail) {
            server.end(e);
        }
    });
    let start = Instant::now();
    while s.live.load(Ordering::SeqCst) && s.pair.lock().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(25), "Tailscale startup timeout");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(active(), "{}", s.error.lock().unwrap());
    unsafe {
        ui::init();
        show(HWND::default()).unwrap();
        let h = WINDOW.with(Cell::get);
        let mut msg = MSG::default();
        let mut previous = None;
        let seconds = if std::env::var_os("ANYWHERE_SHORT_CHECK").is_some() { 2 } else { 900 };
        while active() && IsWindow(h).as_bool() && start.elapsed() < Duration::from_secs(seconds) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let status = s.connection_label();
            let snapshot = s.snapshot.lock().unwrap();
            let marker = (status, snapshot.demo_turn, snapshot.body["running"] == true);
            drop(snapshot);
            if previous != Some(marker) {
                println!("{} sends={} running={}", status, marker.1, marker.2);
                previous = Some(marker);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    stop();
    worker.join().unwrap();
    assert!(!s.live.load(Ordering::SeqCst));
    assert!(!active());
}

