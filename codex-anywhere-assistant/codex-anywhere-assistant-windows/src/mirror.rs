#[derive(Debug, PartialEq)]
pub enum Plan {
    Same,
    Pull,
    Push,
    Conflict,
}
pub fn plan(base: Option<&str>, local: &str, remote: &str) -> Plan {
    if local == remote {
        return Plan::Same;
    }
    match base {
        Some(s) if s == local => Plan::Pull,
        Some(s) if s == remote => Plan::Push,
        None if local.is_empty() => Plan::Pull,
        _ => Plan::Conflict,
    }
}
#[test]
fn transitions() {
    use Plan::*;
    assert_eq!(plan(None, "", "对方草稿"), Pull);
    assert_eq!(plan(None, "旧对话", ""), Conflict);
    assert_eq!(plan(Some("a"), "ab", "a"), Push);
    assert_eq!(plan(Some("a"), "a", "ab"), Pull);
    assert_eq!(plan(Some("a"), "b", "c"), Conflict);
    assert_eq!(plan(Some("a"), "", "a"), Push);
    assert_eq!(plan(Some("a"), "a", ""), Pull);
    assert_eq!(plan(Some("a"), "b", "b"), Same);
}

// Ignore the previous editor snapshot until Codex resets the composer.
// A new draft (or an observed empty editor) ends suppression immediately.
pub struct Sent {
    text: String,
    since: std::time::Instant,
}
impl Sent {
    pub fn new(text: String) -> Self {
        Self {
            text,
            since: std::time::Instant::now(),
        }
    }
    pub fn stale(&self, draft: &str) -> bool {
        self.since.elapsed() < std::time::Duration::from_secs(5)
            && !draft.is_empty()
            && self.text == draft
    }
}
pub fn after_send(current: &str, submitted: &str) -> Option<String> {
    if submitted.is_empty() {
        return None;
    }
    current.strip_prefix(submitted).map(str::to_owned)
}
#[test]
fn sent_draft_cannot_return() {
    let sent = Sent::new("已发".into());
    assert!(sent.stale("已发"));
    assert!(!sent.stale(""));
    assert!(!sent.stale("下一条"));
}
#[test]
fn keep_new_input() {
    assert_eq!(after_send("已发", "已发").as_deref(), Some(""));
    assert_eq!(after_send("已发下一条", "已发").as_deref(), Some("下一条"));
    assert_eq!(after_send("改写", "已发"), None);
    assert_eq!(after_send("另一个草稿", ""), None);
}
