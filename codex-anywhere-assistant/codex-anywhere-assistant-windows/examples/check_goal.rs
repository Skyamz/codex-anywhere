use codex_anywhere::probe::{self, add_menu, composer_actions as ca};
fn main() {
    let v = probe::live();
    let t = probe::target(&v).unwrap();
    let w = &v["windows"][0]["uia"];
    let empty = |d: &serde_json::Value| {
        d["draft"]
            .as_str()
            .is_some_and(|x| probe::sync_text(x).is_empty())
            && d["files"].as_array().is_some_and(|x| x.is_empty())
            && !d["question_card"].is_object()
    };
    assert!(empty(w) && !ca::goal_draft(&w["widget"]) && t.foreground());
    let owner = unsafe {
        windows::Win32::UI::WindowsAndMessaging::FindWindowW(
            windows::core::w!("CodexAnywhere.Probe"),
            windows::core::w!("Codex Anywhere"),
        )
    }
    .unwrap_or_default()
    .0 as usize;
    let start = std::time::Instant::now();
    let r = if std::env::args().any(|a| a == "--legacy") {
        add_menu::shortcut(owner, &t, "goal").map(|_| ())
    } else {
        add_menu::activate_goal(owner, &t, &|| true).map(|_| ())
    };
    println!("result={r:?} elapsed={:?}", start.elapsed());
    let mut observed = false;
    for _ in 0..6 {
        std::thread::sleep(std::time::Duration::from_millis(140));
        let after = probe::live();
        assert_eq!(probe::target(&after).as_ref(), Some(&t));
        let d = &after["windows"][0]["uia"];
        let a = &d["widget"];
        println!(
            "chip={} hint={} active_goal_same={} elapsed={:?}",
            a["chip"],
            a["hint"].as_str().unwrap_or("").len(),
            ca::split_clock(a["goal"].as_str().unwrap_or("")).0
                == ca::split_clock(w["widget"]["goal"].as_str().unwrap_or("")).0,
            start.elapsed()
        );
        if ca::goal_draft(a)
            && empty(d)
            && a["chip"].as_str().is_some_and(|s| {
                matches!(
                    s,
                    "明确目标" | "取消目标" | "退出目标模式" | "Clear goal mode"
                )
            })
        {
            observed = true;
            ca::run(owner, &t, a, ca::Action::Goal("chip")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(380));
            let check = probe::live();
            let d = &check["windows"][0]["uia"];
            assert!(empty(d) && !ca::goal_draft(&d["widget"]));
            assert_eq!(
                ca::split_clock(d["widget"]["goal"].as_str().unwrap_or("")).0,
                ca::split_clock(w["widget"]["goal"].as_str().unwrap_or("")).0
            );
            println!("temporary goal input cleared; active goal unchanged");
            break;
        }
    }
    assert!(observed);
}
