use super::*;
const FAILED: &str = "未能读取 Codex 添加菜单，请重试";
const STALE: &str = "菜单或对话已变化，请重新打开添加菜单";
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub group: String,
    pub name: String,
    pub heading: bool,
    pub enabled: bool,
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
fn locate(rows: &[Row], wanted: &Row) -> Checked<usize> {
    if wanted.heading || !wanted.enabled {
        return Err(STALE);
    }
    let mut found = rows.iter().enumerate().filter(|(_, r)| *r == wanted);
    let (index, _) = found.next().ok_or(STALE)?;
    if found.next().is_some() {
        return Err("同名菜单项无法区分，请在 Codex 中选择");
    }
    Ok(index)
}
fn shortcut_index(rows: &[Row], id: &str) -> Checked<usize> {
    let names = match id {
        "goal" => ["目标", "Goal"],
        "plan" => ["计划", "Plan"],
        "draw" => ["绘图", "Draw"],
        _ => return Err(STALE),
    };
    let mut found = rows.iter().filter(|r| {
        !r.heading
            && matches!(r.group.as_str(), "添加" | "Add" | "")
            && r.name
                .split_whitespace()
                .next()
                .is_some_and(|title| names.contains(&title))
    });
    let row = found.next().ok_or("当前 Codex 没有此工具")?;
    if found.next().is_some() || !row.enabled {
        return Err("当前工具不可用，请检查 Codex");
    }
    locate(rows, row)
}
pub fn run(owner: usize, t: &Target, wanted: Option<Row>) -> Checked<Vec<Row>> {
    run_inner(owner, t, wanted, None, &|| true)
}
pub fn shortcut(owner: usize, t: &Target, id: &str) -> Checked<Vec<Row>> {
    run_inner(owner, t, None, Some(id), &|| true)
}
#[derive(Clone, Copy, PartialEq)]
enum MenuPass {
    Normal,
    ExistingOnly,
    #[cfg(test)]
    SimulateLostClick,
}
// UIA Invoke only acknowledges event delivery. If the menu stayed open,
// resolve the current items again, but never reopen a dismissed menu.
fn confirm_goal(
    mut read: impl FnMut() -> Checked<Value>,
    mut pause: impl FnMut(),
    recover: impl FnOnce() -> Checked<()>,
) -> Checked<Value> {
    let mut previous = false;
    let mut recover = Some(recover);
    for tick in 0..16 {
        pause();
        let widget = read()?;
        let ready = composer_actions::goal_draft(&widget);
        if previous && ready {
            return Ok(widget);
        }
        if tick >= 4 && !ready && !previous {
            if let Some(retry) = recover.take() {
                retry()?;
            }
        }
        previous = ready;
    }
    Err("Codex 尚未确认目标模式，未发送内容，请核对电脑输入框")
}
pub fn activate_goal(owner: usize, t: &Target, active: &dyn Fn() -> bool) -> Checked<Value> {
    activate_goal_inner(owner, t, active, MenuPass::Normal)
}
fn activate_goal_inner(
    owner: usize,
    t: &Target,
    active: &dyn Fn() -> bool,
    pass: MenuPass,
) -> Checked<Value> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| FAILED)?;
        let result = (|| {
            perform(owner, t, None, Some("goal"), active, pass)?;
            let u: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| FAILED)?;
            let h = handles(None)
                .map_err(|_| STALE)?
                .into_iter()
                .find(|h| format!("{:p}", h.0) == t.hwnd)
                .ok_or(STALE)?;
            confirm_goal(
                || {
                    if !active() {
                        return Err(STALE);
                    }
                    let d = verify(&u, h, t, false)?;
                    if d["question_card"].is_object() {
                        return Err(STALE);
                    }
                    Ok(d["widget"].clone())
                },
                || thread::sleep(Duration::from_millis(85)),
                || {
                    perform(owner, t, None, Some("goal"), active, MenuPass::ExistingOnly)
                        .map(|_| ())
                },
            )
        })();
        CoUninitialize();
        result
    }
}
fn run_inner(
    owner: usize,
    t: &Target,
    wanted: Option<Row>,
    shortcut: Option<&str>,
    active: &dyn Fn() -> bool,
) -> Checked<Vec<Row>> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| FAILED)?;
        let result = perform(owner, t, wanted, shortcut, active, MenuPass::Normal);
        CoUninitialize();
        result
    }
}
// Only cache button properties. Transient text nodes in the conversation
// can disappear while a menu is being opened.
pub(super) unsafe fn menu_buttons(
    u: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Result<Vec<(IUIAutomationElement, UIA_CONTROLTYPE_ID, String, String)>> {
    let condition = u.CreatePropertyCondition(
        UIA_ControlTypePropertyId,
        &windows::core::VARIANT::from(UIA_ButtonControlTypeId.0),
    )?;
    let cache = u.CreateCacheRequest()?;
    cache.AddProperty(UIA_NamePropertyId)?;
    cache.AddProperty(UIA_ClassNamePropertyId)?;
    let all = root.FindAllBuildCache(TreeScope_Descendants, &condition, &cache)?;
    let mut out = Vec::new();
    for i in 0..all.Length()? {
        let e = all.GetElement(i)?;
        let name = e.CachedName()?.to_string();
        if !matches!(name.as_str(), "添加文件等内容" | "Add files and more")
            && !name.starts_with("文件和文件夹")
            && !name.starts_with("Files and folders")
        {
            continue;
        }
        let class = e.CachedClassName()?.to_string();
        if !e.CurrentIsOffscreen()?.as_bool() {
            out.push((e, UIA_ButtonControlTypeId, name, class));
        }
    }
    Ok(out)
}
unsafe fn perform(
    owner: usize,
    t: &Target,
    wanted: Option<Row>,
    shortcut: Option<&str>,
    active: &dyn Fn() -> bool,
    pass: MenuPass,
) -> Checked<Vec<Row>> {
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
    let before = verify(&u, h, t, false).map_err(|_| STALE)?;
    if !active() {
        return Err(STALE);
    }
    if shortcut == Some("goal") {
        if before["question_card"].is_object() {
            return Err(STALE);
        }
        if composer_actions::goal_draft(&before["widget"]) {
            return Ok(vec![]);
        }
    }
    let root = u.ElementFromHandle(h).map_err(|_| FAILED)?;
    let nodes = menu_buttons(&u, &root).map_err(|_| FAILED)?;
    let mut buttons = nodes.iter().filter(|(_, ty, n, _)| {
        *ty == UIA_ButtonControlTypeId
            && matches!(n.as_str(), "添加文件等内容" | "Add files and more")
    });
    let btn = &buttons.next().ok_or(FAILED)?.0;
    if buttons.next().is_some() {
        return Err(FAILED);
    }
    let expand = btn
        .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        .map_err(|_| FAILED)?;
    let visible = nodes.iter().any(|(_, _, n, c)| {
        c.contains("menu-item")
            && (n.starts_with("文件和文件夹") || n.starts_with("Files and folders"))
    });
    if pass == MenuPass::ExistingOnly && !visible {
        return Ok(vec![]);
    }
    let opened = !visible
        && expand.CurrentExpandCollapseState().map_err(|_| FAILED)? != ExpandCollapseState_Expanded;
    if opened {
        guarded(owner, h, || expand.Expand().map_err(|_| FAILED))?;
    }
    let mut close = Close(expand, opened);
    let attempts = if shortcut == Some("goal") { 16 } else { 6 };
    let mut settled = None;
    for attempt in 0..attempts {
        if !active() {
            return Err(STALE);
        }
        thread::sleep(Duration::from_millis(75));
        let all = menu_buttons(&u, &root).map_err(|_| FAILED)?;
        let mut anchors = all.iter().filter(|(_, ty, n, c)| {
            *ty == UIA_ButtonControlTypeId
                && (n.starts_with("文件和文件夹") || n.starts_with("Files and folders"))
                && c.contains("menu-item")
        });
        let Some((first, _, _, _)) = anchors.next() else {
            if pass == MenuPass::ExistingOnly {
                return Ok(vec![]);
            }
            continue;
        };
        if anchors.next().is_some() {
            return Err(FAILED);
        }
        let container = u
            .ControlViewWalker()
            .and_then(|w| w.GetParentElement(first))
            .map_err(|_| FAILED)?;
        let (rows, controls) = read(&u, &container).map_err(|_| FAILED)?;
        if rows.len() < 2 {
            continue;
        }
        if wanted.is_some() || shortcut.is_some() {
            let i = match (wanted.as_ref(), shortcut) {
                (Some(row), None) => locate(&rows, row)?,
                (None, Some(id)) => match shortcut_index(&rows, id) {
                    Err(_) if id == "goal" && attempt + 1 < attempts => continue,
                    result => result?,
                },
                _ => return Err(STALE),
            };
            let want = &rows[i];
            let item = &controls[i];
            if shortcut == Some("goal") {
                if settled.as_ref() != Some(want)
                    || !matches!(item.CurrentIsOffscreen(),Ok(v) if !v.as_bool())
                {
                    settled = Some(want.clone());
                    continue;
                }
                #[cfg(test)]
                if pass == MenuPass::SimulateLostClick {
                    close.1 = false;
                    return Ok(rows);
                }
            }
            let current = verify(&u, h, t, false).map_err(|_| STALE)?;
            if !active() {
                return Err(STALE);
            }
            if shortcut == Some("goal") {
                if current["question_card"].is_object() {
                    return Err(STALE);
                }
                if composer_actions::goal_draft(&current["widget"]) {
                    return Ok(vec![]);
                }
            }
            guarded(owner, h, || {
                if item.CurrentName().map_err(|_| STALE)?.to_string() != want.name
                    || !item.CurrentIsEnabled().map_err(|_| STALE)?.as_bool()
                    || item.CurrentControlType().map_err(|_| STALE)? != UIA_ButtonControlTypeId
                {
                    return Err(STALE);
                }
                item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .and_then(|p| p.Invoke())
                    .map_err(|_| "未能执行添加操作，请检查 Codex")
            })?;
            close.1 = false;
        }
        return Ok(rows);
    }
    Err(FAILED)
}
unsafe fn read(
    u: &IUIAutomation,
    container: &IUIAutomationElement,
) -> Result<(Vec<Row>, Vec<IUIAutomationElement>)> {
    let cache = u.CreateCacheRequest()?;
    for prop in [
        UIA_NamePropertyId,
        UIA_ControlTypePropertyId,
        UIA_IsEnabledPropertyId,
        UIA_ClassNamePropertyId,
    ] {
        cache.AddProperty(prop)?;
    }
    let all =
        container.FindAllBuildCache(TreeScope_Descendants, &u.CreateTrueCondition()?, &cache)?;
    let mut rows = Vec::new();
    let mut controls = Vec::new();
    let mut group = String::new();
    let mut disabled = false;
    for i in 0..all.Length()? {
        let e = all.GetElement(i)?;
        let ty = e.CachedControlType()?;
        if ty == UIA_GroupControlTypeId {
            disabled = !e.CachedIsEnabled()?.as_bool();
            continue;
        }
        let name = e.CachedName()?.to_string();
        if name.trim().is_empty() {
            continue;
        }
        let heading = ty == UIA_TextControlTypeId && !disabled;
        if heading {
            group = name.clone();
        } else if ty == UIA_ButtonControlTypeId {
            if !e.CachedClassName()?.to_string().contains("menu-item") {
                continue;
            }
        } else if ty != UIA_TextControlTypeId {
            continue;
        }
        let enabled = !heading && !disabled && e.CachedIsEnabled()?.as_bool();
        rows.push(Row {
            group: group.clone(),
            name,
            heading,
            enabled,
        });
        controls.push(e);
        disabled = false;
    }
    Ok((rows, controls))
}
#[test]
fn matches_enabled_unique_item_in_group() {
    let item = Row {
        group: "插件".into(),
        name: "PDF".into(),
        heading: false,
        enabled: true,
    };
    let mut changed = item.clone();
    changed.group = "对话".into();
    assert_eq!(locate(&[changed.clone(), item.clone()], &item), Ok(1));
    assert!(locate(&[item.clone(), item.clone()], &item).is_err());
    changed.enabled = false;
    assert!(locate(&[changed.clone()], &changed).is_err());
    changed.enabled = true;
    changed.heading = true;
    assert!(locate(&[changed.clone()], &changed).is_err());
}

#[test]
fn shortcuts_only_use_unique_enabled_add_items() {
    let row = |name: &str, group: &str, enabled| Row {
        name: name.into(),
        group: group.into(),
        enabled,
        heading: false,
    };
    let rows = [
        row("目标 新描述", "添加", true),
        row("计划 使用技能", "添加", true),
        row("Draw sketch", "Add", true),
        row("计划", "插件", true),
    ];
    for (i, id) in ["goal", "plan", "draw"].iter().enumerate() {
        assert_eq!(shortcut_index(&rows, id), Ok(i));
    }
    assert!(shortcut_index(&[row("目标", "添加", false)], "goal").is_err());
    assert!(shortcut_index(&[rows[0].clone(), rows[0].clone()], "goal").is_err());
    assert!(shortcut_index(&rows, "other").is_err());
}

#[test]
fn confirm_only_stable_goal_input() {
    let mut states = [
        json!({"goal":"进行中的目标"}),
        json!({"hint":"描述你的目标"}),
        json!({}),
        json!({"chip":"明确目标"}),
        json!({"chip":"明确目标"}),
    ]
    .into_iter();
    assert_eq!(
        confirm_goal(
            || Ok(states.next().unwrap()),
            || {},
            || panic!("already active")
        )
        .unwrap()["chip"],
        "明确目标"
    );
    assert!(states.next().is_none());
    assert!(confirm_goal(|| Ok(json!({"goal":"进行中的目标"})), || {}, || Ok(())).is_err());
    assert_eq!(
        confirm_goal(|| Err(STALE), || {}, || panic!("changed")),
        Err(STALE)
    );
}

#[test]
fn lost_menu_click_recovers_once() {
    let calls = std::cell::Cell::new(0);
    let result = confirm_goal(
        || {
            Ok(if calls.get() == 0 {
                json!({})
            } else {
                json!({"chip":"明确目标"})
            })
        },
        || {},
        || {
            calls.set(calls.get() + 1);
            Ok(())
        },
    );
    assert!(result.is_ok());
    assert_eq!(calls.get(), 1);
}
#[test]
#[ignore = "requires foreground Codex with empty composer; toggles unsent goal input only"]
fn live_goal_menu_recovery() {
    let v = super::live();
    let t = target(&v).unwrap();
    let before = &v["windows"][0]["uia"];
    let empty = |d: &Value| {
        d["draft"].as_str().is_some_and(|x| sync_text(x).is_empty())
            && d["files"].as_array().is_some_and(Vec::is_empty)
            && !d["question_card"].is_object()
    };
    assert!(t.foreground() && empty(before) && !composer_actions::goal_draft(&before["widget"]));
    let w = activate_goal_inner(0, &t, &|| true, MenuPass::SimulateLostClick).unwrap();
    assert!(matches!(
        w["chip"].as_str(),
        Some("明确目标" | "取消目标" | "退出目标模式" | "Clear goal mode")
    ));
    let during = super::live();
    assert_eq!(target(&during).as_ref(), Some(&t));
    assert!(empty(&during["windows"][0]["uia"]));
    composer_actions::run(0, &t, &w, composer_actions::Action::Goal("chip")).unwrap();
    thread::sleep(Duration::from_millis(450));
    let v2 = super::live();
    let after = &v2["windows"][0]["uia"];
    assert!(empty(after) && !composer_actions::goal_draft(&after["widget"]));
    let title = |d: &Value| {
        composer_actions::split_clock(d["widget"]["goal"].as_str().unwrap_or(""))
            .0
            .to_owned()
    };
    assert_eq!(title(before), title(after));
}
