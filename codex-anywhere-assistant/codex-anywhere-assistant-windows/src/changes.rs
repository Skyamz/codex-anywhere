use super::*;

#[derive(Default)]
pub(crate) struct Changes {
    pub(crate) questions: Vec<super::questions::Card>,
    pub(crate) inspected: Vec<(usize, usize, IUIAutomationElement)>,
    pub(crate) command_controls: Vec<(usize, Option<usize>, IUIAutomationElement)>,
    data: Value,
    pub(crate) links: Vec<IUIAutomationElement>,
    pub(crate) previous: Vec<Vec<IUIAutomationElement>>,
    active: bool,
    buttons: Vec<(String, IUIAutomationElement)>,
}

fn counts(label: &str) -> Option<(&str, &str, &str)> {
    let (rest, removed) = label.rsplit_once(" -")?;
    let (path, added) = rest.rsplit_once(" +")?;
    added.parse::<u64>().ok()?;
    removed.parse::<u64>().ok()?;
    Some((path, added, removed))
}

impl Changes {
    pub(crate) unsafe fn node(
        &mut self,
        el: &IUIAutomationElement,
        ty: UIA_CONTROLTYPE_ID,
        class: &str,
        label: &str,
    ) -> bool {
        if class.split_whitespace().any(|s| s == "sr-only")
            && matches!(
                label.trim().trim_end_matches(['：', ':']).trim(),
                "你说" | "您说" | "You said" | "You"
            )
        {
            self.data = Value::Null;
            self.active = false;
            self.buttons.clear();
            self.links.clear();
        }
        if ty == UIA_ButtonControlTypeId
            && matches!(label, "查看已更改的文件" | "View changed files")
        {
            self.active = true;
            self.data = json!({"files":[]});
            self.buttons.clear();
            return true;
        }
        if !self.active {
            return false;
        }
        if ty == UIA_TextControlTypeId {
            let key = if label.starts_with('+') {
                "added"
            } else if label.starts_with('-') {
                "removed"
            } else if self.data["title"].is_null() {
                "title"
            } else {
                self.active = false;
                return false;
            };
            self.data[key] = json!(label);
        } else if ty == UIA_ButtonControlTypeId {
            let key = match label {
                "查看变更" | "View changes" => "view",
                "撤销" | "Undo" => "undo",
                _ => {
                    if let Some((path, a, d)) = counts(label) {
                        self.data["files"].as_array_mut().unwrap().push(json!([
                            path,
                            format!("+{a}"),
                            format!("-{d}"),
                            label
                        ]));
                        label
                    } else {
                        self.active = false;
                        return false;
                    }
                }
            };
            if el.CachedIsEnabled().unwrap_or_default().as_bool() {
                if key != label {
                    self.data[key] = json!(true);
                }
                self.buttons.push((key.to_owned(), el.clone()));
            }
        } else if ty == UIA_EditControlTypeId {
            self.active = false;
            return false;
        }
        true
    }
    pub(crate) fn snapshot(&self) -> Value {
        if self.data["title"].is_string() {
            self.data.clone()
        } else {
            Value::Null
        }
    }
}

pub enum Action {
    Inspect(Value),
    Card(Value, String),
    Link(Value, usize),
    Hover(Value, usize),
}
pub fn activate(target: Target, action: Action) -> std::result::Result<String, &'static str> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| "无法初始化 UIA")?;
        let result = invoke(&target, action);
        CoUninitialize();
        result
    }
}
unsafe fn invoke(t: &Target, action: Action) -> std::result::Result<String, &'static str> {
    let err = "对话内容已更新，请重新选择";
    let u: IUIAutomation =
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(|_| err)?;
    let h = handles(None)
        .map_err(|_| err)?
        .into_iter()
        .find(|h| format!("{:p}", h.0) == t.hwnd)
        .ok_or(err)?;
    verify(&u, h, t, false)?;
    let mut changes = Changes::default();
    let report = inspect_changes(&u, h, true, &mut changes).map_err(|_| err)?;
    if report["turn"]["question"] != t.question || report["title"] != t.title {
        return Err(err);
    }
    let hover = matches!(action, Action::Hover(..));
    let mut _expanded = None;
    let button = match action {
        Action::Link(links, index) | Action::Hover(links, index) => {
            let turns = report["turns"].as_array().ok_or(err)?;
            let mut found = turns.iter().enumerate().filter(|(_, turn)| {
                turn["question"] == links["question"] && turn["links"] == links["links"]
            });
            let (i, _) = found.next().ok_or("请在 Codex 中滚动到原消息再点击链接")?;
            if found.next().is_some() {
                return Err("有多条相同消息，请从 Codex 原消息打开");
            }
            if i + 1 == turns.len() {
                changes.links.get(index)
            } else {
                changes.previous.get(i).and_then(|v| v.get(index))
            }
            .ok_or(err)?
        }
        Action::Inspect(source) => {
            if report["title"] != source["title"] {
                return Err(err);
            }
            let mut rows = report["turns"]
                .as_array()
                .ok_or(err)?
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r["question"] == source["question"] && r["images"] == source["images"]
                });
            let (turn, _) = rows.next().ok_or(err)?;
            if rows.next().is_some() {
                return Err(err);
            }
            let group = source["group"].as_u64().ok_or(err)? as usize;
            let index = source["slot"].as_u64().ok_or(err)? as usize;
            if !changes
                .inspected
                .iter()
                .any(|(n, g, _)| *n == turn && *g == group)
            {
                let ctrl = &changes
                    .command_controls
                    .iter()
                    .find(|(n, g, _)| *n == turn && g.is_none())
                    .ok_or(err)?
                    .2;
                _expanded = super::super::expand(ctrl);
                let mut fresh = Changes::default();
                let current = inspect_changes(&u, h, true, &mut fresh).map_err(|_| err)?;
                if current["title"] != source["title"]
                    || current["turns"][turn]["question"] != source["question"]
                    || current["turns"][turn]["images"] != source["images"]
                {
                    return Err(err);
                }
                changes = fresh;
            }
            let mut buttons = changes
                .inspected
                .iter()
                .filter(|(n, g, _)| *n == turn && *g == group);
            if buttons.clone().count() < source["count"].as_u64().ok_or(err)? as usize {
                return Err(err);
            }
            &buttons.nth(index).ok_or(err)?.2
        }
        Action::Card(card, key) => {
            if report["changes"] != card {
                return Err(err);
            }
            let mut matches = changes.buttons.iter().filter(|(k, _)| k == &key);
            let (_, button) = matches.next().ok_or(err)?;
            if matches.next().is_some() {
                return Err(err);
            }
            button
        }
    };
    if !button.CurrentIsEnabled().map_err(|_| err)?.as_bool() {
        return Err(err);
    }
    if hover {
        return tooltip(&u, h, button);
    }
    button
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .and_then(|p| p.Invoke())
        .map(|_| String::new())
        .map_err(|_| "请在 Codex 中打开此项")
}
#[test]
fn file_stats() {
    assert_eq!(counts("src/a b.rs +15 -3"), Some(("src/a b.rs", "15", "3")));
    assert_eq!(counts("复制"), None);
}

unsafe fn tooltip(
    u: &IUIAutomation,
    h: HWND,
    button: &IUIAutomationElement,
) -> std::result::Result<String, &'static str> {
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    let missing = "未读取到路径";
    let b = button.CurrentBoundingRectangle().map_err(|_| missing)?;
    if button.CurrentIsOffscreen().map_err(|_| missing)?.as_bool() || b.right <= b.left {
        return Err(missing);
    }
    let mut point = POINT {
        x: (b.left + b.right) / 2,
        y: (b.top + b.bottom) / 2,
    };
    if !ScreenToClient(h, &mut point).as_bool() {
        return Err(missing);
    }
    let root = u.ElementFromHandle(h).map_err(|_| missing)?;
    let cache = u.CreateCacheRequest().map_err(|_| missing)?;
    for id in [
        UIA_ClassNamePropertyId,
        UIA_NamePropertyId,
        UIA_BoundingRectanglePropertyId,
    ] {
        cache.AddProperty(id).map_err(|_| missing)?;
    }
    let condition = u.CreateTrueCondition().map_err(|_| missing)?;
    // Chromium needs movement across the hit target before it shows its tooltip.
    for dx in [-(b.right - b.left) / 2 - 4, 0, 2, 4] {
        let x = point.x + dx;
        let _ = PostMessageW(
            h,
            WM_MOUSEMOVE,
            WPARAM(0),
            LPARAM(((point.y << 16) | (x & 65535)) as isize),
        );
        thread::sleep(Duration::from_millis(48));
    }
    let read = || -> Option<String> {
        let nodes = root
            .FindAllBuildCache(TreeScope_Subtree, &condition, &cache)
            .ok()?;
        for i in (0..nodes.Length().ok()?).rev() {
            let e = nodes.GetElement(i).ok()?;
            if !e.CachedClassName().ok()?.to_string().contains("Tooltip-") {
                continue;
            }
            let r = e.CachedBoundingRectangle().ok()?;
            if r.left >= b.right
                || r.right <= b.left
                || (r.bottom - b.top).abs().min((r.top - b.bottom).abs()) > 32
            {
                continue;
            }
            let text = e.CachedName().ok()?.to_string();
            if std::path::Path::new(&text).is_absolute()
                || text.starts_with("https://")
                || text.starts_with("http://")
            {
                return Some(text);
            }
        }
        None
    };
    let mut answer = None;
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(155));
        answer = read();
        if answer.is_some() {
            break;
        }
    }
    let _ = PostMessageW(
        h,
        windows::Win32::UI::Controls::WM_MOUSELEAVE,
        WPARAM(0),
        LPARAM(0),
    );
    answer.ok_or(missing)
}
