use super::*;
use codex_anywhere::probe::attachments::{self, Attachment};
use windows::core::GUID;
use windows::Win32::{Graphics::GdiPlus as gp, System::DataExchange::*};
static FILES: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn files() -> Vec<String> {
    FILES.lock().unwrap().clone()
}
pub unsafe fn update(h: HWND, new: Vec<String>) {
    if files() == new {
        return;
    }
    let label = format!("附件 ({})   ·   {}", new.len(), new.join("   ·   "));
    *FILES.lock().unwrap() = new;
    if let Ok(button) = GetDlgItem(h, 31) {
        let _ = SetWindowTextW(button, &HSTRING::from(label));
    }
    ui::layout(h);
}
pub unsafe fn pick_files(h: HWND) {
    start(h, Attachment::Pick);
}
unsafe fn start(h: HWND, action: Attachment) {
    if let Attachment::Open(i) = &action {
        if let Some(path) = files().get(*i).and_then(|name| resolve(name)) {
            open_image(h, &path);
            return;
        }
    }
    let Some(target) = TARGET.lock().unwrap().clone() else {
        status(h, "请先打开 Codex 对话");
        return;
    };
    if PAUSED.load(Ordering::SeqCst) || menu::pending() || WORKING.swap(true, Ordering::SeqCst) {
        status(h, "请等待同步完成后再添加图片");
        return;
    }
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    if let Attachment::Paste(path) = &action {
        if let Some(name) = std::path::Path::new(path).file_name() {
            PATHS
                .lock()
                .unwrap()
                .insert(name.to_string_lossy().into_owned(), path.clone());
        }
    }
    let current = files();
    let handle = h.0 as usize;
    let restore = matches!(action, Attachment::Paste(_)) && GetForegroundWindow() == h;
    let note = match action {
        Attachment::Pick => "请在 Codex 窗口选择文件或文件夹",
        Attachment::Paste(_) => "图片已添加",
        Attachment::Open(_) => "已请求预览附件",
        Attachment::Remove(_) => "已请求移除附件",
    };
    status(h, "正在同步附件…");
    std::thread::spawn(move || {
        let message = attachments::run(target.clone(), action, current)
            .err()
            .unwrap_or(note);
        if restore && target.foreground() && message == note {
            let _ = SetForegroundWindow(HWND(handle as _));
        }
        *RESULT.lock().unwrap() = Some((String::new(), false, message.into()));
        let _ = PostMessageW(HWND(handle as _), DONE, WPARAM(0), LPARAM(0));
    });
}
pub unsafe fn preview(h: HWND) {
    match files().len() {
        0 => (),
        1 => start(h, Attachment::Open(0)),
        _ => menu(h),
    }
}
pub unsafe fn menu(h: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let list = files();
    for (i, name) in list.iter().enumerate() {
        for (offset, verb) in ["预览", "移除"].iter().enumerate() {
            let label = format!("{verb}   {}", name.replace('&', "&&"));
            let _ = AppendMenuW(menu, MF_STRING, i * 2 + 1 + offset, &HSTRING::from(label));
        }
    }
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let chosen =
        TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, h, None).0 as usize;
    let _ = DestroyMenu(menu);
    if chosen > 0 && list == files() {
        let i = (chosen - 1) / 2;
        start(
            h,
            if chosen % 2 == 1 {
                Attachment::Open(i)
            } else {
                Attachment::Remove(i)
            },
        );
    }
}
unsafe fn capture(ed: HWND) -> Option<String> {
    OpenClipboard(ed).ok()?;
    let mut image = std::ptr::null_mut();
    let bitmap = GetClipboardData(2);
    if let Ok(handle) = bitmap {
        gp::GdipCreateBitmapFromHBITMAP(HBITMAP(handle.0), None, &mut image);
    }
    let _ = CloseClipboard();
    if image.is_null() {
        return None;
    }
    save_png(image)
}
unsafe fn save_png(image: *mut gp::GpBitmap) -> Option<String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("codex-anywhere-{stamp}.png"));
    let filename = HSTRING::from(path.as_os_str());
    let png = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
    let saved = gp::GdipSaveImageToFile(image.cast(), &filename, &png, std::ptr::null());
    gp::GdipDisposeImage(image.cast());
    (saved == gp::Ok).then(|| path.to_string_lossy().into_owned())
}
pub unsafe fn paste(ed: HWND) -> bool {
    const CF_HDROP: u32 = 15;
    const CF_BITMAP: u32 = 2;
    if IsClipboardFormatAvailable(CF_HDROP).is_ok() {
        let Ok(h) = GetParent(ed) else { return false };
        if OpenClipboard(ed).is_err() {
            return true;
        }
        let path = GetClipboardData(CF_HDROP).ok().and_then(|data| {
            let drop = HDROP(data.0);
            if DragQueryFileW(drop, u32::MAX, None) != 1 {
                return None;
            }
            let mut buf = vec![0; DragQueryFileW(drop, 0, None) as usize + 1];
            let n = DragQueryFileW(drop, 0, Some(&mut buf));
            let path = String::from_utf16_lossy(&buf[..n as usize]);
            let ext = std::path::Path::new(&path)
                .extension()?
                .to_str()?
                .to_ascii_lowercase();
            matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
            )
            .then_some(path)
        });
        let _ = CloseClipboard();
        if let Some(path) = path {
            start(h, Attachment::Paste(path))
        } else {
            status(h, "请复制单张图片，或点击 + 选择文件")
        }
        return true;
    }
    if IsClipboardFormatAvailable(CF_BITMAP).is_err() {
        return false;
    }
    let Ok(h) = GetParent(ed) else { return false };
    if WORKING.load(Ordering::SeqCst)
        || PAUSED.load(Ordering::SeqCst)
        || menu::pending()
        || TARGET.lock().unwrap().is_none()
    {
        status(h, "请等待 Codex 连接并恢复同步后再粘贴");
        return true;
    }
    if let Some(path) = capture(ed) {
        start(h, Attachment::Paste(path))
    } else {
        status(h, "读取剪贴板图片失败，请用 + 选择图片")
    }
    true
}
#[test]
fn screenshot_png() {
    unsafe {
        let mut token = 0;
        let opts = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        assert_eq!(
            gp::GdiplusStartup(&mut token, &opts, std::ptr::null_mut()),
            gp::Ok
        );
        let dc = GetDC(None);
        let bitmap = CreateCompatibleBitmap(dc, 24, 24);
        ReleaseDC(None, dc);
        let mut image = std::ptr::null_mut();
        assert_eq!(
            gp::GdipCreateBitmapFromHBITMAP(bitmap, None, &mut image),
            gp::Ok
        );
        let path = save_png(image).unwrap();
        let _ = DeleteObject(bitmap);
        gp::GdiplusShutdown(token);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
}

use std::path::{Path, PathBuf};
static PATHS: Mutex<std::collections::BTreeMap<String, String>> =
    Mutex::new(std::collections::BTreeMap::new());
pub(crate) fn supported(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
    )
}
fn resolve(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.file_name()?.to_str()? != name || !supported(p) {
        return None;
    }
    let path = if let Some(s) = PATHS.lock().unwrap().get(name) {
        PathBuf::from(s)
    } else if name.starts_with("codex-anywhere-") || name.starts_with("codex-clipboard-") {
        std::env::temp_dir().join(name)
    } else {
        return None;
    };
    path.is_file().then_some(path)
}
pub(crate) fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("codex-anywhere/media"))
}
pub fn archive(names: &[String]) -> Vec<Option<String>> {
    let Some(dir) = folder() else {
        return vec![];
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return vec![];
    }
    names
        .iter()
        .map(|n| {
            let src = resolve(n)?;
            let id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos();
            let dest = format!("{id}.{}", src.extension()?.to_str()?);
            std::fs::copy(src, dir.join(&dest)).ok()?;
            Some(dest)
        })
        .collect()
}
pub unsafe fn draft(dc: HDC, r: RECT) -> i32 {
    let mut x = px(6);
    for path in files().iter().filter_map(|s| resolve(s)) {
        if x + px(110) > r.right {
            break;
        }
        if draw(dc, &path, x, px(4), px(68), px(54)) {
            x += px(74);
        }
    }
    x
}
unsafe fn draw(dc: HDC, path: &Path, x: i32, y: i32, w: i32, h: i32) -> bool {
    let mut ok = false;
    ui::graphics(dc, |g| {
        let mut im = std::ptr::null_mut();
        if gp::GdipLoadImageFromFile(&HSTRING::from(path.as_os_str()), &mut im) != gp::Ok {
            return;
        }
        let (mut iw, mut ih) = (0, 0);
        gp::GdipGetImageWidth(im, &mut iw);
        gp::GdipGetImageHeight(im, &mut ih);
        if iw > 0 && ih > 0 {
            let scale = (w as f64 / iw as f64).min(h as f64 / ih as f64).min(1.);
            let a = (iw as f64 * scale).round() as i32;
            let b = (ih as f64 * scale).round() as i32;
            gp::GdipSetInterpolationMode(g, gp::InterpolationModeHighQualityBicubic);
            ok = gp::GdipDrawImageRectI(g, im, x + (w - a) / 2, y + (h - b) / 2, a, b) == gp::Ok;
        }
        gp::GdipDisposeImage(im);
    });
    ok
}
pub fn append(
    turn: &Value,
    key: &str,
    rtf: &mut String,
    offset: &mut i32,
    marks: &mut Vec<preview::Mark>,
) -> usize {
    let Some(dir) = folder() else {
        return 0;
    };
    let mut count = 0;
    for name in turn[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let path = dir.join(name);
        if Path::new(name).file_name().and_then(|s| s.to_str()) != Some(name)
            || !supported(&path)
            || !path.is_file()
        {
            continue;
        }
        let right = key == "photos";
        if !right {
            rtf.push_str(r"\par ");
            *offset += 1;
        }
        // UIA screen crops can contain neighboring text. Measure and draw
        // the same clean source once the full-resolution cache arrives.
        let path = viewer::original_for(&path).unwrap_or(path);
        let size = thumbnail(&path, right);
        marks.push(preview::Mark::Photo(*offset, path, right, size));
        rtf.push_str(&format!(
            r"\pard\plain\fs21\sl-{}\slmult0 ",
            (size.1 + 14) * 15
        ));
        if right {
            rtf.push_str(r"\par ");
            *offset += 1;
        }
        count += 1;
    }
    count
}
fn fit(iw: u32, ih: u32, right: bool) -> (i32, i32) {
    let (w, h) = if right { (320., 154.) } else { (460., 220.) };
    let ratio = (w / iw.max(1) as f64)
        .min(h / ih.max(1) as f64)
        .min(96. / px(96) as f64);
    (
        ((iw as f64 * ratio).round() as i32).max(24),
        ((ih as f64 * ratio).round() as i32).max(24),
    )
}
fn thumbnail(path: &Path, right: bool) -> (i32, i32) {
    static SIZES: Mutex<std::collections::BTreeMap<PathBuf, (u32, u32)>> =
        Mutex::new(std::collections::BTreeMap::new());
    let mut sizes = SIZES.lock().unwrap();
    if let Some(&(w, h)) = sizes.get(path) {
        return fit(w, h, right);
    }
    let (mut w, mut h) = (0, 0);
    unsafe {
        let mut im = std::ptr::null_mut();
        if gp::GdipLoadImageFromFile(&HSTRING::from(path.as_os_str()), &mut im) == gp::Ok {
            gp::GdipGetImageWidth(im, &mut w);
            gp::GdipGetImageHeight(im, &mut h);
            gp::GdipDisposeImage(im);
        }
    }
    if w == 0 || h == 0 {
        return (220, 110);
    }
    sizes.insert(path.to_owned(), (w, h));
    fit(w, h, right)
}
pub(super) fn bounds(width: i32, y: i32, right: bool, size: (i32, i32)) -> RECT {
    let w = px(size.0 + 6).min(width - px(32)).max(1);
    let left = if right { width - w - px(16) } else { px(6) };
    RECT {
        left,
        top: y + px(4),
        right: left + w,
        bottom: y + px(size.1 + 10),
    }
}
pub unsafe fn paint(dc: HDC, width: i32, y: i32, path: &Path, right: bool, size: (i32, i32)) {
    let r = bounds(width, y, right, size);
    if r.bottom <= 0 {
        return;
    }
    ui::pill(dc, r, px(14), 0xe0e0e0);
    ui::pill(
        dc,
        RECT {
            left: r.left + 1,
            top: r.top + 1,
            right: r.right - 1,
            bottom: r.bottom - 1,
        },
        px(13),
        0xffffff,
    );
    if !draw(
        dc,
        path,
        r.left + px(4),
        r.top + px(4),
        r.right - r.left - px(8),
        r.bottom - r.top - px(8),
    ) {
        let mut label: Vec<_> = "点击查看原图".encode_utf16().collect();
        crate::ui::draw_text(
            dc,
            &mut label,
            &mut r.clone(),
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
    }
}
unsafe fn open_image(h: HWND, path: &Path) {
    if supported(path) && path.is_file() {
        if ShellExecuteW(
            h,
            w!("open"),
            &HSTRING::from(path.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        )
        .0 as usize
            <= 32
        {
            status(h, "无法打开图片");
        }
    }
}
thread_local! {static PRESSED:std::cell::RefCell<Option<PathBuf>>=const{std::cell::RefCell::new(None)};}
pub unsafe fn click(ed: HWND, m: u32, l: LPARAM) -> bool {
    let down = PRESSED.take();
    let mut area = RECT::default();
    let _ = GetClientRect(ed, &mut area);
    let x = l.0 as i16 as i32;
    let y = (l.0 >> 16) as i16 as i32;
    for mark in links::marks() {
        let (path, r) = match mark {
            preview::Mark::Photo(index, path, right, size) => (
                path,
                bounds(area.right, preview::point(ed, index).y, right, size),
            ),
            preview::Mark::Viewed(index, paths) => {
                let top = preview::point(ed, index).y;
                let Some(hit) = paths.into_iter().enumerate().find_map(|(i, path)| {
                    let r = tile(area.right, top, i);
                    ((r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
                        .then_some((path?, r))
                }) else {
                    continue;
                };
                hit
            }
            _ => continue,
        };
        if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
            if m == WM_LBUTTONDOWN {
                PRESSED.set(Some(path));
                return true;
            }
            if down.as_ref() == Some(&path) {
                viewer::open(GetParent(ed).unwrap_or(ed), &path);
                return true;
            }
            return false;
        }
    }
    false
}

// Limit the screen copy to the visible UIA image. Require the whole image
// rectangle to remain inside the same Codex client across two probes.
pub fn visible(u: &Value, group: &[&Value], identity: &Value) -> Option<Vec<String>> {
    static LAST: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    let key = serde_json::json!([u["pictureWindow"], u["title"], identity, group]);
    let mut last = LAST.lock().ok()?;
    if !last.contains(&key) {
        if last.len() >= 32 {
            last.remove(0);
        }
        last.push(key);
        return None;
    }
    drop(last);
    let h = HWND(u["pictureWindow"].as_u64()? as usize as _);
    let dir = folder()?;
    std::fs::create_dir_all(&dir).ok()?;
    unsafe {
        if h.0.is_null() || IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
            return None;
        }
        let mut area = RECT::default();
        GetClientRect(h, &mut area).ok()?;
        let mut rects = Vec::new();
        for p in group {
            let mut a = POINT {
                x: p[1].as_i64()? as i32,
                y: p[2].as_i64()? as i32,
            };
            let b = POINT {
                x: p[3].as_i64()? as i32,
                y: p[4].as_i64()? as i32,
            };
            let (w, hgt) = (b.x - a.x, b.y - a.y);
            if !(24..=4096).contains(&w) || !(24..=4096).contains(&hgt) {
                return None;
            }
            for x in (a.x..b.x).step_by(16).chain([b.x - 1]) {
                for y in (a.y..b.y).step_by(16).chain([b.y - 1]) {
                    if GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) != h {
                        return None;
                    }
                }
            }
            let screen = a;
            ScreenToClient(h, &mut a).ok().ok()?;
            if a.x < 0 || a.y < px(50) || a.x + w > area.right || a.y + hgt > area.bottom - px(110)
            {
                return None;
            }
            rects.push((screen, w, hgt));
        }
        let mut paths = vec![];
        for (a, w, height) in rects {
            let dc = GetDC(None);
            if dc.0.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, w, height);
            let old = SelectObject(mem, bitmap);
            let ok = BitBlt(mem, 0, 0, w, height, dc, a.x, a.y, SRCCOPY).is_ok();
            let c = GetPixel(mem, 0, 0);
            let varied = ok
                && (1..16)
                    .any(|i| (1..16).any(|j| GetPixel(mem, w * i / 16, height * j / 16) != c));
            SelectObject(mem, old);
            let _ = DeleteDC(mem);
            ReleaseDC(None, dc);
            let mut im = std::ptr::null_mut();
            if varied {
                gp::GdipCreateBitmapFromHBITMAP(bitmap, None, &mut im);
            }
            let _ = DeleteObject(bitmap);
            if im.is_null() {
                return None;
            }
            let temp = PathBuf::from(save_png(im)?);
            let name = temp.file_name()?.to_str()?.to_string();
            std::fs::rename(&temp, dir.join(&name)).ok()?;
            paths.push(name);
        }
        Some(paths)
    }
}

#[test]
fn proportional_previews() {
    let wide = fit(1100, 272, true);
    assert!(wide.0 <= 320 && wide.1 < 90);
    let tall = fit(946, 684, false);
    assert!(tall.1 <= 220 && tall.0 > tall.1);
    assert!(bounds(260, 0, true, wide).left >= 0);
}

const COLS: usize = 3;
pub fn viewed(group: &Value, rtf: &mut String, offset: &mut i32, links: &mut links::Links) {
    let Some(files) = group["files"].as_array() else {
        return;
    };
    for row in files.chunks(COLS) {
        let paths = row
            .iter()
            .map(|v| {
                let name = v.as_str()?;
                let path = folder()?.join(name);
                (path.file_name()?.to_str()? == name && supported(&path) && path.is_file())
                    .then_some(path)
            })
            .collect();
        rtf.push_str(r"\par\pard\plain\fs21\sl-1410\slmult0 ");
        *offset += 1;
        links.marks.push(preview::Mark::Viewed(*offset, paths));
    }
}
pub(super) fn tile(width: i32, top: i32, i: usize) -> RECT {
    let stride = ((width - px(36)) / COLS as i32).clamp(px(28), px(120));
    let left = px(28) + stride * i as i32;
    RECT {
        left,
        top: top + px(4),
        right: left + stride - px(8),
        bottom: top + px(86),
    }
}
pub unsafe fn paint_viewed(dc: HDC, width: i32, y: i32, paths: &[Option<PathBuf>]) {
    if y + px(86) < 0 {
        return;
    }
    for (i, path) in paths.iter().enumerate() {
        let r = tile(width, y, i);
        ui::pill(dc, r, px(12), 0xe5e5e5);
        ui::pill(
            dc,
            RECT {
                left: r.left + 1,
                top: r.top + 1,
                right: r.right - 1,
                bottom: r.bottom - 1,
            },
            px(11),
            0xffffff,
        );
        if !path.as_ref().is_some_and(|p| {
            draw(
                dc,
                p,
                r.left + 2,
                r.top + 2,
                r.right - r.left - 4,
                r.bottom - r.top - 4,
            )
        }) {
            preview::icon(
                dc,
                (r.left + r.right) / 2 - px(8),
                r.top + px(15),
                preview::Icon::Image,
                0x888888,
            );
            let mut label: Vec<_> = "待同步".encode_utf16().collect();
            let mut area = RECT {
                top: r.top + px(33),
                ..r
            };
            crate::ui::draw_text(
                dc,
                &mut label,
                &mut area,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            );
        }
    }
}
