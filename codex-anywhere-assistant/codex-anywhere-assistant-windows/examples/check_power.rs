//! A hidden test window receives the real initial Windows notification.
//! The remaining events go only to this process. No display settings are changed.
use codex_anywhere::probe::display_power;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, SystemServices::GUID_SESSION_DISPLAY_STATUS},
        UI::WindowsAndMessaging::*,
    },
};
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_POWERBROADCAST {
        display_power::receive(w, l);
        return LRESULT(1);
    }
    DefWindowProcW(h, m, w, l)
}
fn main() -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let name = w!("CodexAnywhere.DisplaySelfTest");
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
            1,
            1,
            None,
            None,
            instance,
            None,
        )?;
        let sub = display_power::subscribe(h).expect("register power notifications");
        let mut msg = MSG::default();
        for _ in 0..80 {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if display_power::off().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        println!("Windows initial displayOff={:?}", display_power::off());
        #[repr(C)]
        struct Setting {
            guid: GUID,
            length: u32,
            state: u32,
        }
        for (id, size, value, expected) in [
            (GUID_SESSION_DISPLAY_STATUS, 4, 0, true),
            (GUID::zeroed(), 4, 1, true),
            (GUID_SESSION_DISPLAY_STATUS, 2, 1, true),
            (GUID_SESSION_DISPLAY_STATUS, 4, 1, false),
            (GUID_SESSION_DISPLAY_STATUS, 4, 2, false),
        ] {
            let e = Setting {
                guid: id,
                length: size,
                state: value,
            };
            SendMessageW(
                h,
                WM_POWERBROADCAST,
                WPARAM(PBT_POWERSETTINGCHANGE as usize),
                LPARAM(&e as *const _ as isize),
            );
            assert_eq!(display_power::off(), Some(expected));
        }
        drop(sub);
        DestroyWindow(h)?;
        println!("off, malformed, unrelated, on, dimmed checks passed");
    }
    Ok(())
}
