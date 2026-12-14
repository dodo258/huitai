//! 动作线程：开标签页、新建、恢复、删除这些会动外部的活（[`Job`]），由 [`Worker`] 一件件做。

use super::*;
use crate::index::Rescanner;

/// 交给动作线程的活。
pub(super) enum Job {
    Open(Box<Entry>),
    New(Vendor, PathBuf),
    RestoreTabs,
    /// 要重开的被中断对话，和因为正在别处用着跳过的条数。
    ResumeInterrupted(Vec<Entry>, usize),
    Dismiss(SessionId),
    /// 列表里被中断的这条已经在它自己的 id 下重新跑起来了：把守护进程用别的 id（临时 id）记的那条被中断记录清掉。
    Restarted(SessionId),
    /// 补取托管列表（交回 [`Msg::Learned`]）。
    Learn,
    Kill(SessionId),
    /// 新建的对话认领到了列表里的真实 id（临时 id，真实 id，项目目录）：标签页记录换成真实 id 和 `ai attach <真实 id>`。
    Rekey(SessionId, SessionId, PathBuf),
    /// 守护进程里这个 id 的 CLI 退出了：它和认领到它的那几条对话的标签页记录删掉（R 不再去开接不上的）。
    /// 排到这会儿又托管上了（自动继续重开、别处又打开）的不删。
    Exited(SessionId, Vec<SessionId>),
    /// 撞额度的对话到点了：结束卡在上限上的进程（托管 id），带「继续」重开，记下这次上限（可继续时刻）。
    AutoContinue(Box<Entry>, SessionId, i64),
    Trash(Box<Entry>),
    Untrash(Vendor),
    PutBack(Box<Entry>),
    Finder(PathBuf),
    Git(PathBuf),
    Copy(Box<Entry>),
    Export(Box<Entry>),
}

/// 开标签页（已开着就切过去）；既没开出也没切到任何标签页、却失败了，就调 `undo` 撤掉为它做的准备，
/// 并把撤销没成的原因接在错误后面。标签页开了、只是记录没存下的失败不撤：那个标签页里的 attach 还要用这条登记。
pub(super) fn open_or_undo(
    tabs: io::Result<Tabs>,
    opener: &dyn Opener,
    id: &SessionId,
    cmd: &Command,
    title: &str,
    undo: impl FnOnce() -> io::Result<()>,
) -> io::Result<Outcome> {
    let watched = Watched {
        inner: opener,
        reached: Cell::new(false),
    };
    let result = tabs.and_then(|mut t| t.open_or_focus(&watched, id, cmd, title));
    let Err(e) = result else {
        return result;
    };
    if watched.reached.get() {
        return Err(e);
    }
    match undo() {
        Ok(()) => Err(e),
        Err(u) => Err(io::Error::new(
            e.kind(),
            format!("{e}（托管登记没撤掉：{u}）"),
        )),
    }
}

/// 记下有没有真的开出或切到一个标签页。
struct Watched<'a> {
    inner: &'a dyn Opener,
    reached: Cell<bool>,
}

impl Opener for Watched<'_> {
    fn open(&self, cmd: &Command, title: &str) -> io::Result<opener::Opened> {
        let r = self.inner.open(cmd, title);
        if r.is_ok() {
            self.reached.set(true);
        }
        r
    }

    fn focus(&self, handle: &opener::TabHandle) -> io::Result<bool> {
        let r = self.inner.focus(handle);
        if matches!(r, Ok(true)) {
            self.reached.set(true);
        }
        r
    }
}

/// 开标签页、结束、回收站这类可能慢的动作，排队在一个线程里做，结果用一句话报回。
pub(super) fn job_worker(
    ctx: Ctx,
    index: Index,
    rescanner: Rescanner,
    tx: Sender<Msg>,
) -> Sender<Job> {
    let (req, rx) = mpsc::channel::<Job>();
    thread::spawn(move || {
        let opener = opener::opener_for(&ctx.terminal, |k| std::env::var(k).ok());
        let mut worker = Worker {
            ctx,
            index,
            rescanner,
            opener,
            tx,
        };
        for job in rx {
            let Some(msg) = worker.run(job) else {
                continue;
            };
            if worker.tx.send(msg).is_err() {
                return;
            }
        }
    });
    req
}

pub(super) struct Worker {
    pub(super) ctx: Ctx,
    pub(super) index: Index,
    /// 删除、恢复、放回之后叫后台这家整家重扫、补建正文（厂商目录可能没动，监听等不来事件，审计第 16 条）。
    pub(super) rescanner: Rescanner,
    pub(super) opener: Box<dyn Opener>,
    pub(super) tx: Sender<Msg>,
}

impl Worker {
    fn tabs(&self) -> io::Result<Tabs> {
        Tabs::load(&self.ctx.data_dir.join("tabs.json"))
    }

    /// 做一件活，返回要报给界面的一句话；悄悄做的（改标签页记录）没出错就是 `None`。
    pub(super) fn run(&mut self, job: Job) -> Option<Msg> {
        let result = match job {
            Job::Git(dir) => {
                let args = [
                    OsStr::new("-C"),
                    dir.as_os_str(),
                    "status".as_ref(),
                    "--short".as_ref(),
                ];
                let out = exec::run("git", &args, None, CHILD_TIMEOUT).map_err(|e| e.to_string());
                return Some(Msg::Git(dir, out));
            }
            Job::Rekey(temp, real, cwd) => {
                let cmd = opener::attach_command(&self.ctx.exe, &real, &cwd);
                let r = self.tabs().and_then(|mut t| t.rekey(&temp, real, cmd));
                return r
                    .err()
                    .map(|e| Msg::Status(format!("标签页记录没改成：{e}")));
            }
            Job::Exited(hosted, records) => {
                return self
                    .forget_exited(&hosted, &records)
                    .err()
                    .map(|e| Msg::Status(format!("标签页记录没删成：{e}")));
            }
            Job::Open(e) => self.open(&e),
            Job::New(v, cwd) => self.new_session(v, &cwd),
            Job::RestoreTabs => self.restore_tabs(),
            Job::ResumeInterrupted(entries, skipped) => self.resume_interrupted(&entries, skipped),
            Job::Dismiss(id) => self.dismiss(&[id]).map(|()| "已移出「被中断」".to_owned()),
            Job::Restarted(id) => match self.dismiss_quietly(&[id]) {
                Ok(list) => return Some(Msg::Interrupted(list)),
                Err(e) => Err(e),
            },
            Job::Learn => return Some(Msg::Learned(hosted_list(&self.ctx))),
            Job::Kill(id) => self.kill(&id),
            Job::AutoContinue(e, hosted, at) => self.auto_continue(&e, &hosted, at),
            Job::Trash(e) => self.trash(&e),
            Job::Untrash(v) => self.untrash(v),
            Job::PutBack(e) => self.put_back(&e),
            Job::Finder(dir) => exec::run("open", &[&dir], None, CHILD_TIMEOUT)
                .map(|_| "已在 Finder 打开".to_owned()),
            Job::Copy(e) => self.copy_resume(&e),
            Job::Export(e) => self.export(&e),
        };
        Some(Msg::Status(
            result.unwrap_or_else(|e| format!("没做成：{e}")),
        ))
    }

    /// 见 [`Job::Exited`]：`hosted` 和 `records` 都不在守护进程里了，才删 `records` 的标签页记录。
    pub(super) fn forget_exited(
        &self,
        hosted: &SessionId,
        records: &[SessionId],
    ) -> io::Result<()> {
        let now = hosted_list(&self.ctx);
        if now
            .iter()
            .any(|h| h.id == *hosted || records.contains(&h.id))
        {
            return Ok(());
        }
        let mut tabs = self.tabs()?;
        for id in records {
            tabs.forget(id)?;
        }
        Ok(())
    }

    /// `c`：恢复命令（厂商 CLI 自己的，不经会话台托管）写进剪贴板。
    fn copy_resume(&self, e: &Entry) -> io::Result<String> {
        let s = &e.session;
        let cmd = source_of(&self.ctx.sources()?, s)?.resume_cmd(s);
        let env = self.ctx.env_prefix(s.vendor, &s.id);
        pbcopy(&resume_line(&cmd, &env))?;
        Ok("已复制恢复命令".to_owned())
    }

    /// 查看视图里 `s`：存成 Markdown 放进 `~/Downloads`，状态栏写存到哪了。
    fn export(&self, e: &Entry) -> io::Result<String> {
        let s = &e.session;
        let md = export::render(
            source_of(&self.ctx.sources()?, s)?,
            e,
            &self.ctx.accounts,
            &self.ctx.label(&s.cwd),
        )?;
        let stem = export::file_stem(e.title(), s.last_active, &export::local_offset);
        let path = export::save(&export::downloads(&self.ctx.home), &stem, &md)?;
        Ok(format!("已存到 {}", tilde(&path, &self.ctx.home)))
    }

    pub(super) fn open(&self, e: &Entry) -> io::Result<String> {
        let s = &e.session;
        let (id, cmd, fresh) = attach_existing(&self.ctx, &self.ctx.sources()?, s)?;
        let tab = opener::tab_title(s.vendor, &self.ctx.label(&s.cwd), Some(e.title()));
        // 认领到临时 id 下的：标签页按列表里的真实 id 记（别的会话台认领的，这边的记录可能还在临时 id 下，先改过来）。
        // 只有自己的 id（`fresh` 只会是它）才可能撤登记，所以撤的时候用哪个 id 都一样。
        if id != s.id {
            self.tabs()?.rekey(
                &id,
                s.id.clone(),
                opener::attach_command(&self.ctx.exe, &s.id, &s.cwd),
            )?;
        }
        // 被中断的单条 ⏎ 只打开不发话；CLI 真起来了守护进程才把它移出被中断（见 `Loop::host_event`）。
        let outcome = self.open_tab(&s.id, &cmd, &tab, fresh)?;
        let title = truncate(e.title(), 24);
        Ok(match outcome {
            Outcome::Focused => format!("已切到「{title}」"),
            Outcome::Opened => format!("已在新标签页打开「{title}」"),
            Outcome::Inline => "已回到会话台".to_owned(),
        })
    }

    pub(super) fn new_session(&self, v: Vendor, cwd: &Path) -> io::Result<String> {
        let existing = ids_in(&self.index, v, cwd);
        let (id, cmd) = register_new(&self.ctx, &self.ctx.sources()?, v, cwd, existing)?;
        let tab = opener::tab_title(v, &self.ctx.label(cwd), None);
        self.open_tab(&id, &cmd, &tab, true)?;
        Ok(format!("已在 {} 新开 {v} 对话", self.ctx.label(cwd)))
    }

    /// 把上次开着的标签全部重开。守护进程托管着的直接接回去；不托管、列表里有的（守护进程重启过）按
    /// [`attach_existing`] 重新登记再开（认领到临时 id 下、还在跑的接那个临时 id）；既不托管、列表里也没有的
    /// （新建时的临时 id 进程已经退了）开了也接不上，不开、把记录删掉（审计第 14 条）。
    pub(super) fn restore_tabs(&self) -> io::Result<String> {
        let mut tabs = self.tabs()?;
        let records = tabs.records().clone();
        let hosted: HashSet<SessionId> = hosted_list(&self.ctx).into_iter().map(|h| h.id).collect();
        let mut listed = HashMap::new();
        for v in Vendor::ALL {
            for e in self.index.list(v)? {
                if records.contains_key(&e.session.id) {
                    listed.insert(e.session.id.clone(), e.session);
                }
            }
        }
        let (keep, stale) = restore_plan(records.keys(), &hosted, |id| listed.contains_key(id));
        for id in &stale {
            tabs.forget(id)?;
        }
        if keep.is_empty() {
            return Ok("没有记着的标签页".to_owned());
        }
        let sources = self.ctx.sources()?;
        // 一条一条开，一条失败不影响别的；没开成的撤掉这次新登记的托管。
        let failed = keep
            .iter()
            .filter(|id| {
                let rec = &records[*id];
                let opened = match listed.get(*id).filter(|_| !hosted.contains(*id)) {
                    Some(s) => attach_existing(&self.ctx, &sources, s)
                        .and_then(|(_, cmd, fresh)| self.open_tab(id, &cmd, &rec.title, fresh)),
                    None => self.open_tab(id, &rec.command(), &rec.title, false),
                };
                opened.is_err()
            })
            .count();
        Ok(match failed {
            0 => format!("已恢复 {} 个标签页", keep.len()),
            n => format!("恢复了 {} 个，{n} 个没打开", keep.len() - n),
        })
    }

    /// R：被中断的对话全部在新标签页重开，命令带那句「继续上次没做完的事……」。
    /// 开了标签页不算恢复：CLI 真起来了，守护进程才把它移出被中断（见 `Loop::host_event`）；
    /// attach 没接上、CLI 没起来的，留在被中断里还能再按 R。
    pub(super) fn resume_interrupted(
        &self,
        entries: &[Entry],
        skipped: usize,
    ) -> io::Result<String> {
        let sources = self.ctx.sources()?;
        let hosted: HashSet<SessionId> = hosted_list(&self.ctx).into_iter().map(|h| h.id).collect();
        let mut opened = Vec::new();
        let mut failed = Vec::new();
        for e in entries {
            let s = &e.session;
            let tab = opener::tab_title(s.vendor, &self.ctx.label(&s.cwd), Some(e.title()));
            let result = register_continue(&self.ctx, &sources, s, CONTINUE_MESSAGE).and_then(
                |(cmd, delivery)| {
                    self.open_tab(&s.id, &cmd, &tab, !hosted.contains(&s.id))
                        .map(|_| delivery)
                },
            );
            match result {
                Ok(delivery) => opened.push((s.vendor, delivery)),
                Err(err) => failed.push(format!("「{}」{err}", truncate(e.title(), 16))),
            }
        }
        Ok(resume_report(&opened, &failed, skipped))
    }

    /// 撞额度到点自动继续：和 R 同一套发送方式（[`register_continue`]，命令带 [`AUTO_CONTINUE_MESSAGE`]）。
    /// CLI 还托管着（停在上限提示上）就先结束它、等守护进程把它拿掉：同一个 id 只能有一个进程，
    /// 不往在跑的 CLI 里打字（托管层只原样转发）。做成了才记进标注，同一次上限只发一次。
    pub(super) fn auto_continue(
        &self,
        e: &Entry,
        hosted: &SessionId,
        resume_at: i64,
    ) -> io::Result<String> {
        let s = &e.session;
        // 先认领这一次上限：开关已经关了（可能是别的会话台里关的）、或别的会话台已经接着做了，就不做（审计第 5 条）。
        // 认领时已记下「继续过」，之后没做成也不再自动试，免得一次上限开出好几份。
        if !self.index.claim_continue(s.vendor, &s.id, resume_at)? {
            return Ok(format!(
                "「{}」的自动继续已关掉或别的会话台已经接着做了，这边不再做",
                truncate(e.title(), 16)
            ));
        }
        if hosted_list(&self.ctx).iter().any(|h| h.id == *hosted) {
            self.kill(hosted)?;
            self.wait_gone(hosted)?;
        }
        self.tabs()?.forget(&s.id)?;
        let sources = self.ctx.sources()?;
        let tab = opener::tab_title(s.vendor, &self.ctx.label(&s.cwd), Some(e.title()));
        let (cmd, _) = register_continue(&self.ctx, &sources, s, AUTO_CONTINUE_MESSAGE)?;
        self.open_tab(&s.id, &cmd, &tab, true)?;
        self.relist(s.vendor);
        Ok(format!(
            "「{}」到了额度重置时间，已自动继续",
            truncate(e.title(), 16)
        ))
    }

    /// 等守护进程把结束了的托管拿掉（它先发 SIGHUP，不退再 SIGKILL）。
    fn wait_gone(&self, id: &SessionId) -> io::Result<()> {
        let deadline = Instant::now() + GONE_WAIT;
        while hosted_list(&self.ctx).iter().any(|h| h.id == *id) {
            if Instant::now() >= deadline {
                return Err(io::Error::other("卡在上限上的进程没退出，没自动继续"));
            }
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    /// 开标签页（已开着就切过去）。`fresh`：这次才登记的托管；标签页没开成时撤掉它，
    /// 不留一条永远没人来 attach 的登记（它会挡住旧守护进程换新版退出）。
    fn open_tab(
        &self,
        id: &SessionId,
        cmd: &Command,
        title: &str,
        fresh: bool,
    ) -> io::Result<Outcome> {
        open_or_undo(self.tabs(), self.opener.as_ref(), id, cmd, title, || {
            if fresh {
                self.cancel_unstarted(id)
            } else {
                Ok(())
            }
        })
    }

    /// 撤掉一条还没起过进程的托管登记；已经起了进程的（标签页其实开了、attach 接上了）不动。
    fn cancel_unstarted(&self, id: &SessionId) -> io::Result<()> {
        let unstarted = hosted_list(&self.ctx)
            .iter()
            .any(|h| h.id == *id && h.pid.is_none());
        if !unstarted {
            return Ok(());
        }
        lock(&self.ctx.known).remove(id);
        match host::client::request(&self.ctx.data_dir, &Request::Kill { id: id.clone() })? {
            Response::Ok => Ok(()),
            Response::Error(e) => Err(io::Error::other(e)),
            other => Err(io::Error::other(format!("守护进程回答不对：{other:?}"))),
        }
    }

    /// 把这些对话（列表里的会话 id）移出被中断，再把最新的被中断列表报给界面。
    fn dismiss(&self, ids: &[SessionId]) -> io::Result<()> {
        let list = self.dismiss_quietly(ids)?;
        let _ = self.tx.send(Msg::Interrupted(list));
        Ok(())
    }

    /// 把这些对话（列表里的会话 id）移出被中断，返回最新的被中断列表。
    fn dismiss_quietly(&self, ids: &[SessionId]) -> io::Result<Vec<RunRecord>> {
        let host_ids: Vec<SessionId> = {
            let map = lock(&self.ctx.interrupted);
            ids.iter()
                .map(|id| map.get(id).unwrap_or(id).clone())
                .collect()
        };
        match host::client::request(&self.ctx.data_dir, &Request::Dismiss { ids: host_ids })? {
            Response::Ok => {}
            Response::Error(e) => return Err(io::Error::other(e)),
            other => return Err(io::Error::other(format!("守护进程回答不对：{other:?}"))),
        }
        interrupted_list(&self.ctx.data_dir)
    }

    fn kill(&self, id: &SessionId) -> io::Result<String> {
        match host::client::request(&self.ctx.data_dir, &Request::Kill { id: id.clone() })? {
            Response::Ok => {
                self.tabs()?.forget(id)?;
                Ok("已结束后台进程".to_owned())
            }
            Response::Error(e) => Err(io::Error::other(e)),
            other => Err(io::Error::other(format!("守护进程回答不对：{other:?}"))),
        }
    }

    pub(super) fn trash(&self, e: &Entry) -> io::Result<String> {
        // 界面按的时候没在跑，排队到这会儿可能已经起来了：再用托管列表核一次（审计第 2 条）。
        if self.still_running(&e.session)? {
            return Err(io::Error::other("对话还在跑，先在它的标签页里结束再删"));
        }
        let sources = self.ctx.sources()?;
        let entry = source_of(&sources, &e.session)?.trash(&e.session)?;
        self.changed(e.session.vendor);
        let title = truncate(e.title(), 24);
        Ok(if entry.hide_only {
            format!("已隐藏「{title}」，u 恢复")
        } else {
            format!("「{title}」已进回收站，u 恢复")
        })
    }

    /// 把只剩备份的 Claude 对话放回 Claude 目录（原处有同名文件不覆盖），终端开得了新标签页就接着聊。
    fn put_back(&self, e: &Entry) -> io::Result<String> {
        let sources = self.ctx.sources()?;
        let original = source_of(&sources, &e.session)?.put_back(&e.session)?;
        self.changed(e.session.vendor);
        if !self.ctx.terminal.has_tabs() {
            return Ok("已放回 Claude 目录，⏎ 接着聊".to_owned());
        }
        let mut back = e.clone();
        back.session.path = original;
        Ok(match self.open(&back) {
            Ok(opened) => format!("已放回 Claude 目录，{opened}"),
            Err(err) => format!("已放回 Claude 目录，没打开：{err}（⏎ 再试）"),
        })
    }

    /// 恢复这家最近进回收站的一条。
    fn untrash(&self, v: Vendor) -> io::Result<String> {
        let trash = Trash::default_location()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "取不到回收站位置"))?;
        let Some(entry) = trash.list()?.into_iter().find(|t| t.vendor == v) else {
            return Ok(format!("回收站里没有 {v} 的对话"));
        };
        let sources = self.ctx.sources()?;
        source_for(&sources, v)?.restore(&entry)?;
        self.changed(v);
        let title = self
            .index
            .list(v)?
            .into_iter()
            .find(|e| e.session.id.native() == entry.id)
            .map(|e| truncate(e.title(), 24))
            .unwrap_or(entry.id);
        Ok(format!("已恢复「{title}」"))
    }

    fn relist(&self, v: Vendor) {
        self.index.refresh_vendor(v);
        let _ = self.tx.send(Msg::Index(Update::Listed(v)));
    }

    /// 删除、恢复、放回之后：列表马上刷新，再叫后台这家整家重扫、补建正文索引（做完自己报 `Searchable`）。
    fn changed(&self, v: Vendor) {
        self.relist(v);
        self.rescanner.vendor(v);
    }

    /// 守护进程托管着这条对话（在跑，或刚登记、CLI 马上要起来）：它自己的 id、认领到它的临时 id，
    /// 或按打开时的同一套判断（[`hosted_alias`]）它可能就是哪个在跑的临时 id 那条、还没认领下来
    /// （新建的 Kimi 这类认领前界面显示已停，那个进程正写着它的目录，审计第 2 条）。
    fn still_running(&self, s: &Session) -> io::Result<bool> {
        let hosted = hosted_list(&self.ctx);
        let listed = self.index.list(s.vendor)?;
        // 先 known 后 claims，和主循环同一个顺序拿锁。
        let known = lock(&self.ctx.known);
        let claims = lock(&self.ctx.claims);
        let bound_to = |h: &HostedInfo| claims.bound().get(&h.id).is_some_and(|b| b.real == s.id);
        Ok(hosted.iter().any(|h| h.id == s.id || bound_to(h))
            || hosted_alias(s, &hosted, &known, &claims, &listed) != Hosted::Own)
    }
}

/// R 恢复哪些标签页记录：托管着（CLI 在跑或刚登记）或列表里有的留着，其余（新建时的临时 id、进程退了、列表里也没有）
/// 开了也接不上，删掉。返回（要开的，要删的）。
pub(super) fn restore_plan<'a>(
    ids: impl Iterator<Item = &'a SessionId>,
    hosted: &HashSet<SessionId>,
    listed: impl Fn(&SessionId) -> bool,
) -> (Vec<SessionId>, Vec<SessionId>) {
    ids.cloned()
        .partition(|id| hosted.contains(id) || listed(id))
}

/// 把文字放进系统剪贴板。
fn pbcopy(text: &str) -> io::Result<()> {
    let no_args: [&str; 0] = [];
    exec::run("pbcopy", &no_args, Some(text), CHILD_TIMEOUT).map(drop)
}
