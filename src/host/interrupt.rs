//! 中断恢复的记录：`running.json` 记着有进程在跑的对话（原子写），正常退出就移除；
//! 守护进程启动时（已拿到锁，说明上一个已经不在）把里面剩下的转进 `interrupted.json`。

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::protocol::RunRecord;
use crate::core::SessionId;

pub fn running_path(dir: &Path) -> PathBuf {
    dir.join("running.json")
}

pub fn interrupted_path(dir: &Path) -> PathBuf {
    dir.join("interrupted.json")
}

/// 一组记录，按对话 id 排好、去重。
pub type Records = BTreeMap<SessionId, RunRecord>;

/// 读一份记录。文件不在算空；内容坏了报错（带路径）。
/// 文件可能是别的版本写的：不认识的字段忽略；单条读不懂（比如更新的版本加了新厂商）就跳过那条、记日志，其余照读。
pub fn load(path: &Path) -> io::Result<Records> {
    let text = match fs::read(path) {
        Ok(t) => t,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Records::new()),
        Err(e) => return Err(with_path(e, path)),
    };
    let list: Vec<serde_json::Value> = serde_json::from_slice(&text).map_err(|e| {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("{}: 格式不对: {e}", path.display()),
        )
    })?;
    Ok(list
        .into_iter()
        .filter_map(|v| match serde_json::from_value::<RunRecord>(v) {
            Ok(r) => Some((r.id.clone(), r)),
            Err(e) => {
                eprintln!(
                    "huitai daemon: {}: 跳过一条读不懂的记录: {e}",
                    path.display()
                );
                None
            }
        })
        .collect())
}

/// 原子写：先写同目录临时文件并落盘，再改名盖过去。没有记录时删掉文件。
pub fn save(path: &Path, records: &Records) -> io::Result<()> {
    if records.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(with_path(e, path)),
            _ => Ok(()),
        };
    }
    let list: Vec<&RunRecord> = records.values().collect();
    let json = serde_json::to_vec_pretty(&list).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| with_path(e, &tmp))?;
    f.write_all(&json).map_err(|e| with_path(e, &tmp))?;
    f.sync_all().map_err(|e| with_path(e, &tmp))?;
    fs::rename(&tmp, path).map_err(|e| with_path(e, path))
}

/// 守护进程启动时调用（必须已拿到锁）：上一个守护进程留在 `running.json` 里的条目并进「被中断」，
/// 清空 `running.json`，返回全部被中断的对话（停着等你的不算，见 `RunRecord::idle`）。`running.json` 坏了就当它是空的（记日志），不挡守护进程启动。
/// 新转进来的记下此刻为被中断时刻（`interrupted_at`）；旧版写的、没有这个时刻的，用 `interrupted.json`
/// 的修改时间补上（读不到用此刻，偏晚、宁可少判「别处接着做过」），补过就存回去。
pub fn take_over(dir: &Path) -> io::Result<Records> {
    let running = running_path(dir);
    let left = load(&running).unwrap_or_else(|e| {
        eprintln!("huitai daemon: {e}，当作没有在跑的对话");
        Records::new()
    });
    let path = interrupted_path(dir);
    let mut interrupted = load(&path).unwrap_or_else(|e| {
        eprintln!("huitai daemon: {e}，被中断列表从空开始");
        Records::new()
    });
    let now = unix_secs(SystemTime::now());
    let mut changed = false;
    if interrupted.values().any(|r| r.interrupted_at == 0) {
        let file_time = fs::metadata(&path)
            .and_then(|m| m.modified())
            .map_or(now, unix_secs);
        for r in interrupted.values_mut().filter(|r| r.interrupted_at == 0) {
            r.interrupted_at = file_time;
            changed = true;
        }
    }
    let (mut idle, mut busy) = (0, 0);
    for (id, mut r) in left {
        // 停着等你的没有活做到一半：不列进被中断，对话照常在列表里。
        if r.idle {
            idle += 1;
            continue;
        }
        busy += 1;
        r.interrupted_at = now;
        interrupted.insert(id, r);
        changed = true;
    }
    if changed {
        save(&path, &interrupted)?;
    }
    if busy + idle > 0 {
        eprintln!(
            "huitai daemon: 上一个守护进程没收尾：{busy} 条在跑的记成被中断，{idle} 条停着等你的不算"
        );
    }
    save(&running, &Records::new())?;
    Ok(interrupted)
}

fn unix_secs(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn with_path(e: io::Error, path: &Path) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Vendor;
    use crate::test_dir::TestDir;

    fn rec(id: &str, at: u64) -> RunRecord {
        RunRecord {
            id: SessionId::from(id),
            vendor: Vendor::Codex,
            project: "shop".to_owned(),
            cwd: PathBuf::from("/p/shop"),
            started_at: at,
            interrupted_at: 0,
            idle: false,
        }
    }

    fn records(list: &[RunRecord]) -> Records {
        list.iter().map(|r| (r.id.clone(), r.clone())).collect()
    }

    #[test]
    fn save_load_round_trips_and_empty_removes_file() {
        let d = TestDir::new("rt");
        let p = running_path(&d);
        let r = records(&[rec("a", 1), rec("b", 2)]);
        save(&p, &r).unwrap();
        assert_eq!(load(&p).unwrap(), r);
        assert!(!p.with_extension("json.tmp").exists());
        save(&p, &Records::new()).unwrap();
        assert!(!p.exists());
        assert!(load(&p).unwrap().is_empty());
    }

    #[test]
    fn take_over_moves_running_into_interrupted() {
        let d = TestDir::new("take");
        let mut old = rec("old", 1);
        old.interrupted_at = 3;
        let mut stale_a = rec("a", 1);
        stale_a.interrupted_at = 3;
        save(&interrupted_path(&d), &records(&[old.clone(), stale_a])).unwrap();
        save(&running_path(&d), &records(&[rec("a", 5), rec("b", 6)])).unwrap();
        let before = unix_secs(SystemTime::now());
        let got = take_over(&d).unwrap();
        // 同一条以新的那次为准，旧的被中断条目保留（连同它的被中断时刻）。
        assert_eq!(
            got.values()
                .map(|r| (r.id.as_str(), r.started_at))
                .collect::<Vec<_>>(),
            [("a", 5), ("b", 6), ("old", 1)]
        );
        assert_eq!(got[&SessionId::from("old")], old);
        // 新转进来的记下此刻为被中断时刻。
        for id in ["a", "b"] {
            assert!(got[&SessionId::from(id)].interrupted_at >= before, "{id}");
        }
        assert_eq!(load(&interrupted_path(&d)).unwrap(), got);
        assert!(!running_path(&d).exists());
        // 再启动一次（中间没有对话在跑）：不新增，时刻不变。
        assert_eq!(take_over(&d).unwrap(), got);
    }

    /// 旧版写的被中断记录没有 `interrupted_at`：照读，用文件修改时间补上并存回去。
    #[test]
    fn old_records_get_the_file_time_as_interrupted_at() {
        let d = TestDir::new("old-int");
        let p = interrupted_path(&d);
        fs::write(
            &p,
            r#"[{"id":"a","vendor":"claude","project":"shop","cwd":"/p/shop","started_at":7}]"#,
        )
        .unwrap();
        let file_time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(file_time)
            .unwrap();
        assert_eq!(load(&p).unwrap()[&SessionId::from("a")].interrupted_at, 0);
        let got = take_over(&d).unwrap();
        assert_eq!(got[&SessionId::from("a")].interrupted_at, 1_700_000_000);
        // 写回了文件：下次启动不再按（已经变了的）修改时间重算。
        assert_eq!(load(&p).unwrap(), got);
        assert_eq!(take_over(&d).unwrap(), got);
    }

    /// 别的版本写的记录：多出来的字段忽略，读不懂的单条跳过，其余照读。
    #[test]
    fn records_from_other_versions_are_readable() {
        let d = TestDir::new("compat");
        let p = running_path(&d);
        fs::write(
            &p,
            r#"[
              {"id":"a","vendor":"claude","project":"shop","cwd":"/p/shop","started_at":7,"future_field":{"x":1}},
              {"id":"b","vendor":"not-a-vendor","project":"shop","cwd":"/p/shop","started_at":8},
              {"id":"c","vendor":"pi","project":"shop","cwd":"/p/shop","started_at":9}
            ]"#,
        )
        .unwrap();
        let got = load(&p).unwrap();
        assert_eq!(
            got.keys().map(SessionId::as_str).collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert_eq!(got[&SessionId::from("a")].vendor, Vendor::Claude);
        assert_eq!(got[&SessionId::from("c")].started_at, 9);
    }

    #[test]
    fn broken_running_file_does_not_block_start() {
        let d = TestDir::new("broken");
        fs::write(running_path(&d), "{not json").unwrap();
        assert!(take_over(&d).unwrap().is_empty());
        assert!(!running_path(&d).exists());
    }
}
