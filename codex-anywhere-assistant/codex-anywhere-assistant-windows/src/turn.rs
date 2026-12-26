use windows::Win32::{Foundation::RECT, UI::Accessibility::*};

#[derive(Default)]
pub(crate) struct Turn {
    pub question: String,
    pub reply: String,
    pub links: Vec<(usize, String)>,
    pub commands: Vec<(String, Vec<String>)>,
    pub activities: Vec<String>,
    role: u8,
    headings: Vec<String>,
    headers: Vec<String>,
    cells: usize,

    pub images: usize,
    pub started: bool,
    last: Option<RECT>,
    status: String,
    ordered: Option<usize>,
    metadata: bool,
}
impl Turn {
    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({"commands":self.commands,"question":self.question,"reply":self.reply,"activities":self.activities,"links":self.links,"images":self.images,"headings":self.headings,"headers":self.headers})
    }
    pub fn question_marker(class: &str, label: &str) -> bool {
        class.split_whitespace().any(|s| s == "sr-only")
            && matches!(
                label.trim().trim_end_matches([':', '：']).trim(),
                "你说" | "您说" | "You said" | "You"
            )
    }

    fn activity(&mut self, label: &str) {
        if self.role != 2 || label.is_empty() || label == self.status {
            return;
        }
        self.status = label.into();
        if [
            "正在",
            "已运行",
            "已执行",
            "已编辑",
            "已查看",
            "已读取",
            "已搜索",
            "已思考",
            "思考中",
            "用时",
            "Thinking",
            "Working",
            "Running ",
            "Ran ",
            "Worked for ",
            "Thought for ",
            "Edited ",
            "Searched ",
            "Read ",
            "Viewed ",
            "Inspected ",
        ]
        .iter()
        .any(|prefix| label.starts_with(prefix))
        {
            if !self.reply.is_empty() {
                self.reply.push_str("\r\n");
            }
            self.reply.push_str(label);
            self.activities.push(label.into());
            self.last = None;
        }
    }
    #[cfg(test)]
    fn push(&mut self, ty: UIA_CONTROLTYPE_ID, class: &str, name: &str) {
        self.node(ty, class, name, RECT::default())
    }
    pub fn node(&mut self, ty: UIA_CONTROLTYPE_ID, class: &str, name: &str, b: RECT) {
        let n = name.trim();
        if self.role == 2
            && ty == UIA_TextControlTypeId
            && matches!(
                n.split_whitespace().collect::<String>().as_str(),
                "正在执行条命令" | "已运行条命令" | "已执行条命令"
            )
        {
            return;
        }
        if class.split_whitespace().any(|s| s == "sr-only") {
            match n.trim_end_matches([':', '：']).trim() {
                "你说" | "您说" | "You said" | "You" => {
                    *self = Turn {
                        role: 1,
                        started: true,
                        ..Default::default()
                    }
                }
                "ChatGPT 说" | "ChatGPT说" | "Codex 说" | "ChatGPT said" | "Codex said"
                | "ChatGPT" | "Codex" => {
                    self.role = 2;
                    self.last = None;
                    self.metadata = false;
                    self.status.clear();
                }
                "最新一条回复" | "Latest reply" | "Latest response" => self.role = 0,
                _ => (),
            }
            return;
        }
        if ty == UIA_EditControlTypeId || class.contains("ProseMirror") {
            self.role = 0
        }
        if self.role == 0 {
            return;
        }
        if self.role == 2 {
            if class.contains("Heading-") && !n.is_empty() {
                self.headings.push(n.to_owned());
            }
            if ty == UIA_DataItemControlTypeId {
                if class.contains("TableRow-") {
                    self.cells = 0;
                }
                let header = class.contains("TableHeaderCell-");
                if header || class.contains("TableCell-") {
                    if header && self.cells == 0 {
                        self.headers.push(n.to_owned());
                    }
                    if self.cells > 0 {
                        self.reply.push('\t');
                    } else if !self.reply.is_empty() {
                        self.reply.push_str("\r\n");
                    }
                    self.reply.push_str(&n.replace(['\n', '\r', '\t'], " "));
                    self.cells += 1;
                    self.last = None;
                    self.status.clear();
                    return;
                }
            }
        }
        if ty == UIA_GroupControlTypeId && class.contains("text-xs text-tertiary") {
            self.metadata = true;
            return;
        }
        if ty == UIA_ListControlTypeId {
            self.ordered = class.contains("OrderedList-").then_some(0);
            return;
        }
        if self.role == 1
            && ty == UIA_ImageControlTypeId
            && matches!(n, "用户附件" | "User attachment")
        {
            self.images += 1;
        }
        if ty == UIA_ButtonControlTypeId && !class.contains("InlineMention") {
            if matches!(
                n,
                "复制消息"
                    | "Copy message"
                    | "反馈"
                    | "Good response"
                    | "朗读"
                    | "Read aloud"
                    | "更多操作"
                    | "More actions"
            ) {
                self.role = 0
            } else if self.role == 2
                && !matches!(
                    n,
                    "已检查的图像"
                        | "已检查的图片"
                        | "已查看的图像"
                        | "已查看的图片"
                        | "Inspected image"
                        | "Viewed image"
                )
            {
                self.activity(n)
            }
            return;
        }
        if ty == UIA_StatusBarControlTypeId {
            self.activity(n);
            return;
        }
        let item = ty == UIA_ListItemControlTypeId;
        if n.is_empty()
            || !(item
                || ty == UIA_TextControlTypeId
                || ty == UIA_HyperlinkControlTypeId
                || class.contains("InlineMention"))
        {
            return;
        }
        if self.metadata {
            self.metadata = false;
            if n.contains(':') && n.len() <= 11 {
                return;
            }
        }
        if self.role == 2 && !self.status.is_empty() {
            // A combined activity button exposes its label again as child fragments.
            if let Some(rest) = self.status.trim_start().strip_prefix(n) {
                self.status = rest.to_owned();
                return;
            }
            let compact = |s: &str| {
                s.chars()
                    .filter(|c| !c.is_whitespace() && !c.is_ascii_digit())
                    .collect::<String>()
            };
            if self.status == n
                || (n.ends_with("条命令") && compact(n) == compact(&self.status))
                || (self.status.contains(n)
                    && (matches!(
                        n,
                        "已运行"
                            | "条命令"
                            | "正在执行"
                            | "已执行"
                            | "Running"
                            | "Ran"
                            | "commands"
                            | "command"
                    ) || n.parse::<usize>().is_ok()))
            {
                return;
            }
            self.status.clear()
        }
        let dest = if self.role == 1 {
            &mut self.question
        } else {
            &mut self.reply
        };
        let inline = self.last.is_some_and(|p| {
            b.bottom > b.top
                && b.top < p.bottom - 2
                && p.top < b.bottom - 2
                && b.left >= p.right - 4
        });
        if !dest.is_empty() && (!inline || item) {
            dest.push_str("\r\n")
        }
        if item {
            if let Some(i) = self.ordered.as_mut() {
                *i += 1;
                dest.push_str(&format!("{}.  ", i))
            } else {
                dest.push_str("•  ")
            }
        }
        if self.role == 2 && (ty == UIA_HyperlinkControlTypeId || class.contains("InlineMention")) {
            self.links.push((dest.len(), name.to_string()));
        }
        dest.push_str(&name.replace("\r\n", "\n").replace('\n', "\r\n"));
        self.last = Some(b);
    }
}
#[test]
fn inline_and_status() {
    let mut t = Turn::default();
    t.push(UIA_TextControlTypeId, "sr-only", "ChatGPT 说：");
    for (i, n) in ["已升级到 ", "v0.2", "。"].iter().enumerate() {
        let x = i as i32 * 30;
        t.node(
            UIA_TextControlTypeId,
            "",
            n,
            RECT {
                left: x,
                right: x + 30,
                top: 50,
                bottom: 72,
            },
        )
    }
    t.push(UIA_ButtonControlTypeId, "", "已运行 2 条命令");
    for n in ["已运行", "2", "条命令", "已运行  条命令"] {
        t.push(UIA_TextControlTypeId, "", n)
    }
    t.push(UIA_TextControlTypeId, "", "正在执行  条命令");
    t.push(UIA_ListItemControlTypeId, "", "保留列表");
    t.push(UIA_ButtonControlTypeId, "InlineMentionFocusRing", "说明.md");
    assert_eq!(
        t.reply,
        "已升级到 v0.2。\r\n已运行 2 条命令\r\n•  保留列表\r\n说明.md"
    );
}
#[test]
fn progress_is_scoped_to_reply() {
    let mut t = Turn::default();
    t.push(UIA_TextControlTypeId, "sr-only", "ChatGPT 说：");
    t.push(UIA_StatusBarControlTypeId, "", "正在思考");
    t.push(UIA_ButtonControlTypeId, "", "已编辑3 个文件已运行 6 条命令");
    for part in ["已编辑3 个文件", "已运行", " 条命令"] {
        t.push(UIA_TextControlTypeId, "", part);
    }
    t.push(UIA_ButtonControlTypeId, "", "正在执行 3 条命令");
    t.push(UIA_TextControlTypeId, "", "正在执行 3 条命令");
    t.push(UIA_TextControlTypeId, "", "完成");
    assert_eq!(
        t.reply,
        "正在思考\r\n已编辑3 个文件已运行 6 条命令\r\n正在执行 3 条命令\r\n完成"
    );
}
#[test]
fn latest_only() {
    let mut t = Turn::default();
    for (c, n) in [
        ("", "sidebar"),
        ("sr-only", "你说："),
        ("", "old"),
        ("sr-only", "你说："),
        ("", "你好"),
        ("sr-only", "ChatGPT 说："),
        ("", "答复"),
        ("sr-only", "最新一条回复"),
        ("", "toolbar"),
    ] {
        t.push(UIA_TextControlTypeId, c, n)
    }
    assert_eq!(t.question, "你好");
    assert_eq!(t.reply, "答复")
}
#[test]
fn no_draft() {
    let mut t = Turn::default();
    t.push(UIA_TextControlTypeId, "sr-only", "ChatGPT said:");
    t.push(UIA_TextControlTypeId, "", "Hello");
    t.push(UIA_EditControlTypeId, "ProseMirror", "draft");
    t.push(UIA_TextControlTypeId, "", "secret");
    assert_eq!(t.reply, "Hello");
}

#[test]
fn table_preview() {
    let mut turn = Turn::default();
    turn.push(UIA_TextControlTypeId, "sr-only", "ChatGPT 说：");
    turn.push(UIA_TextControlTypeId, "Heading-example", "技术选型");
    for (class, label) in [
        ("TableRow-", ""),
        ("TableHeaderCell-", "模块"),
        ("TableHeaderCell-", "技术方案"),
        ("TableRow-", ""),
        ("TableCell-", "客户端"),
        ("TableCell-", "Rust"),
    ] {
        turn.push(UIA_DataItemControlTypeId, class, label);
    }
    assert_eq!(turn.reply, "技术选型\r\n模块\t技术方案\r\n客户端\tRust");
    assert_eq!(turn.headers, ["模块"]);
    assert_eq!(turn.headings, ["技术选型"]);
}
