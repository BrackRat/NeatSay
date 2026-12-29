//! One agent process at a time: started (or prewarmed) on demand, its session
//! reused for follow-up tasks in the same folder, killed after 10 idle minutes.
//! A task runs until the agent ends its turn; the panel follows its view.

use crate::acp::{AcpClient, AcpError, AgentEvent, ContentBlock, StopReason};
use crate::catalog::AgentEntry;
use crate::detect::Launchable;
use crate::rpc::{Incoming, RpcError, RpcPeer};
use crate::view::{self, AgentView, PastTurn, REUSE_MS};
use crate::ProcessHost;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, Notify, OnceCell};

/// How often the panel may be redrawn while a task streams.
const VIEW_EVERY: Duration = Duration::from_millis(50);
/// After a cancel, how long the agent gets to stop on its own.
const CANCEL_GRACE: Duration = Duration::from_secs(3);
const STDERR_LINES: usize = 8;

/// The two ends of an agent's stdio, and the process behind them.
pub(crate) struct Transport {
    pub read: Box<dyn AsyncRead + Unpin + Send>,
    pub write: Box<dyn AsyncWrite + Unpin + Send>,
    pub child: Option<tokio::process::Child>,
    pub stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

pub(crate) type Connect = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = Result<Transport, String>> + Send>> + Send>;

enum TaskMsg {
    Event(AgentEvent),
    Answered(u64),
}

struct SessionSlot {
    id: String,
    cwd: PathBuf,
    /// When its last turn ended; `None` for a fresh (prewarmed) session.
    ended_ms: Option<u64>,
    /// Its finished turns, shown above the next one.
    turns: Vec<PastTurn>,
}

/// What a turn shows before the agent says anything.
#[derive(Debug, Clone, Default)]
pub struct TurnHead {
    pub instruction: String,
    /// Where the pointer went while it was spoken (PNG, base64).
    pub thumb: Option<String>,
}

impl From<&str> for TurnHead {
    fn from(instruction: &str) -> Self {
        TurnHead { instruction: instruction.into(), thumb: None }
    }
}

struct Live {
    client: AcpClient,
    _child: Option<tokio::process::Child>,
    task_tx: Arc<Mutex<Option<mpsc::UnboundedSender<TaskMsg>>>>,
    dead: Arc<AtomicBool>,
    session: tokio::sync::Mutex<Option<SessionSlot>>,
    last_used_ms: AtomicU64,
}

impl Live {
    /// A session in `cwd` and its earlier turns: the current one if it can be reused, else a new one.
    async fn session_for(&self, cwd: &Path) -> Result<(String, Vec<PastTurn>), AcpError> {
        let mut slot = self.session.lock().await;
        if let Some(s) = slot.as_ref() {
            let reusable = match s.ended_ms {
                None => s.cwd == cwd,
                Some(ended) => view::should_reuse(Some(("", &s.cwd, ended)), "", cwd, now_ms()),
            };
            if reusable {
                return Ok((s.id.clone(), s.turns.clone()));
            }
        }
        let id = self.client.new_session(cwd).await?;
        *slot = Some(SessionSlot { id: id.clone(), cwd: cwd.to_path_buf(), ended_ms: None, turns: Vec::new() });
        Ok((id, Vec::new()))
    }
}

struct Current {
    live: Arc<Live>,
    session: String,
    cwd: PathBuf,
    tx: mpsc::UnboundedSender<TaskMsg>,
    /// What the user asked this task.
    instruction: String,
}

type Cell = Arc<OnceCell<Result<Arc<Live>, String>>>;

#[derive(Default)]
struct Inner {
    live: Mutex<Option<(String, Cell)>>,
    busy: AtomicBool,
    cancelled: AtomicBool,
    cancel_notify: Notify,
    /// Signalled when a task ends and `busy` drops.
    idle_notify: Notify,
    current: Mutex<Option<Current>>,
    perms: Mutex<HashMap<u64, Value>>,
    next_perm: AtomicU64,
    auto_approve: AtomicBool,
    host: ProcessHost,
}

#[derive(Clone, Default)]
pub struct AgentRuntime(Arc<Inner>);

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl AgentRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_host(host: ProcessHost) -> Self {
        Self(Arc::new(Inner { host, ..Inner::default() }))
    }

    /// Answer permission asks with "allow once" without showing them.
    pub fn set_auto_approve(&self, on: bool) {
        self.0.auto_approve.store(on, Ordering::SeqCst);
    }

    pub fn is_busy(&self) -> bool {
        self.0.busy.load(Ordering::SeqCst)
    }

    /// The folder of the task running now, once its session is open.
    pub fn current_cwd(&self) -> Option<PathBuf> {
        self.0.current.lock().unwrap().as_ref().map(|c| c.cwd.clone())
    }

    /// The folder of a live, still-reusable session for `agent_id`, if any.
    pub fn reusable_cwd(&self, agent_id: &str) -> Option<PathBuf> {
        let slot = self.0.live.lock().unwrap();
        let (id, cell) = slot.as_ref()?;
        if id != agent_id {
            return None;
        }
        let live = cell.get()?.as_ref().ok()?;
        let session = live.session.try_lock().ok()?;
        let s = session.as_ref()?;
        let reusable = match s.ended_ms {
            None => true,
            Some(ended) => view::should_reuse(Some(("", &s.cwd, ended)), "", &s.cwd, now_ms()),
        };
        reusable.then(|| s.cwd.clone())
    }

    /// Earlier turns of a live, still-reusable session for `(agent_id, cwd)`, so the
    /// very first `Starting` frame already shows the conversation above the new turn.
    fn reusable_turns(&self, agent_id: &str, cwd: &Path) -> Vec<PastTurn> {
        let slot = self.0.live.lock().unwrap();
        let Some((id, cell)) = slot.as_ref() else { return Vec::new() };
        if id != agent_id {
            return Vec::new();
        }
        let Some(Ok(live)) = cell.get() else { return Vec::new() };
        let Ok(session) = live.session.try_lock() else { return Vec::new() };
        let Some(s) = session.as_ref() else { return Vec::new() };
        let reusable = match s.ended_ms {
            None => s.cwd == cwd,
            Some(ended) => view::should_reuse(Some(("", &s.cwd, ended)), "", cwd, now_ms()),
        };
        if reusable { s.turns.clone() } else { Vec::new() }
    }

    /// The instruction of the turn the next task (to `agent_id` in `cwd`) would follow:
    /// the running task's, or the last turn of a session that would be reused.
    /// `None` when the next task opens a new conversation (or the session is busy being opened).
    pub fn continuation(&self, agent_id: &str, cwd: &Path) -> Option<String> {
        if self.is_busy() {
            if let Some(c) = self.0.current.lock().unwrap().as_ref() {
                return Some(c.instruction.clone());
            }
        }
        let slot = self.0.live.lock().unwrap();
        let (id, cell) = slot.as_ref()?;
        if id != agent_id {
            return None;
        }
        let live = cell.get()?.as_ref().ok()?;
        let session = live.session.try_lock().ok()?;
        let s = session.as_ref()?;
        let reusable = match s.ended_ms {
            None => s.cwd == cwd,
            Some(ended) => view::should_reuse(Some(("", &s.cwd, ended)), "", cwd, now_ms()),
        };
        if !reusable {
            return None;
        }
        s.turns.last().map(|t| t.instruction.clone())
    }

    /// Stops the task running now, if any, and returns once it has ended.
    async fn interrupt(&self) {
        let inner = &self.0;
        loop {
            let ended = inner.idle_notify.notified();
            if !inner.busy.load(Ordering::SeqCst) {
                return;
            }
            self.cancel();
            ended.await;
        }
    }

    /// Starts the agent and opens a session in `cwd`, so the task can be sent
    /// the moment the instruction is ready.
    pub async fn prewarm(&self, entry: &AgentEntry, launch: Launchable, cwd: PathBuf) {
        let cell = self.cell_for(&entry.id);
        if let Ok(live) = cell.get_or_init(|| start_live(entry, process_connect(self.0.host, entry, launch))).await {
            let _ = live.session_for(&cwd).await;
        }
    }

    /// Runs one task to its end with the user's agent.
    pub async fn run(
        &self,
        entry: &AgentEntry,
        launch: Launchable,
        cwd: PathBuf,
        prompt: Vec<ContentBlock>,
        head: impl Into<TurnHead>,
        on_view: impl FnMut(&AgentView),
    ) -> AgentView {
        let connect = process_connect(self.0.host, entry, launch);
        self.run_with(entry, connect, cwd, prompt, head, on_view).await
    }

    pub(crate) async fn run_with(
        &self,
        entry: &AgentEntry,
        connect: Connect,
        cwd: PathBuf,
        prompt: Vec<ContentBlock>,
        head: impl Into<TurnHead>,
        mut on_view: impl FnMut(&AgentView),
    ) -> AgentView {
        let head = head.into();
        let inner = &self.0;
        // An interjection: the task still running is stopped first, in the same session.
        self.interrupt().await;
        let instruction = head.instruction.clone();
        let mut v = view::new_view(&entry.id, &entry.name, &head.instruction);
        v.attention_thumb = head.thumb;
        v.earlier = self.reusable_turns(&entry.id, &cwd);
        inner.busy.store(true, Ordering::SeqCst);
        inner.cancelled.store(false, Ordering::SeqCst);
        struct Idle<'a>(&'a Inner);
        impl Drop for Idle<'_> {
            fn drop(&mut self) {
                self.0.busy.store(false, Ordering::SeqCst);
                self.0.idle_notify.notify_waiters();
            }
        }
        let _idle = Idle(inner);
        on_view(&v);

        let cell = self.cell_for(&entry.id);
        let starting = cell.get_or_init(|| start_live(entry, connect));
        let live = match self.unless_cancelled(starting).await {
            None => return self.end(&mut v, Ok(StopReason::Cancelled), None, &mut on_view),
            Some(Err(m)) => {
                let m = m.clone();
                self.forget_live(&entry.id);
                return self.end(&mut v, Err(m), None, &mut on_view);
            }
            Some(Ok(live)) => live.clone(),
        };
        live.last_used_ms.store(now_ms(), Ordering::SeqCst);
        let session = match self.unless_cancelled(live.session_for(&cwd)).await {
            None => return self.end(&mut v, Ok(StopReason::Cancelled), None, &mut on_view),
            Some(Err(e)) => return self.end(&mut v, Err(describe(&e, entry)), None, &mut on_view),
            Some(Ok((s, earlier))) => {
                if v.earlier.len() != earlier.len() {
                    v.earlier = earlier;
                    on_view(&v);
                } else {
                    v.earlier = earlier;
                }
                s
            }
        };

        let (tx, mut rx) = mpsc::unbounded_channel();
        *live.task_tx.lock().unwrap() = Some(tx.clone());
        *inner.current.lock().unwrap() = Some(Current { live: live.clone(), session: session.clone(), cwd: cwd.clone(), tx, instruction });
        if inner.cancelled.load(Ordering::SeqCst) {
            return self.end(&mut v, Ok(StopReason::Cancelled), Some(&live), &mut on_view);
        }

        let prompt_fut = live.client.prompt(&session, prompt);
        tokio::pin!(prompt_fut);
        let mut tick = tokio::time::interval(VIEW_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut dirty = false;
        let mut cancel_deadline: Option<tokio::time::Instant> = None;
        let result = loop {
            tokio::select! {
                biased;
                Some(msg) = rx.recv() => {
                    let Some(msg) = self.auto_answer(msg, &live) else { continue };
                    self.handle(&mut v, msg);
                    dirty = true;
                }
                r = &mut prompt_fut => break r,
                _ = inner.cancel_notify.notified() => {
                    if inner.cancelled.load(Ordering::SeqCst) && cancel_deadline.is_none() {
                        cancel_deadline = Some(tokio::time::Instant::now() + CANCEL_GRACE);
                    }
                }
                _ = async { tokio::time::sleep_until(cancel_deadline.unwrap()).await }, if cancel_deadline.is_some() => {
                    // The agent ignored the cancel: stop waiting and drop the process.
                    live.dead.store(true, Ordering::SeqCst);
                    break Ok(StopReason::Cancelled);
                }
                _ = tick.tick() => {
                    if dirty {
                        on_view(&v);
                        dirty = false;
                    }
                }
            }
        };
        // Updates the agent sent before its answer may still be on their way.
        let _ = tokio::time::timeout(Duration::from_millis(500), live.client.peer().barrier()).await;
        while let Ok(msg) = rx.try_recv() {
            if let Some(msg) = self.auto_answer(msg, &live) {
                self.handle(&mut v, msg);
            }
        }
        let stop = match result {
            Ok(s) => Ok(s),
            Err(AcpError::Rpc(RpcError::Closed)) => {
                // The process went away; its exit reason arrives on the channel.
                if let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await {
                    self.handle(&mut v, msg);
                }
                Err("Agent 意外退出".to_string())
            }
            Err(e) => Err(describe(&e, entry)),
        };
        self.end(&mut v, stop, Some(&live), &mut on_view)
    }

    /// Awaits `fut` unless the user cancels first (`None`).
    async fn unless_cancelled<T>(&self, fut: impl Future<Output = T>) -> Option<T> {
        tokio::pin!(fut);
        loop {
            if self.0.cancelled.load(Ordering::SeqCst) {
                return None;
            }
            tokio::select! {
                r = &mut fut => return Some(r),
                _ = self.0.cancel_notify.notified() => {}
            }
        }
    }

    /// With auto-approve on, answers an ask on the spot; `None` when it did.
    fn auto_answer(&self, msg: TaskMsg, live: &Live) -> Option<TaskMsg> {
        if let TaskMsg::Event(AgentEvent::Permission(ask)) = &msg {
            if self.0.auto_approve.load(Ordering::SeqCst) {
                if let Some(opt) = auto_option(&ask.options) {
                    live.client.answer_permission(ask.rpc_id.clone(), Some(opt));
                    return None;
                }
            }
        }
        Some(msg)
    }

    fn handle(&self, v: &mut AgentView, msg: TaskMsg) {
        match msg {
            TaskMsg::Event(ev) => {
                let rpc_id = match &ev {
                    AgentEvent::Permission(ask) => Some(ask.rpc_id.clone()),
                    _ => None,
                };
                let inner = &self.0;
                view::apply(v, &ev, || {
                    let id = inner.next_perm.fetch_add(1, Ordering::SeqCst) + 1;
                    if let Some(rpc) = rpc_id.clone() {
                        inner.perms.lock().unwrap().insert(id, rpc);
                    }
                    id
                });
            }
            TaskMsg::Answered(id) => view::permission_answered(v, id),
        }
    }

    fn end(
        &self,
        v: &mut AgentView,
        stop: Result<StopReason, String>,
        live: Option<&Arc<Live>>,
        on_view: &mut impl FnMut(&AgentView),
    ) -> AgentView {
        view::finish(v, stop);
        let inner = &self.0;
        *inner.current.lock().unwrap() = None;
        // Anything still unanswered is refused, so the agent is not left waiting.
        let left: Vec<Value> = inner.perms.lock().unwrap().drain().map(|(_, rpc)| rpc).collect();
        if let Some(live) = live {
            for rpc in left {
                live.client.answer_permission(rpc, None);
            }
            *live.task_tx.lock().unwrap() = None;
            let now = now_ms();
            live.last_used_ms.store(now, Ordering::SeqCst);
            if let Ok(mut slot) = live.session.try_lock() {
                if let Some(s) = slot.as_mut() {
                    s.ended_ms = Some(now);
                    view::remember(&mut s.turns, view::past_turn(v));
                }
            }
            if live.dead.load(Ordering::SeqCst) {
                self.forget_live(&v.agent_id);
            }
        }
        on_view(v);
        v.clone()
    }

    /// The user picked an option (`None`: dismissed) for permission `request_id`.
    pub fn answer(&self, request_id: u64, option_id: Option<String>) {
        let Some(rpc) = self.0.perms.lock().unwrap().remove(&request_id) else { return };
        if let Some(cur) = self.0.current.lock().unwrap().as_ref() {
            cur.live.client.answer_permission(rpc, option_id);
            let _ = cur.tx.send(TaskMsg::Answered(request_id));
        }
    }

    /// Stops the running task: open permission asks are refused first, then
    /// the agent is asked to cancel its turn.
    pub fn cancel(&self) {
        let inner = &self.0;
        if !inner.busy.load(Ordering::SeqCst) {
            return;
        }
        inner.cancelled.store(true, Ordering::SeqCst);
        let pending: Vec<(u64, Value)> = inner.perms.lock().unwrap().drain().collect();
        if let Some(cur) = inner.current.lock().unwrap().as_ref() {
            for (id, rpc) in pending {
                cur.live.client.answer_permission(rpc, None);
                let _ = cur.tx.send(TaskMsg::Answered(id));
            }
            cur.live.client.cancel(&cur.session);
        }
        inner.cancel_notify.notify_one();
    }

    /// Kills the agent once it has been idle for 10 minutes (or has died).
    pub fn reap_idle(&self, now: u64) {
        if self.is_busy() {
            return;
        }
        let mut slot = self.0.live.lock().unwrap();
        let reap = match slot.as_ref().and_then(|(_, cell)| cell.get()) {
            Some(Ok(live)) => {
                live.dead.load(Ordering::SeqCst) || now.saturating_sub(live.last_used_ms.load(Ordering::SeqCst)) >= REUSE_MS
            }
            Some(Err(_)) => true,
            None => false,
        };
        if reap {
            *slot = None;
        }
    }

    fn cell_for(&self, agent_id: &str) -> Cell {
        let mut slot = self.0.live.lock().unwrap();
        if let Some((id, cell)) = slot.as_ref() {
            let usable = match cell.get() {
                None => true,
                Some(Ok(live)) => !live.dead.load(Ordering::SeqCst),
                Some(Err(_)) => false,
            };
            if id == agent_id && usable {
                return cell.clone();
            }
        }
        let cell: Cell = Arc::new(OnceCell::new());
        *slot = Some((agent_id.to_string(), cell.clone()));
        cell
    }

    fn forget_live(&self, agent_id: &str) {
        let mut slot = self.0.live.lock().unwrap();
        if slot.as_ref().is_some_and(|(id, _)| id == agent_id) {
            *slot = None;
        }
    }
}

/// The option auto-approve picks: "allow once" only, never "always", which
/// would write to the agent's own permission settings.
pub fn auto_option(options: &[crate::acp::PermOption]) -> Option<String> {
    options.iter().find(|o| o.kind == "allow_once").map(|o| o.id.clone())
}

fn describe(e: &AcpError, entry: &AgentEntry) -> String {
    match e {
        AcpError::AuthRequired => {
            let cmd = entry.requires.as_deref().unwrap_or(&entry.id);
            format!("{} 未登录，请先在终端运行 {} 登录", entry.name, cmd)
        }
        AcpError::Rpc(RpcError::Remote { message, .. }) => message.clone(),
        AcpError::Rpc(RpcError::Closed) => "Agent 意外退出".into(),
        AcpError::Rpc(RpcError::Io(m)) => m.clone(),
    }
}

/// Connects over `connect`, says hello, and starts forwarding what the agent sends.
async fn start_live(entry: &AgentEntry, connect: Connect) -> Result<Arc<Live>, String> {
    let t = connect().await?;
    let (peer, incoming) = RpcPeer::spawn(t.read, t.write);
    let client = match tokio::time::timeout(Duration::from_secs(30), AcpClient::connect(peer)).await {
        Ok(Ok(c)) => c,
        Ok(Err(AcpError::Rpc(RpcError::Closed))) => {
            let tail = last_line(&t.stderr_tail);
            return Err(tail.unwrap_or_else(|| format!("{} 启动后立即退出了", entry.name)));
        }
        Ok(Err(e)) => return Err(describe(&e, entry)),
        Err(_) => return Err(format!("{} 没有响应", entry.name)),
    };
    let live = Arc::new(Live {
        client,
        _child: t.child,
        task_tx: Arc::new(Mutex::new(None)),
        dead: Arc::new(AtomicBool::new(false)),
        session: tokio::sync::Mutex::new(None),
        last_used_ms: AtomicU64::new(now_ms()),
    });
    tokio::spawn(pump(
        Arc::downgrade(&live),
        incoming,
        live.task_tx.clone(),
        live.dead.clone(),
        t.stderr_tail,
    ));
    Ok(live)
}

/// Forwards the agent's messages to the running task until its output closes.
async fn pump(
    live: Weak<Live>,
    mut incoming: mpsc::UnboundedReceiver<Incoming>,
    task_tx: Arc<Mutex<Option<mpsc::UnboundedSender<TaskMsg>>>>,
    dead: Arc<AtomicBool>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
) {
    while let Some(msg) = incoming.recv().await {
        let Some(l) = live.upgrade() else { return };
        let Some(ev) = crate::acp::route_incoming(msg, l.client.peer()) else { continue };
        let tx = task_tx.lock().unwrap().clone();
        match (tx, ev) {
            (Some(tx), ev) => {
                let _ = tx.send(TaskMsg::Event(ev));
            }
            // No task to ask: refuse.
            (None, AgentEvent::Permission(ask)) => l.client.answer_permission(ask.rpc_id, None),
            (None, _) => {}
        }
    }
    dead.store(true, Ordering::SeqCst);
    let tx = task_tx.lock().unwrap().clone();
    if let Some(tx) = tx {
        let _ = tx.send(TaskMsg::Event(AgentEvent::Exited(last_line(&stderr_tail))));
    }
}

fn last_line(tail: &Mutex<VecDeque<String>>) -> Option<String> {
    tail.lock().unwrap().iter().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string())
}

/// Starts the agent program with piped stdio, inside the app's job.
fn process_connect(host: ProcessHost, entry: &AgentEntry, launch: Launchable) -> Connect {
    let name = entry.name.clone();
    Box::new(move || {
        Box::pin(async move {
            use std::process::Stdio;
            use tokio::io::AsyncBufReadExt;
            let mut cmd = (host.agent_command)(&launch.program, &launch.args)?;
            cmd.envs(launch.env.iter().map(|(k, v)| (k, v)))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let mut child = cmd.spawn().map_err(|e| format!("无法启动 {name}：{e}"))?;
            let _ = (host.adopt_child)(&child);
            let stdout = child.stdout.take().ok_or("没有拿到 Agent 的输出")?;
            let stdin = child.stdin.take().ok_or("没有拿到 Agent 的输入")?;
            let tail = Arc::new(Mutex::new(VecDeque::new()));
            if let Some(stderr) = child.stderr.take() {
                let tail = tail.clone();
                tokio::spawn(async move {
                    let mut lines = tokio::io::BufReader::new(stderr).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let mut t = tail.lock().unwrap();
                        t.push_back(line);
                        if t.len() > STDERR_LINES {
                            t.pop_front();
                        }
                    }
                });
            }
            Ok(Transport { read: Box::new(stdout), write: Box::new(stdin), child: Some(child), stderr_tail: tail })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::builtin_entries;
    use crate::models::AgentPhase;
    use crate::acp::PermOption;
    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        /// Chunk, tool, permission ask, then end_turn once answered.
        Normal,
        /// Asks permission, then waits for session/cancel and stops cancelled.
        Cancel,
        /// session/prompt fails with auth_required.
        Auth,
        /// Closes its output in the middle of the prompt.
        Crash,
    }

    struct Fake {
        new_sessions: Arc<AtomicU64>,
        answers: Arc<Mutex<Vec<Value>>>,
    }

    fn entry() -> AgentEntry {
        builtin_entries().into_iter().find(|e| e.id == "claude").unwrap()
    }

    /// An in-memory ACP agent on the other end of a duplex pipe.
    fn fake(mode: Mode) -> (Connect, Fake) {
        let new_sessions = Arc::new(AtomicU64::new(0));
        let answers = Arc::new(Mutex::new(Vec::new()));
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let (n, a) = (new_sessions.clone(), answers.clone());
        tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(theirs);
            let mut lines = BufReader::new(r).lines();
            let mut prompt_id = Value::Null;
            macro_rules! send {
                ($v:expr) => {{
                    let mut s = serde_json::to_string(&$v).unwrap();
                    s.push('\n');
                    if w.write_all(s.as_bytes()).await.is_err() {
                        return;
                    }
                }};
            }
            let update = |u: Value| json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":u}});
            while let Ok(Some(line)) = lines.next_line().await {
                let m: Value = serde_json::from_str(&line).unwrap();
                let id = m["id"].clone();
                match m["method"].as_str() {
                    Some("initialize") => send!(json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":1,"agentCapabilities":{}}})),
                    Some("session/new") => {
                        n.fetch_add(1, Ordering::SeqCst);
                        send!(json!({"jsonrpc":"2.0","id":id,"result":{"sessionId":"s1"}}))
                    }
                    Some("session/prompt") => {
                        prompt_id = id.clone();
                        match mode {
                            Mode::Auth => send!(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"Authentication required"}})),
                            Mode::Crash => {
                                send!(update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"开始"}})));
                                return;
                            }
                            _ => {
                                send!(update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"好的"}})));
                                send!(update(json!({"sessionUpdate":"tool_call","toolCallId":"t1","title":"列出文件","status":"in_progress"})));
                                send!(json!({"jsonrpc":"2.0","id":100,"method":"session/request_permission","params":{
                                    "sessionId":"s1","toolCall":{"toolCallId":"t1","title":"删除 a.txt"},
                                    "options":[{"optionId":"ok","name":"允许","kind":"allow_once"},{"optionId":"no","name":"拒绝","kind":"reject_once"}]}}));
                            }
                        }
                    }
                    Some("session/cancel") => {
                        send!(json!({"jsonrpc":"2.0","id":prompt_id.clone(),"result":{"stopReason":"cancelled"}}))
                    }
                    None if id == json!(100) => {
                        a.lock().unwrap().push(m["result"].clone());
                        if mode == Mode::Normal {
                            send!(update(json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"})));
                            send!(update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"，完成"}})));
                            send!(json!({"jsonrpc":"2.0","id":prompt_id.clone(),"result":{"stopReason":"end_turn"}}));
                        }
                    }
                    _ => {}
                }
            }
        });
        let connect: Connect = Box::new(move || {
            Box::pin(async move {
                let (r, w) = tokio::io::split(ours);
                Ok(Transport { read: Box::new(r), write: Box::new(w), child: None, stderr_tail: Default::default() })
            })
        });
        (connect, Fake { new_sessions, answers })
    }

    /// Answers every permission ask with `answer` as soon as the panel shows it.
    fn answering(rt: &AgentRuntime, answer: Option<&'static str>, seen: Arc<Mutex<Vec<AgentPhase>>>) -> impl FnMut(&AgentView) {
        let rt = rt.clone();
        move |v: &AgentView| {
            seen.lock().unwrap().push(v.phase);
            if let Some(p) = &v.permission {
                match answer {
                    Some(opt) => rt.answer(p.request_id, Some(opt.to_string())),
                    None => rt.cancel(),
                }
            }
        }
    }

    #[tokio::test]
    async fn run_against_fake_agent_reaches_done() {
        let rt = AgentRuntime::new();
        let (connect, fake) = fake(Mode::Normal);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let v = rt
            .run_with(&entry(), connect, PathBuf::from("C:\\w"), vec![ContentBlock::Text("hi".into())], "hi", answering(&rt, Some("ok"), seen.clone()))
            .await;
        assert_eq!(v.phase, AgentPhase::Done);
        assert_eq!(v.text, "好的\n\n，完成");
        assert!(matches!(&v.entries[1], crate::models::AgentStep::Tool { tool } if tool.status == "completed"));
        assert!(v.permission.is_none());
        assert_eq!(*fake.answers.lock().unwrap(), vec![json!({"outcome":{"outcome":"selected","optionId":"ok"}})]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.first(), Some(&AgentPhase::Starting));
        assert!(seen.contains(&AgentPhase::Waiting));
        assert!(!rt.is_busy());
    }

    #[tokio::test]
    async fn cancel_refuses_pending_permission_then_stops_cancelled() {
        let rt = AgentRuntime::new();
        let (connect, fake) = fake(Mode::Cancel);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let v = rt
            .run_with(&entry(), connect, PathBuf::from("C:\\w"), vec![], "hi", answering(&rt, None, seen))
            .await;
        assert_eq!(v.phase, AgentPhase::Cancelled);
        assert_eq!(*fake.answers.lock().unwrap(), vec![json!({"outcome":{"outcome":"cancelled"}})]);
    }

    #[tokio::test]
    async fn second_task_in_same_folder_reuses_session() {
        let rt = AgentRuntime::new();
        let (connect, fake) = fake(Mode::Normal);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cwd = PathBuf::from("C:\\w");
        rt.run_with(&entry(), connect, cwd.clone(), vec![], "a", answering(&rt, Some("ok"), seen.clone())).await;
        // The live process is reused, so this connect is never called.
        let unused: Connect = Box::new(|| Box::pin(async { Err("should not reconnect".to_string()) }));
        let v = rt.run_with(&entry(), unused, cwd, vec![], "b", answering(&rt, Some("ok"), seen.clone())).await;
        assert_eq!(v.phase, AgentPhase::Done);
        assert_eq!(fake.new_sessions.load(Ordering::SeqCst), 1);
        // Another folder gets a new session on the same process.
        let unused: Connect = Box::new(|| Box::pin(async { Err("should not reconnect".to_string()) }));
        rt.run_with(&entry(), unused, PathBuf::from("D:\\x"), vec![], "c", answering(&rt, Some("ok"), seen)).await;
        assert_eq!(fake.new_sessions.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn interjection_cancels_then_runs_in_same_session() {
        let rt = AgentRuntime::new();
        let (connect, fake) = fake(Mode::Cancel);
        let cwd = PathBuf::from("C:\\w");
        let log: Arc<Mutex<Vec<(&'static str, AgentPhase)>>> = Arc::new(Mutex::new(Vec::new()));
        let (rt_a, log_a, cwd_a) = (rt.clone(), log.clone(), cwd.clone());
        let first = tokio::spawn(async move {
            rt_a.run_with(&entry(), connect, cwd_a, vec![], "a", move |v| log_a.lock().unwrap().push(("a", v.phase))).await
        });
        // The first task is now waiting on its permission ask.
        while !log.lock().unwrap().iter().any(|(_, p)| *p == AgentPhase::Waiting) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(rt.current_cwd(), Some(cwd.clone()));
        let unused: Connect = Box::new(|| Box::pin(async { Err("should not reconnect".to_string()) }));
        let (rt_b, log_b) = (rt.clone(), log.clone());
        let second = rt
            .run_with(&entry(), unused, cwd, vec![], "b", move |v| {
                log_b.lock().unwrap().push(("b", v.phase));
                if v.permission.is_some() {
                    rt_b.cancel();
                }
            })
            .await;
        let first = first.await.unwrap();
        assert_eq!(first.phase, AgentPhase::Cancelled);
        assert_eq!(second.phase, AgentPhase::Cancelled);
        assert_eq!(second.instruction, "b");
        assert_eq!(fake.new_sessions.load(Ordering::SeqCst), 1);
        // The first task's ask was refused when the interjection stopped it.
        assert_eq!(fake.answers.lock().unwrap()[0], json!({"outcome":{"outcome":"cancelled"}}));
        // Everything the first task drew came before the second one's first frame.
        let log = log.lock().unwrap();
        let first_b = log.iter().position(|(w, _)| *w == "b").unwrap();
        assert!(log[first_b..].iter().all(|(w, _)| *w == "b"));
        assert!(log[first_b..].iter().any(|(_, p)| *p == AgentPhase::Waiting));
    }

    #[tokio::test]
    async fn a_reused_session_shows_its_earlier_turns() {
        let rt = AgentRuntime::new();
        let (connect, _fake) = fake(Mode::Normal);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cwd = PathBuf::from("C:\\w");
        let first = rt.run_with(&entry(), connect, cwd.clone(), vec![], "a", answering(&rt, Some("ok"), seen.clone())).await;
        assert!(first.earlier.is_empty());
        let unused: Connect = Box::new(|| Box::pin(async { Err("should not reconnect".to_string()) }));
        let head = TurnHead { instruction: "b".into(), thumb: Some("VEhVTUI=".into()) };
        let first_earlier = Arc::new(Mutex::new(None));
        let first_earlier_c = first_earlier.clone();
        let mut inner_cb = answering(&rt, Some("ok"), seen.clone());
        let second = rt.run_with(&entry(), unused, cwd, vec![], head, move |v| {
            let mut slot = first_earlier_c.lock().unwrap();
            if slot.is_none() {
                *slot = Some((v.phase, v.earlier.len()));
            }
            inner_cb(v);
        }).await;
        assert_eq!(*first_earlier.lock().unwrap(), Some((AgentPhase::Starting, 1)));
        assert_eq!(second.attention_thumb.as_deref(), Some("VEhVTUI="));
        assert_eq!(second.earlier.len(), 1);
        assert_eq!(second.earlier[0].instruction, "a");
        assert_eq!(second.earlier[0].phase, AgentPhase::Done);
        // A new folder is a new conversation.
        let unused: Connect = Box::new(|| Box::pin(async { Err("should not reconnect".to_string()) }));
        let third = rt.run_with(&entry(), unused, PathBuf::from("D:\\x"), vec![], "c", answering(&rt, Some("ok"), seen)).await;
        assert!(third.earlier.is_empty());
    }

    #[tokio::test]
    async fn continuation_names_the_turn_a_reused_session_follows() {
        let rt = AgentRuntime::new();
        let cwd = PathBuf::from("C:\\w");
        assert_eq!(rt.continuation(&entry().id, &cwd), None);
        assert_eq!(rt.reusable_cwd(&entry().id), None);
        let (connect, _fake) = fake(Mode::Normal);
        let seen = Arc::new(Mutex::new(Vec::new()));
        rt.run_with(&entry(), connect, cwd.clone(), vec![], "a", answering(&rt, Some("ok"), seen)).await;
        assert_eq!(rt.continuation(&entry().id, &cwd).as_deref(), Some("a"));
        assert_eq!(rt.reusable_cwd(&entry().id), Some(cwd.clone()));
        assert_eq!(rt.continuation(&entry().id, &PathBuf::from("D:\\x")), None);
        assert_eq!(rt.continuation("someone-else", &cwd), None);
        assert_eq!(rt.reusable_cwd("someone-else"), None);
    }

    #[tokio::test]
    async fn auth_required_tells_how_to_log_in() {
        let rt = AgentRuntime::new();
        let (connect, _fake) = fake(Mode::Auth);
        let v = rt.run_with(&entry(), connect, PathBuf::from("C:\\w"), vec![], "hi", |_| {}).await;
        assert_eq!(v.phase, AgentPhase::Failed);
        assert_eq!(v.error.as_deref(), Some("Claude Code 未登录，请先在终端运行 claude 登录"));
    }

    #[tokio::test]
    async fn crash_mid_turn_fails_and_next_task_reconnects() {
        let rt = AgentRuntime::new();
        let (connect, _fake) = fake(Mode::Crash);
        let v = rt.run_with(&entry(), connect, PathBuf::from("C:\\w"), vec![], "hi", |_| {}).await;
        assert_eq!(v.phase, AgentPhase::Failed);
        assert_eq!(v.text, "开始");
        let (connect, fake2) = fake(Mode::Normal);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let v = rt.run_with(&entry(), connect, PathBuf::from("C:\\w"), vec![], "hi", answering(&rt, Some("ok"), seen)).await;
        assert_eq!(v.phase, AgentPhase::Done);
        assert_eq!(fake2.new_sessions.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn spawn_failure_is_failed_with_message() {
        let rt = AgentRuntime::new();
        let bad: Connect = Box::new(|| Box::pin(async { Err("无法启动 Claude Code：找不到文件".to_string()) }));
        let v = rt.run_with(&entry(), bad, PathBuf::from("C:\\w"), vec![], "hi", |_| {}).await;
        assert_eq!((v.phase, v.error.as_deref()), (AgentPhase::Failed, Some("无法启动 Claude Code：找不到文件")));
    }

    #[test]
    fn reap_drops_idle_live_only() {
        let rt = AgentRuntime::new();
        rt.reap_idle(now_ms()); // nothing to reap is fine
        let cell = rt.cell_for("claude");
        let _ = cell.set(Err("x".into()));
        rt.reap_idle(now_ms());
        assert!(rt.0.live.lock().unwrap().is_none());
    }

    #[test]
    fn auto_option_prefers_allow_once() {
        let o = |id: &str, kind: &str| PermOption { id: id.into(), label: id.into(), kind: kind.into() };
        assert_eq!(auto_option(&[o("no", "reject_once"), o("always", "allow_always"), o("once", "allow_once")]), Some("once".into()));
        // Never "always": that would change the agent's own settings.
        assert_eq!(auto_option(&[o("always", "allow_always"), o("no", "reject_once")]), None);
        assert_eq!(auto_option(&[]), None);
    }

    #[tokio::test]
    async fn auto_approve_answers_asks_without_the_panel() {
        let rt = AgentRuntime::new();
        rt.set_auto_approve(true);
        let (connect, fake) = fake(Mode::Normal);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let v = rt.run_with(&entry(), connect, PathBuf::from("C:\\w"), vec![], "hi", move |v| s2.lock().unwrap().push(v.phase)).await;
        assert_eq!(v.phase, AgentPhase::Done);
        assert_eq!(*fake.answers.lock().unwrap(), vec![json!({"outcome":{"outcome":"selected","optionId":"ok"}})]);
        assert!(!seen.lock().unwrap().contains(&AgentPhase::Waiting));
    }

    /// A real task through the user's own agent. Needs it installed and logged in.
    /// Run: cargo test live_agent_round_trip -- --ignored --nocapture  (NEATSAY_LIVE_AGENT=antigravity|claude)
    #[tokio::test]
    #[ignore]
    async fn live_agent_round_trip() {
        let id = std::env::var("NEATSAY_LIVE_AGENT").unwrap_or_else(|_| "antigravity".into());
        let entry = builtin_entries().into_iter().find(|e| e.id == id).unwrap();
        let root = std::env::temp_dir().join("neatsay-live-adapters");
        let find_on_path = |cmd: &str| {
            let paths = std::env::var_os("PATH")?;
            std::env::split_paths(&paths)
                .flat_map(|dir| {
                    #[cfg(windows)]
                    let names = [format!("{cmd}.exe"), format!("{cmd}.cmd"), cmd.to_string()];
                    #[cfg(not(windows))]
                    let names = [cmd.to_string()];
                    names.into_iter().map(move |n| dir.join(n))
                })
                .find(|p| p.is_file())
        };
        let d = crate::detect::detect(&entry, &root, find_on_path);
        println!("{id}: {:?} via {:?}", d.status, d.launch.as_ref().map(|l| &l.program));
        let Some(launch) = d.launch else { panic!("{id} is not ready: {:?}", d.status) };
        let rt = AgentRuntime::new();
        rt.set_auto_approve(true);
        // A task that needs a tool call, so the timeline gets more than text.
        let dir = std::env::temp_dir().join("neatsay-live-task");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        let ask = "用一条命令列出当前文件夹里的文件，然后只回复文件个数";
        let started = std::time::Instant::now();
        let v = rt
            .run(&entry, launch, dir, vec![ContentBlock::Text(ask.into())], ask, |v| {
                println!("{:>6} ms {:?} {} entries", started.elapsed().as_millis(), v.phase, v.entries.len());
            })
            .await;
        for e in &v.entries {
            println!("  {}", serde_json::to_string(e).unwrap().chars().take(300).collect::<String>());
        }
        println!("ended in {:?}: {:?} {:?} {:?}", started.elapsed(), v.phase, v.text, v.error);
        assert_eq!(v.phase, AgentPhase::Done, "{:?}", v.error);
        assert!(!v.text.trim().is_empty());
    }

}
