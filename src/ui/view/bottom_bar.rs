//! 底栏：按键提示、输入和确认。

use super::list::key_hints;
use super::*;
use crate::ui::keys::KeyHelp;

pub(super) fn bottom_bar(buf: &mut Buffer, area: Rect, app: &mut App, t: &Theme, accent: Color) {
    fill(buf, area, t.bar);
    app.areas.background = Rect::default();
    app.areas.path = Rect::default();
    let inner = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        ..area
    };
    let cursor = sp("▏", fg(accent));
    if let Some(p) = &app.prompt {
        let (left, right) = match p {
            Prompt::Rename { text, .. } => (
                vec![
                    sp("改名  ", fg(t.muted)),
                    sp(text.clone(), fg(t.title)),
                    cursor,
                ],
                "⏎ 确定 · 留空恢复原名 · Esc 取消",
            ),
            Prompt::NewDir { vendor, picker } => {
                let w = usize::from(inner.width);
                let (label, hints) = new_dir_texts(*vendor, width(&picker.text), w);
                let mut left = vec![
                    sp(label, fg(t.muted)),
                    sp(picker.text.clone(), fg(t.title)),
                    cursor,
                ];
                // 没选候选时写出 ⏎ 会去哪（只输名字是 projects_root 下面）；要新建的候选里「＋ 新建」那行写了，
                // 这里不重复。窄了截中间，太短就不写。
                if picker.picked.is_none()
                    && picker.new_row.is_none()
                    && let Some(dir) = picker.target(&app.projects_root(), &app.launch_dir)
                {
                    const TO: &str = "  → ";
                    const MIN_DIR: usize = 8;
                    let gap = if hints.is_empty() { 0 } else { 2 };
                    let used = line_width(&left) + width(TO) + gap + width(hints);
                    let dir = tilde(&dir, &app.home);
                    let room = w.saturating_sub(used);
                    if room >= width(&dir).min(MIN_DIR) {
                        left.push(sp(
                            format!("{TO}{}", truncate_middle(&dir, room)),
                            fg(t.faint),
                        ));
                    }
                }
                (left, hints)
            }
            Prompt::ConfirmCreate { dir, .. } => (
                vec![sp(
                    format!("新建目录 {}？", tilde(dir, &app.home)),
                    fg(t.state(SessionState::Waiting)),
                )],
                "⏎ 确认 · Esc 取消",
            ),
            Prompt::RenameProject { text, .. } => (
                vec![
                    sp("项目显示名  ", fg(t.muted)),
                    sp(text.clone(), fg(t.title)),
                    cursor,
                ],
                "⏎ 确定 · 留空恢复目录名 · 不动文件夹 · Esc 取消",
            ),
            Prompt::ConfirmKill { title, .. } => (
                vec![sp(
                    format!("结束「{}」的后台进程？", truncate(title, 30)),
                    fg(t.state(SessionState::Waiting)),
                )],
                "y 确定 · 其他键取消",
            ),
            Prompt::ConfirmOpen { .. } => (
                vec![sp(
                    "这条正在别处运行，再开会两边同时写",
                    fg(t.state(SessionState::Waiting)),
                )],
                "⏎ 仍然打开 · Esc 取消",
            ),
        };
        row(buf, inner, left, key_hints(right, t, accent));
        return;
    }
    if let Some(r) = &app.reader {
        r.bottom(buf, inner, app.status.as_deref(), t);
        return;
    }
    if app.board.is_some() {
        let entries = app.board_entries();
        let waiting = entries
            .iter()
            .filter(|e| app.state_of(&e.session.id) != SessionState::Running)
            .count();
        let running = entries.len() - waiting;
        let left = vec![
            sp("s ", bold(accent)),
            sp(format!("待处理 {waiting} · 在跑 {running}"), fg(t.title)),
        ];
        // 只给现在按了有用的键：空汇总只能返回，没有待处理的就不给 `!`。
        let keys = match (entries.len(), waiting) {
            (0, _) => "Esc 返回",
            (_, 0) => "⏎ 打开 · Esc 返回",
            _ => "⏎ 打开 · ! 下一条待处理 · Esc 返回",
        };
        let right = match &app.status {
            Some(s) => vec![sp(s.clone(), fg(t.text))],
            None => key_hints(keys, t, accent),
        };
        row(buf, inner, left, right);
        return;
    }
    if let Some(s) = &app.search {
        let left = vec![
            sp("/ ", bold(accent)),
            sp(s.query.clone(), fg(t.title)),
            cursor,
        ];
        let scope = if s.all { "各家" } else { app.vendor.name() };
        let count = if s.query.is_empty() {
            format!("在 {scope} 搜标题和正文")
        } else {
            format!("{scope} {} 条", s.hits.len())
        };
        let toggle = if s.all {
            format!("⌃A 只搜 {}", app.vendor.name())
        } else {
            "⌃A 搜各家".to_owned()
        };
        let mut right = vec![sp(format!("{count} · "), fg(t.faint))];
        right.extend(key_hints(
            &format!("⏎ 打开 · → 看全文 · {toggle} · Esc 返回"),
            t,
            accent,
        ));
        row(buf, inner, left, right);
        return;
    }
    if area.width < MIN_SPLIT_WIDTH {
        // 窄屏（手机 SSH）只留 4 个键；有提示语时照样放右边。
        let left = key_spans(&narrow_keys(app.selected_kind()), 4, t, accent);
        let right = app.status.iter().map(|s| sp(s.clone(), fg(t.text)));
        row(buf, inner, left, right.collect());
        return;
    }
    list_bar(buf, inner, app, t, accent);
}

/// 窄屏的 4 个键：⏎ 的叫法跟着选中项走；列表空着时换成能新建的那几个。
fn narrow_keys(sel: keys::Selected) -> Vec<KeyHelp> {
    let help = |keys, label| KeyHelp { keys, label };
    let mut all = keys::bar(sel);
    if sel == keys::Selected::Nothing {
        all.truncate(3);
    } else {
        all.truncate(1);
        all.extend([help("v", "全文"), help("/", "搜索")]);
    }
    all.push(help("?", "更多"));
    all
}

/// 按键字用这家的强调色（能按的东西一个颜色），说明用次要色，键和键之间空 `gap` 格。
fn key_spans(keys: &[KeyHelp], gap: usize, t: &Theme, accent: Color) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            out.push(sp(" ".repeat(gap), Style::default()));
        }
        out.push(sp(k.keys, bold(accent)));
        out.push(sp(format!(" {}", k.label), fg(t.muted)));
    }
    out
}

/// 维护说明（不用马上处理的），全写和短写；后台是旧版比有新版要紧，两条只放一条。
fn maintenance_note(app: &App) -> Option<[String; 2]> {
    let old = app.old_host.as_ref().map(HashSet::len).filter(|&n| n > 0);
    if let Some(n) = old {
        let full = format!("后台是旧版，{n} 条对话结束后自动换新");
        return Some([full, "后台是旧版".to_owned()]);
    }
    let v = app.new_version.as_ref();
    v.filter(|_| app.config.check_updates)
        .map(|v| [format!("有新版 {v} · ai update"), format!("有新版 {v}")])
}

/// 往右边接一段（前面自动加间隔），返回它从第几格起、多宽。
fn push(right: &mut Vec<Span<'static>>, s: Span<'static>, t: &Theme) -> (usize, usize) {
    if !right.is_empty() {
        right.push(sp(SEP, fg(t.faint)));
    }
    let at = line_width(right);
    let w = width(&s.content);
    right.push(s);
    (at, w)
}

/// 路径挤不下时最少留几格。
const MIN_PATH: usize = 16;
/// 路径前面的字：说明这是选中项的目录，不是会话台自己在哪。
const PATH_LABEL: &str = "路径：";
/// 右边几段之间。
const SEP: &str = " · ";

/// 列表页的底栏：左边常用键；右边「后台 N 在跑」、维护说明、选中项的路径。
fn list_bar(buf: &mut Buffer, inner: Rect, app: &mut App, t: &Theme, accent: Color) {
    let total = usize::from(inner.width);
    // 常驻的「后台 M 在跑」，单击等同 b。
    let running = app.background_running();
    let background = (running > 0).then(|| format!("{SPIN_MARK} 后台 {running} 在跑"));
    // 有提示语时它占路径和维护说明的位置。
    let status = app.status.clone();
    // 选中的对话或项目组所在的目录，单击在访达里打开。
    let path = match status {
        Some(_) => None,
        None => app.selected_dir().map(|d| tilde(&d, &app.home)),
    };
    let note = maintenance_note(app).filter(|_| status.is_none());

    // 右边除了路径正文以外的宽度，加上路径至少要的。
    let right_w = |note: Option<&str>| {
        let parts = [
            background.as_deref().map(width),
            note.map(width),
            status.as_deref().map(width),
            path.as_deref()
                .map(|p| width(PATH_LABEL) + width(p).min(MIN_PATH)),
        ];
        let n = parts.iter().flatten().count();
        parts.iter().flatten().sum::<usize>() + width(SEP) * n.saturating_sub(1)
    };
    let mut keys = keys::bar(app.selected_kind());
    let fits = |keys: &[KeyHelp], gap: usize, note: Option<&str>| {
        let rw = right_w(note);
        line_width(&key_spans(keys, gap, t, accent)) + if rw > 0 { 2 + rw } else { 0 } <= total
    };
    // 放不下依次：键之间收成两格 → 维护说明写短 → 不写 → 从后往前少写几个键（⏎ 和 ? 一直在）。
    let notes = note.iter().flatten().map(|n| Some(n.as_str()));
    let (note, mut gap) = notes
        .chain([None])
        .flat_map(|n| [(n, 4), (n, 2)])
        .find(|&(n, gap)| fits(&keys, gap, n))
        .unwrap_or((None, 2));
    while keys.len() > 2 && !fits(&keys, gap, note) {
        keys.remove(keys.len() - 2);
    }
    // 少写了键，空出来的地方还给键之间的空。
    if fits(&keys, 4, note) {
        gap = 4;
    }
    let left = key_spans(&keys, gap, t, accent);

    let mut right: Vec<Span<'static>> = Vec::new();
    let background = background.map(|b| {
        let style = fg(t.state(SessionState::Running));
        push(&mut right, sp(b, style), t)
    });
    if let Some(n) = note {
        push(&mut right, sp(n.to_owned(), fg(t.faint)), t);
    }
    if let Some(s) = &status {
        push(&mut right, sp(s.clone(), fg(t.text)), t);
    }
    let path = path.map(|p| {
        push(&mut right, sp(PATH_LABEL, fg(t.faint)), t);
        // 和左边隔两格，放不下截掉中间（左边的按键让位）。只有路径本身带下划线、可点。
        let at = line_width(&right);
        let room = total
            .saturating_sub(line_width(&left) + 2 + at)
            .max(MIN_PATH);
        let p = truncate_middle(&p, room);
        let w = width(&p);
        right.push(sp(p, fg(t.faint).add_modifier(Modifier::UNDERLINED)));
        (at, w)
    });
    // 右边比整行还宽时 `row` 从行首画起、截掉尾巴，点击区跟着收。
    let start = inner.x + (total - line_width(&right).min(total)) as u16;
    let area = |(at, w): (usize, usize)| {
        let r = Rect {
            x: start + at as u16,
            width: w as u16,
            ..inner
        };
        r.intersection(inner)
    };
    app.areas.background = background.map(area).unwrap_or_default();
    app.areas.path = path.map(area).unwrap_or_default();
    row(buf, inner, left, right);
}

/// 目录输入框的按键。
const NEW_DIR_KEYS: &str = "Tab 补全 · ↑↓ 选 · ⏎ 确定 · Esc 取消";

/// 目录输入框的提示语和右边的按键：输入的字要看得到，放不下时先去掉开哪家，再把按键整行挪到输入框上面
/// （这里是空的，见 [`new_dir_keys_above`]），最后去掉提示语。按给输入留 [`INPUT_ROOM`] 格挑，
/// 打字时提示语不来回换。
fn new_dir_texts(vendor: Vendor, text: usize, w: usize) -> (String, &'static str) {
    const INPUT_ROOM: usize = 24;
    const SHORT: &str = "新项目名或目录  ";
    let long = format!("新项目名或目录，开 {} 对话  ", vendor.name());
    // 光标一格，和右边的按键隔两格。
    let fits = |label: &str, input: usize, hints: &str| {
        let gap = if hints.is_empty() { 0 } else { 2 };
        width(label) + input + 1 + gap + width(hints) <= w
    };
    let room = text.max(INPUT_ROOM);
    for label in [long.as_str(), SHORT] {
        if fits(label, room, NEW_DIR_KEYS) {
            return (label.to_owned(), NEW_DIR_KEYS);
        }
    }
    let label = if fits(SHORT, text, "") { SHORT } else { "" };
    (label.to_owned(), "")
}

/// 底栏（`bar`）放不下按键时，目录候选（和 `list` 一样宽）最下面一行写的按键；底栏放得下、或那行也放不下时是空的。
pub(super) fn new_dir_keys_above(
    vendor: Vendor,
    text: &str,
    bar: Rect,
    list: Rect,
) -> &'static str {
    let inner = |r: Rect| usize::from(r.width.saturating_sub(2));
    let (_, in_bar) = new_dir_texts(vendor, width(text), inner(bar));
    if !in_bar.is_empty() {
        return "";
    }
    [NEW_DIR_KEYS, "⏎ 确定 · Esc 取消"]
        .into_iter()
        .find(|k| width(k) <= inner(list))
        .unwrap_or_default()
}
