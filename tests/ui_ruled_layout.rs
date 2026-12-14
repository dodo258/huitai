//! 刻度线样式的版面：24 行起顶栏下空一行、表头、再空一行，列表从第 4 行起，展开的组前后各空一行；
//! 不到 24 行都不空，表头紧贴顶栏。加了空行以后鼠标点组标题、点对话行、滚动、点钉住的组标题都点得准。
//! 数据全是手写的假对话。

mod ui_support;

use std::path::PathBuf;
use std::time::Instant;

use huitai::core::{Config, Vendor};
use huitai::ui::App;
use huitai::ui::rows::Row;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use ui_support::*;

const W: u16 = 120;

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// 6 个项目、每个 3 条对话，全部展开：比 24 行窗口的列表区长，得滚。
fn grouped_app() -> App {
    let mut app = App::new(
        PathBuf::from(HOME),
        PathBuf::from("/Users/demo/projects/p0"),
        Config::default(),
    );
    app.now = now();
    let mut fakes = Vec::new();
    for p in 0..6u64 {
        let cwd = leak(format!("/Users/demo/projects/p{p}"));
        app.folds.expanded.insert(PathBuf::from(cwd));
        for k in 0..3u64 {
            fakes.push(Fake {
                id: leak(format!("c-p{p}-{k}")),
                cwd,
                title: leak(format!("项目 p{p} 的第 {k} 条对话")),
                mins: 10 + p * 60 + k,
                messages: 4,
                branch: None,
                pinned: false,
                archived: false,
                automatic: false,
            });
        }
    }
    let mut entries: Vec<_> = fakes.iter().map(|x| entry(Vendor::Claude, x)).collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.session.last_active));
    app.set_entries(Vendor::Claude, entries);
    app
}

fn lines(buf: &Buffer) -> Vec<String> {
    dump(buf).lines().map(str::to_owned).collect()
}

/// 列表那一栏（左边 `width` 格）这一行的字，去掉行尾空白。
fn list_col(line: &str, width: u16) -> String {
    line.chars()
        .scan(0usize, |w, c| {
            *w += huitai::ui::text::width(&c.to_string());
            (*w <= usize::from(width)).then_some(c)
        })
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// 第 `i` 行（组标题或对话）此刻画在屏幕哪一行；组标题上面空的那行不算它的。
fn screen_y(app: &App, i: usize) -> Option<u16> {
    let l = app.list();
    let heights = app.line_heights();
    if i < l.offset {
        return None;
    }
    let top: usize = heights[l.offset..i].iter().sum();
    let y = top + usize::from(app.gap_before(i));
    (y < usize::from(app.areas.list.height)).then(|| app.areas.list.y + y as u16)
}

/// 单击列表里屏幕第 `y` 行（标题那一列）。
fn click(app: &mut App, y: u16) {
    let ev = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: app.areas.list.x + 10,
        row: y,
        modifiers: KeyModifiers::NONE,
    };
    app.mouse(ev, Instant::now());
}

#[test]
fn roomy_window_has_blank_rows_around_the_head() {
    let mut app = grouped_app();
    let buf = render(&mut app, W, 24);
    let text = lines(&buf);
    assert!(app.roomy());
    let list = app.areas.list;
    assert_eq!((list.y, list.bottom()), (4, 23), "列表从第 4 行到底栏上面");
    assert_eq!(app.areas.preview.y, 3, "预览正文紧接着表头那行");
    assert!(list_col(&text[1], list.width).is_empty(), "顶栏下空一行");
    assert!(text[2].contains("项目"), "表头在第 2 行：{}", text[2]);
    assert!(list_col(&text[3], list.width).is_empty(), "表头下空一行");
}

#[test]
fn short_window_has_no_blank_rows() {
    let mut app = grouped_app();
    let buf = render(&mut app, W, 23);
    let text = lines(&buf);
    assert!(!app.roomy());
    let list = app.areas.list;
    assert_eq!((list.y, list.bottom()), (2, 22));
    assert_eq!(app.areas.preview.y, 2);
    assert!(text[1].contains("项目"), "表头紧贴顶栏：{}", text[1]);
    // 列表区里一行都不空，组和组之间也不空。
    for y in list.y..list.bottom() {
        let l = list_col(&text[usize::from(y)], list.width);
        assert!(!l.is_empty(), "第 {y} 行空了：\n{}", text.join("\n"));
    }
    assert!((0..app.list().rows.len()).all(|i| !app.gap_before(i)));
    assert!(app.line_heights().iter().all(|&h| h == 1));
}

#[test]
fn expanded_groups_are_separated_by_exactly_one_blank_row() {
    let mut app = grouped_app();
    let buf = render(&mut app, W, 40);
    let text = lines(&buf);
    let list = app.areas.list;
    let l = app.list();
    let mut seen = 0;
    for (i, r) in l.rows.iter().enumerate() {
        let Row::Header(g) = *r else { continue };
        let Some(y) = screen_y(&app, i) else { break };
        let y = usize::from(y);
        assert!(
            text[y].contains(&l.groups[g].label),
            "第 {y} 行该是组标题 {}：{}",
            l.groups[g].label,
            text[y]
        );
        if i == 0 {
            continue;
        }
        seen += 1;
        assert!(app.gap_before(i));
        assert!(
            list_col(&text[y - 1], list.width).is_empty(),
            "组标题上面空一行"
        );
        assert!(
            !list_col(&text[y - 2], list.width).is_empty(),
            "只空一行：\n{}",
            text.join("\n")
        );
    }
    assert!(seen >= 3, "屏幕上至少看得到几个组之间的空行");
}

#[test]
fn clicks_land_on_headers_and_items_not_on_gaps() {
    for h in [24, 23, 40] {
        let rows = grouped_app().list().rows.len();
        for i in 0..rows {
            let mut app = grouped_app();
            render(&mut app, W, h);
            let Some(y) = screen_y(&app, i) else { continue };
            let header = matches!(app.list().rows[i], Row::Header(_));
            let gap = app.gap_before(i);
            click(&mut app, y);
            if header {
                // 单击组标题选中它并收起。
                let l = app.list();
                assert!(
                    matches!(l.rows.get(l.selected), Some(Row::Header(_))),
                    "{h} 行高点第 {i} 行（组标题）"
                );
                assert_eq!(l.rows.len(), rows - 3, "{h} 行高点第 {i} 行：收起了那一组");
            } else {
                assert_eq!(app.list().selected, i, "{h} 行高点第 {i} 行（对话）");
            }
            // 组标题上面空的那行：什么都不选、不收起。
            if gap {
                let mut app = grouped_app();
                render(&mut app, W, h);
                let before = app.list().selected;
                click(&mut app, y - 1);
                assert_eq!(app.list().selected, before, "点空行不动选中");
                assert_eq!(app.list().rows.len(), rows, "点空行不收起");
            }
        }
    }
}

#[test]
fn scrolled_clicks_and_sticky_header_are_exact() {
    let mut app = grouped_app();
    render(&mut app, W, 24);
    // 走到最后一条，列表滚过去了。
    let last = app.list().rows.len() - 1;
    while app.list().selected < last {
        app.key(key(KeyCode::Down));
        render(&mut app, W, 24);
    }
    let list = app.areas.list;
    assert_eq!(list.y, 4);
    let (offset, sticky) = (app.list().offset, app.list().sticky());
    assert!(offset > 0, "滚过了");
    // 选中的最后一条整条在列表区里。
    let y = screen_y(&app, last).expect("选中的看得见");
    assert!(y < list.bottom());
    // 第一行是对话就有钉住的组标题，点它选中那一组；否则第一行就是组标题本身，上面不空。
    match sticky {
        Some(h) => {
            click(&mut app, list.y);
            assert_eq!(app.list().selected, h, "点钉住的组标题");
        }
        None => {
            assert!(matches!(app.list().rows[offset], Row::Header(_)));
            assert!(!app.gap_before(offset), "滚到的第一行上面不再空一行");
        }
    }
}

/// 滚到组中间：第一行是钉住的组标题，点它选中那组；它下面一行的对话照样点得准。
#[test]
fn sticky_header_in_a_roomy_window() {
    let mut app = grouped_app();
    render(&mut app, W, 24);
    // 往下走，直到第一行是某组中间的对话（组标题钉住）。
    let mut found = None;
    for _ in 0..app.list().rows.len() {
        app.key(key(KeyCode::Down));
        render(&mut app, W, 24);
        if let Some(h) = app.list().sticky() {
            found = Some(h);
            break;
        }
    }
    let h = found.expect("滚到组中间时有钉住的组标题");
    let list = app.areas.list;
    let below = app.list().offset + 1;
    let below_y = screen_y(&app, below).expect("第二行看得见");
    assert_eq!(below_y, list.y + 1);
    // 先点第二行的对话。
    if matches!(app.list().rows[below], Row::Item { .. }) {
        click(&mut app, below_y);
        assert_eq!(app.list().selected, below);
        render(&mut app, W, 24);
    }
    if app.list().sticky() == Some(h) {
        let top = app.areas.list.y;
        click(&mut app, top);
        assert_eq!(app.list().selected, h, "点钉住的组标题");
    }
}

/// 滚轮滚了以后，点到的还是画在那一行的那一条。
#[test]
fn wheel_then_click_is_exact() {
    let mut app = grouped_app();
    render(&mut app, W, 24);
    for _ in 0..4 {
        let ev = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: app.areas.list.x + 5,
            row: app.areas.list.y + 2,
            modifiers: KeyModifiers::NONE,
        };
        app.mouse(ev, Instant::now());
        render(&mut app, W, 24);
    }
    let buf = render(&mut app, W, 24);
    let text = lines(&buf);
    let l = app.list();
    let target = (l.offset + 1..l.rows.len())
        .find(|&i| matches!(l.rows[i], Row::Item { .. }) && screen_y(&app, i).is_some())
        .expect("屏幕上有对话");
    let Row::Item { entry, .. } = l.rows[target] else {
        unreachable!()
    };
    let title = l.entries[entry].session.title.clone().unwrap_or_default();
    let y = screen_y(&app, target).unwrap();
    assert!(
        text[usize::from(y)].contains(&title),
        "第 {y} 行画的是 {title}"
    );
    click(&mut app, y);
    assert_eq!(app.list().selected, target);
}
