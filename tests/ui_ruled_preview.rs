//! 刻度线样式的预览：标题行写对话标题，下面是「路径 · 分支」、状态行、消息。
//! 连续同作者只写一次作者行，`**…**` 画成粗体，按整条取消息。数据全是手写的假对话。

mod ui_support;

use std::time::{Duration, Instant};

use huitai::core::{SessionId, Vendor};
use huitai::quota::ContextUse;
use huitai::sources::{PreviewMessage, Role};
use huitai::ui::{App, Preview, Theme};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::style::{Color, Modifier};

use ui_support::*;

const W: u16 = 120;
/// 停着的对话：没有画面、没有计划，预览里只有路径、状态、空行和消息。
const STOPPED: &str = "c-shop-3";

fn msg(role: Role, text: &str) -> PreviewMessage {
    PreviewMessage {
        role,
        text: text.to_owned(),
        at: Some(now() - Duration::from_secs(14 * 60)),
    }
}

fn app_with(messages: Vec<PreviewMessage>) -> App {
    let mut app = demo_app(Vendor::Claude);
    select_id(&mut app, STOPPED);
    let at = app.selected_entry().unwrap().session.last_active;
    app.set_preview(
        SessionId::from(STOPPED),
        Preview {
            at,
            messages: Ok(messages),
        },
    );
    app
}

/// 预览正文第 `y` 行（从正文区顶上数）左边的内边距之后的字，去掉行尾空白。
fn body_row(app: &App, buf: &Buffer, y: u16) -> String {
    text_in(app, buf, app.areas.preview.y + y)
}

fn text_in(app: &App, buf: &Buffer, y: u16) -> String {
    let area = app.areas.preview;
    let mut out = String::new();
    let mut x = area.x + 3;
    while x < area.right() {
        let s = buf[(x, y)].symbol();
        out.push_str(s);
        x += huitai::ui::text::width(s).max(1) as u16;
    }
    out.trim_end().to_owned()
}

fn body(app: &App, buf: &Buffer) -> Vec<String> {
    (0..app.areas.preview.height)
        .map(|y| body_row(app, buf, y))
        .collect()
}

/// 正文里 `needle` 第一次出现处的格子。
fn find(app: &App, buf: &Buffer, needle: &str) -> (u16, u16) {
    let area = app.areas.preview;
    for y in area.y..area.bottom() {
        let line = text_in(app, buf, y);
        if let Some(i) = line.find(needle) {
            let x = area.x + 3 + huitai::ui::text::width(&line[..i]) as u16;
            return (x, y);
        }
    }
    panic!("预览里没有 {needle}：\n{}", body(app, buf).join("\n"));
}

/// `needle` 占的每一格是不是粗体。
fn bold_cells(app: &App, buf: &Buffer, needle: &str) -> Vec<bool> {
    let (x, y) = find(app, buf, needle);
    let mut out = Vec::new();
    let mut at = x;
    for c in needle.chars() {
        out.push(buf[(at, y)].modifier.contains(Modifier::BOLD));
        at += huitai::ui::text::width(&c.to_string()) as u16;
    }
    out
}

fn style_at(app: &App, buf: &Buffer, needle: &str) -> (Color, bool) {
    let cell = &buf[find(app, buf, needle)];
    (cell.fg, cell.modifier.contains(Modifier::BOLD))
}

fn is_author(line: &str) -> bool {
    line == "你" || line == "Claude" || line.starts_with("你  ") || line.starts_with("Claude  ")
}

#[test]
fn title_path_and_status_come_first() {
    let mut app = app_with(vec![msg(Role::User, "结算页首屏要 3 秒")]);
    app.contexts.insert(
        SessionId::from(STOPPED),
        ContextUse {
            percent: 41.0,
            at: now(),
        },
    );
    let buf = render(&mut app, W, 30);
    let head = app.areas.preview.y - 1;
    assert_eq!(text_in(&app, &buf, head), "结算页首屏加载慢，查一下原因");
    let x = app.areas.preview.x + 3;
    assert_eq!(buf[(x, head)].fg, Theme::DARK.title);
    assert!(buf[(x, head)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(x, head)].bg, Theme::DARK.preview, "标题行不垫栏底色");

    let rows = body(&app, &buf);
    assert_eq!(rows[0], "~/projects/shop", "{rows:#?}");
    assert_eq!(rows[1], "○ 已停 · 上下文 41%", "{rows:#?}");
    assert_eq!(rows[2], "");
    assert!(rows[3].starts_with("你  "), "{rows:#?}");
    assert_eq!(rows[4], "结算页首屏要 3 秒");
    assert_eq!(style_at(&app, &buf, "~/projects").0, Theme::DARK.faint);
    assert_eq!(style_at(&app, &buf, "上下文").0, Theme::DARK.faint);
    // 不画线。
    assert!(!rows.iter().any(|r| r.contains('─')), "{rows:#?}");
}

#[test]
fn branch_follows_the_path_and_running_state_takes_its_color() {
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, W, 30);
    let rows = body(&app, &buf);
    assert_eq!(rows[0], "~/projects/shop · fix/checkout", "{rows:#?}");
    assert!(rows[1].ends_with(" 在跑"), "{rows:#?}");
    assert_eq!(
        style_at(&app, &buf, "在跑").0,
        Theme::DARK.state(huitai::core::SessionState::Running)
    );
}

#[test]
fn same_author_in_a_row_is_named_once() {
    let mut app = app_with(vec![
        msg(Role::User, "第一问"),
        msg(Role::Assistant, "答一"),
        msg(Role::Assistant, "答二"),
        msg(Role::User, "第二问"),
        msg(Role::User, "第三问"),
    ]);
    let buf = render(&mut app, W, 40);
    let text = body(&app, &buf)[3..].join("\n");
    assert_eq!(
        text.trim_end(),
        "你  14 分钟前\n第一问\n\nClaude  14 分钟前\n答一\n\n答二\n\n你  14 分钟前\n第二问\n\n第三问"
    );
    let accent = Theme::DARK.accent(Vendor::Claude);
    assert_eq!(style_at(&app, &buf, "你  "), (Theme::DARK.title, true));
    assert_eq!(style_at(&app, &buf, "Claude  "), (accent, true));
    assert_eq!(
        style_at(&app, &buf, "14 分钟前"),
        (Theme::DARK.faint, false)
    );
    assert_eq!(style_at(&app, &buf, "第一问"), (Theme::DARK.text, false));
}

#[test]
fn double_stars_are_bold_and_hidden() {
    let mut app = app_with(vec![msg(
        Role::Assistant,
        "改成 **并行请求** 之后就好了\n\
         算 2 ** 10 和 `a**b**c` 不变，单个 ** 也留着\n\
         ```\n\
         let x = **ptr**;\n\
         ```",
    )]);
    let buf = render(&mut app, W, 30);
    let rows = body(&app, &buf).join("\n");
    assert!(rows.contains("改成 并行请求 之后就好了"), "{rows}");
    assert_eq!(bold_cells(&app, &buf, "并行请求"), [true; 4]);
    assert_eq!(bold_cells(&app, &buf, "改成 "), [false; 3]);
    assert_eq!(bold_cells(&app, &buf, "之后就好了"), [false; 5]);
    for kept in [
        "2 ** 10",
        "`a**b**c`",
        "单个 ** 也",
        "```",
        "let x = **ptr**;",
    ] {
        assert!(rows.contains(kept), "{kept}\n{rows}");
    }
}

/// 代码里的幂运算 `a**b**c` 不当成粗体：空行后缩进四格的代码块，和四个反引号围起来、里面写着三个反引号示例的代码块。
#[test]
fn power_operator_in_code_blocks_is_kept() {
    for text in [
        "看这一行：\n\n    answer = a**b**c\n\n说完了 **重点**",
        "示例：\n````markdown\n```python\nanswer = a**b**c\n```\n````\n说完了 **重点**",
    ] {
        let mut app = app_with(vec![msg(Role::Assistant, text)]);
        let buf = render(&mut app, W, 30);
        let rows = body(&app, &buf).join("\n");
        assert!(rows.contains("answer = a**b**c"), "{text}\n{rows}");
        // 代码块后面的正文照样画粗体。
        assert!(rows.contains("说完了 重点"), "{text}\n{rows}");
        assert_eq!(bold_cells(&app, &buf, "重点"), [true; 2]);
    }
    // 段落里的续行缩进四格不是代码。
    let mut app = app_with(vec![msg(Role::Assistant, "第一行\n    **续行**")]);
    let buf = render(&mut app, W, 30);
    assert_eq!(bold_cells(&app, &buf, "续行"), [true; 2]);
}

/// 粗体跨过折行：两行里的字都是粗的，行首行尾没有星号，零宽记号不占格。
#[test]
fn bold_survives_wrapping() {
    let words = "很长的重点".repeat(12);
    let mut app = app_with(vec![msg(Role::Assistant, &format!("**{words}**然后"))]);
    let buf = render(&mut app, W, 30);
    let rows = body(&app, &buf);
    let inner = usize::from(app.areas.preview.width) - 5;
    let lines: Vec<&String> = rows.iter().filter(|r| r.contains("重点")).collect();
    assert!(lines.len() >= 2, "{rows:#?}");
    assert!(
        huitai::ui::text::width(lines[0]) >= inner - 1,
        "记号不占格，第一行排满：{rows:#?}"
    );
    assert!(!rows.iter().any(|r| r.contains('*')), "{rows:#?}");
    for l in &lines {
        let part: String = l.chars().take_while(|&c| c != '然').collect();
        assert!(bold_cells(&app, &buf, &part).iter().all(|&b| b), "{part}");
    }
    assert_eq!(bold_cells(&app, &buf, "然后"), [false; 2]);
}

fn many() -> Vec<PreviewMessage> {
    (0..12)
        .map(|i| {
            let role = if i % 4 < 2 {
                Role::User
            } else {
                Role::Assistant
            };
            let text = (0..=i % 3)
                .map(|j| format!("消息{i}第{j}行"))
                .collect::<Vec<_>>()
                .join("\n");
            msg(role, &text)
        })
        .collect()
}

fn wheel(app: &mut App, kind: MouseEventKind) {
    let ev = MouseEvent {
        kind,
        column: app.areas.preview.x + 5,
        row: app.areas.preview.y + 5,
        modifiers: KeyModifiers::NONE,
    };
    app.mouse(ev, Instant::now());
}

/// 任何高度、滚到任何位置，消息区第一行都是作者行，紧接着是某条消息的第一行。
#[test]
fn first_message_is_never_half() {
    let check = |app: &App, buf: &Buffer, h: u16| -> String {
        let rows = body(app, buf);
        if rows.len() < 5 {
            return String::new();
        }
        assert!(is_author(&rows[3]), "{h} 行高：\n{}", rows.join("\n"));
        assert!(
            rows[4].ends_with("第0行") || rows[4] == "…",
            "{h} 行高：\n{}",
            rows.join("\n")
        );
        rows[4].clone()
    };
    for h in 10..=45 {
        let mut app = app_with(many());
        let buf = render(&mut app, W, h);
        let mut top = check(&app, &buf, h);
        // 没滚时最新一条整条看得到。
        if app.areas.preview.height >= 9 {
            let rows = body(&app, &buf).join("\n");
            assert!(rows.contains("消息11第2行"), "{h} 行高：\n{rows}");
        }
        for _ in 0..14 {
            wheel(&mut app, MouseEventKind::ScrollUp);
            let buf = render(&mut app, W, h);
            let now = check(&app, &buf, h);
            // 每拨一下往前多看一条，直到第一条。
            if !top.is_empty() && !top.starts_with("消息0第") && top != "…" {
                assert_ne!(now, top, "{h} 行高：拨了没动");
            }
            top = now;
        }
        if app.areas.preview.height >= 5 {
            assert_eq!(top, "消息0第0行", "{h} 行高能滚到头");
        }
    }
}

/// 最新一条自己就放不下：从它开头画起，末行省略号。
#[test]
fn oversized_last_message_starts_at_its_author_line() {
    let text = (0..8)
        .map(|i| format!("长消息第{i}行"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut app = app_with(vec![msg(Role::User, "前一条"), msg(Role::Assistant, &text)]);
    let buf = render(&mut app, W, 12);
    let rows = body(&app, &buf);
    assert!(rows[3].starts_with("Claude  "), "{rows:#?}");
    assert_eq!(rows[4], "长消息第0行");
    assert_eq!(rows.last().unwrap(), "…", "{rows:#?}");
}
