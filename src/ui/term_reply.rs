//! 兜底：启动时等终端回答背景色（OSC 11）超时了，回答可能晚到。crossterm 会把晚到的
//! `ESC ] 11 ; rgb:RRRR/GGGG/BBBB ESC \` 拆成一串按键（`ESC ]` → ⌥]，`ESC \` → ⌥\，BEL → ⌃G），
//! 在列表页 `/` 会打开搜索、`a`/`d`/`b` 这些会被当成快捷键执行。这里在事件交给 `App::key` 之前，
//! 按严格的样子认出这串按键吞掉；对不上就原样按顺序放回。纯逻辑，时间由调用方传入。
//!
//! 只在超时后的 10 秒内认，认出一次就停。晚到的背景色只丢弃，不中途换主题（见 DECISIONS.md）。

use std::time::{Duration, Instant};

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use crate::ui::theme::Pending;

/// 超时后认晚到回答的时长。
const ACTIVE: Duration = Duration::from_secs(10);
/// 扣着的按键这么久没有后续就放回。
const HOLD: Duration = Duration::from_secs(1);
/// `ESC ]` 之后、颜色值之前的固定部分。
const LITERAL: &[u8] = b"11;rgb:";

/// 认到哪一步了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// 等 ⌥]（或分开到的 Esc、`]`）。
    Open,
    /// 收到单独的 Esc，等 `]`。
    Bracket,
    /// `11;rgb:` 认到第几个字。
    Literal(usize),
    /// 颜色值：十六进制和 `/`，直到结尾。
    Body,
    /// 颜色值后收到单独的 Esc，等 `\`。
    St,
}

enum Step {
    Next(Stage),
    Done,
    Miss,
}

pub struct ReplyFilter {
    /// 启用到这个时刻；`None` 是没启用或已经认出过一次。
    until: Option<Instant>,
    /// 只到了半截：回答从中间开始，开头的部分会话台已经读走了。
    partial: bool,
    stage: Stage,
    held: Vec<Event>,
    /// 最后一次扣下按键的时刻。
    last: Instant,
}

impl ReplyFilter {
    /// `Pending::None` 是空过滤，什么都不拦。
    pub fn new(p: Pending, now: Instant) -> Self {
        let (until, partial) = match p {
            Pending::None => (None, false),
            Pending::Fresh => (Some(now + ACTIVE), false),
            Pending::Partial => (Some(now + ACTIVE), true),
        };
        ReplyFilter {
            until,
            partial,
            stage: Self::start(partial),
            held: Vec::new(),
            last: now,
        }
    }

    fn start(partial: bool) -> Stage {
        if partial { Stage::Body } else { Stage::Open }
    }

    /// 收到一个事件，返回现在要交给 App 的事件（可能 0 个，也可能连同放回的好几个）。
    pub fn feed(&mut self, ev: Event, now: Instant) -> Vec<Event> {
        let mut out = self.flush(now);
        let Some(until) = self.until else {
            out.push(ev);
            return out;
        };
        if now >= until {
            out.append(&mut self.held);
            self.until = None;
            out.push(ev);
            return out;
        }
        // 只看按键；鼠标、窗口大小、焦点这些照常交出去，不打断正在认的回答。
        let Event::Key(key) = ev else {
            out.push(ev);
            return out;
        };
        match self.step(key) {
            Step::Next(stage) => self.hold(ev, stage, now),
            Step::Done => {
                self.held.clear();
                self.until = None;
            }
            Step::Miss => {
                // 对不上：扣着的按原顺序放回，这一个从头再认一遍（它自己可能就是回答的开头）。
                out.append(&mut self.held);
                self.stage = Self::start(self.partial);
                match self.step(key) {
                    Step::Next(stage) => self.hold(ev, stage, now),
                    _ => out.push(ev),
                }
            }
        }
        out
    }

    /// 扣着超过 1 秒没有后续的按键原样放回；启用时间到了就停用。
    pub fn flush(&mut self, now: Instant) -> Vec<Event> {
        let mut out = Vec::new();
        let expired = self.until.is_some_and(|u| now >= u);
        if !self.held.is_empty() && (expired || now.duration_since(self.last) >= HOLD) {
            out.append(&mut self.held);
            self.stage = Self::start(self.partial);
        }
        if expired {
            self.until = None;
        }
        out
    }

    fn hold(&mut self, ev: Event, stage: Stage, now: Instant) {
        self.held.push(ev);
        self.stage = stage;
        self.last = now;
    }

    fn step(&self, key: KeyEvent) -> Step {
        let KeyCode::Char(c) = key.code else {
            return match (key.code, self.stage) {
                (KeyCode::Esc, Stage::Open) if key.modifiers.is_empty() => {
                    Step::Next(Stage::Bracket)
                }
                (KeyCode::Esc, Stage::Body) if key.modifiers.is_empty() => Step::Next(Stage::St),
                _ => Step::Miss,
            };
        };
        let m = key.modifiers;
        let alt = m == KeyModifiers::ALT;
        let plain = (m - KeyModifiers::SHIFT).is_empty();
        let bel = c == 'g' && m == KeyModifiers::CONTROL;
        match self.stage {
            Stage::Open if alt && c == ']' => Step::Next(Stage::Literal(0)),
            Stage::Bracket if plain && c == ']' => Step::Next(Stage::Literal(0)),
            Stage::Literal(i) if plain && c as u32 == u32::from(LITERAL[i]) => {
                if i + 1 == LITERAL.len() {
                    Step::Next(Stage::Body)
                } else {
                    Step::Next(Stage::Literal(i + 1))
                }
            }
            Stage::Body if (alt && c == '\\') || bel => Step::Done,
            Stage::Body if plain && (c.is_ascii_hexdigit() || c == '/') => Step::Next(Stage::Body),
            // 半截：开头被会话台读走了多少不一定，`]11;rgb:` 里的字也可能出现；ESC 也可能已被读走，只剩 `\`。
            Stage::Body if self.partial && plain && c == '\\' => Step::Done,
            Stage::Body if self.partial && plain && "]1;rgb:".contains(c) => {
                Step::Next(Stage::Body)
            }
            Stage::St if plain && c == '\\' => Step::Done,
            _ => Step::Miss,
        }
    }
}

/// 括号粘贴的开头和结尾（会话台起来第一件事就开括号粘贴，见 `runtime::PasteMode`）。
pub const PASTE_START: &str = "\x1b[200~";
pub const PASTE_END: &str = "\x1b[201~";

/// 启动时等终端回答期间用户已经敲的键（[`crate::ui::theme::typed_bytes`]）照 crossterm 的拆法变成事件：
/// 括号粘贴的一段是一次粘贴（没收到结尾的，到末尾都算），不拆成按键（审计第 8 条）；
/// 其余字母数字和中文原样，⇧ 跟大写字母，⏎ ⇥ ⌫，⌃字母，ESC 加一个字是 ⌥ 那个字，方向键；认不出的控制序列丢掉。
pub fn typed_keys(bytes: &[u8]) -> Vec<Event> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    let mut rest: &str = &text;
    while let Some(start) = rest.find(PASTE_START) {
        out.extend(keys_of(&rest[..start]));
        let body = &rest[start + PASTE_START.len()..];
        let (pasted, after) = body.split_once(PASTE_END).unwrap_or((body, ""));
        out.push(Event::Paste(pasted.to_owned()));
        rest = after;
    }
    out.extend(keys_of(rest));
    out
}

/// 不含括号粘贴的一段字节照 crossterm 的拆法变成按键（见 [`typed_keys`]）。
fn keys_of(text: &str) -> Vec<Event> {
    let mut chars = text.chars().peekable();
    let mut out = Vec::new();
    let key = |code, m| Event::Key(KeyEvent::new(code, m));
    while let Some(c) = chars.next() {
        let ev = match c {
            '\x1b' => match chars.peek().copied() {
                Some('[' | 'O') => {
                    chars.next();
                    // CSI / SS3：读到结尾字（0x40–0x7E）为止，只认方向键。
                    let mut last = None;
                    for x in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&x) {
                            last = Some(x);
                            break;
                        }
                    }
                    let code = match last {
                        Some('A') => KeyCode::Up,
                        Some('B') => KeyCode::Down,
                        Some('C') => KeyCode::Right,
                        Some('D') => KeyCode::Left,
                        _ => continue,
                    };
                    key(code, KeyModifiers::NONE)
                }
                Some(n) if !n.is_control() => {
                    chars.next();
                    key(KeyCode::Char(n), KeyModifiers::ALT)
                }
                _ => key(KeyCode::Esc, KeyModifiers::NONE),
            },
            '\r' | '\n' => key(KeyCode::Enter, KeyModifiers::NONE),
            '\t' => key(KeyCode::Tab, KeyModifiers::NONE),
            '\x7f' | '\x08' => key(KeyCode::Backspace, KeyModifiers::NONE),
            '\x01'..='\x1a' => {
                let letter = char::from(b'a' + (c as u8 - 1));
                key(KeyCode::Char(letter), KeyModifiers::CONTROL)
            }
            c if c.is_control() => continue,
            c if c.is_uppercase() => key(KeyCode::Char(c), KeyModifiers::SHIFT),
            c => key(KeyCode::Char(c), KeyModifiers::NONE),
        };
        out.push(ev);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: char, m: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(KeyCode::Char(c), m))
    }

    fn esc() -> Event {
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
    }

    /// 照 crossterm 的拆法：ESC 加一个字符是 ⌥ 那个字符，BEL 是 ⌃G；`split` 为真时 ESC 单独到（变成 Esc 键）。
    fn keys(bytes: &[u8], split: bool) -> Vec<Event> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                0x1b if split => out.push(esc()),
                0x1b => {
                    out.push(key(bytes[i + 1] as char, KeyModifiers::ALT));
                    i += 1;
                }
                0x07 => out.push(key('g', KeyModifiers::CONTROL)),
                c if c.is_ascii_uppercase() => out.push(key(c as char, KeyModifiers::SHIFT)),
                c => out.push(key(c as char, KeyModifiers::NONE)),
            }
            i += 1;
        }
        out
    }

    /// 一个个喂进去（每个隔 1ms），最后过很久再 flush 一次，收集交出去的事件。
    fn run(f: &mut ReplyFilter, t0: Instant, events: Vec<Event>) -> Vec<Event> {
        let mut out = Vec::new();
        let mut t = t0;
        for ev in events {
            t += Duration::from_millis(1);
            out.extend(f.feed(ev, t));
        }
        out.extend(f.flush(t + Duration::from_secs(2)));
        out
    }

    const REPLY: &[u8] = b"\x1b]11;rgb:1414/1717/2929\x1b\\";

    #[test]
    fn swallows_full_reply() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        assert!(run(&mut f, t0, keys(REPLY, false)).is_empty());
        // 认出一次就停：之后的键照常交出去。
        let after = key('d', KeyModifiers::NONE);
        assert_eq!(
            f.feed(after.clone(), t0 + Duration::from_secs(1)),
            vec![after]
        );
    }

    #[test]
    fn swallows_uppercase_hex_and_bel_end() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        assert!(run(&mut f, t0, keys(b"\x1b]11;rgb:FFFF/FEFE/FDFD\x07", false)).is_empty());
    }

    #[test]
    fn swallows_reply_with_esc_arriving_alone() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        assert!(run(&mut f, t0, keys(REPLY, true)).is_empty());
    }

    /// 分几次到：中间隔 600ms 也认得出（每次都在 1 秒内有后续）。
    #[test]
    fn swallows_reply_arriving_in_pieces() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        let all = keys(REPLY, false);
        let mut out = Vec::new();
        let mut t = t0;
        for chunk in all.chunks(5) {
            t += Duration::from_millis(600);
            out.extend(f.flush(t));
            for ev in chunk {
                out.extend(f.feed(ev.clone(), t));
            }
        }
        out.extend(f.flush(t + Duration::from_secs(2)));
        assert!(out.is_empty(), "{out:?}");
    }

    /// 只到了半截：开头已被会话台读走，剩下的从颜色值中间开始。
    #[test]
    fn swallows_partial_tail() {
        for tail in [&b"17/2929\x1b\\"[..], b"gb:1414/1717/2929\x07", b"\\"] {
            let t0 = Instant::now();
            let mut f = ReplyFilter::new(Pending::Partial, t0);
            assert!(run(&mut f, t0, keys(tail, false)).is_empty(), "{tail:?}");
        }
    }

    /// 前缀对不上：扣着的按原顺序放回，后面的键照常。
    #[test]
    fn releases_in_order_on_mismatch() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        let typed = vec![
            key(']', KeyModifiers::ALT),
            key('1', KeyModifiers::NONE),
            key('x', KeyModifiers::NONE),
            key('j', KeyModifiers::NONE),
        ];
        assert_eq!(run(&mut f, t0, typed.clone()), typed);
        // 手打的 Esc 加别的键也原样放回。
        let typed = vec![esc(), key('q', KeyModifiers::NONE)];
        assert_eq!(run(&mut f, t0, typed.clone()), typed);
    }

    /// 扣着超过 1 秒没有后续就放回。
    #[test]
    fn releases_held_after_one_second() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        let ev = key(']', KeyModifiers::ALT);
        assert!(f.feed(ev.clone(), t0).is_empty());
        assert!(f.flush(t0 + Duration::from_millis(900)).is_empty());
        assert_eq!(f.flush(t0 + Duration::from_millis(1000)), vec![ev]);
    }

    /// 启用 10 秒后自动停用：回答再来也不拦了。
    #[test]
    fn stops_after_ten_seconds() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        let later = t0 + Duration::from_secs(10);
        let all = keys(REPLY, false);
        let mut out = Vec::new();
        for ev in all.clone() {
            out.extend(f.feed(ev, later));
        }
        assert_eq!(out, all);
    }

    /// 没启用（回答都到齐了）：什么都不拦，手打的 ⌥] 照常交出去。
    #[test]
    fn none_passes_everything() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::None, t0);
        let ev = key(']', KeyModifiers::ALT);
        assert_eq!(f.feed(ev.clone(), t0), vec![ev]);
        let all = keys(REPLY, false);
        assert_eq!(run(&mut f, t0, all.clone()), all);
    }

    /// 鼠标之类的事件不打断正在认的回答，照常交出去。
    #[test]
    fn non_key_events_pass_through() {
        let t0 = Instant::now();
        let mut f = ReplyFilter::new(Pending::Fresh, t0);
        let mut events = keys(REPLY, false);
        events.insert(3, Event::Resize(80, 24));
        assert_eq!(run(&mut f, t0, events), vec![Event::Resize(80, 24)]);
    }
}
