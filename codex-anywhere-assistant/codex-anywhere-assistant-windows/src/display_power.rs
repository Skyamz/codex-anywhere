//! Observe display power for this session. Never request a power or lock change.
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::{
    Foundation::{HANDLE, HWND, LPARAM, WPARAM},
    System::{Power::*, SystemServices::GUID_SESSION_DISPLAY_STATUS},
    UI::WindowsAndMessaging::{DEVICE_NOTIFY_WINDOW_HANDLE, PBT_POWERSETTINGCHANGE},
};

static STATE: AtomicU8 = AtomicU8::new(255);
pub struct Subscription(HPOWERNOTIFY);
impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterPowerSettingNotification(self.0);
        }
    }
}
pub fn subscribe(h: HWND) -> Option<Subscription> {
    unsafe {
        RegisterPowerSettingNotification(
            HANDLE(h.0),
            &GUID_SESSION_DISPLAY_STATUS,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
        .ok()
        .map(Subscription)
    }
}

fn state(value: u32) -> Option<bool> {
    match value {
        0 => Some(true),
        1 | 2 => Some(false),
        _ => None,
    }
}
pub fn off() -> Option<bool> {
    state(STATE.load(Ordering::Acquire) as u32)
}
/// # Safety
/// lParam must be the Windows-provided WM_POWERBROADCAST data for wParam.
pub unsafe fn receive(w: WPARAM, l: LPARAM) {
    if w.0 != PBT_POWERSETTINGCHANGE as usize || l.0 == 0 {
        return;
    }
    let p = l.0 as *const POWERBROADCAST_SETTING;
    let id = std::ptr::addr_of!((*p).PowerSetting).read_unaligned();
    let length = std::ptr::addr_of!((*p).DataLength).read_unaligned();
    if id == GUID_SESSION_DISPLAY_STATUS && length == 4 {
        let value = std::ptr::addr_of!((*p).Data).cast::<u32>().read_unaligned();
        if state(value).is_some() {
            STATE.store(value as u8, Ordering::Release);
        }
    }
}

#[test]
fn off_is_distinct_from_dimmed_and_unreported() {
    assert_eq!(state(0), Some(true));
    assert_eq!(state(1), Some(false));
    assert_eq!(state(2), Some(false));
    assert_eq!(state(255), None);
}
