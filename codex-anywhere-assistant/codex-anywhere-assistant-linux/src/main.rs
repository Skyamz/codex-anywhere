use axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::Ipv4Addr,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};
use subtle::ConstantTimeEq;

fn token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("random");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn address(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || a == 100 && (64..128).contains(&b)
}
static READ_CHILD: Mutex<Option<Arc<Mutex<std::process::Child>>>> = Mutex::new(None);
static MUTATING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
struct MutationGuard(bool);
impl Drop for MutationGuard {
    fn drop(&mut self) {
        if self.0 {
            MUTATING.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
}
fn desktop(request: Value) -> Result<Value, String> {
    use std::sync::atomic::Ordering;
    let write = request["op"] != "read";
    let _guard = MutationGuard(write);
    if write {
        MUTATING.store(true, Ordering::SeqCst);
        if let Some(child) = READ_CHILD.lock().unwrap().take() {
            let _ = child.lock().unwrap().kill();
        }
    } else if MUTATING.load(Ordering::SeqCst) {
        return Err("正在操作，稍后扫描".into());
    }
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-c", include_str!("desktop.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "需要系统 Python 3")?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .map_err(|_| "写入桌面请求失败")?;
    let output = child.stdout.take().unwrap();
    let child = Arc::new(Mutex::new(child));
    if !write {
        *READ_CHILD.lock().unwrap() = Some(child.clone());
        if MUTATING.load(Ordering::SeqCst) {
            let _ = child.lock().unwrap().kill();
        }
    }
    let mut bytes = vec![];
    let result = output.take(8 * 1024 * 1024).read_to_end(&mut bytes);
    let _ = child.lock().unwrap().wait();
    if !write {
        let mut slot = READ_CHILD.lock().unwrap();
        if slot.as_ref().is_some_and(|c| Arc::ptr_eq(c, &child)) {
            *slot = None;
        }
    }
    result.map_err(|_| "桌面响应读取失败")?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| "桌面读取未确认，请检查状态")?;
    if let Some(error) = v["error"].as_str() {
        return Err(error.to_owned());
    }
    Ok(v)
}
fn waiting() -> Value {
    json!({"title":"等待 Codex 就绪","waiting":true,"running":false,"blocked":true,
           "extended":false,"sidebar":false,"turns":[{"q":"","a":"助手已连接。请在电脑端登录 Codex 并打开对话。若已登录，请检查桌面辅助功能。"}]})
}
#[derive(Clone)]
struct Pending {
    id: String,
    text: String,
    args: Value,
}
struct Session {
    queue: std::collections::VecDeque<Pending>,
    queue_error: Option<String>,
    parked: std::collections::HashMap<String, std::collections::VecDeque<Pending>>,
    sidebar: bool,
    quota_at: std::time::Instant,
    identity: Value,
    body: Value,
    rev: u64,
    nonce: String,
}
impl Session {
    fn new(v: Value) -> Self {
        Self {
            queue: Default::default(),
            queue_error: None,
            parked: Default::default(),
            sidebar: false,
            quota_at: std::time::Instant::now(),
            identity: v["identity"].clone(),
            body: if v["identity"].is_null() {
                waiting()
            } else {
                v["state"].clone()
            },
            rev: 1,
            nonce: token(),
        }
    }
    fn outbox(&self) -> Value {
        json!({"items":self.queue.iter().map(|p|json!({"id":p.id,"text":p.text,"sending":false})).collect::<Vec<_>>(),"error":self.queue_error})
    }
    fn move_queue(&mut self, title: &str) {
        if let Some(previous) = self.identity[1].as_str() {
            if !self.queue.is_empty() {
                self.parked
                    .insert(previous.to_owned(), std::mem::take(&mut self.queue));
            }
        }
        self.queue = self.parked.remove(title).unwrap_or_default();
        self.queue_error = if self.queue.is_empty() {
            None
        } else {
            Some("已切换对话，队列暂停。请取回并核对。".into())
        };
    }
    fn deliver_queued(&mut self, probe: impl FnOnce(Value) -> Result<Value, String>) -> bool {
        if self.queue_error.is_some()
            || self.body["running"] != false
            || self.body["blocked"] != false
            || self.body["waiting"] == true
            || self.body["loading"] == true
            || self.body["draft"].as_str().is_some_and(|s| !s.is_empty())
        {
            return false;
        }
        let Some(p) = self.queue.front().cloned() else {
            return false;
        };
        let request =
            json!({"op":"send","rev":self.rev,"nonce":self.nonce,"text":p.text,"args":p.args});
        match self.handle(request, probe) {
            Ok(_) => {
                self.queue.pop_front();
            }
            Err(_) => {
                self.queue_error = Some("提交未确认，队列暂停，请核对后取回文字".into());
            }
        }
        true
    }
    fn handle(
        &mut self,
        p: Value,
        probe: impl FnOnce(Value) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let op = p["op"].as_str().unwrap_or("");
        let rev = p["rev"].as_u64().unwrap_or(0);
        if op == "read" {
            let refresh = self.body["waiting"] == true || self.quota_at.elapsed().as_secs() >= 20;
            let mut v = match probe(
                json!({"op":"read","identity":if self.sidebar{&Value::Null}else{&self.identity},"sidebar":self.sidebar,"quota":refresh}),
            ) {
                Ok(v)
                    if v["identity"][0].is_u64()
                        && v["identity"][1]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty()) =>
                {
                    v
                }
                _ => {
                    if self.body["waiting"] != true {
                        self.body = waiting();
                        self.rev += 1;
                        self.nonce = token();
                    }
                    return Ok(
                        json!({"rev":self.rev,"nonce":self.nonce,"state":if rev==self.rev{&Value::Null}else{&self.body}}),
                    );
                }
            };
            let changed = self.identity != v["identity"];
            if changed
                && !self.identity.is_null()
                && (!self.sidebar || self.identity[0] != v["identity"][0])
            {
                return Err("对话已变化，请重新配对".into());
            }
            if changed {
                self.move_queue(v["identity"][1].as_str().unwrap());
                self.identity = v["identity"].clone();
                self.nonce = token();
                self.rev += 1;
            }
            if refresh {
                self.quota_at = std::time::Instant::now();
            } else if !changed {
                v["state"]["quota"] = self.body["quota"].clone();
            } else {
                self.quota_at = std::time::Instant::now() - std::time::Duration::from_secs(20);
            }
            v["state"]["extended"] = json!(true);
            v["state"]["sidebar"] = json!(self.sidebar);
            let next = &v["state"];
            if next != &self.body {
                if next["running"] != self.body["running"]
                    || next["blocked"] != self.body["blocked"]
                {
                    self.nonce = token()
                }
                self.rev += 1;
                self.body = next.clone();
            }
            return Ok(
                json!({"rev":self.rev,"nonce":self.nonce,"state":if rev==self.rev{&Value::Null}else{&self.body}}),
            );
        }
        if self.body["waiting"] == true || self.identity.is_null() {
            return Err("等待 Codex 就绪，未执行操作".into());
        }
        if !matches!(
            op,
            "send" | "stop" | "draft" | "queue" | "unqueue" | "models" | "model" | "level" | "fast"
        ) && !(self.sidebar && matches!(op, "threads" | "switch_thread"))
        {
            return Err("当前共享不支持此操作".into());
        }
        if p["nonce"] != self.nonce
            || rev == 0
            || rev > self.rev
            || (op == "send" && rev != self.rev)
        {
            return Err("状态已变化，请刷新".into());
        }
        let args = if p["args"].is_object() {
            p["args"].clone()
        } else {
            json!({})
        };
        if ["attachments", "image", "name"]
            .iter()
            .any(|key| args.get(key).is_some())
        {
            return Err("Linux 助手暂不支持附件，未发送".into());
        }
        if matches!(op, "models" | "model" | "level" | "fast") {
            if self.body["running"] == true {
                return Err("请先中断任务再切换模型".into());
            }
            self.nonce = token();
            let result = probe(json!({"op":op,"identity":self.identity,"args":args}))?;
            self.rev += 1;
            return Ok(json!({"ok":true,"result":result}));
        }
        if matches!(op, "queue" | "unqueue") {
            if op == "unqueue" {
                let id = args["id"].as_str().ok_or("缺少队列编号")?;
                let index = self
                    .queue
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or("队列项不存在")?;
                self.queue.remove(index);
                if self.queue.is_empty() {
                    self.queue_error = None;
                }
            } else {
                let text = p["text"].as_str().ok_or("缺少文字")?;
                if self.queue.len() >= 8
                    || self.queue_error.is_some()
                    || text.trim().is_empty()
                    || text.len() > 16000
                    || text.contains(' ')
                    || self.body["blocked"] != false
                    || self.body["draft"].as_str().is_some_and(|s| !s.is_empty())
                    || (self.body["running"] != true && self.queue.is_empty())
                {
                    return Err("当前无法排队，请核对会话和草稿".into());
                }
                self.queue.push_back(Pending {
                    id: token(),
                    text: text.to_owned(),
                    args: args.clone(),
                });
            }
            self.nonce = token();
            self.rev += 1;
            return Ok(json!({"ok":true,"outbox":self.outbox()}));
        }
        if matches!(op, "threads" | "switch_thread") {
            if op == "switch_thread"
                && (args["from"] != self.identity[1] || !args["title"].is_string())
            {
                return Err("请刷新侧栏".into());
            }
            self.nonce = token();
            let result =
                probe(json!({"op":op,"identity":self.identity,"args":args,"sidebar":true}))?;
            if op == "switch_thread" {
                self.move_queue(args["title"].as_str().unwrap());
                self.identity[1] = args["title"].clone();
                self.body = json!({"title":args["title"],"turns":[],"loading":true,"blocked":true,"running":false,"extended":true,"sidebar":self.sidebar});
                self.quota_at = std::time::Instant::now() - std::time::Duration::from_secs(20);
                self.rev += 1;
            }
            return Ok(json!({"ok":true,"result":result}));
        }
        let text = p["text"].as_str().unwrap_or("");
        if matches!(op, "send" | "draft")
            && ((op == "send" && text.trim().is_empty())
                || !p["text"].is_string()
                || text.len() > 16000
                || text.contains('\0')
                || self.body["blocked"] != false
                || self.body["running"] != false)
        {
            return Err("请核对输入框和任务状态".into());
        }
        if op == "stop" && self.body["running"] != true {
            return Err("当前无运行任务".into());
        }
        self.nonce = token();
        probe(json!({"op":op,"identity":self.identity,"text":text,"args":args}))?;
        match op {
            "send" => {
                self.body["running"] = json!(true);
                self.body["draft"] = json!("");
            }
            "stop" => {
                self.body["running"] = json!(false);
            }
            "draft" => {
                self.body["draft"] = json!(text);
            }
            _ => {}
        }
        self.rev += 1;
        Ok(json!({"ok":true}))
    }
}
type Shared = (Arc<String>, Arc<Mutex<Session>>);
fn scanner(state: Arc<Mutex<Session>>) {
    let weak = Arc::downgrade(&state);
    std::thread::spawn(move || loop {
        let Some(state) = weak.upgrade() else { return };
        let request=state.try_lock().ok().map(|s|(
            s.nonce.clone(),
            json!({"op":"read","identity":if s.sidebar{&Value::Null}else{&s.identity},"sidebar":s.sidebar,"quota":s.quota_at.elapsed().as_secs()>=20})
        ));
        if let Some((generation, request)) = request {
            let result = desktop(request);
            if let Ok(mut s) = state.try_lock() {
                if s.nonce == generation {
                    let _ = s.handle(json!({"op":"read","rev":0}), |_| result);
                    s.deliver_queued(desktop);
                }
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    });
}
async fn api(
    State((key, s)): State<Shared>,
    headers: HeaderMap,
    Json(p): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let auth = headers
        .get("authorization")
        .map_or(&[][..], |v| v.as_bytes());
    if !bool::from(auth.ct_eq(key.as_bytes())) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":"配对已失效"})),
        );
    }
    if p["op"] == "read" {
        return match s.try_lock() {
            Ok(s) => (
                StatusCode::OK,
                Json(
                    json!({"rev":s.rev,"nonce":s.nonce,"outbox":s.outbox(),"state":if p["rev"].as_u64()==Some(s.rev){&Value::Null}else{&s.body}}),
                ),
            ),
            Err(_) => (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":"正在处理操作，请稍后刷新"})),
            ),
        };
    }
    let result = tokio::task::spawn_blocking(move || {
        s.try_lock()
            .map_err(|_| "助手忙，请重试")?
            .handle(p, desktop)
    })
    .await
    .unwrap_or_else(|_| Err("桌面操作异常".into()));
    match result {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => (StatusCode::CONFLICT, Json(json!({"error":e}))),
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arg = std::env::args().nth(1).unwrap_or_default();
    if arg == "--version" {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if arg == "--help" || arg == "-h" {
        println!("用法：codex-anywhere-assistant-linux <本机私网 IPv4 或 --probe> [--sidebar]\n--probe 只读探测，--sidebar 允许双向切换，Ctrl+C 退出。");
        return Ok(());
    }
    if arg.is_empty() || arg == "--gui" {
        let status = Command::new("/usr/bin/python3")
            .args(["-I", "-c", include_str!("gui.py")])
            .arg(std::env::current_exe()?)
            .status()?;
        if !status.success() {
            return Err("图形界面需要 python3-gi 和 gir1.2-gtk-3.0".into());
        }
        return Ok(());
    }
    if arg == "--headless" {
        println!("Linux 助手已启动（本机模式，未开启共享）。指定本机私网 IP 可启动扫码共享。Ctrl+C 退出。");
        let mut last = String::new();
        loop {
            let status = match desktop(json!({"op":"read"})) {
                Ok(_) => "Codex 已就绪".to_owned(),
                Err(e) => format!("等待 Codex 登录并打开对话：{e}"),
            };
            if status != last {
                println!("{status}");
                last = status;
            }
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        }
    }
    let sidebar = std::env::args().skip(2).any(|s| s == "--sidebar");
    let v = match desktop(json!({"op":"read","sidebar":sidebar,"quota":true})) {
        Ok(v) => v,
        Err(e) if arg == "--probe" => return Err(e.into()),
        Err(e) => {
            println!("等待 Codex 登录并打开对话：{e}。扫码后将自动共享首个就绪对话。");
            Value::Null
        }
    };
    if sidebar {
        println!("已允许双向跟随，扫码者能切换和操作其他对话。");
    }
    if !v.is_null() {
        println!(
            "Codex 已识别，执行中 {}，输入受限 {}",
            v["state"]["running"], v["state"]["blocked"]
        );
    }
    if arg == "--probe" {
        println!(
            "可识别侧栏行数 {}，额度记录 {}",
            v["state"]["sidebarCount"].as_u64().unwrap_or(0),
            v["state"]["quota"].is_object()
        );
        return Ok(());
    }
    let ip: Ipv4Addr = arg.parse()?;
    if !address(ip) {
        return Err("仅允许私网或 Tailscale 地址".into());
    }
    let socket = tokio::net::TcpListener::bind((ip, 47321)).await?;
    let key = token();
    let url = format!("http://{}/#{}", socket.local_addr()?, key);
    let qr = qrcode::QrCode::new(url.as_bytes())?;
    println!(
        "PAIR_JSON {}",
        json!({"url":url,"size":qr.width(),"modules":qr.to_colors().iter().map(|c|*c==qrcode::Color::Dark).collect::<Vec<_>>()})
    );
    println!(
        "扫码者可查看当前对话并发送或中断任务，请勿分享二维码。Ctrl+C 关闭。\n\x1b[30;107m{}\x1b[0m",
        qr.render::<char>()
            .dark_color('█')
            .light_color(' ')
            .module_dimensions(2, 1)
            .build()
    );
    let mut session = Session::new(v);
    session.sidebar = sidebar;
    let state = Arc::new(Mutex::new(session));
    scanner(state.clone());
    let app = Router::new()
        .route("/api", post(api))
        .layer(DefaultBodyLimit::max(100000))
        .with_state((Arc::new(format!("Bearer {key}")), state));
    axum::serve(socket, app).await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn view() -> Value {
        json!({"identity":[7,"chat"],"state":{"title":"chat","running":false,"blocked":false}})
    }
    #[test]
    fn private_only() {
        for ip in ["192.168.0.1", "100.64.0.1", "100.127.255.255"] {
            assert!(address(ip.parse().unwrap()))
        }
        for ip in ["0.0.0.0", "8.8.8.8", "100.128.0.1"] {
            assert!(!address(ip.parse().unwrap()))
        }
    }
    #[test]
    fn scope_and_follow() {
        let mut s = Session::new(view());
        let request = json!({"op":"threads","rev":1,"nonce":s.nonce});
        assert!(s.handle(request.clone(), |_| panic!()).is_err());
        s.sidebar = true;
        let list = s
            .handle(request, |_| {
                Ok(json!({"from":"chat","items":[{"title":"other"}]}))
            })
            .unwrap();
        assert_eq!(list["result"]["items"][0]["title"], "other");
        let key = s.nonce.clone();
        let mut other = view();
        other["identity"][1] = json!("other");
        other["state"]["title"] = json!("other");
        let v = s.handle(json!({"op":"read"}), |_| Ok(other)).unwrap();
        assert_ne!(v["nonce"], key);
        assert_eq!(v["state"]["title"], "other");
        assert!(s
            .handle(json!({"op":"stop","nonce":key,"rev":1}), |_| panic!())
            .is_err());
        let mut stranger = view();
        stranger["identity"][0] = json!(99);
        assert!(s.handle(json!({"op":"read"}), |_| Ok(stranger)).is_err());
    }
    #[test]
    fn rejects_attachment_before_desktop() {
        let mut s = Session::new(view());
        let req = json!({"op":"send","text":"test","args":{"image":"x"},"rev":1,"nonce":s.nonce});
        assert!(s.handle(req, |_| panic!()).is_err());
    }
    #[test]
    fn waiting_then_login_then_unavailable() {
        let mut s = Session::new(Value::Null);
        s.sidebar = true;
        let poll = json!({"op":"read"});
        let first = s.handle(poll.clone(), |_| Err("not ready".into())).unwrap();
        assert_eq!(first["state"]["waiting"], true);
        for op in ["draft", "send", "stop", "threads", "switch_thread"] {
            assert!(s
                .handle(json!({"op":op,"nonce":s.nonce,"rev":s.rev}), |_| panic!())
                .is_err());
        }
        let active = s.handle(poll.clone(), |_| Ok(view())).unwrap();
        assert_ne!(active["nonce"], first["nonce"]);
        assert_eq!(active["state"]["title"], "chat");
        let offline = s.handle(poll.clone(), |_| Err("logout".into())).unwrap();
        assert_ne!(offline["nonce"], active["nonce"]);
        assert_eq!(offline["state"]["blocked"], true);
        assert_eq!(
            s.handle(poll, |_| Ok(view())).unwrap()["state"]["title"],
            "chat"
        );
    }
    #[test]
    fn switching_hides_previous_content() {
        let mut s = Session::new(view());
        s.sidebar = true;
        s.body["turns"] = json!([{"a":"previous private content"}]);
        let key = s.nonce.clone();
        let req = json!({"op":"switch_thread","rev":1,"nonce":key,"args":{"from":"chat","title":"other"}});
        s.handle(req, |_| Ok(json!({"title":"other"}))).unwrap();
        assert_eq!(s.identity[1], "other");
        assert_eq!(s.body["turns"], json!([]));
        assert_eq!(s.body["loading"], true);
        assert_ne!(s.nonce, key);
    }
    #[test]
    fn queue_is_once_only_and_errors_pause() {
        let mut s = Session::new(view());
        s.body["running"] = json!(true);
        let make = |s: &Session, text: &str| json!({"op":"queue","text":text,"rev":s.rev,"nonce":s.nonce,"args":{}});
        let first = make(&s, "first");
        s.handle(first.clone(), |_| panic!()).unwrap();
        assert!(s.handle(first, |_| panic!()).is_err());
        s.handle(make(&s, "second"), |_| panic!()).unwrap();
        assert!(!s.deliver_queued(|_| panic!()));
        s.body["running"] = json!(false);
        assert!(s.deliver_queued(|r| {
            assert_eq!(r["text"], "first");
            Ok(json!({}))
        }));
        assert_eq!(s.queue.len(), 1);
        assert!(!s.deliver_queued(|_| panic!()));
        s.body["running"] = json!(false);
        assert!(s.deliver_queued(|_| Err("unconfirmed".into())));
        assert_eq!(s.queue.len(), 1);
        assert!(!s.deliver_queued(|_| panic!()));
        s.move_queue("other");
        assert!(s.queue.is_empty());
        s.identity[1] = json!("other");
        s.move_queue("chat");
        assert_eq!(s.queue.len(), 1);
        assert!(s.queue_error.is_some());
    }
    #[test]
    fn replay() {
        let mut s = Session::new(view());
        let r = s.handle(json!({"op":"read"}), |_| Ok(view())).unwrap();
        assert_eq!(r["state"]["title"], "chat");
        let send = json!({"nonce":r["nonce"],"rev":r["rev"],"op":"send","text":"你好"});
        s.handle(send.clone(), |req| {
            assert_eq!(req["identity"], view()["identity"]);
            Ok(json!({}))
        })
        .unwrap();
        assert!(s.handle(send, |_| panic!()).is_err());
    }
    #[test]
    fn stale_and_changed() {
        let mut s = Session::new(view());
        let mut v = view();
        v["identity"][1] = json!("other");
        assert!(s.handle(json!({"op":"read"}), |_| Ok(v)).is_err());
        let mut v = view();
        v["state"]["running"] = json!(true);
        let r = s.handle(json!({"op":"read","rev":1}), |_| Ok(v)).unwrap();
        assert!(s
            .handle(
                json!({"op":"send","rev":2,"nonce":r["nonce"],"text":"a"}),
                |_| panic!()
            )
            .is_err());
        s.handle(json!({"op":"stop","rev":2,"nonce":r["nonce"]}), |_| {
            Ok(json!({}))
        })
        .unwrap();
    }
    #[tokio::test]
    async fn cached_read_does_not_require_desktop_process() {
        let s = Arc::new(Mutex::new(Session::new(view())));
        let shared = (Arc::new("Bearer test".into()), s);
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer test".parse().unwrap());
        let (status, Json(body)) =
            api(State(shared), headers, Json(json!({"op":"read","rev":0}))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["state"]["title"], "chat");
    }
    #[tokio::test]
    async fn rejects_without_key() {
        let shared = (
            Arc::new("Bearer test".into()),
            Arc::new(Mutex::new(Session::new(view()))),
        );
        assert_eq!(
            api(State(shared), HeaderMap::new(), Json(json!({"op":"read"})))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
    }
}
