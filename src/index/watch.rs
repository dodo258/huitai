//! 后台线程：先增量扫一遍三家、建全文索引，之后用 FSEvents（notify 的 macOS 后端）监听三家目录，
//! 有变化就增量扫那一家。事件攒一下再扫：最后一个事件后安静 300ms，或第一个事件后已过 1 秒。
//! 全文索引最多每 5 秒补一次，正在写的对话不会每秒重建。没事时线程阻塞在通道上，不占 CPU。
//! 还没建出来的厂商目录先不递归地监听它最近的已存在上级，建出来后补上递归监听、整家扫一遍。
//! 多开的会话台共用一个缓存库：扫描时看读连接的 `PRAGMA data_version`，别的会话台先写进去的变化也告诉界面。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::Index;
use crate::core::Vendor;

const QUIET: Duration = Duration::from_millis(300);
const MAX_WAIT: Duration = Duration::from_secs(1);
const BODY_INTERVAL: Duration = Duration::from_secs(5);

/// 后台线程发给界面的消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// 这一家的列表可能变了，重新 `list`。
    Listed(Vendor),
    /// 又有一批对话的正文能搜到了。
    Searchable,
    /// 扫描或监听出了问题（单个文件读不了、监听开不了等），给日志和 `ai doctor` 看。
    Problem(String),
}

enum Msg {
    Fs(Vec<PathBuf>),
    /// 监听报错（事件丢了等），整家重扫。
    Rescan,
    /// 界面删除、恢复、放回之后（厂商目录可能没动、不会有事件）：这家整家重扫、补建正文，
    /// 做完发 [`Update::Listed`] 和 [`Update::Searchable`]。
    Vendor(Vendor),
    Stop,
}

/// 让后台线程重扫某一家（见 [`Rescanner::vendor`]）。可以克隆、送到别的线程；后台线程停了就什么都不做。
#[derive(Clone)]
pub struct Rescanner {
    tx: Sender<Msg>,
}

impl Rescanner {
    /// 这一家整家重扫，文件没变的也补建正文；做完发 `Listed(v)` 和 `Searchable`。
    pub fn vendor(&self, v: Vendor) {
        let _ = self.tx.send(Msg::Vendor(v));
    }
}

/// 后台扫描和监听。丢掉它就停止监听并等线程退出。
pub struct Background {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Background {
    pub fn rescanner(&self) -> Rescanner {
        Rescanner {
            tx: self.tx.clone(),
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        // 线程收到 Stop 退出，监听跟着线程里的 `_watcher` 一起停。
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Index {
    /// 起后台线程：增量扫描、建全文索引、监听变化。变化通过返回的通道告诉界面。
    pub fn start(&self) -> (Background, Receiver<Update>) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let (up_tx, up_rx) = mpsc::channel::<Update>();

        let roots: Vec<(Vendor, PathBuf, PathBuf)> = self
            .sources()
            .iter()
            .flat_map(|s| {
                s.watch_roots().into_iter().map(move |r| {
                    // FSEvents 报的是真实路径（/var → /private/var），比较时两种都认。
                    let real = real_path(&r);
                    (s.vendor(), r, real)
                })
            })
            .collect();

        let index = self.clone();
        let problems = up_tx.clone();
        let events = tx.clone();
        // 监听也在线程里开：FSEvents 建流在机器忙时要上百毫秒到一秒多，放在这里会拖慢会话台的第一帧。
        // 先开监听再扫，首扫期间的变动不会漏。
        let thread = thread::Builder::new()
            .name("huitai-index".into())
            .spawn(move || {
                let mut watches = Watches::start(&roots, events, &up_tx);
                run(&index, &roots, &rx, &up_tx, watches.as_mut());
            })
            .map_err(|e| {
                let _ = problems.send(Update::Problem(format!("起不了后台扫描线程: {e}")));
            })
            .ok();
        (Background { tx, thread }, up_rx)
    }
}

/// `path` 的真实路径；还不存在的，按最近的已存在上级的真实路径拼上余下部分（建出来后事件里报的就是它）。
fn real_path(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|a| {
            let real = a.canonicalize().ok()?;
            Some(real.join(path.strip_prefix(a).ok()?))
        })
        .unwrap_or_else(|| path.to_path_buf())
}

/// 还没建出来的监听目录。
struct Pending {
    root: PathBuf,
    /// 替它不递归监听着的最近已存在上级。
    parent: Option<PathBuf>,
    /// `root` 按上级的真实路径拼出来的写法（FSEvents 报真实路径，见 [`Index::start`]）。
    real: PathBuf,
}

/// 监听：各家目录递归监听；还没建出来的，不递归监听最近的已存在上级，等它建出来。
struct Watches {
    w: RecommendedWatcher,
    /// 递归监听着的目录。
    live: Vec<PathBuf>,
    pending: Vec<Pending>,
    /// 不递归监听着的上级（注册失败的也算，免得每个事件都重试、重复报错）。
    parents: HashSet<PathBuf>,
}

impl Watches {
    /// 开监听。单个目录注册失败只报这一个，其余照常；整个开不了返回 `None`（只能手动刷新）。
    fn start(
        roots: &[(Vendor, PathBuf, PathBuf)],
        tx: Sender<Msg>,
        up: &Sender<Update>,
    ) -> Option<Self> {
        let w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let msg = match res {
                Ok(ev) if ev.need_rescan() => Msg::Rescan,
                Ok(ev) => Msg::Fs(ev.paths),
                Err(_) => Msg::Rescan,
            };
            let _ = tx.send(msg);
        });
        let w = match w {
            Ok(w) => w,
            Err(e) => {
                let _ = up.send(Update::Problem(format!(
                    "监听各家目录失败，只能手动刷新: {e}"
                )));
                return None;
            }
        };
        let mut roots: Vec<&PathBuf> = roots.iter().map(|(_, root, _)| root).collect();
        roots.dedup();
        let mut me = Self {
            w,
            live: Vec::new(),
            pending: roots
                .into_iter()
                .map(|root| Pending {
                    root: root.clone(),
                    parent: None,
                    real: root.clone(),
                })
                .collect(),
            parents: HashSet::new(),
        };
        me.settle(up);
        Some(me)
    }

    /// 这些事件路径是不是某个还没建出来的目录本身或它的上级（建出来了、或上级往下长了一层）。
    fn concerns(&self, paths: &[PathBuf]) -> bool {
        self.pending.iter().any(|p| {
            paths
                .iter()
                .any(|ev| p.real.starts_with(ev) || p.root.starts_with(ev))
        })
    }

    /// 重新看还没建出来的目录：建出来了就递归监听，没建出来的改监听它现在最近的已存在上级。
    /// 返回监听变了没有：变了要整家重扫（建出来之前写进去的；换监听时流重开，那一下的事件可能丢）。
    fn settle(&mut self, up: &Sender<Update>) -> bool {
        let problem = |msg: String| {
            let _ = up.send(Update::Problem(msg));
        };
        let mut changed = false;
        let mut still = Vec::new();
        for mut p in std::mem::take(&mut self.pending) {
            if p.root.is_dir() {
                changed = true;
                match self.w.watch(&p.root, RecursiveMode::Recursive) {
                    Ok(()) => self.live.push(p.root),
                    Err(e) => problem(format!(
                        "监听 {} 失败，这个目录只能手动刷新: {e}",
                        p.root.display()
                    )),
                }
                continue;
            }
            p.parent = p
                .root
                .ancestors()
                .skip(1)
                .find(|a| a.is_dir())
                .map(Path::to_path_buf);
            p.real = real_path(&p.root);
            still.push(p);
        }
        self.pending = still;

        // 已经在递归监听里的上级不用另外监听。
        let want: HashSet<PathBuf> = self
            .pending
            .iter()
            .filter_map(|p| p.parent.clone())
            .filter(|par| !self.live.iter().any(|r| par.starts_with(r)))
            .collect();
        for gone in self.parents.difference(&want) {
            // 同一路径也是递归监听的目录时不能撤：撤会连它一起撤掉。
            if !self.live.contains(gone) {
                let _ = self.w.unwatch(gone);
            }
        }
        for new in want.difference(&self.parents) {
            if let Err(e) = self.w.watch(new, RecursiveMode::NonRecursive) {
                problem(format!(
                    "监听 {} 失败，里面新建的目录要手动刷新才看得到: {e}",
                    new.display()
                ));
            }
        }
        changed |= want != self.parents;
        self.parents = want;
        changed
    }
}

/// 一家待扫的范围。
enum Dirty {
    /// 整家增量扫描（启动、丢了事件、目录变了）。
    All,
    /// 只看这些路径。
    Paths(HashSet<PathBuf>),
}

struct State {
    dirty: HashMap<Vendor, Dirty>,
    /// 这一批里第一个事件的时间。
    since: Option<Instant>,
    last_event: Instant,
    stop: bool,
    /// 有对话的正文可能要建。
    bodies_due: bool,
    last_body: Option<Instant>,
    /// 界面要求重扫的厂商（[`Msg::Vendor`]）：扫完不管变没变都发 `Listed`。
    forced: HashSet<Vendor>,
    /// 下次建完正文不管建了几条都发 `Searchable`。
    announce: bool,
}

impl State {
    /// 处理一条消息，把受影响的厂商和路径记进 `dirty`。
    fn take(&mut self, msg: Msg, roots: &[(Vendor, PathBuf, PathBuf)], index: &Index) {
        let mut hit = false;
        match msg {
            Msg::Stop => {
                self.stop = true;
                return;
            }
            Msg::Rescan => {
                for (v, _, _) in roots {
                    self.dirty.insert(*v, Dirty::All);
                    hit = true;
                }
            }
            Msg::Vendor(v) => {
                self.dirty.insert(v, Dirty::All);
                self.forced.insert(v);
                self.bodies_due = true;
                // 主人刚按了键，正文不等建正文的间隔。
                self.last_body = None;
                self.announce = true;
                hit = true;
            }
            Msg::Fs(paths) => {
                for (v, p) in paths.iter().filter_map(|p| vendor_of(p, roots, index)) {
                    hit = true;
                    match self
                        .dirty
                        .entry(v)
                        .or_insert_with(|| Dirty::Paths(HashSet::new()))
                    {
                        Dirty::All => {}
                        Dirty::Paths(set) => {
                            set.insert(p);
                        }
                    }
                }
            }
        }
        if hit {
            let now = Instant::now();
            self.since.get_or_insert(now);
            self.last_event = now;
        }
    }

    /// 缓存重建了：三家都整家重扫，马上扫。
    fn rescan_all(&mut self, roots: &[(Vendor, PathBuf, PathBuf)]) {
        for (v, _, _) in roots {
            self.dirty.insert(*v, Dirty::All);
        }
        self.last_event = Instant::now() - QUIET;
    }

    fn refresh_due(&self) -> bool {
        !self.dirty.is_empty()
            && (self.last_event.elapsed() >= QUIET
                || self.since.is_some_and(|t| t.elapsed() >= MAX_WAIT))
    }

    /// 离该扫描还有多久。
    fn refresh_wait(&self) -> Duration {
        let quiet = QUIET.saturating_sub(self.last_event.elapsed());
        let max = self
            .since
            .map_or(quiet, |t| MAX_WAIT.saturating_sub(t.elapsed()));
        quiet.min(max)
    }
}

/// 收一条消息：事件涉及还没建出来的目录就先重新看监听，监听变了整家重扫。
fn handle(
    st: &mut State,
    msg: Msg,
    roots: &[(Vendor, PathBuf, PathBuf)],
    index: &Index,
    watches: &mut Option<&mut Watches>,
    up: &Sender<Update>,
) {
    if let (Msg::Fs(paths), Some(w)) = (&msg, watches.as_deref_mut())
        && w.concerns(paths)
        && w.settle(up)
    {
        st.take(Msg::Rescan, roots, index);
    }
    st.take(msg, roots, index);
}

fn run(
    index: &Index,
    roots: &[(Vendor, PathBuf, PathBuf)],
    rx: &Receiver<Msg>,
    up: &Sender<Update>,
    mut watches: Option<&mut Watches>,
) {
    let send = |u: Update| {
        let _ = up.send(u);
    };
    // 一开始三家都扫一遍；上次没建完的全文索引也接着建。
    let mut st = State {
        dirty: roots.iter().map(|(v, _, _)| (*v, Dirty::All)).collect(),
        since: None,
        last_event: Instant::now() - QUIET,
        stop: false,
        bodies_due: true,
        last_body: None,
        forced: HashSet::new(),
        announce: false,
    };
    // 先查缓存库坏没坏（截断、乱写）：坏了重建，下面三家整家扫一遍就补回来。
    if let Some(msg) = index.check_cache() {
        send(Update::Problem(msg));
    }
    // 读连接上次看到的库版本。扫描前后之间的变化算自己写的；扫描前就变了的是别人（别的会话台、
    // 这边建正文）写的：自己这次扫没变化，列表也可能变了。
    let mut seen = index.data_version();

    while !st.stop {
        if st.refresh_due() {
            // 库版本是全库的，看不出别人改的是哪家：这一批里发现别人写过，就各家都发一次 Listed
            // （审计第 17 条再修：按家比时第一家记下新版本，同批的第二家就漏了）。
            let mut listed: Vec<Vendor> = Vec::new();
            let mut others = false;
            for (v, dirty) in std::mem::take(&mut st.dirty) {
                let before = index.data_version();
                let report = match dirty {
                    Dirty::All => index.refresh_vendor(v),
                    Dirty::Paths(set) => {
                        index.refresh_paths(v, &set.into_iter().collect::<Vec<_>>())
                    }
                };
                others |= before.is_some() && before != seen;
                seen = index.data_version();
                let forced = st.forced.remove(&v);
                if report.changed() || others || forced {
                    send(Update::Listed(v));
                    listed.push(v);
                    st.bodies_due = true;
                }
                if report.rebuilt {
                    st.rescan_all(roots);
                }
                report
                    .problems
                    .into_iter()
                    .for_each(|p| send(Update::Problem(p)));
            }
            if others {
                for (v, _, _) in roots {
                    if !listed.contains(v) {
                        send(Update::Listed(*v));
                        listed.push(*v);
                        st.bodies_due = true;
                    }
                }
            }
            st.since = None;
        }

        let body_wait = st.last_body.map_or(Duration::ZERO, |t| {
            BODY_INTERVAL.saturating_sub(t.elapsed())
        });
        if st.dirty.is_empty() && st.bodies_due && body_wait.is_zero() {
            // 建的过程中又要求建（界面重扫）的，这一轮结束后再来一轮。
            st.bodies_due = false;
            let announce = std::mem::take(&mut st.announce);
            // 建索引中途也处理停止和新事件。
            let mut keep_going = || {
                while let Ok(msg) = rx.try_recv() {
                    handle(&mut st, msg, roots, index, &mut watches, up);
                }
                !st.stop
            };
            match index.index_bodies(&mut keep_going) {
                Ok(0) if !announce => {}
                Ok(_) => send(Update::Searchable),
                Err(e) => match index.recover(&e) {
                    Some(msg) => {
                        st.rescan_all(roots);
                        send(Update::Problem(msg));
                    }
                    None => send(Update::Problem(format!("全文索引: {e}"))),
                },
            }
            st.last_body = Some(Instant::now());
            continue;
        }

        // 有待扫的按攒事件的规则醒，有待建索引的按间隔醒，否则一直等（不占 CPU）。
        let wait = if !st.dirty.is_empty() {
            Some(st.refresh_wait())
        } else if st.bodies_due {
            Some(body_wait)
        } else {
            None
        };
        let msg = match wait {
            Some(d) => match rx.recv_timeout(d) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(m) => m,
                Err(_) => break,
            },
        };
        handle(&mut st, msg, roots, index, &mut watches, up);
    }
}

/// 事件路径属于哪一家（且这家认为它影响列表），换回监听时给的写法。
fn vendor_of(
    path: &Path,
    roots: &[(Vendor, PathBuf, PathBuf)],
    index: &Index,
) -> Option<(Vendor, PathBuf)> {
    roots.iter().find_map(|(v, root, real)| {
        // 换回监听时给的写法，交给来源判断。
        let p = match path.strip_prefix(real) {
            Ok(rest) => root.join(rest),
            Err(_) if path.starts_with(root) => path.to_path_buf(),
            Err(_) => return None,
        };
        let affects = index
            .sources()
            .iter()
            .any(|s| s.vendor() == *v && s.affects(&p));
        affects.then_some((*v, p))
    })
}
