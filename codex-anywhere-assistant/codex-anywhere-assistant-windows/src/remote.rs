use super::*;
#[path = "android.rs"]
mod android;
#[path = "outbox.rs"]
mod outbox;
#[path = "pair_window.rs"]
mod pair_window;
#[path = "receipt.rs"]
mod receipt;
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::json;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::sync::oneshot;
pub const NOTICE: u32 = WM_APP + 181;
pub const ACTION: u32 = WM_APP + 182;
static SESSION: Mutex<Option<Arc<Session>>> = Mutex::new(None);
struct Job {
    rev: u64,
    generation: String,
    text: Option<String>,
    op: String,
    args: Value,
    result: oneshot::Sender<std::result::Result<Value, &'static str>>,
}
impl Snapshot {
    // Reply streaming and the goal clock advance rev without changing the composer.
    fn accepts(&self, op: &str, args: &Value, rev: u64) -> bool {
        if self.rev == rev || (op == "stop" && self.body["running"] == true) {
            return true;
        }
        if self.body["extended"] == true && rev > 0 && rev < self.rev {
            // Progress can advance the revision. Both callers still check the target nonce.
            if op == "threads" || (op == "switch_thread" && args["from"].is_string()
                && args["from"] == self.body["title"]) {
                return true;
            }
            if op == "answer"
                && args["expected"].is_object()
                && args["expected"] == self.body["question"]
            {
                return true;
            }
            if op == "commands"
                && args["label"].is_string()
                && android::command_matches(&self.body, args)
            {
                return true;
            }
        }
        self.body["extended"] == true
            && (self.goal_since..self.rev).contains(&rev)
            && (android::select_goal(op, args)
                || op == "goal"
                || (matches!(op, "models" | "model" | "level" | "fast")
                    && (self.body["displayOff"] == true || self.body["locked"] == true)
                    && self.body["running"] == false
                    && !self.body["question"].is_object())
                || (matches!(op, "draft" | "send")
                    && (android::goal_mode(&self.body)
                        || ((self.body["locked"] == true || self.body["displayOff"] == true)
                            && self.body["running"] == false
                            && self.body["blocked"] == false
                            && args["base"].is_string()
                            && args["base"] == self.body["draft"]))))
    }
}
struct PhoneDraft {
    target: Target,
    desktop: String,
    text: String,
}
impl Snapshot {
    fn desktop_base(&self) -> Option<&str> {
        if let Some(d) = &self.buffer {
            if self.target.as_ref() != Some(&d.target)
                || self.body["draft"].as_str() != Some(d.text.as_str())
            {
                return None;
            }
            return Some(&d.desktop);
        }
        self.body["draft"].as_str()
    }
    fn overlay(&mut self, t: &Target, v: &mut Value) {
        if let Some(d) = &self.buffer {
            if &d.target != t
                || v["running"] == true
                || v["draft"].as_str().is_some_and(|x| x != d.desktop)
            {
                self.buffer = None;
            } else if v["draft"].is_string() {
                v["draft"] = json!(d.text);
                v["phoneDraft"] = json!(true);
            }
        }
    }
    fn buffer_draft(&mut self, args: &Value) -> std::result::Result<(), &'static str> {
        let t = self.target.clone().ok_or("等待桌面同步")?;
        let base = args["base"].as_str().ok_or("缺少草稿基线")?;
        let text = args["text"].as_str().ok_or("缺少草稿")?;
        if text.len() > 16000 || text.contains('\0') {
            return Err("草稿过长或格式不支持");
        }
        if self.body["blocked"] == true
            || self.body["running"] == true
            || self.body["draft"].as_str() != Some(sync_text(base).as_str())
        {
            return Err("电脑输入已变化，请核对草稿");
        }
        let desktop = self.desktop_base().ok_or("电脑草稿已变化")?.to_owned();
        let text = sync_text(text);
        self.buffer = if desktop == text {
            None
        } else {
            Some(PhoneDraft {
                target: t,
                desktop,
                text: text.clone(),
            })
        };
        self.body["draft"] = json!(text);
        if self.buffer.is_some() {
            self.body["phoneDraft"] = json!(true);
        } else {
            self.body.as_object_mut().unwrap().remove("phoneDraft");
        }
        self.rev += 1;
        self.goal_since = self.rev;
        Ok(())
    }
}
struct Snapshot {
    buffer: Option<PhoneDraft>,
    goal_since: u64,
    #[cfg(test)]
    demo_turn: u64,
    rev: u64,
    body: Value,
    target: Option<Target>,
    at: Instant,
    nonce: String,
}
struct Session {
    last_read: Mutex<Option<Instant>>,
    android: AtomicBool,
    receipt: Mutex<Option<receipt::Receipt>>,
    media: Mutex<android::Media>,
    staged: Mutex<Option<android::Staged>>,
    outbox: Mutex<outbox::Outbox>,
    owner: usize,
    bound: Option<Mutex<Target>>,
    parked: Mutex<std::collections::HashMap<String,outbox::Outbox>>,
    sidebar: AtomicBool,
    secret: String,
    live: AtomicBool,
    snapshot: Mutex<Snapshot>,
    job: Mutex<Option<Job>>,
    child: Mutex<Option<Child>>,
    pair: Mutex<Option<Arc<pair_window::Pairing>>>,
    desktop: Mutex<Option<String>>,
    error: Mutex<String>,
    busy: AtomicBool,
}
fn token() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("Windows RNG");
    b.iter().map(|v| format!("{v:02x}")).collect()
}
fn current() -> Option<Arc<Session>> {
    SESSION.lock().unwrap().clone()
}
pub fn active() -> bool {
    current().is_some_and(|s| s.live.load(Ordering::SeqCst))
}
impl Session {
    fn new(owner: usize, bound: Option<Target>) -> Arc<Self> {
        #[cfg(test)]
        let demo = bound.is_none();
        #[cfg(not(test))]
        assert!(
            bound.is_some(),
            "remote sharing requires a Codex conversation"
        );
        Arc::new(Self {
            android: AtomicBool::new(false),
            receipt: Default::default(),
            media: Default::default(),
            staged: Default::default(),
            outbox: Default::default(),
            owner,
            bound: bound.map(Mutex::new),
            parked: Default::default(),
            sidebar: AtomicBool::new(false),
            secret: token(),
            live: AtomicBool::new(true),
            snapshot: Mutex::new(Snapshot {
                buffer: None,
                goal_since: 1,
                #[cfg(test)]
                demo_turn: 0,
                rev: 1,
                #[cfg(not(test))]
                body: Value::Null,
                #[cfg(test)]
                body: if demo {
                    json!({"demo":true,"title":"连接测试","turns":[{"q":"这是真实对话吗？","a":"这是模拟会话，不会读取或操作桌面。"}],"running":false})
                } else {
                    Value::Null
                },
                target: None,
                at: Instant::now(),
                nonce: token(),
            }),
            job: Mutex::new(None),
            child: Mutex::new(None),
            pair: Mutex::new(None),
            desktop: Mutex::new(None),
            error: Mutex::new(String::new()),
            last_read: Mutex::new(None),
            busy: AtomicBool::new(false),
        })
    }
    fn connection_label(&self) -> &'static str {
        match *self.last_read.lock().unwrap() {
            None => "等待客户端扫码或粘贴链接",
            Some(at) if at.elapsed() < Duration::from_secs(12) => "客户端正在同步",
            Some(_) => "同步暂停，等待客户端重新连接",
        }
    }
    fn notify(&self, msg: u32) {
        if self.owner != 0 {
            unsafe {
                let _ = PostMessageW(HWND(self.owner as _), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
    fn end(&self, why: &str) {
        if !self.live.swap(false, Ordering::SeqCst) {
            return;
        }
        *self.error.lock().unwrap() = why.into();
        self.job.lock().unwrap().take();
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.notify(NOTICE);
    }
    fn allowed(&self, h: &HeaderMap) -> bool {
        let expected = format!("Bearer {}", self.secret);
        self.live.load(Ordering::SeqCst)
            && h.get(header::AUTHORIZATION)
                .is_some_and(|v| bool::from(v.as_bytes().ct_eq(expected.as_bytes())))
    }
    fn record(&self, target: Option<Target>, mut data: Value) {
        let mut snap = self.snapshot.lock().unwrap();
        if let Some(t) = &target {
            if data["extended"] == true {
                data["locked"] = json!(codex_anywhere::probe::session_locked());
                data["displayOff"] = json!(codex_anywhere::probe::display_power::off());
                snap.overlay(t, &mut data);
            }
        }
        if data["running"] == true {
            self.outbox.lock().unwrap().running();
        }
        if snap.target != target || snap.body["running"] != data["running"] {
            snap.nonce = token();
        }
        if snap.body != data || snap.target != target {
            snap.rev += 1;
            if snap.target != target
                || !android::same_goal_context(&snap.body, &data)
                || ["model", "fast", "locked", "displayOff", "phoneDraft"]
                    .iter()
                    .any(|k| snap.body[*k] != data[*k])
            {
                snap.goal_since = snap.rev;
            }
            snap.body = data;
            snap.target = target;
        }
        snap.at = Instant::now();
    }
}
pub fn stop() {
    pair_window::close();
    let old = SESSION.lock().unwrap().take();
    if let Some(s) = old {
        s.end("");
    }
}
pub fn mirror_draft(v: &Value) -> Option<String> {
    let raw = sync_text(v["windows"][0]["uia"]["draft"].as_str()?);
    if !raw.is_empty() {
        if let Some(s) = current() {
            if target(v).is_some_and(|t| s.bound.as_ref().is_some_and(|b| b.lock().unwrap().same_session(&t)))
                && s.receipt
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(receipt::Receipt::echo)
                    == Some(raw.as_str())
                && codex_anywhere::probe::background_input()
            {
                return Some(String::new());
            }
        }
    }
    Some(raw)
}
pub fn publish(v: &Value, records: &[Value]) {
    let Some(s) = current() else { return };
    publish_to(&s, v, records);
}
fn publish_to(s: &Session, v: &Value, records: &[Value]) {
    let Some(bound) = &s.bound else { return };
    if !s.live.load(Ordering::SeqCst) {
        return;
    }
    let u = &v["windows"][0]["uia"];
    if PAUSED.load(Ordering::SeqCst) {
        s.end("同步暂停，远程已关闭");
        return;
    }
    let Some(t) = target(v) else {
        s.record(None, Value::Null);
        return;
    };
    let prior=bound.lock().unwrap().clone();
    if !prior.same_session(&t) {
        if !s.android.load(Ordering::SeqCst) || !s.sidebar.load(Ordering::SeqCst) || !prior.same_window(&t) {
            s.end("Codex 对话已切换，远程已关闭");
            return;
        }
        if t.conversation().trim().is_empty() || t.conversation()=="Codex" || s.busy.load(Ordering::SeqCst) {
            s.record(None,Value::Null);
            return;
        }
        if android::rebind(s,&prior,t.clone()).is_err(){return}
    }
    if s.android.load(Ordering::SeqCst) {
        let mut view = android::view(s, u, records);
        view["sidebar"] = json!(s.sidebar.load(Ordering::SeqCst));
        if view["sidebar"]==true { view["activeRows"]=u["activeRows"].clone(); }
        view["quota"]=crate::quota::current(u["title"].as_str().unwrap_or_default());
        android::composer_state(s, &t, u, &mut view);
        {
            let mut slot = s.receipt.lock().unwrap();
            if let Some(r) = slot.as_mut() {
                if !r.refresh(&mut view, codex_anywhere::probe::background_input()) {
                    *slot = None;
                }
            }
        }
        s.record(Some(t), view);
        return;
    }
    // Only the visible session's textual messages, never paths, cached files or drafts.
    let turns: Vec<_> = records
        .iter()
        .rev()
        .take(30)
        .filter(|r| r["record_title"] == u["title"])
        .map(|r| json!({"q":r["question"],"a":r["reply"],"headers":r["headers"],"headings":r["headings"]}))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    s.record(Some(t),json!({"title":u["title"],"turns":turns,"running":responding(u),
        "blocked":u["question_card"].is_object() || u["away"]==true || u["files"].as_array().is_some_and(|v|!v.is_empty()) || !u["draft"].as_str().is_some_and(|d|d.trim().is_empty()) || u["widget"]["chip"].as_str().is_some_and(|s|!s.is_empty())}));
}
fn fail(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"error":msg}))).into_response()
}
// Bounded, local diagnostics. Include only operation codes and static errors,
// never submitted text, links, credentials, model names, paths or attachment bytes.
fn operation_log(
    op: &str,
    upload: bool,
    started: Instant,
    result: &std::result::Result<Value, &'static str>,
) {
    if cfg!(test) || !matches!(op, "send" | "models" | "model" | "level" | "fast" | "switch_thread") {
        return;
    }
    use std::io::Write;
    let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let p = std::path::PathBuf::from(dir).join("codex-anywhere/operations.jsonl");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    if p.metadata().is_ok_and(|m| m.len() > 262144) {
        options.truncate(true);
    } else {
        options.append(true);
    }
    if let Ok(mut f) = options.open(p) {
        let row = json!({"v":env!("CARGO_PKG_VERSION"),"time":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),"displayOff":codex_anywhere::probe::display_power::off(),"locked":codex_anywhere::probe::session_locked(),"op":op,"upload":upload,"ms":started.elapsed().as_millis(),"error":result.as_ref().err()});
        let _ = writeln!(f, "{row}");
    }
}
async fn api(
    State(s): State<Arc<Session>>,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Response {
    if !s.allowed(&headers) {
        return fail(StatusCode::UNAUTHORIZED, "配对失效，请重新扫码");
    }
    let op = data["op"].as_str().unwrap_or("");
    let rev = data["rev"].as_u64().unwrap_or(0);
    let extended = s.android.load(Ordering::SeqCst);
    if extended && op == "media" {
        let id = data["id"].as_str().unwrap_or("").to_owned();
        let raw = data["raw"] == true;
        return tokio::task::spawn_blocking(move || android::media(&s, &id, raw))
            .await
            .unwrap_or_else(|_| fail(StatusCode::SERVICE_UNAVAILABLE, "文件读取失败"));
    }
    if matches!(op,"threads"|"switch_thread") && (!extended || !s.sidebar.load(Ordering::SeqCst)) {
        return fail(StatusCode::FORBIDDEN, "主机未授权切换对话，请重新开启共享并允许访问侧栏");
    }
    let tool = extended && android::tool(op);
    let upload = extended && android::has_upload(&data["args"]);
    let generation;
    {
        let mut snap = s.snapshot.lock().unwrap();
        if snap.body.is_null() || s.bound.is_some() && snap.at.elapsed() > Duration::from_secs(8) {
            return fail(StatusCode::SERVICE_UNAVAILABLE, "等待桌面同步");
        }
        if op == "read" {
            *s.last_read.lock().unwrap() = Some(Instant::now());
            let mut output = json!({"rev":snap.rev,"nonce":snap.nonce,"state":if rev==snap.rev{&Value::Null}else{&snap.body}});
            if extended {
                output["outbox"] = s.outbox.lock().unwrap().view();
            }
            return Json(output).into_response();
        }
        if extended && matches!(op, "queue" | "unqueue") {
            return outbox::edit(&s, &mut snap, &data);
        }
        if extended && matches!(op, "send" | "draft") && s.outbox.lock().unwrap().pending() {
            return fail(StatusCode::CONFLICT, "主机仍有待发消息，请刷新队列");
        }
        if (!tool && !matches!(op, "send" | "stop"))
            || (op == "send"
                && !data["text"].as_str().is_some_and(|x| {
                    (upload || !x.trim().is_empty()) && x.len() <= 16000 && !x.contains('\0')
                }))
        {
            return fail(StatusCode::BAD_REQUEST, "请求无效或文字过长");
        }
        if tool
            && snap.body["running"] == true
            && !matches!(op, "answer" | "goal" | "tools" | "commands" | "threads" | "switch_thread")
            && !android::select_goal(op, &data["args"])
            && !(op == "tool"
                && matches!(
                    data["args"]["value"]["shortcut"].as_str(),
                    Some("plan" | "draw")
                ))
        {
            return fail(StatusCode::CONFLICT, "Codex 正在回复，请完成后再操作");
        }
        if extended
            && android::select_goal(op, &data["args"])
            && (snap.body["question"].is_object() || s.outbox.lock().unwrap().pending())
        {
            return fail(
                StatusCode::CONFLICT,
                "请先处理待回答的问题或待发消息，再设置目标",
            );
        }
        if data["nonce"] != snap.nonce
            || !snap.accepts(op, &data["args"], rev)
            || (!tool && (snap.body["running"] == true) != (op == "stop"))
            || (op == "send" && snap.body["blocked"] == true)
            || s.busy.swap(true, Ordering::SeqCst)
        {
            return fail(StatusCode::CONFLICT, "状态已变化，请刷新后确认");
        }
        snap.nonce = token();
        if extended
            && op == "draft"
            && (snap.body["locked"] == true
                || snap.body["displayOff"] == true
                || codex_anywhere::probe::background_input())
            && snap.target.is_some()
        {
            let result = snap.buffer_draft(&data["args"]);
            s.busy.store(false, Ordering::SeqCst);
            return match result {
                Ok(()) => Json(json!({"ok":true,"result":{"buffered":true}})).into_response(),
                Err(e) => fail(StatusCode::CONFLICT, e),
            };
        }
        generation = snap.nonce.clone();
    }
    execute(s, op, &data, rev, generation, extended).await
}
async fn execute(
    s: Arc<Session>,
    op: &str,
    data: &Value,
    rev: u64,
    generation: String,
    extended: bool,
) -> Response {
    let text = data["text"]
        .as_str()
        .map(str::to_owned)
        .filter(|_| op == "send");
    #[cfg(test)]
    if s.bound.is_none() {
        let mut snap = s.snapshot.lock().unwrap();
        if extended && android::tool(op) {
            if snap.body["running"] == true && !android::select_goal(op, &data["args"]) {
                s.busy.store(false, Ordering::SeqCst);
                return fail(StatusCode::CONFLICT, "演示正在生成，请稍后操作");
            }
            snap.rev += 1;
            snap.goal_since = snap.rev;
            let result = android::demo(&mut snap.body, op, &data["args"]);
            s.busy.store(false, Ordering::SeqCst);
            return Json(json!({"ok":true,"result":result})).into_response();
        }
        snap.rev += 1;
        if let Some(text) = text {
            if extended && data["args"]["attachments"].is_array() {
                let batch = android::batch_data(&data["args"]).unwrap();
                snap.body["receivedImages"] = json!(batch.len());
            }
            if extended {
                if android::goal_mode(&snap.body) {
                    snap.body["widget"]["goal"] = json!(format!("进行中的目标 · {text}"));
                    snap.body["widget"]["toggle"] = json!("暂停目标");
                    snap.body["widget"]["chip"] = json!("");
                    snap.body["widget"]["hint"] = json!("");
                }
                snap.body["draft"] = json!("");
            }
            let turns = snap.body["turns"].as_array_mut().unwrap();
            if turns.len() >= 30 {
                turns.remove(0);
            }
            turns.push(json!({"q":text,"a":"模拟回复中…"}));
            snap.body["running"] = json!(true);
            snap.demo_turn += 1;
            let at = snap.demo_turn;
            let cloned = s.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                let mut snap = cloned.snapshot.lock().unwrap();
                if snap.body["running"] == true && snap.demo_turn == at {
                    let last = snap.body["turns"]
                        .as_array_mut()
                        .unwrap()
                        .last_mut()
                        .unwrap();
                    last["a"] = json!("模拟回复已完成。手机和电脑之间的连接正常。");
                    snap.body["running"] = json!(false);
                    snap.rev += 1;
                }
            });
        } else {
            snap.body["running"] = json!(false);
            snap.body["turns"]
                .as_array_mut()
                .unwrap()
                .last_mut()
                .unwrap()["a"] = json!("模拟回复已停止");
        }
        s.busy.store(false, Ordering::SeqCst);
        return Json(json!({"ok":true,"result":Value::Null})).into_response();
    }
    let started = Instant::now();
    let result = {
        let (tx, rx) = oneshot::channel();
        *s.job.lock().unwrap() = Some(Job {
            generation,
            rev,
            text,
            op: op.into(),
            args: if extended {
                data["args"].clone()
            } else {
                Value::Null
            },
            result: tx,
        });
        s.notify(ACTION);
        match tokio::time::timeout(
            Duration::from_secs(if op == "history" {
                180
            } else if extended && op == "send" && android::has_upload(&data["args"]) {
                21
            } else {
                15
            }),
            rx,
        )
        .await
        {
            Ok(Ok(r)) => r,
            _ => {
                s.job.lock().unwrap().take();
                Err("桌面响应超时，请检查记录后再操作")
            }
        }
    };
    s.busy.store(false, Ordering::SeqCst);
    if extended {
        operation_log(op, android::has_upload(&data["args"]), started, &result);
    }
    match result {
        Ok(value) => Json(json!({"ok":true,"result":value})).into_response(),
        Err(e) => fail(StatusCode::CONFLICT, e),
    }
}
pub unsafe fn dispatch(h: HWND) {
    let Some(s) = current() else { return };
    let Some(job) = s.job.lock().unwrap().take() else {
        return;
    };
    let (target, desktop_base) = {
        let snap = s.snapshot.lock().unwrap();
        if snap.nonce == job.generation && snap.accepts(&job.op, &job.args, job.rev) {
            (snap.target.clone(), snap.desktop_base().map(str::to_owned))
        } else {
            (None, None)
        }
    };
    macro_rules! reject {
        ($reason:expr) => {{
            let _ = job.result.send(Err($reason));
            return;
        }};
    }
    let Some(t) = target else {
        reject!("对话内容已更新，请等待同步后再试");
    };
    if !s.live.load(Ordering::SeqCst) || PAUSED.load(Ordering::SeqCst) {
        reject!("共享已暂停或关闭");
    }
    if !s.bound.as_ref().is_some_and(|bound| bound.lock().unwrap().same_session(&t))
        || !TARGET
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|dest| dest.same_session(&t))
    {
        reject!("当前对话与配对时不同，请核对 Codex");
    }
    if menu::pending() {
        reject!("模型设置尚未同步，请稍后再试");
    }
    if job.op == "switch_thread" && (!input(h).is_empty() || CHOICE.load(Ordering::SeqCst)
        || question_panel::visible() || !images::files().is_empty()) {
        reject!("请先处理 Windows 助手中的草稿、附件或问题");
    }
    if job.text.is_some() || job.op == "draft" {
        if question_panel::visible() {
            reject!("请先回答当前问题");
        }
        if CHOICE.load(Ordering::SeqCst) {
            reject!("电脑助手有未处理的草稿冲突");
        }
        let local = sync_text(&input(h));
        if !local.is_empty()
            && !(s.android.load(Ordering::SeqCst) && desktop_base.as_deref() == Some(&local))
        {
            reject!("Windows 助手中有另一份草稿，未覆盖");
        }
        if !android::files_allowed(&s, &t, &images::files(), &job.op, &job.args) {
            reject!("电脑附件有变化，请核对后再发送");
        }
    }
    if WORKING.swap(true, Ordering::SeqCst) {
        reject!("电脑助手正在执行上一项操作");
    }
    AUTO.store(false, Ordering::SeqCst);
    SKIP.store(BUSY.load(Ordering::SeqCst), Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if !s.live.load(Ordering::SeqCst) || job.result.is_closed() {
                return Err("远程已关闭");
            }
            // Drain any refresh started before WORKING was set, so an old report cannot revoke the new binding.
            if job.op == "switch_thread" {
                let until = Instant::now() + Duration::from_secs(3);
                while BUSY.load(Ordering::SeqCst) {
                    if Instant::now() > until { return Err("正在同步电脑，请稍后切换"); }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
            if s.android.load(Ordering::SeqCst) {
                return android::perform(&s, t.clone(), &job);
            }
            codex_anywhere::probe::paired_command(t.clone(), job.text.as_deref(), &|| {
                s.live.load(Ordering::SeqCst)
                    && !PAUSED.load(Ordering::SeqCst)
                    && !job.result.is_closed()
            })
            .map(|_| Value::Null)
        }))
        .unwrap_or(Err("请核对 Codex"));
        if let Some(widget) = r
            .as_ref()
            .ok()
            .filter(|_| android::select_goal(&job.op, &job.args))
            .map(|v| &v["widget"])
            .filter(|w| w.is_object())
        {
            // Publish the verified chip before acknowledging the phone. Avoid an intervening
            // null snapshot and a 503 on its immediate follow-up read.
            let mut snap = s.snapshot.lock().unwrap();
            if snap.nonce == job.generation
                && snap.target.as_ref() == Some(&t)
                && !snap.body.is_null()
            {
                snap.body["widget"] = widget.clone();
                snap.rev += 1;
                snap.goal_since = snap.rev;
            } else {
                r = Err("会话已变化，请核对当前目标");
            }
        } else if r.is_ok()
            && !matches!(
                job.op.as_str(),
                "models" | "modes" | "tools" | "commands" | "history" | "threads"
            )
        {
            if matches!(job.op.as_str(), "send" | "draft") {
                s.snapshot.lock().unwrap().buffer = None;
            }
            s.record(None, Value::Null);
        }
        WORKING.store(false, Ordering::SeqCst);
        let _ = job.result.send(r);
    });
}
fn secure(mut r: Response) -> Response {
    for (key,value) in [("cache-control","no-store"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer"),("content-security-policy","default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src data:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")]{
        r.headers_mut().insert(key,value.parse().unwrap());
    }
    r
}
fn router(s: Arc<Session>) -> Router {
    api_router(s).route(
        "/",
        get(|| async { secure(Html(include_str!("mobile.html")).into_response()) }),
    )
}
fn api_router(s: Arc<Session>) -> Router {
    let limit = if s.android.load(Ordering::SeqCst) {
        18 * 1024 * 1024
    } else {
        20000
    };
    Router::new()
        .route("/api", post(api))
        .layer(DefaultBodyLimit::max(limit))
        .layer(axum::middleware::map_response(|r: Response| async {
            secure(r)
        }))
        .with_state(s)
}
fn tunnel_url(line: &str) -> Option<String> {
    let host = line
        .split_once("https://")?
        .1
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '.'))
        .next()?;
    let name = host.strip_suffix(".trycloudflare.com")?;
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return None;
    }
    Some(format!("https://{host}"))
}
#[derive(Clone, Copy, PartialEq)]
enum Route {
    Lan,
    Desktop,
    Tail,
    Android,
    Quick,
    Named,
}
fn hostname(text: &str) -> bool {
    text.len() <= 253
        && text.contains('.')
        && text.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
fn named_config() -> std::result::Result<(String, std::path::PathBuf), &'static str> {
    let dir =
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("未找到本地应用目录")?)
            .join("codex-anywhere")
            .join("remote");
    let host = std::fs::read_to_string(dir.join("hostname.txt"))
        .map_err(|_| "请先按说明配置 Cloudflare 固定域名和专用隧道令牌文件。")?;
    let host = host.trim_start_matches('\u{feff}').trim();
    let path = dir.join("tunnel.token");
    if !hostname(host) || !path.is_file() {
        return Err("请检查 hostname.txt 与 tunnel.token 文件");
    }
    Ok((format!("https://{host}"), path))
}
fn launch(
    s: &Arc<Session>,
    local: &str,
    route: Route,
) -> std::result::Result<String, &'static str> {
    let exe = std::env::current_exe()
        .map_err(|_| "无法读取程序路径")?
        .with_file_name("cloudflared.exe");
    #[cfg(test)]
    let exe = if exe.exists() {
        exe
    } else {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../work/toolchains/bin/cloudflared.exe")
    };
    let mut cmd = crate::background::command(exe);
    cmd.args(["tunnel", "--no-autoupdate"]);
    let named = if route == Route::Named {
        let (url, path) = named_config()?;
        cmd.args(["run", "--token-file"]).arg(path);
        Some(url)
    } else {
        cmd.args(["--url", local]);
        None
    };
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "请将 cloudflared.exe 放在助手旁边")?;
    let stderr = child.stderr.take().unwrap();
    {
        let mut slot = s.child.lock().unwrap();
        if !s.live.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("已关闭");
        }
        *slot = Some(child);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut url = named;
        for line in BufReader::new(stderr)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if line.contains("status 429") || line.contains("Too Many Requests") {
                let _ = tx.send(Err(
                    "Cloudflare 临时隧道限流（429），请稍后再试。当前没有开启公网访问。",
                ));
                break;
            }
            if route == Route::Quick && url.is_none() {
                url = tunnel_url(&line);
            }
            if line.contains("Registered tunnel connection") {
                if let Some(u) = url.take() {
                    let _ = tx.send(Ok(u));
                }
            }
        }
    });
    rx.recv_timeout(Duration::from_secs(55))
        .map_err(|_| "隧道未连通，请检查网络及 Cloudflare 可用性")?
}
fn lan_route(routes: &str) -> Option<std::net::Ipv4Addr> {
    routes
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            if fields.next()? != "0.0.0.0" || fields.next()? != "0.0.0.0" {
                return None;
            }
            let gateway = fields.next()?.parse::<std::net::Ipv4Addr>().ok()?;
            let ip = fields.next()?.parse::<std::net::Ipv4Addr>().ok()?;
            let metric = fields.next()?.parse::<u32>().ok()?;
            (ip.is_private() && !gateway.is_unspecified()).then_some((metric, ip))
        })
        .min()
        .map(|(_, ip)| ip)
}

fn tail_address(data: &Value) -> std::result::Result<std::net::Ipv4Addr, &'static str> {
    if data["BackendState"] != "Running" || data["Self"]["Online"] != true {
        return Err("请先连接 Tailscale");
    }
    data["Self"]["TailscaleIPs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|ip| ip.as_str()?.parse::<std::net::Ipv4Addr>().ok())
        .find(|ip| matches!(ip.octets(), [100, 64..=127, _, _]))
        .ok_or("未找到 Tailscale IPv4 地址")
}
fn tail_ip() -> std::result::Result<std::net::Ipv4Addr, &'static str> {
    let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles").ok_or("未找到程序目录")?)
        .join("Tailscale/tailscale.exe");
    let output = crate::background::command(exe)
        .args(["status", "--json"])
        .output()
        .map_err(|_| "请先安装 Tailscale")?;
    if !output.status.success() {
        return Err("请检查 Tailscale 服务和登录状态");
    }
    tail_address(&serde_json::from_slice(&output.stdout).map_err(|_| "无法读取 Tailscale 状态")?)
}
#[test]
fn tail_requires_online_and_matching_address() {
    for (online, addr, ok) in [
        (true, "100.64.0.1", true),
        (true, "100.127.255.254", true),
        (false, "100.89.0.1", false),
        (true, "100.128.0.1", false),
        (true, "192.168.0.1", false),
    ] {
        assert_eq!(
            tail_address(
                &json!({"BackendState":"Running","Self":{"Online":online,"TailscaleIPs":[addr]}})
            )
            .is_ok(),
            ok
        );
    }
}
fn lan_ip() -> std::result::Result<std::net::Ipv4Addr, &'static str> {
    let root = std::env::var_os("SystemRoot").ok_or("无法定位系统目录")?;
    let output =
        crate::background::command(std::path::PathBuf::from(root).join("System32/route.exe"))
            .args(["PRINT", "-4"])
            .output()
            .map_err(|_| "无法查询局域网路由")?;
    lan_route(&String::from_utf8_lossy(&output.stdout))
        .ok_or("未找到带网关的局域网 IPv4 地址，请连接 Wi-Fi 或有线网络后重试")
}

#[cfg(test)]
fn local_test(route: Route) -> bool {
    route == Route::Android
        || (route == Route::Lan
            && std::env::var_os("ANYWHERE_BROWSER_TEST").is_none()
            && std::env::var_os("ANYWHERE_LAN_TEST").is_none())
}
fn serve(s: Arc<Session>, route: Route) -> std::result::Result<(), &'static str> {
    let internet = matches!(route, Route::Quick | Route::Named);
    #[cfg(test)]
    let loopback = internet || local_test(route);
    #[cfg(not(test))]
    let loopback = internet;
    let ip = if loopback {
        std::net::Ipv4Addr::LOCALHOST
    } else if route == Route::Tail {
        tail_ip()?
    } else {
        lan_ip()?
    };
    let port = if route == Route::Named { 48931 } else { 0 };
    let listener = std::net::TcpListener::bind((ip, port)).map_err(|_| "无法监听所选网络地址")?;
    let local = format!("http://{}", listener.local_addr().unwrap());
    let url = if internet {
        launch(&s, &local, route)?
    } else {
        local
    };
    if !s.live.load(Ordering::SeqCst) {
        return Ok(());
    }
    let link = format!("{url}/#{}", s.secret);
    if !internet {
        *s.desktop.lock().unwrap() = Some(link.clone());
    }
    if route == Route::Desktop {
        listener
            .set_nonblocking(true)
            .map_err(|_| "无法初始化局域网服务")?;
        return tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_|"无法启动局域网服务")?.block_on(async {
            let socket=tokio::net::TcpListener::from_std(listener).map_err(|_|"无法打开监听端口")?;
            s.notify(NOTICE);
            tokio::select!{
                _=axum::serve(socket,api_router(s.clone()))=>Err("局域网服务已结束"),
                _=async{while s.live.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(200)).await;}}=>Ok(())
            }
        });
    }
    let pairing = Arc::new(pair_window::Pairing::new(link, route)?);
    listener
        .set_nonblocking(true)
        .map_err(|_| "无法初始化共享")?;
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_|"无法启动网络服务")?.block_on(async{
        let a=tokio::net::TcpListener::from_std(listener).map_err(|_|"无法打开监听端口")?;
        let app=if route==Route::Tail{api_router(s.clone())}else{router(s.clone())};
        if matches!(route,Route::Android|Route::Tail) {tokio::spawn(outbox::pump(s.clone()));}
        *s.pair.lock().unwrap()=Some(pairing);
        s.notify(NOTICE);
        tokio::select!{
            _=axum::serve(a,app)=>Err("网络服务已结束"),
            r=async{
                while s.live.load(Ordering::SeqCst){
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    if s.child.lock().unwrap().as_mut().is_some_and(|c|c.try_wait().ok().flatten().is_some()){return Err("隧道已断开，请重新开启远程");}
                }
                Ok(())
            }=>r
        }
    })
}

pub unsafe fn label(h: HWND) {
    if let Ok(c) = GetDlgItem(h, 150) {
        let _ = SetWindowTextW(
            c,
            if active() {
                w!("远程中")
            } else {
                w!("远程")
            },
        );
        let _ = InvalidateRect(c, None, true);
    }
}
unsafe fn copy_desktop(h: HWND, s: &Session) {
    let Some(link) = s.desktop.lock().unwrap().clone() else {
        status(h, "正在准备局域网配对…");
        return;
    };
    if !s.live.load(Ordering::SeqCst) {
        return;
    }
    let ok = copy_link(h, &link);
    let msg = if ok {
        "已复制配对链接。请仅通过可信方式传递，用后清除剪贴板。"
    } else {
        "剪贴板不可用，请重试。"
    };
    let _ = MessageBoxW(h, &HSTRING::from(msg), w!("共享配对"), MB_OK);
}
unsafe fn copy_link(h: HWND, link: &str) -> bool {
    // Let a temporary native edit copy the Unicode link only on an explicit click.
    if let Ok(edit) = CreateWindowExW(
        Default::default(),
        w!("EDIT"),
        &HSTRING::from(link),
        WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        0,
        0,
        1,
        1,
        h,
        None,
        None,
        None,
    ) {
        use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
        let before = GetClipboardSequenceNumber();
        SendMessageW(edit, 0xb1, WPARAM(0), LPARAM(-1));
        SendMessageW(edit, WM_COPY, WPARAM(0), LPARAM(0));
        let _ = DestroyWindow(edit);
        return before != GetClipboardSequenceNumber();
    }
    false
}
unsafe fn pair(h: HWND, s: &Session) {
    if !s.live.load(Ordering::SeqCst) {
        return;
    }
    let data = s.pair.lock().unwrap().clone();
    if data.is_some() {
        if pair_window::show(h).is_err() {
            let _ = MessageBoxW(
                h,
                w!("无法显示二维码，请重新打开配对窗口。"),
                w!("共享配对"),
                MB_OK,
            );
        }
    } else {
        status(h, "正在准备配对…");
    }
}
pub unsafe fn notice(h: HWND) {
    if !active() {
        pair_window::close();
    }
    label(h);
    if let Some(s) = current() {
        let error = s.error.lock().unwrap().clone();
        if !error.is_empty() {
            let _ = MessageBoxW(h, &HSTRING::from(error), w!("远程访问"), MB_OK);
        } else if s.live.load(Ordering::SeqCst) {
            if s.pair.lock().unwrap().is_none() && s.desktop.lock().unwrap().is_some() {
                if MessageBoxW(h,w!("局域网电脑共享已启动。复制配对链接并在另一台电脑的 Windows 客户端中粘贴即可同步。链接等同于密码，是否现在复制？"),w!("电脑配对"),MB_YESNO)==IDYES {copy_desktop(h,&s)}
            } else {
                pair(h, &s);
            }
        }
    }
}
const SHARING: &[(i32, Route, &str)] = &[
    (12, Route::Tail, "Tailscale 跨网共享（手机和电脑）…"),
    (10, Route::Android, "Android 手机共享…"),
    (7, Route::Desktop, "局域网电脑共享…"),
    (6, Route::Lan, "局域网共享当前会话…"),
    (2, Route::Quick, "公网共享当前 Codex 会话…"),
    (5, Route::Named, "固定域名共享（需配置）…"),
];
fn sharing_route(id: i32) -> Option<Route> {
    SHARING.iter().find(|row| row.0 == id).map(|row| row.1)
}
unsafe fn populate_menu(m: HMENU, on: bool, desktop: bool, native: bool) {
    if !on {
        for &(id, route, title) in SHARING {
            if route == Route::Quick {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(m, MF_STRING, id as usize, &HSTRING::from(title));
        }
        return;
    }
    if native {
        let _ = AppendMenuW(m, MF_STRING, 1, w!("复制电脑配对链接"));
    } else {
        let _ = AppendMenuW(m, MF_STRING, 1, w!("显示配对二维码"));
        if desktop {
            let _ = AppendMenuW(m, MF_STRING, 8, w!("复制配对链接"));
        }
    }
    let _ = AppendMenuW(m, MF_STRING, 2, w!("关闭远程并撤销链接"));
}
pub unsafe fn menu(h: HWND) {
    let Ok(m) = CreatePopupMenu() else { return };
    let on = active();
    let desktop = on && current().is_some_and(|s| s.desktop.lock().unwrap().is_some());
    let native = desktop && current().is_some_and(|s| s.pair.lock().unwrap().is_none());
    populate_menu(m, on, desktop, native);
    let mut r = RECT::default();
    let _ = GetWindowRect(GetDlgItem(h, 150).unwrap_or_default(), &mut r);
    let pick = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_NONOTIFY,
        r.left,
        r.bottom,
        0,
        h,
        None,
    )
    .0;
    let _ = DestroyMenu(m);
    if pick == 0 {
        return;
    }
    if on {
        if pick == 2 {
            stop();
            label(h)
        } else if let Some(s) = current() {
            if native || pick == 8 {
                copy_desktop(h, &s)
            } else {
                pair(h, &s)
            }
        }
        return;
    }
    let Some(route) = sharing_route(pick) else {
        return;
    };
    if route == Route::Named {
        match named_config(){
            Err(e)=>{let _=MessageBoxW(h,&HSTRING::from(e),w!("固定域名"),MB_OK);return}
            Ok((origin,_))=>{
                if MessageBoxW(h,&HSTRING::from(format!("将启动专用 Cloudflare Tunnel。请确认 {origin} 指向本机 http://127.0.0.1:48931，且隧道未配置其他服务。")),w!("固定域名"),MB_YESNO|MB_DEFBUTTON2)!=IDYES{return}
            }
        }
    }
    let bound = {
        let Some(t) = TARGET.lock().unwrap().clone() else {
            status(h, "请先连接 Codex");
            return;
        };
        if PAUSED.load(Ordering::SeqCst) {
            status(h, "请先恢复同步");
            return;
        }
        if route==Route::Tail {
            let ip=match tail_ip(){Ok(ip)=>ip,Err(e)=>{status(h,e);return}};
            let prompt=format!("只在本机 Tailscale 地址 {ip} 开启共享。手机和 Windows 客户端可同时连接。能访问该地址且持有链接的设备可读取当前对话、草稿、图片和文件，发送或中断任务，调整模型和权限、撤销更改。请勿转发链接。关闭共享将撤销所有配对。是否继续？");
            if MessageBoxW(h,&HSTRING::from(prompt),w!("Tailscale 跨网共享"),MB_YESNO|MB_DEFBUTTON2|MB_ICONWARNING)!=IDYES{return}
            if !TARGET.lock().unwrap().as_ref().is_some_and(|now|now.same_session(&t)) || PAUSED.load(Ordering::SeqCst){status(h,"会话已变化，请重新开启共享");return}
        } else if matches!(route,Route::Lan|Route::Desktop|Route::Android) {
            let Ok(ip)=lan_ip() else {status(h,"请连接局域网后重试");return};
            let prompt=if route==Route::Android {format!("将通过 {ip} 共享当前对话最近 100 轮文字、输入框草稿、命令、图片、可用下载和文件变更。配对设备可发送消息与附件、中断、操作问题卡和目标、切换模型与权限、查看或撤销更改。\n\n仅在可信局域网开启。HTTP 未加密，截获流量或取得链接的人也能操作。开启双向同步后手机会跟随电脑切换，暂停或退出将停止共享。确认开启 Android 共享？")}else{format!("将在 {ip} 共享当前 Codex 对话最近 30 轮文字，配对设备可发送指令和中断回复。\n\n局域网 HTTP 未加密，能截获流量或取得链接的人也能操作 Codex。仅在可信网络中使用。切换对话、暂停同步或退出助手会停止共享。\n\n继续后请使用新的配对链接。确认开启局域网共享？")};
            if MessageBoxW(h,&HSTRING::from(prompt),w!("局域网共享当前会话"),MB_YESNO|MB_DEFBUTTON2|MB_ICONWARNING)!=IDYES{return}
            if !TARGET.lock().unwrap().as_ref().is_some_and(|now|now.same_session(&t)) || PAUSED.load(Ordering::SeqCst) {
                status(h,"当前会话已变化，请重新开启共享");return
            }
        } else if MessageBoxW(h,w!("将通过 Cloudflare 隧道共享当前会话最近 30 轮文字。Cloudflare 可接触传输内容，任何持有链接的人都能查看、发送指令和中断回复。请勿转发二维码。切换对话、暂停同步或关闭助手会停止共享。\n\n确认允许远程访问？"),w!("共享当前会话"),MB_YESNO|MB_DEFBUTTON2|MB_ICONWARNING)!=IDYES{return}
        t
    };
    let sidebar = if matches!(route, Route::Android | Route::Tail) {
        match MessageBoxW(h, w!("允许电脑和手机双向切换 Codex 对话吗？\n\n是：电脑切换后配对设备自动跟随。所有持有链接的设备可读取侧栏标题、切换到其他对话并操作其中的消息和文件。\n否：仅共享当前对话。\n取消：不开启共享。"), w!("共享范围"), MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING) {
            IDYES => true,
            IDNO => false,
            _ => return,
        }
    } else { false };
    if PAUSED.load(Ordering::SeqCst) || !TARGET.lock().unwrap().as_ref().is_some_and(|t| bound.same_session(t)) {
        status(h, "会话已变化，请重新开启共享");
        return;
    }
    stop();
    let s = Session::new(h.0 as usize, Some(bound));
    s.sidebar.store(sidebar, Ordering::SeqCst);
    if matches!(route, Route::Android | Route::Tail) {
        android::enable(&s);
    }
    *SESSION.lock().unwrap() = Some(s.clone());
    label(h);
    status(
        h,
        if route == Route::Tail {
            "正在启动 Tailscale 共享…"
        } else if matches!(route, Route::Android | Route::Desktop | Route::Lan) {
            "正在启动局域网共享…"
        } else {
            "正在连接 Cloudflare…"
        },
    );
    std::thread::spawn(move || {
        if let Err(e) = serve(s.clone(), route) {
            s.end(e);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_follow_is_scoped_and_rotates_nonce(){
        let mut report=json!({"windows":[{"pid":42,"hwnd":"mock","uia":{"documents":1,"title":"A","turn":{"question":"q"},"draft":""}}]});
        let old=target(&report).unwrap();
        let shared=Session::new(0,Some(old.clone()));
        let single=Session::new(0,Some(old));
        shared.android.store(true,Ordering::SeqCst);
        shared.sidebar.store(true,Ordering::SeqCst);
        publish_to(&shared,&report,&[]);
        let nonce=shared.snapshot.lock().unwrap().nonce.clone();
        report["windows"][0]["uia"]["title"]=json!("B");
        publish_to(&shared,&report,&[]);
        publish_to(&single,&report,&[]);
        assert!(!single.live.load(Ordering::SeqCst));
        assert!(shared.live.load(Ordering::SeqCst));
        assert_ne!(shared.snapshot.lock().unwrap().nonce,nonce);
        assert_eq!(shared.snapshot.lock().unwrap().body["title"],"B");
        report["windows"][0]["pid"]=json!(43);
        publish_to(&shared,&report,&[]);
        assert!(!shared.live.load(Ordering::SeqCst));
    }
    #[test]
    fn heartbeat_requires_authorized_read_and_expires() {
        let s = Session::new(0, None);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let read = |h| rt.block_on(api(State(s.clone()), h, Json(json!({"op":"read"})))).status();
        let mut h = HeaderMap::new();
        assert_eq!(read(h.clone()), StatusCode::UNAUTHORIZED);
        assert!(s.last_read.lock().unwrap().is_none());
        h.insert(header::AUTHORIZATION, format!("Bearer {}", s.secret).parse().unwrap());
        assert_eq!(read(h.clone()), StatusCode::OK);
        assert_eq!(s.connection_label(), "客户端正在同步");
        *s.last_read.lock().unwrap() = Some(Instant::now() - Duration::from_secs(13));
        assert!(s.connection_label().starts_with("同步暂停"));
        assert_eq!(read(h.clone()), StatusCode::OK);
        assert_eq!(s.connection_label(), "客户端正在同步");
        s.end("");
        assert_eq!(read(h), StatusCode::UNAUTHORIZED);
    }
    #[test]
    fn streaming_keeps_only_matching_questions_and_commands() {
        let session = Session::new(0, None);
        let mut s = session.snapshot.lock().unwrap();
        s.rev = 5;
        s.body = json!({"extended":true,"question":{"prompt":"选择"},"turns":[{"number":7,"details":[["已运行 2 条命令",[]]]}]});
        assert!(s.accepts("answer", &json!({"expected":s.body["question"]}), 4));
        assert!(!s.accepts("answer", &json!({"expected":{"prompt":"旧问题"}}), 4));
        assert!(s.accepts(
            "commands",
            &json!({"number":7,"group":0,"label":"已运行 2 条命令"}),
            4
        ));
        assert!(!s.accepts(
            "commands",
            &json!({"number":7,"group":0,"label":"已运行 3 条命令"}),
            4
        ));
        assert!(!s.accepts(
            "commands",
            &json!({"number":8,"group":0,"label":"已运行 2 条命令"}),
            4
        ));
    }
    #[test]
    fn remote_menu_contains_only_sharing_routes() {
        for id in [0, 1, 3, 4, 9, 11, 99] {
            assert!(sharing_route(id).is_none());
        }
        unsafe {
            for (on, desktop, native, expected) in [
                (false, false, false, vec![12, 10, 7, 6, 2, 5]),
                (true, true, true, vec![1, 2]),
                (true, true, false, vec![1, 8, 2]),
                (true, false, false, vec![1, 2]),
            ] {
                let m = CreatePopupMenu().unwrap();
                populate_menu(m, on, desktop, native);
                let ids: Vec<_> = (0..GetMenuItemCount(m))
                    .map(|i| GetMenuItemID(m, i))
                    .filter(|id| *id != 0 && *id != u32::MAX)
                    .collect();
                DestroyMenu(m).unwrap();
                assert_eq!(ids, expected);
            }
        }
    }
    #[test]
    fn select_lan() {
        assert_eq!(lan_route("0.0.0.0 0.0.0.0 127.0.0.1 127.0.0.1 1"), None);
        assert_eq!(
            lan_route(
                "0.0.0.0 0.0.0.0 10.0.0.1 10.0.0.2 40
        0.0.0.0 0.0.0.0 192.168.1.1 192.168.1.12 15
        0.0.0.0 0.0.0.0 100.64.0.1 100.64.0.2 2"
            ),
            Some(std::net::Ipv4Addr::new(192, 168, 1, 12))
        );
    }
    #[test]
    fn tunnel_names() {
        assert!(hostname("codex.example.com"));
        for host in [
            "localhost",
            "a.com:123",
            "abc\".org",
            "https://a.com",
            "a/b.org",
            "b..com",
        ] {
            assert!(!hostname(host));
        }
        assert_eq!(
            tunnel_url("| https://cloud-host-22.trycloudflare.com |").as_deref(),
            Some("https://cloud-host-22.trycloudflare.com")
        );
        assert!(tunnel_url("https://a.trycloudflare.com.example.com").is_none());
    }
    #[test]
    fn pairing_is_scoped() {
        let a = Session::new(0, None);
        let b = Session::new(0, None);
        let mut h = HeaderMap::new();
        assert!(!a.allowed(&h));
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", a.secret).parse().unwrap(),
        );
        assert!(a.allowed(&h));
        assert!(!b.allowed(&h));
        a.end("");
        assert!(!a.allowed(&h));
    }
}

#[cfg(test)]
mod smoke {
    use super::*;
    use std::io::Write;

    #[test]
    fn goal_first_request_survives_clock_and_reply_but_not_context_changes() {
        let s = Session::new(0, None);
        android::enable(&s);
        let mut body = s.snapshot.lock().unwrap().body.clone();
        body["widget"]["goal"] = json!("进行中的目标 · 同步 • 10s");
        body["running"] = json!(true);
        s.record(None, body.clone());
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", s.secret).parse().unwrap(),
        );
        let make = || {
            let snap = s.snapshot.lock().unwrap();
            json!({"op":"tool","args":{"value":{"shortcut":"goal"}},"rev":snap.rev,"nonce":snap.nonce})
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let submit = |data: Value| {
            rt.block_on(api(State(s.clone()), headers.clone(), Json(data)))
                .status()
        };
        let first = make();
        body["widget"]["goal"] = json!("进行中的目标 · 同步 • 11s");
        body["turns"][0]["a"] = json!("streaming");
        s.record(None, body.clone());
        {
            let snap = s.snapshot.lock().unwrap();
            assert_ne!(snap.rev, first["rev"]);
            assert!(!snap.accepts("models", &Value::Null, first["rev"].as_u64().unwrap()));
        }
        assert_eq!(submit(first.clone()), StatusCode::OK);
        assert!(android::goal_mode(&s.snapshot.lock().unwrap().body));
        assert_eq!(submit(first), StatusCode::CONFLICT);
        body = s.snapshot.lock().unwrap().body.clone();
        let second = make();
        body["draft"] = json!("来自主机的草稿");
        s.record(None, body.clone());
        assert_eq!(submit(second), StatusCode::CONFLICT);
        let third = make();
        body["widget"]["goal"] = json!("进行中的目标 · 另一项 • 12s");
        s.record(None, body);
        assert_eq!(submit(third), StatusCode::CONFLICT);
    }
    #[test]
    fn goal_queued_during_reply_is_sent_as_goal_once() {
        let s = Session::new(0, None);
        android::enable(&s);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", s.secret).parse().unwrap(),
        );
        let request = |mut data: Value| {
            let snap = s.snapshot.lock().unwrap();
            data["nonce"] = json!(snap.nonce);
            data["rev"] = json!(snap.rev);
            api(State(s.clone()), headers.clone(), Json(data))
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let task = tokio::spawn(outbox::pump(s.clone()));
                assert_eq!(
                    request(json!({"op":"send","text":"当前回复"}))
                        .await
                        .status(),
                    StatusCode::OK
                );
                assert_eq!(
                    request(json!({"op":"tool","args":{"value":{"shortcut":"goal"}}}))
                        .await
                        .status(),
                    StatusCode::OK
                );
                assert_eq!(
                    request(json!({"op":"queue","text":"单次设置"}))
                        .await
                        .status(),
                    StatusCode::OK
                );
                tokio::time::timeout(Duration::from_secs(6), async {
                    while s.outbox.lock().unwrap().pending() {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                })
                .await
                .unwrap();
                let snap = s.snapshot.lock().unwrap();
                assert_eq!(snap.body["widget"]["goal"], "进行中的目标 · 单次设置");
                assert_eq!(snap.body["turns"].as_array().unwrap().len(), 3);
                assert!(!android::goal_mode(&snap.body));
                task.abort();
            });
    }
    #[test]
    #[ignore = "starts isolated Windows client from ANYWHERE_CLIENT_EXE"]
    fn native_desktop() {
        native_connection(Route::Desktop);
    }
    #[test]
    #[ignore = "requires local Tailscale and separate Windows client"]
    fn native_tail() {
        native_connection(Route::Tail);
    }
    fn native_connection(route: Route) {
        let tail = route == Route::Tail;
        let connected = if tail {
            "Tailscale 已连接"
        } else {
            "局域网已连接"
        };
        fn wait(name: &str, mut ok: impl FnMut() -> bool) {
            let until = Instant::now() + Duration::from_secs(10);
            while !ok() {
                assert!(Instant::now() < until, "timeout {name}");
                std::thread::sleep(Duration::from_millis(90));
            }
            println!("{name} ok");
        }
        let s = Session::new(0, None);
        let _revoke = Revoke(s.clone());
        if tail {
            android::enable(&s);
        }
        let server = s.clone();
        let th = std::thread::spawn(move || serve(server, route).unwrap());
        wait("native host", || s.desktop.lock().unwrap().is_some());
        if tail {
            wait("qr", || s.pair.lock().unwrap().is_some());
        } else {
            assert!(s.pair.lock().unwrap().is_none());
        }
        let link = s.desktop.lock().unwrap().clone().unwrap();
        assert!(link.starts_with(&format!(
            "http://{}:",
            if tail {
                tail_ip().unwrap()
            } else {
                lan_ip().unwrap()
            }
        )));
        assert_eq!(request(&link, &json!({"op":"read"}), true).0, "200");
        let mut invalid = link.clone();
        let c = invalid.pop().unwrap();
        invalid.push(if c == 'a' { 'b' } else { 'a' });
        assert_eq!(request(&invalid, &json!({"op":"read"}), true).0, "401");
        struct ChildGuard(Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut child = ChildGuard(
            crate::background::command(std::env::var_os("ANYWHERE_CLIENT_EXE").unwrap())
                .spawn()
                .unwrap(),
        );
        unsafe {
            let mut h = HWND::default();
            wait("client starts", || {
                let Ok(win) = FindWindowW(w!("CodexAnywhere.Client"), None) else {
                    return false;
                };
                let mut pid = 0;
                GetWindowThreadProcessId(win, Some(&mut pid));
                if pid != child.0.id() {
                    return false;
                }
                h = win;
                GetDlgItem(h, 151).is_ok_and(|e| IsWindowVisible(e).as_bool())
            });
            let read = |id| {
                let mut b = [0u16; 2048];
                let n = SendMessageW(
                    GetDlgItem(h, id).unwrap(),
                    WM_GETTEXT,
                    WPARAM(b.len()),
                    LPARAM(b.as_mut_ptr() as _),
                )
                .0;
                String::from_utf16_lossy(&b[..n as usize])
            };
            let put = |id, text: &str| {
                let t = HSTRING::from(text);
                SendMessageW(
                    GetDlgItem(h, id).unwrap(),
                    WM_SETTEXT,
                    WPARAM(0),
                    LPARAM(t.as_ptr() as _),
                );
            };
            let click = |id| {
                SendMessageW(h, WM_COMMAND, WPARAM(id), LPARAM(0));
            };
            put(151, &link);
            click(150);
            wait("sync", || {
                read(12).contains(connected)
                    && read(10).contains(if tail {
                        "手机端可以做什么"
                    } else {
                        "不会读取"
                    })
            });
            if tail {
                // A second, mobile-protocol peer writes through the same pairing.
                let (_, before) = request(&link, &json!({"op":"read"}), true);
                assert_eq!(before["state"]["extended"], true);
                let send = json!({"op":"send","nonce":before["nonce"],"rev":before["rev"],"text":"手机协同测试","args":{"base":""}});
                assert_eq!(request(&link, &send, true).0, "200");
                assert_eq!(request(&link, &send, true).0, "409");
                wait("mobile to desktop", || {
                    read(10).contains("手机协同测试") && read(16) == "停止生成"
                });
                click(16);
                wait("desktop stops mobile", || {
                    read(10).contains("模拟回复已停止") && read(16) == "发送"
                });
                let (_, after) = request(&link, &json!({"op":"read"}), true);
                assert_eq!(after["state"]["running"], false);
                assert_eq!(
                    after["state"]["turns"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|t| t["q"] == "手机协同测试")
                        .count(),
                    1
                );
            }
            put(14, "原生测试一 {test}");
            click(16);
            wait("send", || {
                read(10).contains("原生测试一 {test}")
                    && read(14).is_empty()
                    && read(16) == "停止生成"
            });
            click(16);
            wait("stop", || {
                read(10).contains("模拟回复已停止") && read(16) == "发送"
            });
            put(14, "原生测试二");
            click(16);
            wait("second send", || read(10).contains("原生测试二"));
            click(20);
            wait("tray", || !IsWindowVisible(h).as_bool());
            wait("background sync", || read(10).contains("模拟回复已完成"));
            SendMessageW(h, TRAY, WPARAM(1), LPARAM(WM_LBUTTONUP as _));
            wait("restore", || IsWindowVisible(h).as_bool());
            let view = s.snapshot.lock().unwrap().body.clone();
            s.record(None, Value::Null);
            wait("host unavailable", || read(12).contains("等待桌面同步"));
            s.record(None, view);
            wait("automatic resync", || read(12).contains(connected));
            // Drop the actual listener, then bring the same simulated session back.
            s.end("");
            th.join().unwrap();
            wait("TCP outage", || read(12).contains("主机不可达"));
            let addr = link
                .strip_prefix("http://")
                .unwrap()
                .split('/')
                .next()
                .unwrap();
            let listener = std::net::TcpListener::bind(addr).unwrap();
            listener.set_nonblocking(true).unwrap();
            s.live.store(true, Ordering::SeqCst);
            let mock = s.clone();
            let restart = std::thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async{
                    let listener=tokio::net::TcpListener::from_std(listener).unwrap();
                    tokio::select!{
                        _=axum::serve(listener,api_router(mock.clone()))=>(),
                        _=async {while mock.live.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(100)).await;}}=>()
                    }
                })
            });
            wait("TCP reconnect", || read(12).contains(connected));
            assert_eq!(read(10).matches("原生测试二").count(), 1);
            s.end("");
            restart.join().unwrap();
            click(150);
            wait("disconnect", || {
                !read(10).contains("原生测试二") && read(150) == "连接"
            });
            let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            wait("quit", || child.0.try_wait().unwrap().is_some());
        }
        assert!(std::net::TcpStream::connect(
            link.trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap()
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires a dedicated emulator with a fresh app install"]
    fn android_emulator() {
        let s = Session::new(0, None);
        let _revoke = Revoke(s.clone());
        android::enable(&s);
        let a = s.clone();
        let th = std::thread::spawn(move || serve(a, Route::Android).unwrap());
        let start = Instant::now();
        while s.pair.lock().unwrap().is_none() {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(80));
        }
        let link = s.desktop.lock().unwrap().clone().unwrap();
        assert!(link.starts_with("http://127.0.0.1:"));
        assert_eq!(request(&link, &json!({"op":"read"}), false).0, "401");
        assert_eq!(
            request(&link, &json!({"op":"media","id":"../Cargo.toml"}), true).0,
            "404"
        );
        let runner = std::env::var_os("ANYWHERE_EMULATOR_TEST").unwrap();
        let mut cmd = crate::background::command("pwsh.exe")
            .args(["-NoProfile", "-NonInteractive", "-File"])
            .arg(runner)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        // The emulator maps 10.0.2.2 to host loopback. No LAN listener or firewall rule is needed.
        let emulator_link = link.replacen("http://127.0.0.1:", "http://10.0.2.2:", 1);
        writeln!(cmd.stdin.take().unwrap(), "{emulator_link}").unwrap();
        assert!(cmd.wait().unwrap().success());
        let last = s.snapshot.lock().unwrap().body.clone();
        if std::env::var("ANYWHERE_MULTI17").as_deref() == Ok("1") {
            assert_eq!(last["receivedImages"], 2);
            assert_eq!(last["turns"].as_array().unwrap().len(), 2);
            s.end("");
            th.join().unwrap();
            return;
        }
        if std::env::var("ANYWHERE_UI16").as_deref() == Ok("1") {
            assert_eq!(last["choice"], true);
            assert_eq!(
                last["turns"][0]["details"][0][1].as_array().unwrap().len(),
                2
            );
            assert!(last["question"].is_null());
            s.end("");
            th.join().unwrap();
            return;
        }
        if std::env::var("ANYWHERE_GOAL_ONLY").as_deref() == Ok("1") {
            assert_eq!(last["widget"]["goal"], "进行中的目标 · goalOnce");
            assert!(!android::goal_mode(&last));
            assert_eq!(
                last["turns"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|t| t["q"] == "goalOnce")
                    .count(),
                1
            );
            assert_eq!(last["running"], false);
            s.end("");
            th.join().unwrap();
            return;
        }
        assert_eq!(last["model"], "Mini · 演示");
        assert_eq!(last["choice"], true);
        assert_eq!(last["fast"], false);
        assert_eq!(last["level"], 4);
        assert_eq!(last["widget"]["mode"], "默认权限");
        assert_eq!(last["widget"]["toggle"], "暂停目标");
        assert_eq!(last["widget"]["chip"], "");
        assert!(!s.outbox.lock().unwrap().pending());
        let queued: Vec<_> = last["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["q"] == "queued04")
            .collect();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0]["a"], "模拟回复已完成。手机和电脑之间的连接正常。");
        let turns = last["turns"].clone();
        assert!(turns
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["a"] == "模拟回复已停止"));
        assert!(turns
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["a"] == "模拟回复已完成。手机和电脑之间的连接正常。"));
        s.end("");
        th.join().unwrap();
    }
    struct Revoke(Arc<Session>);
    impl Drop for Revoke {
        fn drop(&mut self) {
            self.0.end("");
        }
    }
    fn request(link: &str, payload: &Value, auth: bool) -> (String, Value) {
        let (url, key) = link.split_once('#').unwrap();
        let mut p = crate::background::command("curl.exe")
            .args([
                "--noproxy",
                if url.starts_with("http://") { "*" } else { "" },
            ])
            .args([
                "-sS",
                "--max-time",
                "12",
                "--config",
                "-",
                "-w",
                "\n%{http_code}",
                "-H",
                "Content-Type: application/json",
                "--data-raw",
                &payload.to_string(),
                &format!("{url}api"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        if auth {
            writeln!(
                p.stdin.as_mut().unwrap(),
                "header = \"Authorization: Bearer {key}\""
            )
            .unwrap();
        }
        let o = p.wait_with_output().unwrap();
        let s = String::from_utf8_lossy(&o.stdout);
        let (body, status) = s.rsplit_once('\n').unwrap();
        (
            status.to_owned(),
            serde_json::from_str(body).unwrap_or_default(),
        )
    }
    fn check(public: bool) {
        let s = Session::new(0, None);
        let _revoke = Revoke(s.clone());
        let a = s.clone();
        let thread = std::thread::spawn(move || {
            if let Err(e) = serve(a.clone(), if public { Route::Quick } else { Route::Lan }) {
                a.end(e)
            }
        });
        let start = Instant::now();
        let pairing = loop {
            if let Some(data) = s.pair.lock().unwrap().clone() {
                break data;
            }
            assert!(
                s.live.load(Ordering::SeqCst) && start.elapsed().as_secs() < 65,
                "{}",
                s.error.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(200));
        };
        let link = pairing.link.as_str();
        if !public && std::env::var_os("ANYWHERE_BROWSER_TEST").is_some() {
            let mut p = crate::background::command("python")
                .arg("../../work/mobile_ui.py")
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(p.stdin.take().unwrap(), "{}", link).unwrap();
            assert!(p.wait().unwrap().success());
        }
        if !public && local_test(Route::Lan) {
            assert!(link.starts_with("http://127.0.0.1:"));
        } else if !public {
            let ip = lan_ip().unwrap();
            assert!(ip.is_private());
            let prefix = format!("http://{ip}:");
            assert!(link.starts_with(&prefix));
            println!("LAN pairing + chat verified on {ip}");
        }
        let read = json!({"op":"read"});
        let mut status = String::new();
        for _ in 0..4 {
            status = request(link, &read, false).0;
            if status == "401" {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        assert_eq!(status, "401");
        let (status, initial) = request(link, &read, true);
        assert_eq!(status, "200");
        assert_eq!(initial["state"]["demo"], true);
        let ask =
            json!({"op":"send","text":"sample-012","rev":initial["rev"],"nonce":initial["nonce"]});
        assert_eq!(request(link, &ask, true).0, "200");
        let state = request(link, &read, true).1;
        assert_eq!(
            state["state"]["turns"].as_array().unwrap().last().unwrap()["q"],
            "sample-012"
        );
        if state["state"]["running"] == true {
            assert_eq!(
                request(
                    link,
                    &json!({"op":"stop","rev":state["rev"],"nonce":state["nonce"]}),
                    true
                )
                .0,
                "200"
            );
        }
        assert_eq!(request(link, &ask, true).0, "409");
        assert_eq!(request(link, &read, true).1["state"]["running"], false);
        s.end("test complete");
        thread.join().unwrap();
        assert!(!s.live.load(Ordering::SeqCst));
    }
    #[test]
    fn bound_lan_fixture() {
        let mut report = json!({"windows":[{"pid":42,"hwnd":"fixture","uia":{"documents":1,"title":"LAN fixture","turn":{"question":"sample"},"draft":""}}]});
        let s = Session::new(0, Some(target(&report).unwrap()));
        let _revoke = Revoke(s.clone());
        let a = s.clone();
        let server = std::thread::spawn(move || serve(a, Route::Lan).unwrap());
        let until = Instant::now() + Duration::from_secs(6);
        let pairing = loop {
            if let Some(data) = s.pair.lock().unwrap().clone() {
                break data;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(50));
        };
        let link = pairing.link.as_str();
        assert!(s.bound.is_some());
        if local_test(Route::Lan) {
            assert!(link.starts_with("http://127.0.0.1:"));
        } else {
            assert!(link.starts_with(&format!("http://{}:", lan_ip().unwrap())));
        }
        let read = json!({"op":"read"});
        assert_eq!(request(link, &read, false).0, "401");
        assert_eq!(request(link, &read, true).0, "503");
        let mut records = vec![
            json!({"record_title":"other","question":"hidden"}),
            json!({"record_title":"LAN fixture","question":"sample","reply":"partial"}),
        ];
        publish_to(&s, &report, &records);
        let state = request(link, &read, true).1;
        assert!(state["state"].get("demo").is_none());
        assert_eq!(
            state["state"]["turns"],
            json!([{"q":"sample","a":"partial","headers":null,"headings":null}])
        );
        records[1]["reply"] = json!("complete");
        publish_to(&s, &report, &records);
        let next = request(link, &read, true).1;
        assert_ne!(next["rev"], state["rev"]);
        assert_eq!(next["state"]["turns"][0]["a"], "complete");
        let worker = s.clone();
        let desktop = std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(job) = worker.job.lock().unwrap().take() {
                    assert_eq!(job.text.as_deref(), Some("fixture command"));
                    job.result.send(Ok(Value::Null)).unwrap();
                    break;
                }
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(25));
            }
        });
        assert_eq!(request(link,&json!({"op":"send","text":"fixture command","rev":next["rev"],"nonce":next["nonce"]}),true).0,"200");
        desktop.join().unwrap();
        report["windows"][0]["uia"]["title"] = json!("changed");
        publish_to(&s, &report, &records);
        assert!(!s.live.load(Ordering::SeqCst));
        server.join().unwrap();
    }
    #[test]
    fn mock_lan() {
        check(false)
    }
    #[test]
    #[ignore = "requires public Cloudflare connectivity; mock only"]
    fn mock_cloudflare() {
        check(true)
    }
}

#[cfg(test)]
mod locked_tests {
    use super::*;
    fn conversation(q: &str) -> Target {
        target(&json!({"windows":[{"pid":1,"hwnd":"1","uia":{"documents":1,"title":"a","turn":{"question":q}}}]})).unwrap()
    }
    #[test]
    fn locked_phone_draft_api() {
        check_buffered_draft(true, false);
    }
    #[test]
    fn display_off_without_session_lock_draft_api() {
        check_buffered_draft(false, true);
    }
    fn check_buffered_draft(locked: bool, off: bool) {
        let t = conversation("q");
        let s = Session::new(0, Some(t.clone()));
        s.android.store(true, Ordering::SeqCst);
        let view = json!({"extended":true,"draft":"pc","running":false,"blocked":false});
        s.record(Some(t.clone()), view.clone());
        let data = {
            let mut snap = s.snapshot.lock().unwrap();
            snap.body["locked"] = json!(locked);
            snap.body["displayOff"] = json!(off);
            json!({"op":"draft","rev":snap.rev,"nonce":snap.nonce,"args":{"base":"pc","text":"还在干活吗？"}})
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut h = HeaderMap::new();
        let call = |headers| {
            rt.block_on(api(State(s.clone()), headers, Json(data.clone())))
                .status()
        };
        assert_eq!(call(h.clone()), StatusCode::UNAUTHORIZED);
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", s.secret).parse().unwrap(),
        );
        assert_eq!(call(h.clone()), StatusCode::OK);
        assert_eq!(call(h), StatusCode::CONFLICT);
        assert!(!s.busy.load(Ordering::SeqCst));
        assert!(s.job.lock().unwrap().is_none());
        s.record(Some(t.clone()), view.clone());
        {
            let mut snap = s.snapshot.lock().unwrap();
            assert_eq!(snap.body["draft"], "还在干活吗？");
            assert!(snap
                .buffer_draft(&json!({"base":"pc","text":"stale"}))
                .is_err());
            snap.buffer_draft(&json!({"base":"还在干活吗？","text":"next"}))
                .unwrap();
            assert_eq!(snap.desktop_base(), Some("pc"));
        }
        s.record(Some(conversation("another")), view);
        assert!(s.snapshot.lock().unwrap().buffer.is_none());
    }
    #[test]
    fn locked_send_can_survive_progress_only_refresh() {
        let s = Session::new(0, None);
        let mut snap = s.snapshot.lock().unwrap();
        snap.body =
            json!({"locked":true,"extended":true,"running":false,"blocked":false,"draft":"next"});
        snap.goal_since = 3;
        snap.rev = 6;
        assert!(snap.accepts("send", &json!({"base":"next"}), 4));
        assert!(!snap.accepts("send", &json!({"base":"next"}), 2));
        assert!(!snap.accepts("send", &json!({"base":"old"}), 4));
        snap.body["blocked"] = json!(true);
        assert!(!snap.accepts("send", &json!({"base":"next"}), 4));
    }
    #[test]
    fn display_off_model_change_ignores_only_irrelevant_updates() {
        let s = Session::new(0, None);
        let mut snap = s.snapshot.lock().unwrap();
        snap.body = json!({"extended":true,"displayOff":true,"locked":false,"running":false});
        snap.rev = 11;
        snap.goal_since = 8;
        for op in ["models", "model", "level", "fast"] {
            assert!(snap.accepts(op, &Value::Null, 9));
            assert!(!snap.accepts(op, &Value::Null, 7));
            snap.body["running"] = json!(true);
            assert!(!snap.accepts(op, &Value::Null, 9));
            snap.body["running"] = json!(false);
            snap.body["question"] = json!({"prompt":"test"});
            assert!(!snap.accepts(op, &Value::Null, 9));
            snap.body["question"] = Value::Null;
        }
    }
    #[test]
    fn locked_preserves_desktop_edits() {
        let t = conversation("q");
        let s = Session::new(0, Some(t.clone()));
        let mut v = json!({"extended":true,"draft":"","blocked":true});
        s.record(Some(t.clone()), v.clone());
        let args = json!({"base":"","text":"phone"});
        assert!(s.snapshot.lock().unwrap().buffer_draft(&args).is_err());
        v["blocked"] = json!(false);
        s.record(Some(t.clone()), v.clone());
        s.snapshot.lock().unwrap().buffer_draft(&args).unwrap();
        v["draft"] = json!("desktop");
        s.record(Some(t), v);
        let snap = s.snapshot.lock().unwrap();
        assert!(snap.buffer.is_none());
        assert_eq!(snap.body["draft"], "desktop");
    }
}
