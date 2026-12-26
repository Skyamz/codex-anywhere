use super::*;
#[derive(Default)]
pub(crate) struct Scan {
    mode: String,
    after_mode: bool,
    hint: String,
    chip: String,
    goal: String,
    clear: String,
    toggle: String,
    edit: String,
    previous: String,
}
fn permission(s: &str) -> bool {
    matches!(
        s,
        "更改权限" | "Change permissions" | "Change permissions mode"
    )
}
fn clear(s: &str) -> bool {
    matches!(
        s,
        "清除目标" | "清空目标" | "移除目标" | "Clear goal" | "Remove goal"
    )
}
fn toggle(s: &str) -> bool {
    matches!(
        s,
        "暂停目标"
            | "恢复目标"
            | "继续目标"
            | "启动目标"
            | "重新开始目标"
            | "Pause goal"
            | "Resume goal"
            | "Start goal"
    )
}
fn edit(s: &str) -> bool {
    matches!(s, "编辑目标" | "Edit goal")
}
fn summary(s: &str) -> bool {
    s.contains("目标") || s.to_ascii_lowercase().contains("goal")
}
impl Scan {
    pub(crate) fn observe(
        &mut self,
        ty: UIA_CONTROLTYPE_ID,
        class: &str,
        name: &str,
        after: bool,
    ) -> bool {
        if self.after_mode {
            self.after_mode = false;
            if ty == UIA_TextControlTypeId && !name.trim().is_empty() {
                self.mode = name.trim().to_owned();
                return true;
            }
        }
        if ty == UIA_EditControlTypeId && composer(class, name) {
            if name.contains("描述你的目标") || name.to_lowercase().contains("describe your goal")
            {
                self.hint = name.to_owned();
            }
            return false;
        }
        if ty != UIA_ButtonControlTypeId {
            return false;
        }
        if after {
            if permission(name) {
                self.after_mode = true;
                return true;
            }
            if matches!(
                name,
                "明确目标" | "Clear goal" | "Clear goal mode" | "退出目标模式" | "取消目标"
            ) || (clear(name) && !self.hint.is_empty())
            {
                self.chip = name.to_owned();
                return true;
            }
        } else {
            if clear(name) && summary(&self.previous) {
                self.goal = self.previous.clone();
                self.clear = name.to_owned();
                self.toggle.clear();
                self.edit.clear();
                return true;
            }
            if !self.goal.is_empty() {
                if toggle(name) {
                    self.toggle = name.to_owned();
                    return true;
                }
                if edit(name) {
                    self.edit = name.to_owned();
                    return true;
                }
            }
            self.previous = name.to_owned();
        }
        false
    }
    pub(crate) fn snapshot(self) -> Value {
        let goal = if self.edit.is_empty() && self.toggle.is_empty() {
            String::new()
        } else {
            self.goal
        };
        json!({"mode":self.mode,"hint":self.hint,"chip":self.chip,"goal":goal,"clear":self.clear,"toggle":self.toggle,"edit":self.edit})
    }
}
pub fn goal_draft(widget: &Value) -> bool {
    ["chip", "hint"]
        .iter()
        .any(|&k| widget[k].as_str().is_some_and(|s| !s.trim().is_empty()))
}
pub fn split_clock(label: &str) -> (&str, &str) {
    let Some((body, time)) = label.rsplit_once(' ') else {
        return (label, "");
    };
    if time.starts_with(|c: char| c.is_ascii_digit())
        && (time.contains(':') || time.ends_with(['s', 'm', 'h', '秒', '分', '时']))
        && time
            .chars()
            .all(|c| c.is_ascii_digit() || "smh:.秒分时".contains(c))
    {
        (body.trim_end_matches([' ', '·', '•']), time)
    } else {
        (label, "")
    }
}
#[derive(Clone)]
pub enum Action {
    List,
    Choose(String),
    Goal(&'static str),
}
const STALE: &str = "对话或控件已变化，请重新确认";
const FAILED: &str = "操作未确认，请检查 Codex";
type Rows = Vec<(String, bool)>;
pub fn run(owner: usize, t: &Target, before: &Value, action: Action) -> Checked<Rows> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| FAILED)?;
        let result = perform(owner, t, before, action);
        CoUninitialize();
        result
    }
}
struct Close(IUIAutomationExpandCollapsePattern, bool);
impl Drop for Close {
    fn drop(&mut self) {
        unsafe {
            if self.1
                && self.0.CurrentExpandCollapseState().ok() == Some(ExpandCollapseState_Expanded)
            {
                let _ = self.0.Collapse();
            }
        }
    }
}
fn same_goal(before: &Value, current: &Value, key: &str) -> bool {
    matches!(key, "toggle" | "edit" | "clear" | "chip")
        && before[key].as_str().is_some_and(|v| !v.is_empty())
        && before[key] == current[key]
        && split_clock(before["goal"].as_str().unwrap_or("")).0
            == split_clock(current["goal"].as_str().unwrap_or("")).0
}
unsafe fn perform(owner: usize, t: &Target, before: &Value, action: Action) -> Checked<Rows> {
    let u: IUIAutomation =
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(|_| FAILED)?;
    let h = handles(None)
        .map_err(|_| STALE)?
        .into_iter()
        .find(|h| format!("{:p}", h.0) == t.hwnd)
        .ok_or(STALE)?;
    if !desktop(&path(t.pid).map_err(|_| STALE)?) {
        return Err(STALE);
    }
    let d = verify(&u, h, t, false).map_err(|_| "当前会话已变化，请稍后重试")?;
    let root = u.ElementFromHandle(h).map_err(|_| FAILED)?;
    let all = models::nodes(&u, &root)?;
    let invoke = |btn: &IUIAutomationElement, name: &str| {
        guarded(owner, h, || {
            if btn.CurrentName().map_err(|_| STALE)?.to_string() != name
                || !btn.CurrentIsEnabled().map_err(|_| STALE)?.as_bool()
                || btn.CurrentIsOffscreen().map_err(|_| STALE)?.as_bool()
            {
                return Err(STALE);
            }
            btn.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .and_then(|p| p.Invoke())
                .map_err(|_| FAILED)
        })
    };
    if let Action::Goal(key) = action {
        if !same_goal(before, &d["widget"], key) {
            return Err("目标已变化，请重新确认");
        }
        let name = before[key].as_str().ok_or(STALE)?;
        let mut matches = all
            .iter()
            .filter(|(_, k, n, _)| *k == UIA_ButtonControlTypeId && n == name);
        let btn = &matches.next().ok_or("未找到对应的目标按钮")?.0;
        if matches.next().is_some() {
            return Err(STALE);
        }
        invoke(btn, name)?;
        return Ok(vec![]);
    }
    if before["mode"] != d["widget"]["mode"] {
        return Err(STALE);
    }
    let mut buttons = all
        .iter()
        .filter(|(_, k, n, _)| *k == UIA_ButtonControlTypeId && permission(n));
    let b = &buttons.next().ok_or(STALE)?.0;
    if buttons.next().is_some() {
        return Err(STALE);
    }
    let pattern = b
        .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        .map_err(|_| FAILED)?;
    let opened =
        pattern.CurrentExpandCollapseState().map_err(|_| FAILED)? != ExpandCollapseState_Expanded;
    if opened {
        guarded(owner, h, || pattern.Expand().map_err(|_| FAILED))?;
    }
    let mut close = Close(pattern, opened);
    for _ in 0..6 {
        thread::sleep(Duration::from_millis(80));
        let nodes = models::nodes(&u, &root)?;
        let mut menus = nodes
            .iter()
            .filter(|(_, k, n, _)| *k == UIA_MenuControlTypeId && permission(n));
        let Some((menu, _, _, _)) = menus.next() else {
            continue;
        };
        if menus.next().is_some() {
            return Err(STALE);
        }
        let inner = models::nodes(&u, menu)?;
        let items: Vec<_> = inner
            .iter()
            .filter(|(_, k, _, _)| *k == UIA_MenuItemControlTypeId)
            .collect();
        if items.is_empty() {
            continue;
        }
        match &action {
            Action::List => {
                return Ok(items
                    .iter()
                    .map(|(e, _, n, _)| {
                        (n.clone(), e.CurrentIsEnabled().is_ok_and(|v| v.as_bool()))
                    })
                    .collect())
            }
            Action::Choose(name) => {
                let mut found = items.iter().filter(|(_, _, n, _)| n == name);
                let btn = &found.next().ok_or(STALE)?.0;
                if found.next().is_some()
                    || verify(&u, h, t, false).map_err(|_| STALE)?["widget"]["mode"]
                        != before["mode"]
                {
                    return Err(STALE);
                }
                invoke(btn, name)?;
                close.1 = false;
                return Ok(vec![]);
            }
            _ => return Err(STALE),
        }
    }
    Err(FAILED)
}
#[test]
fn live_goal_and_permission() {
    let mut s = Scan::default();
    for text in [
        "进行中的目标 整理测试数据 21s",
        "清除目标",
        "暂停目标",
        "编辑目标",
    ] {
        s.observe(UIA_ButtonControlTypeId, "", text, false);
    }
    s.observe(UIA_ButtonControlTypeId, "", "更改权限", true);
    s.observe(UIA_TextControlTypeId, "", "帮我批准", true);
    let a = s.snapshot();
    assert_eq!(a["mode"], "帮我批准");
    assert_eq!(a["goal"], "进行中的目标 整理测试数据 21s");
    let mut b = a.clone();
    b["goal"] = json!("进行中的目标 整理测试数据 22s");
    assert!(same_goal(&a, &b, "toggle"));
    b["toggle"] = json!("继续目标");
    assert!(!same_goal(&a, &b, "toggle"));
    b["goal"] = json!("进行中的目标 新目标 22s");
    assert!(!same_goal(&a, &b, "clear"));
}
#[test]
fn draft_mode_is_not_an_active_goal() {
    let mut s = Scan::default();
    s.observe(
        UIA_EditControlTypeId,
        "ProseMirror",
        "描述你的目标，并设定可衡量的预期成果，以取得最佳效果",
        false,
    );
    s.observe(UIA_ButtonControlTypeId, "", "明确目标", true);
    let d = s.snapshot();
    assert_eq!(d["goal"], "");
    assert_eq!(d["chip"], "明确目标");
    assert!(d["hint"].as_str().unwrap().starts_with("描述"));
    assert_eq!(Scan::default().snapshot()["goal"], "");
}
