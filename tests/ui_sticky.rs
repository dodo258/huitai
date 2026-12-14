//! 滚到组中间时组标题钉在列表第一行，看得到、点得到，选中的对话不会被它盖住；矮窗口（不留白）和够高的窗口（组前空一行）都一样。

mod ui_support;

use std::path::PathBuf;
use std::time::Instant;

use huitai::core::Vendor;
use huitai::ui::App;
use huitai::ui::rows::{GroupKey, Row};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use ui_support::*;

const W: u16 = 120;
/// 列表区只有 3 行高，shop 展开的 3 条对话加上前面的置顶组放不下，得滚。不到 24 行，不留白。
const H: u16 = 6;

fn shop_header(app: &App) -> usize {
    let l = app.list();
    let key = GroupKey::Project(PathBuf::from("/Users/demo/projects/shop"));
    l.rows
        .iter()
        .position(|r| matches!(*r, Row::Header(g) if l.groups[g].key == key))
        .expect("演示数据里有 shop")
}

/// 选中 shop 组标题、确保展开，再往下走到组里最后一条对话。
fn scrolled_into_shop() -> App {
    let mut app = demo_app(Vendor::Claude);
    render(&mut app, W, H);
    let h = shop_header(&app);
    while app.list().selected != h {
        let down = app.list().selected < h;
        app.key(key(if down { KeyCode::Down } else { KeyCode::Up }));
    }
    app.key(key(KeyCode::Right));
    let h = shop_header(&app);
    let last = app
        .list()
        .rows
        .iter()
        .rposition(
            |r| matches!(*r, Row::Item { group, .. } if Row::Header(group) == app.list().rows[h]),
        )
        .expect("shop 展开后有对话");
    while app.list().selected < last {
        app.key(key(KeyCode::Down));
        render(&mut app, W, H);
    }
    app
}

fn line_text(buf: &Buffer, y: u16) -> String {
    dump(buf)
        .lines()
        .nth(usize::from(y))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn group_header_sticks_to_the_top_when_scrolled_inside() {
    let mut app = scrolled_into_shop();
    let buf = render(&mut app, W, H);
    let list = app.areas.list;
    let h = shop_header(&app);
    assert!(app.list().offset > h, "组标题已经滚出去了");
    assert_eq!(app.list().sticky(), Some(h));
    let top = line_text(&buf, list.y);
    assert!(top.contains("shop"), "第一行是钉住的组标题：{top}");
    // 矮窗口不留白：表头紧贴顶栏，列表从第 2 行起。
    assert_eq!(list.y, 2);
}

#[test]
fn selected_item_is_never_hidden_under_the_sticky_header() {
    let mut app = scrolled_into_shop();
    // 往上走回组里第一条对话，每一步选中的都在第一行以下。
    let h = shop_header(&app);
    while app.list().selected > h + 1 {
        app.key(key(KeyCode::Up));
        render(&mut app, W, H);
        let l = app.list();
        if l.sticky().is_some() {
            assert!(l.selected > l.offset, "选中的对话被钉住的组标题盖住了");
        }
    }
}

#[test]
fn clicking_the_sticky_header_selects_the_group() {
    let mut app = scrolled_into_shop();
    render(&mut app, W, H);
    let list = app.areas.list;
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list.x + 10,
        row: list.y,
        modifiers: KeyModifiers::NONE,
    };
    app.mouse(click, Instant::now());
    assert_eq!(app.list().selected, shop_header(&app));
    // 选中组标题后按 ← 收起。
    app.key(key(KeyCode::Left));
    let buf = render(&mut app, W, H);
    assert!(app.list().sticky().is_none());
    assert!(dump(&buf).contains("▸ shop"));
}

/// 够高的窗口里组标题上面空一行：组标题照样画在 `line_heights` 算出来的那一行（空行在它上面），
/// 钉住、点钉住的标题也照旧。
#[test]
fn headers_land_on_their_line_with_gaps() {
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, W, 30);
    let list = app.areas.list;
    assert_eq!(list.y, 4);
    let heights = app.line_heights();
    let l = app.list();
    let mut gaps = 0;
    for (i, r) in l.rows.iter().enumerate().skip(l.offset) {
        let Row::Header(g) = *r else { continue };
        // 组标题画在它那几行的最后一行（上面可能空一行）。
        let line = heights[l.offset..=i].iter().sum::<usize>() - 1;
        if line >= usize::from(list.height) {
            break;
        }
        let y = list.y + line as u16;
        let text = line_text(&buf, y);
        assert!(text.contains(&l.groups[g].label), "第 {y} 行：{text}");
        if app.gap_before(i) {
            gaps += 1;
            let above = line_text(&buf, y - 1);
            assert!(
                above[..above.len().min(usize::from(list.width))]
                    .trim()
                    .is_empty(),
                "组标题上面空一行：{above}"
            );
        }
    }
    assert!(gaps > 0, "演示数据里有展开的组，至少空一行");
}
