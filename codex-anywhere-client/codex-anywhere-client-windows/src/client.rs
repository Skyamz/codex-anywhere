use super::*;
use serde_json::json;
use std::{ffi::c_void, net::SocketAddrV4, ptr::null_mut};
use windows::Win32::Networking::WinHttp::*;

pub const READY: u32 = WM_APP + 197;
static ONLINE: AtomicBool = AtomicBool::new(false);
pub fn online() -> bool {
    ONLINE.load(Ordering::Relaxed)
}
#[derive(Clone)]
pub(super) struct Pair {
    addr: SocketAddrV4,
    key: String,
}
fn is_tail(addr: &SocketAddrV4) -> bool {
    matches!(addr.ip().octets(), [100, 64..=127, _, _])
}
// The same address range can be assigned by an ISP. Check the selected
// interface before sending a bearer token, including after VPN reconnects.
fn tail_route(addr: &SocketAddrV4) -> bool {
    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetBestInterface(dst: u32, index: *mut u32) -> u32;
        fn ConvertInterfaceIndexToLuid(index: u32, luid: *mut u64) -> u32;
        fn ConvertInterfaceLuidToAlias(luid: *const u64, alias: *mut u16, len: usize) -> u32;
    }
    let mut index = 0;
    let mut luid = 0;
    let mut alias = [0u16; 257];
    unsafe {
        if GetBestInterface(u32::from_ne_bytes(addr.ip().octets()), &mut index) != 0
            || ConvertInterfaceIndexToLuid(index, &mut luid) != 0
            || ConvertInterfaceLuidToAlias(&luid, alias.as_mut_ptr(), alias.len()) != 0
        {
            return false;
        }
    }
    String::from_utf16_lossy(&alias[..alias.iter().position(|x| *x == 0).unwrap_or(alias.len())])
        .eq_ignore_ascii_case("Tailscale")
}
impl Pair {
    pub(super) fn parse(s: &str) -> Option<Self> {
        let (endpoint, key) = s.trim().strip_prefix("http://")?.split_once("/#")?;
        let addr = endpoint.parse::<SocketAddrV4>().ok()?;
        if (!addr.ip().is_private() && !is_tail(&addr))
            || addr.port() == 0
            || key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        Some(Self {
            addr,
            key: key.into(),
        })
    }
    pub(super) fn call(&self, data: Value) -> std::result::Result<(u32, Value), ()> {
        if is_tail(&self.addr) && !tail_route(&self.addr) {
            return Err(());
        }
        unsafe { self.post(data).map_err(|_| ()) }
    }
    unsafe fn post(&self, data: Value) -> Result<(u32, Value)> {
        use windows::core::PCWSTR;
        let nil = PCWSTR::null();
        let http = Handle::new(WinHttpOpen(
            w!("Codex Anywhere"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            nil,
            nil,
            0,
        ))?;
        WinHttpSetTimeouts(http.0, 2000, 2500, 4000, 18000)?;
        let conn = Handle::new(WinHttpConnect(
            http.0,
            &HSTRING::from(self.addr.ip().to_string()),
            self.addr.port(),
            0,
        ))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            w!("POST"),
            w!("/api"),
            nil,
            nil,
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(0),
        ))?;
        let disable =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(
            Some(req.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable.to_ne_bytes()),
        )?;
        let headers: Vec<u16> = format!(
            "Content-Type: application/json\r\nAuthorization: Bearer {}\r\n",
            self.key
        )
        .encode_utf16()
        .collect();
        let body = data.to_string();
        let n = body.len() as u32;
        WinHttpSendRequest(req.0, Some(&headers), Some(body.as_ptr().cast()), n, n, 0)?;
        WinHttpReceiveResponse(req.0, null_mut())?;
        let mut code = 0u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            nil,
            Some((&mut code as *mut u32).cast()),
            &mut 4u32,
            null_mut(),
        )?;
        let mut bytes = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut size = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as _, &mut size)?;
            if size == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..size as usize]);
            if bytes.len() > 16 * 1024 * 1024 {
                return Err(E_FAIL.into());
            }
        }
        Ok((
            code,
            serde_json::from_slice(&bytes).map_err(|_| windows::core::Error::from(E_FAIL))?,
        ))
    }
}
struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Self> {
        if p.is_null() {
            Err(windows::core::Error::from_win32())
        } else {
            Ok(Self(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

#[derive(Default)]
struct Client {
    pair: Option<Pair>,
    rev: u64,
    nonce: String,
    view: Value,
    busy: bool,
    queued: Option<(String, u64)>,
    epoch: u64,
    error: String,
    width: i32,
}
static STATE: std::sync::LazyLock<Mutex<Client>> = std::sync::LazyLock::new(Default::default);
struct Reply {
    epoch: u64,
    command: Option<String>,
    response: std::result::Result<(u32, Value), ()>,
}
static RESULTS: Mutex<Vec<Reply>> = Mutex::new(Vec::new());

unsafe fn pairing(h: HWND, yes: bool) {
    let key = GetDlgItem(h, 151).unwrap_or_default();
    let ed = GetDlgItem(h, 14).unwrap_or_default();
    for (c, show) in [(key, yes), (ed, !yes)] {
        let _ = SetWindowTextW(c, w!(""));
        let _ = ShowWindow(c, if show { SW_SHOWNA } else { SW_HIDE });
    }
    let _ = SetWindowTextW(
        GetDlgItem(h, 150).unwrap_or_default(),
        if yes { w!("连接") } else { w!("断开") },
    );
    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(if yes { key } else { ed });
    set_stop_mode(h, false);
    if yes {
        let ed = GetDlgItem(h, 10).unwrap_or_default();
        let _ = SetWindowTextW(ed, w!(""));
        preview::install(Vec::new());
        let record = json!({"reply":"连接 Windows 助手\n\n1.  在主机助手中选择「局域网电脑共享」或「Tailscale 跨网共享」。\n2.  确认共享并复制电脑配对链接。\n3.  将完整链接粘贴到下方，按回车连接。\n\n配对链接允许操作当前会话，请勿转发。","headings":["连接 Windows 助手"]});
        render(h, &[record]);
        status(h, "等待配对 · 局域网或 Tailscale");
    }
}
pub unsafe fn init(h: HWND) {
    let key = GetDlgItem(h, 151).unwrap_or_default();
    SendMessageW(
        key,
        0x1501,
        WPARAM(1),
        LPARAM(w!("粘贴主机配对链接").0 as _),
    );
    SendMessageW(key, 0xc5, WPARAM(160), LPARAM(0));
    pairing(h, true);
}
unsafe fn render(h: HWND, rows: &[Value]) {
    let ed = GetDlgItem(h, 10).unwrap_or_default();
    let (body, marks) = summary(rows);
    let pos = scroll::save(ed);
    SendMessageW(ed, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    display(ed, &body);
    preview::install(marks);
    SendMessageW(ed, 0xb1, WPARAM(i32::MAX as _), LPARAM(-1));
    SendMessageW(ed, WM_SETREDRAW, WPARAM(1), LPARAM(0));
    scroll::restore(ed, pos, false);
    let _ = InvalidateRect(ed, None, false);
}
unsafe fn disconnect(h: HWND) {
    let mut s = STATE.lock().unwrap();
    *s = Client {
        epoch: s.epoch + 1,
        ..Default::default()
    };
    drop(s);
    ONLINE.store(false, Ordering::Relaxed);
    pairing(h, true);
}
pub unsafe fn action(h: HWND, top: bool) {
    let mut s = STATE.lock().unwrap();
    if s.pair.is_none() {
        let mut key = [0u16; 180];
        let edit = GetDlgItem(h, 151).unwrap_or_default();
        let n = GetWindowTextW(edit, &mut key);
        let Some(pair) = Pair::parse(&String::from_utf16_lossy(&key[..n as usize])) else {
            drop(s);
            status(h, "请粘贴完整的主机配对链接，包含 # 后的配对密钥");
            return;
        };
        s.pair = Some(pair);
        drop(s);
        pairing(h, false);
        status(h, "正在连接主机…");
        poll(h, None);
        return;
    }
    drop(s);
    if top {
        disconnect(h);
        return;
    }
    if !online() {
        status(h, "正在重连，请稍后再试");
        return;
    }
    let stop = STOP_MODE.load(Ordering::SeqCst);
    let text = if stop { String::new() } else { input(h) };
    if !stop && (text.trim().is_empty() || text.len() > 16000) {
        status(h, "请输入有效指令，最多 16000 字节");
        return;
    }
    poll(h, Some(text));
}
pub unsafe fn poll(h: HWND, command: Option<String>) {
    let mut s = STATE.lock().unwrap();
    let Some(pair) = s.pair.clone() else { return };
    if s.busy {
        // A click during a read must not disappear or turn into a different action.
        if let Some(text) = command {
            if s.queued.is_none() {
                s.queued = Some((text, s.rev));
            }
        }
        return;
    }
    if let Some(text) = &command {
        if s.view["blocked"] == true && !text.is_empty() {
            drop(s);
            status(h, "请先在主机处理草稿、附件或待确认的问题");
            return;
        }
    }
    let op = match command.as_deref() {
        None => "read",
        Some("") => "stop",
        _ => "send",
    };
    let data = json!({"op":op,"rev":s.rev,"nonce":s.nonce,"text":command,"args":{"base":""}});
    let epoch = s.epoch;
    s.busy = true;
    drop(s);
    if command.is_some() {
        ONLINE.store(false, Ordering::Relaxed);
        status(
            h,
            if op == "stop" {
                "正在中断…"
            } else {
                "正在发送…"
            },
        );
    }
    let owner = h.0 as usize;
    std::thread::spawn(move || {
        let response = pair.call(data);
        RESULTS.lock().unwrap().push(Reply {
            epoch,
            command,
            response,
        });
        let _ = PostMessageW(HWND(owner as _), READY, WPARAM(0), LPARAM(0));
    });
}
pub unsafe fn ready(h: HWND) {
    let results = std::mem::take(&mut *RESULTS.lock().unwrap());
    for Reply {
        epoch,
        command,
        response,
    } in results
    {
        let mut s = STATE.lock().unwrap();
        if epoch != s.epoch {
            continue;
        }
        s.busy = false;
        if matches!(response, Ok((401, _))) {
            drop(s);
            disconnect(h);
            status(h, "配对已失效，请重新配对");
            continue;
        }
        let mut area = RECT::default();
        let _ = GetClientRect(h, &mut area);
        let mut draw = area.right != s.width;
        let mut sent = None;
        let tail = s.pair.as_ref().is_some_and(|p| is_tail(&p.addr));
        let network = if tail { "Tailscale " } else { "局域网" };
        let online;
        let message;
        match response {
            Ok((200, data))
                if command.is_none() && data["nonce"].is_string() && data["rev"].is_u64() =>
            {
                if data["state"]["turns"].is_array() {
                    s.view = data["state"].clone();
                    if s.view["draft"].as_str().is_some_and(|t| !t.is_empty())
                        || s.view["question"].is_object()
                        || s.view["mobileAttachment"] == true
                    {
                        s.view["blocked"] = json!(true);
                    }
                    draw = true;
                }
                s.rev = data["rev"].as_u64().unwrap();
                s.nonce = data["nonce"].as_str().unwrap().into();
                online = s.view["turns"].is_array();
                message = if !s.error.is_empty() {
                    s.error.clone()
                } else {
                    let phase = if s.view["running"] == true {
                        " · 正在处理…"
                    } else if s.view["blocked"] == true {
                        " · 请先处理主机草稿或问题"
                    } else {
                        ""
                    };
                    format!(
                        "{network}已连接{phase} · {}",
                        s.view["title"].as_str().unwrap_or("")
                    )
                };
            }
            Ok((200, d)) if command.is_some() && d["ok"] == true => {
                online = false;
                s.error.clear();
                sent = command.clone();
                message = "正在同步…".into();
            }
            Ok((_, v)) => {
                online = false;
                message = v["error"].as_str().unwrap_or("等待主机同步").to_owned();
                if command.is_some() {
                    s.error = message.clone();
                }
            }
            _ => {
                online = false;
                if command.is_some() {
                    s.error = "指令结果未知，请核对记录后再试".into();
                }
                message = if tail {
                    "主机不可达，正在重连 · 请检查 Tailscale 路由及共享状态"
                } else {
                    "主机不可达，正在重连 · 若共享已关闭请断开并重新配对"
                }
                .into();
            }
        }
        let running = s.view["running"] == true;
        let rows = if draw && online {
            s.width = area.right;
            s.view["turns"].as_array().map(|list|list.iter().map(|t|json!({"question":t["q"],"reply":t["a"],"headers":t["headers"],"headings":t["headings"]})).collect::<Vec<_>>())
        } else {
            None
        };
        let pending = s.queued.take();
        let revision = s.rev;
        drop(s);
        ONLINE.store(online, Ordering::Relaxed);
        if let Some(rows) = rows {
            render(h, &rows);
        }
        if let Some(ref text) = sent {
            if !text.is_empty() && input(h) == *text {
                let _ = SetWindowTextW(GetDlgItem(h, 14).unwrap_or_default(), w!(""));
            }
        }
        set_stop_mode(h, running);
        status(h, &message);
        let _ = InvalidateRect(GetDlgItem(h, 150).unwrap_or_default(), None, false);
        if command.is_some() {
            poll(h, None);
        } else if let Some((text, rev)) = pending {
            if online
                && rev == revision
                && running == text.is_empty()
                && (running || text == input(h))
            {
                poll(h, Some(text));
            } else {
                status(h, "主机状态已变化，请确认后重试");
            }
        }
    }
}
#[test]
fn private_pair_only() {
    let key = "a".repeat(64);
    assert!(Pair::parse(&format!("http://192.168.1.5:3000/#{key}")).is_some());
    assert!(Pair::parse(&format!("http://100.64.0.1:443/#{key}")).is_some());
    for bad in [
        "100.63.255.255:1",
        "100.128.0.1:3",
        "127.0.0.1:1",
        "8.8.8.8:2",
        "host:5",
        "10.0.0.1:0",
        "10.0.0.1:2/x",
    ] {
        assert!(Pair::parse(&format!("http://{bad}/#{key}")).is_none());
    }
}

#[cfg(test)]
#[path = "linux_e2e.rs"]
mod linux_e2e;
