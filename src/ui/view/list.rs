//! 列表：组标题（展开的画成刻度线）和对话行、搜索结果的命中片段、列宽。
//! 画法照 `docs/specs/2026-12-14-ui-ruled.md`「列表」一节；下面的「第 N 格」都从行首第 0 格数起。

use super::preview::light;
use super::rule::rule_line;
use super::*;
use crate::ui::app::BACKUP_ONLY;
use crate::ui::text::ago_short;

pub(super) fn list(buf: &mut Buffer, head: Rect, area: Rect, app: &App, t: &Theme, accent: Color) {
    fill(buf, area, t.base);
    fill(buf, head, t.base);
    if area.height == 0 {
        return;
    }
    let line = |i: u16| Rect {
        y: area.y + i,
        height: 1,
        ..area
    };
    if let Some(b) = &app.board {
        board(buf, head, area, app, b.offset, t, accent);
        return;
    }
    if let Some(s) = app.search.as_ref().filter(|s| !s.query.is_empty()) {
        // 各家一起搜的：表头写明，每行标题前标那家的标记（同汇总）。
        let (label, tag) = if s.all {
            ("搜索结果 · 各家", Tag::VendorAndProject)
        } else {
            ("搜索结果", Tag::Project)
        };
        if s.hits.is_empty() {
            list_head(buf, head, label, &Table::new(&[], 0), t);
            row(
                buf,
                line(1),
                vec![sp(format!("  没找到「{}」", s.query), fg(t.muted))],
                vec![],
            );
            row(
                buf,
                line(2),
                vec![sp(
                    "  标题和正文都搜过了，正文索引刚启动时还在后台补",
                    fg(t.faint),
                )],
                vec![],
            );
            let mut hints = Vec::new();
            if !s.all {
                hints.push("⌃A 各家一起搜");
            }
            // 搜索词不是自己打的（比如终端发来的字被当成了按键）也一眼看得出怎么出去。
            hints.push("Esc 清掉搜索词，回到列表");
            for (i, text) in hints.into_iter().enumerate() {
                let mut hint = vec![sp("  ", fg(t.faint))];
                hint.extend(key_hints(text, t, accent));
                row(buf, line(3 + i as u16), hint, vec![]);
            }
            return;
        }
        let (table, cells) = item_table(usize::from(area.width), |words| {
            s.hits
                .iter()
                .map(|e| item_cells(app, e, t, words))
                .collect()
        });
        list_head(buf, head, label, &table, t);
        let mut y = 0;
        for (i, (e, c)) in s.hits.iter().zip(cells).enumerate().skip(s.offset) {
            if y >= area.height {
                break;
            }
            let selected = i == s.selected;
            let col = item(buf, line(y), app, e, tag, selected, &table, c, t, accent);
            if let Some(snip) = app.snippet_line(&e.session.id) {
                y += 1;
                if y < area.height {
                    snippet_row(buf, line(y), app, e, snip, col, selected, t, accent);
                }
            }
            y += 1;
        }
        return;
    }
    let l = app.list();
    if l.rows.is_empty() {
        list_head(buf, head, "项目", &Table::new(&[], 0), t);
        let name = app.vendor.name();
        row(
            buf,
            line(1),
            vec![sp(format!("  还没有 {name} 对话"), fg(t.muted))],
            vec![],
        );
        row(
            buf,
            line(2),
            vec![
                sp("  按 ", fg(t.faint)),
                sp("n", bold(accent)),
                sp(
                    format!(" 在 {} 新建一条", tilde(&app.launch_dir, &app.home)),
                    fg(t.faint),
                ),
            ],
            vec![],
        );
        return;
    }
    let (table, cells) = item_table(usize::from(area.width), |words| {
        l.rows
            .iter()
            .map(|r| match *r {
                Row::Header(g) => group_cells(app, &l.groups[g], t, words),
                Row::Item { entry, .. } => item_cells(app, &l.entries[entry], t, words),
            })
            .collect()
    });
    list_head(buf, head, "项目", &table, t);
    let mut y = 0;
    for (i, (r, c)) in l.rows.iter().zip(cells).enumerate().skip(l.offset) {
        if y >= area.height {
            break;
        }
        let selected = i == l.selected;
        match *r {
            Row::Header(g) => {
                // 上面空的那一行就是列表底色。
                if app.gap_before(i) {
                    y += 1;
                    if y >= area.height {
                        break;
                    }
                }
                header(buf, line(y), app, g, selected, &table, c, t, accent);
            }
            Row::Item { group, entry } => {
                let e = &l.entries[entry];
                let tag = if l.groups[group].mixed() {
                    Tag::Project
                } else {
                    Tag::None
                };
                let col = item(buf, line(y), app, e, tag, selected, &table, c, t, accent);
                if let Some(d) = app.doing(e) {
                    y += 1;
                    if y < area.height {
                        // 动态和标题对齐：它从第 4 格再缩这么多格起。
                        let nest = col.saturating_sub(4) as u16;
                        let r = line(y);
                        activity::doing_row(buf, r, app, e, &d, nest, selected, t, accent);
                    }
                }
            }
        }
        y += 1;
    }
    if let Some(h) = l.sticky().filter(|_| area.height >= 2)
        && let Row::Header(g) = l.rows[h]
    {
        let c = group_cells(app, &l.groups[g], t, table.status > 0);
        header(buf, line(0), app, g, h == l.selected, &table, c, t, accent);
    }
}

/// 搜索结果标题下那行命中片段，从标题那一列（`indent`）起，命中词和查看视图一样高亮。还没取回来时只画一个暗色 `…` 占位。
#[allow(clippy::too_many_arguments)]
fn snippet_row(
    buf: &mut Buffer,
    area: Rect,
    app: &App,
    e: &Entry,
    snip: Option<&Snippet>,
    indent: usize,
    selected: bool,
    t: &Theme,
    accent: Color,
) {
    row_bg(buf, area, selected, app.flash(&e.session.id), t, accent);
    let room = usize::from(area.width).saturating_sub(indent + 1);
    let spans = match snip {
        None => vec![sp("…", fg(t.faint))],
        Some(snip) => {
            let bg = if selected { t.selected(accent) } else { t.base };
            let hit = Style::default()
                .fg(t.title)
                .bg(mix(bg, accent, 0.35))
                .add_modifier(Modifier::BOLD);
            snippet_spans(snip, room, fg(t.muted), hit)
        }
    };
    put(buf, area, indent, spans, room);
}

/// 在这一行第 `col` 格起写，最多 `room` 格；超出行尾的截掉。
fn put(buf: &mut Buffer, area: Rect, col: usize, spans: Vec<Span<'static>>, room: usize) {
    let room = room.min(usize::from(area.width).saturating_sub(col));
    if room == 0 {
        return;
    }
    let r = Rect {
        x: area.x + col as u16,
        width: room as u16,
        ..area
    };
    Line::from(clip(spans, room)).render_into(buf, r);
}

/// 命中片段排成一行的几段：第一个命中词前面的字最多占 `room` 的三分之一，多了从前面裁掉换成 `…`，
/// 窄终端里也看得到命中词；后面放不下的由 [`clip`] 截掉。
pub(super) fn snippet_spans(
    s: &Snippet,
    room: usize,
    base: Style,
    hit: Style,
) -> Vec<Span<'static>> {
    let first = s.marks.first().map_or(0, |m| m.0);
    let lead_room = room / 3;
    let mut out = Vec::new();
    let mut at = 0;
    if width(&s.text[..first]) > lead_room {
        at = first;
        let mut used = 1;
        for (i, c) in s.text[..first].char_indices().rev() {
            used += width(c.encode_utf8(&mut [0; 4]));
            if used > lead_room {
                break;
            }
            at = i;
        }
        out.push(Span::styled("…", base));
    }
    for &(a, b) in &s.marks {
        if a > at {
            out.push(Span::styled(s.text[at..a].to_owned(), base));
        }
        out.push(Span::styled(s.text[a..b].to_owned(), hit));
        at = b;
    }
    if at < s.text.len() {
        out.push(Span::styled(s.text[at..].to_owned(), base));
    }
    out
}

/// 「⏎ 确定 · 留空恢复原名 · Esc 取消」这类按键说明：按键用强调色加粗（和底栏、帮助一样，看得出能按），
/// 说明用次要色；不以按键开头的一段（「留空恢复原名」）整段用暗色。
pub(super) fn key_hints(text: &str, t: &Theme, accent: Color) -> Vec<Span<'static>> {
    let is_key = |k: &str| {
        matches!(k, "⏎" | "Esc" | "Tab" | "⇧Tab" | "↑↓" | "→" | "!" | "⌃A")
            || (k.len() == 1 && k.bytes().all(|b| b.is_ascii_alphabetic()))
    };
    let mut out = Vec::new();
    for (i, seg) in text.split(" · ").enumerate() {
        if i > 0 {
            out.push(sp(" · ", fg(t.faint)));
        }
        match seg.split_once(' ') {
            Some((k, rest)) if is_key(k) => {
                out.push(sp(k.to_owned(), bold(accent)));
                out.push(sp(format!(" {rest}"), fg(t.muted)));
            }
            _ => out.push(sp(seg.to_owned(), fg(t.faint))),
        }
    }
    out
}

/// 对话行的状态符号在第几格。
const LIGHT_COL: usize = 5;
/// 对话行的标题（混着几个项目的组先是项目名）从第几格起。
const TITLE_COL: usize = 8;
/// 收起的组：序号、`▸` 各在第几格。
const NUMBER_COL: usize = 1;
const ARROW_COL: usize = 4;
/// 混着几个项目的组多出的项目名列，连后面空的两格一共这么宽；挤到不足 [`MIN_PROJECT_W`] 就不写。
const PROJECT_W: usize = 14;
const MIN_PROJECT_W: usize = 6;
/// 对话标题本身至少留这么多格（约 6 个汉字）。
const MIN_TITLE: usize = 12;
/// 写状态短词时标题至少还要有这么多格，不够就不画状态列（符号还在）。
const WORDS_MIN_TITLE: usize = 20;
/// 状态列的宽：最长的短词「等回复」。固定着，短词出现、消失时列不跳。
const STATUS_W: usize = 6;
/// 列和列之间、列和名字之间隔几格。
const GAP: usize = 2;

/// 一行右边写什么。
pub(super) struct Cells {
    /// 状态列左边贴着写的字，只占这一行的地方：没有状态列时收起的组的灯。
    aside: Vec<Span<'static>>,
    /// 状态列；`None` 是这一屏不画状态列（窄屏，或放不下短词）。
    status: Option<Vec<Span<'static>>>,
    time: Vec<Span<'static>>,
}

/// 右边的两列「状态」「最近」各多宽（0 是不画）。
pub(super) struct Table {
    status: usize,
    time: usize,
}

impl Table {
    pub(super) fn new(rows: &[Cells], row_width: usize) -> Table {
        let status = rows
            .iter()
            .filter_map(|c| c.status.as_deref())
            .map(line_width)
            .max()
            .map_or(0, |w| w.max(STATUS_W));
        let time = rows.iter().map(|c| line_width(&c.time)).max().unwrap_or(0);
        let mut table = Table {
            status,
            time: if time == 0 {
                0
            } else {
                time.max(width("最近"))
            },
        };
        if table.title_room(row_width) < MIN_TITLE {
            table.status = 0;
        }
        if table.title_room(row_width) < MIN_TITLE {
            table.time = 0;
        }
        table
    }

    /// 名字写到第几格为止（右边是各列和它们前面的间隔，最右留一格）。
    fn end(&self, row_width: usize) -> usize {
        let used: usize = [self.status, self.time]
            .into_iter()
            .filter(|&w| w > 0)
            .map(|w| w + GAP)
            .sum();
        row_width.saturating_sub(1 + used)
    }

    fn title_room(&self, row_width: usize) -> usize {
        self.end(row_width).saturating_sub(TITLE_COL)
    }

    /// 画这一行的两列（状态靠左对齐在它那一列，时间靠右），返回 [`Table::end`]。
    fn render(
        &self,
        buf: &mut Buffer,
        area: Rect,
        status: Vec<Span<'static>>,
        time: Vec<Span<'static>>,
    ) -> usize {
        let mut right = usize::from(area.width).saturating_sub(1);
        if self.time > 0 {
            let w = line_width(&time).min(right);
            put(buf, area, right - w, time, w);
            right = right.saturating_sub(self.time + GAP);
        }
        if self.status > 0 {
            let col = right.saturating_sub(self.status);
            put(buf, area, col, status, self.status);
        }
        self.end(usize::from(area.width))
    }
}

/// 表头：左边写这一栏是什么，右边各列的名字对着下面的列。
pub(super) fn list_head(buf: &mut Buffer, area: Rect, label: &str, table: &Table, t: &Theme) {
    if area.height == 0 {
        return;
    }
    let head = |s: &str| vec![sp(s.to_owned(), fg(t.faint))];
    let end = table.render(buf, area, head("状态"), head("最近"));
    // 和收起的组的 `▸` 对齐。
    let room = end.saturating_sub(ARROW_COL);
    put(buf, area, ARROW_COL, head(label), room);
}

/// 窄屏（只有列表、没有预览）：对话行只留符号、标题、缩写的时间。画之前 `draw` 已经记下预览区。
fn narrow(app: &App) -> bool {
    app.areas.preview.width == 0
}

/// 「最近」列的时间。
fn when(app: &App, at: SystemTime, t: &Theme) -> Vec<Span<'static>> {
    let text = if narrow(app) {
        ago_short(at, app.now)
    } else {
        ago(at, app.now)
    };
    vec![sp(text, fg(t.faint))]
}

/// 组标题右边的列，只有收起的组有：组里自己的对话在跑几条（转圈）、有没有等你回复的（◆）、
/// 别处在用几条（柔绿点），和最近一条的时间（展开着第一条对话就写着时间）。
fn group_cells(app: &App, g: &Group, t: &Theme, words: bool) -> Cells {
    let l = app.list();
    let mut lights = Vec::new();
    let mut time = Vec::new();
    if app.folds.is_collapsed(&g.key) {
        let mut add = |text: String, color: Color| {
            if !lights.is_empty() {
                lights.push(sp(" ", Style::default()));
            }
            lights.push(sp(text, fg(color)));
        };
        let count = |s: SessionState| {
            g.items
                .iter()
                .filter(|&&i| app.state_of(&l.entries[i].session.id) == s)
                .count()
        };
        let (running, waiting) = (count(SessionState::Running), count(SessionState::Waiting));
        if running > 0 {
            add(
                format!("{} {running}", SPIN_MARK),
                t.state(SessionState::Running),
            );
        }
        if waiting > 0 {
            add("◆".to_owned(), t.state(SessionState::Waiting));
        }
        let elsewhere = g
            .items
            .iter()
            .filter(|&&i| app.elsewhere(&l.entries[i]))
            .count();
        if elsewhere > 0 {
            add(format!("● {elsewhere}"), t.elsewhere());
        }
        time = newest(app, g).map_or_else(Vec::new, |n| when(app, n, t));
    }
    if words && !narrow(app) {
        Cells {
            aside: Vec::new(),
            status: Some(lights),
            time,
        }
    } else {
        Cells {
            aside: lights,
            status: None,
            time,
        }
    }
}

/// 对话那一行右边的列：`words` 时状态列写短词（[`status_word`]），然后是最近时间。
pub(super) fn item_cells(app: &App, e: &Entry, t: &Theme, words: bool) -> Cells {
    Cells {
        aside: Vec::new(),
        status: (words && !narrow(app)).then(|| status_word(app, e, t).into_iter().collect()),
        time: when(app, e.session.last_active, t),
    }
}

/// 状态列的短词：「别处」「在跑」「等回复」「待读」「失败」，停着的不写。先后和状态符号（[`light`]）一样；
/// 短词不跟着灯慢闪，扫一眼这一列时字一直在。
fn status_word(app: &App, e: &Entry, t: &Theme) -> Option<Span<'static>> {
    if app.elsewhere_busy(e) || app.elsewhere(e) {
        return Some(sp("别处", fg(t.elsewhere())));
    }
    if app.failed(e) {
        return Some(sp("失败", fg(t.alert())));
    }
    let s = app.state_of(&e.session.id);
    let color = t.state(s);
    match s {
        SessionState::Running => Some(sp("在跑", fg(color))),
        SessionState::Waiting => Some(sp("等回复", bold(color))),
        SessionState::Done => Some(sp("待读", fg(color))),
        SessionState::Stopped => None,
    }
}

/// 一组对话行的列和列宽：先试状态列写短词（[`item_cells`] 的 `words`），标题剩不到
/// [`WORDS_MIN_TITLE`] 格就不画状态列。`cells(words)` 给出所有行。
pub(super) fn item_table(width: usize, cells: impl Fn(bool) -> Vec<Cells>) -> (Table, Vec<Cells>) {
    let long = cells(true);
    let table = Table::new(&long, width);
    if table.status > 0 && table.title_room(width) >= WORDS_MIN_TITLE {
        return (table, long);
    }
    let short = cells(false);
    (Table::new(&short, width), short)
}

pub(super) fn select_bg(buf: &mut Buffer, area: Rect, selected: bool, t: &Theme, accent: Color) {
    row_bg(buf, area, selected, None, t, accent);
}

/// 组标题后面的条数：「3 条」「3 条 · 后台 2」，后台里有在跑的再跟上转圈和个数。
/// 只有后台对话的组不写「0 条」。
fn group_tail(app: &App, g: &Group, t: &Theme) -> Vec<Span<'static>> {
    let (background, running) = background_counts(app, g);
    let mut parts = Vec::new();
    if !g.items.is_empty() {
        parts.push(format!("{} 条", g.items.len()));
    }
    if background > 0 {
        parts.push(format!("后台 {background}"));
    }
    if parts.is_empty() {
        return Vec::new();
    }
    let mut out = vec![sp(parts.join(" · "), fg(t.faint))];
    if running > 0 {
        out.push(sp(
            format!(" {SPIN_MARK} "),
            fg(t.state(SessionState::Running)),
        ));
        out.push(sp(running.to_string(), fg(t.text)));
    }
    out
}

/// 组标题：展开的画成刻度线，收起的写成「序号 ▸ 名字  N 条」、时间靠右。
#[allow(clippy::too_many_arguments)]
fn header(
    buf: &mut Buffer,
    area: Rect,
    app: &App,
    gi: usize,
    selected: bool,
    table: &Table,
    cells: Cells,
    t: &Theme,
    accent: Color,
) {
    let l = app.list();
    let g = &l.groups[gi];
    let collapsed = app.folds.is_collapsed(&g.key);
    // 收起的组里有对话刚停下来：组标题替它亮（取最新的那条）。
    let flash = collapsed
        .then(|| {
            g.items
                .iter()
                .filter_map(|&i| app.flash(&l.entries[i].session.id))
                .max_by(|a, b| a.0.total_cmp(&b.0))
        })
        .flatten();
    // 钉住的组标题画在别的行上面，先清成列表底色。
    fill(buf, area.intersection(buf.area), t.base);
    row_bg(buf, area, selected, flash, t, accent);
    let interrupted = g.key == GroupKey::Interrupted;
    let waiting = t.state(SessionState::Waiting);
    // 序号是按键（1–9 跳到这一组），用强调色；被中断组这个位置画 `‖`。
    let mark = match g.number {
        Some(n) => Some(sp(n.to_string(), bold(accent))),
        None => interrupted.then(|| sp("‖", bold(waiting))),
    };
    let label_style = match g.key {
        _ if interrupted => bold(waiting),
        _ if !collapsed || selected => bold(t.title),
        GroupKey::Project(_) => bold(t.text),
        // 置顶、折叠组这些不是项目：收起时用次要色、不加粗。
        _ => fg(t.muted),
    };
    let label = sp(g.label.clone(), label_style);
    let tail = group_tail(app, g, t);
    let hint = g.hint.as_ref().map(|h| sp(format!("  {h}"), fg(t.faint)));
    let w = usize::from(area.width);
    if !collapsed {
        let mut left = Vec::new();
        if let Some(mark) = mark {
            left.extend([mark, sp("  ", Style::default())]);
        }
        left.push(label);
        // 被中断组的线用等你的黄，尾巴写怎么全部接着做，不写条数。
        let (right, line) = match &g.hint {
            Some(h) if interrupted => (vec![sp(h.clone(), fg(t.muted))], t.rule_interrupted()),
            _ => {
                left.extend(hint);
                (tail, t.rule(accent))
            }
        };
        // 两边各空一格：选中时左边那道细条不盖住线头。
        let rule = w.saturating_sub(2);
        let spans = rule_line(rule as u16, left, right, line).spans;
        put(buf, area, 1, spans, rule);
        return;
    }
    let mut end = table.render(buf, area, cells.status.unwrap_or_default(), cells.time);
    if !cells.aside.is_empty() {
        let aside = line_width(&cells.aside).min(end.saturating_sub(ARROW_COL));
        put(buf, area, end - aside, cells.aside, aside);
        end = end.saturating_sub(aside + GAP);
    }
    if let Some(mark) = mark {
        put(buf, area, NUMBER_COL, vec![mark], 1);
    }
    let mut left = vec![sp("▸ ", fg(t.faint)), label];
    left.extend(hint);
    if !tail.is_empty() {
        left.push(sp("  ", Style::default()));
        left.extend(tail);
    }
    put(buf, area, ARROW_COL, left, end.saturating_sub(ARROW_COL));
}

/// 组里显示出来的对话最近一条的时间。
pub(super) fn newest(app: &App, g: &Group) -> Option<SystemTime> {
    let l = app.list();
    g.items
        .iter()
        .map(|&i| l.entries[i].session.last_active)
        .max()
}

/// 预览区里的一句：「另有 N 条后台，其中 M 条在跑」；没有就是空的。
pub(super) fn background_notes(app: &App, g: &Group) -> Option<String> {
    match background_counts(app, g) {
        (0, _) => None,
        (n, 0) => Some(format!("另有 {n} 条后台")),
        (n, running) => Some(format!("另有 {n} 条后台，其中 {running} 条在跑")),
    }
}

/// 组里藏起来的自动运行对话：一共几条、其中几条在跑。
fn background_counts(app: &App, g: &Group) -> (usize, usize) {
    let l = app.list();
    let running = g
        .background
        .iter()
        .filter(|&&i| app.background_busy(&l.entries[i]))
        .count();
    (g.background.len(), running)
}

/// 对话那一行除了标题还标什么。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tag {
    None,
    /// 标题前面一列项目名（混着几个项目的组、搜索结果）。
    Project,
    /// 项目名前面再加那家的标记（汇总里三家混在一起）。
    VendorAndProject,
}

/// 自动继续过的对话行标题后的那句。
const AUTO_CONTINUED: &str = "已自动继续";

/// 对话行里除了符号、标题、状态、时间以外的小字；窄屏一样都不写。
#[derive(Default)]
struct Extras {
    /// 同一家有几个账号时，这条是哪个账号的（只有一个账号不写）。
    account: Option<String>,
    /// 撞额度到点自动继续过：主人回来一眼看到是会话台替他发的「继续」。
    continued: Option<&'static str>,
    /// Claude 删掉了原文件、只剩会话台的备份：回车接不上之前先看到。
    backup_only: Option<&'static str>,
    /// 计划进度「2/5」，写在状态列左边。
    plan: Vec<Span<'static>>,
    /// 上下文用到 80% 起才写，也在状态列左边。
    context: Option<Span<'static>>,
}

impl Extras {
    fn new(app: &App, e: &Entry, t: &Theme) -> Extras {
        Extras {
            account: app.account_label(&e.session).map(|a| truncate(a, 10)),
            continued: e.note.continued.is_some().then_some(AUTO_CONTINUED),
            backup_only: App::backup_only(e).then_some(BACKUP_ONLY),
            plan: activity::plan_cell(app, e, t),
            context: app
                .context_of(e)
                .filter(|c| c.percent >= QUOTA_WARN)
                .map(|c| context_span(c, t, t.muted)),
        }
    }

    /// 一共占几格（每段前面或后面空两格）。
    fn width(&self) -> usize {
        let part = |w: usize| if w == 0 { 0 } else { w + GAP };
        part(self.account.as_deref().map_or(0, width))
            + part(self.continued.map_or(0, width))
            + part(self.backup_only.map_or(0, width))
            + part(line_width(&self.plan))
            + part(self.context.as_ref().map_or(0, Span::width))
    }

    /// 标题剩不到 [`MIN_TITLE`] 格时整段收，不留半截：先收账号，再依次收计划进度、「已自动继续」、
    /// 快满的上下文，「只剩备份」最后收。
    fn fit(&mut self, room: usize) {
        let short = |x: &Extras| room.saturating_sub(x.width()) < MIN_TITLE;
        if short(self) {
            self.account = None;
        }
        if short(self) {
            self.plan.clear();
        }
        if short(self) {
            self.continued = None;
        }
        if short(self) {
            self.context = None;
        }
        if short(self) {
            self.backup_only = None;
        }
    }

    /// 拿走状态列左边那一段：计划进度、上下文。
    fn take_aside(&mut self) -> Vec<Span<'static>> {
        let mut out = std::mem::take(&mut self.plan);
        if let Some(c) = self.context.take() {
            if !out.is_empty() {
                out.push(sp("  ", Style::default()));
            }
            out.push(c);
        }
        out
    }
}

/// 对话那一行：状态符号在第 [`LIGHT_COL`] 格，然后是（汇总里的那家标记、混合组的项目名、）标题，
/// 右边是状态短词和时间。返回标题从第几格起，下面的动态、命中片段和它对齐。
#[allow(clippy::too_many_arguments)]
pub(super) fn item(
    buf: &mut Buffer,
    area: Rect,
    app: &App,
    e: &Entry,
    tag: Tag,
    selected: bool,
    table: &Table,
    cells: Cells,
    t: &Theme,
    accent: Color,
) -> usize {
    row_bg(buf, area, selected, app.flash(&e.session.id), t, accent);
    let (glyph, _, color) = light(app, e, t, t.state(SessionState::Stopped));
    let glyph = vec![sp(glyph.to_string(), bold(color))];
    put(buf, area, LIGHT_COL, glyph, 1);
    let mut end = table.render(buf, area, cells.status.unwrap_or_default(), cells.time);
    let narrow = narrow(app);
    let mut col = TITLE_COL;
    if tag == Tag::VendorAndProject {
        let v = e.session.vendor;
        let mark = vec![sp(v.mark().to_string(), fg(t.accent(v)))];
        put(buf, area, col, mark, 1);
        col += 2;
    }
    if tag != Tag::None && !narrow {
        let w = PROJECT_W.min(end.saturating_sub(col + MIN_TITLE));
        if w >= MIN_PROJECT_W {
            let name = truncate(&app.project_label(&e.session.cwd), w - GAP);
            put(buf, area, col, vec![sp(name, fg(t.faint))], w - GAP);
            col += w;
        }
    }
    let mut extras = if narrow {
        Extras::default()
    } else {
        Extras::new(app, e, t)
    };
    extras.fit(end.saturating_sub(col));
    let aside = extras.take_aside();
    if !aside.is_empty() {
        let w = line_width(&aside).min(end.saturating_sub(col));
        put(buf, area, end - w, aside, w);
        end = end.saturating_sub(w + GAP);
    }
    // 留下的小字写全，剩下的都给标题（[`Extras::fit`] 保证至少 MIN_TITLE 格）。
    let room = end.saturating_sub(col);
    let title_style = if selected { bold(t.title) } else { fg(t.text) };
    let title = truncate(e.title(), room.saturating_sub(extras.width()));
    let mut left = vec![sp(title, title_style)];
    if let Some(a) = extras.account {
        left.push(sp(format!("  {a}"), fg(t.faint)));
    }
    if let Some(c) = extras.continued {
        left.push(sp(format!("  {c}"), fg(t.muted)));
    }
    if let Some(b) = extras.backup_only {
        left.push(sp(format!("  {b}"), fg(t.state(SessionState::Waiting))));
    }
    put(buf, area, col, left, room);
    col
}
