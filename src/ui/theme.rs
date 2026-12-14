//! 界面颜色，全部集中在这里。色值照 `docs/specs/2026-12-14-ui-ruled.md`（刻度线样式）。
//! 强调色一次只用一个，随当前标签（厂商）切换。
//!
//! 颜色按角色分，同一个颜色只表示一类东西：
//! - 这家的强调色（色值在 `core::vendor` 的表里）：能按的 / 你在哪——当前厂商标签实块、刻度线、序号、
//!   选中行的细条和底色、底栏按键、预览里 AI 的名字、额度刻度条。刻度线和选中底色由强调色派生（[`Theme::rule`]、[`Theme::selected`]）。
//! - 状态色只给状态：在跑绿、等你黄、待读青、别处柔绿、已停灰。
//! - 红色只给出错，以及上下文、额度快用完。
//! - 其余是灰阶：标题、正文、次要、暗字四级。
//!   四级灰阶在底色、栏底色、预览底色和每家的选中底色上对比度都不低于 4.5:1（WCAG AA），
//!   相邻两级至少差 1.2 倍（测试 `grays_readable_and_ordered`）；强调色同样（测试 `accents_readable`）。
//! - 当字用的状态色（在跑、等你、别处）在这些底色上同样不低于 4.5:1（测试 `state_words_readable`）。
//!   已停是故意压暗的灯，不算。

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use ratatui::style::Color;

use crate::core::{SessionState, Vendor};
use crate::ui::term_reply::{PASTE_END, PASTE_START};

/// 一套颜色。字段名是角色，不是色值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// 列表区底色。
    pub base: Color,
    /// 顶栏、底栏、浮层底色。
    pub bar: Color,
    /// 预览区底色。
    pub preview: Color,
    /// 正文。
    pub text: Color,
    /// 标题。
    pub title: Color,
    /// 次要文字（组名、元信息）。
    pub muted: Color,
    /// 暗文字（时间、路径提示、计数）。
    pub faint: Color,
    /// 浅色那套：厂商强调色取 [`crate::core::VendorInfo`] 里浅色的值。
    light: bool,
    running: Color,
    waiting: Color,
    done: Color,
    stopped: Color,
    elsewhere: Color,
    alert: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Theme {
    pub const DARK: Theme = Theme {
        base: rgb(0x131316),
        bar: rgb(0x1b1b1f),
        preview: rgb(0x18181c),
        text: rgb(0xe4e1da),
        title: rgb(0xfaf8f3),
        muted: rgb(0xb9b5ad),
        faint: rgb(0x94908a),
        light: false,
        running: rgb(0x7ddc9a),
        waiting: rgb(0xffcc4d),
        done: rgb(0x62d2e3),
        stopped: rgb(0x6c6963),
        elsewhere: rgb(0x8fc79e),
        alert: rgb(0xff6b5e),
    };

    /// 浅色终端：中性浅灰底（不用奶油色）。在跑、等你、别处三个字色比方案的值再压暗 3%–4%：
    /// 选中底色带了强调色，方案原值在上面只有 4.3:1 左右，过不了 `state_words_readable`。
    pub const LIGHT: Theme = Theme {
        base: rgb(0xf7f6f3),
        bar: rgb(0xecebe7),
        preview: rgb(0xfbfbf9),
        text: rgb(0x2b2a27),
        title: rgb(0x121212),
        muted: rgb(0x4a4843),
        faint: rgb(0x5f5c56),
        light: true,
        running: rgb(0x166e3a),
        waiting: rgb(0x865700),
        done: rgb(0x0f7a88),
        stopped: rgb(0xa9a59d),
        elsewhere: rgb(0x3d6b4a),
        alert: rgb(0xc23a2f),
    };

    /// 这家的强调色，深浅两套都在 `core::vendor` 的表里。
    pub fn accent(&self, vendor: Vendor) -> Color {
        let info = vendor.info();
        rgb(if self.light {
            info.accent_light
        } else {
            info.accent_dark
        })
    }

    pub fn state(&self, state: SessionState) -> Color {
        match state {
            SessionState::Running => self.running,
            SessionState::Waiting => self.waiting,
            SessionState::Done => self.done,
            SessionState::Stopped => self.stopped,
        }
    }

    /// 慢闪暗半拍时状态符号的颜色：同一个色往顶栏底色退六成，色相不变、只是暗下去。
    pub fn blink_dim(&self, color: Color) -> Color {
        mix(color, self.bar, 0.6)
    }

    /// 刻度线（展开的组标题、浮层分组标题那根横线）：列表底色往这家强调色走过一半多。
    pub fn rule(&self, accent: Color) -> Color {
        mix(self.base, accent, 0.55)
    }

    /// 选中行的底色：列表底色带一点这家的强调色，切厂商时跟着换。
    pub fn selected(&self, accent: Color) -> Color {
        mix(self.base, accent, 0.16)
    }

    /// 被中断组的刻度线：用等你的黄。
    pub fn rule_interrupted(&self) -> Color {
        mix(self.base, self.waiting, 0.45)
    }

    /// 当前厂商标签实块（强调色底）上的字：深色是 `#141414`；浅色那套的强调色压得深，字用浅的才读得清。
    pub fn on_accent(&self) -> Color {
        if self.light {
            rgb(0xfaf8f3)
        } else {
            rgb(0x141414)
        }
    }

    /// 别处在用（桌面端、别的终端里活着的对话）：比「在跑」柔一档的绿，看得出活着，又和会话台自己托管的分开。
    pub fn elsewhere(&self) -> Color {
        self.elsewhere
    }

    /// 顶栏「更新」按钮的底色：能升级时垫一层「刚做完」的青，升级中淡一些，有没升上的垫红。字用标题色。
    pub fn update_button(&self, kind: UpdateButton) -> Color {
        match kind {
            UpdateButton::Ready => mix(self.bar, self.done, 0.45),
            UpdateButton::Running => mix(self.bar, self.done, 0.25),
            UpdateButton::Failed => mix(self.bar, self.alert, 0.40),
        }
    }

    /// 快用完了（额度 95% 起）：比 Claude 的橙红更正的红，只留给真要当心的地方。
    pub fn alert(&self) -> Color {
        self.alert
    }

    /// 跟随终端深浅色：`HUITAI_THEME=light|dark` 优先，其次问终端背景色（OSC 11），
    /// 再看 `COLORFGBG`，都没有就用深色。必须在进原始模式、开备用屏之前调用。
    /// 第二个值说明终端的回答是不是可能还在路上（等超时了），调用方据此开 [`crate::ui::term_reply::ReplyFilter`]。
    /// 第三项是等回答期间读到的、不是终端回答的字节（用户已经敲的键），交给运行层当按键补上。
    pub fn detect() -> (Theme, Pending, Vec<u8>) {
        let env = |k: &str| std::env::var(k).ok();
        let forced = match env("HUITAI_THEME").as_deref() {
            Some("light") => Some(true),
            Some("dark") => Some(false),
            _ => None,
        };
        let (background, pending, typed) = match forced {
            Some(_) => (None, Pending::None, Vec::new()),
            None => query_background(),
        };
        let light = forced
            .or_else(|| background.map(is_light))
            .or_else(|| env("COLORFGBG").and_then(|v| colorfgbg_is_light(&v)))
            .unwrap_or(false);
        let theme = if light { Theme::LIGHT } else { Theme::DARK };
        (theme, pending, typed)
    }
}

/// 背景色亮度过半算浅色。
/// 「更新」按钮的三种样子（底色不同）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateButton {
    Ready,
    Running,
    Failed,
}

pub fn is_light((r, g, b): (u8, u8, u8)) -> bool {
    let lum = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
    lum > 128.0
}

/// `COLORFGBG=15;0` 这种：最后一段是背景色号，7 和 9–15 是浅色。
pub fn colorfgbg_is_light(value: &str) -> Option<bool> {
    let bg: u8 = value.rsplit(';').next()?.trim().parse().ok()?;
    Some(bg == 7 || bg >= 9)
}

/// 解析终端对 OSC 11 的回答：`ESC ] 11 ; rgb:RRRR/GGGG/BBBB` 加 BEL 或 ST（每段 1–4 位十六进制）。
pub fn parse_osc11(reply: &[u8]) -> Option<(u8, u8, u8)> {
    let text = std::str::from_utf8(reply).ok()?;
    let rest = &text[text.find("rgb:")? + 4..];
    let end = rest
        .find(|c: char| !(c.is_ascii_hexdigit() || c == '/'))
        .unwrap_or(rest.len());
    let mut parts = rest[..end].split('/').map(|p| {
        let v = u32::from_str_radix(p, 16).ok()?;
        let max = (1u32 << (4 * p.len().clamp(1, 4))) - 1;
        u8::try_from(v * 255 / max).ok()
    });
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// 等终端回答超时的时候，回答还可能在路上（手机 SSH 往返慢）：晚到的回答会被当成按键读进来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// 回答都到齐了，或者没发查询。
    None,
    /// 一个字节都没收到：整段回答可能晚到。
    Fresh,
    /// 收到了 OSC 11 回答的开头：剩下的半截可能晚到。
    Partial,
}

/// 最多等终端回答这么久。本地终端几毫秒就回，手机 SSH 一般一次往返内回。
const REPLY_WAIT: Duration = Duration::from_secs(1);

/// 问终端背景色。不是终端或终端不回答，颜色就是 `None`。第三项见 [`typed_bytes`]。
fn query_background() -> (Option<(u8, u8, u8)>, Pending, Vec<u8>) {
    use ratatui::crossterm::terminal;
    let stdin = io::stdin();
    // SAFETY: isatty 只读取 fd 状态。
    if unsafe { libc::isatty(stdin.as_raw_fd()) } != 1 {
        return (None, Pending::None, Vec::new());
    }
    if terminal::enable_raw_mode().is_err() {
        return (None, Pending::None, Vec::new());
    }
    let (reply, pending, typed) = ask_colors(stdin.as_raw_fd(), REPLY_WAIT);
    let _ = terminal::disable_raw_mode();
    (reply.as_deref().and_then(parse_osc11), pending, typed)
}

/// 发 OSC 11 查询，紧跟一个 DA1（`ESC [ c`）当哨兵：终端按顺序作答，几乎都会回 DA1，
/// 读到 DA1 的回答就说明前面该来的都来了（terminal-colorsaurus、neovim 同样做法）。
/// 返回 OSC 11 的回答（终端不支持就没有）、超时时回答是不是还可能在路上，和这期间用户敲的键（[`typed_bytes`]）：
/// 这些字节已经从终端读走了，不交出去就丢了（审计第 9 条：等回答时敲的 `/` 没了，后面的 `d` 成了删除）。
fn ask_colors(fd: i32, wait: Duration) -> (Option<Vec<u8>>, Pending, Vec<u8>) {
    let mut out = io::stdout();
    if out
        .write_all(b"\x1b]11;?\x1b\\\x1b[c")
        .and_then(|()| out.flush())
        .is_err()
    {
        return (None, Pending::None, Vec::new());
    }
    let deadline = Instant::now() + wait;
    let mut got = Vec::new();
    let mut buf = [0u8; 256];
    loop {
        let (osc, da1) = split_replies(&got);
        // 读到了一段粘贴的开头：等它收完再走，不然剩下的半截会被当成按键（审计第 8 条）。
        if da1 && !paste_open(&got) {
            return (osc.map(<[u8]>::to_vec), Pending::None, typed_bytes(&got));
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = i32::try_from(left.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: pfd 是有效的单个 pollfd。
        if unsafe { libc::poll(&mut pfd, 1, ms) } <= 0 {
            break;
        }
        match io::stdin().lock().read(&mut buf) {
            Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
            _ => break,
        }
    }
    // 超时：OSC 11 的回答收全了就用（DA1 晚到由 crossterm 当内部事件丢掉，不会变成按键）；
    // 收了开头没收全，或者什么都没收到，剩下的可能晚到。
    let typed = typed_bytes(&got);
    match split_replies(&got) {
        (Some(osc), _) => (Some(osc.to_vec()), Pending::None, typed),
        _ if got.windows(2).any(|w| w == b"\x1b]") => (None, Pending::Partial, typed),
        _ if got.last() == Some(&0x1b) => (None, Pending::Partial, typed),
        _ => (None, Pending::Fresh, typed),
    }
}

/// 读到的字节里最后一段括号粘贴还没收到结尾。
pub fn paste_open(buf: &[u8]) -> bool {
    let last = |needle: &str| {
        buf.windows(needle.len())
            .rposition(|w| w == needle.as_bytes())
    };
    last(PASTE_START).is_some_and(|s| last(PASTE_END).is_none_or(|e| e < s))
}

/// 等回答时读到的字节去掉终端的回答（OSC 回答到 BEL 或 ST 止、DA1 回答 `ESC [ ?` … `c`，没收全的半截到末尾都算，
/// 末尾单独一个 ESC 也当回答的开头），剩下的按原顺序就是用户这期间敲的键。
pub fn typed_bytes(buf: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < buf.len() {
        let rest = &buf[i..];
        if rest.starts_with(b"\x1b]") {
            let end = (2..rest.len()).find_map(|j| match rest[j] {
                0x07 => Some(j + 1),
                b'\\' if rest[j - 1] == 0x1b => Some(j + 1),
                _ => None,
            });
            i += end.unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with(b"\x1b[?") {
            let body = rest[3..]
                .iter()
                .position(|b| !(b.is_ascii_digit() || *b == b';'));
            match body {
                None => break,
                Some(p) if rest[3 + p] == b'c' => {
                    i += 3 + p + 1;
                    continue;
                }
                Some(_) => {}
            }
        }
        if rest == [0x1b] {
            break;
        }
        out.push(buf[i]);
        i += 1;
    }
    out
}

/// 从读到的字节里找 OSC 11 的完整回答（`ESC ] 11 ;` 起，到 BEL 或 ST 止，含首尾）和 DA1 的回答（`ESC [ ?` … `c`）。
pub fn split_replies(buf: &[u8]) -> (Option<&[u8]>, bool) {
    let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).position(|w| w == needle);
    let osc = find(buf, b"\x1b]11;").and_then(|start| {
        let body = &buf[start..];
        let end = body.iter().enumerate().find_map(|(i, &b)| match b {
            0x07 => Some(i + 1),
            b'\\' if i > 0 && body[i - 1] == 0x1b => Some(i + 1),
            _ => None,
        })?;
        Some(&body[..end])
    });
    let da1 = find(buf, b"\x1b[?").is_some_and(|start| {
        buf[start + 3..]
            .iter()
            .find(|b| !(b.is_ascii_digit() || **b == b';'))
            == Some(&b'c')
    });
    (osc, da1)
}

/// `a` 往 `b` 走 `k`（0–1）。主题色都是 RGB；别的颜色没法混，原样用 `a`。
pub fn mix(a: Color, b: Color, k: f32) -> Color {
    let (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) = (a, b) else {
        return a;
    };
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
    Color::Rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_osc11_replies() {
        assert_eq!(
            parse_osc11(b"\x1b]11;rgb:1717/1818/1c1c\x07"),
            Some((0x17, 0x18, 0x1c))
        );
        assert_eq!(
            parse_osc11(b"\x1b]11;rgb:ff/fe/fd\x1b\\"),
            Some((0xff, 0xfe, 0xfd))
        );
        assert_eq!(parse_osc11(b"garbage"), None);
    }

    #[test]
    fn splits_osc11_and_da1_replies() {
        let full = b"\x1b]11;rgb:1414/1717/2929\x1b\\\x1b[?62;22c";
        let (osc, da1) = split_replies(full);
        assert_eq!(osc, Some(&b"\x1b]11;rgb:1414/1717/2929\x1b\\"[..]));
        assert!(da1);
        assert_eq!(parse_osc11(osc.unwrap()), Some((0x14, 0x17, 0x29)));
        // BEL 结尾。
        let (osc, da1) = split_replies(b"\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[?1;2c");
        assert_eq!(osc, Some(&b"\x1b]11;rgb:ffff/ffff/ffff\x07"[..]));
        assert!(da1);
        // 终端不支持 OSC 11：只有 DA1。
        assert_eq!(split_replies(b"\x1b[?6c"), (None, true));
        // 到了半截：OSC 没收尾、DA1 没到或没到全。
        assert_eq!(split_replies(b"\x1b]11;rgb:1414/17"), (None, false));
        assert_eq!(
            split_replies(b"\x1b]11;rgb:1414/1717/2929\x1b\\\x1b[?62;2"),
            (Some(&b"\x1b]11;rgb:1414/1717/2929\x1b\\"[..]), false)
        );
        assert_eq!(split_replies(b""), (None, false));
    }

    #[test]
    fn decides_light_or_dark() {
        assert!(!is_light((0x17, 0x18, 0x1c)));
        assert!(is_light((0xf4, 0xf4, 0xf2)));
        assert_eq!(colorfgbg_is_light("15;0"), Some(false));
        assert_eq!(colorfgbg_is_light("0;default;15"), Some(true));
        assert_eq!(colorfgbg_is_light("x"), None);
    }

    /// WCAG 2 的对比度：(亮 + 0.05) / (暗 + 0.05)。
    fn contrast(a: Color, b: Color) -> f64 {
        let lum = |c: Color| {
            let Color::Rgb(r, g, b) = c else {
                panic!("主题色都是 RGB：{c:?}")
            };
            let ch = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// 账号名、动态行、时间这些暗字在列表会出现的每种底色上都要读得清（不低于 4.5:1），
    /// 四级灰阶从标题到暗字依次变暗、相邻两级至少差 1.2 倍，主次层级还在。
    #[test]
    fn grays_readable_and_ordered() {
        for t in [Theme::DARK, Theme::LIGHT] {
            let mut grounds = vec![t.base, t.bar, t.preview];
            grounds.extend(Vendor::ALL.map(|v| t.selected(t.accent(v))));
            let levels = [t.title, t.text, t.muted, t.faint];
            for bg in &grounds {
                for fg in levels {
                    let c = contrast(fg, *bg);
                    assert!(c >= 4.5, "{fg:?} 在 {bg:?} 上只有 {c:.2}:1");
                }
                for pair in levels.windows(2) {
                    let (hi, lo) = (contrast(pair[0], *bg), contrast(pair[1], *bg));
                    assert!(
                        hi >= lo * 1.2,
                        "{:?}（{hi:.2}）和 {:?}（{lo:.2}）在 {bg:?} 上分不开",
                        pair[0],
                        pair[1]
                    );
                }
            }
        }
    }

    /// 在跑、等你、别处这三个状态色会当字用（顶栏计数、列表的「等回复」、动态行），在顶栏和列表会出现的底色上都要读得清。
    #[test]
    fn state_words_readable() {
        for t in [Theme::DARK, Theme::LIGHT] {
            let words = [
                t.state(SessionState::Running),
                t.state(SessionState::Waiting),
                t.elsewhere(),
            ];
            let mut grounds = vec![t.bar, t.base, t.preview];
            grounds.extend(Vendor::ALL.map(|v| t.selected(t.accent(v))));
            for bg in grounds {
                for fg in words {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{fg:?} 在 {bg:?} 上只有 {c:.2}:1");
                }
            }
        }
    }

    /// 强调色会当字用（序号、底栏按键、AI 的名字），在列表底色和这家的选中底色上都要读得清；
    /// 当前厂商标签实块上的字在强调色上也一样。
    #[test]
    fn accents_readable() {
        for t in [Theme::DARK, Theme::LIGHT] {
            for v in Vendor::ALL {
                let a = t.accent(v);
                for bg in [t.base, t.selected(a)] {
                    let c = contrast(a, bg);
                    assert!(c >= 4.5, "{v:?} 的 {a:?} 在 {bg:?} 上只有 {c:.2}:1");
                }
                let c = contrast(t.on_accent(), a);
                assert!(c >= 4.5, "{v:?} 标签实块上的字只有 {c:.2}:1");
            }
        }
    }

    #[test]
    fn derived_colors_follow_the_spec() {
        let t = Theme::DARK;
        let claude = t.accent(Vendor::Claude);
        assert_eq!(t.rule(claude), mix(t.base, claude, 0.55));
        assert_eq!(t.selected(claude), mix(t.base, claude, 0.16));
        assert_eq!(
            t.rule_interrupted(),
            mix(t.base, t.state(SessionState::Waiting), 0.45)
        );
        assert_eq!(t.on_accent(), Color::Rgb(0x14, 0x14, 0x14));
        // 切厂商，派生色跟着换。
        let codex = t.accent(Vendor::Codex);
        assert_ne!(t.rule(claude), t.rule(codex));
        assert_ne!(t.selected(claude), t.selected(codex));
    }

    #[test]
    fn accents_differ_per_vendor() {
        let t = Theme::DARK;
        assert_ne!(t.accent(Vendor::Claude), t.accent(Vendor::Codex));
        assert_eq!(t.accent(Vendor::Claude), Color::Rgb(0xee, 0x8a, 0x63));
        assert_eq!(t.accent(Vendor::Codex), Color::Rgb(0x7e, 0xa4, 0xf0));
        assert_eq!(
            Theme::LIGHT.accent(Vendor::Claude),
            Color::Rgb(0x96, 0x4b, 0x31)
        );
    }
}
