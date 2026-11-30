//! 测试用的临时目录：值离开作用域就整个删掉，断言失败（panic）也删。`src/` 的单元测试和 `tests/` 都用这一份
//! （`src/lib.rs` 在 `cfg(test)` 下引它），不进发布产物。测试要落盘就用它，别处直接拿 `temp_dir()` 会被
//! `tests/temp_dirs.rs` 挡下。
//!
//! 目录要活到用完为止：`TestDir::new("x").join("y")` 这一句完了目录就没了，要里面的路径用 `at("y")`；
//! `let (_, src) = setup()` 也是当场就删，要写 `(_base, src)`。
//! 用到它的子进程、守护进程放在它后面声明（或放进同一个结构体、在那个结构体的 `Drop` 里停），这样先停再删。

#![allow(dead_code)]

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

static NEXT: AtomicU32 = AtomicU32::new(0);

const REMOVE_TRIES: u32 = 5;

/// 当路径用（`Deref` 到 [`Path`]）；离开作用域时删掉 `root` 整棵树。
#[derive(Debug)]
pub struct TestDir {
    root: PathBuf,
    path: PathBuf,
}

impl TestDir {
    /// 系统临时目录下的一个空目录。`name` 只为了出错时认得出是哪个用例，不用保证不重名。
    pub fn new(name: &str) -> Self {
        Self::new_in(&std::env::temp_dir(), name)
    }

    /// 里面要放 socket 的：macOS 的 socket 路径最长 103 字节，系统临时目录太长，放 `/tmp`。`name` 要短。
    pub fn short(name: &str) -> Self {
        Self::new_in(Path::new("/tmp"), name)
    }

    pub fn new_in(parent: &Path, name: &str) -> Self {
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!("huitai-{}-{n}-{name}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    return Self {
                        path: dir.clone(),
                        root: dir,
                    };
                }
                // 被强杀的进程留下的同名目录（进程号又轮到一次）：不动它，换下一个号。
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => panic!("建测试临时目录 {} 失败：{e}", dir.display()),
            }
        }
    }

    /// 换成里面的一个路径（不建），离开作用域还是删整个目录。
    pub fn at(mut self, rel: &str) -> Self {
        self.path.push(rel);
        self
    }

    /// 换成解开符号链接的路径（macOS 的 `/tmp`、`/var` 都是链接）。
    pub fn canonical(mut self) -> Self {
        self.path = fs::canonicalize(&self.path).unwrap();
        self
    }
}

impl Deref for TestDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<OsStr> for TestDir {
    fn as_ref(&self) -> &OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        for attempt in 1.. {
            match fs::remove_dir_all(&self.root) {
                Ok(()) => return,
                Err(e) if e.kind() == ErrorKind::NotFound => return,
                Err(e) if attempt == REMOVE_TRIES => {
                    eprintln!("测试临时目录 {} 没删掉：{e}", self.root.display());
                    return;
                }
                Err(_) => {
                    // 用例断言失败，改成只读的目录没来得及改回来；或进程内的守护线程正好在往里写，等它写完。
                    open_up(&self.root);
                    thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
}

/// 目录树里的目录都改成自己可读写（不跟随符号链接）。
fn open_up(dir: &Path) {
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            open_up(&e.path());
        }
    }
}
