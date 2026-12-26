use super::*;
#[derive(Clone, Debug)]
pub enum Action {
    Panel,
    Level(i32),
    Select(String),
    Fast(bool),
}
#[derive(Default, Debug)]
pub struct Options {
    pub rows: Vec<(String, bool, bool)>,
    pub fast: Option<bool>,
    pub note: String,
    pub level: Option<(i32, i32)>,
    pub panel: bool,
}
const MISSING: &str = "未找到模型菜单，请打开 Codex 对话";
const FAILED: &str = "客户端菜单已变化，请重试";
fn slider_position(min: f64, max: f64, value: f64, step: f64) -> Option<(i32, i32)> {
    let offset = value - min;
    let span = max - min;
    if step != 1.0
        || !(1.0..=31.0).contains(&span)
        || span.fract() != 0.0
        || !(0.0..=span).contains(&offset)
        || offset.fract() != 0.0
    {
        return None;
    }
    Some((offset as i32 + 1, span as i32 + 1))
}
#[test]
fn discrete_effort_ranges_only() {
    assert_eq!(slider_position(0., 3., 1., 1.), Some((2, 4)));
    assert_eq!(slider_position(1., 4., 4., 1.), Some((4, 4)));
    assert_eq!(slider_position(0., 100., 25., 1.), None);
    assert_eq!(slider_position(0., 3., 1.5, 0.5), None);
    assert_eq!(slider_position(0., 3., f64::NAN, 1.), None);
}
pub fn run(t: Target, a: Action) -> Checked<Options> {
    run_while(t, a, &|| true)
}
pub fn run_while(t: Target, a: Action, active: &dyn Fn() -> bool) -> Checked<Options> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| FAILED)?;
        let began = std::time::Instant::now();
        let mut r = perform(&t, a.clone(), active);
        if active()
            && matches!(a, Action::Panel)
            && r.is_err()
            && began.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(Duration::from_millis(250));
            r = perform(&t, a, active);
        }
        CoUninitialize();
        r
    }
}
struct Close(IUIAutomationExpandCollapsePattern, bool);
impl Drop for Close {
    fn drop(&mut self) {
        unsafe {
            if self.1 {
                for _ in 0..2 {
                    if self.0.CurrentExpandCollapseState().ok()
                        != Some(ExpandCollapseState_Expanded)
                    {
                        break;
                    }
                    if self.0.Collapse().is_err() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(245));
                }
            }
        }
    }
}
pub(super) unsafe fn nodes(
    u: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Checked<Vec<(IUIAutomationElement, UIA_CONTROLTYPE_ID, String, String)>> {
    let c = u.CreateCacheRequest().map_err(|_| FAILED)?;
    for id in [
        UIA_ControlTypePropertyId,
        UIA_ClassNamePropertyId,
        UIA_NamePropertyId,
        UIA_IsOffscreenPropertyId,
    ] {
        c.AddProperty(id).map_err(|_| FAILED)?;
    }
    let all = root
        .FindAllBuildCache(
            TreeScope_Subtree,
            &u.CreateTrueCondition().map_err(|_| FAILED)?,
            &c,
        )
        .map_err(|_| FAILED)?;
    let mut out = vec![];
    for i in 0..all.Length().map_err(|_| FAILED)? {
        let Ok(e) = all.GetElement(i) else { continue };
        let Ok(k) = e.CachedControlType() else {
            continue;
        };
        if ![
            UIA_EditControlTypeId,
            UIA_ButtonControlTypeId,
            UIA_MenuControlTypeId,
            UIA_MenuItemControlTypeId,
            UIA_RadioButtonControlTypeId,
            UIA_SliderControlTypeId,
            UIA_CheckBoxControlTypeId,
            UIA_TextControlTypeId,
        ]
        .contains(&k)
        {
            continue;
        }
        let name = e.CachedName().unwrap_or_default().to_string();
        if k != UIA_TextControlTypeId
            && k != UIA_RadioButtonControlTypeId
            && e.CachedIsOffscreen()
                .or_else(|_| e.CurrentIsOffscreen())
                .map_or(true, |v| v.as_bool())
        {
            continue;
        }
        let class = e.CachedClassName().unwrap_or_default().to_string();
        out.push((e, k, name, class))
    }
    Ok(out)
}
unsafe fn perform(t: &Target, a: Action, active: &dyn Fn() -> bool) -> Checked<Options> {
    if !active() {
        return Err("共享已停止或请求已过期，未继续修改模型");
    }
    let u: IUIAutomation =
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(|_| MISSING)?;
    let h = handles(None)
        .map_err(|_| MISSING)?
        .into_iter()
        .find(|h| format!("{:p}", h.0) == t.hwnd)
        .ok_or(CHANGED)?;
    verify(&u, h, t, false)?;
    let root = u.ElementFromHandle(h).map_err(|_| MISSING)?;
    let items = nodes(&u, &root)?;
    let mut controls = items
        .iter()
        .skip_while(|(_, k, n, c)| *k != UIA_EditControlTypeId || !composer(c, n))
        .filter(|(_, k, n, c)| *k == UIA_ButtonControlTypeId && is_model(c, n));
    let (button, _, label, _) = controls.next().ok_or(MISSING)?;
    if controls.next().is_some() {
        return Err(MISSING);
    }

    let ex = button
        .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        .map_err(|_| MISSING)?;
    if ex.CurrentExpandCollapseState().map_err(|_| FAILED)? != ExpandCollapseState_Expanded {
        if !active() {
            return Err("共享已停止或请求已过期，未继续修改模型");
        }
        ex.Expand().map_err(|_| MISSING)?;
    }
    let guard = Close(ex, true);
    let find_menu = || -> Checked<IUIAutomationElement> {
        nodes(&u, &root)?
            .into_iter()
            .find(|(_, k, n, _)| *k == UIA_MenuControlTypeId && n == label)
            .map(|row| row.0)
            .ok_or(FAILED)
    };
    let locked = background_input();
    let mut menu = None;
    for _ in 0..if locked { 30 } else { 10 } {
        if let Ok(m) = find_menu() {
            menu = Some(m);
            break;
        }
        thread::sleep(Duration::from_millis(60));
    }
    let menu = menu.ok_or(MISSING)?;
    let mut menu = menu;
    let read_options = |m: &mut IUIAutomationElement| -> Checked<
        Vec<(IUIAutomationElement, UIA_CONTROLTYPE_ID, String, String)>,
    > {
        let start = std::time::Instant::now();
        loop {
            if let Ok(fresh) = find_menu() {
                *m = fresh;
            }
            if let Ok(options) = nodes(&u, m) {
                if options.iter().any(|(_, kind, name, cls)| {
                    *kind == UIA_RadioButtonControlTypeId
                        || (*kind == UIA_MenuItemControlTypeId
                            && (cls.contains("ViewToggle")
                                || matches!(name.as_str(), "选择模型" | "Select model")))
                        || (matches!(a, Action::Fast(_)) && *kind == UIA_CheckBoxControlTypeId)
                        || (matches!(a, Action::Level(_))
                            && (cls.contains("SliderKeyboardControl")
                                || *kind == UIA_SliderControlTypeId))
                }) {
                    return Ok(options);
                }
            }
            if start.elapsed() > Duration::from_millis(if locked { 2300 } else { 850 }) {
                return Err("模型菜单已打开，但选项尚未加载");
            }
            thread::sleep(Duration::from_millis(85));
        }
    };
    let mut options = read_options(&mut menu)?;
    if options
        .iter()
        .any(|(_, k, _, _)| *k == UIA_RadioButtonControlTypeId)
        && !matches!(a, Action::Select(_))
        && !(locked && matches!(a, Action::Panel))
    {
        thread::sleep(Duration::from_millis(240));
        guard.0.Collapse().map_err(|_| FAILED)?;
        thread::sleep(Duration::from_millis(350));
        if guard.0.CurrentExpandCollapseState().ok() == Some(ExpandCollapseState_Collapsed) {
            if !active() {
                return Err("共享已停止或请求已过期，未继续修改模型");
            }
            guard.0.Expand().map_err(|_| FAILED)?;
            thread::sleep(Duration::from_millis(50));
        }
        options = read_options(&mut menu)?;
    }
    let mut state = Options::default();
    if let Some((e, _, _, _)) = options.iter().find(|(_, k, n, c)| {
        *k == UIA_CheckBoxControlTypeId && (n == "快速" || c.contains("FastModeToggle"))
    }) {
        let toggle = e
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .map_err(|_| FAILED)?;
        let on = toggle.CurrentToggleState().map_err(|_| FAILED)? == ToggleState_On;
        state.fast = Some(on);
        if let Action::Fast(want) = a {
            if on != want {
                if !active() {
                    return Err("共享已停止或请求已过期，未继续修改模型");
                }
                toggle.Toggle().map_err(|_| FAILED)?;
                let mut confirmed = false;
                for _ in 0..if locked { 24 } else { 10 } {
                    thread::sleep(Duration::from_millis(85));
                    if toggle.CurrentToggleState().is_ok_and(|x| {
                        x == if want {
                            ToggleState_On
                        } else {
                            ToggleState_Off
                        }
                    }) {
                        confirmed = true;
                        break;
                    }
                    if verify(&u, h, t, false).is_ok_and(|v| v["fast"] == want) {
                        confirmed = true;
                        break;
                    }
                }
                if !confirmed {
                    return Err("快速模式变更未确认，请核对当前状态");
                }
            }
            state.fast = Some(want);
            state.note = "快速模式已更新".into();
            return Ok(state);
        }
    } else if matches!(a, Action::Fast(_)) {
        return Err(FAILED);
    }
    if matches!(a, Action::Panel | Action::Level(_)) {
        let read_level = || -> Checked<(i32, i32)> {
            let controls = nodes(&u, &menu)?;
            let mut sliders = controls
                .iter()
                .filter(|(_, k, _, _)| *k == UIA_SliderControlTypeId);
            if let Some((e, _, name, cls)) = sliders.next() {
                if sliders.next().is_none()
                    && (matches!(
                        name.as_str(),
                        "强度" | "推理强度" | "Reasoning effort" | "Effort"
                    ) || cls.contains("SliderKeyboardControl"))
                {
                    if let Ok(range) = e.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(
                        UIA_RangeValuePatternId,
                    ) {
                        if let (Ok(min), Ok(max), Ok(value), Ok(step)) = (
                            range.CurrentMinimum(),
                            range.CurrentMaximum(),
                            range.CurrentValue(),
                            range.CurrentSmallChange(),
                        ) {
                            if let Some(position) = slider_position(min, max, value, step) {
                                return Ok(position);
                            }
                        }
                    }
                }
            }
            for (_, kind, name, _) in controls {
                if kind != UIA_TextControlTypeId {
                    continue;
                }
                if !(name.contains("项") || name.contains(" of ")) {
                    continue;
                }
                let nums: Vec<i32> = name
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if let [.., p, n] = nums.as_slice() {
                    if *p >= 1 && p <= n && *n <= 32 {
                        return Ok((*p, *n));
                    }
                }
            }
            Err("客户端尚未提供强度档位")
        };
        let slider = options.iter().find(|(_, k, n, c)| {
            (*k == UIA_MenuItemControlTypeId || *k == UIA_SliderControlTypeId)
                && (matches!(
                    n.as_str(),
                    "强度" | "推理强度" | "Reasoning effort" | "Effort"
                ) || c.contains("SliderKeyboardControl"))
        });
        if let Some((e, _, _, _)) = slider {
            if let Action::Level(goal) = a {
                if background_input() {
                    let (pos, count) = read_level()?;
                    if !(1..=count).contains(&goal) {
                        return Err(FAILED);
                    }
                    if pos != goal {
                        let unavailable = "锁屏时 Codex 未提供可调的强度控件，请解锁后再试";
                        let range = match e.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(
                            UIA_RangeValuePatternId,
                        ) {
                            Ok(r) => r,
                            Err(_) => {
                                let mut sliders = options
                                    .iter()
                                    .filter(|(_, k, _, _)| *k == UIA_SliderControlTypeId);
                                let (child, _, _, _) = sliders.next().ok_or(unavailable)?;
                                if sliders.next().is_some()
                                    || !child.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                                {
                                    return Err(unavailable);
                                }
                                child
                                    .GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(
                                        UIA_RangeValuePatternId,
                                    )
                                    .map_err(|_| unavailable)?
                            }
                        };
                        let min = range.CurrentMinimum().map_err(|_| unavailable)?;
                        if range
                            .CurrentIsReadOnly()
                            .map_err(|_| unavailable)?
                            .as_bool()
                            || range.CurrentMaximum().map_err(|_| unavailable)? - min
                                != (count - 1) as f64
                            || range.CurrentValue().map_err(|_| unavailable)? - min
                                != (pos - 1) as f64
                        {
                            return Err(unavailable);
                        }
                        if !active() {
                            return Err("共享已停止或请求已过期，未继续修改模型");
                        }
                        range
                            .SetValue(min + (goal - 1) as f64)
                            .map_err(|_| unavailable)?;
                        for _ in 0..10 {
                            thread::sleep(Duration::from_millis(80));
                            if read_level().ok() == Some((goal, count)) {
                                break;
                            }
                        }
                        if read_level()? != (goal, count) {
                            return Err("强度变更未确认");
                        }
                    }
                    state.note = format!("强度已更新至第 {goal} 档");
                    return Ok(state);
                }
            }
            if !active() {
                return Err("共享已停止或请求已过期，未继续修改模型");
            }
            if matches!(a, Action::Level(_))
                && !e.CurrentHasKeyboardFocus().map_err(|_| FAILED)?.as_bool()
            {
                e.SetFocus().map_err(|_| FAILED)?;
            }
            thread::sleep(Duration::from_millis(180));
            state.level = read_level().ok();
            if let Action::Level(goal) = a {
                use windows::Win32::UI::Input::KeyboardAndMouse::*;
                let (mut p, n) = state.level.ok_or(FAILED)?;
                if !(1..=n).contains(&goal) {
                    return Err(FAILED);
                }
                for _ in 0..n {
                    if p == goal {
                        break;
                    }
                    if !active()
                        || background_input()
                        || GetForegroundWindow() != h
                        || !e.CurrentHasKeyboardFocus().map_err(|_| FAILED)?.as_bool()
                    {
                        return Err("请重新打开强度设置");
                    }
                    let key = if p < goal { VK_RIGHT } else { VK_LEFT };
                    let down = KEYBDINPUT {
                        wVk: key,
                        ..Default::default()
                    };
                    let keys = [
                        down,
                        KEYBDINPUT {
                            dwFlags: KEYEVENTF_KEYUP,
                            ..down
                        },
                    ]
                    .map(|ki| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki },
                    });
                    if SendInput(&keys, std::mem::size_of::<INPUT>() as i32) != 2 {
                        return Err(FAILED);
                    }
                    let old = p;
                    for _ in 0..8 {
                        thread::sleep(Duration::from_millis(60));
                        p = read_level()?.0;
                        if p != old {
                            break;
                        }
                    }
                    if p == old {
                        return Err("强度未更新，请重试");
                    }
                }
                if p != goal {
                    return Err(FAILED);
                }
                state.note = format!("强度已更新至第 {p} 档");
                return Ok(state);
            }
        } else if matches!(a, Action::Level(_)) {
            return Err(FAILED);
        }
        state.panel = true;
    }
    let on_list = options
        .iter()
        .any(|(_, k, _, _)| *k == UIA_RadioButtonControlTypeId);
    if let Some((e, _, _, _)) = options.iter().find(|(_, k, n, c)| {
        !on_list
            && *k == UIA_MenuItemControlTypeId
            && (matches!(n.as_str(), "选择模型" | "Select model") || c.contains("ViewToggle"))
    }) {
        if !active() {
            return Err("共享已停止或请求已过期，未继续修改模型");
        }
        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|i| i.Invoke())
            .map_err(|_| FAILED)?;
    }
    // Switching views can replace the entire submenu. A stale UIA element
    // must not turn a partial read into a successful model picker response.
    let mut previous = Vec::new();
    for attempt in 0..if locked { 32 } else { 14 } {
        thread::sleep(Duration::from_millis(85));
        if attempt > 0 && (locked || previous.is_empty()) {
            if let Ok(fresh) = find_menu() {
                menu = fresh;
            }
        }
        let Ok(rows) = nodes(&u, &menu) else {
            previous.clear();
            continue;
        };
        let mut current = Vec::new();
        let mut elements = Vec::new();
        for (e, k, n, _) in rows {
            if k != UIA_RadioButtonControlTypeId || n.is_empty() {
                continue;
            }
            let selected = e
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .and_then(|i| i.CurrentIsSelected());
            let (Ok(selected), Ok(enabled)) = (selected, e.CurrentIsEnabled()) else {
                current.clear();
                break;
            };
            current.push((n, selected.as_bool(), enabled.as_bool()));
            elements.push(e);
        }
        if !ready(&previous, &current) {
            previous = current;
            continue;
        }
        if let Action::Select(ref choice) = a {
            let mut hits = current
                .iter()
                .enumerate()
                .filter(|(_, row)| row.0 == *choice && row.2);
            let (i, row) = hits.next().ok_or(FAILED)?;
            if hits.next().is_some() {
                return Err(FAILED);
            }
            if !row.1 {
                verify(&u, h, t, false)?;
                let item = &elements[i];
                if !item.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                    || !item.CurrentName().is_ok_and(|n| n.to_string() == *choice)
                {
                    previous.clear();
                    continue;
                }
                if !active() {
                    return Err("共享已停止或请求已过期，未继续修改模型");
                }
                let selected = item
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .map_err(|_| FAILED)?;
                if let Ok(invoke) =
                    item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    invoke
                        .Invoke()
                        .map_err(|_| "模型选择未确认，请核对当前模型")?;
                } else {
                    selected
                        .Select()
                        .map_err(|_| "Codex 不支持直接选择该模型")?;
                }
                let mut confirmed = false;
                for _ in 0..if locked { 24 } else { 12 } {
                    thread::sleep(Duration::from_millis(100));
                    if selected.CurrentIsSelected().is_ok_and(|x| x.as_bool())
                        || button
                            .CurrentName()
                            .is_ok_and(|n| model_matches(&n.to_string(), choice))
                    {
                        confirmed = true;
                        break;
                    }
                    if let Ok(fresh) = verify(&u, h, t, false) {
                        if fresh["model"]
                            .as_str()
                            .is_some_and(|n| model_matches(n, choice))
                        {
                            confirmed = true;
                            break;
                        }
                    }
                }
                if !confirmed {
                    return Err("已选择模型，但 Codex 未确认切换，请重新打开模型列表核对");
                }
            }
            state.note = format!("已选择 {choice}");
        } else {
            state.rows = current;
        }
        return Ok(state);
    }
    Err("模型列表未加载完成，请重新打开模型菜单")
}

fn model_matches(label: &str, choice: &str) -> bool {
    let name = label.split_once('\u{a0}').map_or(label, |v| v.0).trim();
    !name.is_empty() && name == choice.trim()
}
#[test]
fn model_readback_distinguishes_variants() {
    assert!(model_matches("GPT-X Astra \u{a0} 中", "GPT-X Astra"));
    assert!(!model_matches("GPT-X Astra \u{a0} 中", "GPT-X"));
    assert!(!model_matches("", ""));
}
fn ready(previous: &[(String, bool, bool)], current: &[(String, bool, bool)]) -> bool {
    current.iter().any(|row| row.2) && previous == current
}
#[test]
fn panel_requires_stable_usable_models() {
    let rows = vec![("A".into(), true, true), ("B".into(), false, true)];
    assert!(!ready(&[], &[]));
    assert!(!ready(&rows[..1], &rows));
    assert!(ready(&rows, &rows));
    let disabled = vec![("A".into(), true, false)];
    assert!(!ready(&disabled, &disabled));
}
