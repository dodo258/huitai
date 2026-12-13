//! 2026-12-13 审计里界面这一侧的几条：在跑的不删（第 2 条）、粘贴不当快捷键（第 8 条）、
//! 汇总页的 u 恢复最近删的那家（第 23 条）。

mod ui_support;

use huitai::core::{SessionId, Vendor};
use huitai::ui::App;
use huitai::ui::app::Effect;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use ui_support::*;

fn press(app: &mut App, c: char) -> Vec<Effect> {
    app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
}

/// Codex 停在 api 组标题上：展开、选中停着的 x-api-2。
fn codex_on_stopped() -> App {
    let mut app = demo_app(Vendor::Codex);
    app.key(key(KeyCode::Right));
    select_id(&mut app, "x-api-2");
    app
}

fn trashed(effects: &[Effect]) -> Option<String> {
    effects.iter().find_map(|e| match e {
        Effect::Trash(e) => Some(e.session.id.to_string()),
        _ => None,
    })
}

/// 第 2 条：托管着在跑（或等你、刚做完，进程都还在）的对话按 d 不删，底栏说先结束。
#[test]
fn running_conversation_is_not_trashed() {
    let mut app = demo_app(Vendor::Claude);
    select_id(&mut app, "c-shop-1");
    let effects = press(&mut app, 'd');
    assert_eq!(trashed(&effects), None, "{effects:?}");
    assert!(
        app.status.as_deref().is_some_and(|s| s.contains("还在跑")),
        "{:?}",
        app.status
    );
    assert_eq!(app.last_trashed, None);
}

/// 第 2 条：别处开着（桌面端、别的终端）的也不删；停着的照常删。
#[test]
fn conversation_open_elsewhere_is_not_trashed() {
    let mut app = codex_on_stopped();
    app.open_elsewhere.insert(SessionId::from("x-api-2"));
    let effects = press(&mut app, 'd');
    assert_eq!(trashed(&effects), None, "{effects:?}");
    assert!(
        app.status.as_deref().is_some_and(|s| s.contains("别处")),
        "{:?}",
        app.status
    );

    app.open_elsewhere.clear();
    let effects = press(&mut app, 'd');
    assert_eq!(trashed(&effects).as_deref(), Some("x-api-2"));
}

/// 第 8 条：列表页收到粘贴什么都不做（不把粘贴的字当快捷键）。
#[test]
fn paste_on_the_list_does_nothing() {
    let mut app = codex_on_stopped();
    let effects = app.paste("demo daRU");
    assert!(effects.is_empty(), "{effects:?}");
    assert!(app.search.is_none());
    assert!(app.prompt.is_none());
    assert_eq!(
        app.selected_entry().map(|e| e.session.id.to_string()),
        Some("x-api-2".to_owned())
    );
}

/// 第 8 条：搜索框开着时，粘贴的字进搜索词（换行去掉）并照常搜。
#[test]
fn paste_goes_into_the_search_box() {
    let mut app = demo_app(Vendor::Codex);
    press(&mut app, '/');
    let effects = app.paste("订单\n接口");
    assert_eq!(
        app.search.as_ref().map(|s| s.query.as_str()),
        Some("订单接口")
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Search { query, .. } if query == "订单接口")),
        "{effects:?}"
    );
}

/// 第 8 条：底栏的改名框也收粘贴，⏎ 后按粘贴的名字改。
#[test]
fn paste_goes_into_the_rename_box() {
    let mut app = codex_on_stopped();
    press(&mut app, 'e');
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert!(app.paste("新名字").is_empty());
    let effects = app.key(key(KeyCode::Enter));
    assert!(
        effects.iter().any(|e| matches!(
            e,
            Effect::Annotate { edit: huitai::index::Edit::Rename(Some(t)), .. } if t == "新名字"
        )),
        "{effects:?}"
    );
}

/// 第 23 条：在 Codex 删了一条，换到 Claude 打开汇总按 u，恢复的是 Codex 那条；列表页的 u 照旧是当前标签那家。
/// 汇总里列的都是托管着的对话，在那里按 d 不删（第 2 条），也不改「最近删的那家」。
#[test]
fn undo_on_the_board_restores_the_last_trashed_vendor() {
    let mut app = codex_on_stopped();
    assert_eq!(trashed(&press(&mut app, 'd')).as_deref(), Some("x-api-2"));
    while app.vendor != Vendor::Claude {
        app.key(key(KeyCode::Tab));
    }
    assert_eq!(press(&mut app, 'u'), vec![Effect::Untrash(Vendor::Claude)]);

    press(&mut app, 's');
    assert!(app.board.is_some());
    // 汇总里选一条 pi 的（别家）按 d：在跑，不删。
    while app
        .selected_entry()
        .is_some_and(|e| e.session.vendor != Vendor::Pi)
    {
        app.key(key(KeyCode::Down));
    }
    assert_eq!(trashed(&press(&mut app, 'd')), None);
    assert_eq!(press(&mut app, 'u'), vec![Effect::Untrash(Vendor::Codex)]);
}
