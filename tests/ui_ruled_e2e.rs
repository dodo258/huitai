//! 刻度线样式端到端：50 列窄屏（手机 SSH）整屏只有列表。不分预览；对话行只有符号、标题、缩写时间；
//! 刻度线画满整宽；顶栏只留当前这家；底栏正好 4 个键。

mod ui_support;

use huitai::core::Vendor;
use huitai::ui::Theme;
use huitai::ui::text::width;
use ratatui::style::Modifier;

use ui_support::*;

const W: u16 = 50;
const H: u16 = 24;

#[test]
fn narrow_50_columns_is_list_only() {
    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    // 预览已经读到了也不画。
    load_preview(&mut app);
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    let lines: Vec<&str> = text.lines().collect();

    // 只有列表：列表占满整宽，预览一格都不占，预览里的消息一句都不画。
    assert_eq!(app.areas.list.width, W, "{text}");
    assert!(app.areas.preview.is_empty(), "{:?}", app.areas.preview);
    assert!(!text.contains("找到了") && !text.contains("你  "), "{text}");

    // 顶栏：只有当前这家（‹ › 和第几家），不写「会话台」和别家。
    assert!(lines[0].starts_with(" ‹  ✻ Claude  › 1/8"), "{}", lines[0]);
    assert!(!lines[0].contains("会话台") && !lines[0].contains("Codex"));

    // 展开的组标题是刻度线，画满整宽（两边各空一格给选中细条）。
    let rule = lines
        .iter()
        .find(|l| l.contains("── 1  shop"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(rule.starts_with(" ── 1  shop"), "{rule}");
    assert_eq!(width(rule), usize::from(W - 1), "{rule}");
    assert!(rule.ends_with(" ──"), "{rule}");

    // 对话行：符号在第 5 格，然后标题，时间缩写靠右；没有状态短词、上下文、「分钟前」。
    for (title, time) in [
        ("购物车结算按钮点了没反应", "3分"),
        ("把优惠券接口换成新版", "26分"),
        ("结算页首屏加载慢，查一下原因", "1天"),
    ] {
        let (y, line) = lines
            .iter()
            .enumerate()
            .find(|(_, l)| l.contains(title))
            .unwrap_or_else(|| panic!("没有 {title}：{text}"));
        assert!(line.ends_with(time), "{line}");
        assert!(
            !line.contains("在跑") && !line.contains("待读") && !line.contains("上下文"),
            "{line}"
        );
        assert_ne!(buf[(5, y as u16)].symbol(), " ", "{line}");
    }
    // 收起的组也写缩写；整屏没有「前」「昨天」这种长写法。
    assert!(
        lines
            .iter()
            .any(|l| l.contains("▸ blog") && l.ends_with("1时"))
    );
    assert!(!text.contains('前') && !text.contains("昨天"), "{text}");

    // 底栏正好 4 个键：⏎ 接着聊（选中在跑的写「回到它」）、v 全文、/ 搜索、? 更多，按键强调色加粗。
    let y = H - 1;
    assert_eq!(
        lines[usize::from(y)],
        " ⏎ 回到它    v 全文    / 搜索    ? 更多"
    );
    let accent = t.accent(Vendor::Claude);
    let keys: Vec<&str> = (0..W)
        .map(|x| &buf[(x, y)])
        .filter(|c| c.fg == accent && c.modifier.contains(Modifier::BOLD))
        .map(|c| c.symbol())
        .collect();
    assert_eq!(keys, ["⏎", "v", "/", "?"]);

    assert_snapshot("narrow-50", &text);
}
