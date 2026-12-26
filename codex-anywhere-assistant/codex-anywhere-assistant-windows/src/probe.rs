use serde_json::{json, Value};
use std::{thread, time::Duration};
use windows::{
    core::{Result, PWSTR},
    Win32::{
        Foundation::*,
        System::{Com::*, Threading::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

fn desktop(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('\\').next().unwrap_or("");
    (name == "chatgpt.exe" && p.contains("\\openai.codex_") && p.ends_with("\\app\\chatgpt.exe"))
        || (name == "codex.exe"
            && !p.ends_with("\\resources\\codex.exe")
            && !p.contains("\\.vscode\\"))
}
unsafe fn class(h: HWND) -> String {
    let mut b = [0; 256];
    let n = GetClassNameW(h, &mut b);
    String::from_utf16_lossy(&b[..n as usize])
}
unsafe fn path(pid: u32) -> Result<String> {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
    let mut b = [0; 4096];
    let mut n = b.len() as u32;
    let result = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
    let _ = CloseHandle(h);
    result?;
    Ok(String::from_utf16_lossy(&b[..n as usize]))
}
unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
    (*(data.0 as *mut Vec<HWND>)).push(h);
    BOOL(1)
}
unsafe fn handles(parent: Option<HWND>) -> Result<Vec<HWND>> {
    let mut v = Vec::new();
    let p = LPARAM(&mut v as *mut Vec<HWND> as isize);
    if let Some(parent) = parent {
        let _ = EnumChildWindows(parent, Some(collect), p);
    } else {
        EnumWindows(Some(collect), p)?;
    }
    Ok(v)
}
fn action(s: &str) -> Option<&'static str> {
    match s.trim().to_ascii_lowercase().as_str() {
        "发送" | "发送消息" | "提交" | "send" | "send message" | "submit" | "send prompt" => {
            Some("send")
        }
        "停止" | "停止生成" | "停止响应" | "stop" | "stop generating" | "stop streaming" => {
            Some("stop")
        }
        _ => None,
    }
}
fn composer(class: &str, name: &str) -> bool {
    class.split_whitespace().any(|part| part == "ProseMirror")
        && !matches!(
            name.trim(),
            "或自行撰写回复" | "Or write your own response" | "Or write your own reply"
        )
}

#[test]
fn distinguish_question_card() {
    assert!(!composer("ProseMirror", "或自行撰写回复"));
    assert!(composer("ProseMirror", "和 Codex 一起工作"));
    assert!(!composer("ProseMirror-trailingBreak", ""));
}

unsafe fn inspect(u: &IUIAutomation, h: HWND, live: bool) -> Result<Value> {
    inspect_changes(u, h, live, &mut changes::Changes::default())
}
unsafe fn inspect_changes(
    u: &IUIAutomation,
    h: HWND,
    live: bool,
    changes: &mut changes::Changes,
) -> Result<Value> {
    let root = u.ElementFromHandle(h)?;
    let cache = u.CreateCacheRequest()?;
    for prop in [
        UIA_ControlTypePropertyId,
        UIA_ClassNamePropertyId,
        UIA_IsEnabledPropertyId,
        UIA_IsOffscreenPropertyId,
        UIA_IsKeyboardFocusablePropertyId,
    ] {
        cache.AddProperty(prop)?;
    }
    let mut turn = crate::turn::Turn::default();
    if live {
        cache.AddProperty(UIA_NamePropertyId)?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
    }
    let all = root.FindAllBuildCache(TreeScope_Subtree, &u.CreateTrueCondition()?, &cache)?;
    let count = all.Length()?;
    let mut edits = vec![];
    let mut drafts = vec![];
    let mut files = Vec::new();
    let mut model = String::new();
    let mut model_rect = None;
    let mut fast = None;
    let mut buttons = vec![];
    let mut docs = 0;
    let mut active_rows = Vec::new();
    let mut title = String::new();
    let mut texts = 0;
    let mut total_buttons = 0;
    let mut turns = Vec::new();
    let mut skip_command = String::new();
    let mut pictures: Vec<Value> = Vec::new();
    let mut photo_start = 0;
    let mut illustrations = Vec::new();
    let mut viewed = Vec::new();
    let mut ordinal = 0usize;

    let mut total = 0usize;
    let mut away = false;
    let mut in_card = false;
    let mut widget = composer_actions::Scan::default();
    for i in 0..count {
        let el = all.GetElement(i)?;
        let ty = el.CachedControlType()?;
        if live {
            let class = el.CachedClassName().unwrap_or_default().to_string();
            let label = el.CachedName().unwrap_or_default().to_string();
            if ty == UIA_StatusBarControlTypeId && matches!(label.as_str(),"正在处理"|"正在运行"|"Working"|"Processing"|"Running") {
                if let Ok(walker)=u.RawViewWalker() {
                    let mut node=el.clone();
                    for _ in 0..12 {
                        let Ok(parent)=walker.GetParentElement(&node) else {break};
                        let c=parent.CurrentClassName().unwrap_or_default().to_string();
                        if c.contains("app-action-sidebar-thread-selected") && c.split_whitespace().any(|x|x=="sidebar-item"){
                            if let Ok(name)=parent.CurrentName(){active_rows.push(name.to_string())}
                            break;
                        }
                        node=parent;
                    }
                }
            }
            if ty == UIA_GroupControlTypeId
                && questions::header(&label)
                && !el.CachedIsOffscreen()?.as_bool()
            {
                if let Ok(Some(card)) = questions::read(u, &el, &cache) {
                    changes.questions.push(card);
                    in_card = true;
                }
            }
            if in_card {
                if (ty == UIA_EditControlTypeId && composer(&class, &label))
                    || matches!(label.as_str(), "添加文件等内容" | "Add files and more")
                {
                    in_card = false;
                } else {
                    continue;
                }
            }
            if !el.CachedIsOffscreen()?.as_bool()
                && widget.observe(ty, &class, &label, drafts.len() == 1)
            {
                continue;
            }
            if ty == UIA_TextControlTypeId
                && !label.trim().is_empty()
                && model.starts_with(label.trim())
            {
                if let Some(rect) = model_rect.take() {
                    fast = leading_icon(rect, el.CachedBoundingRectangle().unwrap_or_default());
                }
            }
            if class.contains("sr-only")
                && matches!(
                    label.as_str(),
                    "最新一条回复" | "Latest reply" | "Latest response"
                )
            {
                files.clear();
            }
            if ty == UIA_ButtonControlTypeId && drafts.is_empty() {
                if let Some(file) = attachments::removed_name(&label) {
                    files.push(file.to_owned());
                }
            }
            if ty == UIA_ButtonControlTypeId {
                if let Some(number) = jump_number(&label) {
                    total = total.max(number)
                }
                if matches!(label.as_str(), "滚动到底部" | "Scroll to bottom")
                    && !el.CachedIsOffscreen()?.as_bool()
                {
                    away = true
                }
            }
            if turn.started && crate::turn::Turn::question_marker(&class, &label) {
                for pic in &mut pictures[photo_start..] {
                    pic["question"] = json!(turn.question);
                    pic["images"] = json!(turn.images);
                }
                changes.previous.push(std::mem::take(&mut changes.links));
                let mut record = turn.snapshot();
                let card = changes.snapshot();
                if !card.is_null() {
                    record["changes"] = card;
                }
                turns.push(record);
            }
            if crate::turn::Turn::question_marker(&class, &label) {
                photo_start = pictures.len();
                ordinal = 0;
            }
            if turn.started
                && ty == UIA_ButtonControlTypeId
                && matches!(
                    label.trim(),
                    "已检查的图像"
                        | "已检查的图片"
                        | "已查看的图像"
                        | "已查看的图片"
                        | "Inspected image"
                        | "Viewed image"
                )
            {
                if let Some(group) = turn
                    .activities
                    .iter()
                    .filter(|s| image_activity(s))
                    .count()
                    .checked_sub(1)
                {
                    changes.inspected.push((turns.len(), group, el.clone()));
                }
            }
            if turn.started && ty == UIA_ImageControlTypeId {
                let user = matches!(label.as_str(), "用户附件" | "User attachment");
                if matches!(
                    label.trim(),
                    "已检查的图像"
                        | "已检查的图片"
                        | "已查看的图像"
                        | "已查看的图片"
                        | "Inspected image"
                        | "Viewed image"
                ) {
                    let groups: Vec<_> = turn
                        .activities
                        .iter()
                        .filter(|s| image_activity(s))
                        .collect();
                    if let Some(header) = groups.last() {
                        let b = el.CachedBoundingRectangle().unwrap_or_default();
                        viewed.push(json!({"question":turn.question,"images":turn.images,"turn":turns.len(),"group":groups.len()-1,"label":header,"offscreen":el.CachedIsOffscreen()?.as_bool(),"rect":["viewed",b.left,b.top,b.right,b.bottom]}));
                    }
                } else if class.contains("MediaImage-") {
                    {
                        let b = el.CachedBoundingRectangle().unwrap_or_default();
                        illustrations.push(json!({"question":turn.question,"images":turn.images,"ordinal":ordinal,"prefix":turn.reply,"offscreen":el.CachedIsOffscreen()?.as_bool(),"rect":["illustrations",b.left,b.top,b.right,b.bottom]}));
                    }
                    ordinal += 1;
                }
                if user && !el.CachedIsOffscreen()?.as_bool() {
                    let b = el.CachedBoundingRectangle().unwrap_or_default();
                    pictures.push(json!({"index":turn.images,"rect":["photos",b.left,b.top,b.right,b.bottom]}));
                }
            }
            if changes.node(&el, ty, &class, &label) {
                continue;
            }
            if turn.started && ty == UIA_ButtonControlTypeId {
                if command_count(&label).is_some() {
                    changes.command_controls.push((
                        turns.len(),
                        Some(turn.commands.len()),
                        el.clone(),
                    ));
                    turn.commands.push((label.clone(), Vec::new()));
                } else if label.starts_with("用时 ") || label.starts_with("Worked for ") {
                    changes
                        .command_controls
                        .push((turns.len(), None, el.clone()));
                } else if command_detail(&label) {
                    if let Some((header, items)) = turn.commands.last_mut() {
                        if items.len() < command_count(header).unwrap_or(0) {
                            items.push(label.clone());
                            skip_command = label;
                            continue;
                        }
                    }
                }
            }
            if !skip_command.is_empty() && ty == UIA_TextControlTypeId {
                if std::mem::take(&mut skip_command) == label {
                    continue;
                }
            }
            let before = turn.links.len();
            turn.node(
                ty,
                &class,
                &label,
                el.CachedBoundingRectangle().unwrap_or_default(),
            );
            if turn.links.len() < before {
                changes.links.clear();
            }
            if turn.links.len() > before {
                changes.links.push(el.clone());
            }
        }
        if ty == UIA_TextControlTypeId {
            texts += 1;
        }
        if ty == UIA_DocumentControlTypeId {
            docs += 1;
            if live && docs == 1 {
                title = el.CachedName()?.to_string();
            }
        }
        if ty == UIA_ButtonControlTypeId {
            total_buttons += 1;
            if let Ok(label) = if live {
                el.CachedName()
            } else {
                el.CurrentName()
            } {
                if live
                    && drafts.len() == 1
                    && !el.CachedIsOffscreen()?.as_bool()
                    && is_model(&el.CachedClassName()?.to_string(), &label.to_string())
                {
                    model = label.to_string();
                    model_rect = el.CachedBoundingRectangle().ok();
                }
                if let Some(a) = action(&label.to_string()) {
                    buttons.push(json!({"action":a,"composer":drafts.len()==1,"enabled":el.CachedIsEnabled()?.as_bool(),"offscreen":el.CachedIsOffscreen()?.as_bool(),"invoke":el.GetCurrentPattern(UIA_InvokePatternId).is_ok()}));
                }
            }
        }
        if ty == UIA_EditControlTypeId || ty == UIA_DocumentControlTypeId {
            let c = el.CachedClassName()?.to_string();
            let editor = c.contains("ProseMirror");
            if live
                && ty == UIA_EditControlTypeId
                && !el.CachedIsOffscreen()?.as_bool()
                && composer(&c, &el.CachedName()?.to_string())
            {
                drafts.push(
                    el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .and_then(|p| p.CurrentValue())
                        .ok()
                        .map(|s| s.to_string()),
                );
            }
            if ty == UIA_EditControlTypeId || editor {
                edits.push(json!({"prose_mirror":editor,"focusable":el.CachedIsKeyboardFocusable()?.as_bool(),"enabled":el.CachedIsEnabled()?.as_bool(),"offscreen":el.CachedIsOffscreen()?.as_bool(),"value_pattern":el.GetCurrentPattern(UIA_ValuePatternId).is_ok(),"text_pattern":el.GetCurrentPattern(UIA_TextPatternId).is_ok()}));
            }
        }
    }
    Ok({
        let mut data = json!({"nodes":count,"documents":docs,"text_nodes":texts,"buttons":total_buttons,"edit_candidates":edits,"actions":buttons});
        if live {
            if drafts.len() == 1 {
                data["draft"] = json!(drafts[0]);
            }
            if changes.questions.len() == 1 {
                data["question_card"] = changes.questions[0].data.clone();
            }
            data["widget"] = widget.snapshot();
            data["files"] = json!(files);
            data["model"] = json!(model);
            data["fast"] = json!(fast);
            data["title"] = json!(title);
            data["activeRows"]=json!(active_rows);
            data["changes"] = changes.snapshot();
            data["turn"] = turn.snapshot();
            if !data["changes"].is_null() {
                data["turn"]["changes"] = changes.snapshot();
            }
            if turn.started {
                let mut record = turn.snapshot();
                let card = changes.snapshot();
                if !card.is_null() {
                    record["changes"] = card;
                }
                turns.push(record);
            }
            data["turns"] = json!(turns);
            for pic in &mut pictures[photo_start..] {
                pic["question"] = json!(turn.question);
                pic["images"] = json!(turn.images);
            }
            data["pictures"] = json!(pictures);
            data["viewed"] = json!(viewed);
            data["illustrations"] = json!(illustrations);
            data["pictureWindow"] = json!(h.0 as usize);

            data["total"] = json!(total);
            data["away"] = json!(away);
        }
        data
    })
}
unsafe fn scan(live: bool) -> Result<Value> {
    let u: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    let mut windows = vec![];
    for h in handles(None)? {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !IsWindowVisible(h).as_bool() || !class(h).starts_with("Chrome_WidgetWin_") {
            continue;
        }
        let Ok(exe) = path(pid) else { continue };
        if !desktop(&exe) {
            continue;
        }
        let mut row = json!({"pid":pid,"hwnd":format!("{:p}",h.0),"class":class(h),"exe":exe.rsplit('\\').next(),"minimized":IsIconic(h).as_bool()});
        let mut result = inspect(&u, h, live);
        for _ in 0..2 {
            if result
                .as_ref()
                .is_ok_and(|v| v["documents"] != 0 || v["edit_candidates"] != json!([]))
            {
                break;
            }
            thread::sleep(Duration::from_millis(400));
            result = inspect(&u, h, live);
        }
        if !result
            .as_ref()
            .is_ok_and(|v| v["documents"] != 0 || v["edit_candidates"] != json!([]))
        {
            for child in handles(Some(h))? {
                if class(child) == "Chrome_RenderWidgetHostHWND" {
                    if let Ok(v) = inspect(&u, child, live) {
                        if v["documents"] != 0 || v["edit_candidates"] != json!([]) {
                            result = Ok(v);
                            row["source"] = json!("renderer");
                            break;
                        }
                    }
                }
            }
        }
        match result {
            Ok(v) => {
                row["state"] = json!(if v["edit_candidates"] != json!([]) {
                    "editor_candidate"
                } else if v["documents"] != 0 {
                    "document"
                } else {
                    "window_only"
                });
                row["uia"] = v
            }
            Err(e) => {
                row["state"] = json!("uia_error");
                row["error"] = json!(e.to_string())
            }
        }
        windows.push(row);
        if live {
            break;
        }
    }
    Ok(json!({"found":!windows.is_empty(),"windows":windows}))
}
pub fn run() -> Value {
    read(false)
}
pub fn live() -> Value {
    read(true)
}
fn read(live: bool) -> Value {
    unsafe {
        if let Err(e) = CoInitializeEx(None, COINIT_MULTITHREADED).ok() {
            return json!({"error":e.to_string()});
        }
        let r = scan(live);
        CoUninitialize();
        r.unwrap_or_else(|e| json!({"error":e.to_string()}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packaged() {
        assert!(desktop(r"C:\WindowsApps\OpenAI.Codex_26\app\ChatGPT.exe"));
        assert!(desktop(r"C:\apps\Codex.exe"))
    }
    #[test]
    fn unrelated() {
        for p in [
            r"C:\ChatGPT.exe",
            r"C:\app\resources\codex.exe",
            r"C:\.vscode\extensions\codex.exe",
            r"C:\codex-anywhere.exe",
        ] {
            assert!(!desktop(p))
        }
    }
    #[test]
    fn labels() {
        assert_eq!(action("发送消息"), Some("send"));
        assert_eq!(action("Stop generating"), Some("stop"));
        assert_eq!(action("发送反馈"), None)
    }
}

#[path = "send.rs"]
mod send;
pub use send::{
    interrupt, mobile_edit, paired_attachment, paired_command, responding, submit,
    submit_with_files, sync_text, target, Target, UNCONFIRMED, sidebar,
};

fn is_model(class: &str, label: &str) -> bool {
    let n = label.to_ascii_lowercase();
    class.contains("button-composer")
        && (label.contains('\u{a0}')
            || n.starts_with("gpt-")
            || n.starts_with("codex ")
            || n.starts_with("auto ")
            || n.starts_with("o3")
            || n.starts_with("o4"))
}
#[test]
fn model_label() {
    assert!(is_model(
        "h-token-button-composer",
        "GPT-6.3 Astra \u{a0} 中"
    ));
    assert!(!is_model("h-token-button-composer", "更改权限"));
    assert!(!is_model("sidebar", "GPT-6.3 Astra"));
}
pub use send::{add_menu, attachments, changes, composer_actions, models, questions};

fn jump_number(label: &str) -> Option<usize> {
    label
        .strip_prefix("跳转到用户消息 ")
        .or_else(|| label.strip_prefix("Jump to user message "))?
        .parse()
        .ok()
}
pub fn jump(title: &str, number: usize) -> bool {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return false;
        }
        let result = jump_ui(title, number);
        CoUninitialize();
        result.unwrap_or(false)
    }
}
unsafe fn jump_ui(title: &str, number: usize) -> Result<bool> {
    let u: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    for h in handles(None)? {
        if !IsWindowVisible(h).as_bool() || !class(h).starts_with("Chrome_WidgetWin_") {
            continue;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !path(pid).is_ok_and(|p| desktop(&p)) {
            continue;
        }
        let root = u.ElementFromHandle(h)?;
        let cache = u.CreateCacheRequest()?;
        cache.AddProperty(UIA_NamePropertyId)?;
        cache.AddProperty(UIA_ControlTypePropertyId)?;
        let all = root.FindAllBuildCache(TreeScope_Subtree, &u.CreateTrueCondition()?, &cache)?;
        let mut matched = false;
        for i in 0..all.Length()? {
            let el = all.GetElement(i)?;
            let ty = el.CachedControlType()?;
            if ty == UIA_DocumentControlTypeId {
                matched = el.CachedName()?.to_string() == title;
            }
            if !matched || ty != UIA_ButtonControlTypeId {
                continue;
            }
            let name = el.CachedName()?.to_string();
            if (number == 0 && matches!(name.as_str(), "滚动到底部" | "Scroll to bottom"))
                || jump_number(&name) == Some(number)
            {
                el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                    .Invoke()?;
                return Ok(true);
            }
        }
        break;
    }
    Ok(false)
}

pub fn image_activity(s: &str) -> bool {
    let s = s.trim();
    (s.starts_with("已查看") && (s.ends_with("张图像") || s.ends_with("张图片")))
        || ((s.starts_with("Viewed ") || s.starts_with("Inspected "))
            && (s.ends_with(" image") || s.ends_with(" images")))
}
#[test]
fn viewed_image_labels() {
    assert!(image_activity("已查看 2 张图像"));
    assert!(image_activity("已查看 1 张图片"));
    assert!(image_activity("Viewed 3 images"));
    assert!(!image_activity("已查看 3 个文件"));
}

pub fn command_count(s: &str) -> Option<usize> {
    let s = s.trim();
    let n = if let Some(t) = s
        .strip_prefix("已运行")
        .or_else(|| s.strip_prefix("正在执行"))
        .or_else(|| s.strip_prefix("正在运行"))
        .or_else(|| s.strip_prefix("已执行"))
    {
        let t = t.strip_suffix("条命令")?.trim();
        if t == "一" {
            1
        } else {
            t.parse().ok()?
        }
    } else {
        let t = s
            .strip_prefix("Ran ")
            .or_else(|| s.strip_prefix("Running "))?;
        t.strip_suffix(" commands")
            .or_else(|| t.strip_suffix(" command"))?
            .parse()
            .ok()?
    };
    (n > 0).then_some(n)
}
fn command_detail(s: &str) -> bool {
    let s = s.trim();
    if [
        "命令执行失败",
        "命令运行失败",
        "命令执行中断",
        "命令已中断",
        "已中断命令",
        "命令已取消",
        "已取消命令",
        "Command failed",
        "Command interrupted",
        "Command canceled",
        "Failed to run ",
    ]
    .iter()
    .any(|p| s.starts_with(p))
    {
        return true;
    }
    if s.starts_with("已在 ") && (s.contains(" 内运行 ") || s.contains(" 内执行 ")) {
        return true;
    }
    [
        "已运行 ",
        "正在运行 ",
        "正在执行 ",
        "已执行 ",
        "Ran ",
        "Running ",
    ]
    .iter()
    .any(|p| s.starts_with(p))
        && command_count(s).is_none()
}
struct Restore(IUIAutomationExpandCollapsePattern);
impl Drop for Restore {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Collapse();
        }
    }
}
unsafe fn expand(el: &IUIAutomationElement) -> Option<Restore> {
    let p = el
        .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        .ok()?;
    if p.CurrentExpandCollapseState().ok()? != ExpandCollapseState_Collapsed {
        return None;
    }
    p.Expand().ok()?;
    thread::sleep(Duration::from_millis(180));
    Some(Restore(p))
}
pub fn read_commands(
    hwnd: usize,
    title: &str,
    question: &str,
    group: Option<usize>,
) -> Option<Value> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let result = (|| {
            let u: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            let h = HWND(hwnd as _);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if !desktop(&path(pid).ok()?) {
                return None;
            }
            let scan = || {
                let mut controls = changes::Changes::default();
                let data = inspect_changes(&u, h, true, &mut controls).ok()?;
                if data["documents"] != 1 || data["title"] != title {
                    return None;
                }
                let mut rows = data["turns"]
                    .as_array()?
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t["question"] == question);
                let (i, t) = rows.next()?;
                if rows.next().is_some() {
                    return None;
                }
                Some((i, t["commands"].clone(), controls))
            };
            // Chromium rebuilds the accessibility tree during a fold animation.
            // Resolve the same uniquely matched question again after every change.
            let stable = || {
                for attempt in 0..5 {
                    if attempt > 0 {
                        thread::sleep(Duration::from_millis(100));
                    }
                    if let Some(found) = scan() {
                        return Some(found);
                    }
                }
                None
            };
            let (mut i, mut groups, mut controls) = stable()?;
            let _outer = if groups.as_array()?.is_empty() {
                let guard = expand(
                    &controls
                        .command_controls
                        .iter()
                        .find(|(n, g, _)| *n == i && g.is_none())?
                        .2,
                );
                for _ in 0..4 {
                    (i, groups, controls) = stable()?;
                    if !groups.as_array()?.is_empty() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                guard
            } else {
                None
            };
            let j = group.unwrap_or(0);
            if let Some((_, _, button)) = controls
                .command_controls
                .iter()
                .find(|(n, g, _)| *n == i && *g == Some(j))
            {
                let _inner = expand(button);
                let mut best = groups;
                for attempt in 0..5 {
                    if attempt > 0 {
                        thread::sleep(Duration::from_millis(120));
                    }
                    let Some((_, actual, _)) = scan() else {
                        continue;
                    };
                    let Some(rows) = actual[j][1].as_array() else {
                        continue;
                    };
                    let n = rows.len();
                    let expected = command_count(actual[j][0].as_str()?).unwrap_or(1);
                    if n >= best[j][1].as_array().map_or(0, Vec::len) {
                        best = actual;
                    }
                    if n >= expected {
                        break;
                    }
                }
                return Some(best);
            }
            Some(groups)
        })();
        CoUninitialize();
        result
    }
}
#[test]
fn group_and_row_are_distinct() {
    assert!(command_detail("命令执行失败（退出代码 1） cargo test"));
    assert!(command_detail("命令已中断 cargo test"));
    assert!(!command_detail("正在运行 3 条命令"));
    assert_eq!(command_count("已运行 5 条命令"), Some(5));
    assert_eq!(command_count("已运行一条命令"), Some(1));
    assert_eq!(command_count("已运行 cargo test"), None);
    assert!(command_detail("已运行 cargo test"));
    assert!(command_detail("已在 1s 内运行 cargo test"));
}

// Chromium omits the decorative bolt from UIA. The text inset changes
// from ordinary padding to padding plus the icon and gap, scaled with height.
fn leading_icon(button: RECT, text: RECT) -> Option<bool> {
    let h = button.bottom - button.top;
    let inset = text.left - button.left;
    if h <= 0
        || inset < 0
        || inset > h * 2
        || text.top < button.top
        || text.bottom > button.bottom
        || text.right > button.right
        || text.right <= text.left
    {
        return None;
    }
    Some(inset * 3 >= h * 2)
}
#[test]
fn fast_icon_inset() {
    for k in [1, 2, 3] {
        let b = RECT {
            left: 0,
            top: 0,
            right: 215 * k,
            bottom: 42 * k,
        };
        let t = RECT {
            left: 40 * k,
            top: 7 * k,
            right: 158 * k,
            bottom: 34 * k,
        };
        assert_eq!(leading_icon(b, t), Some(true));
        assert_eq!(leading_icon(b, RECT { left: 12 * k, ..t }), Some(false));
        assert_eq!(leading_icon(b, RECT::default()), None);
    }
}

/// Status of our own interactive session only. Do not switch desktops.
pub fn session_locked() -> Option<bool> {
    use windows::Win32::System::RemoteDesktop::*;
    unsafe {
        let mut ptr = windows::core::PWSTR::null();
        let mut size = 0;
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut ptr,
            &mut size,
        )
        .ok()?;
        if ptr.is_null() {
            return None;
        }
        let state = if size as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let info = &*ptr.0.cast::<WTSINFOEXW>();
            match (info.Level, info.Data.WTSInfoExLevel1.SessionFlags as u32) {
                (1, WTS_SESSIONSTATE_LOCK) => Some(true),
                (1, WTS_SESSIONSTATE_UNLOCK) => Some(false),
                _ => None,
            }
        } else {
            None
        };
        WTSFreeMemory(ptr.0.cast());
        state
    }
}

#[path = "display_power.rs"]
pub mod display_power;
pub fn background_input() -> bool {
    display_power::off() == Some(true) || session_locked() == Some(true)
}
