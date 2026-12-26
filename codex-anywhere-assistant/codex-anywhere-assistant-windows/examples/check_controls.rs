//! Native UI Automation integration fixture. All handles belong to our hidden window.
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};
static SUBMITTED: AtomicUsize = AtomicUsize::new(0);
static CONFIRMED: AtomicUsize = AtomicUsize::new(0);
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_COMMAND && w.0 >> 16 == 0 {
        match w.0 & 65535 {
            12 => {
                SUBMITTED.fetch_add(1, Ordering::SeqCst);
            }
            13 => {
                CONFIRMED.fetch_add(1, Ordering::SeqCst);
            }
            _ => {}
        }
    }
    DefWindowProcW(h, m, w, l)
}
unsafe fn exercise(h: HWND) -> Result<()> {
    let u: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    let child = |id| -> Result<IUIAutomationElement> { u.ElementFromHandle(GetDlgItem(h, id)?) };
    eprintln!("UIA ready");
    let editor = child(11)?.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?;
    for i in 1..=10 {
        eprintln!("text {i}");
        let text = format!("熄屏模拟第{i}条");
        editor.SetValue(&BSTR::from(text.as_str()))?;
        assert_eq!(editor.CurrentValue()?.to_string(), text);
        let send = child(12)?;
        assert!(send.CurrentIsEnabled()?.as_bool());
        send.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
            .Invoke()?;
        wait_count(&SUBMITTED, i);
    }
    for i in 1..=3 {
        eprintln!("file {i}");
        let value = format!("\"C:\\测试 图片\\{i}.png\" \"C:\\测试 图片\\b.jpg\"");
        let path = HSTRING::from(&value);
        let edit = GetDlgItem(h, 1148)?;
        assert_ne!(
            SendMessageW(edit, WM_SETTEXT, WPARAM(0), LPARAM(path.as_ptr() as isize)).0,
            0
        );
        let mut buf = [0u16; 512];
        let n = SendMessageW(
            edit,
            WM_GETTEXT,
            WPARAM(buf.len()),
            LPARAM(buf.as_mut_ptr() as isize),
        )
        .0 as usize;
        assert_eq!(String::from_utf16_lossy(&buf[..n]), value);
        child(13)?
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
            .Invoke()?;
        wait_count(&CONFIRMED, i);
    }
    for id in [14, 15, 14] {
        eprintln!("radio {id}");
        let item = child(id)?;
        item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
            .Invoke()?;
        let selection = item
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?;
        for _ in 0..40 {
            if selection.CurrentIsSelected()?.as_bool() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(selection.CurrentIsSelected()?.as_bool());
    }
    println!("native hidden controls: text x10, attachment fields x3, radio selections x3");
    Ok(())
}
fn wait_count(counter: &AtomicUsize, want: usize) {
    for _ in 0..40 {
        if counter.load(Ordering::SeqCst) == want {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(counter.load(Ordering::SeqCst), want);
}
fn main() -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let name = w!("CodexAnywhere.NativeControlFixture");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_win32());
        }
        let h = CreateWindowExW(
            Default::default(),
            name,
            name,
            WS_POPUP,
            0,
            0,
            400,
            320,
            None,
            None,
            instance,
            None,
        )?;
        for (id, kind, label, style) in [
            (11, w!("Edit"), w!(""), WS_GROUP),
            (12, w!("Button"), w!("发送"), WS_GROUP),
            (1148, w!("Edit"), w!(""), WS_GROUP),
            (13, w!("Button"), w!("打开"), WS_GROUP),
            (
                14,
                w!("Button"),
                w!("Model A"),
                WS_GROUP | WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
            ),
            (
                15,
                w!("Button"),
                w!("Model B"),
                WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
            ),
        ] {
            CreateWindowExW(
                Default::default(),
                kind,
                label,
                WS_VISIBLE | WS_CHILD | style,
                0,
                0,
                250,
                30,
                h,
                HMENU(id as *mut _),
                instance,
                None,
            )?;
        }
        let handle = h.0 as usize;
        let worker = thread::spawn(move || -> Result<()> {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let result = exercise(HWND(handle as *mut _));
            CoUninitialize();
            result
        });
        let mut msg = MSG::default();
        let start = Instant::now();
        while !worker.is_finished() {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            assert!(start.elapsed() < Duration::from_secs(25));
            thread::sleep(Duration::from_millis(2));
        }
        DestroyWindow(h)?;
        worker.join().unwrap()
    }
}
