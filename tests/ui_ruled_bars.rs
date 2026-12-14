//! 刻度线样式的顶栏和底栏：当前厂商是强调色实块、别的家次要色；右边是待处理、别处、10 格额度刻度条；
//! 维护说明在底栏；窄屏顶栏是 `‹ ✻ Claude › i/n`、底栏 4 个键。

mod ui_support;

use std::time::{Instant, SystemTime};

use huitai::core::{QuotaReading, QuotaValue, QuotaWindow, SessionId, Vendor};
use huitai::ui::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use ui_support::*;

const W: u16 = 120;
const H: u16 = 30;

fn line(buf: &Buffer, y: u16) -> String {
    dump(buf).lines().nth(usize::from(y)).unwrap().to_owned()
}

fn top(app: &mut App, w: u16) -> String {
    line(&render(app, w, H), 0)
}

fn bottom(app: &mut App, w: u16) -> String {
    line(&render(app, w, H), H - 1)
}

fn tab_rect(app: &App, v: Vendor) -> Rect {
    app.areas.tabs.iter().find(|(t, _)| *t == v).unwrap().1
}

/// 第 `y` 行第一个是 `sym` 的格子。
fn x_of(buf: &Buffer, y: u16, sym: &str) -> u16 {
    (0..buf.area.width)
        .find(|&x| buf[(x, y)].symbol() == sym)
        .unwrap_or_else(|| panic!("第 {y} 行没有 {sym}：{}", line(buf, y)))
}

fn click(app: &mut App, r: Rect) {
    app.mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: r.x,
            row: r.y,
            modifiers: KeyModifiers::NONE,
        },
        Instant::now(),
    );
}

fn claude_used(used: f32) -> App {
    let mut app = demo_app(Vendor::Claude);
    let window = QuotaWindow {
        label: "5 小时".to_owned(),
        used_percent: used,
        window_minutes: Some(300),
        resets_at: None::<SystemTime>,
    };
    app.quota.insert(
        (Vendor::Claude, String::new()),
        QuotaReading {
            value: QuotaValue::Windows(vec![window]),
            source: "状态栏".to_owned(),
            at: now(),
        },
    );
    app
}

#[test]
fn current_vendor_is_an_accent_block() {
    for theme in [Theme::DARK, Theme::LIGHT] {
        let mut app = demo_app(Vendor::Claude);
        for v in [Vendor::Claude, Vendor::Codex, Vendor::Pi] {
            while app.vendor != v {
                app.key(key(ratatui::crossterm::event::KeyCode::Tab));
            }
            let buf = render_with(&mut app, W, H, &theme);
            let r = tab_rect(&app, v);
            // 整块（含前后各一格）是强调色底，字是加粗的 on_accent。
            for x in r.x..r.right() {
                assert_eq!(buf[(x, 0)].bg, theme.accent(v), "{v} 第 {x} 格底色");
            }
            assert_eq!(buf[(r.x, 0)].symbol(), " ");
            assert_eq!(buf[(r.right() - 1, 0)].symbol(), " ");
            assert_eq!(buf[(r.x + 1, 0)].fg, theme.on_accent());
            assert!(buf[(r.x + 1, 0)].modifier.contains(Modifier::BOLD));
            assert_eq!(buf[(r.right(), 0)].bg, theme.bar, "块后面回到顶栏底色");
            // 别的家不垫底色、次要色，标签之间空一格、不画竖线。
            for (other, r) in app.areas.tabs.clone() {
                if other != v {
                    assert_eq!(buf[(r.x, 0)].bg, theme.bar, "{other}");
                    assert_eq!(buf[(r.x, 0)].fg, theme.muted, "{other}");
                }
            }
            let tabs = &app.areas.tabs;
            assert!(tabs.windows(2).all(|p| p[1].1.x == p[0].1.right() + 1));
            assert!(!line(&buf, 0).contains('│'));
            // 「会话台」是标题色加粗，不垫底色。
            let x = x_of(&buf, 0, "会");
            assert_eq!(buf[(x, 0)].fg, theme.title);
            assert_eq!(buf[(x, 0)].bg, theme.bar);
            assert!(buf[(x, 0)].modifier.contains(Modifier::BOLD));
        }
    }
}

#[test]
fn right_side_is_pending_elsewhere_and_a_ten_cell_gauge() {
    let mut app = demo_app(Vendor::Claude);
    app.open_elsewhere.insert(SessionId::from("c-api-1"));
    let t = top(&mut app, 140);
    assert!(
        t.contains("◆3 待处理    ●1 别处    5h ▮▮╍╍╍╍╍╍╍╍ 23%"),
        "{t}"
    );
    assert!(!t.contains("在跑") && !t.contains("额度"), "{t}");
    assert!(app.areas.status.right() < app.areas.elsewhere.x);
}

#[test]
fn gauge_turns_yellow_then_red() {
    let t = Theme::DARK;
    let accent = t.accent(Vendor::Claude);
    let yellow = t.state(huitai::core::SessionState::Waiting);
    for (used, filled, percent) in [
        (50.0, accent, t.title),
        (80.0, yellow, yellow),
        (94.0, yellow, yellow),
        (95.0, t.alert(), t.alert()),
    ] {
        let buf = render(&mut claude_used(used), W, H);
        assert_eq!(buf[(x_of(&buf, 0, "▮"), 0)].fg, filled, "{used}%");
        // 95% 起十格全满了，没有空格子。
        if used < 95.0 {
            assert_eq!(buf[(x_of(&buf, 0, "╍"), 0)].fg, t.rule(accent), "{used}%");
        }
        let pct = &buf[(x_of(&buf, 0, "%"), 0)];
        assert_eq!(pct.fg, percent, "{used}%");
        assert!(pct.modifier.contains(Modifier::BOLD));
    }
}

#[test]
fn maintenance_note_sits_in_the_bottom_bar() {
    let mut app = demo_app(Vendor::Claude);
    app.old_host = Some(["a", "b"].into_iter().map(SessionId::from).collect());
    app.new_version = Some("0.2.0".to_owned());
    let note = "后台是旧版，2 条对话结束后自动换新";
    let buf = render(&mut app, 140, H);
    let (first, last) = (line(&buf, 0), line(&buf, H - 1));
    assert!(!first.contains("后台是旧版"), "{first}");
    assert!(
        last.ends_with(&format!("后台 1 在跑 · {note} · 路径：~/projects/shop")),
        "{last}"
    );
    assert_eq!(buf[(x_of(&buf, H - 1, "旧"), H - 1)].fg, Theme::DARK.faint);
    // 100 列写不下全句：短写，路径和常用键照旧。
    let last = bottom(&mut app, 100);
    assert!(
        last.contains("后台是旧版 · 路径：~/projects/shop") && last.contains("? 全部按键"),
        "{last}"
    );

    // 有新版的提示也在底栏，关了检查就不提示。
    app.old_host = None;
    assert!(bottom(&mut app, 140).contains("有新版 0.2.0 · ai update"));
    assert!(!top(&mut app, 140).contains("有新版"));
    app.config.check_updates = false;
    assert!(!bottom(&mut app, 140).contains("有新版"));
}

#[test]
fn bottom_bar_colors_and_click_areas() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, W, H);
    let y = H - 1;
    let last = line(&buf, y);
    assert!(
        last.starts_with(" ⏎ 回到它    v 看全文    x 结束    ? 全部按键"),
        "{last}"
    );
    let accent = t.accent(Vendor::Claude);
    let enter = &buf[(x_of(&buf, y, "⏎"), y)];
    assert_eq!(enter.fg, accent);
    assert!(enter.modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(x_of(&buf, y, "回"), y)].fg, t.muted);
    let running = t.state(huitai::core::SessionState::Running);
    assert_eq!(buf[(x_of(&buf, y, "后"), y)].fg, running);

    // 点击区正好盖住各自的字。
    let text = |r: Rect| -> String { (r.x..r.right()).map(|x| buf[(x, y)].symbol()).collect() };
    assert!(text(app.areas.background).ends_with(" 在 跑 "));
    assert_eq!(text(app.areas.path), "~/projects/shop");
    let path = &buf[(app.areas.path.x, y)];
    assert!(path.modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn narrow_top_bar_shows_only_the_current_vendor() {
    let mut app = demo_app(Vendor::Codex);
    app.open_elsewhere.insert(SessionId::from("c-api-1"));
    let t = top(&mut app, 50);
    assert!(t.starts_with(" ‹  ◎ Codex  › 2/8"), "{t}");
    assert!(t.ends_with("◆3  9%"), "{t}");
    assert!(
        !t.contains("会话台") && !t.contains("别处") && !t.contains('▮'),
        "{t}"
    );
    assert!(!app.areas.status.is_empty());

    // 箭头能点：往前一家、往后一家。
    let r = tab_rect(&app, Vendor::Claude);
    click(&mut app, r);
    assert_eq!(app.vendor, Vendor::Claude);
    render(&mut app, 50, H);
    let r = tab_rect(&app, Vendor::Codex);
    click(&mut app, r);
    assert_eq!(app.vendor, Vendor::Codex);
}

#[test]
fn narrow_bottom_bar_has_four_keys() {
    let mut app = demo_app(Vendor::Claude);
    app.old_host = Some(["a"].into_iter().map(SessionId::from).collect());
    // ⏎ 的叫法跟着选中项：在跑的是「回到它」，停着的是「接着聊」。
    assert!(bottom(&mut app, 50).starts_with(" ⏎ 回到它    v 全文"));
    select_id(&mut app, "c-shop-3");
    let last = bottom(&mut app, 50);
    assert_eq!(last, " ⏎ 接着聊    v 全文    / 搜索    ? 更多");
    assert!(app.areas.path.is_empty() && app.areas.background.is_empty());
}

#[test]
fn tiny_terminal_does_not_panic() {
    let mut app = demo_app(Vendor::Claude);
    app.old_host = Some(["a"].into_iter().map(SessionId::from).collect());
    app.open_elsewhere.insert(SessionId::from("c-api-1"));
    for w in 1..=140 {
        render(&mut app, w, H);
    }
}
