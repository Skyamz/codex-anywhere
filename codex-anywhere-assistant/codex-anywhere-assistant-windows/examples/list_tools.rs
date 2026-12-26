use codex_anywhere::probe::{add_menu, live, target};
fn main() {
    let v = live();
    if let Some(t) = target(&v) {
        let owner = unsafe {
            windows::Win32::UI::WindowsAndMessaging::FindWindowW(
                windows::core::w!("CodexAnywhere.Probe"),
                windows::core::w!("Codex Anywhere"),
            )
        }
        .unwrap_or_default();
        match add_menu::run(owner.0 as usize, &t, None) {
            Ok(list) => {
                for r in list {
                    println!("{} {} {}", r.group, r.name, r.enabled)
                }
            }
            Err(e) => println!("{e}"),
        }
    } else {
        println!("no target")
    }
}
