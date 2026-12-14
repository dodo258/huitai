//! 会话台界面快照：三家标签、空列表、搜索、帮助页、窄终端。TestBackend 渲染，和 tests/ui_snapshots/ 比对；
//! 颜色另外按格检查（强调色随厂商切换、选中行淡底加细条、底色分区）。

mod ui_support;

use huitai::core::{Config, SessionId, Vendor};
use huitai::index::{Hit, Snippet};
use huitai::ui::{App, Theme};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;
use std::path::PathBuf;

use ui_support::*;

const W: u16 = 120;
const H: u16 = 30;

fn row_text(buf: &ratatui::buffer::Buffer, y: u16) -> String {
    dump(buf)
        .lines()
        .nth(usize::from(y))
        .unwrap_or_default()
        .to_owned()
}

/// 写着 `s` 的第一行。
fn list_line_any<'a>(text: &'a str, s: &str) -> (usize, &'a str) {
    text.lines()
        .enumerate()
        .find(|(_, l)| l.contains(s))
        .unwrap_or_else(|| panic!("没有 {s}：{text}"))
}

/// 列表里写着 `s` 的那一行（预览区标题行也写对话标题，在右半边，不算）。
fn list_line<'a>(text: &'a str, s: &str) -> (usize, &'a str) {
    text.lines()
        .enumerate()
        .find(|(_, l)| {
            l.find(s)
                .is_some_and(|b| huitai::ui::text::width(&l[..b]) < 30)
        })
        .unwrap_or_else(|| panic!("列表里没有 {s}：{text}"))
}

#[test]
fn claude_tab() {
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, W, H);
    assert_snapshot("claude", &dump(&buf));
}

#[test]
fn codex_tab() {
    let mut app = demo_app(Vendor::Codex);
    let buf = render(&mut app, W, H);
    assert_snapshot("codex", &dump(&buf));
}

#[test]
fn pi_tab() {
    let mut app = demo_app(Vendor::Pi);
    let buf = render(&mut app, W, H);
    assert_snapshot("pi", &dump(&buf));
}

#[test]
fn empty_list() {
    let mut app = App::new(
        PathBuf::from(HOME),
        PathBuf::from("/Users/demo/projects/shop"),
        Config::default(),
    );
    app.now = now();
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    assert!(text.contains("还没有 Claude 对话"));
    assert!(text.contains("额度读取中"));
    assert_snapshot("empty", &text);
}

#[test]
fn search() {
    let mut app = demo_app(Vendor::Claude);
    app.key(key(KeyCode::Char('/')));
    for c in "结算".chars() {
        app.key(key(KeyCode::Char(c)));
    }
    let hits: Vec<_> = claude_entries()
        .into_iter()
        .filter(|e| e.title().contains("结算"))
        .collect();
    app.set_hits(Vendor::Claude, "结算", hits);
    load_preview(&mut app);
    let buf = render(&mut app, W, H);
    assert_snapshot("search", &dump(&buf));
}

/// ⌃A 各家一起搜：Claude、Codex、pi 的结果混在一起，每行标题前标那家的标记，表头、搜索栏写着「各家」。
#[test]
fn search_all_vendors() {
    use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
    let mut app = demo_app(Vendor::Claude);
    app.key(key(KeyCode::Char('/')));
    for c in "接口".chars() {
        app.key(key(KeyCode::Char(c)));
    }
    app.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    let pick = |entries: Vec<huitai::index::Entry>, title: &str| {
        entries.into_iter().find(|e| e.title() == title).unwrap()
    };
    let hit = |entry, in_title, in_body| Hit {
        entry,
        in_title,
        in_body,
    };
    app.set_search_hits(
        None,
        "接口",
        vec![
            hit(
                pick(codex_entries(), "给订单列表接口补单元测试"),
                true,
                false,
            ),
            hit(pick(claude_entries(), "把优惠券接口换成新版"), true, false),
            hit(pick(pi_entries(), "RSS 初稿"), false, true),
        ],
    );
    load_preview(&mut app);
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    assert!(text.contains("搜索结果 · 各家"));
    assert!(text.contains("各家 3 条"));
    assert!(text.contains("⌃A 只搜 Claude"));
    for v in [Vendor::Codex, Vendor::Claude, Vendor::Pi] {
        assert!(
            text.lines().any(|l| l.contains(&format!("{} ", v.mark()))),
            "{} 的结果行前有那家的标记",
            v.name()
        );
    }
    assert_snapshot("search_all", &text);
}

/// 搜「结算」：一条只命中标题、一条标题正文都命中、一条只命中正文（正文很长、命中在中间）。
fn snippet_app() -> App {
    let mut app = demo_app(Vendor::Claude);
    app.key(key(KeyCode::Char('/')));
    for c in "结算".chars() {
        app.key(key(KeyCode::Char(c)));
    }
    let entries = claude_entries();
    let pick = |title: &str| entries.iter().find(|e| e.title() == title).unwrap().clone();
    let hit = |title: &str, in_title, in_body| Hit {
        entry: pick(title),
        in_title,
        in_body,
    };
    app.set_search_hits(
        Some(Vendor::Claude),
        "结算",
        vec![
            hit("结算页首屏加载慢，查一下原因", true, false),
            hit("购物车结算按钮点了没反应", true, true),
            hit("把优惠券接口换成新版", false, true),
        ],
    );
    app
}

fn id_of(app: &App, title: &str) -> SessionId {
    let s = app.search.as_ref().unwrap();
    s.hits
        .iter()
        .find(|e| e.title() == title)
        .unwrap()
        .session
        .id
        .clone()
}

fn snip(text: &str, term: &str) -> Snippet {
    Snippet {
        text: text.to_owned(),
        marks: text
            .match_indices(term)
            .map(|(i, m)| (i, i + m.len()))
            .collect(),
    }
}

#[test]
fn search_snippets() {
    let mut app = snippet_app();
    // 第一帧：正文命中的两条先空着占位（暗色 …），只命中标题的不占行。
    let text = dump(&render(&mut app, W, H));
    assert!(text.contains("结算页首屏加载慢"));
    let (_, want) = app
        .take_snippet_request()
        .expect("看得见的正文命中要取片段");
    let want: Vec<&str> = want.iter().map(|e| e.title()).collect();
    assert_eq!(want, ["购物车结算按钮点了没反应", "把优惠券接口换成新版"]);
    assert_eq!(app.take_snippet_request(), None, "要过的不再要");
    assert_eq!(app.line_heights(), [1, 2, 2]);

    let cart = id_of(&app, "购物车结算按钮点了没反应");
    let coupon = id_of(&app, "把优惠券接口换成新版");
    app.set_snippet(
        "结算",
        cart,
        Some(snip(
            "找到了：结算按钮的 onClick 在优惠券还没算完时被禁用",
            "结算",
        )),
    );
    let long = format!(
        "…{}换成新版接口以后，结算页要跟着改参数名；{}…",
        "旧接口的返回字段有几个已经不用了，".repeat(4),
        "顺便补上单元测试，覆盖满减和折扣两种券。".repeat(6)
    );
    app.set_snippet("结算", coupon, Some(snip(&long, "结算")));
    // 查询词已经变了的旧结果丢掉。
    app.set_snippet("别的", id_of(&app, "结算页首屏加载慢，查一下原因"), None);
    load_preview(&mut app);
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    assert_snapshot("search-snippets", &text);

    // 命中词高亮：第二条结果下面那行的「结算」加粗、垫强调色。
    let (y, _) = list_line(&text, "找到了");
    let y = y as u16;
    let line = row_text(&buf, y);
    let col = line
        .find("结算")
        .map(|b| huitai::ui::text::width(&line[..b]))
        .unwrap();
    let cell = &buf[(col as u16, y)];
    assert_eq!(cell.symbol(), "结");
    assert!(cell.modifier.contains(ratatui::style::Modifier::BOLD));
    assert_ne!(cell.bg, buf[((col - 2) as u16, y)].bg, "命中词垫底色");
}

#[test]
fn search_snippet_not_found_takes_no_line() {
    let mut app = snippet_app();
    render(&mut app, W, H);
    app.take_snippet_request();
    let coupon = id_of(&app, "把优惠券接口换成新版");
    app.set_snippet("结算", coupon, None);
    assert_eq!(app.line_heights(), [1, 2, 1]);
    // 同一个词再搜一遍（比如改了名），取到的留着，不再要。
    let s = app.search.clone().unwrap();
    let hits = s
        .hits
        .into_iter()
        .map(|entry| Hit {
            in_title: true,
            in_body: s.in_body.contains(&entry.session.id),
            entry,
        })
        .collect();
    app.set_search_hits(Some(Vendor::Claude), "结算", hits);
    assert_eq!(app.take_snippet_request(), None);
}

/// 审计 v0.1.4 第 24 条：查询词没变、对话正文更新了（时间、条数跟着变），那条的片段作废重新取；没变的留着。
#[test]
fn search_snippet_is_refetched_when_the_conversation_changes() {
    let mut app = snippet_app();
    render(&mut app, W, H);
    app.take_snippet_request();
    let cart = id_of(&app, "购物车结算按钮点了没反应");
    let coupon = id_of(&app, "把优惠券接口换成新版");
    app.set_snippet("结算", cart.clone(), Some(snip("旧的结算片段", "结算")));
    app.set_snippet("结算", coupon.clone(), Some(snip("结算没变", "结算")));

    let s = app.search.clone().unwrap();
    let hits = s
        .hits
        .into_iter()
        .map(|mut entry| {
            if entry.session.id == cart {
                entry.session.message_count += 1;
                entry.session.last_active += std::time::Duration::from_secs(60);
            }
            Hit {
                in_title: true,
                in_body: s.in_body.contains(&entry.session.id),
                entry,
            }
        })
        .collect();
    app.set_search_hits(Some(Vendor::Claude), "结算", hits);
    let (_, want) = app.take_snippet_request().expect("变了的那条要重新取");
    let want: Vec<&SessionId> = want.iter().map(|e| &e.session.id).collect();
    assert_eq!(want, [&cart]);
    assert_eq!(
        app.snippet_line(&coupon),
        Some(Some(&snip("结算没变", "结算")))
    );
}

#[test]
fn search_snippets_in_narrow_and_tiny_terminals() {
    for (w, h) in [(40, 12), (24, 6), (12, 4), (6, 3)] {
        let mut app = snippet_app();
        render(&mut app, w, h);
        let cart = id_of(&app, "购物车结算按钮点了没反应");
        app.set_snippet(
            "结算",
            cart,
            Some(snip(
                &format!("{}结算按钮{}", "很长的前文".repeat(30), "后".repeat(99)),
                "结算",
            )),
        );
        let text = dump(&render(&mut app, w, h));
        for l in text.lines() {
            assert!(huitai::ui::text::width(l) <= usize::from(w), "{w}×{h}：{l}");
        }
        if w >= 24 {
            assert!(
                text.contains("前文结算按钮"),
                "{w}×{h} 看得到命中词：{text}"
            );
        }
    }
}

#[test]
fn search_without_hits() {
    let mut app = demo_app(Vendor::Claude);
    app.key(key(KeyCode::Char('/')));
    app.key(key(KeyCode::Char('z')));
    app.set_hits(Vendor::Claude, "z", Vec::new());
    let text = dump(&render(&mut app, W, H));
    assert!(text.contains("没找到「z」"));
    // 搜索词不是自己打的也看得出怎么出去：Esc 一步回到列表。
    assert!(text.contains("Esc 清掉搜索词，回到列表"));
    assert_snapshot("search-no-hits", &text);
    app.key(key(KeyCode::Esc));
    assert!(app.search.is_none());
}

#[test]
fn help_page() {
    let mut app = demo_app(Vendor::Claude);
    app.key(key(KeyCode::Char('?')));
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    for k in [
        "⌥⏎",
        "从对话回会话台（设置可改）",
        "恢复上次所有标签",
        "进回收站",
        "看改了哪些文件",
        "双击",
    ] {
        assert!(text.contains(k), "帮助页缺「{k}」");
    }
    assert_snapshot("help", &text);
}

#[test]
fn narrow_terminal_hides_preview() {
    let mut app = demo_app(Vendor::Claude);
    let buf = render(&mut app, 70, 20);
    assert_snapshot("narrow", &dump(&buf));
}

fn y_sel(buf: &ratatui::buffer::Buffer, selected: Color) -> u16 {
    (2..H - 1)
        .find(|y| buf[(1, *y)].bg == selected)
        .expect("有选中行")
}

#[test]
fn accent_follows_vendor() {
    let t = Theme::DARK;
    for v in Vendor::ALL {
        let mut app = demo_app(v);
        let buf = render(&mut app, W, H);
        let accent = t.accent(v);
        // 「会话台」是标题色加粗的字，不再是印章；当前这家是强调色实块，字用 on_accent。
        assert_eq!(buf[(1, 0)].symbol(), "会");
        assert_eq!(buf[(1, 0)].fg, t.title, "{v}");
        assert_eq!(buf[(1, 0)].bg, t.bar, "{v}");
        let (_, tab) = *app.areas.tabs.iter().find(|(tv, _)| *tv == v).unwrap();
        assert_eq!(buf[(tab.x + 1, 0)].bg, accent, "{v} 当前标签是实块");
        assert_eq!(buf[(tab.x + 1, 0)].fg, t.on_accent(), "{v} 实块上的字");
        // 选中行：整行带这家强调色的选中底色，第 0 格是强调色的 ▌。
        let selected = t.selected(accent);
        let y = y_sel(&buf, selected);
        assert_eq!(buf[(0, y)].symbol(), "▌", "{v}");
        assert_eq!(buf[(0, y)].fg, accent);
        // 表头上下的空行：左边列表底色、右边预览底色，不再是顶栏色的表头带。
        assert_eq!(buf[(1, 1)].bg, t.base);
        assert_eq!(buf[(W - 2, 1)].bg, t.preview);
        // 不选中的对话行、组标题都是列表底色（展开的组标题也不垫底），预览区更深，顶栏底栏同色。
        let list = app.areas.list;
        for y in list.top()..list.bottom() {
            let want = if y == y_sel(&buf, selected) {
                selected
            } else {
                t.base
            };
            // 宽字的后半格不算（TestBackend 里它没有颜色，终端上也不单独画）。
            let wide = |x: u16| huitai::ui::text::width(buf[(x, y)].symbol()) > 1;
            for x in (list.left() + 1..list.right()).filter(|&x| !wide(x - 1)) {
                assert_eq!(buf[(x, y)].bg, want, "{v} 第 {y} 行第 {x} 格");
            }
        }
        assert_eq!(buf[(W - 2, 5)].bg, t.preview);
        assert_eq!(buf[(W - 1, 0)].bg, t.bar);
        assert_eq!(buf[(W - 1, H - 1)].bg, t.bar);
    }
}

#[test]
fn light_theme_uses_light_palette() {
    let mut app = demo_app(Vendor::Codex);
    let buf = render_with(&mut app, W, H, &Theme::LIGHT);
    assert_eq!(buf[(W - 2, 5)].bg, Theme::LIGHT.preview);
    let (_, tab) = *app
        .areas
        .tabs
        .iter()
        .find(|(v, _)| *v == Vendor::Codex)
        .unwrap();
    assert_eq!(buf[(1, 0)].bg, Theme::LIGHT.bar);
    assert_eq!(buf[(tab.x + 1, 0)].bg, Theme::LIGHT.accent(Vendor::Codex));
    assert_eq!(buf[(tab.x + 1, 0)].fg, Theme::LIGHT.on_accent());
    // 中性浅灰底，不是奶油色：三个通道差不了几。
    let Color::Rgb(r, g, b) = Theme::LIGHT.base else {
        panic!("真彩色")
    };
    assert!(r.abs_diff(g) <= 4 && g.abs_diff(b) <= 4, "{r} {g} {b}");
    assert_ne!(Theme::LIGHT.base, Theme::DARK.base);
    assert!(matches!(Theme::LIGHT.base, Color::Rgb(r, _, _) if r > 200));
}

#[test]
fn same_name_projects_show_path_and_preview_shows_full_path() {
    let mut app = demo_app(Vendor::Claude);
    let text = dump(&render(&mut app, W, H));
    assert!(text.contains("api  ~/projects/api"), "{text}");
    assert!(text.contains("api  ~/work/api"));
    // 预览元信息：项目完整路径（~ 缩写）和「已在标签页打开」。
    assert!(text.contains("~/projects/shop"));
    assert!(text.contains("已在标签页打开"));
    let top = row_text(&render(&mut app, W, H), 0);
    // 八家同屏：当前这家写全名，别的家写短名。
    assert!(
        top.contains("会话台") && top.contains("✻ Claude   Codex  pi  Hermes  Kimi"),
        "{top}"
    );
    assert!(top.contains("5h") && top.contains("23%"));
}

#[test]
fn running_preview_shows_live_screen() {
    let mut app = demo_app(Vendor::Claude);
    assert_eq!(app.live_target(), Some(SessionId::from("c-shop-1")));
    app.live = Some((SessionId::from("c-shop-1"), live_screen()));
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    assert!(text.contains("此刻的画面"), "{text}");
    assert!(text.contains("✓ checkout.spec.ts (12 tests) 4.2s"));
    // 比预览区宽的行截断，消息预览不再显示。
    assert!(text.contains("正在跑 e2e 测试 (npm run test:e2e"));
    assert!(!text.contains("--workers=4"));
    assert!(!text.contains("移动端走的是同一个组件"));
    // 颜色和样式照原样：绿色对勾、反显的 RUN、真彩色的厂商标记。
    // 画面从「已在标签页打开」那行下面起（那行的 ✻ 是会话台自己写的，用强调色）。
    let (opened, _) = list_line_any(&text, "已在标签页打开");
    let find = |sym: &str| {
        let area = app.areas.preview;
        (opened as u16 + 1..area.bottom())
            .flat_map(|y| (area.left()..area.right()).map(move |x| (x, y)))
            .find(|&p| buf[p].symbol() == sym)
            .unwrap_or_else(|| panic!("预览里没有 {sym}"))
    };
    assert_eq!(buf[find("✓")].fg, Color::Indexed(2));
    assert_eq!(buf[find("✻")].fg, Color::Rgb(217, 119, 87));
    let run = find("R");
    assert_eq!(buf[run].bg, Theme::DARK.text, "反显：背景换成正文色");
    assert_eq!(buf[run].fg, Theme::DARK.preview);
    assert_snapshot("live", &text);
}

#[test]
fn stopped_preview_shows_messages() {
    let mut app = demo_app(Vendor::Claude);
    select_id(&mut app, "c-shop-3");
    load_preview(&mut app);
    assert_eq!(app.live_target(), None, "已停的不取画面");
    // 即使还留着旧画面，已停的对话也只显示最后几条消息。
    app.live = Some((SessionId::from("c-shop-3"), live_screen()));
    let text = dump(&render(&mut app, W, H));
    assert!(text.contains("○ 已停"), "{text}");
    assert!(!text.contains("此刻的画面"));
    assert!(!text.contains("checkout.spec.ts"));
    assert!(text.contains("移动端走的是同一个组件"));
    assert_snapshot("stopped", &text);
}

#[test]
fn live_screen_of_another_session_is_not_shown() {
    let mut app = demo_app(Vendor::Claude);
    app.live = Some((SessionId::from("c-wt-1"), live_screen()));
    let text = dump(&render(&mut app, W, H));
    assert!(!text.contains("此刻的画面"));
    assert!(text.contains("移动端走的是同一个组件"));
}

/// 维护说明（有新版、后台是旧版）在底栏右边、路径前面，顶栏不写；关了检查新版本就不提示；
/// 后台是旧版的优先；托管的对话都结束了（集合空了）就不提示。
#[test]
fn maintenance_notes_follow_the_state() {
    let mut app = demo_app(Vendor::Claude);
    let rows = |app: &mut App| {
        let buf = render(app, W, H);
        (row_text(&buf, 0), row_text(&buf, H - 1))
    };
    let (top, bottom) = rows(&mut app);
    assert!(!top.contains("有新版") && !bottom.contains("有新版"));

    app.new_version = Some("0.2.0".to_owned());
    let (top, bottom) = rows(&mut app);
    assert!(!top.contains("有新版"), "{top}");
    let (hint, path) = (bottom.find("有新版").unwrap(), bottom.find("~/").unwrap());
    assert!(hint < path, "提示在路径前面：{bottom}");

    app.config.check_updates = false;
    assert!(!rows(&mut app).1.contains("有新版"), "关了检查就不提示");

    app.config.check_updates = true;
    app.old_host = Some(["a"].into_iter().map(SessionId::from).collect());
    let (_, bottom) = rows(&mut app);
    assert!(
        bottom.contains("后台是旧版") && !bottom.contains("有新版"),
        "{bottom}"
    );
    app.old_host = Some(Default::default());
    assert!(!rows(&mut app).1.contains("后台是旧版"));
}

/// 那家 CLI 有新版：顶栏那家标签后紧跟一个暗色「↑」，别的家不标；缩成标记时也跟着；关了检查新版本就不标。
#[test]
fn cli_update_mark_after_the_tab() {
    let mut app = demo_app(Vendor::Claude);
    let top = |app: &mut App, w| row_text(&render(app, w, H), 0);
    assert!(!top(&mut app, W).contains('↑'));

    app.cli_updates.insert(Vendor::Codex, "0.172.0".to_owned());
    let short = top(&mut app, W);
    assert!(short.contains(" Codex↑  pi "), "写短名的标签带着：{short}");
    let compact = top(&mut app, 80);
    assert!(compact.contains("◎↑"), "缩成标记的标签也带着：{compact}");
    assert!(!compact.contains("Claude↑"), "{compact}");
    let buf = render(&mut app, W, H);
    let x = (0..W).find(|&x| buf[(x, 0)].symbol() == "↑").unwrap();
    assert_eq!(buf[(x, 0)].fg, Theme::DARK.faint);
    app.vendor = Vendor::Codex;
    let full = top(&mut app, W);
    assert!(
        full.contains("◎ Codex↑"),
        "当前这家写全名，标记跟在后面：{full}"
    );

    app.config.check_updates = false;
    assert!(!top(&mut app, W).contains('↑'), "关了检查就不标");
}

/// 八家同屏：放不下时别家先写短名，先省额度细节（来源、第二个窗口、刻度条），再省状态的字；
/// 状态的数和额度百分比也放不下了，别家才缩成标记。
#[test]
fn other_tabs_keep_short_names_before_turning_into_marks() {
    let mut app = demo_app(Vendor::Claude);
    let top = |app: &mut App, w| row_text(&render(app, w, H), 0);
    let names = "✻ Claude   Codex  pi  Hermes  Kimi  Gemini  OpenCode  Antigravity";
    for w in [132, 150] {
        let t = top(&mut app, w);
        assert!(
            t.contains(names) && t.contains("◆3 待处理") && t.contains("7d ▮▮▮▮╍╍╍╍╍╍ 41%"),
            "{w} 列：{t}"
        );
    }
    let t = top(&mut app, 110);
    assert!(
        t.contains(names) && t.contains("◆3 待处理") && t.ends_with("5h ▮▮╍╍╍╍╍╍╍╍ 23%"),
        "第二个窗口先让给名字：{t}"
    );
    let t = top(&mut app, 97);
    assert!(
        t.contains(names) && t.ends_with("◆3 待处理    5h 23%"),
        "刻度条再让，状态的字留着：{t}"
    );
    let t = top(&mut app, 87);
    assert!(
        t.contains(names) && t.ends_with("◆3  5h 23%"),
        "再让状态的字：{t}"
    );
    // 再多一个「别处」的数就放不下短名了，别家缩成标记。
    app.open_elsewhere.insert(SessionId::from("c-api-1"));
    let narrow = top(&mut app, 80);
    assert!(narrow.contains("✻ Claude   ◎  π  ☤  K"), "{narrow}");
    // 全名放得下就照旧写全名。
    let wide = top(&mut app, 240);
    assert!(
        wide.contains("◎ Codex  π pi  ☤ Hermes  K Kimi Code"),
        "{wide}"
    );
}

/// 待处理、别处两段合计都有，右边又有额度：132 列、120 列每一家的页面上，别家都写短名，
/// 合计的数和额度的数都在。
#[test]
fn tabs_keep_short_names_with_totals_and_quota() {
    let names = [
        "Claude",
        "Codex",
        "pi",
        "Hermes",
        "Kimi",
        "Gemini",
        "OpenCode",
        "Antigravity",
    ];
    for v in Vendor::ALL {
        let mut app = demo_app(v);
        let e = claude_entries();
        let other = e.iter().find(|e| e.session.id.as_str() == "c-api-1");
        app.open_elsewhere.insert(other.unwrap().session.id.clone());
        for w in [132, 120] {
            let buf = render(&mut app, w, H);
            let t = row_text(&buf, 0);
            // 132 列至少留着「待处理」这个词；120 列除了读数写得长的 pi 也留。
            if w == 132 || v != Vendor::Pi {
                assert!(t.contains("◆3 待处理"), "{v} {w} 列：{t}");
            }
            for (tab, name) in names.iter().enumerate() {
                let r = app.areas.tabs[tab].1;
                let label: String = (r.x..r.right()).map(|x| buf[(x, 0)].symbol()).collect();
                assert!(label.contains(name), "{v} {w} 列，{name}：{t}");
            }
            assert!(t.contains("◆3") && t.contains("●1"), "{v} {w} 列：{t}");
            let quota = match v {
                Vendor::Claude => "23%",
                Vendor::Codex => "9%",
                Vendor::Pi => "今天",
                _ => "",
            };
            assert!(t.contains(quota), "{v} {w} 列：{t}");
        }
    }
}

/// 多账号：同一家有两个账号时，每条标题后面用暗色小字写账号名；顶栏额度跟着选中对话的账号换。
#[test]
fn two_accounts_label_rows_and_switch_quota() {
    use huitai::core::{Account, QuotaValue};
    let home = std::path::Path::new(HOME);
    let main = Account::new(Vendor::Claude, "默认", home.join(".claude"), home);
    let work = Account::new(Vendor::Claude, "工作号", home.join(".claude-work"), home);
    let mut entries = claude_entries();
    for e in entries
        .iter_mut()
        .filter(|e| e.session.id.as_str() == "c-shop-2")
    {
        e.session.id = SessionId::in_account(&work.key, "c-shop-2");
        e.session.account = work.key.clone();
    }
    let mut app = demo_app(Vendor::Claude);
    app.set_accounts(vec![main, work.clone()]);
    app.set_entries(Vendor::Claude, entries);
    let mut theirs = quota_for(Vendor::Claude);
    if let QuotaValue::Windows(w) = &mut theirs.value {
        w[0].used_percent = 88.0;
    }
    app.quota.insert((Vendor::Claude, work.key.clone()), theirs);
    select_id(&mut app, "c-shop-1");
    let text = dump(&render(&mut app, W, H));
    assert!(text.contains("23%"), "主账号的额度");
    let (_, line) = list_line(&text, "把优惠券接口换成新版");
    assert!(line.contains("工作号"), "{line}");
    let (_, line) = list_line(&text, "购物车结算按钮点了没反应");
    assert!(line.contains("默认"), "{line}");
    assert_snapshot("accounts", &text);

    // 别处开着它的进程参数里是不带账号前缀的 id，也认得出别处在用。
    app.open_elsewhere.insert(SessionId::from("c-shop-2"));
    let theirs = app
        .list()
        .entries
        .iter()
        .find(|e| e.session.account == work.key)
        .unwrap()
        .clone();
    assert!(app.elsewhere(&theirs));
    app.open_elsewhere.clear();

    select_id(&mut app, &format!("{}:c-shop-2", work.key));
    let text = dump(&render(&mut app, W, H));
    assert!(
        text.contains("88%"),
        "选中工作号的对话，顶栏换成工作号的额度\n{text}"
    );
}

/// 上下文占用：列表里 80% 起才写在状态列左边，80% 起黄、95% 起红；预览的状态行不管多少都写「· 上下文 N%」。
/// 没读数的、读数之后又在会话台外面聊过（会话文件比读数新 10 分钟以上）的不写。
#[test]
fn context_use_on_rows_and_preview_head() {
    use huitai::core::SessionState;
    use huitai::quota::ContextUse;
    use std::time::Duration;

    let mut app = demo_app(Vendor::Claude);
    let plain = dump(&render(&mut app, W, H));
    assert!(!plain.contains("上下文"), "没读数不写：{plain}");

    let ago = |m: u64| now() - Duration::from_secs(m * 60);
    let put = |app: &mut App, id: &str, percent: f32, at| {
        app.contexts
            .insert(SessionId::from(id), ContextUse { percent, at });
    };
    put(&mut app, "c-shop-1", 72.4, ago(3));
    put(&mut app, "c-shop-2", 85.0, ago(26));
    // c-shop-3 最后在 30 小时前，读数比它早 11 分钟：过时，不写。
    put(&mut app, "c-shop-3", 40.0, ago(60 * 30 + 11));
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    let (_, row1) = list_line(&text, "购物车结算按钮点了没反应");
    assert!(!row1.contains("上下文"), "不到 80% 列表里不写：{row1}");
    let (_, row2) = list_line(&text, "把优惠券接口换成新版");
    assert!(row2.contains("上下文 85%"), "{row2}");
    let (_, row3) = list_line(&text, "结算页首屏加载慢");
    assert!(!row3.contains("上下文"), "{row3}");
    // 选中的是在跑的 c-shop-1：预览正文第二行是状态行「◐ 在跑 · 上下文 72%」。
    let state_line = row_text(&buf, app.areas.preview.y + 1);
    assert!(state_line.contains("在跑 · 上下文 72%"), "{state_line}");
    assert_snapshot("context", &text);

    let color_at = |buf: &ratatui::buffer::Buffer, y: u16, s: &str| {
        let line = row_text(buf, y);
        let col = huitai::ui::text::width(&line[..line.find(s).unwrap()]);
        buf[(col as u16, y)].fg
    };
    let (y2, _) = list_line(&text, "把优惠券接口换成新版");
    assert_eq!(
        color_at(&buf, y2 as u16, "上下文"),
        Theme::DARK.state(SessionState::Waiting)
    );

    // 选中不在跑的那条：预览状态行也写「上下文 85%」。
    select_id(&mut app, "c-shop-2");
    load_preview(&mut app);
    let buf = render(&mut app, W, H);
    let state_line = row_text(&buf, app.areas.preview.y + 1);
    assert!(state_line.contains("上下文 85%"), "{state_line}");

    // 95% 起红：c-shop-3 换一份跟得上的读数。
    put(&mut app, "c-shop-3", 97.0, ago(60 * 30));
    let buf = render(&mut app, W, H);
    let text = dump(&buf);
    let (y, line) = list_line(&text, "结算页首屏加载慢");
    assert!(line.contains("上下文 97%"), "{line}");
    assert_eq!(color_at(&buf, y as u16, "上下文"), Theme::DARK.alert());
}

/// 状态短词（在跑、待读、等回复）固定一列，紧挨着时间那一列；不到 80 列只留符号、标题、缩写时间，不写短词。
#[test]
fn status_words_sit_in_a_column_and_drop_when_narrow() {
    let row = |w: u16| {
        let mut app = demo_app(Vendor::Claude);
        let text = dump(&render(&mut app, w, 20));
        list_line(&text, "把优惠券").1.to_owned()
    };
    let col = |line: &str, s: &str| {
        let b = line.find(s).unwrap_or_else(|| panic!("没有 {s}：{line}"));
        huitai::ui::text::width(&line[..b])
    };
    for w in [W, 80] {
        let r = row(w);
        assert_eq!(col(&r, "✓"), 5, "宽 {w}：{r}");
        assert!(r.contains("待读"), "宽 {w}：{r}");
        let mut app = demo_app(Vendor::Claude);
        let text = dump(&render(&mut app, w, 20));
        let (_, running) = list_line(&text, "购物车结算");
        assert_eq!(
            col(running, "在跑"),
            col(&r, "待读"),
            "短词对齐：{running}\n{r}"
        );
    }
    for w in [79, 56, 48] {
        let r = row(w);
        assert!(r.contains('✓') && !r.contains("待读"), "宽 {w}：{r}");
        assert!(r.trim_end().ends_with("26分"), "宽 {w}：{r}");
    }
}

/// 字重和列：选中的对话和组名标题色加粗，普通对话正文色常规字重；状态符号在第 5 格、标题在第 8 格，
/// 动态跟着标题。宽屏写账号和快满的上下文；不到 80 列只留符号、标题、时间。
#[test]
fn list_weights_columns_and_narrow_fallback() {
    use huitai::core::Account;
    use huitai::quota::ContextUse;
    use ratatui::style::Modifier;

    let find = |buf: &ratatui::buffer::Buffer, s: &str| {
        let text = dump(buf);
        let (y, line) = list_line(&text, s);
        let x = huitai::ui::text::width(&line[..line.find(s).unwrap()]);
        (x as u16, y as u16, line.to_owned())
    };

    let t = Theme::DARK;
    let mut app = demo_app(Vendor::Claude);
    with_moments(&mut app);
    select_id(&mut app, "c-shop-1");
    let buf = render(&mut app, W, H);
    let (x, y, line) = find(&buf, "购物车结算按钮点了没反应");
    assert_eq!(x, 8, "对话标题从第 8 格起：{line}");
    assert_eq!(buf[(5, y)].symbol(), "◐", "状态符号在第 5 格");
    assert!(buf[(x, y)].modifier.contains(Modifier::BOLD), "选中的加粗");
    assert_eq!(buf[(x, y)].fg, t.title, "选中的用标题色");
    let (dx, _, line) = find(&buf, "Bash · npm run e2e");
    assert_eq!(dx, 8, "动态和标题对齐：{line}");
    let (x, y, _) = find(&buf, "结算页首屏加载慢");
    assert_eq!(x, 8);
    let cell = &buf[(x, y)];
    assert!(!cell.modifier.contains(Modifier::BOLD), "普通对话不加粗");
    assert_eq!(cell.fg, t.text, "普通对话用正文色");
    let (x, y, _) = find(&buf, "shop");
    assert!(buf[(x, y)].modifier.contains(Modifier::BOLD), "组名加粗");
    assert_eq!(buf[(x, y)].fg, t.title, "组名用标题色");

    let home = std::path::Path::new(HOME);
    let main = Account::new(Vendor::Claude, "默认", home.join(".claude"), home);
    let work = Account::new(Vendor::Claude, "工作号", home.join(".claude-work"), home);
    let mut app = demo_app(Vendor::Claude);
    app.set_accounts(vec![main, work]);
    let ctx = |percent| ContextUse { percent, at: now() };
    app.contexts.insert(SessionId::from("c-shop-1"), ctx(40.0));
    app.contexts.insert(SessionId::from("c-shop-2"), ctx(85.0));

    let buf = render(&mut app, W, 12);
    let (_, _, line) = find(&buf, "购物车结算按钮");
    assert!(line.contains("默认") && !line.contains("上下文"), "{line}");
    let (_, _, line) = find(&buf, "把优惠券");
    assert!(line.contains("上下文 85%"), "快满的写：{line}");

    for w in [79, 56, 40] {
        let buf = render(&mut app, w, 12);
        for title in ["购物车结算", "把优惠券接", "结算页首屏"] {
            let (x, _, line) = find(&buf, title);
            assert_eq!(x, 8, "{w} 列：{line}");
            assert!(
                !line.contains("默认") && !line.contains("上下文"),
                "{w} 列只留符号、标题、时间：{line}"
            );
        }
    }
}
