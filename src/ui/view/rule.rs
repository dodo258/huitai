//! 刻度线：展开的组标题、浮层分组标题画成的那根横线，整套界面唯一的标志性元素。

use super::*;

/// 画一行刻度线，总宽正好 `width`：
/// - `right` 非空：`── ` + left + ` ` + `─`×n + ` ` + right + ` ──`（n 至少 1）；
/// - `right` 为空：`── ` + left + ` ` + `─` 填到行尾。
///
/// 线段颜色是 `line`，不设底色（底色由底下那一格决定，选中时是选中底色）。
/// 宽度不够时先截 `left`（带省略号），截到放不下 `right` 就不写 `right`；再窄至少留 `── `。中文按两格算。
pub(super) fn rule_line(
    width: u16,
    left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    line: Color,
) -> Line<'static> {
    let w = usize::from(width);
    let dash = |n: usize| sp("─".repeat(n), fg(line));
    if w < 5 {
        // 连 `── ` 加一格名字和一格线都放不下：只画线头。
        let mut head = "── ".chars().take(w).collect::<String>();
        head.push_str(&"─".repeat(w.saturating_sub(3)));
        return Line::from(sp(head, fg(line)));
    }
    let rw = line_width(&right);
    let mut out = vec![dash(2), sp(" ", fg(line))];
    // 有右边：线头 3 + 名字后的空格 1 + 线至少 1 + 空格 1 + 右边 + 空格和线尾 3，名字至少还要留一格。
    if rw > 0 && w > rw + 9 {
        let left = clip(left, w - rw - 9);
        let n = w - rw - 8 - line_width(&left);
        out.extend(left);
        out.push(sp(" ", fg(line)));
        out.push(dash(n));
        out.push(sp(" ", fg(line)));
        out.extend(right);
        out.push(sp(" ", fg(line)));
        out.push(dash(2));
        return Line::from(out);
    }
    let left = clip(left, w - 5);
    let n = w - 4 - line_width(&left);
    out.extend(left);
    out.push(sp(" ", fg(line)));
    out.push(dash(n));
    Line::from(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: Color = Color::Rgb(1, 2, 3);

    fn text(l: &Line) -> String {
        l.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn total(l: &Line) -> usize {
        line_width(&l.spans)
    }

    fn name(s: &str) -> Vec<Span<'static>> {
        vec![sp(s.to_owned(), Style::default())]
    }

    #[test]
    fn fills_exact_width_with_right_part() {
        let l = rule_line(30, name("1  demo"), name("3 条"), LINE);
        assert_eq!(total(&l), 30);
        let t = text(&l);
        assert!(t.starts_with("── 1  demo ─"), "{t}");
        assert!(t.ends_with("─ 3 条 ──"), "{t}");
        // 线段是刻度线色，名字和尾巴保持调用方给的样式。
        for s in &l.spans {
            if s.content.contains('─') {
                assert_eq!(s.style.fg, Some(LINE));
            }
        }
        assert!(
            l.spans
                .iter()
                .any(|s| s.content == "1  demo" && s.style.fg.is_none())
        );
    }

    #[test]
    fn counts_chinese_as_two_cells() {
        for w in [20, 31, 74] {
            let l = rule_line(w, name("‖  被中断"), name("⇧R 全部接着做"), LINE);
            assert_eq!(total(&l), usize::from(w), "{w}：{}", text(&l));
        }
    }

    #[test]
    fn without_right_fills_to_the_end() {
        let l = rule_line(16, name("找"), vec![], LINE);
        assert_eq!(text(&l), "── 找 ──────────");
        assert_eq!(total(&l), 16);
    }

    #[test]
    fn narrow_cuts_left_first_then_drops_right() {
        // 放得下右边：名字截短，右边留着。
        let l = rule_line(20, name("一个很长很长的项目名"), name("3 条"), LINE);
        assert_eq!(total(&l), 20);
        let t = text(&l);
        assert!(t.contains('…') && t.ends_with("3 条 ──"), "{t}");
        // 右边放不下：只留名字和线。
        let l = rule_line(12, name("demo"), name("12 条 · 后台 3"), LINE);
        assert_eq!(total(&l), 12);
        assert_eq!(text(&l), "── demo ────");
        // 极窄：每种宽度都正好填满，至少留线头。
        for w in 0..12 {
            let l = rule_line(w, name("项目名"), name("3 条"), LINE);
            assert_eq!(total(&l), usize::from(w), "{w}：{}", text(&l));
            if w >= 3 {
                assert!(text(&l).starts_with("── "), "{w}：{}", text(&l));
            }
        }
    }
}
