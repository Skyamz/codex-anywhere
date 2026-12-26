use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use codex_anywhere::probe::{
    self, add_menu, attachments, changes, composer_actions as ca, models, questions,
};
use std::path::{Path, PathBuf};
type Checked<T> = std::result::Result<T, &'static str>;
pub(super) type Media = std::collections::HashMap<PathBuf, String>;
const LIMIT: u64 = 12 * 1024 * 1024;
pub(super) fn enable(s: &Session) {
    s.android.store(true, Ordering::SeqCst);
    #[cfg(test)]
    if s.bound.is_none() {
        s.record(None,json!({"extended":true,"multiImage":true,"level":2,"demo":true,"title":"移动端联调","model":"GPT · 演示","fast":true,
            "running":false,"draft":"","widget":{"mode":"帮我批准","goal":"进行中的目标 · 验证移动端同步","toggle":"暂停目标"},
            "turns":[{"q":"手机端可以做什么？","a":"局域网同步已连接\n你可以发送测试消息，也可以在回复过程中点击停止。\n功能\t状态\n消息实时同步\t✅ 已连接\n表格与图片预览\t✅ 可使用\n\n这是一段模拟对话，不会操作真实 Codex。","headers":["功能"],"headings":["局域网同步已连接"],"details":[["已运行 2 条命令",[ "cargo test --offline","adb shell getprop sys.boot_completed" ]]],"images":[{"id":"example","name":"应用图标"}],"downloads":[{"id":"example","name":"codex-anywhere.png"}]}]}));
        if std::env::var("ANYWHERE_UI16").as_deref() == Ok("1") {
            let mut v = s.snapshot.lock().unwrap().body.clone();
            v["title"] = json!("Android 界面检查");
            v["widget"] = json!({"mode":"默认权限"});
            v["turns"] = json!([{
                "number":17,"q":"检查一下新版的图标和布局",
                "a":"已运行 2 条命令\n已查看 2 张图片\n## 检查结果\n| 检查项 | 状态 |\n| --- | --- |\n| 图标边缘 | 清晰 |\n| 小屏布局 | 已适配 |",
                "details":[["已运行 2 条命令",["cargo test --offline --release --bin codex-anywhere remote::tests::remote_menu_contains_only_sharing_routes"]]],
                "images":[{"id":"example","name":"应用图标.png","original":true},{"id":"second","name":"图标副本.png"}],
                "viewed":[{"label":"已查看 2 张图片","ids":["example","second"]}],
                "changes":{"title":"已编辑 2 个文件","added":"+19","removed":"-4","files":[["src/android.rs","+12","-3"],["src/remote.rs","+7","-1"]]}
            }]);
            s.record(None, v);
        }
    }
}
fn add_media(old: &Media, fresh: &mut Media, path: PathBuf) -> Option<Value> {
    if !path.is_file()
        || path.metadata().ok()?.len() > LIMIT
        || path.symlink_metadata().ok()?.is_symlink()
    {
        return None;
    }
    let id = fresh
        .entry(path.clone())
        .or_insert_with(|| old.get(&path).cloned().unwrap_or_else(token));
    Some(json!({"id":id,"name":path.file_name()?.to_string_lossy()}))
}
fn photo(folder: Option<&Path>, old: &Media, fresh: &mut Media, v: &Value) -> Option<Value> {
    let name = v.as_str()?;
    if name.contains(['/', '\\', ':']) || !images::supported(Path::new(name)) {
        return None;
    }
    let cached = folder?.join(name);
    if let Some(original) = viewer::original_for(&cached) {
        if let Some(mut item) = add_media(old, fresh, original) {
            item["original"] = json!(true);
            return Some(item);
        }
    }
    add_media(old, fresh, cached)
}
pub(super) fn view(s: &Session, u: &Value, records: &[Value]) -> Value {
    snapshot_in(s, u, records, images::folder().as_deref())
}
fn snapshot_in(s: &Session, u: &Value, records: &[Value], folder: Option<&Path>) -> Value {
    let mut old = s.media.lock().unwrap();
    let mut fresh = Media::new();
    let mut turns = Vec::new();
    for r in records
        .iter()
        .rev()
        .filter(|r| r["record_title"] == u["title"])
        .take(100)
    {
        let photos: Vec<_> = r["photos"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| photo(folder, &old, &mut fresh, v))
            .collect();
        // Keep a flat list for 1.1 clients. Positions reference only session media IDs.
        let mut images = Vec::new();
        let mut register = |file: &Value| {
            let item = photo(folder, &old, &mut fresh, file)?;
            let id = item["id"].clone();
            if !images.contains(&item) {
                images.push(item)
            }
            Some(id)
        };
        let mut inline = vec![];
        for pic in r["inline"].as_array().into_iter().flatten() {
            if let Some(line) = pic[1].as_u64() {
                inline.push(json!({"line":line,"id":register(&pic[2])}));
            }
        }
        for pic in r["illustrations"].as_array().into_iter().flatten() {
            register(pic);
        }
        let mut viewed = vec![];
        for g in r["viewed"].as_array().into_iter().flatten() {
            let Some(label) = g["label"].as_str() else {
                continue;
            };
            let ids: Vec<_> = g["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(&mut register)
                .collect();
            viewed.push(json!({"label":label,"ids":ids}));
        }
        let downloads: Vec<_> = r["links"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let label = e[1].as_str()?;
                let path = links::local_zip(label).or_else(|| {
                    // Match only published builds next to the host, never a caller-provided path.
                    let known = [
                        "codex-anywhere-android-1.0.3.apk",
                        "codex-anywhere-android-1.1.0.apk",
                        "codex-anywhere-android-1.2.0.apk",
                        "codex-anywhere-android-1.3.0.apk",
                        "codex-anywhere-0.17.0-win64.zip",
                        "codex-anywhere-android-1.3.0-win-0.17.0-source.zip",
                        "codex-anywhere-0.16.1-win64.zip",
                        "codex-anywhere-0.16.0-win64.zip",
                        "codex-anywhere-cross-device-0.16.0.zip",
                        "codex-anywhere-android-1.2.0-win-0.16.0-source.zip",
                        "codex-anywhere-0.16.0-rust-source-icons.zip",
                        "codex-anywhere-cross-device-0.15.2.zip",
                        "codex-anywhere-android-1.1.0-win-0.15.2-source.zip",
                        "codex-anywhere-0.15.2-rust-source-icons.zip",
                        "codex-anywhere-0.15.2-win64.zip",
                        "codex-anywhere-cross-device-0.15.1.zip",
                        "codex-anywhere-android-1.1.0-win-0.15.1-source.zip",
                        "codex-anywhere-0.15.1-rust-source-icons.zip",
                        "codex-anywhere-0.15.1-win64.zip",
                        "codex-anywhere-cross-device-0.15.0.zip",
                        "codex-anywhere-android-1.1.0-win-0.15.0-source.zip",
                        "codex-anywhere-0.15.0-rust-source-icons.zip",
                        "codex-anywhere-0.15.0-win64.zip",
                        "codex-anywhere-android-source.zip",
                        "codex-anywhere-cross-device.zip",
                    ];
                    let file = known.into_iter().find(|name| label == *name)?;
                    Some(std::env::current_exe().ok()?.with_file_name(file))
                })?;
                add_media(&old, &mut fresh, path)
            })
            .collect();
        turns.push(json!({"q":r["question"],"a":r["reply"].as_str().map(|s|clean(s.trim_matches(['\r', '\n']))),"headers":r["headers"],"headings":r["headings"],
            "photos":photos,"images":images,"inline":inline,"viewed":viewed,"downloads":downloads,"number":r["record_number"],"details":r["details"],"changes":r["changes"]}));
    }
    turns.reverse();
    *old = fresh;
    json!({"extended":true,"multiImage":true,"turns":turns,"title":u["title"],"model":u["model"],"fast":u["fast"],
        "draft":u["draft"].as_str().map(sync_text),"question":u["question_card"],"widget":u["widget"],"running":responding(u),
        "blocked":u["question_card"].is_object()||u["away"]==true||u["files"].as_array().is_some_and(|f|!f.is_empty())||!u["draft"].is_string()})
}
fn media_body(bytes: Vec<u8>, raw: bool) -> Response {
    if raw {
        bytes.into_response()
    } else {
        Json(json!({"data":STANDARD.encode(bytes)})).into_response()
    }
}
pub(super) fn media(s: &Session, id: &str, raw: bool) -> Response {
    #[cfg(test)]
    if s.bound.is_none() && matches!(id, "example" | "second") {
        return media_body(include_bytes!("../assets/codex-anywhere.png").to_vec(), raw);
    }
    let missing = || fail(StatusCode::NOT_FOUND, "文件不可用");
    if s.snapshot.lock().unwrap().at.elapsed() > Duration::from_secs(8)
        || PAUSED.load(Ordering::SeqCst)
    {
        return missing();
    }
    let file = s
        .media
        .lock()
        .unwrap()
        .iter()
        .find(|(_, v)| v.as_str() == id)
        .map(|(k, _)| k.clone());
    let Some(path) = file else { return missing() };
    let Ok(meta) = path.symlink_metadata() else {
        return missing();
    };
    if !meta.is_file() || meta.len() > LIMIT {
        return missing();
    }
    let Ok(bytes) = std::fs::read(path) else {
        return missing();
    };
    if bytes.len() > LIMIT as usize || !s.live.load(Ordering::SeqCst) {
        return missing();
    }
    media_body(bytes, raw)
}
pub(super) fn select_goal(op: &str, args: &Value) -> bool {
    let value = &args["value"];
    op == "tool"
        && (value["shortcut"] == "goal"
            || (value["shortcut"].is_null()
                && matches!(value["group"].as_str(), Some("添加" | "Add"))
                && matches!(
                    value["title"]
                        .as_str()
                        .and_then(|s| s.split_whitespace().next()),
                    Some("目标" | "Goal")
                )))
}
pub(super) fn goal_mode(view: &Value) -> bool {
    ca::goal_draft(&view["widget"])
}
pub(super) fn same_goal_context(a: &Value, b: &Value) -> bool {
    let (wa, wb) = (&a["widget"], &b["widget"]);
    [
        "title",
        "draft",
        "question",
        "running",
        "blocked",
        "mobileAttachment",
        "extended",
    ]
    .iter()
    .all(|&k| a[k] == b[k])
        && ["hint", "chip", "toggle", "clear", "edit", "mode"]
            .iter()
            .all(|&k| wa[k] == wb[k])
        && ca::split_clock(wa["goal"].as_str().unwrap_or("")).0
            == ca::split_clock(wb["goal"].as_str().unwrap_or("")).0
}
pub(super) fn command_matches(view: &Value, args: &Value) -> bool {
    let Some(n) = args["number"].as_u64() else {
        return false;
    };
    let Some(row) = view["turns"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["number"] == n))
    else {
        return false;
    };
    let label = args["label"].as_str();
    if let Some(index) = args["group"].as_u64() {
        let actual = &row["details"][index as usize][0];
        return actual.is_string() && (args["label"].is_null() || actual.as_str() == label);
    }
    // A completed turn may only expose a collapsed activity summary. The desktop
    // worker resolves its UIA button by the exact conversation and question.
    args["summary"] == true
        && row["a"].as_str().is_some_and(|body| {
            body.lines().any(|s| {
                Some(s.trim()) == label
                    && (s.starts_with("用时 ")
                        || s.starts_with("Worked for ")
                        || probe::command_count(s).is_some())
            })
        })
}
pub(super) fn tool(op: &str) -> bool {
    matches!(
        op,
        "draft"
            | "commands"
            | "models"
            | "model"
            | "fast"
            | "level"
            | "modes"
            | "mode"
            | "answer"
            | "goal"
            | "changes"
            | "tools"
            | "tool"
            | "history"
            | "threads"
            | "switch_thread"
    )
}
#[cfg(test)]
pub(super) fn demo(view: &mut Value, op: &str, args: &Value) -> Value {
    let v = &args["value"];
    match op {
        "commands" if args["number"] == 17 && args["group"] == 0 => {
            view["turns"][0]["details"][0][1]=json!(["cargo test --offline --release --bin codex-anywhere remote::tests::remote_menu_contains_only_sharing_routes","cargo build --release"]);
        }
        "draft" => view["draft"] = args["text"].clone(),
        "models" => {
            return json!({"rows":[["GPT · 演示",view["model"]=="GPT · 演示",true],["Mini · 演示",view["model"]=="Mini · 演示",true]],"fast":view["fast"],"level":[view["level"],4]})
        }
        "model" if v.is_string() => view["model"] = v.clone(),
        "level" if v.as_u64().is_some_and(|i| (1..=4).contains(&i)) => view["level"] = v.clone(),
        "fast" if v.is_boolean() => view["fast"] = v.clone(),
        "modes" => return json!([["帮我批准", true], ["默认权限", true], ["演示禁用", false]]),
        "mode" => view["widget"]["mode"] = v.clone(),
        "tool" if select_goal(op, args) => {
            view["widget"]["hint"] = json!("描述你的目标");
            view["widget"]["chip"] = json!("取消目标");
        }
        "tool" => {
            view["question"] = json!({"prompt":"接下来的界面预览，你希望优先查看哪种布局？","items":[{"option":true,"name":"方案一 · 紧凑布局","enabled":true,"selected":true},{"option":true,"name":"方案二 · 大图布局","enabled":true,"selected":false},{"option":false,"name":"提交","enabled":true}]})
        }
        "tools" => return json!([{"title":"计划","enabled":true},{"title":"目标","enabled":true}]),
        "goal" if v == "chip" => {
            view["widget"]["hint"] = json!("");
            view["widget"]["chip"] = json!("");
        }
        "goal" if v == "toggle" => {
            let pause = view["widget"]["toggle"] == "暂停目标";
            view["widget"]["toggle"] = json!(if pause {
                "继续目标"
            } else {
                "暂停目标"
            });
            view["widget"]["goal"] = json!(if pause {
                "目标已暂停"
            } else {
                "进行中的目标 · 验证移动端同步"
            });
        }
        "answer" => {
            if !view["question"].is_object() {
                return Value::Null;
            }
            if v == 2 {
                view["choice"] = view["question"]["items"][1]["selected"].clone();
                view["question"] = Value::Null
            } else if let Some(index) = v.as_u64().filter(|n| *n < 2) {
                for n in 0..2 {
                    view["question"]["items"][n]["selected"] = json!(n == index as usize);
                }
            }
        }
        _ => (),
    }
    Value::Null
}
pub(super) fn attachment_data(args: &Value) -> Checked<(String, Vec<u8>)> {
    let ext = Path::new(args["name"].as_str().unwrap_or(""))
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "gif"
            | "bmp"
            | "pdf"
            | "txt"
            | "md"
            | "csv"
            | "json"
            | "docx"
            | "xlsx"
            | "pptx"
            | "zip"
            | "rs"
            | "java"
            | "kt"
            | "xml"
    ) {
        return Err("不支持此文件类型");
    }
    let data = STANDARD
        .decode(args["image"].as_str().ok_or("缺少附件")?)
        .map_err(|_| "附件编码错误")?;
    if data.is_empty() || data.len() > 8 * 1024 * 1024 {
        return Err("附件大小超限");
    }
    Ok((ext, data))
}
// Only this pairing and the exact turn which opened the file picker may resume it.
// Never infer ownership from a filename prefix, an earlier pairing or a client flag.
pub(super) fn has_upload(args: &Value) -> bool {
    args["image"].is_string() || !args["attachments"].is_null()
}
type Batch = Vec<(String, Vec<u8>)>;
pub(super) fn batch_data(args: &Value) -> Checked<Batch> {
    if args["attachments"].is_null() {
        return Ok(vec![attachment_data(args)?]);
    }
    let items = args["attachments"].as_array().ok_or("无效的图片列表")?;
    if !(2..=6).contains(&items.len()) || !args["image"].is_null() {
        return Err("一次可添加 2 到 6 张图片");
    }
    let mut batch = vec![];
    let mut total = 0;
    for item in items {
        let (ext, bytes) = attachment_data(item)?;
        if !matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
        ) {
            return Err("多选仅支持图片");
        }
        total += bytes.len();
        if total > 12 * 1024 * 1024 {
            return Err("图片总量不能超过 12 MB");
        }
        batch.push((ext, bytes));
    }
    Ok(batch)
}
pub(super) struct Staged {
    target: Target,
    names: Vec<String>,
    batch: Batch,
}
impl Staged {
    fn matches(&self, t: &Target, files: &[String]) -> bool {
        &self.target == t
            && files.len() == self.names.len()
            && self.names.iter().all(|name| files.contains(name))
    }
    fn resume(&self, t: &Target, args: &Value) -> Checked<Vec<String>> {
        if &self.target != t || batch_data(args)? != self.batch {
            return Err("手机附件已更换，请先在 Codex 移除之前的附件");
        }
        Ok(self.names.clone())
    }
}
pub(super) fn files_allowed(
    s: &Session,
    t: &Target,
    files: &[String],
    op: &str,
    args: &Value,
) -> bool {
    files.is_empty()
        || (s.android.load(Ordering::SeqCst)
            && (op == "draft" || (op == "send" && has_upload(args)))
            && s.staged
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|p| p.matches(t, files)))
}
pub(super) fn composer_state(s: &Session, t: &Target, u: &Value, v: &mut Value) {
    let mut stage = s.staged.lock().unwrap();
    let owned = stage.as_ref().is_some_and(|p| {
        serde_json::from_value::<Vec<String>>(u["files"].clone()).is_ok_and(|f| p.matches(t, &f))
    });
    if !owned && !s.busy.load(Ordering::SeqCst) && u["files"].is_array() && u["draft"].is_string() {
        *stage = None;
    }
    if owned {
        v["mobileAttachment"] = json!(true);
        // The new attachment row can itself make the scroll-to-bottom button appear.
        v["blocked"] = json!(u["question_card"].is_object() || !u["draft"].is_string());
    }
}
#[cfg(test)]
fn upload(args: &Value) -> Checked<PathBuf> {
    let (ext, data) = attachment_data(args)?;
    save_upload(&ext, &data)
}
fn save_upload(ext: &str, data: &[u8]) -> Checked<PathBuf> {
    let path = std::env::temp_dir().join(format!("codex-anywhere-{}.{}", token(), ext));
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| "无法保存附件")?;
    f.write_all(data).map_err(|_| "无法保存附件")?;
    Ok(path)
}
fn switch_title<'a>(view: &Value, args: &'a Value, pending: bool) -> Checked<&'a str> {
    let next = args["title"].as_str().filter(|v| !v.trim().is_empty()).ok_or("缺少对话标题")?;
    if view["title"].as_str().is_none() || args["from"] != view["title"] || next == view["title"] {
        return Err("对话已变化，请刷新列表");
    }
    if pending { return Err("请先处理待发队列"); }
    if view["question"].is_object() { return Err("请先回答当前问题"); }
    if view["mobileAttachment"] == true { return Err("请先处理手机上传的附件"); }
    if view["draft"] != "" || view["phoneDraft"] == true || goal_mode(view) {
        return Err("请先处理当前输入框中的草稿或目标");
    }
    Ok(next)
}

pub(super) fn rebind(s: &Session, from: &Target, to: Target) -> Checked<()> {
    let mut bound = s.bound.as_ref().ok_or("没有绑定对话")?.lock().unwrap();
    if !s.sidebar.load(Ordering::SeqCst) || !s.live.load(Ordering::SeqCst) || !bound.same_session(from) {
        return Err("共享已关闭或对话已变化");
    }
    // Block every old action until a fresh scan supplies the new transcript and nonce.
    s.record(None, Value::Null);
    s.snapshot.lock().unwrap().buffer = None;
    s.media.lock().unwrap().clear();
    s.staged.lock().unwrap().take();
    s.receipt.lock().unwrap().take();
    let mut queue=s.outbox.lock().unwrap();
    let mut parked=s.parked.lock().unwrap();
    if queue.pending(){
        queue.park()?;
        parked.insert(from.conversation().to_owned(),std::mem::take(&mut *queue));
    }
    *queue=parked.remove(to.conversation()).unwrap_or_default();
    *bound = to;
    Ok(())
}

pub(super) fn perform(s: &Session, t: Target, j: &Job) -> Checked<Value> {
    let active =
        || s.live.load(Ordering::SeqCst) && !PAUSED.load(Ordering::SeqCst) && !j.result.is_closed();
    let (view, desktop_base) = {
        let snap = s.snapshot.lock().unwrap();
        if snap.nonce != j.generation || !snap.accepts(&j.op, &j.args, j.rev) {
            return Err("状态已变化");
        }
        (snap.body.clone(), snap.desktop_base().map(str::to_owned))
    };
    let value = &j.args["value"];
    let bad = "无效的操作";
    if !active() {
        return Err("已停止共享");
    }
    match j.op.as_str() {
        "threads" | "switch_thread" => {
            if !s.sidebar.load(Ordering::SeqCst) { return Err("未授权切换对话"); }
            if j.op == "threads" { return probe::sidebar(&t, None, &active); }
            let next = switch_title(&view, &j.args, s.outbox.lock().unwrap().pending())?;
            let readback = probe::sidebar(&t, Some(next), &active)?;
            if !active() || readback["title"] != next { return Err("切换未确认"); }
            let fresh = t.switched(next.to_owned(), readback["question"].as_str().ok_or(bad)?.to_owned());
            rebind(s, &t, fresh)?;
            return Ok(json!({"title":next}));
        }
        "commands" => {
            let n = j.args["number"].as_u64().ok_or(bad)?;
            let group = j.args["group"].as_u64().map(|g| g as usize);
            if !command_matches(&view, &j.args) {
                return Err(bad);
            }
            commands::request_group(view["title"].as_str().ok_or(bad)?.into(), n as usize, group);
        }
        "draft" | "send" | "stop" => {
            if j.op == "stop" {
                return probe::paired_command(t, None, &active).map(|_| Value::Null);
            }
            let base = j.args["base"].as_str().unwrap_or("");
            if view["draft"].as_str().map(sync_text) != Some(sync_text(base)) {
                return Err("主机草稿有变化，请核对");
            }
            let base = desktop_base.as_deref().ok_or("主机草稿已变化，请刷新")?;
            let mut files = vec![];
            if view["mobileAttachment"] == true {
                let stage = s.staged.lock().unwrap();
                let prev = stage
                    .as_ref()
                    .filter(|p| p.target == t)
                    .ok_or("附件状态已变化，请刷新")?;
                if j.op == "send" {
                    if !has_upload(&j.args) {
                        return Err("Codex 仍有手机附件，请先移除或重新选择同一张图片");
                    }
                    files = prev.resume(&t, &j.args)?;
                } else {
                    files = prev.names.clone();
                }
            } else if j.op == "send" && has_upload(&j.args) {
                let batch = batch_data(&j.args)?;
                let mut paths: Vec<String> = vec![];
                for (ext, bytes) in &batch {
                    let path = save_upload(ext, bytes)?;
                    paths.push(path.to_string_lossy().into_owned());
                    files.push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
                if !active() {
                    for path in paths {
                        let _ = std::fs::remove_file(path);
                    }
                    return Err("已停止共享");
                }
                *s.staged.lock().unwrap() = Some(Staged {
                    target: t.clone(),
                    names: files.clone(),
                    batch,
                });
                attachments::paste_many(t.clone(), &paths, &active)?;
            }
            let text = if j.op == "draft" {
                j.args["text"].as_str()
            } else {
                j.text.as_deref()
            }
            .ok_or(bad)?;
            let mut receipt = if j.op == "send" {
                receipt::Receipt::start(&view, text, files.len())
            } else {
                None
            };
            let echo = s
                .receipt
                .lock()
                .unwrap()
                .as_ref()
                .and_then(receipt::Receipt::echo)
                .map(str::to_owned);
            let result = probe::mobile_edit(
                t,
                text,
                base,
                j.op == "send",
                &files,
                goal_mode(&view),
                &active,
                echo.as_deref(),
            );
            if result == Err(probe::UNCONFIRMED) && receipt.is_some() {
                for _ in 0..36 {
                    if !active() || receipt.as_mut().is_some_and(|r| r.poll()) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            if result.is_err()
                && !(result == Err(probe::UNCONFIRMED)
                    && active()
                    && receipt.as_mut().is_some_and(|r| r.poll()))
            {
                result?;
            }
            if j.op == "send" {
                *s.receipt.lock().unwrap() = receipt;
                *s.staged.lock().unwrap() = None;
            }
        }
        "models" | "model" | "level" | "fast" => {
            let action = match j.op.as_str() {
                "model" => models::Action::Select(value.as_str().ok_or(bad)?.to_owned()),
                "level" => models::Action::Level(
                    value.as_u64().filter(|x| (1..=8).contains(x)).ok_or(bad)? as i32,
                ),
                "fast" => models::Action::Fast(value.as_bool().ok_or(bad)?),
                _ => models::Action::Panel,
            };
            let o = models::run_while(t, action, &active)?;
            return Ok(json!({"rows":o.rows,"fast":o.fast,"level":o.level}));
        }
        "answer" if !j.args["expected"].is_null() && j.args["expected"] != view["question"] => {
            return Err("问题已变化，请重新选择")
        }
        "answer" => questions::click(
            s.owner,
            t,
            view["question"].clone(),
            value.as_u64().filter(|i| *i < 32).ok_or(bad)? as usize,
        )?,
        "mode" | "modes" | "goal" => {
            let op = match j.op.as_str() {
                "mode" => ca::Action::Choose(value.as_str().ok_or(bad)?.to_owned()),
                "goal" => ca::Action::Goal(match value.as_str() {
                    Some("toggle") => "toggle",
                    Some("edit") => "edit",
                    Some("clear") => "clear",
                    Some("chip") => "chip",
                    _ => return Err(bad),
                }),
                _ => ca::Action::List,
            };
            return Ok(json!(ca::run(s.owner, &t, &view["widget"], op)?));
        }
        "tools" | "tool" => {
            if j.op == "tool" {
                if select_goal(&j.op, &j.args) {
                    let widget = add_menu::activate_goal(s.owner, &t, &active)?;
                    return Ok(json!({"widget":widget}));
                }
                if let Some(id) = value["shortcut"].as_str() {
                    add_menu::shortcut(s.owner, &t, id)?;
                    return Ok(Value::Null);
                }
            }
            let wanted = if j.op == "tool" {
                Some(add_menu::Row {
                    group: value["group"].as_str().ok_or(bad)?.to_owned(),
                    name: value["title"].as_str().ok_or(bad)?.to_owned(),
                    heading: false,
                    enabled: true,
                })
            } else {
                None
            };
            let rows = add_menu::run(s.owner, &t, wanted)?;
            return Ok(Value::Array(
                rows.iter()
                    .filter(|r| !r.heading)
                    .map(|r| json!({"title":r.name,"group":r.group,"enabled":r.enabled}))
                    .collect(),
            ));
        }
        "changes" => {
            let card =
                view["turns"].as_array().and_then(|v| v.last()).ok_or(bad)?["changes"].clone();
            if !matches!(value.as_str(), Some("view" | "undo"))
                || card[value.as_str().unwrap()] != true
                || value == "undo" && j.args["expected"] != card
            {
                return Err(bad);
            }
            changes::activate(
                t,
                changes::Action::Card(card, value.as_str().unwrap().into()),
            )?;
        }
        "history" => {
            if !probe::target(&probe::live()).is_some_and(|x| x.same_session(&t)) {
                return Err("会话已变化");
            }
            history::import_active(&active).map_err(|_| "主机无法读取历史")?;
        }
        _ => return Err(bad),
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_target(question: &str) -> Target {
        target(&json!({"windows":[{"pid":12,"hwnd":"abc","uia":{"title":"A","documents":1,"turn":{"question":question}}}]})).unwrap()
    }
    #[test]
    fn multi_batch_retry_preserves_group() {
        let t = fixture_target("one");
        let a = json!({"name":"a.png","image":"eA=="});
        let b = json!({"name":"b.jpg","image":"eQ=="});
        let args = json!({"attachments":[a,b]});
        let batch = batch_data(&args).unwrap();
        assert_eq!(batch.len(), 2);
        let p = Staged {
            target: t.clone(),
            names: vec!["1.png".into(), "2.jpg".into()],
            batch,
        };
        assert!(p.resume(&t, &args).is_ok());
        assert!(p.resume(&t, &json!({"attachments":[b,a]})).is_err());
        assert!(p.matches(&t, &["2.jpg".into(), "1.png".into()]));
        assert!(!p.matches(&t, &["1.png".into()]));
        assert!(batch_data(&json!({"attachments":[a,{"name":"a.zip","image":"eA=="}]})).is_err());
        assert!(batch_data(&json!({"attachments":vec![a;7]})).is_err());
    }
    #[test]
    fn retry_matches_bytes_turn_and_only_file() {
        let t = fixture_target("one");
        let other = fixture_target("two");
        let s = Session::new(0, None);
        s.android.store(true, Ordering::SeqCst);
        let args = json!({"image":"eA==","name":"image.jpg"});
        let name = "codex-anywhere-token.jpg".to_owned();
        let pending = Staged {
            target: t.clone(),
            names: vec![name.clone()],
            batch: vec![("jpg".into(), vec![b'x'])],
        };
        assert_eq!(pending.resume(&t, &args), Ok(vec![name.clone()]));
        assert!(pending.resume(&other, &args).is_err());
        assert!(pending
            .resume(&t, &json!({"image":"eQ==","name":"image.jpg"}))
            .is_err());
        assert!(pending
            .resume(&t, &json!({"image":"eA==","name":"image.png"}))
            .is_err());
        *s.staged.lock().unwrap() = Some(pending);
        let files = vec![name.clone()];
        assert!(files_allowed(&s, &t, &files, "send", &args));
        assert!(!files_allowed(&s, &t, &files, "send", &Value::Null));
        assert!(!files_allowed(&s, &other, &files, "send", &args));
        assert!(!files_allowed(
            &s,
            &t,
            &[name.clone(), "pc.png".into()],
            "send",
            &args
        ));
        assert!(!files_allowed(
            &Session::new(0, None),
            &t,
            &files,
            "send",
            &args
        ));
        let mut u = json!({"title":"A","files":files,"away":true,"draft":"hello"});
        let state = |u: &Value| {
            let mut v = view(&s, u, &[]);
            composer_state(&s, &t, u, &mut v);
            v
        };
        let v = state(&u);
        assert_eq!(v["blocked"], false);
        assert_eq!(v["mobileAttachment"], true);
        assert!(!v.to_string().contains(&name));
        u["question_card"] = json!({"prompt":"choice"});
        assert_eq!(state(&u)["blocked"], true);
        u["question_card"] = Value::Null;
        u["draft"] = Value::Null;
        assert_eq!(state(&u)["blocked"], true);
        u["draft"] = json!("");
        u["files"] = json!([]);
        assert_eq!(state(&u)["blocked"], true);
        u["files"] = json!(files);
        assert_eq!(state(&u)["blocked"], true);
    }
    #[test]
    fn scoped_content() {
        let s = Session::new(0, None);
        let u = json!({"title":"A","draft":"草稿\n","files":[],"widget":{"mode":"帮我批准"}});
        let row = json!({"record_title":"A","question":"当前","reply":"内容","photos":["../forbidden.png","C:\\private.jpg"],"details":[["已运行",["demo"]]],"changes":{"files":[["src/a.rs","+1","-0"]]}});
        let v = view(
            &s,
            &u,
            &[json!({"record_title":"B","question":"other"}), row],
        );
        assert_eq!(v["turns"].as_array().unwrap().len(), 1);
        assert_eq!(v["turns"][0]["photos"], json!([]));
        assert_eq!(v["turns"][0]["details"][0][1][0], "demo");
        assert_eq!(v["turns"][0]["changes"]["files"][0][1], "+1");
        assert_eq!(v["draft"], "草稿");
        assert!(s.media.lock().unwrap().is_empty());
    }
    #[test]
    fn summary_only_for_matching_activity() {
        let v = json!({"turns":[{"number":9,"a":"用时 24s\n已运行 3 条命令\n其他"}]});
        for (label, ok) in [
            ("用时 24s", true),
            ("已运行 3 条命令", true),
            ("其他", false),
            ("用时 20s", false),
        ] {
            assert_eq!(
                command_matches(&v, &json!({"number":9,"summary":true,"label":label})),
                ok
            );
        }
    }
    #[test]
    fn grouped_media_upgrades_in_place_when_original_arrives() {
        let s = Session::new(0, None);
        let dir = std::env::temp_dir().join(format!("anywhere-images-{}", token()));
        std::fs::create_dir(&dir).unwrap();
        let thumb = dir.join("example.png");
        let full = dir.join("example.original.png");
        let png = include_bytes!("../assets/codex-anywhere.png");
        std::fs::write(&thumb, png).unwrap();
        let row = json!({"record_title":"x","reply":"已查看 1 张图片","inline":[[1,1,"example.png"]],"viewed":[{"label":"已查看 1 张图片","files":["example.png"]}]});
        let get = || {
            snapshot_in(
                &s,
                &json!({"title":"x"}),
                std::slice::from_ref(&row),
                Some(&dir),
            )["turns"][0]
                .clone()
        };
        let before = get();
        assert!(before["images"][0]["original"].is_null());
        std::fs::write(&full, png).unwrap();
        let after = get();
        assert_eq!(after["images"].as_array().unwrap().len(), 1);
        let id = &after["images"][0]["id"];
        assert_ne!(*id, before["images"][0]["id"]);
        assert_eq!(after["images"][0]["original"], true);
        assert_eq!(*id, after["inline"][0]["id"]);
        assert_eq!(*id, after["viewed"][0]["ids"][0]);
        assert_eq!(after, get());
        assert!(!s.media.lock().unwrap().contains_key(&thumb));
        std::fs::remove_file(full).unwrap();
        std::fs::remove_file(thumb).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn grouped_media_never_exposes_missing_paths() {
        let s = Session::new(0, None);
        let row = json!({"record_title":"x","reply":"标题\n已查看 1 张图片","inline":[[1,1,"../secret.png"]],"viewed":[{"label":"已查看 1 张图片","files":["../secret.png",null]}]});
        let v = view(&s, &json!({"title":"x"}), &[row]);
        assert_eq!(v["turns"][0]["inline"][0], json!({"line":1,"id":null}));
        assert_eq!(v["turns"][0]["viewed"][0]["ids"], json!([]));
        assert!(!v.to_string().contains("secret"));
    }
    #[test]
    fn media_bytes_and_legacy_json_match() {
        let s = Session::new(0, None);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let read = |raw| {
            let response = media(&s, "example", raw);
            assert_eq!(response.status(), StatusCode::OK);
            rt.block_on(axum::body::to_bytes(
                response.into_body(),
                LIMIT as usize * 2,
            ))
            .unwrap()
        };
        let original = read(true);
        assert_eq!(
            &original[..],
            include_bytes!("../assets/codex-anywhere.png")
        );
        let old: Value = serde_json::from_slice(&read(false)).unwrap();
        assert_eq!(
            STANDARD.decode(old["data"].as_str().unwrap()).unwrap(),
            original
        );
    }
    #[test]
    fn attachment_validation() {
        assert!(attachment_data(&json!({"name":"empty.png","image":""})).is_err());
        assert!(attachment_data(
            &json!({"name":"large.png","image":STANDARD.encode(vec![0u8;8*1024*1024+1])})
        )
        .is_err());
        assert!(upload(&json!({"name":"x.exe","image":"eA=="})).is_err());
        assert!(upload(&json!({"name":"x.png","image":"invalid!"})).is_err());
        let file = upload(&json!({"name":"../report.md","image":"eA=="})).unwrap();
        assert_eq!(file.parent().unwrap(), std::env::temp_dir());
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
        std::fs::remove_file(file).unwrap();
    }
}

#[cfg(test)]
mod sidebar_tests {
    use super::*;
    #[test]
    fn switch_guard_checks_origin_and_pending_changes() {
        let view = json!({"title":"a","draft":"","running":true});
        let args = json!({"from":"a","title":"b"});
        assert_eq!(switch_title(&view,&args,false),Ok("b"));
        assert!(switch_title(&view,&args,true).is_err());
        assert!(switch_title(&view,&json!({"from":"old","title":"b"}),false).is_err());
        for (field,value) in [("draft",json!("typed")),("mobileAttachment",json!(true)),
            ("phoneDraft",json!(true)),("question",json!({}))] {
            let mut blocked=view.clone();
            blocked[field]=value;
            assert!(switch_title(&blocked,&args,false).is_err());
        }
    }
    #[test]
    fn switch_revokes_old_nonce_and_keeps_only_expected_binding() {
        let mut report=json!({"windows":[{"pid":1,"hwnd":"a","uia":{"documents":1,"title":"a","turn":{"question":"old"},"draft":"","files":[]}}]});
        let t=target(&report).unwrap();
        let next=t.switched("b".to_string(),"new".to_string());
        let s=Session::new(0,Some(t.clone()));
        enable(&s);
        publish_to(&s,&report,&[]);
        let nonce=s.snapshot.lock().unwrap().nonce.clone();
        assert!(rebind(&s,&t,next.clone()).is_err());
        s.sidebar.store(true,Ordering::SeqCst);
        rebind(&s,&t,next.clone()).unwrap();
        assert!(s.snapshot.lock().unwrap().body.is_null());
        assert_ne!(nonce,s.snapshot.lock().unwrap().nonce);
        report["windows"][0]["uia"]["title"]=json!("b");
        report["windows"][0]["uia"]["turn"]["question"]=json!("new");
        publish_to(&s,&report,&[json!({"record_title":"a","question":"private"}),json!({"record_title":"b","question":"new"})]);
        let view=s.snapshot.lock().unwrap().body.clone();
        assert_eq!(view["sidebar"],true);
        assert_eq!(view["turns"].as_array().unwrap().len(),1);
        assert_eq!(view["turns"][0]["q"],"new");
        assert!(s.live.load(Ordering::SeqCst));
        report["windows"][0]["uia"]["title"]=json!("desktop");
        publish_to(&s,&report,&[]);
        assert!(s.live.load(Ordering::SeqCst));
        assert_eq!(s.snapshot.lock().unwrap().body["title"],"desktop");
        assert!(s.snapshot.lock().unwrap().body["turns"].as_array().unwrap().is_empty());
    }
}
