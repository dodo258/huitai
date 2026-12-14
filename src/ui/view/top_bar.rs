//! 顶栏：名字、各家标签、待处理和别处、额度。窄屏（不到 [`MIN_SPLIT_WIDTH`] 列）只留当前这家和左右箭头。

use super::*;
use crate::ui::text::resets_in;

const TITLE: &str = "会话台";
/// 额度刻度条几格。
const GAUGE: usize = 10;

/// 待处理和别处写成什么样（窄了一步步缩）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusForm {
    /// `◆1 待处理    ●2 别处`
    Full,
    /// `◆1 待处理  ●2`：只留要处理的那个词。
    Pending,
    /// `◆1  ●2`
    Counts,
    /// `◆  ●`
    Dots,
    Hidden,
}

/// 额度留哪些：窗口名（`5h`）、第二个窗口、来源和更新时间、重置倒计时、刻度条（去掉还有百分比，到线照样变色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaCut {
    pub label: bool,
    pub second: bool,
    pub source: bool,
    pub reset: bool,
    pub bar: bool,
}

/// 右边的一种写法：待处理和别处的写法，额度留哪些，带不带「别处」。
type TopLayout = (StatusForm, Option<QuotaCut>, bool);

/// 右边的写法，从全到简。窄终端依次去掉：额度来源 → 第二个额度窗口 → 重置倒计时 → 状态数字只留点 → 窗口名，
/// 再放不下额度让位，接着去掉「别处」、留着「待处理」，最后状态也不显示。「更新」按钮一直在。
fn top_layouts() -> Vec<TopLayout> {
    let cut = |label, second, source, reset| {
        Some(QuotaCut {
            label,
            second,
            source,
            reset,
            bar: true,
        })
    };
    let mut out: Vec<_> = [
        (StatusForm::Full, cut(true, true, true, true)),
        (StatusForm::Full, cut(true, true, false, true)),
        (StatusForm::Full, cut(true, false, false, true)),
        (StatusForm::Full, cut(true, false, false, false)),
        (StatusForm::Counts, cut(true, false, false, false)),
        (StatusForm::Dots, cut(true, false, false, false)),
        (StatusForm::Dots, cut(false, false, false, false)),
    ]
    .into_iter()
    .map(|(s, q)| (s, q, true))
    .collect();
    out.push((StatusForm::Dots, None, true));
    // 「别处」是自己托管的之外多出来的，挤不下先让它走，「待处理」那个点（单击跳过去）留到最后。
    out.push((StatusForm::Dots, None, false));
    out.push((StatusForm::Hidden, None, false));
    out
}

/// 窄屏：右边只有待处理的数和额度百分比，挤不下先去掉百分比。
fn narrow_layouts() -> [TopLayout; 4] {
    let percent = QuotaCut {
        label: false,
        second: false,
        source: false,
        reset: false,
        bar: false,
    };
    [
        (StatusForm::Counts, Some(percent), false),
        (StatusForm::Counts, None, false),
        (StatusForm::Dots, None, false),
        (StatusForm::Hidden, None, false),
    ]
}

/// 装了五家以上时，额度细节都去掉了还放不下别家短名，缩成标记之前再试的几种：
/// 先去掉刻度条，再去掉「别处」的字，最后「待处理」的字也去掉，状态只剩符号和数。
fn tight_layouts() -> [TopLayout; 3] {
    let cut = QuotaCut {
        label: true,
        second: false,
        source: false,
        reset: false,
        bar: false,
    };
    [StatusForm::Full, StatusForm::Pending, StatusForm::Counts].map(|s| (s, Some(cut), true))
}

/// 各家标签写成什么样（窄了一步步缩）；当前这家一直写「标记 全名」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TabForm {
    /// 每家「标记 全名」：`✻ Claude  ◎ Codex  K Kimi Code`
    Full,
    /// 别家去掉标记、只写短名：`✻ Claude  Codex  Kimi`
    Short,
    /// 别家只剩标记：`✻ Claude  ◎  K`
    Marks,
}

/// 标签和右边一起怎么缩。装了五家以上时，放不下先把别家写成短名，再按 `layouts` 依次去掉额度细节；
/// 到 `plain`（额度细节都去掉了、状态还写全的那一种）还放不下就试 `tight`，都不行别家才缩成标记，
/// 再从最全的写法试起（名字让出来的地方还给额度细节）。少于五家时标签一直写全名，别的都去掉了还放不下才写短名、再缩成标记。
pub(super) fn with_tab_forms<L: Copy>(
    layouts: Vec<L>,
    tight: [L; 3],
    tabs: usize,
    plain: usize,
) -> Vec<(L, TabForm)> {
    const MANY_TABS: usize = 5;
    let Some(&last) = layouts.last() else {
        return Vec::new();
    };
    if tabs < MANY_TABS {
        let mut out: Vec<_> = layouts.into_iter().map(|l| (l, TabForm::Full)).collect();
        out.extend([(last, TabForm::Short), (last, TabForm::Marks)]);
        return out;
    }
    let plain = plain.min(layouts.len() - 1);
    let mut out = vec![(layouts[0], TabForm::Full)];
    let short = layouts[..=plain].iter().copied().chain(tight);
    out.extend(short.map(|l| (l, TabForm::Short)));
    out.extend(layouts.iter().map(|&l| (l, TabForm::Marks)));
    out
}

/// 别家标签的短名：全名的第一个词（「Kimi Code」→「Kimi」），本来就短的照写。
fn short_name(v: Vendor) -> &'static str {
    v.name().split(' ').next().unwrap_or(v.name())
}

/// 「待处理」的符号。
const PENDING_MARK: char = '◆';

/// 「◆1 待处理」这样一段；数是 0 或整个不显示时是空的。`mark` 是符号的样式，`style` 是数和字的。
fn chip(
    n: usize,
    dot: char,
    word: Option<&str>,
    mark: Style,
    style: Style,
    form: StatusForm,
) -> Vec<Span<'static>> {
    if n == 0 || form == StatusForm::Hidden {
        return Vec::new();
    }
    let mut out = vec![sp(dot.to_string(), mark)];
    if form != StatusForm::Dots {
        out.push(sp(n.to_string(), style));
    }
    if let Some(word) = word {
        out.push(sp(format!(" {word}"), style));
    }
    out
}

/// 自己托管的里待处理的（等回复、待读、失败，和 `s` 汇总数的是同一批）：等你黄加粗。慢闪时只有 ◆ 在暗半拍变暗，
/// 数字和字一直稳着（照 gitui 加载时只动一个字符）。
fn pending_spans(app: &App, form: StatusForm, t: &Theme) -> Vec<Span<'static>> {
    let wait = t.state(SessionState::Waiting);
    let mark = if app.blink_dim {
        t.blink_dim(wait)
    } else {
        wait
    };
    let word = matches!(form, StatusForm::Full | StatusForm::Pending).then_some("待处理");
    let waiting = app.global_counts().1;
    chip(waiting, PENDING_MARK, word, bold(mark), bold(wait), form)
}

/// 别处在用（柔绿；有正在干活的就转圈）。
fn elsewhere_spans(app: &App, form: StatusForm, t: &Theme) -> Vec<Span<'static>> {
    let (open, busy) = app.elsewhere_counts();
    let dot = if busy > 0 { SPIN_MARK } else { '●' };
    let word = (form == StatusForm::Full).then_some("别处");
    let c = fg(t.elsewhere());
    chip(open, dot, word, c, c, form)
}

/// 右边的几段，从左到右。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Button,
    Pending,
    Elsewhere,
    Quota,
}

/// 右边排好的一行：内容，和每一段从第几格起、多宽。
#[derive(Default)]
struct Right {
    spans: Vec<Span<'static>>,
    places: Vec<(Part, u16, u16)>,
}

/// 空的段不占地方；按钮后面隔两格，其余隔 `gap` 格。
fn join(parts: [(Part, Vec<Span<'static>>); 4], gap: usize) -> Right {
    let mut out = Right::default();
    let mut at = 0;
    let mut last = None;
    for (part, spans) in parts {
        let w = line_width(&spans);
        if w == 0 {
            continue;
        }
        if let Some(last) = last {
            let gap = if last == Part::Button { 2 } else { gap };
            out.spans.push(sp(" ".repeat(gap), Style::default()));
            at += gap;
        }
        out.places.push((part, at as u16, w as u16));
        out.spans.extend(spans);
        at += w;
        last = Some(part);
    }
    out
}

/// 按一种写法排出右边。
fn right_side(app: &App, (form, cut, with_elsewhere): TopLayout, narrow: bool, t: &Theme) -> Right {
    // 「更新」按钮（有能升级的各家 CLI、升级中、有没升上的才有）：放在右边最前，比额度优先。
    let button = app.update_button().map(|label| {
        let kind = match app.cli_upgrade {
            CliUpgrade::Running { .. } => UpdateButton::Running,
            CliUpgrade::Failed(_) => UpdateButton::Failed,
            CliUpgrade::Idle => UpdateButton::Ready,
        };
        let style = bold(t.title).bg(t.update_button(kind));
        sp(format!(" {label} "), style)
    });
    let elsewhere = if with_elsewhere {
        elsewhere_spans(app, form, t)
    } else {
        Vec::new()
    };
    // pi / Hermes 默认 provider 有余额或订阅额度就显示它，没有再照旧（本机统计）。
    let quota = match (cut, app.balance_shown()) {
        (Some(c), Some((row, b))) => {
            crate::ui::balance::top_spans(row, b, app.now, app.vendor, t, c)
        }
        (Some(c), None) if quota::supported(app.vendor) => {
            let reading = app.quota_shown();
            // 窄屏只写百分比：读不到、只有 token 数的就不写。
            let percent = matches!(reading.map(|r| &r.value), Some(QuotaValue::Windows(_)));
            if narrow && !percent {
                Vec::new()
            } else {
                quota_spans(reading, app.now, app.vendor, t, c)
            }
        }
        _ => Vec::new(),
    };
    let roomy = !narrow && matches!(form, StatusForm::Full | StatusForm::Pending);
    join(
        [
            (Part::Button, button.into_iter().collect()),
            (Part::Pending, pending_spans(app, form, t)),
            (Part::Elsewhere, elsewhere),
            (Part::Quota, quota),
        ],
        if roomy { 4 } else { 2 },
    )
}

/// 右边贴着右端留一格画出来，记下能点的几段。
fn put_right(buf: &mut Buffer, area: Rect, app: &mut App, right: Right) {
    let w = line_width(&right.spans) as u16;
    if w == 0 || w >= area.width {
        return;
    }
    let x = area.right() - 1 - w;
    for (part, at, width) in right.places {
        let r = Rect {
            x: x + at,
            width,
            ..area
        };
        match part {
            Part::Button => app.areas.update = r,
            Part::Pending => app.areas.status = r,
            Part::Elsewhere => app.areas.elsewhere = r,
            Part::Quota => {}
        }
    }
    Line::from(right.spans).render_into(
        buf,
        Rect {
            x,
            width: w,
            ..area
        },
    );
}

/// 右边放得下吗：左边 `left` 格，和右边至少隔两格，右端再留一格。
fn fits(left: usize, right: &Right, total: u16) -> bool {
    let rw = line_width(&right.spans);
    left + if rw > 0 { 2 + rw } else { 0 } < usize::from(total)
}

/// 在 `x` 处写一段，返回它占的区域。
fn put(buf: &mut Buffer, area: Rect, x: &mut u16, text: &str, style: Style) -> Rect {
    let r = Rect {
        x: *x,
        width: width(text) as u16,
        ..area
    };
    // 很窄时可能整段在屏幕外，`set_string` 越界会 panic。
    if r.x < area.right() {
        buf.set_string(r.x, r.y, text, style);
    }
    *x = r.right();
    r
}

pub(super) fn top_bar(buf: &mut Buffer, area: Rect, app: &mut App, t: &Theme) {
    fill(buf, area, t.bar);
    app.areas.tabs.clear();
    app.areas.status = Rect::default();
    app.areas.elsewhere = Rect::default();
    app.areas.update = Rect::default();
    if area.width < MIN_SPLIT_WIDTH {
        narrow_bar(buf, area, app, t);
    } else {
        wide_bar(buf, area, app, t);
    }
}

/// 那家 CLI 有新版：标签后紧跟一个「↑」（设置里关了检查新版本就不标）。
fn cli_new(app: &App, v: Vendor) -> bool {
    app.config.check_updates && app.cli_updates.contains_key(&v)
}

/// 当前这家的实块：强调色底，前后各留一格；有新版的「↑」也在块里。
fn block_label(app: &App) -> String {
    let v = app.vendor;
    let up = if cli_new(app, v) { CLI_NEW_MARK } else { "" };
    format!(" {} {}{up} ", v.mark(), v.name())
}

fn block_style(app: &App, t: &Theme) -> Style {
    bold(t.on_accent()).bg(t.accent(app.vendor))
}

/// 窄屏：`‹ [✻ Claude] › i/n`，箭头能点（切到前一家、后一家）。
fn narrow_bar(buf: &mut Buffer, area: Rect, app: &mut App, t: &Theme) {
    let block = block_label(app);
    let n = app.shown.len();
    let at = app.shown.iter().position(|&v| v == app.vendor).unwrap_or(0);
    let count = format!(" {}/{n}", at + 1);
    let arrows = if n > 1 { 4 + width(&count) } else { 0 };
    let left = 1 + width(&block) + arrows;
    let right = narrow_layouts()
        .into_iter()
        .map(|l| right_side(app, l, true, t))
        .find(|r| fits(left, r, area.width))
        .unwrap_or_default();

    let mut x = area.x + 1;
    if n > 1 {
        let prev = app.shown[(at + n - 1) % n];
        let r = put(buf, area, &mut x, "‹ ", fg(t.muted));
        app.areas.tabs.push((prev, r));
    }
    let r = put(buf, area, &mut x, &block, block_style(app, t));
    app.areas.tabs.push((app.vendor, r));
    if n > 1 {
        let next = app.shown[(at + 1) % n];
        let r = put(buf, area, &mut x, " ›", fg(t.muted));
        app.areas.tabs.push((next, r));
        put(buf, area, &mut x, &count, fg(t.faint));
    }
    put_right(buf, area, app, right);
}

/// 宽屏：「会话台」、各家标签（当前这家是实块）、右边待处理、别处、额度。
fn wide_bar(buf: &mut Buffer, area: Rect, app: &mut App, t: &Theme) {
    // 别的家按 `form` 缩。
    let tabs_of = |form: TabForm| -> Vec<(Vendor, String)> {
        app.shown
            .iter()
            .map(|&v| {
                let label = match form {
                    _ if v == app.vendor => return (v, block_label(app)),
                    TabForm::Full => format!("{} {}", v.mark(), v.name()),
                    TabForm::Short => short_name(v).to_string(),
                    TabForm::Marks => v.mark().to_string(),
                };
                (v, label)
            })
            .collect()
    };
    // 别家的「↑」跟在标签后面；当前这家的已经在实块里。
    let mark_w = |v: Vendor| usize::from(v != app.vendor && cli_new(app, v)) * width(CLI_NEW_MARK);
    // 标签之间空 TAB_GAP 格（第一个和「会话台」之间空一格）。
    let tabs_width = |tabs: &[(Vendor, String)]| {
        tabs.iter()
            .map(|(v, l)| width(l) + mark_w(*v))
            .sum::<usize>()
            + tabs.len().saturating_sub(1) * TAB_GAP
    };
    let form_w = [TabForm::Full, TabForm::Short, TabForm::Marks].map(|f| tabs_width(&tabs_of(f)));
    let left_w = |form: TabForm| 1 + width(TITLE) + 1 + form_w[form as usize];
    // 从全到简挑第一种放得下的；连最简的都放不下（很窄）就只有名字和标签。
    let layouts = top_layouts();
    // 别家的名字比额度细节（来源、第二个窗口、重置倒计时、刻度条）和状态的字要紧，比状态的数和额度百分比次要。
    let plain = layouts
        .iter()
        .position(|&(form, cut, _)| {
            form == StatusForm::Full && matches!(cut, Some(c) if !c.source && !c.second && !c.reset)
        })
        .unwrap_or(0);
    let (right, tab_form) = with_tab_forms(layouts, tight_layouts(), app.shown.len(), plain)
        .into_iter()
        .map(|(layout, tab_form)| (right_side(app, layout, false, t), tab_form))
        .find(|(right, tab_form)| fits(left_w(*tab_form), right, area.width))
        .unwrap_or_else(|| (Right::default(), TabForm::Marks));
    let tabs = tabs_of(tab_form);
    let marks: Vec<usize> = tabs.iter().map(|(v, _)| mark_w(*v)).collect();

    let mut x = area.x + 1;
    put(buf, area, &mut x, TITLE, bold(t.title));
    for (i, ((v, label), mark)) in tabs.into_iter().zip(marks).enumerate() {
        let gap = if i == 0 { 1 } else { TAB_GAP as u16 };
        let w = width(&label) + mark;
        if usize::from(x + gap) + w > usize::from(area.right()) {
            break;
        }
        x += gap;
        let style = if v == app.vendor {
            block_style(app, t)
        } else {
            fg(t.muted)
        };
        let r = put(buf, area, &mut x, &label, style);
        app.areas.tabs.push((v, r));
        if mark > 0 {
            put(buf, area, &mut x, CLI_NEW_MARK, fg(t.faint));
        }
    }
    put_right(buf, area, app, right);
}

/// 厂商标签之间空几格：别家只写短名时一格会连成一串（「Codex pi Kimi」）。
const TAB_GAP: usize = 2;

/// 那家 CLI 有新版时标签后的标记。
pub const CLI_NEW_MARK: &str = "↑";

/// 额度用到这么多（百分比）变黄。
pub const QUOTA_WARN: f32 = 80.0;
/// 用到这么多变红。
pub const QUOTA_ALERT: f32 = 95.0;

/// 额度窗口离重置还有多久（「1 小时 20 分后重置」）；没写重置时间或已经过了（读数过期）就没有。
pub fn reset_note(w: &crate::core::QuotaWindow, now: SystemTime) -> Option<String> {
    let left = w.resets_at?.duration_since(now).ok()?;
    (!left.is_zero()).then(|| resets_in(left))
}

/// 窗口名的短写：「5 小时」→`5h`，「7 天」→`7d`，别的（「周」）照写。
fn short_label(label: &str) -> String {
    label.replace(" 小时", "h").replace(" 天", "d")
}

/// 额度：每个窗口一条 10 格刻度条加百分比和重置倒计时，后面是来源和更新时间；`cut` 定留哪些。
fn quota_spans(
    reading: Option<&QuotaReading>,
    now: SystemTime,
    vendor: Vendor,
    t: &Theme,
    cut: QuotaCut,
) -> Vec<Span<'static>> {
    let Some(r) = reading else {
        return vec![sp("额度读取中…", fg(t.faint))];
    };
    let mut out = match &r.value {
        QuotaValue::Unavailable => return vec![sp("额度暂时取不到", fg(t.faint))],
        QuotaValue::TokensToday(n) => vec![
            sp("今天 ", fg(t.muted)),
            sp(tokens(*n), fg(t.text)),
            sp(" token", fg(t.muted)),
        ],
        QuotaValue::Windows(ws) => {
            let one = |w: &crate::core::QuotaWindow| {
                let used = w.used_percent.clamp(0.0, 100.0);
                let filled = (used / 100.0 * GAUGE as f32).round() as usize;
                // 80% 起变黄、95% 起变红，百分比跟着变色；没到时刻度条是这家的强调色。
                let accent = t.accent(vendor);
                let (bar_color, pct_color) = match used {
                    u if u >= QUOTA_ALERT => (t.alert(), t.alert()),
                    u if u >= QUOTA_WARN => {
                        let c = t.state(SessionState::Waiting);
                        (c, c)
                    }
                    _ => (accent, t.title),
                };
                let mut out = Vec::new();
                if cut.label {
                    out.push(sp(format!("{} ", short_label(&w.label)), fg(t.muted)));
                }
                if cut.bar {
                    out.push(sp("▮".repeat(filled), fg(bar_color)));
                    out.push(sp("╍".repeat(GAUGE - filled), fg(t.rule(accent))));
                    out.push(sp(" ", Style::default()));
                }
                out.push(sp(format!("{used:.0}%"), bold(pct_color)));
                if let Some(note) = reset_note(w, now).filter(|_| cut.reset) {
                    out.push(sp(format!(" · {note}"), fg(t.faint)));
                }
                out
            };
            let n = if cut.second { 2 } else { 1 };
            let mut out = Vec::new();
            for (i, w) in ws.iter().take(n).enumerate() {
                if i > 0 {
                    out.push(sp("   ", Style::default()));
                }
                out.extend(one(w));
            }
            out
        }
    };
    if cut.source {
        out.push(sp(
            format!("  {} · {}", r.source, ago(r.at, now)),
            fg(t.faint),
        ));
    }
    out
}

/// token 数：万、亿。
pub fn tokens(n: u64) -> String {
    match n {
        0..10_000 => n.to_string(),
        10_000..100_000_000 => format!("{:.1} 万", n as f64 / 1e4),
        _ => format!("{:.2} 亿", n as f64 / 1e8),
    }
}
