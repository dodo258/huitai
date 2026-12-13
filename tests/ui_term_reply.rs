//! 终端对背景色查询（OSC 11）的回答晚到时，不能变成列表页的按键。
//!
//! 手机 SSH 连 Mac 跑 `ai`：回答 `ESC ] 11 ; rgb:1414/1717/2929 ESC \` 晚于会话台等它的时间才到，
//! crossterm 把它拆成一串按键（`ESC ]` → ⌥]，`ESC \` → ⌥\，BEL → ⌃G），`/` 打开搜索，后面的 `1717/2929\` 进了搜索框。

mod ui_support;

use huitai::core::Vendor;
use huitai::ui::app::Effect;
use huitai::ui::term_reply::{ReplyFilter, typed_keys};
use huitai::ui::theme::{Pending, paste_open, typed_bytes};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

use ui_support::*;

/// 截图里那台手机终端的回答（背景 #141729）。
const PHONE_REPLY: &[u8] = b"\x1b]11;rgb:1414/1717/2929\x1b\\";

/// 照 crossterm 0.29 的 `parse_event` 把一次读到的字节拆成按键：ESC 加一个字符是 ⌥ 那个字符，
/// 0x01–0x1A 是 ⌃字母，大写字母带 ⇧。
fn crossterm_keys(bytes: &[u8]) -> Vec<Event> {
    let one = |b: u8| match b {
        0x1b => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        0x01..=0x1a => KeyEvent::new(KeyCode::Char((b - 1 + b'a') as char), KeyModifiers::CONTROL),
        c if c.is_ascii_uppercase() => KeyEvent::new(KeyCode::Char(c as char), KeyModifiers::SHIFT),
        c => KeyEvent::new(KeyCode::Char(c as char), KeyModifiers::NONE),
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() {
            let mut k = one(bytes[i + 1]);
            k.modifiers |= KeyModifiers::ALT;
            out.push(Event::Key(k));
            i += 2;
        } else {
            out.push(Event::Key(one(bytes[i])));
            i += 1;
        }
    }
    out
}

fn feed_app(app: &mut huitai::ui::App, events: Vec<Event>) -> Vec<Effect> {
    let mut effects = Vec::new();
    for ev in events {
        if let Event::Key(k) = ev {
            effects.extend(app.key(k));
        }
    }
    effects
}

/// 不过滤时这串回答在列表页做了什么（事故原样）：两次跳到项目 1、g 看 git 状态、b 切换显示后台对话并存进设置、
/// 再跳两次项目，`/` 打开搜索，`1717/2929\` 进了搜索框。
#[test]
fn raw_reply_runs_list_keys_and_fills_search() {
    let mut app = demo_app(Vendor::Claude);
    let background_before = app.config.show_background;
    let effects = feed_app(&mut app, crossterm_keys(PHONE_REPLY));
    assert_eq!(
        app.search.as_ref().map(|s| s.query.as_str()),
        Some("1717/2929\\")
    );
    assert_ne!(app.config.show_background, background_before);
    assert!(
        effects.iter().any(|e| matches!(e, Effect::SaveConfig(_))),
        "{effects:?}"
    );
    assert!(
        effects.iter().any(|e| matches!(e, Effect::GitStatus(_))),
        "{effects:?}"
    );
}

/// 过滤器开着（会话台等回答超时了）：整串回答被吞掉，列表页什么都没做。
#[test]
fn filtered_reply_does_nothing() {
    let mut app = demo_app(Vendor::Claude);
    let before = (
        app.config.show_background,
        app.selected_entry().map(|e| e.session.id.clone()),
    );
    let t0 = Instant::now();
    let mut f = ReplyFilter::new(Pending::Fresh, t0);
    let mut passed = Vec::new();
    for (i, ev) in crossterm_keys(PHONE_REPLY).into_iter().enumerate() {
        passed.extend(f.feed(ev, t0 + Duration::from_millis(300 + i as u64)));
    }
    passed.extend(f.flush(t0 + Duration::from_secs(5)));
    assert!(passed.is_empty(), "{passed:?}");
    let effects = feed_app(&mut app, passed);
    assert!(effects.is_empty());
    assert!(app.search.is_none());
    assert_eq!(
        before,
        (
            app.config.show_background,
            app.selected_entry().map(|e| e.session.id.clone())
        )
    );
}

/// 审计第 9 条：等回答时用户已经敲了 `/`，读到的是「/ + OSC 11 回答 + DA1 回答」：回答去掉，剩下的 `/` 要交回去，
/// 变成按键排在第一批事件前（之后的 `d` 进搜索框，而不是删除）。
#[test]
fn keys_typed_while_waiting_for_the_reply_are_kept() {
    let mut got = b"/".to_vec();
    got.extend_from_slice(PHONE_REPLY);
    got.extend_from_slice(b"\x1b[?62;22c");
    assert_eq!(typed_bytes(&got), b"/");
    // 前后都有、BEL 结尾、DA1 没收全、末尾单独一个 ESC（回答的开头）：只留敲的键。
    assert_eq!(
        typed_bytes(b"a\x1b]11;rgb:ffff/ffff/ffff\x07b\x1b[?1;2cc\x1b[?6"),
        b"abc"
    );
    assert_eq!(typed_bytes(b"x\x1b]11;rgb:14"), b"x");
    assert_eq!(typed_bytes(b"q\x1b"), b"q");

    let mut app = demo_app(Vendor::Claude);
    let mut effects = Vec::new();
    let mut events = typed_keys(&typed_bytes(&got));
    events.extend(typed_keys(b"d"));
    for ev in events {
        if let Event::Key(k) = ev {
            effects.extend(app.key(k));
        }
    }
    assert_eq!(app.search.as_ref().map(|s| s.query.as_str()), Some("d"));
    assert!(!effects.iter().any(|e| matches!(e, Effect::Trash(_))));
}

/// 审计第 8 条：会话台一起来就开括号粘贴，等回答时粘贴进来的一段带着括号：交回去是一次粘贴，
/// 不拆成按键（不然粘贴 `quit` 里的 q 让会话台自己退出）。粘贴还没收完时等它收完。
#[test]
fn paste_while_waiting_for_the_reply_stays_a_paste() {
    let mut got = b"\x1b[200~quit\x1b[201~".to_vec();
    got.extend_from_slice(PHONE_REPLY);
    got.extend_from_slice(b"\x1b[?62;22c");
    let events = typed_keys(&typed_bytes(&got));
    assert_eq!(events, vec![Event::Paste("quit".to_owned())]);
    // 前后敲的键照旧，没收到结尾的到末尾都算粘贴。
    assert_eq!(
        typed_keys(b"/\x1b[200~ab\x1b[201~c\x1b[200~de"),
        vec![
            Event::Key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE)),
            Event::Paste("ab".to_owned()),
            Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)),
            Event::Paste("de".to_owned()),
        ]
    );
    assert!(paste_open(b"x\x1b[200~qu"));
    assert!(!paste_open(b"x\x1b[200~quit\x1b[201~"));
    assert!(!paste_open(b"quit"));

    let mut app = demo_app(Vendor::Claude);
    for ev in events {
        match ev {
            Event::Key(k) => drop(app.key(k)),
            Event::Paste(text) => drop(app.paste(&text)),
            _ => {}
        }
    }
    assert!(!app.quit, "粘贴的字不能当快捷键");
}

/// 带回来的字节照 crossterm 的拆法变成按键。
#[test]
fn typed_bytes_become_keys() {
    let k = |c, m| Event::Key(KeyEvent::new(c, m));
    assert_eq!(
        typed_keys("aZ中\r\x7f\t\x01\x1bx\x1b[A\x1b".as_bytes()),
        vec![
            k(KeyCode::Char('a'), KeyModifiers::NONE),
            k(KeyCode::Char('Z'), KeyModifiers::SHIFT),
            k(KeyCode::Char('中'), KeyModifiers::NONE),
            k(KeyCode::Enter, KeyModifiers::NONE),
            k(KeyCode::Backspace, KeyModifiers::NONE),
            k(KeyCode::Tab, KeyModifiers::NONE),
            k(KeyCode::Char('a'), KeyModifiers::CONTROL),
            k(KeyCode::Char('x'), KeyModifiers::ALT),
            k(KeyCode::Up, KeyModifiers::NONE),
            k(KeyCode::Esc, KeyModifiers::NONE),
        ]
    );
}
