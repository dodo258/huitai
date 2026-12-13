//! 查最新版并缓存：每家每 20 小时最多问一次，每个请求 10 秒超时，失败不报、沿用上次查到的。
//! 缓存在会话台数据目录的 `cli-versions.json`，按厂商记数据源、上次查的时间、查到的版本和 ETag。

use std::collections::BTreeMap;
use std::env::consts::ARCH;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::core::{http, release};

use super::detect::Install;
use super::latest::{Bases, Feed, feed_for};

pub const CACHE_FILE: &str = "cli-versions.json";
/// 每家多久查一次（和 Codex 自己查新版的间隔一样）。
pub const CHECK_EVERY: Duration = Duration::from_secs(20 * 60 * 60);
/// 每个请求的超时。
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// 厂商 → 上次查到的。
type Cache = BTreeMap<String, Entry>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    /// 跟哪个数据源比的（[`Feed::key`]）；装法换了就作废。
    feed: String,
    checked_at: u64,
    latest: Option<String>,
    etag: Option<String>,
}

/// 一家查完的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub install: Install,
    /// 这种装法的最新版；没查到（没数据源、从没查成功过）是 `None`。
    pub latest: Option<String>,
}

impl Status {
    /// 比本机新的最新版。版本号认不出（预发布后缀之类）不算新，免得误报。
    pub fn newer(&self) -> Option<&str> {
        let latest = self.latest.as_deref()?;
        self.install.older_than(latest).then_some(latest)
    }
}

/// 给每家查最新版：缓存里同一个数据源、不满 20 小时的直接用；到期的并行去问，问完写回缓存。
pub fn check(
    data_dir: &Path,
    installs: Vec<Install>,
    now: u64,
    bases: &Bases,
    timeout: Duration,
) -> Vec<Status> {
    let mut cache = load(data_dir);
    let mut changed = false;
    let out = thread::scope(|s| {
        let jobs: Vec<_> = installs
            .into_iter()
            .map(|install| {
                let feed = feed_for(&install, ARCH);
                let old = feed.as_ref().and_then(|f| cached(&cache, &install, f));
                let job = feed
                    .clone()
                    .filter(|_| {
                        release::due_after(old.as_ref().map(|e| e.checked_at), now, CHECK_EVERY)
                    })
                    .map(|feed| {
                        let etag = old.as_ref().and_then(|e| e.etag.clone());
                        s.spawn(move || ask(&feed, bases, etag.as_deref(), timeout))
                    });
                (install, feed, old, job)
            })
            .collect();
        jobs.into_iter()
            .map(|(install, feed, old, job)| {
                let Some(job) = job else {
                    return Status {
                        install,
                        latest: old.and_then(|e| e.latest),
                    };
                };
                let mut entry = old.unwrap_or_default();
                entry.feed = feed.map(|f| f.key()).unwrap_or_default();
                entry.update(job.join().ok().flatten(), now);
                cache.insert(install.vendor.key().to_owned(), entry.clone());
                changed = true;
                Status {
                    install,
                    latest: entry.latest,
                }
            })
            .collect()
    });
    if changed {
        save(data_dir, &cache);
    }
    out
}

/// 马上重查一家的最新版，不看 20 小时缓存（升之前用：装法不能指定版本的，装上的是它那边此刻的最新版）。
/// 查到的写回缓存，界面和 `ai doctor` 跟着变；没问到是 `None`，缓存不动。
pub(super) fn recheck(
    data_dir: &Path,
    install: &Install,
    now: u64,
    bases: &Bases,
    timeout: Duration,
) -> Option<String> {
    let feed = feed_for(install, ARCH)?;
    let mut cache = load(data_dir);
    let mut entry = cached(&cache, install, &feed).unwrap_or_default();
    let fresh = ask(&feed, bases, entry.etag.as_deref(), timeout)?;
    entry.feed = feed.key();
    entry.update(Some(fresh), now);
    let latest = entry.latest.clone();
    cache.insert(install.vendor.key().to_owned(), entry);
    save(data_dir, &cache);
    latest
}

impl Entry {
    /// 记下这次问的结果：304（没变）或失败（`None`）沿用上次的。
    fn update(&mut self, fresh: Option<Answer>, now: u64) {
        self.checked_at = now;
        if let Some((latest, etag)) = fresh {
            if latest.is_some() {
                self.latest = latest;
            }
            if etag.is_some() {
                self.etag = etag;
            }
        }
    }
}

fn load(data_dir: &Path) -> Cache {
    fs::read(data_dir.join(CACHE_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// 这家在缓存里的那条；换了数据源（装法变了）的不算。
fn cached(cache: &Cache, install: &Install, feed: &Feed) -> Option<Entry> {
    cache
        .get(install.vendor.key())
        .filter(|e| e.feed == feed.key())
        .cloned()
}

/// 写不进去只是下次再问一次，不打扰。先写临时文件再改名，两个会话台同时写也不会写出半个文件。
fn save(data_dir: &Path, cache: &Cache) {
    let tmp = data_dir.join(format!(".{CACHE_FILE}.{}", std::process::id()));
    let _ = fs::create_dir_all(data_dir)
        .and_then(|()| fs::write(&tmp, serde_json::to_vec_pretty(cache).unwrap_or_default()))
        .and_then(|()| fs::rename(&tmp, data_dir.join(CACHE_FILE)));
    let _ = fs::remove_file(&tmp);
}

/// 问到的（查到的版本，新的 ETag）；304 时版本是 `None`。
type Answer = (Option<String>, Option<String>);

/// 问一次；连不上、超时、格式不认识都是 `None`。
fn ask(feed: &Feed, bases: &Bases, etag: Option<&str>, timeout: Duration) -> Option<Answer> {
    let if_none = etag
        .filter(|_| feed.uses_etag())
        .map(|e| format!("If-None-Match: {e}"));
    let mut headers: Vec<&str> = feed.headers().to_vec();
    if let Some(h) = &if_none {
        headers.push(h);
    }
    let r = http::get(&feed.url(bases), &headers, None, timeout).ok()?;
    if r.status == 304 {
        return Some((None, None));
    }
    let latest = feed.parse(&r.body)?;
    Some((Some(latest), r.etag.filter(|_| feed.uses_etag())))
}
