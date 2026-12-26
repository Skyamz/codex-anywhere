use super::*;
use std::collections::VecDeque;

struct Entry {
    goal: bool,
    id: String,
    text: String,
    args: Value,
}

#[derive(Default)]
pub(super) struct Outbox {
    items: VecDeque<Entry>,
    sending: bool,
    waiting_start: Option<Instant>,
    error: Option<String>,
}

impl Outbox {
    pub(super) fn view(&self) -> Value {
        let rows: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, e)| {
                json!({
                    "id":e.id,"text":e.text,"file":e.args["name"],"sending":i==0&&self.sending
                })
            })
            .collect();
        json!({"items":rows,"error":self.error})
    }
    pub(super) fn running(&mut self) {
        self.waiting_start = None;
    }
    pub(super) fn park(&mut self)->std::result::Result<(), &'static str> {
        if self.sending {return Err("正在提交，请等待确认")}
        self.waiting_start=None;
        self.error=Some("切换对话后已暂停，请取回待发内容并核对".into());
        Ok(())
    }
    pub(super) fn pending(&self) -> bool {
        !self.items.is_empty()
    }
    #[cfg(test)]
    fn add(&mut self, data: &Value) -> std::result::Result<(), &'static str> {
        self.add_with_goal(data, false)
    }
    fn add_with_goal(&mut self, data: &Value, goal: bool) -> std::result::Result<(), &'static str> {
        if self.error.is_some() {
            return Err("队列已暂停，请先核对并移除待发消息");
        }
        let text = data["text"].as_str().ok_or("缺少消息")?;
        let args = &data["args"];
        let file = android::has_upload(args);
        if (!file && text.trim().is_empty()) || text.len() > 16000 || text.contains('\0') {
            return Err("消息为空或过长");
        }
        if self.items.len() >= 8 {
            return Err("队列已满，最多 8 条");
        }
        let size = |v: &Value| {
            v["image"].as_str().map_or(0, str::len)
                + v["attachments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|item| item["image"].as_str().map_or(0, str::len))
                    .sum::<usize>()
        };
        if size(args) + self.items.iter().map(|e| size(&e.args)).sum::<usize>() > 24 * 1024 * 1024 {
            return Err("待发附件总量过大");
        }
        if file {
            android::batch_data(args)?;
        }
        let name = if let Some(items) = args["attachments"].as_array() {
            Some(format!("{} 张图片", items.len()))
        } else if file {
            args["name"].as_str().map(str::to_owned)
        } else {
            None
        };
        self.items.push_back(Entry {
            goal,
            id: token(),
            text: text.into(),
            args: json!({"base":"","image":args["image"],"attachments":args["attachments"],"name":name}),
        });
        Ok(())
    }
    fn cancel(&mut self, id: &str) -> std::result::Result<(), &'static str> {
        let at = self
            .items
            .iter()
            .position(|e| e.id == id)
            .ok_or("该消息已离开队列")?;
        if at == 0 && self.sending {
            return Err("正在提交，请核对对话");
        }
        self.items.remove(at);
        if self.items.is_empty() {
            self.error = None;
            self.waiting_start = None;
        }
        Ok(())
    }
}

pub(super) fn edit(s: &Session, snap: &mut Snapshot, data: &Value) -> Response {
    if data["nonce"] != snap.nonce || s.busy.load(Ordering::SeqCst) {
        return fail(StatusCode::CONFLICT, "主机状态已变化，请再确认");
    }
    let mut q = s.outbox.lock().unwrap();
    let result = if data["op"] == "unqueue" {
        q.cancel(data["args"]["id"].as_str().unwrap_or(""))
    } else if snap.body["running"] != true && !q.pending() {
        Err("当前回复已结束，请直接发送")
    } else if snap.body["blocked"] == true
        || snap.body["phoneDraft"] == true
        || snap.body["mobileAttachment"] == true
        || !snap.body["draft"]
            .as_str()
            .is_some_and(|d| sync_text(d).is_empty())
    {
        Err("主机有草稿、附件或待回答的问题，请先处理")
    } else {
        let goal = !q.pending() && android::goal_mode(&snap.body);
        q.add_with_goal(data, goal)
    };
    if let Err(e) = result {
        return fail(StatusCode::CONFLICT, e);
    }
    snap.nonce = token();
    Json(json!({"ok":true,"outbox":q.view()})).into_response()
}

// Run on the sharing session's runtime. No phone connection is required after acceptance.
pub(super) async fn pump(s: Arc<Session>) {
    while s.live.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (rev, generation, payload) = {
            let mut snap = s.snapshot.lock().unwrap();
            let mut q = s.outbox.lock().unwrap();
            if !q.pending() || q.sending || q.error.is_some() || snap.body.is_null() {
                continue;
            }
            if snap.body["running"] == true {
                q.running();
                continue;
            }
            if let Some(start) = q.waiting_start {
                if start.elapsed() > Duration::from_secs(30) {
                    q.error = Some("未确认上一条是否开始，已暂停。请核对对话并取回待发文字".into());
                }
                continue;
            }
            if snap.body["blocked"] == true
                || snap.body["phoneDraft"] == true
                || snap.body["mobileAttachment"] == true
                || (s.bound.is_some() && snap.at.elapsed() > Duration::from_secs(8))
            {
                continue;
            }
            if q.items.front().unwrap().goal != android::goal_mode(&snap.body) {
                q.error = Some("目标模式已变化，已暂停。请取回文字并核对目标".into());
                continue;
            }
            if !snap.body["draft"]
                .as_str()
                .is_some_and(|d| sync_text(d).is_empty())
            {
                q.error = Some("电脑草稿已变化，待发已暂停，请取回文字后重新发送".into());
                continue;
            }
            if !s.live.load(Ordering::SeqCst) || s.busy.swap(true, Ordering::SeqCst) {
                continue;
            }
            q.sending = true;
            q.waiting_start = Some(Instant::now());
            snap.nonce = token();
            let e = q.items.front().unwrap();
            (
                snap.rev,
                snap.nonce.clone(),
                json!({"text":e.text,"args":e.args}),
            )
        };
        let response = execute(s.clone(), "send", &payload, rev, generation, true).await;
        let mut q = s.outbox.lock().unwrap();
        q.sending = false;
        if response.status().is_success() {
            q.items.pop_front();
            if s.bound.is_none() || q.items.is_empty() {
                q.waiting_start = None;
            }
        } else {
            q.waiting_start = None;
            q.error = Some("提交未确认，已暂停。请核对电脑，避免重复发送".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn enqueue(s: &Session, text: &str) -> StatusCode {
        let mut snap = s.snapshot.lock().unwrap();
        let data = json!({"op":"queue","text":text,"nonce":snap.nonce,"args":{"base":""}});
        edit(s, &mut snap, &data).status()
    }
    #[test]
    fn queue_is_parked_on_desktop_switch(){
        let v=json!({"windows":[{"pid":1,"hwnd":"h","uia":{"documents":1,"title":"one","turn":{"question":"q"}}}]});
        let a=target(&v).unwrap();
        let b=a.switched("two".into(),"q2".into());
        let s=Session::new(0,Some(a.clone()));
        s.sidebar.store(true,Ordering::SeqCst);
        s.outbox.lock().unwrap().add(&json!({"text":"first"})).unwrap();
        android::rebind(&s,&a,b.clone()).unwrap();
        assert!(!s.outbox.lock().unwrap().pending());
        android::rebind(&s,&b,a.clone()).unwrap();
        let q=s.outbox.lock().unwrap();
        assert_eq!(q.items.front().unwrap().text,"first");
        assert!(q.error.is_some());
    }
    #[test]
    fn cancel_replay_and_draft_guard() {
        let s = Session::new(0, None);
        android::enable(&s);
        assert_eq!(enqueue(&s, "a"), StatusCode::CONFLICT);
        s.snapshot.lock().unwrap().body["running"] = json!(true);
        let old = s.snapshot.lock().unwrap().nonce.clone();
        assert_eq!(enqueue(&s, "a"), StatusCode::OK);
        let mut snap = s.snapshot.lock().unwrap();
        assert_eq!(
            edit(&s, &mut snap, &json!({"op":"queue","text":"a","nonce":old})).status(),
            StatusCode::CONFLICT
        );
        let id = s.outbox.lock().unwrap().view()["items"][0]["id"].clone();
        let cmd = json!({"op":"unqueue","args":{"id":id},"nonce":snap.nonce});
        assert_eq!(edit(&s, &mut snap, &cmd).status(), StatusCode::OK);
        assert!(!s.outbox.lock().unwrap().pending());
        snap.body["draft"] = json!("电脑输入");
        drop(snap);
        assert_eq!(enqueue(&s, "new"), StatusCode::CONFLICT);
    }
    #[test]
    fn queued_batch_keeps_every_image() {
        let mut q = Outbox::default();
        let data = json!({"text":"","args":{"attachments":[{"name":"a.png","image":"eA=="},{"name":"b.jpg","image":"eQ=="}]}});
        q.add(&data).unwrap();
        assert_eq!(q.items[0].args["attachments"], data["args"]["attachments"]);
        assert_eq!(q.view()["items"][0]["file"], "2 张图片");
    }
    #[test]
    fn queue_limit_and_attachment_only() {
        let mut q = Outbox::default();
        assert!(q.add(&json!({"text":""})).is_err());
        assert!(q
            .add(&json!({"text":"","args":{"image":"eA==","name":"blocked.exe"}}))
            .is_err());
        q.add(&json!({"text":"","args":{"image":"eA==","name":"附件.txt"}}))
            .unwrap();
        assert_eq!(q.view()["items"][0]["file"], "附件.txt");
        assert!(q.view()["items"][0].get("image").is_none());
        for _ in 1..8 {
            q.add(&json!({"text":"测试"})).unwrap();
        }
        assert!(q.add(&json!({"text":"第九条"})).is_err());
        q.sending = true;
        let id = q.items.front().unwrap().id.clone();
        assert!(q.cancel(&id).is_err());
    }
    #[test]
    fn demo_job_does_not_expire_after_five_minutes() {
        let s = Session::new(0, None);
        android::enable(&s);
        {
            let mut snap = s.snapshot.lock().unwrap();
            snap.body["running"] = json!(true);
            snap.at = Instant::now() - Duration::from_secs(360);
        }
        assert_eq!(enqueue(&s, "after six minutes"), StatusCode::OK);
        s.snapshot.lock().unwrap().body["running"] = json!(false);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let task = tokio::spawn(pump(s.clone()));
                tokio::time::sleep(Duration::from_millis(550)).await;
                assert!(!s.outbox.lock().unwrap().pending());
                assert_eq!(
                    s.snapshot.lock().unwrap().body["turns"][1]["q"],
                    "after six minutes"
                );
                task.abort();
            });
    }
    #[test]
    fn queued_jobs_run_in_order_without_phone_and_stop_at_failure() {
        let report = json!({"windows":[{"pid":42,"hwnd":"fixture","uia":{"documents":1,"title":"fixture","turn":{"question":"q"}}}]});
        let t = target(&report).unwrap();
        let s = Session::new(0, Some(t.clone()));
        android::enable(&s);
        let set = |run| {
            s.record(
                Some(t.clone()),
                json!({"running":run,"draft":"","blocked":false}),
            )
        };
        set(true);
        for text in ["first", "second", "third"] {
            assert_eq!(enqueue(&s, text), StatusCode::OK);
        }
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let task = tokio::spawn(pump(s.clone()));
                let tick = || tokio::time::sleep(Duration::from_millis(365));
                tick().await;
                assert!(s.job.lock().unwrap().is_none());
                set(false);
                tick().await;
                let job = s.job.lock().unwrap().take().unwrap();
                assert_eq!(job.text.as_deref(), Some("first"));
                job.result.send(Ok(Value::Null)).unwrap();
                tick().await;
                assert!(s.job.lock().unwrap().is_none());
                set(true);
                set(false);
                tick().await;
                let job = s.job.lock().unwrap().take().unwrap();
                assert_eq!(job.text.as_deref(), Some("second"));
                job.result.send(Err("simulate ambiguous handoff")).unwrap();
                tick().await;
                tick().await;
                assert!(s.job.lock().unwrap().is_none());
                assert!(s.outbox.lock().unwrap().error.is_some());
                s.end("");
                task.abort();
            });
    }
}
