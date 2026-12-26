use super::*;
use std::path::{Path, PathBuf};
use windows::Win32::{
    Graphics::GdiPlus as gp,
    UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
};
pub const FALLBACK: u32 = WM_APP + 134;
static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
pub unsafe fn fallback(h: HWND) {
    let p = QUEUE.lock().unwrap().pop();
    if let Some(path) = p {
        if let Some(original) = original_for(&path) {
            show(h, &original, false);
        } else {
            show(h, &path, true);
        }
    }
}
pub unsafe fn open(h: HWND, path: &Path) {
    if let Some(original) = original_for(path) {
        show(h, &original, false);
        return;
    }
    let source = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(history::inspected_source);
    let Some(source) = source else {
        show(h, path, false);
        return;
    };
    let target = TARGET.lock().unwrap().clone();
    if let Some(t) = target.filter(|_| !PAUSED.load(Ordering::SeqCst)) {
        let owner = h.0 as usize;
        let file = path.to_owned();
        std::thread::spawn(move || {
            use codex_anywhere::probe::changes::{activate, Action};
            if activate(t, Action::Inspect(source)).is_err() {
                QUEUE.lock().unwrap().push(file);
                let _ = PostMessageW(HWND(owner as _), FALLBACK, WPARAM(0), LPARAM(0));
            }
        });
    } else {
        show(h, path, true);
    }
}
pub(super) fn original_for(path: &Path) -> Option<PathBuf> {
    if path.to_string_lossy().ends_with(".original.png") && path.is_file() {
        return Some(path.to_owned());
    }
    let original = path.with_extension("original.png");
    original.is_file().then_some(original)
}
unsafe extern "system" fn default_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}
pub unsafe fn register(instance: HINSTANCE) -> Result<()> {
    let wc = WNDCLASSW {
        style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(default_proc),
        hIcon: app_icon(GetSystemMetrics(SM_CXICON)),
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: w!("CodexAnywhere.ImageViewer"),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(windows::core::Error::from_win32());
    }
    Ok(())
}
struct View {
    source: Option<String>,
    im: *mut gp::GpImage,
    w: u32,
    h: u32,
    zoom: f64,
    dx: f64,
    dy: f64,
    drag: Option<(i32, i32)>,
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            gp::GdipDisposeImage(self.im);
        }
    }
}
fn fit(w: u32, h: u32, r: RECT) -> f64 {
    ((r.right - 32).max(1) as f64 / w as f64)
        .min((r.bottom - 32).max(1) as f64 / h as f64)
        .min(1.0)
}
unsafe fn show(owner: HWND, path: &Path, cached: bool) {
    let mut im = std::ptr::null_mut();
    if gp::GdipLoadImageFromFile(&HSTRING::from(path.as_os_str()), &mut im) != gp::Ok {
        let _ = ShellExecuteW(
            owner,
            w!("open"),
            &HSTRING::from(path.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        return;
    }
    let mut view = Box::new(View {
        source: None,
        im,
        w: 0,
        h: 0,
        zoom: 1.,
        dx: 0.,
        dy: 0.,
        drag: None,
    });
    gp::GdipGetImageWidth(im, &mut view.w);
    gp::GdipGetImageHeight(im, &mut view.h);
    if view.w == 0 || view.h == 0 {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(
        MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
        &mut info,
    );
    let a = info.rcWork;
    let (w, h) = (a.right - a.left, a.bottom - a.top);
    let mut title = format!(
        "{}  ·  {} × {}    |    滚轮缩放    拖动平移    双击复位    Esc 关闭",
        if cached {
            "仅有缩略图，未获取原图"
        } else {
            "图片预览"
        },
        view.w,
        view.h
    );
    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
        let base = name
            .strip_suffix(".original.png")
            .map(|s| format!("{s}.png"))
            .unwrap_or_else(|| name.into());
        if let Some(source) = history::original_path(name).or_else(|| history::original_path(&base))
        {
            title.push_str("    |    ");
            title.push_str(&source);
            view.source = Some(source);
        }
    }
    let Ok(win) = CreateWindowExW(
        Default::default(),
        w!("CodexAnywhere.ImageViewer"),
        &HSTRING::from(title),
        WS_OVERLAPPEDWINDOW,
        a.left + w / 10,
        a.top + h / 20,
        w * 8 / 10,
        h * 9 / 10,
        owner,
        None,
        HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0),
        None,
    ) else {
        return;
    };
    let ptr = Box::into_raw(view);
    if !SetWindowSubclass(win, Some(proc), 1, ptr as usize).as_bool() {
        drop(Box::from_raw(ptr));
        let _ = DestroyWindow(win);
        return;
    }
    let _ = ShowWindow(win, SW_SHOW);
    let _ = SetForegroundWindow(win);
}
unsafe extern "system" fn proc(
    win: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let ptr = data as *mut View;
    if m == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(win, Some(proc), 1);
        drop(Box::from_raw(ptr));
        return DefSubclassProc(win, m, w, l);
    }
    if m == WM_SYSCOMMAND && (w.0 & 0xfff0) == SC_CLOSE as usize
        || m == WM_CLOSE
        || (m == WM_KEYDOWN && w.0 == 27)
    {
        let _ = DestroyWindow(win);
        return LRESULT(0);
    }
    let mut r = RECT::default();
    let _ = GetClientRect(win, &mut r);
    let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    match m {
        WM_RBUTTONUP => {
            if let Some(path) = (*ptr).source.clone() {
                let _ = MessageBoxW(
                    win,
                    &HSTRING::from(path),
                    w!("原始文件路径 · Ctrl+C 复制对话框内容"),
                    MB_OK,
                );
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            let v = &*ptr;
            let scale = fit(v.w, v.h, r) * v.zoom;
            let (iw, ih) = (v.w as f64 * scale, v.h as f64 * scale);
            SetDCBrushColor(dc, COLORREF(0x211f1e));
            FillRect(dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
            ui::graphics(dc, |g| {
                gp::GdipSetInterpolationMode(g, gp::InterpolationModeHighQualityBicubic);
                gp::GdipDrawImageRectI(
                    g,
                    v.im,
                    ((r.right as f64 - iw) / 2. + v.dx) as i32,
                    ((r.bottom as f64 - ih) / 2. + v.dy) as i32,
                    iw.round() as i32,
                    ih.round() as i32,
                );
            });
            let _ = EndPaint(win, &ps);
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x, y };
            let _ = ScreenToClient(win, &mut p);
            let v = &mut *ptr;
            let zoom = (v.zoom * 1.2f64.powf((w.0 >> 16) as i16 as f64 / 120.)).clamp(0.25, 12.);
            let k = zoom / v.zoom;
            v.zoom = zoom;
            v.dx = v.dx * k + (p.x - r.right / 2) as f64 * (1. - k);
            v.dy = v.dy * k + (p.y - r.bottom / 2) as f64 * (1. - k);
        }
        WM_LBUTTONDBLCLK => {
            let v = &mut *ptr;
            v.zoom = 1.;
            v.dx = 0.;
            v.dy = 0.;
        }
        WM_LBUTTONDOWN => {
            (*ptr).drag = Some((x, y));
            SetCapture(win);
        }
        WM_MOUSEMOVE if (*ptr).drag.is_some() => {
            let v = &mut *ptr;
            if let Some((a, b)) = v.drag.replace((x, y)) {
                v.dx += (x - a) as f64;
                v.dy += (y - b) as f64;
            }
        }
        WM_LBUTTONUP => {
            (*ptr).drag = None;
            let _ = ReleaseCapture();
        }
        WM_CAPTURECHANGED => {
            (*ptr).drag = None;
        }
        WM_SIZE => {}
        WM_SETCURSOR if l.0 as u16 == HTCLIENT as u16 => {
            if let Ok(c) = LoadCursorW(None, IDC_SIZEALL) {
                SetCursor(c);
            }
            return LRESULT(1);
        }
        _ => return DefSubclassProc(win, m, w, l),
    }
    let _ = InvalidateRect(win, None, false);
    LRESULT(0)
}
#[test]
fn fits_square_and_wide_images() {
    let r = RECT {
        right: 1200,
        bottom: 900,
        ..Default::default()
    };
    assert_eq!(fit(121, 121, r), 1.0);
    assert_eq!(fit(1020, 1020, r) * 1020., 868.);
    assert_eq!(fit(1168, 100, r), 1.);
}
