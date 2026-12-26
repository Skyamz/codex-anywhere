use super::*;
use windows::core::BSTR;
#[path = "sidebar.rs"]
mod sidebar;
pub use sidebar::sidebar;

#[derive(Clone, PartialEq, Debug)]
pub struct Target {
    pid: u32,
    hwnd: String,
    title: String,
    question: String,
}
pub fn target(report: &Value) -> Option<Target> {
    let r = &report["windows"][0];
    let d = &r["uia"];
    if d["documents"] != 1 {
        return None;
    }
    Some(Target {
        pid: r["pid"].as_u64()? as _,
        hwnd: r["hwnd"].as_str()?.into(),
        title: d["title"].as_str()?.into(),
        question: d["turn"]["question"].as_str()?.into(),
    })
}
type Checked<T> = std::result::Result<T, &'static str>;
pub fn sync_text(s: &str) -> String {
    normalize(s).trim_end_matches('\n').to_owned()
}
// Chromium activates its window on SetValue. Automatic writes are only
// allowed after the user has already switched to that exact window.
impl Target {
    pub fn same_window(&self, other:&Self)->bool {self.pid==other.pid && self.hwnd==other.hwnd}
    pub fn conversation(&self)->&str {&self.title}
    pub fn same_session(&self, other: &Self) -> bool {
        !self.title.is_empty()
            && self.hwnd == other.hwnd
            && self.pid == other.pid
            && self.title == other.title
    }
    pub fn switched(&self, title: String, question: String) -> Self {
        Self { title, question, ..self.clone() }
    }
    pub fn foreground(&self) -> bool {
        unsafe { self.hwnd == format!("{:p}", GetForegroundWindow().0) }
    }
}
fn can_write(active: usize, client: usize, explicit_owner: usize) -> bool {
    active != 0 && (active == client || active == explicit_owner)
}
unsafe fn guarded<T>(owner: usize, client: HWND, op: impl FnOnce() -> Checked<T>) -> Checked<T> {
    if !can_write(GetForegroundWindow().0 as usize, client.0 as usize, owner) {
        return Err("窗口已切换，已暂停写入");
    }
    op()
}
#[test]
fn focus_policy() {
    assert!(!can_write(1, 2, 0));
    assert!(can_write(2, 2, 0));
    assert!(can_write(1, 2, 1));
    assert!(!can_write(3, 2, 1));
    assert!(!can_write(0, 2, 0));
}
pub fn submit(
    owner: usize,
    expected: Target,
    text: &str,
    send: bool,
    base: Option<&str>,
) -> Checked<()> {
    submit_with_files(owner, expected, text, send, base, &[])
}
pub fn submit_with_files(
    owner: usize,
    expected: Target,
    text: &str,
    send: bool,
    base: Option<&str>,
    files: &[String],
) -> Checked<()> {
    if send && text.trim().is_empty() && files.is_empty() {
        return Err("请输入指令");
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| "无法启动 UIA")?;
        let result = deliver(
            Access::Desktop(owner),
            &expected,
            text,
            send,
            base,
            files,
            None,
        );
        CoUninitialize();
        result
    }
}
fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}
fn draft_matches(existing: &str, base: Option<&str>) -> bool {
    match base {
        Some(expected) => sync_text(existing) == sync_text(expected),
        None => blank(existing),
    }
}
fn blank(s: &str) -> bool {
    matches!(normalize(s).as_str(), "" | "\n")
}
const CHANGED: &str = "对话已变化，请核对后再发送";
const UNAVAILABLE: &str = "请打开 Codex 对话并保持输入框可见";
const CHECK: &str = "未通过发送前核对，请检查 Codex 输入框和附件";
pub const UNCONFIRMED: &str = "已点击发送，暂未确认接收，请先核对聊天记录，勿重复发送";
const DRAFT_CHECK: &str = "草稿同步未确认，手机输入仍保留";
unsafe fn verify(u: &IUIAutomation, h: HWND, t: &Target, send: bool) -> Checked<Value> {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid != t.pid || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
        return Err(CHANGED);
    }
    let d = inspect(u, h, true).map_err(|_| UNAVAILABLE)?;
    if d["documents"] != 1 || d["title"] != t.title || d["turn"]["question"] != t.question {
        return Err(CHANGED);
    }
    if send && responding(&d) {
        return Err("Codex 正在回复，请稍后发送");
    }
    Ok(d)
}
unsafe fn controls(
    wanted: &str,
    u: &IUIAutomation,
    h: HWND,
) -> Checked<(IUIAutomationValuePattern, Option<IUIAutomationElement>)> {
    let root = u.ElementFromHandle(h).map_err(|_| UNAVAILABLE)?;
    let cache = u.CreateCacheRequest().map_err(|_| UNAVAILABLE)?;
    for p in [
        UIA_ClassNamePropertyId,
        UIA_ControlTypePropertyId,
        UIA_NamePropertyId,
        UIA_IsOffscreenPropertyId,
    ] {
        cache.AddProperty(p).map_err(|_| UNAVAILABLE)?
    }
    let all = root
        .FindAllBuildCache(
            TreeScope_Subtree,
            &u.CreateTrueCondition().map_err(|_| UNAVAILABLE)?,
            &cache,
        )
        .map_err(|_| UNAVAILABLE)?;
    let mut edit = None;
    let mut send = None;
    for i in 0..all.Length().map_err(|_| UNAVAILABLE)? {
        let e = all.GetElement(i).map_err(|_| UNAVAILABLE)?;
        if e.CachedIsOffscreen().map_err(|_| UNAVAILABLE)?.as_bool() {
            continue;
        }
        let ty = e.CachedControlType().map_err(|_| UNAVAILABLE)?;
        if ty == UIA_EditControlTypeId
            && composer(
                &e.CachedClassName().map_err(|_| UNAVAILABLE)?.to_string(),
                &e.CachedName().map_err(|_| UNAVAILABLE)?.to_string(),
            )
        {
            if edit.is_some() {
                return Err("发现多个输入框，已取消发送");
            }
            edit = Some(
                e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .map_err(|_| UNAVAILABLE)?,
            );
        } else if ty == UIA_ButtonControlTypeId && edit.is_some() {
            match action(&e.CachedName().map_err(|_| UNAVAILABLE)?.to_string()) {
                Some(kind) if kind == wanted => {
                    if send.is_some() {
                        return Err("操作按钮不唯一");
                    }
                    send = Some(e)
                }
                _ => (),
            }
        }
    }
    Ok((edit.ok_or(UNAVAILABLE)?, send))
}
fn stops(d: &Value) -> impl Iterator<Item = &Value> {
    d["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["action"] == "stop" && x["offscreen"] == false && x["composer"] != false)
}
pub fn responding(d: &Value) -> bool {
    stops(d).next().is_some()
}
fn can_interrupt(d: &Value) -> bool {
    let mut buttons = stops(d);
    buttons
        .next()
        .is_some_and(|b| b["enabled"] == true && b["invoke"] == true)
        && buttons.next().is_none()
}
#[test]
fn stop_requires_unique_enabled_composer_button() {
    let b = json!({"action":"stop","offscreen":false,"enabled":true,"invoke":true,"composer":true});
    let mut d = json!({"actions":[b]});
    assert!(can_interrupt(&d));
    for (key, val) in [
        ("enabled", false),
        ("invoke", false),
        ("composer", false),
        ("offscreen", true),
    ] {
        d["actions"][0] = b.clone();
        d["actions"][0][key] = json!(val);
        assert!(!can_interrupt(&d));
    }
    assert!(!responding(&d));
    assert!(!can_interrupt(&json!({"actions":[b,b]})));
    assert!(!responding(
        &json!({"actions":[{"action":"send","offscreen":false}]})
    ));
}
#[test]
#[ignore = "requires Codex to be generating in a visible conversation"]
fn live_stop_preflight_read_only() {
    let report = super::live();
    let t = target(&report).expect("active Codex conversation");
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        {
            let u: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
            let h = handles(None)
                .unwrap()
                .into_iter()
                .find(|h| format!("{:p}", h.0) == t.hwnd)
                .unwrap();
            assert!(desktop(&path(t.pid).unwrap()));
            let (_, button) = controls("stop", &u, h).unwrap();
            let btn = button.expect("visible stop button after composer");
            assert!(can_interrupt(&verify(&u, h, &t, false).unwrap()));
            let _pattern = btn
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .unwrap();
            assert!(!btn.CurrentIsOffscreen().unwrap().as_bool());
            assert!(btn.CurrentIsEnabled().unwrap().as_bool());
            assert_eq!(
                action(&btn.CurrentName().unwrap().to_string()),
                Some("stop")
            );
        }
        CoUninitialize();
    }
}
#[derive(Clone, Copy)]
enum Access<'a> {
    Desktop(usize),
    Paired(&'a dyn Fn() -> bool),
    Mobile(&'a dyn Fn() -> bool, bool),
}
impl Access<'_> {
    unsafe fn apply<T>(&self, h: HWND, op: impl FnOnce() -> Checked<T>) -> Checked<T> {
        match self {
            Self::Desktop(owner) => guarded(*owner, h, op),
            Self::Paired(active) | Self::Mobile(active, _) => {
                // Paired commands only use the verified UIA element, never global
                // keyboard/mouse input. Do not act after closing or pausing.
                if !active() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                    return Err("远程已关闭或 Codex 不可见");
                }
                op()
            }
        }
    }
}
pub fn paired_command(t: Target, text: Option<&str>, active: &dyn Fn() -> bool) -> Checked<()> {
    paired_attachment(t, text, active, &[])
}
pub fn paired_attachment(
    t: Target,
    text: Option<&str>,
    active: &dyn Fn() -> bool,
    files: &[String],
) -> Checked<()> {
    if !active() {
        return Err("远程已关闭");
    }
    let access = Access::Paired(active);
    let Some(text) = text else {
        return interrupt_with(access, t);
    };
    if (text.trim().is_empty() && files.is_empty()) || text.len() > 16000 || text.contains('\0') {
        return Err("指令无效");
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| UNAVAILABLE)?;
        let result = deliver(access, &t, text, true, Some(""), files, None);
        CoUninitialize();
        result
    }
}
pub fn mobile_edit(
    t: Target,
    text: &str,
    base: &str,
    send: bool,
    files: &[String],
    goal: bool,
    active: &dyn Fn() -> bool,
    echo: Option<&str>,
) -> Checked<()> {
    if !active()
        || text.len() > 16000
        || text.contains('\0')
        || (send && text.trim().is_empty() && files.is_empty())
    {
        return Err("无法同步此草稿");
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| UNAVAILABLE)?;
        let r = deliver(
            Access::Mobile(active, goal),
            &t,
            text,
            send,
            Some(base),
            files,
            echo,
        );
        CoUninitialize();
        r
    }
}
pub fn interrupt(owner: usize, t: Target) -> Checked<()> {
    interrupt_with(Access::Desktop(owner), t)
}
fn check_goal(snapshot: &Value, access: Access<'_>) -> Checked<()> {
    if let Access::Mobile(_, expected) = access {
        if composer_actions::goal_draft(&snapshot["widget"]) != expected {
            return Err("Codex 目标模式已变化，未发送，请核对输入框");
        }
    }
    Ok(())
}
#[test]
fn mobile_goal_cannot_become_normal_text() {
    let goal = json!({"widget":{"chip":"明确目标"}});
    let plain = json!({"widget":{"goal":"进行中的目标"}});
    let request = Access::Mobile(&|| true, true);
    assert!(check_goal(&goal, request).is_ok());
    assert!(check_goal(&plain, request).is_err());
    assert!(check_goal(&goal, Access::Mobile(&|| true, false)).is_err());
}
unsafe fn check_remote(snapshot: &Value, access: Access<'_>) -> Checked<()> {
    check_goal(snapshot, access)?;
    if matches!(access, Access::Paired(_))
        && (snapshot["question_card"].is_object()
            || snapshot["away"] == true
            || snapshot["widget"]["chip"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
            || snapshot["widget"]["hint"]
                .as_str()
                .is_some_and(|s| !s.is_empty()))
    {
        return Err("请在电脑上处理目标模式或待确认问题");
    }
    Ok(())
}
fn interrupt_with(access: Access<'_>, t: Target) -> Checked<()> {
    const ENDED: &str = "未找到可用的停止按钮，回复可能已结束";
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| "无法启动 UIA")?;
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
            let (_, button) = controls("stop", &u, h)?;
            let btn = button.ok_or(ENDED)?;
            if !can_interrupt(&verify(&u, h, &t, false)?) {
                return Err(ENDED);
            }
            let invoke = btn
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .map_err(|_| ENDED)?;
            access.apply(h, || {
                if btn.CurrentIsOffscreen().map_err(|_| ENDED)?.as_bool()
                    || !btn.CurrentIsEnabled().map_err(|_| ENDED)?.as_bool()
                    || action(&btn.CurrentName().map_err(|_| ENDED)?.to_string()) != Some("stop")
                {
                    return Err(ENDED);
                }
                invoke.Invoke().map_err(|_| "停止结果不确定，请核对 Codex")
            })
        })();
        CoUninitialize();
        result
    }
}
fn same_files(actual: &Value, expected: &[String]) -> bool {
    let Some(files) = actual.as_array() else {
        return false;
    };
    if files.len() != expected.len() {
        return false;
    }
    let mut got: Vec<_> = files.iter().filter_map(Value::as_str).collect();
    let mut want: Vec<_> = expected.iter().map(String::as_str).collect();
    got.sort_unstable();
    want.sort_unstable();
    got == want
}
#[test]
fn file_picker_can_reorder_but_never_drop_or_duplicate() {
    let files = vec!["a".into(), "b".into()];
    assert!(same_files(&json!(["b", "a"]), &files));
    assert!(!same_files(&json!(["a", "a"]), &files));
    assert!(!same_files(&json!(["a"]), &files));
}
fn verified_base<'a>(
    base: Option<&'a str>,
    existing: &str,
    locked: bool,
    echo: Option<&'a str>,
) -> Option<&'a str> {
    if locked && base == Some("") && !blank(existing) && echo == Some(sync_text(existing).as_str())
    {
        echo
    } else {
        base
    }
}
#[test]
fn locked_previous_receipt_is_not_a_new_draft() {
    for (actual, locked, expect) in [
        ("sent\n", true, true),
        ("", true, true),
        ("edited", true, false),
        ("sent", false, false),
    ] {
        let base = verified_base(Some(""), actual, locked, Some("sent"));
        assert_eq!(draft_matches(actual, base), expect);
    }
    assert_eq!(
        verified_base(Some("other"), "sent", true, Some("sent")),
        Some("other")
    );
}
unsafe fn deliver(
    access: Access<'_>,
    t: &Target,
    text: &str,
    send: bool,
    base: Option<&str>,
    files: &[String],
    echo: Option<&str>,
) -> Checked<()> {
    let check = if send { CHECK } else { DRAFT_CHECK };
    let u: IUIAutomation =
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(|_| UNAVAILABLE)?;
    let h = handles(None)
        .map_err(|_| UNAVAILABLE)?
        .into_iter()
        .find(|h| format!("{:p}", h.0) == t.hwnd)
        .ok_or(CHANGED)?;
    if !desktop(&path(t.pid).map_err(|_| CHANGED)?) {
        return Err(CHANGED);
    }
    let locked = matches!(access, Access::Mobile(..)) && background_input();
    let (snapshot, editor, existing) = read_composer(locked, || {
        let snapshot = verify(&u, h, t, send)?;
        check_remote(&snapshot, access)?;
        let (editor, _) = controls("send", &u, h)?;
        let existing = normalize(&editor.CurrentValue().map_err(|_| UNAVAILABLE)?.to_string());
        Ok((snapshot, editor, existing))
    })?;
    if send && !same_files(&snapshot["files"], files) {
        return Err("附件已变化，请核对后再发送");
    }
    let message = normalize(text);
    let base = verified_base(base, &existing, locked, echo);
    if matches!(access, Access::Mobile(..))
        && (snapshot["question_card"].is_object()
            || (snapshot["away"] == true && files.is_empty())
            || !same_files(&snapshot["files"], files)
            || !draft_matches(&existing, base))
    {
        return Err("主机草稿或附件已变化，请确认后重试");
    }
    if matches!(access, Access::Paired(_)) && !blank(&existing) {
        return Err("桌面已有草稿，未覆盖");
    }
    if sync_text(&existing) != message {
        if !draft_matches(&existing, base) {
            return Err("两边草稿不一致，未覆盖");
        }
        access.apply(h, || {
            editor
                .SetValue(&BSTR::from(message.as_str()))
                .map_err(|_| "Codex 未接受输入")
        })?;
    }

    let mut waiting = "Codex 输入框尚未就绪，未点击发送";
    let attempts = if locked {
        80
    } else if send && !files.is_empty() {
        32
    } else {
        10
    };
    let started = std::time::Instant::now();
    let mut refreshed = false;
    let mut seen_text = false;
    for _ in 0..attempts {
        if locked && started.elapsed() > Duration::from_secs(6) {
            break;
        }
        thread::sleep(Duration::from_millis(70));
        let (field, button) = match controls("send", &u, h) {
            Err(UNAVAILABLE) if locked => continue,
            other => other?,
        };
        let actual = match field.CurrentValue() {
            Ok(value) => normalize(&value.to_string()),
            Err(_) if locked => continue,
            Err(_) => return Err(check),
        };
        // A remounted editor may lose the first write, or expose the value
        // before the page has registered it. Refresh text only, never Invoke.
        let ready = button
            .as_ref()
            .is_some_and(|b| b.CurrentIsEnabled().is_ok_and(|v| v.as_bool()));
        if locked
            && send
            && !refreshed
            && !ready
            && started.elapsed() >= Duration::from_millis(1800)
            && refreshable(&existing, &actual, &message, seen_text)
            && background_input()
        {
            refreshed = true;
            let now = verify(&u, h, t, true)?;
            check_remote(&now, access)?;
            if now["question_card"].is_object()
                || (now["away"] == true && files.is_empty())
                || !same_files(&now["files"], files)
            {
                return Err(CHANGED);
            }
            let (fresh, current) = controls("send", &u, h)?;
            let value = fresh.CurrentValue().map_err(|_| UNAVAILABLE)?.to_string();
            if normalize(&value) == actual
                && current.is_some_and(|b| b.CurrentIsEnabled().is_ok_and(|v| !v.as_bool()))
                && background_input()
            {
                access.apply(h, || {
                    fresh
                        .SetValue(&BSTR::from(message.as_str()))
                        .map_err(|_| "Codex 未接受输入")
                })?;
            }
            continue;
        }
        seen_text |= editor_matches(&actual, &message);
        if !editor_matches(&actual, &message) {
            // Chromium may briefly expose the previous draft after SetValue.
            // Wait only for our known baseline. Never rewrite a concurrent edit.
            if blank(&actual)
                || (matches!(access, Access::Mobile(..)) && draft_matches(&actual, base))
            {
                waiting = "Codex 尚未显示本次输入，未点击发送";
                continue;
            }
            return Err("Codex 输入与手机文字不同，未覆盖或发送");
        }
        if !send {
            if matches!(access, Access::Mobile(_, true)) {
                check_goal(&verify(&u, h, t, false)?, access)?;
            }
            return Ok(());
        }
        waiting = "尚未找到 Codex 发送按钮，未点击发送";
        if let Some(btn) = button {
            if !btn.CurrentIsEnabled().is_ok_and(|b| b.as_bool()) {
                waiting = "Codex 发送按钮尚不可用，未点击发送";
                continue;
            }
            let snapshot = verify(&u, h, t, send)?;
            check_remote(&snapshot, access)?;
            if matches!(access, Access::Mobile(..))
                && ((snapshot["away"] == true && files.is_empty())
                    || snapshot["question_card"].is_object())
            {
                return Err(CHANGED);
            }
            if send && !same_files(&snapshot["files"], files) {
                return Err("附件已变化，请核对后再发送");
            }
            // The accessibility tree can be replaced during verify. Obtain both
            // controls together again. Only observations are retried before Invoke.
            let (fresh, send_button) = match controls("send", &u, h) {
                Err(UNAVAILABLE) if locked => continue,
                other => other?,
            };
            let Some(btn) = send_button else { continue };
            let Ok(latest) = fresh.CurrentValue() else {
                continue;
            };
            if !editor_matches(&latest.to_string(), &message) {
                if blank(&latest.to_string()) || draft_matches(&latest.to_string(), base) {
                    continue;
                }
                return Err("发送前输入已变化，已保留电脑草稿");
            }
            if !btn.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                || !btn
                    .CurrentName()
                    .is_ok_and(|name| action(&name.to_string()) == Some("send"))
            {
                continue;
            }
            let Ok(invoke) =
                btn.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            else {
                waiting = "Codex 发送控件正在刷新，未点击发送";
                continue;
            };
            access.apply(h, || {
                invoke.Invoke().map_err(|_| {
                    if locked {
                        UNCONFIRMED
                    } else {
                        "发送结果不确定，请核对 Codex"
                    }
                })
            })?;
            if locked || (matches!(access, Access::Mobile(..)) && background_input()) {
                // Once invoked, only observe. Never replay an uncertain send.
                for _ in 0..10 {
                    thread::sleep(Duration::from_millis(110));
                    if let Ok(now) = inspect(&u, h, true) {
                        if acknowledged(&now, t, &message) {
                            return Ok(());
                        }
                    }
                }
                return Err(UNCONFIRMED);
            }
            return Ok(());
        }
    }
    Err(if send { waiting } else { check })
}
// Only repeat reads while Chromium replaces accessibility nodes.
fn read_composer<T>(background: bool, mut read: impl FnMut() -> Checked<T>) -> Checked<T> {
    for _ in 0..if background { 4 } else { 0 } {
        match read() {
            Err(UNAVAILABLE) => thread::sleep(Duration::from_millis(85)),
            result => return result,
        }
    }
    read()
}

#[test]
fn background_retries_only_transient_read_failures() {
    let mut reads = [Err(UNAVAILABLE), Err(CHANGED), Ok(())].into_iter();
    assert_eq!(read_composer(true, || reads.next().unwrap()), Err(CHANGED));
    assert_eq!(reads.next(), Some(Ok(())));
    assert_eq!(
        read_composer(false, || Err::<(), _>(UNAVAILABLE)),
        Err(UNAVAILABLE)
    );
}

fn refreshable(existing: &str, actual: &str, message: &str, seen_text: bool) -> bool {
    !message.trim().is_empty()
        && (editor_matches(actual, message) || (!seen_text && blank(existing) && blank(actual)))
}
#[test]
fn background_refresh_protects_external_and_cleared_drafts() {
    assert!(refreshable("", "", "hello", false));
    assert!(refreshable("", "hello\n", "hello", true));
    assert!(!refreshable("", "", "hello", true));
    assert!(!refreshable("prior", "", "hello", false));
    assert!(!refreshable("", "edited", "hello", false));
    assert!(!refreshable("", "", "", false));
}
fn editor_matches(actual: &str, message: &str) -> bool {
    let actual = normalize(actual);
    actual == message || actual.strip_suffix('\n') == Some(message)
}
#[test]
fn composer_synthetic_newline_can_change_during_verification() {
    for actual in ["正文", "正文\n", "正文\r\n"] {
        assert!(editor_matches(actual, "正文"));
    }
    for actual in ["正文 ", "正文\n\n", "正文2", ""] {
        assert!(!editor_matches(actual, "正文"));
    }
}
fn acknowledged(now: &Value, t: &Target, message: &str) -> bool {
    if now["documents"] != 1 || now["title"] != t.title {
        return false;
    }
    if responding(now) {
        return true;
    }
    let Some(q) = now["turn"]["question"].as_str() else {
        return false;
    };
    q != t.question
        && sync_text(q) == sync_text(message)
        && now["draft"].as_str().is_some_and(blank)
        && now["files"].as_array().is_some_and(Vec::is_empty)
}
#[test]
fn locked_ack_requires_matching_conversation_and_submission() {
    let t = Target {
        pid: 1,
        hwnd: "1".into(),
        title: "a".into(),
        question: "old".into(),
    };
    let mut now =
        json!({"documents":1,"title":"a","turn":{"question":"old"},"draft":"","files":[]});
    assert!(!acknowledged(&now, &t, "new"));
    now["turn"]["question"] = json!("new");
    assert!(acknowledged(&now, &t, "new"));
    now["title"] = json!("b");
    assert!(!acknowledged(&now, &t, "new"));
}
#[test]
fn mobile_draft_line_endings() {
    assert!(draft_matches("\n", Some("\n")));
    assert!(draft_matches("\n", Some("")));
    assert!(draft_matches(
        "第一行\r\n第二行\n",
        Some("第一行\n第二行\n")
    ));
    assert!(!draft_matches("第一行 第二行", Some("第一行\n第二行")));
    assert!(!draft_matches("新输入", Some("\n")));
    assert!(!draft_matches("新输入 ", Some("新输入")));
}
#[test]
fn drafts() {
    assert!(blank("\n"));
    assert!(!blank(" "));
    assert!(!blank("已有草稿"));
    assert_eq!(normalize("中\r\n文"), "中\n文")
}
#[path = "attachments.rs"]
pub mod attachments;
#[path = "changes.rs"]
pub mod changes;
#[path = "models.rs"]
pub mod models;

#[path = "questions.rs"]
pub mod questions;

#[path = "add_menu.rs"]
pub mod add_menu;

#[path = "composer_actions.rs"]
pub mod composer_actions;
