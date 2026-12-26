use super::*;
use windows::core::HSTRING;
pub enum Attachment {
    Pick,
    Paste(String),
    Open(usize),
    Remove(usize),
}
pub(crate) fn removed_name(label: &str) -> Option<&str> {
    label
        .strip_prefix("移除“")
        .and_then(|s| s.strip_suffix('”'))
        .or_else(|| {
            label
                .strip_prefix("Remove “")
                .and_then(|s| s.strip_suffix('”'))
        })
        .or_else(|| {
            label
                .strip_prefix("Remove \"")
                .and_then(|s| s.strip_suffix('"'))
        })
}
pub fn run(target: Target, action: Attachment, files: Vec<String>) -> Checked<()> {
    run_with_paths(target, action, files, &[], &|| true)
}
pub fn paste_many(target: Target, paths: &[String], active: &dyn Fn() -> bool) -> Checked<()> {
    let value = picker_value(paths).ok_or(FAILED)?;
    run_with_paths(target, Attachment::Paste(value), vec![], paths, active)
}
fn picker_value(paths: &[String]) -> Option<String> {
    if !(1..=6).contains(&paths.len())
        || paths
            .iter()
            .any(|p| p.is_empty() || p.contains(['"', '\0', '\n', '\r']))
    {
        return None;
    }
    if paths.len() == 1 {
        return Some(paths[0].clone());
    }
    Some(
        paths
            .iter()
            .map(|p| format!("\"{}\"", p))
            .collect::<Vec<_>>()
            .join(" "),
    )
}
fn run_with_paths(
    target: Target,
    action: Attachment,
    files: Vec<String>,
    paths: &[String],
    active: &dyn Fn() -> bool,
) -> Checked<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| UNAVAILABLE)?;
        let result = perform(&target, action, &files, paths, active);
        CoUninitialize();
        result
    }
}
fn file_entry(name: &str, class: &str) -> bool {
    class.contains("menu-item")
        && (name.starts_with("文件和文件夹") || name.starts_with("Files and folders"))
}
#[test]
fn file_menu_does_not_match_message_buttons() {
    assert!(file_entry("文件和文件夹 Ctrl+U", "menu-item"));
    assert!(file_entry("Files and folders", "token-menu-item"));
    assert!(!file_entry("文件和文件夹", "chat-button"));
    assert!(!file_entry("目标", "menu-item"));
}
const FAILED: &str = "未能添加图片，请检查 Codex 输入框";
unsafe fn perform(
    t: &Target,
    action: Attachment,
    files: &[String],
    paths: &[String],
    active: &dyn Fn() -> bool,
) -> Checked<()> {
    let u: IUIAutomation =
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(|_| UNAVAILABLE)?;
    let h = handles(None)
        .map_err(|_| CHANGED)?
        .into_iter()
        .find(|h| format!("{:p}", h.0) == t.hwnd)
        .ok_or(CHANGED)?;
    if !active() {
        return Err("共享已停止或请求已过期，未继续添加附件");
    }
    let snapshot = read_composer(background_input(), || verify(&u, h, t, false))?;
    if snapshot["files"] != json!(files) {
        return Err("附件已更新，请重试");
    }
    let root = u.ElementFromHandle(h).map_err(|_| UNAVAILABLE)?;
    let locked = background_input();
    let invoke = |e: &IUIAutomationElement| {
        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|p| p.Invoke())
            .map_err(|_| FAILED)
    };
    if let Attachment::Open(i) | Attachment::Remove(i) = action {
        let nodes = models::nodes(&u, &root)?;
        let name = files.get(i).ok_or(CHANGED)?;
        let buttons: Vec<_> = nodes
            .iter()
            .filter(|(_, k, _, _)| *k == UIA_ButtonControlTypeId)
            .collect();
        let matches: Vec<_> = buttons
            .windows(2)
            .filter(|pair| pair[0].2 == *name && removed_name(&pair[1].2) == Some(name))
            .collect();
        let count = files.iter().filter(|s| *s == name).count();
        if matches.len() != count {
            return Err("请在 Codex 检查附件");
        }
        let nth = files[..i].iter().filter(|s| *s == name).count();
        return invoke(&matches[nth][matches!(action, Attachment::Remove(_)) as usize].0);
    }
    let buttons = add_menu::menu_buttons(&u, &root).map_err(|_| "未能读取 Codex 添加按钮")?;
    let mut adds = buttons
        .iter()
        .filter(|(_, _, n, _)| matches!(n.as_str(), "添加文件等内容" | "Add files and more"));
    let add = adds.next().ok_or("未找到 Codex 添加按钮")?;
    if adds.next().is_some() {
        return Err("检测到多个添加按钮，未选择文件");
    }
    let menu = add
        .0
        .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        .map_err(|_| "Codex 添加菜单不可用")?;
    let opened = menu.CurrentExpandCollapseState().ok() != Some(ExpandCollapseState_Expanded);
    if opened {
        if !active() {
            return Err("共享已停止或请求已过期，未继续添加附件");
        }
        menu.Expand().map_err(|_| "未能展开 Codex 添加菜单")?;
    }
    let previous_windows = handles(None).map_err(|_| FAILED)?;
    let mut picked = false;
    let mut seen = false;
    let start = std::time::Instant::now();
    let limit = Duration::from_millis(if locked { 3500 } else { 1600 });
    while start.elapsed() < limit {
        thread::sleep(Duration::from_millis(90));
        let Ok(items) = add_menu::menu_buttons(&u, &root) else {
            seen = false;
            continue;
        };
        let mut matches = items.iter().filter(|(_, _, n, c)| file_entry(n, c));
        let Some(item) = matches.next() else {
            seen = false;
            continue;
        };
        if matches.next().is_some() {
            return Err("文件菜单不唯一，未添加图片");
        }
        if !seen {
            seen = true;
            continue;
        }
        let e = &item.0;
        if !e.CurrentIsEnabled().is_ok_and(|x| x.as_bool()) {
            continue;
        }
        let Ok(pattern) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        else {
            continue;
        };
        let current = read_composer(background_input(), || verify(&u, h, t, false))?;
        if current["files"] != json!(files) || current["question_card"].is_object() {
            return Err("附件或问题已变化，未选择文件");
        }
        if !e.CurrentName().is_ok_and(|n| n.to_string() == item.2) {
            continue;
        }
        if !active() {
            return Err("共享已停止或请求已过期，未继续添加附件");
        }
        pattern
            .Invoke()
            .map_err(|_| "文件选择窗口未确认，请检查 Codex")?;
        picked = true;
        break;
    }
    if !picked {
        if opened {
            let _ = menu.Collapse();
        }
        return Err("Codex 添加菜单未加载文件选项，未添加图片");
    }
    if let Attachment::Paste(path) = action {
        for _ in 0..32 {
            thread::sleep(Duration::from_millis(90));
            for dlg in handles(None).map_err(|_| FAILED)? {
                if previous_windows.contains(&dlg)
                    || class(dlg) != "#32770"
                    || !IsWindowVisible(dlg).as_bool()
                    || GetWindow(dlg, GW_OWNER).ok() != Some(h)
                {
                    continue;
                }
                let mut caption = [0u16; 128];
                let n = GetWindowTextW(dlg, &mut caption);
                if !matches!(
                    String::from_utf16_lossy(&caption[..n as usize]).as_str(),
                    "选择文件" | "打开" | "Open" | "Select File" | "Select Files" | "Select a file"
                ) {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(dlg, Some(&mut pid));
                if pid != t.pid {
                    continue;
                }
                let Some(edit) = handles(Some(dlg))
                    .map_err(|_| FAILED)?
                    .into_iter()
                    .find(|c| GetDlgCtrlID(*c) == 1148 && class(*c) == "Edit")
                else {
                    continue;
                };
                let Ok(ok) = GetDlgItem(dlg, 1) else {
                    continue;
                };
                let value = HSTRING::from(&path);
                if !active() {
                    return Err("共享已停止或请求已过期，未继续添加附件");
                }
                if SendMessageW(edit, WM_SETTEXT, WPARAM(0), LPARAM(value.as_ptr() as isize)).0 == 0
                {
                    return Err("文件选择窗口未接受附件路径，未发送");
                }
                let mut buf = vec![0; value.len() + 1];
                let len = SendMessageW(
                    edit,
                    WM_GETTEXT,
                    WPARAM(buf.len()),
                    LPARAM(buf.as_mut_ptr() as isize),
                )
                .0 as usize;
                if String::from_utf16_lossy(&buf[..len]) != path {
                    return Err("文件选择窗口路径核对失败，未发送");
                }
                if !active() {
                    return Err("共享已停止或请求已过期，未继续添加附件");
                }
                if locked {
                    let button = u
                        .ElementFromHandle(ok)
                        .map_err(|_| "无法读取文件窗口确认按钮")?;
                    let invoke = button
                        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                        .map_err(|_| "锁屏时文件窗口不支持确认操作")?;
                    invoke.Invoke().map_err(|_| "文件窗口未确认，未发送消息")?;
                } else {
                    PostMessageW(ok, BM_CLICK, WPARAM(0), LPARAM(0)).map_err(|_| FAILED)?;
                }
                for _ in 0..if locked { 36 } else { 22 } {
                    thread::sleep(Duration::from_millis(125));
                    // The document briefly disappears from UIA as the native picker closes.
                    let Ok(d) = verify(&u, h, t, false) else {
                        continue;
                    };
                    let Some(actual) = d["files"].as_array() else {
                        continue;
                    };
                    let requested = if paths.is_empty() {
                        std::slice::from_ref(&path)
                    } else {
                        paths
                    };
                    let mut expected = files.to_vec();
                    for item in requested {
                        expected.push(
                            std::path::Path::new(item)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .ok_or(FAILED)?
                                .into(),
                        );
                    }
                    if actual.len() == expected.len() && same_files(&d["files"], &expected) {
                        return Ok(());
                    }
                }
                return Err("尚未确认图片已添加，请核对 Codex 草稿");
            }
        }
        return Err("请选择图片或取消文件选择窗口");
    }
    Ok(())
}
#[test]
fn attachment_labels() {
    assert_eq!(removed_name("移除“截图 1.png”"), Some("截图 1.png"));
    assert_eq!(removed_name("用户附件"), None);
}

#[test]
fn multi_picker_quotes_every_path() {
    let paths = vec![
        r"C:\test folder\a.png".into(),
        r"C:\test folder\b.jpg".into(),
    ];
    assert_eq!(
        picker_value(&paths).unwrap(),
        r#""C:\test folder\a.png" "C:\test folder\b.jpg""#
    );
    assert!(picker_value(&[]).is_none());
    assert!(picker_value(&["a\" b".into()]).is_none());
}
