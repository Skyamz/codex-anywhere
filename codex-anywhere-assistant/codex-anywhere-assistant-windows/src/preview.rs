use super::*;
const EM_POSFROMCHAR: u32 = WM_USER + 38;
use windows::Win32::UI::Controls::{EM_LINEFROMCHAR, EM_LINEINDEX};

static WIDTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(580);
pub fn set_width(body: i32) {
    WIDTH.store(body * 96 / px(96), Ordering::Relaxed);
}
fn tabs(width: i32, count: i32) -> std::sync::Arc<[i32]> {
    (1..count)
        .map(|i| {
            14 + if count == 2 {
                (width - 10) * 56 / 100
            } else {
                (width - 10) * i / count
            }
        })
        .collect()
}
fn units(text: &str) -> i32 {
    text.encode_utf16().count() as i32
}

fn wrap(cell: &str, limit: i32) -> Vec<&str> {
    let mut lines = Vec::new();
    let (mut start, mut width) = (0, 0);
    let measure = |c: char| match c {
        '\u{fe0f}' | '\u{200d}' => 0,
        '✅' | '❌' | '⏳' | '⚠' => 26,
        ' '..='~' if " il.,:;!|'".contains(c) => 6,
        'a'..='z' | '0'..='9' if c != 'm' && c != 'w' => 10,
        _ => 16,
    };
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let mut in_word = false;
    for (i, c) in cell.char_indices() {
        let advance = measure(c);
        let mut needed = advance;
        if word(c) && !in_word {
            let run: i32 = cell[i..]
                .chars()
                .take_while(|&x| word(x))
                .map(measure)
                .sum();
            if run <= limit {
                needed = run;
            }
        }
        in_word = word(c);
        if width + needed > limit && i > start && advance > 0 {
            lines.push(&cell[start..i]);
            start = i;
            width = 0;
        }
        width += advance;
    }
    lines.push(&cell[start..]);
    lines
}
pub fn table_row(
    rtf: &mut String,
    turn: &Value,
    line: &str,
    offset: &mut i32,
    links: &mut links::Links,
) {
    use std::fmt::Write;
    let width = WIDTH.load(Ordering::Relaxed);
    let count = line.matches('\t').count() + 1;
    let columns = tabs(width, count as i32);
    let header = turn["headers"]
        .as_array()
        .is_some_and(|v| v.iter().any(|h| h == line.split('\t').next().unwrap()));
    let base = *offset;
    let mut source = base;
    let mut left = 14;
    let mut cells = Vec::new();
    let mut style = String::from(r"\pard\ql\li210\ri90\slmult0\sl-330");
    for &tab in columns.iter() {
        let _ = write!(style, r"\tx{}", tab * 15);
    }
    for (i, cell) in line.split('\t').enumerate() {
        let right = columns.get(i).copied().unwrap_or(width + 4);
        cells.push((source, wrap(cell, (right - left - 21).max(26))));
        source += units(cell) + 1;
        left = right;
    }
    let height = cells.iter().map(|c| c.1.len()).max().unwrap_or(1);
    let mut pieces = Vec::new();
    for row in 0..height {
        if row > 0 {
            rtf.push_str(r"\par ");
            *offset += 1;
        }
        rtf.push_str(&style);
        if row == 0 {
            rtf.push_str(r"\sb75");
        }
        if row + 1 == height {
            rtf.push_str(r"\sa75");
        }
        rtf.push_str(if header {
            r" {\b\cf2\fs20 "
        } else {
            r" {\cf4\fs20 "
        });
        let last = cells.iter().rposition(|c| c.1.len() > row).unwrap_or(0);
        for (col, (src, lines)) in cells.iter_mut().take(last + 1).enumerate() {
            if col > 0 {
                rtf.push_str(r"\u9?");
                *offset += 1;
            }
            let Some(&part) = lines.get(row) else {
                continue;
            };
            let mut body = part;
            if let Some(c @ ('✅' | '❌' | '⏳' | '⚠')) = part.chars().next() {
                body = part[c.len_utf8()..].trim_start_matches('\u{fe0f}');
                let symbol = match c {
                    '✅' => "✓",
                    '❌' => "✕",
                    '⏳' => "⌛",
                    _ => "⚠",
                };
                let used = units(part) - units(body);
                pieces.push((*src, 1, *offset));
                rtf.push_str(match c {
                    '✅' => r"{\f1\cf5 ",
                    '❌' => r"{\f1\cf6 ",
                    _ => r"{\f1\cf3 ",
                });
                rtf.push_str(&escape(symbol));
                rtf.push_str(r"}\u160?");
                *offset += 2;
                *src += used;
            }
            pieces.push((*src, units(body), *offset));
            rtf.push_str(&escape(body));
            *src += units(body);
            *offset += units(body);
        }
        rtf.push('}');
    }
    links.reflow(base, units(line), *offset - base, &pieces);
    links.marks.push(Mark::Row {
        start: base,
        end: *offset,
        header,
        columns,
    });
}

pub fn paragraph(rtf: &mut String, turn: &Value, line: &str, offset: i32, marks: &mut Vec<Mark>) {
    let tagged = |key: &str, value: &str| {
        turn[key]
            .as_array()
            .is_some_and(|items| items.iter().any(|v| v == value))
    };
    let activity = tagged("activities", line)
        || [
            "已运行 ",
            "已执行 ",
            "已编辑 ",
            "已查看 ",
            "已搜索 ",
            "已读取 ",
            "正在执行 ",
            "正在运行 ",
            "已思考 ",
            "用时 ",
        ]
        .iter()
        .any(|prefix| {
            line.starts_with(prefix)
                && line.chars().any(|ch| ch.is_ascii_digit())
                && line.chars().count() < 48
        })
        || matches!(line, "正在思考" | "思考中" | "Thinking" | "正在处理");
    let heading = tagged("headings", line)
        || line.split_once('、').is_some_and(|(n, title)| {
            n.chars().all(|c| "一二三四五六七八九十".contains(c))
                && !n.is_empty()
                && title.chars().count() < 24
        });
    let list = line.starts_with('•')
        || line
            .split_once(".  ")
            .is_some_and(|(index, _)| index.parse::<usize>().is_ok());
    rtf.push_str(r"\pard\ql\ri95\slmult0");
    let file_link = turn["links"]
        .as_array()
        .is_some_and(|links| links.iter().any(|entry| entry[1] == line));
    if activity || file_link {
        marks.push(Mark::Symbol(
            offset,
            if file_link && !line.starts_with("下载") {
                Icon::File
            } else {
                kind(line)
            },
        ));
    }
    if heading {
        rtf.push_str(r"\li95\sb245\sa70\sl-390 {\b\fs24\cf2 ");
    } else if activity {
        rtf.push_str(r"\li415\sb60\sa40\sl-295 {\cf3\fs18 ");
    } else if file_link {
        rtf.push_str(r"\li415\sb80\sa70\sl-345 {\cf4 ");
    } else if list {
        rtf.push_str(r"\li380\fi-240\sb25\sa25\sl-335 {\cf1 ");
    } else {
        rtf.push_str(r"\li95\sb80\sa70\sl-345 {\cf1 ");
    }
    rtf.push_str(&escape(line));
    rtf.push('}');
}
pub unsafe fn point(ed: HWND, index: i32) -> POINT {
    let mut p = POINT::default();
    SendMessageW(
        ed,
        EM_POSFROMCHAR,
        WPARAM(&mut p as *mut _ as usize),
        LPARAM(index as isize),
    );
    p
}
unsafe fn backgrounds(ed: HWND, dc: HDC, area: RECT) {
    let first = SendMessageW(ed, 0xce, WPARAM(0), LPARAM(0)).0;
    let visible = SendMessageW(ed, EM_LINEINDEX, WPARAM(first as usize), LPARAM(0)).0 as i32;
    for mark in links::marks() {
        let (start, end) = match mark {
            Mark::Command(start, end, key, open, _) => {
                let p = point(ed, start);
                if p.y > area.bottom {
                    break;
                }
                let last = point(ed, end);
                let color = 0x888888;
                if key.item.is_some() {
                    let top = p.y;
                    let bottom = last.y + px(26);
                    if bottom >= 0 {
                        ui::pill(
                            dc,
                            RECT {
                                left: px(14),
                                top,
                                right: px(14) + 1,
                                bottom,
                            },
                            1,
                            0xeaeaea,
                        );
                        icon(dc, px(29), top + px(5), Icon::Command, color);
                    }
                } else {
                    let pts = if open {
                        [(0, 2), (4, 6), (8, 2)]
                    } else {
                        [(2, 0), (6, 4), (2, 8)]
                    };
                    ui::stroke(dc, last.x + px(8), p.y + px(9), &pts, 1.1, color);
                }
                continue;
            }
            Mark::Viewed(index, paths) => {
                let y = point(ed, index).y;
                if y > area.bottom {
                    break;
                }
                images::paint_viewed(dc, area.right, y, &paths);
                continue;
            }
            Mark::Photo(index, path, right, size) => {
                let y = point(ed, index).y;
                if y > area.bottom {
                    break;
                }
                images::paint(dc, area.right, y, &path, right, size);
                continue;
            }
            Mark::Card(index, data, live) => {
                let y = point(ed, index).y;
                if y > area.bottom {
                    break;
                }
                card::paint(dc, area.right, y, &data, live);
                continue;
            }
            Mark::Bubble(start, end) => (start, end),
            Mark::Symbol(index, kind) => {
                if index < visible {
                    continue;
                }
                let p = point(ed, index);
                if p.y > area.bottom {
                    break;
                }
                let download = kind == Icon::Download;
                icon(
                    dc,
                    px(6),
                    p.y + px(if download { 9 } else { 5 }),
                    kind,
                    if download { 0xa46435 } else { 0x827b76 },
                );
                continue;
            }
            Mark::Row {
                start,
                end,
                header,
                columns,
            } => {
                if end < visible {
                    continue;
                }
                let top = point(ed, start).y;
                if top > area.bottom {
                    break;
                }
                let next = point(ed, end + 1).y;
                let bottom = if next > top {
                    next
                } else {
                    point(ed, end).y + px(31)
                };
                grid(dc, area.right, top, bottom, header, columns);
                continue;
            }
        };
        if end < visible || end <= start {
            continue;
        }
        let begin = point(ed, start);
        if begin.y > area.bottom + px(20) {
            break;
        }
        let last = point(ed, end - 1);
        let mut left = begin.x;
        let line = |index| SendMessageW(ed, EM_LINEFROMCHAR, WPARAM(index as usize), LPARAM(0)).0;
        for i in line(start) + 1..=line(end - 1) {
            let index = SendMessageW(ed, EM_LINEINDEX, WPARAM(i as usize), LPARAM(0)).0;
            if index >= 0 {
                left = left.min(point(ed, index as i32).x);
            }
        }
        // RichEdit includes the paragraph spacing in the first line's origin.
        let first_line_space = px(27);
        let rect = RECT {
            left: (left - px(13)).max(0),
            right: area.right - px(6),
            top: begin.y + first_line_space - px(9),
            bottom: last.y
                + if last.y == begin.y {
                    first_line_space
                } else {
                    0
                }
                + px(26),
        };
        ui::pill(dc, rect, px(32), 0xf4f3f2);
    }
}
// Compose the native text and selection over rounded backgrounds in a single blit.
pub unsafe fn paint(ed: HWND, m: u32, w: WPARAM) -> bool {
    let mut area = RECT::default();
    let _ = GetClientRect(ed, &mut area);
    if area.right <= 0 || area.bottom <= 0 {
        return false;
    }
    let mut ps = PAINTSTRUCT::default();
    let out = if m == WM_PAINT {
        BeginPaint(ed, &mut ps)
    } else {
        HDC(w.0 as _)
    };
    let dc = CreateCompatibleDC(out);
    let bmp = CreateCompatibleBitmap(out, area.right, area.bottom);
    let old = SelectObject(dc, bmp);
    FillRect(dc, &area, GetSysColorBrush(COLOR_WINDOW));
    DefSubclassProc(
        ed,
        WM_PRINTCLIENT,
        WPARAM(dc.0 as usize),
        LPARAM(PRF_CLIENT as isize),
    );
    let mask = CreateCompatibleDC(out);
    let bg = CreateCompatibleBitmap(out, area.right, area.bottom);
    let saved = SelectObject(mask, bg);
    FillRect(mask, &area, GetSysColorBrush(COLOR_WINDOW));
    backgrounds(ed, mask, area);
    let _ = BitBlt(dc, 0, 0, area.right, area.bottom, mask, 0, 0, SRCAND);
    let _ = BitBlt(out, 0, 0, area.right, area.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(mask, saved);
    SelectObject(dc, old);
    let _ = DeleteObject(bg);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(dc);
    let _ = DeleteDC(mask);
    if m == WM_PAINT {
        let _ = EndPaint(ed, &ps);
    }
    true
}

pub fn question_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    if !text.contains("br/>") {
        return text;
    }
    text.replace("<\nbr/>", "<br/>")
        .replace("\n<br/>", "<br/>")
        .replace("<br/>", "\n")
        .replace("https\n://", "https://")
}
#[test]
fn wrapped_breaks() {
    assert_eq!(question_text("第一行\r\n<\r\nbr/>第二行"), "第一行\n第二行");
}

#[derive(Clone, PartialEq)]
pub enum Mark {
    Command(i32, i32, commands::Key, bool, bool),
    Viewed(i32, Vec<Option<std::path::PathBuf>>),
    Photo(i32, std::path::PathBuf, bool, (i32, i32)),
    Card(i32, std::sync::Arc<Value>, bool),
    Bubble(i32, i32),
    Symbol(i32, Icon),
    Row {
        start: i32,
        end: i32,
        header: bool,
        columns: std::sync::Arc<[i32]>,
    },
}
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    History,
    Command,
    Image,
    Edit,
    Search,
    Think,
    Download,
    File,
}

fn kind(line: &str) -> Icon {
    if line.starts_with("下载") {
        Icon::Download
    } else if line.contains("命令") || line.contains("command") || line.contains("终端") {
        Icon::Command
    } else if line.contains("图像") || line.contains("图片") || line.contains("image") {
        Icon::Image
    } else if line.contains("编辑") || line.contains("修改") || line.starts_with("Edited") {
        Icon::Edit
    } else if line.contains("搜索") || line.contains("查找") || line.starts_with("Search") {
        Icon::Search
    } else if line.contains("文件") || line.starts_with("Read ") {
        Icon::File
    } else if line.starts_with("用时") || line.starts_with("Worked for") {
        Icon::History
    } else {
        Icon::Think
    }
}
pub unsafe fn icon(dc: HDC, x: i32, y: i32, kind: Icon, ink: u32) {
    draw_icon(dc, x, y, kind, ink, 1)
}
pub unsafe fn draw_icon(dc: HDC, x: i32, y: i32, kind: Icon, ink: u32, scale: i32) {
    let stroke = |points: &[(i32, i32)]| {
        if scale == 1 {
            ui::stroke(dc, x, y, points, 1.35, ink);
        } else {
            let enlarged: Vec<_> = points.iter().map(|(x, y)| (x * scale, y * scale)).collect();
            ui::stroke(dc, x, y, &enlarged, 2., ink);
        }
    };
    let frame = || {
        stroke(&[
            (3, 2),
            (13, 2),
            (15, 4),
            (15, 12),
            (13, 14),
            (3, 14),
            (1, 12),
            (1, 4),
            (3, 2),
        ])
    };
    match kind {
        Icon::Command => {
            frame();
            stroke(&[(4, 6), (6, 8), (4, 10)]);
            stroke(&[(8, 10), (11, 10)]);
        }
        Icon::Image => {
            frame();
            stroke(&[(2, 12), (6, 8), (9, 11), (12, 8), (15, 11)]);
            ui::pill(
                dc,
                RECT {
                    left: x + px(9 * scale),
                    top: y + px(4 * scale),
                    right: x + px(12 * scale),
                    bottom: y + px(7 * scale),
                },
                px(3 * scale),
                ink,
            );
        }
        Icon::Edit => {
            stroke(&[(2, 14), (3, 10), (12, 1), (15, 4), (6, 13), (2, 14)]);
            stroke(&[(10, 3), (13, 6)]);
            stroke(&[(10, 14), (15, 14)]);
        }
        Icon::Search => {
            stroke(&[
                (6, 1),
                (9, 2),
                (11, 5),
                (11, 8),
                (9, 11),
                (6, 12),
                (3, 11),
                (1, 8),
                (1, 5),
                (3, 2),
                (6, 1),
            ]);
            stroke(&[(10, 10), (15, 15)]);
        }
        Icon::Think => {
            stroke(&[
                (6, 2),
                (7, 6),
                (11, 8),
                (7, 10),
                (6, 14),
                (5, 10),
                (1, 8),
                (5, 6),
                (6, 2),
            ]);
            stroke(&[(13, 1), (13, 5)]);
            stroke(&[(11, 3), (15, 3)]);
        }
        Icon::Download => {
            stroke(&[(8, 1), (8, 10)]);
            stroke(&[(4, 6), (8, 10), (12, 6)]);
            stroke(&[(2, 11), (2, 14), (14, 14), (14, 11)]);
        }
        Icon::History => {
            stroke(&[
                (2, 7),
                (3, 4),
                (6, 2),
                (10, 2),
                (13, 4),
                (14, 7),
                (14, 9),
                (13, 12),
                (10, 14),
                (6, 14),
                (3, 12),
            ]);
            stroke(&[(1, 3), (2, 7), (5, 6)]);
            stroke(&[(8, 5), (8, 8), (11, 10)]);
        }
        Icon::File => {
            stroke(&[(3, 1), (10, 1), (14, 5), (14, 15), (3, 15), (3, 1)]);
            stroke(&[(10, 1), (10, 5), (14, 5)]);
            stroke(&[(6, 9), (11, 9)]);
            stroke(&[(6, 12), (9, 12)]);
        }
    }
}

unsafe fn grid(
    dc: HDC,
    width: i32,
    top: i32,
    bottom: i32,
    header: bool,
    columns: std::sync::Arc<[i32]>,
) {
    let left = px(4);
    let right = width - px(6);
    let paint = |left, top, right, bottom, color| {
        SetDCBrushColor(dc, COLORREF(color));
        FillRect(
            dc,
            &RECT {
                left,
                top,
                right,
                bottom,
            },
            HBRUSH(GetStockObject(DC_BRUSH).0),
        );
    };
    if header {
        paint(left, top, right, bottom, 0xf5f4f3);
    }
    let border = 0xd2d0ce;
    paint(left, top, right, top + 1, border);
    paint(left, bottom, right, bottom + 1, border);
    paint(left, top, left + 1, bottom, border);
    paint(right - 1, top, right, bottom, border);
    for &tab in columns.iter() {
        let x = px(tab - 10);
        if x < right {
            paint(x, top, x + 1, bottom, border);
        }
    }
}

impl Icon {
    pub fn description(self) -> &'static str {
        match self {
            Self::History => "历史记录",
            Self::Command => "执行命令",
            Self::Image => "查看图片",
            Self::Edit => "编辑文件",
            Self::Search => "搜索",
            Self::Think => "思考与处理",
            Self::Download => "下载文件",
            Self::File => "查看文件",
        }
    }
}
pub unsafe fn icon_at(ed: HWND, local: POINT) -> Option<Icon> {
    if local.x < px(3) || local.x > px(26) {
        return None;
    }
    for mark in links::marks() {
        let Mark::Symbol(index, kind) = mark else {
            continue;
        };
        let y = point(ed, index).y + px(if kind == Icon::Download { 9 } else { 5 });
        if (y - px(2)..y + px(19)).contains(&local.y) {
            return Some(kind);
        }
    }
    None
}
