//! 测试的临时目录用完就删（`tests/test_dir`）：断言失败也删，删不掉不让用例失败；别处不许绕过它自己建。

mod test_dir;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

use regex::Regex;
use test_dir::TestDir;

fn chmod(p: &Path, mode: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn removed_when_the_value_goes_out_of_scope() {
    let path = {
        let dir = TestDir::new("scope");
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/c"), "x").unwrap();
        dir.to_path_buf()
    };
    assert!(!path.exists());

    // 换成里面的路径之后，删的还是整个目录。
    let inner = TestDir::new("inner").at("sub/file");
    let root = inner.parent().unwrap().parent().unwrap().to_owned();
    assert!(root.is_dir());
    assert!(!inner.parent().unwrap().exists(), "at 不建目录");
    drop(inner);
    assert!(!root.exists());

    // 同名的各用各的。
    let (a, b) = (TestDir::short("same"), TestDir::short("same"));
    assert_ne!(*a, *b);
}

/// 断言失败（panic）时也删，里面有改成只读、没来得及改回来的目录也一样。
#[test]
fn removed_when_the_test_panics() {
    let (tx, rx) = mpsc::channel();
    let failed = thread::spawn(move || {
        let dir = TestDir::new("panic");
        let locked = dir.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("f"), "x").unwrap();
        chmod(&locked, 0o000);
        tx.send(dir.to_path_buf()).unwrap();
        assert!(!dir.is_dir(), "故意失败");
    })
    .join();
    let dir = rx.recv().unwrap();
    assert!(failed.is_err(), "这条线程该 panic");
    assert!(!dir.exists(), "{} 没删", dir.display());
}

#[test]
fn failing_to_remove_does_not_fail_the_test() {
    let parent = TestDir::new("stuck");
    let child = TestDir::new_in(&parent, "child");
    let path = child.to_path_buf();
    chmod(&parent, 0o500);
    drop(child);
    chmod(&parent, 0o700);
    assert!(path.is_dir(), "上级目录不可写，删不掉");
}

/// 一份源码里绕过 [`TestDir`] 的写法：（第几行，为什么不行）。注释不算。
fn bypasses(code: &str) -> Vec<(usize, &'static str)> {
    const OWN: &str =
        "临时目录用 tests/test_dir 的 TestDir（TestDir::new，放 socket 的 TestDir::short）";
    let rules = [
        (r"\benv::temp_dir\b|\btemp_dir\(\s*\)", OWN),
        (r#""TMP[D]IR""#, OWN),
        (r"\bmkd?temp\b", OWN),
        (r#""(/private)?(/var)?/tmp/[^"]*\{"#, OWN),
        (
            r"\bTestDir::\w+\((?:[^()]|\([^()]*\))*\)\s*\.join\(",
            "这样写这一句完了目录就删了，用 .at(…)",
        ),
    ];
    // 注释换成空行，行号不变。
    let code: String = code
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("//") {
                "\n".to_owned()
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    let mut found = Vec::new();
    for (pattern, why) in rules {
        for m in Regex::new(pattern).unwrap().find_iter(&code) {
            found.push((code[..m.start()].matches('\n').count() + 1, why));
        }
    }
    found
}

#[test]
fn bypasses_are_recognised() {
    // 拆开写，免得扫到这个文件自己。
    for code in [
        concat!("let d = std::env::temp", "_dir().join(name);"),
        concat!("let d = env::temp", "_dir();"),
        concat!("use std::env::temp", "_dir;"),
        concat!("let d = temp", "_dir();"),
        concat!("let d = std::env::var_os(\"TMP", "DIR\");"),
        concat!("libc::mkd", "temp(p);"),
        concat!("PathBuf::from(format!(\"/tm", "p/ht-{}\", pid))"),
        concat!("format!(\n    \"/private/tm", "p/x-{pid}\",\n)"),
        concat!(
            "let root = TestDir::new(&format!(\"a-{n}\")).",
            "join(\"x\");"
        ),
        concat!("let root = TestDir::short(\"a\")\n    .", "join(\"x\");"),
    ] {
        assert_eq!(bypasses(code).len(), 1, "{code}");
    }
    for code in [
        "let root = TestDir::new(\"a\").at(\"x\");",
        "let d = TestDir::new(\"a\");\nlet p = d.join(\"x\");",
        "cwd: PathBuf::from(\"/tmp/proj\"),",
        concat!("    // 别用 env::temp", "_dir()"),
    ] {
        assert_eq!(bypasses(code), [], "{code}");
    }
    assert_eq!(
        bypasses(concat!("// 一\n\nlet d = temp", "_dir();"))[0].0,
        3
    );
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().map(Result::unwrap) {
        let p = e.path();
        if e.file_type().unwrap().is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// 新写的测试再绕过 `TestDir` 自己建临时目录，这条就失败（产品代码目前不用临时目录，一起扫）。
#[test]
fn only_test_dir_creates_temp_dirs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("tests"), &mut files);
    assert!(files.len() > 100, "只扫到 {} 个文件", files.len());
    let own = root.join("tests/test_dir/mod.rs");
    let mut found = Vec::new();
    for f in files.iter().filter(|f| **f != own) {
        for (line, why) in bypasses(&fs::read_to_string(f).unwrap()) {
            found.push(format!(
                "{}:{line} {why}",
                f.strip_prefix(root).unwrap().display()
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}
