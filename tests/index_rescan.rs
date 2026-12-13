//! 后台线程：界面要求重扫某家时补建正文（审计第 16 条）、别的会话台先写进缓存的变化也告诉界面（第 17 条）、
//! 启动时还没有的厂商目录建出来后能跟上（第 18 条）。

mod index_common;
mod test_dir;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, UNIX_EPOCH};

use huitai::core::{Session, SessionId, Vendor};
use huitai::index::{Index, Update};
use huitai::sources::{
    ClaudeSource, Command, PiSource, PreviewMessage, Role, Scan, Source, Transcript, Trash,
    TrashEntry,
};
use index_common::{Env, PROJECT, assistant_line, ids, user_line};
use test_dir::TestDir;

/// 等到 `want` 返回真，最多 `secs` 秒；期间把消息都收掉。
fn wait_for(rx: &Receiver<Update>, secs: u64, mut want: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if want() {
            return true;
        }
        let _ = rx.recv_timeout(Duration::from_millis(100));
    }
    want()
}

/// 等某条消息，最多 `secs` 秒。
fn wait_update(rx: &Receiver<Update>, secs: u64, want: &Update) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(u) if &u == want => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

fn drain(rx: &Receiver<Update>) {
    while rx.recv_timeout(Duration::from_millis(500)).is_ok() {}
}

// ---- 第 16 条 ----

/// 不按文件组织、不在厂商目录留痕的来源（像 Codex 的隐藏）：`hidden` 时扫不到这条。
struct Hideable {
    hidden: Arc<AtomicBool>,
    /// 监听的目录（空的，测试里不往里写）。
    root: PathBuf,
}

const SECRET: &str = "独角鲸发票";

impl Source for Hideable {
    fn vendor(&self) -> Vendor {
        Vendor::Codex
    }
    fn scan(&self) -> Scan {
        let sessions = if self.hidden.load(Ordering::SeqCst) {
            Vec::new()
        } else {
            vec![Session {
                vendor: Vendor::Codex,
                id: SessionId::from("x"),
                cwd: PathBuf::from("/Users/demo/projects/shop"),
                path: PathBuf::from("/nonexistent/x.jsonl"),
                title: Some("修购物车".into()),
                git_branch: None,
                last_active: UNIX_EPOCH + Duration::from_secs(1_000),
                message_count: 1,
                automatic: false,
                account: String::new(),
            }]
        };
        Scan {
            sessions,
            ..Scan::default()
        }
    }
    fn load_preview(&self, _: &Session, _: usize) -> io::Result<Vec<PreviewMessage>> {
        Ok(vec![PreviewMessage {
            role: Role::User,
            text: format!("顺便查一下{SECRET}"),
            at: None,
        }])
    }
    fn load_transcript(&self, _: &Session) -> io::Result<Transcript> {
        Ok(Transcript::default())
    }
    fn count_messages(&self, s: &Session) -> io::Result<usize> {
        Ok(s.message_count)
    }
    fn resume_cmd(&self, _: &Session) -> Command {
        unimplemented!("测试不用")
    }
    fn new_cmd(&self, _: &Path) -> Command {
        unimplemented!("测试不用")
    }
    fn trash(&self, _: &Session) -> io::Result<TrashEntry> {
        unimplemented!("测试不用")
    }
    fn restore(&self, _: &TrashEntry) -> io::Result<()> {
        unimplemented!("测试不用")
    }
    fn watch_roots(&self) -> Vec<PathBuf> {
        vec![self.root.clone()]
    }
}

/// 隐藏再恢复一条只有正文里有关键词的对话：界面自己重扫了列表，厂商目录没有任何变化，
/// 告诉后台线程重扫这家后正文搜索就能命中，并收到 Listed 和 Searchable。
#[test]
fn rescanner_rebuilds_bodies_without_any_file_change() {
    let dir = TestDir::new("rescan-bodies");
    let hidden = Arc::new(AtomicBool::new(false));
    let root = dir.join("codex");
    fs::create_dir_all(&root).unwrap();
    let src = Hideable {
        hidden: hidden.clone(),
        root,
    };
    let index = Index::open(&dir.join("data"), vec![Box::new(src)]).unwrap();
    let (bg, rx) = index.start();
    let found = || !index.search(Vendor::Codex, SECRET, 10).unwrap().is_empty();
    assert!(wait_for(&rx, 10, found), "首扫后正文没进索引");
    drain(&rx);

    // 界面删除、恢复：各自同步重扫这一家（jobs.rs 的 relist），正文随行删掉。
    hidden.store(true, Ordering::SeqCst);
    index.refresh_vendor(Vendor::Codex);
    assert!(!found());
    hidden.store(false, Ordering::SeqCst);
    index.refresh_vendor(Vendor::Codex);
    assert_eq!(ids(&index.list(Vendor::Codex).unwrap()), ["x"]);
    assert!(!found(), "正文要等后台补建");

    bg.rescanner().vendor(Vendor::Codex);
    assert!(
        wait_update(&rx, 10, &Update::Listed(Vendor::Codex)),
        "重扫后要发 Listed"
    );
    assert!(
        wait_update(&rx, 10, &Update::Searchable),
        "补建正文后要发 Searchable"
    );
    assert!(found(), "恢复的对话正文搜不到");
}

// ---- 第 17 条 ----

/// 两个会话台共用缓存库：A 先把新文件扫进缓存，B 再处理同一个文件事件时自己没读到变化，
/// 也要告诉界面重读列表。
#[test]
fn listed_is_sent_when_another_board_wrote_the_change_first() {
    let env = Env::new("rescan-two-boards");
    env.write_session("a", "修购物车", "好");
    let a = env.open();
    let b = env.open();
    let (bg, rx) = b.start();
    assert!(
        wait_for(&rx, 10, || !b
            .search(Vendor::Claude, "购物车", 10)
            .unwrap()
            .is_empty()),
        "B 首扫没建好"
    );
    drain(&rx);

    // B 攒事件要等 300ms，A 同步扫完只要几毫秒：A 先写进缓存。
    env.write_session("b", "加优惠券", "好");
    a.refresh();
    assert_eq!(ids(&a.list(Vendor::Claude).unwrap()), ["a", "b"]);
    assert!(
        wait_update(&rx, 10, &Update::Listed(Vendor::Claude)),
        "A 先写进缓存后，B 没让界面重读"
    );
    assert_eq!(ids(&b.list(Vendor::Claude).unwrap()), ["a", "b"]);
    drop(bg);
}

/// 审计第 17 条（再修）：库版本是全库共用的。A 先把一条 Claude 和一条 pi 对话都扫进缓存，B 再处理这两家的
/// 文件事件：两家都要发 Listed，不能处理完第一家记下新版本、第二家就漏了。
#[test]
fn listed_is_sent_for_every_vendor_another_board_changed() {
    let env = Env::new("rescan-two-vendors");
    let pi_root = env.root.join("pi/sessions");
    let pi_dir = pi_root.join("--Users-demo-projects-blog--");
    fs::create_dir_all(&pi_dir).unwrap();
    let open = || {
        let claude = ClaudeSource::new(env.projects(), Trash::new(env.root.join("trash")));
        let pi = PiSource::new(&pi_root, Trash::new(env.root.join("trash")));
        Index::open(&env.data(), vec![Box::new(claude), Box::new(pi)]).unwrap()
    };
    let a = open();
    let b = open();
    let (bg, rx) = b.start();
    std::thread::sleep(Duration::from_millis(800));
    drain(&rx);

    // B 攒事件要等 300ms，A 同步扫完只要几毫秒：两家都由 A 先写进缓存。
    env.write_session("a", "修购物车", "好");
    let pi_file = "2026-11-20T10-00-00-000Z_aaaaaaaa-0000-4000-8000-000000000001.jsonl";
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/pi/sessions/--Users-demo-projects-blog--")
            .join(pi_file),
        pi_dir.join(pi_file),
    )
    .unwrap();
    a.refresh();
    assert_eq!(ids(&a.list(Vendor::Claude).unwrap()), ["a"]);
    assert_eq!(a.list(Vendor::Pi).unwrap().len(), 1);

    let mut got = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !(got.contains(&Update::Listed(Vendor::Claude))
        && got.contains(&Update::Listed(Vendor::Pi)))
    {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match rx.recv_timeout(left) {
            Ok(u) => got.push(u),
            Err(_) => break,
        }
    }
    assert!(
        got.contains(&Update::Listed(Vendor::Claude)) && got.contains(&Update::Listed(Vendor::Pi)),
        "两家都要让界面重读：{got:?}"
    );
    drop(bg);
}

// ---- 第 18 条 ----

/// 启动时厂商目录还不存在（`claude/projects` 和上一级都没有）：建出来、写进对话后，能收到 Listed、列出来。
#[test]
fn root_created_after_start_is_watched() {
    let dir = TestDir::new("rescan-late-root");
    let projects = dir.join("claude/projects");
    let src = ClaudeSource::new(projects.clone(), Trash::new(dir.join("trash")));
    let index = Index::open(&dir.join("data"), vec![Box::new(src)]).unwrap();
    let (bg, rx) = index.start();
    // 首扫：什么都没有。
    std::thread::sleep(Duration::from_millis(800));
    drain(&rx);

    let project = projects.join(PROJECT);
    fs::create_dir_all(&project).unwrap();
    let mut f = fs::File::create(project.join("a.jsonl")).unwrap();
    writeln!(
        f,
        "{}",
        user_line("a", "修购物车", "2026-11-01T09:00:00.000Z")
    )
    .unwrap();
    writeln!(f, "{}", assistant_line("好", "2026-11-01T09:00:05.000Z")).unwrap();
    drop(f);

    assert!(
        wait_update(&rx, 10, &Update::Listed(Vendor::Claude)),
        "目录建出来后没收到 Listed"
    );
    assert!(wait_for(&rx, 10, || ids(&index
        .list(Vendor::Claude)
        .unwrap())
        == ["a"]));

    // 之后的新文件照常跟上（已经换成递归监听）。
    let mut f = fs::File::create(project.join("b.jsonl")).unwrap();
    writeln!(
        f,
        "{}",
        user_line("b", "加优惠券", "2026-11-01T10:00:00.000Z")
    )
    .unwrap();
    drop(f);
    assert!(
        wait_for(&rx, 10, || ids(&index.list(Vendor::Claude).unwrap())
            == ["a", "b"]),
        "递归监听没接上"
    );
    drop(bg);
}
