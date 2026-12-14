//! 浮层的刻度线样式（`docs/specs/2026-12-14-ui-ruled.md`「浮层和其他页」）：分组标题画成 `── 找 ──────`，
//! 线是强调色派生的刻度线色，按键和刻度条跟着强调色走。数据全是手写的虚构内容。

mod ui_support;

use std::path::Path;
use std::time::Duration;

use huitai::core::{Account, Vendor};
use huitai::quota::{Balance, BalanceReport, BalanceRow, BalanceValue, KeyOrigin, Money, Provider};
use huitai::sources::{Part, PreviewMessage, Role, Transcript};
use huitai::ui::app::{CliReport, CliResult};
use huitai::ui::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::style::Color;

use ui_support::*;

const W: u16 = 120;
const H: u16 = 34;

/// 第一处 `needle` 的起始格。一格一个符号，宽字符后面的占位格跳过。
fn find(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
    let area = buf.area;
    for y in area.top()..area.bottom() {
        let mut text = String::new();
        let mut starts = Vec::new();
        let mut x = 0;
        while x < area.width {
            let s = buf[(x, y)].symbol();
            starts.push((text.len(), x));
            text.push_str(s);
            x += huitai::ui::text::width(s).max(1) as u16;
        }
        if let Some(i) = text.find(needle) {
            return starts.iter().find(|(at, _)| *at == i).map(|&(_, x)| (x, y));
        }
    }
    None
}

#[track_caller]
fn at(buf: &Buffer, needle: &str) -> (u16, u16) {
    find(buf, needle).unwrap_or_else(|| panic!("没有「{needle}」：\n{}", dump(buf)))
}

/// 从 `head`（`── 名字`）起：线头和名字后面第一段 `─` 都是 `line` 色。
#[track_caller]
fn assert_rule(buf: &Buffer, head: &str, line: Color) {
    let (x, y) = at(buf, head);
    let tail = x + huitai::ui::text::width(head) as u16 + 1;
    for x in [x, x + 1, tail, tail + 1] {
        let c = &buf[(x, y)];
        assert_eq!((c.symbol(), c.fg), ("─", line), "{head} 第 {x} 格");
    }
}

#[test]
fn help_group_titles_are_rules_in_the_current_vendor_colour() {
    for theme in [Theme::DARK, Theme::LIGHT] {
        for vendor in [Vendor::Claude, Vendor::Codex] {
            let mut app = demo_app(vendor);
            app.key(key(KeyCode::Char('?')));
            let buf = render_with(&mut app, W, H, &theme);
            let line = theme.rule(theme.accent(vendor));
            for group in ["── 找", "── 开", "── 整理", "── 项目", "── 其他"]
            {
                assert_rule(&buf, group, line);
            }
            // 组名标题色；按键是强调色。
            let (x, y) = at(&buf, "整理 ──");
            assert_eq!(buf[(x, y)].fg, theme.title);
            let (x, y) = at(&buf, "Tab ");
            assert_eq!(buf[(x, y)].fg, theme.accent(vendor));
            // 浮层底色。
            assert_eq!(buf[(x, y)].bg, theme.bar);
        }
    }
}

/// 两列的刻度线之间留空，不连成一根。
#[test]
fn help_columns_keep_a_gap_between_rules() {
    let mut app = demo_app(Vendor::Claude);
    app.key(key(KeyCode::Char('?')));
    let buf = render(&mut app, W, H);
    let (x, y) = at(&buf, "── 整理");
    assert_eq!(buf[(x - 1, y)].symbol(), " ");
    assert_eq!(buf[(x - 2, y)].symbol(), " ");
    assert_eq!(buf[(x - 3, y)].symbol(), "─", "左列的线画到空隙前");
}

#[test]
fn menu_keys_use_the_accent() {
    for vendor in [Vendor::Claude, Vendor::Codex] {
        let mut app = demo_app(vendor);
        render(&mut app, W, H);
        let list = app.areas.list;
        // 右键点一条对话（Codex 这边组收着，点组标题）弹菜单。
        let buf = render(&mut app, W, H);
        let title = match vendor {
            Vendor::Claude => "购物车结算按钮点了没反应",
            _ => "api",
        };
        // 预览标题行也写着这条对话的标题，只在列表那栏里找。
        let text = dump(&buf);
        let y = text
            .lines()
            .position(|l| {
                l.find(title).is_some_and(|b| {
                    let x = huitai::ui::text::width(&l[..b]) as u16;
                    x < list.right()
                })
            })
            .unwrap_or_else(|| panic!("列表里没有「{title}」：\n{text}")) as u16;
        app.mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Right),
                column: list.x + 8,
                row: y,
                modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
            },
            std::time::Instant::now(),
        );
        let buf = render(&mut app, W, H);
        let area = app.areas.menu;
        assert!(area.height > 0, "菜单没弹出来：\n{}", dump(&buf));
        let (x, y) = (area.x..area.right())
            .flat_map(|x| (area.y..area.bottom()).map(move |y| (x, y)))
            .find(|&p| buf[p].symbol() == "⏎")
            .unwrap_or_else(|| panic!("菜单里没有 ⏎：\n{}", dump(&buf)));
        assert_eq!(buf[(x, y)].fg, Theme::DARK.accent(vendor));
    }
}

fn app_with_balance(vendor: Vendor) -> App {
    let mut app = demo_app(vendor);
    let home = Path::new(HOME);
    app.set_accounts(vec![
        Account::new(Vendor::Claude, "默认", home.join(".claude"), home),
        Account::new(Vendor::Codex, "默认", home.join(".codex"), home),
    ]);
    app.balance = Some(BalanceReport {
        rows: vec![BalanceRow {
            provider: Provider::MoonshotCn,
            origins: vec![KeyOrigin {
                account: None,
                place: "环境变量 MOONSHOT_API_KEY".to_owned(),
            }],
            result: Ok(Balance {
                value: BalanceValue::Money {
                    amounts: vec![Money {
                        currency: "CNY".to_owned(),
                        amount: 8.0,
                    }],
                    available: true,
                },
                at: now() - Duration::from_secs(60),
            }),
        }],
        ..BalanceReport::default()
    });
    app
}

/// 账号组用那家自己的颜色；不属于哪家的「环境变量」跟着当前厂商。刻度条没填满的部分是刻度线色。
#[test]
fn balance_groups_are_rules_and_empty_gauge_uses_the_rule_colour() {
    let t = Theme::DARK;
    for current in [Vendor::Claude, Vendor::Codex] {
        let mut app = app_with_balance(current);
        app.key(key(KeyCode::Char('$')));
        let buf = render(&mut app, W, H);
        assert_rule(&buf, "── ✻ Claude · 默认", t.rule(t.accent(Vendor::Claude)));
        assert_rule(&buf, "── ◎ Codex · 默认", t.rule(t.accent(Vendor::Codex)));
        assert_rule(&buf, "── 环境变量", t.rule(t.accent(current)));
        // Claude 5 小时用了 23%：10 格里 2 格实心、8 格空心。
        let (x, y) = at(&buf, "▮▮╍╍╍╍╍╍╍╍ 23%");
        assert_eq!(buf[(x, y)].fg, t.accent(Vendor::Claude));
        assert_eq!(buf[(x + 2, y)].fg, t.rule(t.accent(Vendor::Claude)));
    }
}

/// 顶栏的 provider 刻度条（pi / Hermes）和额度面板同一种画法。
#[test]
fn top_bar_provider_gauge_is_ten_cells_of_rule_style() {
    let row = BalanceRow {
        provider: Provider::OpenRouter,
        origins: vec![KeyOrigin {
            account: None,
            place: "环境变量 OPENROUTER_API_KEY".to_owned(),
        }],
        result: Err(String::new()),
    };
    let b = Balance {
        value: BalanceValue::Credit {
            used: 3.0,
            limit: Some(10.0),
            remaining: Some(7.0),
            currency: "USD".to_owned(),
        },
        at: now(),
    };
    let cut = huitai::ui::view::QuotaCut {
        label: true,
        second: false,
        source: false,
        reset: false,
        bar: true,
    };
    let t = Theme::DARK;
    let spans = huitai::ui::balance::top_spans(&row, &b, now(), Vendor::Pi, &t, cut);
    let part = |c: char| {
        spans
            .iter()
            .find(|s| s.content.starts_with(c))
            .unwrap_or_else(|| panic!("没有 {c}：{spans:?}"))
    };
    assert_eq!(part('▮').content, "▮▮▮");
    assert_eq!(part('╍').content, "╍╍╍╍╍╍╍");
    assert_eq!(part('╍').style.fg, Some(t.rule(t.accent(Vendor::Pi))));
}

#[test]
fn upgrade_failures_are_grouped_by_rules() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    app.set_cli_report(CliReport {
        newer: [(Vendor::Kimi, "2.7.2".to_owned())].into_iter().collect(),
        ready: vec![Vendor::Kimi],
    });
    app.key(key(KeyCode::Char('U')));
    app.cli_upgrade_done(vec![CliResult {
        vendor: Vendor::Kimi,
        ok: false,
        text: "没升上：示例原文".to_owned(),
    }]);
    app.key(key(KeyCode::Char('U')));
    let buf = render(&mut app, W, H);
    assert_rule(&buf, "── Kimi Code", t.rule(t.accent(Vendor::Kimi)));
}

#[test]
fn reader_names_you_in_the_title_colour() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    let entry = app.selected_entry().expect("默认选中一条").clone();
    // 选中的是在跑的会话台托管对话也能看全文。
    app.key(key(KeyCode::Char('v')));
    let asked = app.take_transcript_request().expect("v 要读全文");
    assert_eq!(asked.session.id, entry.session.id);
    let message = |role, text: &str| {
        Part::Message(PreviewMessage {
            role,
            text: text.to_owned(),
            at: None,
        })
    };
    app.set_transcript(
        &asked.session.id,
        asked.session.last_active,
        Ok(Transcript {
            parts: vec![
                message(Role::User, "示例问题"),
                message(Role::Assistant, "示例回答"),
            ],
            truncated: false,
        }),
    );
    let buf = render(&mut app, W, H);
    let (x, y) = at(&buf, "示例问题");
    assert_eq!(buf[(x, y - 1)].symbol(), "你");
    assert_eq!(buf[(x, y - 1)].fg, t.title);
    let (x, y) = at(&buf, "示例回答");
    assert_eq!(buf[(x, y - 1)].fg, t.accent(Vendor::Claude));
}
