//! 项目管理：N 的目录补全和候选、最上面的「＋ 新建」行、只输名字建在 projects_root 下、目录不存在先确认再建；
//! 项目组上 e 起显示名（列表、预览、标签页标题前缀都用它）、a 整组归档。

mod test_dir;
mod ui_support;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use huitai::core::{Config, Vendor};
use huitai::index::{Index, ProjectEdit, ProjectNote};
use huitai::opener;
use huitai::ui::App;
use huitai::ui::app::{Effect, Prompt};
use huitai::ui::newdir::{self, DirPicker, NewRow};
use huitai::ui::rows::GroupKey;
use huitai::ui::text::project_label;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Modifier;

use test_dir::TestDir;
use ui_support::*;

fn press(app: &mut App, c: char) -> Vec<Effect> {
    app.key(key(KeyCode::Char(c)))
}

fn typed(app: &mut App, s: &str) {
    for c in s.chars() {
        press(app, c);
    }
}

fn picker(app: &App) -> &DirPicker {
    match &app.prompt {
        Some(Prompt::NewDir { picker, .. }) => picker,
        other => panic!("不是目录输入框：{other:?}"),
    }
}

/// 筛出来的候选（显示的样子）。
fn shown(app: &App) -> Vec<String> {
    let p = picker(app);
    p.matches()
        .into_iter()
        .map(|i| p.candidates[i].shown.clone())
        .collect()
}

/// 选中某个项目组的标题。
fn select_header(app: &mut App, dir: &str) {
    app.key(key(KeyCode::Home));
    for _ in 0..100 {
        if app.selected_entry().is_none()
            && app
                .selected_group()
                .is_some_and(|g| g.key == GroupKey::Project(PathBuf::from(dir)))
        {
            return;
        }
        app.key(key(KeyCode::Down));
    }
    panic!("列表里没有项目组 {dir}");
}

fn tmp(name: &str) -> TestDir {
    TestDir::new(name).canonical()
}

// ---- N：候选、筛选、补全 ----

#[test]
fn candidates_are_project_dirs_of_all_vendors_then_projects_root() {
    let mut app = demo_app(Vendor::Claude);
    assert_eq!(
        press(&mut app, 'm'),
        vec![Effect::ScanProjectsRoot(PathBuf::from(
            "/Users/demo/projects"
        ))]
    );
    let all = shown(&app);
    // 三家的项目都有（Codex 的 ledger-cli、Claude 的 notes），每个只出现一次。
    for want in [
        "~/projects/shop",
        "~/projects/blog",
        "~/projects/api",
        "~/work/api",
        "~/notes",
        "~/projects/ledger-cli",
    ] {
        assert_eq!(
            all.iter().filter(|s| *s == want).count(),
            1,
            "{want}：{all:?}"
        );
    }
    // 工作树、家目录不算项目。
    assert!(
        !all.iter().any(|s| s.contains("worktrees") || s == "~"),
        "{all:?}"
    );

    // projects_root 的子目录读到后补在后面，已有的不重复。
    app.set_root_dirs(vec![
        PathBuf::from("/Users/demo/projects/shop"),
        PathBuf::from("/Users/demo/projects/zine"),
    ]);
    let after = shown(&app);
    assert_eq!(after.len(), all.len() + 1);
    assert_eq!(after.last().map(String::as_str), Some("~/projects/zine"));
}

#[test]
fn typing_filters_candidates_name_prefix_first() {
    let mut app = demo_app(Vendor::Claude);
    press(&mut app, 'm');
    app.set_root_dirs(vec![PathBuf::from("/Users/demo/projects/apiary")]);
    typed(&mut app, "API");
    // 不分大小写；目录名开头对上的在前（api、api、apiary），路径里有的（没有）在后。
    assert_eq!(
        shown(&app),
        vec!["~/projects/api", "~/work/api", "~/projects/apiary"]
    );
    typed(&mut app, "a");
    assert_eq!(shown(&app), vec!["~/projects/apiary"]);
    // 按路径筛：带 / 的输入对路径。
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "work/");
    assert_eq!(shown(&app), vec!["~/work/api"]);
    // 家目录路径（/Users/demo）里的字母不算对上；输入绝对路径时按开头对。
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "demo");
    assert!(shown(&app).is_empty(), "{:?}", shown(&app));
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "/users/demo/work");
    assert_eq!(shown(&app), vec!["~/work/api"]);
    // 目录名中间有的排在目录名开头的后面。
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "l");
    let got = shown(&app);
    assert_eq!(
        got.first().map(String::as_str),
        Some("~/projects/ledger-cli")
    );
    assert!(got.contains(&"~/projects/blog".to_owned()), "{got:?}");
}

#[test]
fn tab_completes_and_arrows_pick() {
    let mut app = demo_app(Vendor::Claude);
    press(&mut app, 'm');
    typed(&mut app, "api");
    // Tab：没选就补成第一个。
    app.key(key(KeyCode::Tab));
    assert_eq!(picker(&app).text, "~/projects/api");
    assert_eq!(picker(&app).picked, None);

    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "api");
    // ↓↓ 选第二个，再 ↓ 到底停住；↑ 回到第一个，再 ↑ 是不选。
    app.key(key(KeyCode::Down));
    app.key(key(KeyCode::Down));
    app.key(key(KeyCode::Down));
    assert_eq!(picker(&app).picked, Some(1));
    app.key(key(KeyCode::Up));
    app.key(key(KeyCode::Up));
    assert_eq!(picker(&app).picked, None);
    // 选了第二个，Tab 补成它；再打字就取消选中。
    app.key(key(KeyCode::Down));
    app.key(key(KeyCode::Down));
    app.key(key(KeyCode::Tab));
    assert_eq!(picker(&app).text, "~/work/api");
    app.key(key(KeyCode::Down));
    press(&mut app, 'x');
    assert_eq!(picker(&app).picked, None);
    // 没有对得上的，Tab 什么都不做。
    let before = picker(&app).text.clone();
    app.key(key(KeyCode::Tab));
    assert_eq!(picker(&app).text, before);
}

#[test]
fn enter_on_picked_candidate_uses_it() {
    let root = tmp("picked");
    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    let mut app = demo_app(Vendor::Codex);
    press(&mut app, 'm');
    app.set_root_dirs(vec![shop.clone()]);
    typed(&mut app, "sho");
    // 第一个是 ~/projects/shop（不存在），第二个是临时目录里真的 shop。
    app.key(key(KeyCode::Down));
    app.key(key(KeyCode::Down));
    assert_eq!(
        app.key(key(KeyCode::Enter)),
        vec![Effect::New {
            vendor: Vendor::Codex,
            cwd: shop
        }]
    );
}

// ---- 名字展开成 projects_root 下的路径 ----

#[test]
fn bare_name_goes_under_projects_root() {
    let home = Path::new("/Users/demo");
    let root = newdir::projects_root("~/code", home);
    assert_eq!(root, PathBuf::from("/Users/demo/code"));
    assert_eq!(
        newdir::projects_root("dev", home),
        PathBuf::from("/Users/demo/dev")
    );
    assert_eq!(
        newdir::projects_root("/srv/p", home),
        PathBuf::from("/srv/p")
    );
    let base = Path::new("/Users/demo/projects/shop");
    let r = |t: &str| newdir::resolve(t, home, &root, base);
    assert_eq!(r("newapp"), Some(PathBuf::from("/Users/demo/code/newapp")));
    assert_eq!(
        r("  新项目 "),
        Some(PathBuf::from("/Users/demo/code/新项目"))
    );
    assert_eq!(r("~"), Some(PathBuf::from("/Users/demo")));
    assert_eq!(r("~/x/y"), Some(PathBuf::from("/Users/demo/x/y")));
    assert_eq!(r("/opt/z"), Some(PathBuf::from("/opt/z")));
    // 带 / 的相对路径和 . .. 相对启动目录，.. 按字面消掉。
    assert_eq!(
        r("sub/dir"),
        Some(PathBuf::from("/Users/demo/projects/shop/sub/dir"))
    );
    assert_eq!(
        r("../blog"),
        Some(PathBuf::from("/Users/demo/projects/blog"))
    );
    assert_eq!(r(".."), Some(PathBuf::from("/Users/demo/projects")));
    assert_eq!(r("   "), None);
}

#[test]
fn bare_name_uses_configured_projects_root_and_shows_target() {
    let mut app = App::new(
        PathBuf::from(HOME),
        PathBuf::from("/Users/demo/projects/shop"),
        Config {
            projects_root: "~/code".to_owned(),
            ..Config::default()
        },
    );
    assert_eq!(
        press(&mut app, 'm'),
        vec![Effect::ScanProjectsRoot(PathBuf::from("/Users/demo/code"))]
    );
    typed(&mut app, "newapp");
    let text = dump(&render(&mut app, 120, 30));
    // 要建的路径只在「＋ 新建」那行写一遍，输入框里不重复。
    assert_eq!(text.matches("~/code/newapp").count(), 1, "{text}");
    assert!(text.contains("＋ 新建 ~/code/newapp"), "{text}");
    // 空着按 ⏎ 不做事、输入框留着。
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert!(app.key(key(KeyCode::Enter)).is_empty());
    assert!(matches!(app.prompt, Some(Prompt::NewDir { .. })));
}

// ---- 目录不存在：确认后新建 ----

#[test]
fn missing_dir_asks_then_creates() {
    let root = tmp("create");
    let mut app = App::new(
        PathBuf::from(HOME),
        root.to_path_buf(),
        Config {
            projects_root: root.to_string_lossy().into_owned(),
            ..Config::default()
        },
    );
    press(&mut app, 'm');
    typed(&mut app, "fresh");
    assert!(app.key(key(KeyCode::Enter)).is_empty(), "先问，不新建");
    let want = root.join("fresh");
    assert_eq!(
        app.prompt,
        Some(Prompt::ConfirmCreate {
            vendor: Vendor::Claude,
            dir: want.clone()
        })
    );
    let text = dump(&render(&mut app, 120, 30));
    assert!(text.contains("新建目录 /"), "{text}");
    assert!(text.contains("⏎ 确认 · Esc 取消"), "{text}");
    assert_eq!(
        app.key(key(KeyCode::Enter)),
        vec![Effect::CreateDir {
            vendor: Vendor::Claude,
            cwd: want.clone()
        }]
    );
    assert!(app.prompt.is_none());
    assert!(!want.exists(), "界面层不建目录，交给运行层");

    // Esc 取消。
    press(&mut app, 'm');
    typed(&mut app, "fresh");
    app.key(key(KeyCode::Enter));
    assert!(app.key(key(KeyCode::Esc)).is_empty());
    assert!(app.prompt.is_none());

    // 已经有的目录直接新对话；是文件的说明一句。
    fs::create_dir_all(&want).unwrap();
    press(&mut app, 'm');
    typed(&mut app, "fresh");
    assert_eq!(
        app.key(key(KeyCode::Enter)),
        vec![Effect::New {
            vendor: Vendor::Claude,
            cwd: want
        }]
    );
    fs::write(root.join("file"), "x").unwrap();
    press(&mut app, 'm');
    typed(&mut app, "file");
    assert!(app.key(key(KeyCode::Enter)).is_empty());
    assert!(app.status.as_deref().unwrap().contains("这不是目录"));
}

#[test]
fn candidate_list_is_drawn_above_bottom_bar() {
    let mut app = demo_app(Vendor::Claude);
    press(&mut app, 'm');
    typed(&mut app, "api");
    app.key(key(KeyCode::Down));
    let text = dump(&render(&mut app, 120, 30));
    let lines: Vec<&str> = text.lines().collect();
    // 底栏是最后一行，上面依次是两个候选、「＋ 新建」、标题行。
    assert!(
        lines[29].contains("新项目名或目录，开 Claude 对话"),
        "{text}"
    );
    assert!(lines[29].contains("Tab 补全 · ↑↓ 选"), "{text}");
    assert!(lines[28].contains("~/work/api"), "{text}");
    assert!(lines[27].contains("~/projects/api"), "{text}");
    assert!(lines[26].contains("＋ 新建 ~/projects/api"), "{text}");
    assert!(
        lines[25].contains("目录") && lines[25].contains("2 个"),
        "{text}"
    );
}

// ---- 「＋ 新建」那行 ----

/// 以 `root` 为 `projects_root` 的空列表会话台，按过 m。
fn app_in(root: &Path) -> App {
    let mut app = App::new(
        PathBuf::from(HOME),
        root.to_path_buf(),
        Config {
            projects_root: root.to_string_lossy().into_owned(),
            ..Config::default()
        },
    );
    press(&mut app, 'm');
    app
}

/// 画一帧，写着「＋」的那行（没有是空的）。
fn new_row(app: &mut App, w: u16, h: u16) -> String {
    let text = dump(&render(app, w, h));
    let rows: Vec<&str> = text.lines().filter(|l| l.contains('＋')).collect();
    assert!(rows.len() <= 1, "只有一行：{text}");
    rows.first().copied().unwrap_or_default().to_owned()
}

#[test]
fn new_row_on_empty_input_says_how_and_enter_keeps_prompt() {
    let mut app = App::new(
        PathBuf::from(HOME),
        PathBuf::from("/Users/demo/projects/shop"),
        Config {
            projects_root: "~/code".to_owned(),
            ..Config::default()
        },
    );
    press(&mut app, 'm');
    assert_eq!(picker(&app).new_row, Some(NewRow::Blank));
    let want = "＋ 新建项目：输入名字，建在 ~/code";
    let row = new_row(&mut app, 120, 30);
    assert!(row.contains(want), "{row}");
    // 没有候选时标题行不说「没有对得上的」：还什么都没输。
    let text = dump(&render(&mut app, 120, 30));
    assert!(!text.contains("没有对得上的"), "{text}");
    assert!(app.key(key(KeyCode::Enter)).is_empty());
    assert!(matches!(app.prompt, Some(Prompt::NewDir { .. })));

    // 在候选最上面；下去选了候选再回来，按 ⏎ 还是不做事、输入框留着。
    let mut app = demo_app(Vendor::Claude);
    press(&mut app, 'm');
    app.key(key(KeyCode::Down));
    assert_eq!(picker(&app).picked, Some(0));
    app.key(key(KeyCode::Up));
    assert_eq!(picker(&app).picked, None);
    let text = dump(&render(&mut app, 120, 30));
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().position(|l| l.contains('＋')).expect("新建行");
    assert!(lines[at - 1].contains("目录"), "{text}");
    assert!(lines[at].starts_with("▎"), "没选候选就停在这行：{text}");
    assert!(app.key(key(KeyCode::Enter)).is_empty());
    assert!(matches!(app.prompt, Some(Prompt::NewDir { .. })));
    // 只敲了空格也算没输。
    press(&mut app, ' ');
    assert_eq!(picker(&app).new_row, Some(NewRow::Blank));
    // 打了字再删光：回到「怎么新建」。
    typed(&mut app, "x");
    assert_ne!(picker(&app).new_row, Some(NewRow::Blank));
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(picker(&app).new_row, Some(NewRow::Blank));
}

#[test]
fn new_row_on_new_name_shows_full_path_and_enter_asks() {
    let root = tmp("newrow");
    let mut app = app_in(&root);
    typed(&mut app, "fresh");
    let want = root.join("fresh");
    assert_eq!(picker(&app).new_row, Some(NewRow::Dir(want.clone())));
    // 没有候选对得上：新建行在，标题行说 ⏎ 新建。
    let text = dump(&render(&mut app, 200, 30));
    assert!(
        text.contains(&format!("＋ 新建 {}", want.display())),
        "{text}"
    );
    assert!(text.contains("没有对得上的 · ⏎ 新建"), "{text}");
    assert!(app.key(key(KeyCode::Enter)).is_empty());
    assert_eq!(
        app.prompt,
        Some(Prompt::ConfirmCreate {
            vendor: Vendor::Claude,
            dir: want
        })
    );
}

#[test]
fn new_row_is_gone_when_dir_exists() {
    let root = tmp("exists");
    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    fs::write(root.join("file"), "x").unwrap();
    let mut app = app_in(&root);
    app.set_root_dirs(vec![shop.clone()]);
    typed(&mut app, "sho");
    assert_eq!(
        picker(&app).new_row,
        Some(NewRow::Dir(root.join("sho"))),
        "只对上一半的还是新名字"
    );
    press(&mut app, 'p');
    assert_eq!(picker(&app).new_row, None);
    assert_eq!(new_row(&mut app, 120, 30), "");
    // Tab 补成已有的目录也一样；是文件的也不说能新建。
    app.key(key(KeyCode::Backspace));
    app.key(key(KeyCode::Tab));
    assert_eq!(picker(&app).new_row, None);
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "file");
    assert_eq!(picker(&app).new_row, None);
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    typed(&mut app, "shop");
    assert_eq!(
        app.key(key(KeyCode::Enter)),
        vec![Effect::New {
            vendor: Vendor::Claude,
            cwd: shop
        }]
    );
}

#[test]
fn enter_on_new_row_after_arrows_uses_typed_text() {
    let root = tmp("backtonew");
    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    let mut app = app_in(&root);
    app.set_root_dirs(vec![shop.clone()]);
    typed(&mut app, "sho");
    // ↓ 到候选 shop，↑ 回到新建行：⏎ 和没选一样，用输入的 sho。
    app.key(key(KeyCode::Down));
    assert_eq!(picker(&app).picked, Some(0));
    let row = new_row(&mut app, 120, 30);
    assert!(
        row.contains("＋ 新建") && !row.starts_with('▎'),
        "选了候选，新建行还在但不高亮：{row}"
    );
    app.key(key(KeyCode::Up));
    assert!(new_row(&mut app, 120, 30).starts_with('▎'));
    assert!(app.key(key(KeyCode::Enter)).is_empty());
    assert_eq!(
        app.prompt,
        Some(Prompt::ConfirmCreate {
            vendor: Vendor::Claude,
            dir: root.join("sho")
        })
    );
}

#[test]
fn new_row_stays_on_narrow_and_short_windows() {
    let mut app = demo_app(Vendor::Antigravity);
    press(&mut app, 'm');
    // 窄到手机竖屏：新建行、输入框都在；放不下路径时先去掉路径。
    for (w, want) in [
        (80, "＋ 新建项目：输入名字，建在 ~/projects"),
        (45, "＋ 新建项目：输入名字，建在 ~/projects"),
        (30, "＋ 新建项目：输入名字"),
    ] {
        let row = new_row(&mut app, w, 24);
        assert!(row.contains(want), "{w} 列：{row}");
        let text = dump(&render(&mut app, w, 24));
        let bar = text.lines().last().unwrap_or_default();
        assert!(bar.contains("新项目名或目录  ▏"), "{w} 列：{bar}");
    }
    // 盖住的列表行有粗体（选中的标题、组名），不带到浮层上：只有标题行、「＋ 新建项目」和最下面的按键加粗。
    for h in 8..30 {
        let buf = render(&mut app, 45, h);
        let y = (0..h)
            .find(|&y| buf[(2, y)].symbol() == "＋")
            .expect("新建行");
        let hint = (0..45)
            .find(|&x| buf[(x, y)].symbol() == "：")
            .expect("说明");
        for (x, y) in (hint..45)
            .map(|x| (x, y))
            .chain((y + 1..h - 2).flat_map(|y| (0..45).map(move |x| (x, y))))
        {
            assert!(
                !buf[(x, y)].modifier.contains(Modifier::BOLD),
                "{h} 行高，({x}, {y})：{}",
                buf[(x, y)].symbol()
            );
        }
    }
    // 打的字看得到，不被右边的按键说明盖掉。
    typed(&mut app, "reading-room");
    for w in [120, 80, 60, 45, 30] {
        let text = dump(&render(&mut app, w, 24));
        let bar = text.lines().last().unwrap_or_default();
        assert!(bar.contains("reading-room▏"), "{w} 列：{bar}");
    }
    let row = new_row(&mut app, 30, 24);
    assert!(
        row.contains("＋ 新建 ~/") && row.contains("room"),
        "路径截中间：{row}"
    );
    // 矮窗口：新建行不跟着滚，选中的候选看得到。
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    let all = shown(&app);
    for _ in 0..all.len() {
        app.key(key(KeyCode::Down));
    }
    for h in [30, 12, 8, 6] {
        let text = dump(&render(&mut app, 60, h));
        assert!(text.contains("＋ 新建项目"), "{h} 行：{text}");
        let last = all.last().unwrap();
        assert!(
            text.lines()
                .any(|l| l.starts_with('▎') && l.contains(last.as_str())),
            "{h} 行看不到选中的 {last}：{text}"
        );
    }
}

#[test]
fn keys_move_above_input_when_bottom_bar_is_narrow() {
    const KEYS: &str = "Tab 补全 · ↑↓ 选 · ⏎ 确定 · Esc 取消";
    for vendor in [Vendor::Claude, Vendor::Antigravity] {
        // 没输入、只有一个候选对得上、一个都对不上：按键都看得到，打的字也看得到。
        for input in ["", "shop", "reading-room"] {
            let mut app = demo_app(vendor);
            press(&mut app, 'm');
            typed(&mut app, input);
            for (w, above) in [(120, ""), (80, KEYS), (60, KEYS), (45, KEYS), (38, KEYS)]
                .into_iter()
                .chain([(37, "⏎ 确定 · Esc 取消"), (30, "⏎ 确定 · Esc 取消")])
            {
                let text = dump(&render(&mut app, w, 24));
                let lines: Vec<&str> = text.lines().collect();
                let (up, bar) = (lines[22], lines[23]);
                let at = format!("{vendor:?} {input:?} {w} 列：\n{text}");
                assert!(bar.contains(&format!("{input}▏")), "{at}");
                if above.is_empty() {
                    assert!(bar.trim_end().ends_with(KEYS), "{at}");
                    assert_eq!(text.matches("Esc 取消").count(), 1, "{at}");
                } else {
                    assert!(!bar.contains("取消"), "{at}");
                    // 80 列起右边有预览，按键在列表这一栏里。
                    assert!(up.contains(above), "{at}");
                    assert_eq!(up.contains("Tab 补全"), above == KEYS, "{at}");
                }
            }
        }
    }
}

#[test]
fn keys_row_never_hides_the_picked_candidate() {
    // 6 行高时列表只有 3 行：标题、「＋ 新建」、一个候选，按键那行让位。
    for h in 6..30 {
        let mut app = demo_app(Vendor::Claude);
        press(&mut app, 'm');
        for want in shown(&app) {
            app.key(key(KeyCode::Down));
            let text = dump(&render(&mut app, 45, h));
            assert_eq!(text.contains("Tab 补全"), h >= 7, "{h} 行：{text}");
            assert!(
                text.lines()
                    .any(|l| l.starts_with('▎') && l.contains(want.as_str())),
                "{h} 行看不到选中的 {want}：{text}"
            );
        }
    }
}

#[test]
fn input_shows_target_only_when_no_new_row() {
    let root = tmp("arrow");
    let dir = root.join("already-there");
    fs::create_dir(&dir).unwrap();
    let mut app = app_in(&root);
    let bar = |app: &mut App, w| {
        let text = dump(&render(app, w, 24));
        text.lines().last().unwrap_or_default().to_owned()
    };
    // 目录已经有了：没有「＋ 新建」行，也没选候选，输入框写 ⏎ 会去哪；窄了截中间，看得到末尾。
    typed(&mut app, "already-there");
    let wide = bar(&mut app, 250);
    assert!(wide.contains(&format!("→ {}", dir.display())), "{wide}");
    for w in [120, 60, 45] {
        let bar = bar(&mut app, w);
        let (input, to) = bar.split_once("  → ").expect("写着去哪");
        assert!(input.ends_with("already-there▏"), "{w} 列：{bar}");
        let shown = to.split_whitespace().next().unwrap_or_default();
        assert!(
            shown.contains('…') && shown.ends_with("here"),
            "{w} 列：{bar}"
        );
    }
    // 剩下的地方写不出目录就不写。
    assert!(!bar(&mut app, 38).contains('→'));
    // 要新建的：只在「＋ 新建」那行写，宽窄都不重复。
    typed(&mut app, "x");
    for w in [250, 80, 45, 30] {
        let bar = bar(&mut app, w);
        assert!(!bar.contains('→'), "{w} 列：{bar}");
    }
}

// ---- e：项目显示名 ----

fn projects(entries: &[(&str, ProjectNote)]) -> HashMap<PathBuf, ProjectNote> {
    entries
        .iter()
        .map(|(d, n)| (PathBuf::from(d), n.clone()))
        .collect()
}

fn named(name: &str) -> ProjectNote {
    ProjectNote {
        name: Some(name.to_owned()),
        ..ProjectNote::default()
    }
}

#[test]
fn e_on_project_header_renames_project() {
    let mut app = demo_app(Vendor::Claude);
    select_header(&mut app, "/Users/demo/projects/blog");
    press(&mut app, 'e');
    assert_eq!(
        app.prompt,
        Some(Prompt::RenameProject {
            project: PathBuf::from("/Users/demo/projects/blog"),
            text: "blog".to_owned()
        })
    );
    let text = dump(&render(&mut app, 120, 30));
    assert!(text.contains("项目显示名  blog"), "{text}");
    assert!(text.contains("留空恢复目录名"), "{text}");
    for _ in 0..4 {
        app.key(key(KeyCode::Backspace));
    }
    typed(&mut app, "博客");
    assert_eq!(
        app.key(key(KeyCode::Enter)),
        vec![Effect::AnnotateProject {
            project: PathBuf::from("/Users/demo/projects/blog"),
            edit: ProjectEdit::Rename(Some("博客".to_owned()))
        }]
    );
    // 清空恢复原名。
    press(&mut app, 'e');
    app.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(
        app.key(key(KeyCode::Enter)),
        vec![Effect::AnnotateProject {
            project: PathBuf::from("/Users/demo/projects/blog"),
            edit: ProjectEdit::Rename(None)
        }]
    );
    // 对话上的 e 还是改对话的名字；非项目组标题上说一句。
    app.key(key(KeyCode::Right));
    app.key(key(KeyCode::Down));
    press(&mut app, 'e');
    assert!(matches!(app.prompt, Some(Prompt::Rename { .. })));
    app.key(key(KeyCode::Esc));
    app.key(key(KeyCode::Home));
    assert!(press(&mut app, 'e').is_empty());
    assert!(app.prompt.is_none());
    assert_eq!(app.status.as_deref(), Some("选中一个项目组再按"));
}

#[test]
fn display_name_shows_in_list_and_preview() {
    let mut app = demo_app(Vendor::Claude);
    app.set_projects(projects(&[
        ("/Users/demo/projects/blog", named("博客")),
        ("/Users/demo/notes", named("笔记本")),
    ]));
    let blog = app
        .list()
        .groups
        .iter()
        .find(|g| g.key == GroupKey::Project("/Users/demo/projects/blog".into()))
        .unwrap();
    assert_eq!(blog.label, "博客");
    select_header(&mut app, "/Users/demo/projects/blog");
    let text = dump(&render(&mut app, 120, 30));
    assert!(text.contains("▸ 博客"), "列表组标题：{text}");
    // 预览：显示名 + 真实路径。
    assert!(text.contains("~/projects/blog"), "{text}");
    // 置顶组里的对话（混着项目）右边写的是显示名。
    assert!(text.contains("笔记本"), "{text}");
    assert_eq!(
        app.project_label(Path::new("/Users/demo/projects/blog")),
        "博客"
    );
    assert_eq!(
        app.project_label(Path::new("/Users/demo/projects/api")),
        "api"
    );
}

#[test]
fn display_name_is_stored_and_used_as_tab_title_prefix() {
    let dir = tmp("label");
    let index = Index::open(&dir, Vec::new()).unwrap();
    let blog = Path::new("/Users/demo/projects/blog");
    let label = |i: &Index| project_label(blog, &i.projects());
    assert_eq!(label(&index), "blog");
    index
        .annotate_project(blog, ProjectEdit::Rename(Some("博客".into())))
        .unwrap();
    // 重开还在；标签页标题和托管标题前缀都拿它拼。
    let index = Index::open(&dir, Vec::new()).unwrap();
    assert_eq!(label(&index), "博客");
    assert_eq!(
        opener::tab_title(Vendor::Claude, &label(&index), Some("RSS 初稿")),
        format!("{} 博客 · RSS 初稿", Vendor::Claude.mark())
    );
    index
        .annotate_project(blog, ProjectEdit::Rename(None))
        .unwrap();
    assert_eq!(
        opener::tab_title(Vendor::Pi, &label(&index), None),
        format!("{} blog", Vendor::Pi.mark())
    );
}

// ---- a：整组归档 ----

#[test]
fn a_on_project_header_archives_whole_group() {
    let mut app = demo_app(Vendor::Claude);
    select_header(&mut app, "/Users/demo/projects/blog");
    let before: Vec<_> = app.list().entries.iter().map(|e| e.note.clone()).collect();
    assert_eq!(
        press(&mut app, 'a'),
        vec![Effect::AnnotateProject {
            project: PathBuf::from("/Users/demo/projects/blog"),
            edit: ProjectEdit::Archive(true)
        }]
    );
    assert!(app.status.as_deref().unwrap().contains("再按 a 取消"));
    // 运行层存好、换上标注后：blog 排到「归档」后面，不编号，标「已归档」，选中还跟着它。
    app.set_projects(projects(&[(
        "/Users/demo/projects/blog",
        ProjectNote {
            archived: true,
            ..ProjectNote::default()
        },
    )]));
    let groups = &app.list().groups;
    let keys: Vec<&GroupKey> = groups.iter().map(|g| &g.key).collect();
    let at = |k: &GroupKey| keys.iter().position(|x| *x == k).unwrap();
    let blog = GroupKey::Project("/Users/demo/projects/blog".into());
    assert!(at(&blog) > at(&GroupKey::Archived), "{keys:?}");
    let g = &groups[at(&blog)];
    assert_eq!((g.number, g.hint.as_deref()), (None, Some("已归档")));
    assert_eq!(g.items.len(), 2, "组里的对话都跟着");
    // 后面的项目组编号往前挪。
    let api = &groups[at(&GroupKey::Project("/Users/demo/projects/api".into()))];
    assert_eq!(api.number, Some(2));
    assert_eq!(app.selected_group().unwrap().key, blog);
    let notes: Vec<_> = app.list().entries.iter().map(|e| e.note.clone()).collect();
    assert_eq!(before, notes, "对话本身的标注不动");
    let text = dump(&render(&mut app, 120, 30));
    assert!(text.contains("blog  已归档"), "{text}");
    assert!(text.contains("a  移出归档"), "{text}");

    // 再按取消。
    assert_eq!(
        press(&mut app, 'a'),
        vec![Effect::AnnotateProject {
            project: PathBuf::from("/Users/demo/projects/blog"),
            edit: ProjectEdit::Archive(false)
        }]
    );
    // 对话上的 a 还是归档那一条；折叠组标题上说一句。
    app.key(key(KeyCode::Home));
    select_id(&mut app, "c-shop-2");
    assert!(matches!(
        press(&mut app, 'a').as_slice(),
        [Effect::Annotate { .. }]
    ));
    app.key(key(KeyCode::Home));
    assert!(press(&mut app, 'a').is_empty());
    assert_eq!(app.status.as_deref(), Some("选中一个项目组再按"));
}
