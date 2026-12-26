use super::*;

pub(crate) struct Card {
    pub(crate) data: Value,
    controls: Vec<IUIAutomationElement>,
}

pub(crate) fn header(s: &str) -> bool {
    ["问题", "Question ", "Questions "]
        .iter()
        .any(|prefix| s.starts_with(prefix))
}
fn footer(s: &str) -> bool {
    matches!(
        s,
        "跳过"
            | "上一步"
            | "上一题"
            | "下一步"
            | "下一题"
            | "继续"
            | "提交"
            | "发送"
            | "Skip"
            | "Previous"
            | "Back"
            | "Next"
            | "Continue"
            | "Submit"
            | "Send"
    )
}
pub(crate) unsafe fn read(
    u: &IUIAutomation,
    root: &IUIAutomationElement,
    cache: &IUIAutomationCacheRequest,
) -> Result<Option<Card>> {
    let nodes = root.FindAllBuildCache(TreeScope_Descendants, &u.CreateTrueCondition()?, cache)?;
    let mut parts = Vec::new();
    let mut items = Vec::new();
    let mut controls = Vec::new();
    let mut editor = false;
    let mut note = String::new();
    for i in 0..nodes.Length()? {
        let el = nodes.GetElement(i)?;
        let ty = el.CachedControlType()?;
        let name = el.CachedName()?.to_string();
        if ty == UIA_EditControlTypeId && !composer("ProseMirror", &name) {
            editor = true;
            note = el
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?
                .CurrentValue()?
                .to_string()
                .trim_end_matches('\n')
                .to_string();
        } else if ty == UIA_TextControlTypeId
            && !editor
            && items.is_empty()
            && !name.trim().is_empty()
            && !matches!(name.as_str(), "问题" | "Question" | "Questions")
        {
            parts.push(name);
        } else {
            let radio = ty == UIA_RadioButtonControlTypeId && !editor;
            if !(radio || (editor && ty == UIA_ButtonControlTypeId && footer(&name))) {
                continue;
            }
            let selected = radio
                && el
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )?
                    .CurrentIsSelected()?
                    .as_bool();
            items.push(json!({"name":name,"option":radio,"selected":selected,"enabled":el.CachedIsEnabled()?.as_bool()}));
            controls.push(el);
        }
    }
    if !editor
        || parts.is_empty()
        || !items.iter().any(|e| e["option"] == true)
        || !items.iter().any(|e| e["option"] == false)
    {
        return Ok(None);
    }
    Ok(Some(Card {
        data: json!({"prompt":parts.join("  "),"items":items,"note":note}),
        controls,
    }))
}
const STALE: &str = "问题或选项已变化，请重新确认";
fn validate(expected: &Value, current: &Value, i: usize) -> Checked<()> {
    if expected != current || current["items"][i]["enabled"] != true {
        return Err(STALE);
    }
    Ok(())
}
pub fn click(owner: usize, t: Target, expected: Value, index: usize) -> Checked<()> {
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
                .ok_or(STALE)?;
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != t.pid
                || !desktop(&path(pid).map_err(|_| STALE)?)
                || IsIconic(h).as_bool()
                || !IsWindowVisible(h).as_bool()
            {
                return Err(STALE);
            }
            let mut elements = changes::Changes::default();
            let d = inspect_changes(&u, h, true, &mut elements).map_err(|_| STALE)?;
            if d["title"] != t.title
                || d["documents"] != 1
                || d["turn"]["question"] != t.question
                || elements.questions.len() != 1
            {
                return Err(STALE);
            }
            validate(&expected, &d["question_card"], index)?;
            let button = elements.questions[0].controls.get(index).ok_or(STALE)?;
            guarded(owner, h, || {
                if !button.CurrentIsEnabled().map_err(|_| STALE)?.as_bool()
                    || button.CurrentName().map_err(|_| STALE)?.to_string()
                        != expected["items"][index]["name"].as_str().ok_or(STALE)?
                {
                    return Err(STALE);
                }
                button
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .and_then(|p| p.Invoke())
                    .map_err(|_| "操作未确认，请核对 Codex")
            })
        })();
        CoUninitialize();
        result
    }
}
#[test]
fn stale_selection_never_submits() {
    let a = json!({"prompt":"A","items":[{"enabled":true,"selected":false},{"enabled":false}]});
    let mut b = a.clone();
    b["items"][0]["selected"] = json!(true);
    assert!(validate(&a, &a, 0).is_ok());
    assert!(validate(&a, &b, 0).is_err());
    assert!(validate(&a, &a, 1).is_err());
    assert!(validate(&a, &a, 2).is_err());
    assert!(!footer("忽略"));
}
