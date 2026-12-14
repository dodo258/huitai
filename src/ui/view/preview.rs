//! 预览：标题行、路径和状态、最近几条消息、托管对话的屏幕、git 状态。
//! 刻度线样式下这一栏不画任何线，靠空行分段。

use super::list::{background_notes, key_hints, newest};
use super::*;
use crate::ui::app::WHEEL_STEP;

/// 计划块下面至少给画面或消息留几行；留不够就把计划收成一行。
const PLAN_ROOM: usize = 4;
/// 路径后面跟着分支时，路径至少留这么多格，再窄就不写分支。
const MIN_PATH: usize = 12;
/// 正文里成对的 `**` 换成这两个零宽记号（不占格，跟着折行走），画的时候按它们开关粗体。
const BOLD_ON: char = '\u{2063}';
const BOLD_OFF: char = '\u{2064}';

/// 预览区的标题行：选中对话时写它的标题；选中项目组时写这一栏在看什么。
pub(super) fn preview_head(buf: &mut Buffer, area: Rect, app: &App, t: &Theme) {
    fill(buf, area, t.preview);
    let r = Rect {
        x: area.x + 3,
        width: area.width.saturating_sub(5),
        ..area
    };
    let w = usize::from(r.width);
    let span = match app.selected_entry() {
        Some(e) => sp(truncate(e.title(), w), bold(t.title)),
        None => {
            let label = match app.selected_group().map(|g| &g.key) {
                Some(GroupKey::Project(_)) => "项目概览",
                Some(GroupKey::Interrupted) => "被中断的对话",
                Some(_) => "分组概览",
                None => return,
            };
            sp(truncate(label, w), fg(t.muted))
        }
    };
    Line::from(span).render_into(buf, r);
}

/// 状态行后面的「 · 约 2 天后被 Claude 删除」：离 Claude 删它不到 3 天的才有，用提醒的红。
fn deletion_note(app: &App, e: &Entry, t: &Theme) -> Vec<Span<'static>> {
    app.deletion_note(e)
        .map(|n| vec![sp(" · ", fg(t.faint)), sp(n, fg(t.alert()))])
        .unwrap_or_default()
}

/// 状态行后面的「 · 上下文 72%」；没有读数就没有。
fn context_note(app: &App, e: &Entry, t: &Theme) -> Vec<Span<'static>> {
    app.context_of(e)
        .map(|c| vec![sp(" · ", fg(t.faint)), context_span(c, t, t.faint)])
        .unwrap_or_default()
}

pub(super) fn preview(buf: &mut Buffer, area: Rect, app: &App, t: &Theme, accent: Color) {
    fill(buf, area, t.preview);
    let mut inner = Rect {
        x: area.x + 3,
        width: area.width.saturating_sub(5),
        ..area
    };
    if inner.width < 4 || inner.height == 0 {
        return;
    }
    let w = usize::from(inner.width);
    let mut lines: Vec<Line<'static>> = Vec::new();

    let Some(e) = app.selected_entry() else {
        // 概览和上面那行「项目概览」之间空一行。
        inner.y += 1;
        inner.height -= 1;
        let mut actions = Vec::new();
        if let Some(g) = app.selected_group() {
            group_summary(&mut lines, app, g, w, t);
            actions = group_actions(app, g, w, t, accent);
        }
        // 能按的键一行一个，贴在预览区底部；放不下就紧跟在说明后面。
        let h = usize::from(inner.height);
        let at = h.saturating_sub(actions.len() + 1).max(lines.len() + 1);
        lines.resize(at.min(h), Line::default());
        lines.extend(actions);
        put_lines(buf, inner, lines);
        return;
    };
    lines.push(if e.session.resumable() {
        Line::from(sp(place(app, e, w), fg(t.faint)))
    } else {
        Line::from(sp(truncate(VIEW_ONLY, w), fg(t.text)))
    });
    let git = matches!(&app.git, Some((dir, _)) if *dir == e.session.cwd);
    lines.push(status_line(app, e, git, w, t));
    if app.attached.contains(&e.session.id) {
        lines.push(Line::from(
            vec![
                sp(
                    format!("{} 已在标签页打开", e.session.vendor.mark()),
                    fg(accent),
                ),
                sp(" · ", fg(t.faint)),
            ]
            .into_iter()
            .chain(key_hints("⏎ 切过去", t, accent))
            .collect::<Vec<_>>(),
        ));
    }
    if app.interrupted.contains(&e.session.id) {
        lines.push(Line::from(clip(
            [
                sp("被中断", fg(t.state(SessionState::Waiting))),
                sp(" · ", fg(t.faint)),
            ]
            .into_iter()
            .chain(key_hints("⏎ 只打开 · R 全部接着做 · x 移出", t, accent))
            .collect(),
            w,
        )));
    }
    if let Some(m) = app.moments.get(&e.session.id).filter(|_| !git) {
        let mut plan = activity::plan_lines(m, w, t, accent);
        // 展开的计划会让下面的画面或消息不足 PLAN_ROOM 行（计划前后各空一行）就收成一行。
        let left = usize::from(inner.height).saturating_sub(lines.len() + plan.len() + 2);
        if plan.len() > 1 && left < PLAN_ROOM {
            plan = activity::plan_line(m, w, t, accent).into_iter().collect();
        }
        if !plan.is_empty() {
            lines.push(Line::default());
            lines.extend(plan);
        }
    }
    lines.push(Line::default());

    let room = usize::from(inner.height).saturating_sub(lines.len());
    let body = match (&app.git, app.live_screen()) {
        (Some((dir, out)), _) if *dir == e.session.cwd => tail(git_lines(out, w, t), room, app),
        (_, Some(snap)) => tail(screen_lines(snap, w, t), room, app),
        _ => message_lines(app, e, w, room, t, accent),
    };
    lines.extend(body);
    put_lines(buf, inner, lines);
}

/// 画面和 git 改动：从最后一行往上显示，滚轮往上翻。
fn tail(body: Vec<Line<'static>>, room: usize, app: &App) -> Vec<Line<'static>> {
    let max_scroll = body.len().saturating_sub(room);
    let scroll = app.preview_scroll.min(max_scroll);
    let start = body.len().saturating_sub(room + scroll);
    body.into_iter().skip(start).take(room).collect()
}

/// 「路径 · 分支」。放不下时路径从中间截（开头和最后一段都看得到），太窄就不写分支。
fn place(app: &App, e: &Entry, w: usize) -> String {
    let path = tilde(&e.session.cwd, &app.home);
    if let Some(branch) = e.session.git_branch.as_deref() {
        let tail = format!(" · {branch}");
        let room = w.saturating_sub(width(&tail));
        if room >= width(&path).min(MIN_PATH) {
            return format!("{}{tail}", truncate_middle(&path, room));
        }
    }
    truncate_middle(&path, w)
}

/// 状态行：「◐ 在跑 · 4 分 12 秒 · 此刻的画面 · 上下文 41%」。状态用状态色，后面的补充是暗字。
/// 看 git 改动时只写状态灯。
fn status_line(app: &App, e: &Entry, git: bool, w: usize, t: &Theme) -> Line<'static> {
    let (glyph, label, color) = light(app, e, t, t.muted);
    let head = (!git).then(|| activity::head_status(app, e, t)).flatten();
    let mut spans = vec![sp(format!("{glyph} "), fg(color))];
    match head {
        Some((status, color)) => spans.push(sp(status, fg(color))),
        None => spans.push(sp(label, fg(color))),
    }
    if !git && app.live_screen().is_some() {
        spans.push(sp(" · 此刻的画面", fg(t.faint)));
    }
    spans.extend(context_note(app, e, t));
    spans.extend(deletion_note(app, e, t));
    Line::from(clip(spans, w))
}

/// 状态灯：字符、说法、颜色；「已停」用 `stopped` 色（列表里比预览再暗一档）。
/// 在跑的转圈。没托管但别的进程开着的是「别处在用」：柔绿实心点；文件还在写的是「别处在跑」：柔绿转圈。
pub(super) fn light(
    app: &App,
    e: &Entry,
    t: &Theme,
    stopped: Color,
) -> (char, &'static str, Color) {
    if app.elsewhere_busy(e) {
        return (SPIN_MARK, "别处在跑", t.elsewhere());
    }
    if app.elsewhere(e) {
        return ('●', "别处在用", t.elsewhere());
    }
    if app.failed(e) {
        return ('✗', "失败", t.alert());
    }
    let s = app.state_of(&e.session.id);
    let label = match s {
        SessionState::Running => "在跑",
        SessionState::Waiting => "等你回复",
        SessionState::Done => "刚做完",
        SessionState::Stopped => "已停",
    };
    let color = match s {
        SessionState::Stopped => stopped,
        // 没看过的「刚做完」和顶栏「◆ 待处理」一起慢闪；看过的「等你回复」不闪。
        SessionState::Done if app.blink_dim => t.faint,
        s => t.state(s),
    };
    let glyph = match s {
        SessionState::Running => SPIN_MARK,
        s => s.glyph(),
    };
    (glyph, label, color)
}

fn group_summary(
    lines: &mut Vec<Line<'static>>,
    app: &App,
    g: &crate::ui::rows::Group,
    w: usize,
    t: &Theme,
) {
    lines.push(Line::from(sp(truncate(&g.label, w), bold(t.title))));
    if let GroupKey::Project(p) = &g.key {
        lines.push(Line::from(sp(
            truncate(&tilde(p, &app.home), w),
            fg(t.faint),
        )));
    }
    let meta = if g.key == GroupKey::Stale {
        // 分区标题自己没有对话，数下面那些项目组的。
        let l = app.list();
        let under: Vec<_> = l.groups.iter().filter(|s| s.stale).collect();
        let total: usize = under.iter().map(|s| s.items.len()).sum();
        let last = under.iter().filter_map(|s| newest(app, s)).max();
        let mut m = format!("{} 个项目 · {total} 条对话", under.len());
        if let Some(n) = last {
            m.push_str(&format!(" · 最近 {}", ago(n, app.now)));
        }
        m
    } else {
        let mut m = format!("{} 条对话", g.items.len());
        if let Some(n) = newest(app, g) {
            m.push_str(&format!(" · 最近 {}", ago(n, app.now)));
        }
        m
    };
    lines.push(Line::from(sp(meta, fg(t.faint))));
    if let Some(bg) = background_notes(app, g) {
        lines.push(Line::from(clip(
            vec![
                sp(bg, fg(t.muted)),
                sp(" · 脚本和后台任务起的 · b 显示", fg(t.faint)),
            ],
            w,
        )));
    }
    lines.push(Line::default());
    if g.key == GroupKey::Interrupted {
        for text in [
            "上次关机、重启或崩溃时，这些对话还在跑。",
            "R 全部在新标签页接着做，先发一句「继续上次没做完的事……」",
            "选中单条按 ⏎ 只打开、不发话；x 移出这一组",
        ] {
            lines.push(Line::from(sp(truncate(text, w), fg(t.text))));
        }
        lines.push(Line::default());
    }
}

/// 组标题上能按的键，一行一个：键用标题色，说明用次要色（和底栏一样）。
fn group_actions(
    app: &App,
    g: &crate::ui::rows::Group,
    w: usize,
    t: &Theme,
    accent: Color,
) -> Vec<Line<'static>> {
    let enter = if app.folds.is_collapsed(&g.key) {
        "进入"
    } else {
        "收起"
    };
    let mut keys = vec![("⏎", enter)];
    if let GroupKey::Project(p) = &g.key {
        let archive = if app.projects.get(p).is_some_and(|n| n.archived) {
            "移出归档"
        } else {
            "整组归档"
        };
        keys.extend([
            ("n", "在这个项目新对话"),
            ("m", "新建项目，或在别的目录开对话"),
            ("g", "看改了哪些文件"),
            ("e", "改项目显示名"),
            ("a", archive),
        ]);
    }
    keys.into_iter()
        .map(|(k, label)| {
            Line::from(clip(
                vec![sp(format!("{k}  "), bold(accent)), sp(label, fg(t.muted))],
                w,
            ))
        })
        .collect()
}

/// 消息预览画进 `room` 行里：按整条取，第一行总是作者行，不从上一条的半截开始。
/// 没滚时停在放得下的最早那条（最新一条自己都放不下就从它开头画）；滚轮每拨一下往前多看一条。
fn message_lines(
    app: &App,
    e: &Entry,
    w: usize,
    room: usize,
    t: &Theme,
    accent: Color,
) -> Vec<Line<'static>> {
    let note = |text: String| vec![Line::from(sp(text, fg(t.faint)))];
    let Some(p) = app.previews.get(&e.session.id) else {
        return note("读取中…".to_owned());
    };
    let messages = match &p.messages {
        Ok(m) if m.is_empty() => return note("这条对话还没有文字消息".to_owned()),
        Ok(m) => m,
        Err(err) => return note(truncate(&format!("读不了：{err}"), w)),
    };
    if room == 0 {
        return Vec::new();
    }
    let bodies: Vec<Vec<Line<'static>>> =
        messages.iter().map(|m| body_lines(&m.text, w, t)).collect();
    // 和上一条同一个作者的不再写作者行（从它开始画时除外）。
    let same = |i: usize| i > 0 && messages[i - 1].role == messages[i].role;
    // 从第 `start` 条画到最后一共几行。
    let mut start = messages.len() - 1;
    let mut height = bodies[start].len();
    while start > 0 {
        // 往前多收一条：它的正文、一行空，原来开头那条如果同作者就不用再写作者行。
        let prev = start - 1;
        let next = height + bodies[prev].len() + 1 + usize::from(!same(start));
        if next + 1 > room {
            break;
        }
        (start, height) = (prev, next);
    }
    let step = app.preview_scroll.div_ceil(WHEEL_STEP);
    let start = start.saturating_sub(step);

    let mut out = Vec::new();
    for (i, (m, body)) in messages.iter().zip(bodies).enumerate().skip(start) {
        if i > start {
            out.push(Line::default());
        }
        if i == start || !same(i) {
            let who = match m.role {
                Role::User => sp("你", bold(t.title)),
                Role::Assistant => sp(e.session.vendor.name(), bold(accent)),
            };
            let mut head = vec![who];
            if let Some(at) = m.at {
                head.push(sp(format!("  {}", ago(at, app.now)), fg(t.faint)));
            }
            out.push(Line::from(clip(head, w)));
        }
        out.extend(body);
        if out.len() > room {
            break;
        }
    }
    // 底下还有放不下的：最后一行换成省略号。
    if out.len() > room {
        out.truncate(room - 1);
        out.push(Line::from(sp("…", fg(t.faint))));
    }
    out
}

/// 一条消息的正文：折好行、`**…**` 画成粗体，超过 [`MESSAGE_LINES`] 行的截掉、末行加省略号。
fn body_lines(text: &str, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let wrapped = wrap(&mark_bold(text), w);
    let cut = wrapped.len() > MESSAGE_LINES;
    let mut on = false;
    wrapped
        .into_iter()
        .take(MESSAGE_LINES)
        .enumerate()
        .map(|(i, mut l)| {
            if cut && i == MESSAGE_LINES - 1 {
                l = truncate(&format!("{l}…"), w);
            }
            let mut spans = Vec::new();
            let mut run = String::new();
            let style = |on: bool| if on { bold(t.text) } else { fg(t.text) };
            for c in l.chars() {
                if c == BOLD_ON || c == BOLD_OFF {
                    if !run.is_empty() {
                        spans.push(sp(std::mem::take(&mut run), style(on)));
                    }
                    on = c == BOLD_ON;
                } else {
                    run.push(c);
                }
            }
            if !run.is_empty() {
                spans.push(sp(run, style(on)));
            }
            Line::from(spans)
        })
        .collect()
}

/// 围栏的开头或结尾：顶格最多缩进三格，连着三个以上同样的 `` ` `` 或 `~`；返回那个字符和个数。
fn fence(line: &str) -> Option<(char, usize)> {
    let head = line.trim_start_matches(' ');
    if line.len() - head.len() > 3 {
        return None;
    }
    let c = head.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = head.chars().take_while(|&x| x == c).count();
    (n >= 3).then_some((c, n))
}

/// 缩进代码块的一行：开头至少四个空格或一个制表符。
fn indented(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// 把同一行里成对的 `**…**` 换成 [`BOLD_ON`]、[`BOLD_OFF`]。代码块（围栏的、跟在空行后面缩进四格的）
/// 和反引号里的原样留着；配不上对的、紧挨着空白的（`2 ** 10`）也原样留着。
/// 围栏照 CommonMark：用同样的字符、不少于开头的个数才算关上（四个反引号里能写三个反引号的示例）。
fn mark_bold(text: &str) -> String {
    let text = text.replace([BOLD_ON, BOLD_OFF], "");
    let mut open: Option<(char, usize)> = None;
    // 上一行是空行或缩进代码：这一行缩进四格就是代码（段落里的续行缩进不算）。
    let mut code_may_start = true;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            if let Some((c, n)) = open {
                if fence(line)
                    .is_some_and(|(x, m)| x == c && m >= n && line.trim().chars().all(|y| y == c))
                {
                    open = None;
                    code_may_start = true;
                }
                return line.to_owned();
            }
            if let Some(f) = fence(line) {
                open = Some(f);
                return line.to_owned();
            }
            if line.trim().is_empty() || (code_may_start && indented(line)) {
                code_may_start = true;
                return line.to_owned();
            }
            code_may_start = false;
            // 按反引号切开：单数段在行内代码里（最后一个反引号没配上时，它后面那段照正文算）。
            let parts: Vec<&str> = line.split('`').collect();
            let open_tick = parts.len().is_multiple_of(2);
            parts
                .iter()
                .enumerate()
                .map(|(i, part)| {
                    if i % 2 == 1 && !(open_tick && i == parts.len() - 1) {
                        (*part).to_owned()
                    } else {
                        mark_pairs(part)
                    }
                })
                .collect::<Vec<_>>()
                .join("`")
        })
        .collect();
    lines.join("\n")
}

fn mark_pairs(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("**") {
        let after = &rest[i + 2..];
        let inner = after
            .find("**")
            .map(|j| &after[..j])
            .filter(|x| !x.is_empty() && x.trim() == *x);
        match inner {
            Some(inner) => {
                out.push_str(&rest[..i]);
                out.push(BOLD_ON);
                out.push_str(inner);
                out.push(BOLD_OFF);
                rest = &after[inner.len() + 2..];
            }
            None => {
                out.push_str(&rest[..i + 2]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 实时预览：对话此刻的屏幕，按原样的颜色和样式画，宽度超出的截掉；去掉底部空行，好让最下面的内容贴底显示。
fn screen_lines(snap: &ScreenSnapshot, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let used = snap
        .lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map_or(0, |i| i + 1);
    snap.lines[..used]
        .iter()
        .map(|runs| {
            let spans = runs
                .iter()
                .map(|r| {
                    let text = if r.attrs & attr::HIDDEN != 0 {
                        " ".repeat(width(&r.text))
                    } else {
                        r.text.clone()
                    };
                    sp(text, cell_style(r.fg, r.bg, r.attrs, t))
                })
                .collect();
            Line::from(clip(spans, w))
        })
        .collect()
}

/// 屏幕格子的样式。默认前景用正文色、默认背景留预览区底色；反显自己换前后景，免得落到终端默认色上。
fn cell_style(fg: CellColor, bg: CellColor, attrs: u8, t: &Theme) -> Style {
    let color = |c: CellColor| match c {
        CellColor::Default => None,
        CellColor::Indexed(i) => Some(Color::Indexed(i)),
        CellColor::Rgb(r, g, b) => Some(Color::Rgb(r, g, b)),
    };
    let (mut f, mut b) = (color(fg), color(bg));
    if attrs & attr::INVERSE != 0 {
        (f, b) = (Some(b.unwrap_or(t.preview)), Some(f.unwrap_or(t.text)));
    }
    let mut style = Style::default().fg(f.unwrap_or(t.text));
    if let Some(b) = b {
        style = style.bg(b);
    }
    for (bit, m) in [
        (attr::BOLD, Modifier::BOLD),
        (attr::DIM, Modifier::DIM),
        (attr::ITALIC, Modifier::ITALIC),
        (attr::UNDERLINE, Modifier::UNDERLINED),
        (attr::STRIKEOUT, Modifier::CROSSED_OUT),
    ] {
        if attrs & bit != 0 {
            style = style.add_modifier(m);
        }
    }
    style
}

fn git_lines(out: &Result<String, String>, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        sp("改了哪些文件", bold(t.muted)),
        sp("  git status --short", fg(t.faint)),
    ])];
    match out {
        Ok(s) if s.trim().is_empty() => lines.push(Line::from(sp("没有改动", fg(t.faint)))),
        Ok(s) => lines.extend(
            s.lines()
                .map(|l| Line::from(sp(truncate(l, w), fg(t.text)))),
        ),
        Err(e) => lines.push(Line::from(sp(truncate(e, w), fg(t.faint)))),
    }
    lines
}
