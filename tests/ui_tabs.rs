//! 顶栏标签：当前这家是强调色实块，别的家次要色；没装的那家（数据目录不在、也没有对话）不显示，Tab 跳过它。

mod ui_support;

use huitai::core::Vendor;
use huitai::ui::{App, Theme};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use ui_support::*;

const W: u16 = 120;
const H: u16 = 30;

fn top(app: &mut App) -> String {
    dump(&render(app, W, H))
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn tab(app: &mut App, shift: bool) {
    let k = if shift {
        KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)
    } else {
        key(KeyCode::Tab)
    };
    app.key(k);
}

#[test]
fn missing_vendor_is_hidden_and_skipped() {
    let mut app = demo_app(Vendor::Codex);
    app.set_entries(Vendor::Pi, Vec::new());
    app.set_entries(Vendor::Hermes, Vec::new());
    app.set_entries(Vendor::Kimi, Vec::new());
    app.set_entries(Vendor::Gemini, Vec::new());
    app.set_entries(Vendor::OpenCode, Vec::new());
    app.set_entries(Vendor::Antigravity, Vec::new());
    app.hide_missing(|v| {
        !matches!(
            v,
            Vendor::Pi
                | Vendor::Hermes
                | Vendor::Kimi
                | Vendor::Gemini
                | Vendor::OpenCode
                | Vendor::Antigravity
        )
    });
    assert_eq!(app.shown, vec![Vendor::Claude, Vendor::Codex]);
    let line = top(&mut app);
    assert!(!line.contains("π pi"), "{line}");
    assert!(app.areas.tabs.iter().all(|(v, _)| *v != Vendor::Pi));
    tab(&mut app, false);
    assert_eq!(app.vendor, Vendor::Claude, "Codex 往后是 Claude，跳过 pi");
    tab(&mut app, true);
    assert_eq!(app.vendor, Vendor::Codex);
}

#[test]
fn vendor_with_cached_conversations_stays_even_if_dir_is_gone() {
    let mut app = demo_app(Vendor::Claude);
    app.hide_missing(|v| v != Vendor::Pi);
    assert_eq!(app.shown, Vendor::ALL.to_vec(), "pi 还有对话，照样显示");
}

#[test]
fn nothing_installed_shows_all_three() {
    let mut app = demo_app(Vendor::Claude);
    for v in Vendor::ALL {
        app.set_entries(v, Vec::new());
    }
    app.hide_missing(|_| false);
    assert_eq!(app.shown, Vendor::ALL.to_vec());
}

#[test]
fn hidden_current_vendor_moves_to_first_shown() {
    let mut app = demo_app(Vendor::Pi);
    app.set_entries(Vendor::Pi, Vec::new());
    app.hide_missing(|v| v != Vendor::Pi);
    assert_eq!(app.vendor, Vendor::Claude);
}

#[test]
fn only_the_current_tab_is_a_block() {
    let mut app = demo_app(Vendor::Codex);
    only_first_four(&mut app);
    let buf = render(&mut app, W, H);
    let t = Theme::DARK;
    let line = top(&mut app);
    assert!(
        line.contains("✻ Claude   ◎ Codex   π pi  ☤ Hermes"),
        "{line}"
    );
    for (v, r) in app.areas.tabs.clone() {
        if v == Vendor::Codex {
            let c = &buf[(r.x + 1, r.y)];
            assert_eq!(c.bg, t.accent(v));
            assert_eq!(c.fg, t.on_accent());
        } else {
            let c = &buf[(r.x, r.y)];
            assert_eq!(c.bg, t.bar, "{v} 不垫底色");
            assert_eq!(c.fg, t.muted);
        }
    }
}

#[test]
fn very_narrow_terminal_shrinks_other_tabs_to_marks() {
    let mut app = demo_app(Vendor::Codex);
    // 80 列上八家、又有待处理和别处：别的家只留标记，当前这家写全名，标签还能点。
    app.open_elsewhere
        .insert(huitai::core::SessionId::from("c-api-1"));
    let first = |app: &mut App, w| {
        let text = dump(&render(app, w, H));
        text.lines().next().unwrap_or_default().to_owned()
    };
    let line = first(&mut app, 80);
    assert!(line.contains("✻   ◎ Codex   π  ☤  K"), "{line}");
    let shown: Vec<Vendor> = app.areas.tabs.iter().map(|(v, _)| *v).collect();
    assert_eq!(shown, app.shown);
    // 不到 80 列只写当前这家。
    let line = first(&mut app, 40);
    assert!(line.contains("‹  ◎ Codex  › 2/8"), "{line}");
    // 宽的时候照旧写全名。
    assert!(first(&mut app, 240).contains("✻ Claude   ◎ Codex   π pi  ☤ Hermes"));
}
