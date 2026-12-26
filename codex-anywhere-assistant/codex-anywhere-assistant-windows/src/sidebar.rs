use super::*;

const MISSING: &str = "未找到聊天列表，请在 Codex 展开左侧栏和对应项目";
const AMBIGUOUS: &str = "对话已移除或存在同名对话，请在电脑上重命名后重试";

fn thread_button(class: &str) -> bool {
    class.split_ascii_whitespace().any(|x| x == "sidebar-item")
        && class.contains("app-action-sidebar-thread-selected")
}

fn unique(names: &[String], title: &str) -> Checked<usize> {
    let mut iter = names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_str() == title);
    let (i, _) = iter.next().ok_or(AMBIGUOUS)?;
    if iter.next().is_some() || title.trim().is_empty() {
        Err(AMBIGUOUS)
    } else {
        Ok(i)
    }
}

unsafe fn buttons(u: &IUIAutomation, h: HWND) -> Result<Vec<(String, IUIAutomationElement)>> {
    let root = u.ElementFromHandle(h)?;
    let cache = u.CreateCacheRequest()?;
    for id in [
        UIA_ControlTypePropertyId,
        UIA_ClassNamePropertyId,
        UIA_NamePropertyId,
        UIA_IsEnabledPropertyId,
    ] {
        cache.AddProperty(id)?;
    }
    let all = root.FindAllBuildCache(TreeScope_Subtree, &u.CreateTrueCondition()?, &cache)?;
    for i in 0..all.Length()? {
        let e = all.GetElement(i)?;
        if !e
            .CachedClassName()?
            .to_string()
            .split_ascii_whitespace()
            .any(|x| x == "sidebar-foreground")
        {
            continue;
        }
        let rows = e.FindAllBuildCache(TreeScope_Descendants, &u.CreateTrueCondition()?, &cache)?;
        let mut result = Vec::new();
        for j in 0..rows.Length()? {
            let row = rows.GetElement(j)?;
            if row.CachedControlType()? != UIA_ButtonControlTypeId
                || !row.CachedIsEnabled()?.as_bool()
                || !thread_button(&row.CachedClassName()?.to_string())
            {
                continue;
            }
            let name = row.CachedName()?.to_string();
            if !name.trim().is_empty() {
                result.push((name, row));
            }
        }
        return Ok(result);
    }
    Ok(vec![])
}

fn check_composer(v: &Value) -> Checked<()> {
    if v["question_card"].is_object() {
        return Err("请先回答 Codex 的问题");
    }
    // A blank ProseMirror paragraph is exposed by UIA as a single line break.
    let raw = v["draft"]
        .as_str()
        .ok_or("暂时无法读取 Codex 输入框，请稍后重试")?;
    if !blank(raw) {
        return Err("Codex 中有未发送的草稿，请先处理");
    }
    let files = v["files"]
        .as_array()
        .ok_or("暂时无法核对 Codex 附件，请稍后重试")?;
    if !files.is_empty() {
        return Err("Codex 中有未发送的附件，请先处理");
    }
    Ok(())
}

// Only invoke a freshly resolved chat row. Never click coordinates or menu controls.
pub fn sidebar(t: &Target, select: Option<&str>, active: &dyn Fn() -> bool) -> Checked<Value> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| UNAVAILABLE)?;
        let result = (|| {
            let u: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| UNAVAILABLE)?;
            let h = handles(None)
                .map_err(|_| UNAVAILABLE)?
                .into_iter()
                .find(|h| format!("{:p}", h.0) == t.hwnd)
                .ok_or(CHANGED)?;
            if !desktop(&path(t.pid).map_err(|_| CHANGED)?) {
                return Err(CHANGED);
            }
            sidebar_window(&u, h, t, select, active)
        })();
        CoUninitialize();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_chat_buttons() {
        assert!(thread_button(
            "group sidebar-item data-[app-action-sidebar-thread-selected=true]:bg"
        ));
        assert!(!thread_button("sidebar-item row-project"));
        assert!(!thread_button("Button-hF5IbA"));
    }
    #[test]
    fn no_ambiguous_or_missing_destinations() {
        let names = vec!["one".to_string(), "same".into(), "same".into()];
        assert_eq!(unique(&names, "one"), Ok(0));
        assert!(unique(&names, "same").is_err());
        assert!(unique(&names, "").is_err());
        assert!(unique(&names, "gone").is_err());
    }
    #[test]
    fn empty_editor_accepts_chromium_newline() {
        for draft in ["", "\n", "\r", "\r\n"] {
            let raw = json!({"draft":draft,"files":[]});
            assert_eq!(check_composer(&raw), Ok(()));
            assert_eq!(sync_text(draft), "");
        }
    }
    #[test]
    fn switching_during_execution_preserves_draft_checks() {
        let mut v=json!({"draft":"","files":[],"actions":[{"action":"stop","offscreen":false,"composer":true,"enabled":true}]});
        assert!(responding(&v));
        assert_eq!(check_composer(&v),Ok(()));
        v["draft"]=json!("keep");
        assert!(check_composer(&v).is_err());
    }
    #[test]
    fn switch_needs_empty_composer() {
        for draft in ["x", "未发送\n", " ", "\n\n"] {
            assert!(check_composer(&json!({"draft":draft,"files":[]})).is_err());
        }
        for view in [
            json!({"files":[]}),
            json!({"draft":""}),
            json!({"draft":"\n","files":["image"]}),
            json!({"draft":"\n","files":[],"question_card":{}}),

        ] {
            assert!(check_composer(&view).is_err());
        }
    }
    #[test]
    #[ignore = "checks live UIA draft without invoking any control"]
    fn live_empty_sidebar_draft() {
        let v = crate::probe::live();
        let d = v["windows"][0]["uia"].clone();
        let raw = d["draft"].as_str().unwrap();
        println!(
            "composer chars={}, empty before={}, empty now={}",
            raw.len(),
            raw.is_empty(),
            blank(raw)
        );
        assert!(blank(raw));
        println!("running={}", responding(&d));
        assert_eq!(check_composer(&d), Ok(()));
    }
    #[test]
    #[ignore = "reads the real sidebar without invoking any control"]
    fn read_current_sidebar() {
        let t = target(&crate::probe::live()).expect("active conversation");
        let v = sidebar(&t, None, &|| true).unwrap();
        let rows = v["items"].as_array().unwrap();
        println!(
            "sidebar rows {}, current matches {}",
            rows.len(),
            rows.iter().filter(|r| r["current"] == true).count()
        );
        assert!(rows.iter().any(|r| r["current"] == true));
    }
}

pub(super) unsafe fn sidebar_window(
    u: &IUIAutomation,
    h: HWND,
    t: &Target,
    select: Option<&str>,
    active: &dyn Fn() -> bool,
) -> Checked<Value> {
    let rows = buttons(u, h).map_err(|_| MISSING)?;
    if rows.is_empty() {
        return Err(MISSING);
    }
    let names: Vec<_> = rows.iter().map(|(n, _)| n.clone()).collect();
    let now = verify(u, h, t, false)?;
    if !active() {
        return Err(CHANGED);
    }
    let Some(title) = select else {
        let mut counts = std::collections::HashMap::new();
        for name in &names {
            *counts.entry(name).or_insert(0usize) += 1;
        }
        let list: Vec<_> = names
            .iter()
            .map(|name| {
                json!({
                    "title":name, "current":name==&t.title, "duplicate":counts[name]>1
                })
            })
            .collect();
        return Ok(json!({"items":list, "from":t.title}));
    };
    let i = unique(&names, title)?;
    if title == t.title {
        return Err("已在当前对话");
    }
    check_composer(&now)?;
    let el = &rows[i].1;
    let invoke = el
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .map_err(|_| MISSING)?;
    if el.CurrentName().map_err(|_| CHANGED)?.to_string() != title || !active() {
        return Err(CHANGED);
    }
    invoke
        .Invoke()
        .map_err(|_| "Codex 未响应切换，请刷新列表")?;
    let mut last = None;
    for _ in 0..40 {
        thread::sleep(Duration::from_millis(120));
        if !active() {
            return Err(CHANGED);
        }
        let Ok(d) = inspect(u, h, true) else {
            last = None;
            continue;
        };
        if d["documents"] == 1 && d["title"] == title && d["draft"].is_string() {
            if let Some(q) = d["turn"]["question"].as_str() {
                if last.as_deref() == Some(q) {
                    return Ok(json!({"title":title,"question":q}));
                }
                last = Some(q.to_owned());
                continue;
            }
        }
        last = None;
    }
    Err("未确认目标对话，已停止本次切换，请核对电脑")
}
