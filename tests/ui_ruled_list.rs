//! 刻度线样式的列表（`docs/specs/2026-12-14-ui-ruled.md`「列表」）：展开的组标题是一根刻度线、不垫底色，
//! 切厂商时线和选中底色跟着换；收起的组和对话行各在固定的格子上；窄屏只留符号、标题和缩写的时间。
//! 数据全是手写的假对话。

mod ui_support;

use std::collections::HashSet;
use std::path::PathBuf;

use huitai::core::{Config, SessionId, SessionState, Vendor};
use huitai::quota::ContextUse;
use huitai::ui::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier};
use unicode_width::UnicodeWidthStr;

use ui_support::*;

const W: u16 = 120;
const H: u16 = 30;

/// 屏幕第 `y` 行列表那一栏（左边 `width` 格）的字。
fn list_line(buf: &Buffer, y: u16, width: u16) -> String {
    let mut out = String::new();
    let mut x = 0;
    while x < width {
        let s = buf[(x, y)].symbol();
        out.push_str(s);
        x += s.width().max(1) as u16;
    }
    out.trim_end().to_owned()
}

/// 列表里第一处 `needle` 在第几行、从第几格起。
fn find(app: &App, buf: &Buffer, needle: &str) -> (u16, u16) {
    let list = app.areas.list;
    (list.y..list.bottom())
        .find_map(|y| {
            let line = list_line(buf, y, list.width);
            line.find(needle).map(|i| (line[..i].width() as u16, y))
        })
        .unwrap_or_else(|| panic!("列表里没有「{needle}」：\n{}", dump(buf)))
}

fn line_of(app: &App, buf: &Buffer, needle: &str) -> String {
    let (_, y) = find(app, buf, needle);
    list_line(buf, y, app.areas.list.width)
}

/// 这一行列表栏里每一格的底色都是 `bg`（宽字符后面的占位格不算）。
fn assert_row_bg(buf: &Buffer, y: u16, width: u16, bg: Color) {
    let mut x = 0;
    while x < width {
        assert_eq!(
            buf[(x, y)].bg,
            bg,
            "第 {x} 格：{}",
            list_line(buf, y, width)
        );
        x += buf[(x, y)].symbol().width().max(1) as u16;
    }
}

fn fg_at(buf: &Buffer, at: (u16, u16)) -> Color {
    buf[at].fg
}

fn bold_at(buf: &Buffer, at: (u16, u16)) -> bool {
    buf[at].modifier.contains(Modifier::BOLD)
}

#[test]
fn expanded_group_header_is_a_rule_without_band() {
    let t = Theme::DARK;
    let accent = t.accent(Vendor::Claude);
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, W, H);
    let (x, y) = find(&app, &buf, "── 1  shop ─");
    let width = app.areas.list.width;
    assert_eq!(x, 1, "两边各空一格");
    let line = list_line(&buf, y, width);
    assert!(line.contains("─ 3 条 · 后台 2 "), "{line}");
    assert!(line.ends_with(" ──"), "{line}");
    assert_eq!(
        line.width(),
        usize::from(width) - 1,
        "线横跨整个列表：{line}"
    );
    // 没选中的组标题不垫底色。
    assert_row_bg(&buf, y, width, t.base);
    assert_eq!(fg_at(&buf, (1, y)), t.rule(accent), "线头是刻度线色");
    let number = find(&app, &buf, "1  shop");
    assert_eq!(number, (4, y));
    assert!(
        bold_at(&buf, number) && fg_at(&buf, number) == accent,
        "序号"
    );
    assert!(
        bold_at(&buf, (7, y)) && fg_at(&buf, (7, y)) == t.title,
        "名字"
    );
    let count = find(&app, &buf, "3 条");
    assert_eq!(fg_at(&buf, count), t.faint, "条数暗字");
    assert!(!dump(&buf).contains('▾'), "展开的组不再画箭头");

    // 选中组标题：整行选中底色，左边细条不盖住线头。
    app.key(key(KeyCode::Up));
    let buf = render(&mut app, W, H);
    let (_, y) = find(&app, &buf, "── 1  shop ─");
    assert_eq!(buf[(0, y)].symbol(), "▌");
    assert_eq!(buf[(1, y)].symbol(), "─");
    assert_row_bg(&buf, y, width, t.selected(accent));
}

#[test]
fn rule_and_selection_follow_the_vendor() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    let claude = t.accent(Vendor::Claude);
    let buf = render(&mut app, W, H);
    let (_, y) = find(&app, &buf, "── 1  shop");
    assert_eq!(fg_at(&buf, (1, y)), t.rule(claude));
    let (_, y) = find(&app, &buf, "购物车结算按钮");
    assert_eq!(buf[(10, y)].bg, t.selected(claude));
    assert_eq!((buf[(0, y)].symbol(), fg_at(&buf, (0, y))), ("▌", claude));

    app.key(key(KeyCode::Tab));
    assert_eq!(app.vendor, Vendor::Codex);
    press(&mut app, '1');
    let codex = t.accent(Vendor::Codex);
    assert_ne!(t.rule(codex), t.rule(claude));
    let buf = render(&mut app, W, H);
    let (_, y) = find(&app, &buf, "── 1  api");
    assert_eq!(fg_at(&buf, (1, y)), t.rule(codex));
    assert_eq!(fg_at(&buf, (4, y)), codex, "序号跟着换");
    let (_, y) = find(&app, &buf, "给订单列表接口");
    assert_eq!(buf[(10, y)].bg, t.selected(codex));
    assert_eq!((buf[(0, y)].symbol(), fg_at(&buf, (0, y))), ("▌", codex));
}

fn press(app: &mut App, c: char) {
    app.key(key(KeyCode::Char(c)));
}

#[test]
fn interrupted_group_is_a_yellow_rule() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    app.set_interrupted(HashSet::from([SessionId::from("c-api-2")]));
    let buf = render(&mut app, W, H);
    let (_, y) = find(&app, &buf, "── ‖  被中断 ─");
    let line = list_line(&buf, y, app.areas.list.width);
    assert!(line.ends_with("─ ⇧R 全部接着做 ──"), "{line}");
    assert_eq!(fg_at(&buf, (1, y)), t.rule_interrupted());
    let yellow = t.state(SessionState::Waiting);
    for needle in ["‖", "被中断"] {
        assert_eq!(fg_at(&buf, find(&app, &buf, needle)), yellow, "{needle}");
    }
    assert_eq!(fg_at(&buf, find(&app, &buf, "⇧R")), t.muted);
}

#[test]
fn collapsed_group_has_number_arrow_and_count() {
    let t = Theme::DARK;
    let accent = t.accent(Vendor::Claude);
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, W, H);
    let (x, y) = find(&app, &buf, "▸ blog  2 条");
    assert_eq!(x, 4, "▸ 在第 4 格：\n{}", dump(&buf));
    let line = list_line(&buf, y, app.areas.list.width);
    assert!(line.starts_with(" 2  ▸ blog"), "{line}");
    assert!(line.ends_with("1 小时前"), "时间靠右：{line}");
    assert!(line.contains("后台 1"), "有后台对话的写出来：{line}");
    assert!(
        bold_at(&buf, (1, y)) && fg_at(&buf, (1, y)) == accent,
        "序号"
    );
    assert!(
        bold_at(&buf, (6, y)) && fg_at(&buf, (6, y)) == t.text,
        "项目名"
    );

    // 折叠组：次要色、不加粗，没有序号。
    let (x, y) = find(&app, &buf, "agentq 工作树");
    assert_eq!(x, 6);
    assert!(!bold_at(&buf, (x, y)) && fg_at(&buf, (x, y)) == t.muted);
    assert_eq!(buf[(1, y)].symbol(), " ");

    // 收起 shop：条数和后台数写在名字后面，在跑的后台数带转圈。
    app.key(key(KeyCode::Left));
    let buf = render(&mut app, W, H);
    let line = line_of(&app, &buf, "▸ shop");
    assert!(line.contains("▸ shop  3 条 · 后台 2 "), "{line}");
}

/// 一组里混着的几种状态：状态符号、状态短词、标题各在固定的格子上。
#[test]
fn rows_line_up_in_fixed_columns() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    app.states
        .insert(SessionId::from("c-shop-3"), SessionState::Waiting);
    app.set_interrupted(HashSet::from([SessionId::from("c-api-2")]));
    let ctx = |percent| ContextUse { percent, at: now() };
    app.contexts.insert(SessionId::from("c-shop-1"), ctx(72.0));
    app.contexts.insert(SessionId::from("c-shop-2"), ctx(85.0));
    let buf = render(&mut app, W, H);
    let list = app.areas.list;

    let head = list_line(&buf, list.y - 2, list.width);
    for c in ["项目", "状态", "最近"] {
        assert!(head.contains(c), "{head}");
    }
    assert!(!head.contains("后台") && !head.contains("对话"), "{head}");
    assert_eq!(head.find("项目"), Some(4), "{head}");
    let status_x = head[..head.find("状态").unwrap()].width() as u16;

    for (title, word, state) in [
        ("购物车结算按钮", "在跑", SessionState::Running),
        ("把优惠券接口", "待读", SessionState::Done),
        ("结算页首屏", "等回复", SessionState::Waiting),
    ] {
        let (x, y) = find(&app, &buf, title);
        assert_eq!(x, 8, "{title}");
        assert_eq!(
            buf[(5, y)].fg,
            t.state(state),
            "{title} 的状态符号在第 5 格"
        );
        assert!(bold_at(&buf, (5, y)));
        let line = list_line(&buf, y, list.width);
        let at = line[..line.find(word).unwrap_or_else(|| panic!("{line}"))].width() as u16;
        assert_eq!(at, status_x, "{line}");
        assert_eq!(fg_at(&buf, (at, y)), t.state(state), "{line}");
    }
    let waiting = find(&app, &buf, "等回复");
    assert!(bold_at(&buf, waiting), "等回复加粗");

    // 上下文 80% 起才写，写在状态列左边。
    assert!(!line_of(&app, &buf, "购物车结算按钮").contains("上下文"));
    let line = line_of(&app, &buf, "把优惠券接口");
    let end = line[..line.find("上下文 85%").expect("快满的写出来")].width() + "上下文 85%".width();
    assert_eq!(end + 2, usize::from(status_x), "{line}");

    // 混着几个项目的组：多一列 14 格的项目名，普通项目组里不写。
    let (x, y) = find(&app, &buf, "订单服务超时排查");
    assert_eq!(x, 8 + 14);
    assert_eq!(buf[(8, y)].symbol(), "a", "项目名从第 8 格起");
    assert_eq!(fg_at(&buf, (8, y)), t.faint);
    assert!(!line_of(&app, &buf, "把优惠券接口").contains("shop"));

    // 没选中的标题是正文色常规字重，选中的是标题色加粗。
    let (x, y) = find(&app, &buf, "把优惠券接口");
    assert!(!bold_at(&buf, (x, y)) && fg_at(&buf, (x, y)) == t.text);
    select_id(&mut app, "c-shop-2");
    let buf = render(&mut app, W, H);
    let (x, y) = find(&app, &buf, "把优惠券接口");
    assert!(bold_at(&buf, (x, y)) && fg_at(&buf, (x, y)) == t.title);
}

#[test]
fn narrow_rows_keep_only_glyph_title_and_short_time() {
    let mut app = App::new(
        PathBuf::from(HOME),
        PathBuf::from("/Users/demo/projects/shop"),
        Config::default(),
    );
    app.now = now();
    let fake = |id, title, mins| Fake {
        id,
        cwd: "/Users/demo/projects/shop",
        title,
        mins,
        messages: 4,
        branch: None,
        pinned: false,
        archived: false,
        automatic: false,
    };
    let fakes = [
        fake("n-1", "第一条对话", 18),
        fake("n-2", "第二条对话", 2 * 60),
        fake("n-3", "第三条对话", 13 * 24 * 60),
    ];
    let entries = fakes.iter().map(|x| entry(Vendor::Claude, x)).collect();
    app.set_entries(Vendor::Claude, entries);
    app.states
        .insert(SessionId::from("n-2"), SessionState::Waiting);
    app.contexts.insert(
        SessionId::from("n-1"),
        ContextUse {
            percent: 90.0,
            at: now(),
        },
    );

    let buf = render(&mut app, 50, 24);
    for (title, time) in [("第一条", "18分"), ("第二条", "2时"), ("第三条", "13天")] {
        let (x, y) = find(&app, &buf, title);
        assert_eq!(x, 8);
        let line = list_line(&buf, y, 50);
        assert!(
            line.ends_with(&format!("对话{}{time}", " ".repeat(49 - 18 - time.width()))),
            "{line:?}"
        );
        assert_ne!(buf[(5, y)].symbol(), " ", "状态符号在第 5 格：{line}");
    }
    let text = dump(&buf);
    for word in ["分钟前", "天前", "等回复", "状态", "上下文"] {
        assert!(
            !text.lines().skip(1).any(|l| l.contains(word)),
            "窄屏不写 {word}：\n{text}"
        );
    }

    // 宽屏照旧写全。
    let text = dump(&render(&mut app, W, H));
    assert!(
        text.contains("18 分钟前") && text.contains("等回复"),
        "{text}"
    );
}
