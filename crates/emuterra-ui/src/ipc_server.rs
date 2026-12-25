//! The **window's half** of the IPC protocol.
//!
//! # What this module is
//!
//! The socket is how a **second program** tells this window to open a tab,
//! close one, broadcast and quit. The transport — the framing, the peer check,
//! the dedup table and the pool of workers — belongs to [`emuterra_ipc`], and
//! this module is the part that is **the window's**: what a request means, and
//! how the answer gets back to the client that asked.
//!
//! # The three rules this module keeps
//!
//! 1. **The window never blocks on a client.** A request is handed to the
//!    window through a channel and the window drains it in its tick
//!    ([`crate::app::TerminalApp::tick`]), so a client that connects and says
//!    nothing costs **its own connection** and nothing else.
//! 2. **A secret is a secret on every step of the way.** The answer to a
//!    `SecretPrompt` is a [`emuterra_ipc::SecretAnswer`], whose `Debug` prints
//!    `«redacted»`, and the panel that collects it is the window's **masked**
//!    one. Nothing here formats the answer into a log line or an error
//!    message.
//! 3. **The socket is the authority**: whether another instance is running is
//!    asked of the **socket** first, and the lock file is the second opinion —
//!    never the other way round.
//!
//! # What the window does with a request
//!
//! Every command is carried out **through the path a click already takes**:
//! opening a tab goes through the same function the quick-connect row's
//! `Enter` goes through, closing a tab goes through the same
//! [`crate::app::TerminalApp::close_pane`], and a broadcast goes through the
//! same rule [`crate::app::broadcast_targets`] is. A command that had a
//! second, private implementation would be a second answer to "what does
//! opening a tab mean".
//!
//! # The slow handler
//!
//! A `SecretPrompt` is the one command that **waits for a person**, and it is
//! the reason the transport answers each connection on its own thread: the
//! request parks on the window's own prompt bridge, the masked panel is drawn,
//! and **every other client is answered while the person is still typing**.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use emuterra_ipc::{
    Answer, Command, Endpoint, ErrorCode, IpcError, Request, ResponseData, SecretAnswer, Server,
};
use serde_json::{json, Value};

use crate::prompt::{PromptBridge, PromptReply, PromptRequest};

/// **How many long commands the window answers at once** (SEC-B-8).
///
/// The IPC server has eight workers; a long command (`WaitOutput`,
/// `RunInSession`, `Confirm`, `SecretPrompt`) may hold its worker for
/// minutes. At most this many may wait together, so the rest of the pool is
/// always free for ordinary commands such as `ListTabs` or `Ping`; the next
/// long command is refused at once with "busy, try again".
pub const MAX_LONG_COMMANDS: usize = 4;

/// The bound on a `Confirm` answer: the same five-minute bound the MCP bridge
/// waits for a person (`CONFIRM_TIMEOUT`).
pub const CONFIRM_PROMPT_TIMEOUT: Duration = emuterra_ai::mcp::window::CONFIRM_TIMEOUT;

/// The bound on a `SecretPrompt` answer: a person typing, so a human-scale
/// bound (SEC-B-8b), the same one the CLI's `askpass` waits for the window.
/// `cli.ipc_timeout_ms` (two seconds) would close the panel under the person.
pub const SECRET_PROMPT_TIMEOUT: Duration = emuterra_ipc::SECRET_PROMPT_TIMEOUT;

/// [`SECRET_PROMPT_TIMEOUT`] as a function, for the call site.
pub fn secret_prompt_timeout() -> Duration {
    SECRET_PROMPT_TIMEOUT
}

/// A held slot of the long-command limit; released on drop.
struct LongGuard {
    live: Arc<AtomicUsize>,
}

impl Drop for LongGuard {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The way the IPC thread **wakes** the window's event loop.
///
/// The window is asleep between frames, and a request that arrived while it
/// slept has to be noticed **now** — not at the next `WaitUntil` deadline,
/// which may be a whole frame period away. So the thread that accepted the
/// request wakes the loop through winit's own proxy, and the proxy is the
/// loop's, handed over when the loop made it.
///
/// An `Option` inside a mutex because the proxy **exists only after the loop
/// was built**: a request that arrives before that has to wait for the window
/// to be built, and the channel it waits in is the window's tick.
#[derive(Clone, Default, Debug)]
pub struct Wakeup {
    inner: Arc<Mutex<Option<winit::event_loop::EventLoopProxy<()>>>>,
}

impl Wakeup {
    /// Hands the loop's proxy over.
    pub fn set(&self, proxy: winit::event_loop::EventLoopProxy<()>) {
        let mut slot = lock(&self.inner);
        *slot = Some(proxy);
    }

    /// Wakes the loop, if there is a loop to wake.
    pub fn wake(&self) {
        // Clone the process proxy while holding the slot lock, then call
        // winit after the guard is gone. Sending an event may cross into the
        // platform's event loop and must not run under a shared lock.
        let proxy = lock(&self.inner).as_ref().cloned();
        if let Some(proxy) = proxy {
            let _ = proxy.send_event(());
        }
    }
}

/// The lock of a mutex, taking a poisoned mutex's contents with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A request the **window** has to carry out, and the way to answer it.
///
/// The command is the request's own, and the sender is the **connection's**
/// half of the answer: the window sends the answer when it has one, which for
/// a `SecretPrompt` is when the person has typed it.
#[derive(Debug)]
pub struct WindowRequest {
    /// The id of the request this answers — the same id the client sent.
    pub id: u64,
    /// What the client wants.
    pub command: Command,
    /// Where the answer goes.
    reply: Sender<Answer>,
}

impl WindowRequest {
    /// Answers the request.
    pub fn answer(self, answer: Answer) {
        let _ = self.reply.send(answer);
    }

    /// The **sender** of the answer, taken out of the request.
    ///
    /// A command that runs **off** the window's tick (`Exec`) is answered by
    /// the worker that ran it, and the worker needs the sender — the request
    /// itself stays with the window.
    pub fn take_reply(self) -> Sender<Answer> {
        self.reply
    }
}

/// A **command to run on a host**, off the window's tick.
///
/// `Exec` is the one command that **runs something**: a command on a host, on
/// the parallel runner's own path, with the output captured. The window's
/// tick draws and answers — it must not wait for a host — so the work is
/// handed over as a **closure** and a thread of this process runs it, and
/// the thread answers when the command ends.
pub struct ExecTask {
    work: Box<dyn FnOnce() -> Result<Value, String> + Send>,
}

impl ExecTask {
    /// A task that is the given work.
    pub fn new(work: impl FnOnce() -> Result<Value, String> + Send + 'static) -> ExecTask {
        ExecTask {
            work: Box::new(work),
        }
    }

    /// Runs the work and answers with what it said.
    fn run(self) -> Result<Value, String> {
        (self.work)()
    }
}

/// The **work** of a `ListFiles` on a **remote** session, off the window's tick.
///
/// A remote listing is a **network round trip**: the window's tick must not wait
/// for a server — a slow server must not freeze the window — so the work is
/// handed over as a **closure** and a thread of this process runs it, and the
/// thread answers when the server has answered.
///
/// The shape is [`ExecTask`]'s: the same window, the same answer, and the
/// request's own id carried through.
pub struct ListFilesTask {
    work: Box<dyn FnOnce() -> Result<Value, String> + Send>,
}

impl ListFilesTask {
    /// A task that is the given work.
    pub fn new(work: impl FnOnce() -> Result<Value, String> + Send + 'static) -> ListFilesTask {
        ListFilesTask {
            work: Box::new(work),
        }
    }

    /// Runs the work and answers with what it said.
    fn run(self) -> Result<Value, String> {
        (self.work)()
    }
}

/// What the window does with the requests that arrive over the socket.
///
/// A **trait** and not a set of free functions, because the window's own
/// fields are private to `app.rs` and a free function could not reach them —
/// and because a test can hand the bridge a **fake** window and drive the
/// whole path without a display server.
pub trait WindowPort {
    /// Opens a tab for the named hosts.
    fn open_tab(
        &mut self,
        hosts: &[String],
        layout: Option<&str>,
        focus: bool,
        title: Option<&str>,
    ) -> Result<Value, String>;

    /// Opens a new window of the process with a fresh local shell.
    ///
    /// The default refuses: a port that cannot make a window says so.
    fn new_window(&mut self) -> Result<Value, String> {
        Err("this window cannot open another window".to_string())
    }

    /// Closes the tab with this id.
    fn close_tab(&mut self, id: u64) -> Result<Value, String>;

    /// The tabs the window has open.
    fn list_tabs(&mut self) -> Value;

    /// Writes text into the window's panes.
    fn broadcast(&mut self, target: Option<&str>, text: &str) -> Result<Value, String>;

    /// The last `lines` lines of a session's output.
    fn read_output(&mut self, session: &str, lines: i64) -> Result<Value, String>;

    /// The lines of a session's output that match a query.
    fn search_output(&mut self, session: &str, query: &str) -> Result<Value, String>;

    /// The screen of a session as it is now.
    fn read_screen(&mut self, _session: &str) -> Result<Value, String> {
        Err("this window cannot show its screen".to_string())
    }

    /// Presses one named key in a session.
    fn send_key(&mut self, _session: &str, _key: &str) -> Result<Value, String> {
        Err("this window cannot press a key".to_string())
    }

    /// Records one MCP tool call's **activity** event.
    #[allow(clippy::too_many_arguments, reason = "the command's own fields")]
    fn mcp_activity(
        &mut self,
        _tool: &str,
        _session: Option<&str>,
        _host: Option<&str>,
        _phase: &str,
        _outcome: Option<&str>,
        _text: Option<&str>,
        _note: Option<&str>,
    ) {
    }

    /// Starts a **pending wait** for new output in a session.
    ///
    /// The wait is answered from the window's tick and never blocks it: the
    /// reply sender is the connection's own half of the answer.
    #[allow(clippy::too_many_arguments, reason = "the command's own fields")]
    fn start_wait_output(
        &mut self,
        _session: &str,
        _pattern: Option<&str>,
        _quiet_ms: Option<u64>,
        _timeout_ms: Option<u64>,
        _reply: Sender<Answer>,
        _id: u64,
    ) -> Result<(), String> {
        Err("this window cannot wait for output".to_string())
    }

    /// Types a command into a session and starts its **pending wait**.
    #[allow(clippy::too_many_arguments, reason = "the command's own fields")]
    fn start_run_in_session(
        &mut self,
        _session: &str,
        _command: &str,
        _timeout_ms: Option<u64>,
        _reply: Sender<Answer>,
        _id: u64,
    ) -> Result<(), String> {
        Err("this window cannot run commands in a session".to_string())
    }

    /// The files of a session at a path.
    fn list_files(&mut self, session: &str, path: &str) -> Result<Value, String>;

    /// The **work** of a `ListFiles` on a **remote** session, off the window's
    /// tick.
    ///
    /// A **local** session's directory is a filesystem read and is answered on
    /// the tick — that is what [`WindowPort::list_files`] is. A **remote**
    /// session's directory belongs to the server, and a listing that waited
    /// for the network in the window's tick would freeze the window: the work
    /// is handed over as a closure and a thread of this process runs it.
    ///
    /// `None` when the listing is the window's own — a local session, or a
    /// session that is not there at all (and the ordinary path answers that
    /// one with its own sentence).
    fn list_files_task(&mut self, _session: &str, _path: &str) -> Option<ListFilesTask> {
        None
    }

    /// Starts the macro of that name on a tab (`None` = the active one).
    fn play_macro_named(&mut self, name: &str, tab: Option<u64>) -> Result<Value, String>;

    /// A transfer operation (`ls`, `put`, `get`, `pause`, `resume`, `cancel`)
    /// on the window's queue.
    fn transfer(&mut self, op: &str, args: &[String]) -> Result<Value, String>;

    /// A tunnel operation (`ls`, `start`, `stop`) on the Tunnels panel.
    fn tunnel(&mut self, op: &str, args: &[String]) -> Result<Value, String>;

    /// The **work** of an `Exec`: a command on a host, off the window's tick.
    ///
    /// `None` when this window cannot run commands at all — the answer is
    /// then a refusal with a sentence, and not a hang.
    ///
    /// The default is `None`: a port that has no runner says so, and a port
    /// that has one hands the work over.
    fn exec_task(&mut self, _host: &str, _cmd: &str) -> Option<ExecTask> {
        None
    }

    /// How the window is.
    fn status(&mut self) -> Value;

    /// Asks the window to close.
    fn quit(&mut self);
}

/// Carries one request out and answers it.
///
/// The answer is **always** sent, even when the command failed: a client that
/// waits for an answer and gets none waits for the whole timeout, and a
/// refusal is a fact the client can act on.
// Runs one window request against the port and sends the answer back.
pub fn carry_out(port: &mut dyn WindowPort, request: WindowRequest) {
    let id = request.id;
    // The **long** command: `Exec` runs a command on a host, and the window's
    // tick must not wait for a host. The work goes to a thread of this
    // process and the thread answers when the command ends — the connection
    // is held (by the IPC thread that asked) and the window keeps drawing.
    if let Command::Exec { host, cmd } = &request.command {
        let Some(task) = port.exec_task(host, cmd) else {
            let why = format!(
                "`{host}` is not the alias of a saved host; use an alias from the \
                 host list, or run the command in an open session"
            );
            request.answer(Answer::err(id, ErrorCode::Refused, why));
            return;
        };
        let reply = request.take_reply();
        std::thread::spawn(move || {
            let answer = match task.run() {
                Ok(data) => Answer::ok(id, ResponseData::Json(data)),
                Err(why) => Answer::err(id, ErrorCode::Refused, why),
            };
            let _ = reply.send(answer);
        });
        return;
    }
    // The **command in a session**: it is typed in at once and the wait
    // is registered as a pending request answered from the tick.
    if let Command::RunInSession {
        session,
        command,
        timeout_ms,
    } = request.command.clone()
    {
        let id = request.id;
        let reply = request.take_reply();
        let fallback = reply.clone();
        return match port.start_run_in_session(&session, &command, timeout_ms, reply, id) {
            Ok(()) => {}
            Err(why) => {
                let _ = fallback.send(Answer::err(id, ErrorCode::Refused, why));
            }
        };
    }
    // The **pending wait**: the window registers the wait and answers
    // it from its tick, so the frame loop never sleeps for output.
    if let Command::WaitOutput {
        session,
        pattern,
        quiet_ms,
        timeout_ms,
    } = request.command.clone()
    {
        let id = request.id;
        let reply = request.take_reply();
        let fallback = reply.clone();
        return match port.start_wait_output(
            &session,
            pattern.as_deref(),
            quiet_ms,
            timeout_ms,
            reply,
            id,
        ) {
            Ok(()) => {}
            Err(why) => {
                let _ = fallback.send(Answer::err(id, ErrorCode::Refused, why));
            }
        };
    }
    // The **remote listing**: a network round trip, answered off the tick.
    // The window's own answer is a filesystem read (a local session), and it
    // is the ordinary path below.
    if let Command::ListFiles { session, path } = &request.command {
        if let Some(task) = port.list_files_task(session, path) {
            let reply = request.take_reply();
            std::thread::spawn(move || {
                let answer = match task.run() {
                    Ok(data) => Answer::ok(id, ResponseData::Json(data)),
                    Err(why) => Answer::err(id, ErrorCode::Refused, why),
                };
                let _ = reply.send(answer);
            });
            return;
        }
    }
    let answer = match &request.command {
        Command::OpenTab {
            hosts,
            layout,
            focus,
            title,
        } => match port.open_tab(hosts, layout.as_deref(), *focus, title.as_deref()) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::NewWindow => match port.new_window() {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::CloseTab { id: tab } => match port.close_tab(*tab) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::NotFound, why),
        },
        Command::ListTabs => Answer::ok(id, ResponseData::Json(port.list_tabs())),
        Command::Broadcast { target, text } => match port.broadcast(target.as_deref(), text) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::PlayMacro { name, tab } => match port.play_macro_named(name, *tab) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::NotFound, why),
        },
        Command::ReadOutput { session, lines } => match port.read_output(session, *lines) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::SearchOutput { session, query } => match port.search_output(session, query) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::ReadScreen { session } => match port.read_screen(session) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::SendKey { session, key } => match port.send_key(session, key) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        // Answered by the pending-wait paths above, never by the synchronous
        // dispatch.
        Command::RunInSession { .. } => Answer::err(
            id,
            ErrorCode::Internal,
            "a command in a session is answered from the window's tick, not by the dispatch",
        ),
        Command::WaitOutput { .. } => Answer::err(
            id,
            ErrorCode::Internal,
            "a wait is answered from the window's tick, not by the dispatch",
        ),
        Command::ListFiles { session, path } => match port.list_files(session, path) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::McpActivity {
            tool,
            session,
            host,
            phase,
            outcome,
            text,
            note,
        } => {
            port.mcp_activity(
                tool,
                session.as_deref(),
                host.as_deref(),
                phase,
                outcome.as_deref(),
                text.as_deref(),
                note.as_deref(),
            );
            Answer::ok(id, ResponseData::Json(json!({ "recorded": true })))
        }
        // A confirmation is **not** carried out on the window's tick: it
        // waits for a person, and a tick that waited would draw no panel.
        // [`Handler::confirm`] answers it from the connection's own thread.
        // This arm is the answer for a path that does not exist in this build
        // — a second endpoint for the same command would be a confirmation
        // nobody saw.
        Command::Confirm { .. } => Answer::err(
            id,
            ErrorCode::Internal,
            "a confirmation is answered by the person, not by the window's tick",
        ),
        Command::Transfer { op, args } => match port.transfer(op, args) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::Tunnel { op, args } => match port.tunnel(op, args) {
            Ok(data) => Answer::ok(id, ResponseData::Json(data)),
            Err(why) => Answer::err(id, ErrorCode::Refused, why),
        },
        Command::Status => Answer::ok(id, ResponseData::Json(port.status())),
        Command::Quit => {
            port.quit();
            Answer::ok(id, ResponseData::Json(json!({ "closing": true })))
        }
        Command::Ping => Answer::ok(id, ResponseData::Json(json!({ "pong": true }))),
        // The reserved commands (`Exec`, `ParallelRun`) never reach the window: the server answers
        // them with `not_built` before the request is handed over.
        other => Answer::err(
            id,
            ErrorCode::NotBuilt {
                phase: emuterra_ipc::PHASE_UNKNOWN,
            },
            format!("the `{}` command is not supported", other.name()),
        ),
    };
    request.answer(answer);
}

/// The window's end of the channel: the requests that arrived.
#[derive(Debug)]
pub struct IpcBridge {
    requests: Receiver<WindowRequest>,
    /// How many requests are **waiting**.
    ///
    /// A counter and not `Receiver::len`, which the standard library does not
    /// have: the count is the sender's (`Arc<AtomicUsize>`, shared with the
    /// server) and it is the only way to ask "is there something for me"
    /// without **taking** the request and losing it.
    pending: Arc<AtomicUsize>,
}

impl IpcBridge {
    /// A bridge over a channel, and the counter the two ends share.
    pub fn new(requests: Receiver<WindowRequest>, pending: Arc<AtomicUsize>) -> Self {
        IpcBridge { requests, pending }
    }

    /// Takes the requests that arrived, **oldest first**.
    ///
    /// `try_recv` and not a blocking receive: the window's tick must never
    /// wait for a client, and a client that is slow is the client's own
    /// business.
    pub fn drain(&self) -> Vec<WindowRequest> {
        let mut out = Vec::new();
        loop {
            match self.requests.try_recv() {
                Ok(request) => out.push(request),
                Err(TryRecvError::Empty) => break,
                // The window is gone: the sender was dropped, and there is
                // nobody left to answer.
                Err(TryRecvError::Disconnected) => break,
            }
        }
        self.pending.fetch_sub(out.len(), Ordering::AcqRel);
        out
    }

    /// How many requests are waiting, without taking them.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }
}

/// The window's IPC server: the socket, and the thread that accepts on it.
///
/// The server is **started once** and lives as long as the window: the accept
/// loop is on a thread of its own, and the window never waits for it.
#[derive(Debug)]
pub struct IpcServer {
    endpoint: Endpoint,
    to_window: Sender<WindowRequest>,
    wakeup: Wakeup,
}

impl IpcServer {
    /// Binds the socket and starts answering.
    ///
    /// `max_message` is `cli.ipc_max_message_bytes`, `dedup_entries` is
    /// `cli.ipc_dedup_entries` and `idle_timeout` is how long a connection may
    /// say nothing before it is dropped — **the same three numbers the client
    /// was told**.
    ///
    /// `prompts` is the window's own prompt bridge: it is what a
    /// `SecretPrompt` asks through, and it is the reason the masked panel is
    /// **the window's** panel and not a second one drawn for the socket.
    // Starts the IPC server on the endpoint with the given limits and window wakeup.
    pub fn start(
        endpoint: Endpoint,
        max_message: u64,
        dedup_entries: usize,
        idle_timeout: Duration,
        wakeup: Wakeup,
        prompts: PromptBridge,
    ) -> Result<(Self, IpcBridge), IpcError> {
        let (to_window, requests) = channel();
        // The counter the two ends share: the server counts what it hands
        // over, and the bridge counts what it has taken.
        let pending = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&pending);
        let server = Server::bind(&endpoint, max_message, dedup_entries, idle_timeout)?;
        let handler = Handler {
            to_window: to_window.clone(),
            prompts,
            wakeup: wakeup.clone(),
            idle_timeout,
            pending: counted,
            long_running: Arc::new(AtomicUsize::new(0)),
        };
        std::thread::Builder::new()
            .name("emuterra-ipc".to_string())
            .spawn(move || server.accept_loop(move |request| handler.handle(request)))
            .map_err(|e| {
                IpcError::Other(format!("the IPC server's thread could not be started: {e}"))
            })?;
        Ok((
            IpcServer {
                endpoint,
                to_window,
                wakeup,
            },
            IpcBridge::new(requests, pending),
        ))
    }

    /// The endpoint the server listens on.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The way to wake the window.
    pub fn wakeup(&self) -> &Wakeup {
        &self.wakeup
    }

    /// The channel the window's requests arrive on.
    pub fn to_window(&self) -> &Sender<WindowRequest> {
        &self.to_window
    }
}

/// What the accept thread does with one request.
struct Handler {
    to_window: Sender<WindowRequest>,
    prompts: PromptBridge,
    wakeup: Wakeup,
    idle_timeout: Duration,
    /// The counter the window's bridge reads: how many requests are waiting.
    pending: Arc<AtomicUsize>,
    /// How many long commands are waiting together (SEC-B-8).
    long_running: Arc<AtomicUsize>,
}

impl Handler {
    /// Takes one of the long-command slots, or `None` when the limit is full.
    fn acquire_long(&self) -> Option<LongGuard> {
        let mut current = self.long_running.load(Ordering::Acquire);
        loop {
            if current >= MAX_LONG_COMMANDS {
                return None;
            }
            match self.long_running.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(LongGuard {
                        live: Arc::clone(&self.long_running),
                    })
                }
                Err(now) => current = now,
            }
        }
    }

    /// Answers one request.
    // Dispatches the request: reserved commands are answered here, the rest go to the window.
    fn handle(&self, request: Request) -> Answer {
        let id = request.id;
        // The **reserved** commands are answered here and never reach the
        // window: the window cannot do them, and a window that was asked to
        // would have to answer "I cannot" in its own words.
        if let Some(answer) = request.cmd.not_built_answer(id) {
            return answer;
        }
        // The long commands are bounded together (SEC-B-8): a fifth is
        // refused **immediately** so four of the eight workers stay free for
        // ordinary commands.
        let _long_guard = if matches!(
            &request.cmd,
            Command::WaitOutput { .. }
                | Command::RunInSession { .. }
                | Command::Confirm { .. }
                | Command::SecretPrompt { .. }
        ) {
            match self.acquire_long() {
                Some(guard) => Some(guard),
                None => {
                    return Answer::err(
                        id,
                        ErrorCode::Refused,
                        format!(
                            "busy, try again: the window already has {MAX_LONG_COMMANDS} long \
                             requests waiting"
                        ),
                    )
                }
            }
        } else {
            None
        };
        match request.cmd {
            // The **slow** command: it waits for a person, and it waits on
            // the window's own prompt bridge so that the panel is the
            // window's masked one.
            Command::SecretPrompt { prompt, confirm } => self.secret_prompt(id, prompt, confirm),
            // The **other slow command**: the confirmation panel. It waits
            // for the same inbox and the same wake-up, and the answer is a
            // value rather than a fault because "the person said no" is an
            // answer and not a broken window.
            Command::Confirm {
                tool,
                text,
                host,
                reason,
                rule,
            } => self.confirm(id, tool, text, host, reason, rule),
            command => {
                // A **long** command (`Exec`) is answered in longer than a
                // tick, so the wait is the bound that command has and not the
                // transport's ordinary one.
                let wait = if command.is_long() {
                    command.timeout_bound()
                } else {
                    self.idle_timeout
                };
                let (reply, answers) = channel();
                self.pending.fetch_add(1, Ordering::AcqRel);
                if self
                    .to_window
                    .send(WindowRequest { id, command, reply })
                    .is_err()
                {
                    return Answer::err(
                        id,
                        ErrorCode::Internal,
                        "the window is gone, and the request was not carried out",
                    );
                }
                // The window is asleep: it is woken **now**, so the answer is
                // not a whole frame period late.
                self.wakeup.wake();
                // The wait is **bounded**: a window that never answers must
                // not hold this connection (and this thread) for ever.
                match answers.recv_timeout(wait) {
                    Ok(answer) => answer,
                    Err(_) => Answer::err(
                        id,
                        ErrorCode::Internal,
                        "the window did not answer in time, and the request was not carried out",
                    ),
                }
            }
        }
    }

    /// Asks the person for a secret, through the window's own bridge.
    ///
    /// The bridge is asked **and the loop is woken**: the question is in the
    /// window's inbox before the wake, so the window's next tick finds it and
    /// puts the panel up. Asking first and waking afterwards would be a race
    /// the window would lose half the time — it would wake, find an empty
    /// inbox and go back to sleep with the question still waiting.
    // Asks the window for a secret and waits for the reply, waking the window loop first.
    fn secret_prompt(&self, id: u64, prompt: String, confirm: bool) -> Answer {
        let request = PromptRequest::Secret { prompt, confirm };
        let reply =
            self.prompts
                .ask_woken_timeout(request, || self.wakeup.wake(), secret_prompt_timeout());
        match reply {
            // The answer is a **secret** on the wire and in every `Debug`:
            // [`emuterra_ipc::SecretAnswer`] prints `«redacted»`.
            PromptReply::Password { password, .. } => Answer::ok(
                id,
                ResponseData::Secret(SecretAnswer::new(password.expose().to_string())),
            ),
            _ => Answer::err(
                id,
                ErrorCode::Refused,
                "the person did not answer the prompt, and no secret was given",
            ),
        }
    }

    /// Asks the person to confirm a tool's **exact** text.
    ///
    /// The panel is the window's own confirmation panel
    /// ([`crate::ai_confirm`]) through the same inbox and wake-up the secret
    /// question uses, and its **default button is Refuse**. Only a person's
    /// *Allow* answers `true`; a cancelled panel, a closed window and any
    /// other button answer `false` — the answer that cannot type anything.
    fn confirm(
        &self,
        id: u64,
        tool: String,
        text: String,
        host: String,
        reason: String,
        rule: String,
    ) -> Answer {
        // Every MCP-originated confirmation goes through the shared visible
        // renderer here, before the panel request is built (SEC-B-2); the
        // renderer is idempotent, so the panel's own pass keeps one mark per
        // control and the raw text on the wire is unchanged.
        let text = emuterra_termcore::visible::render_visible(&text);
        let request = PromptRequest::AiConfirm {
            tool,
            text,
            host,
            reason,
            rule,
        };
        let reply =
            self.prompts
                .ask_woken_timeout(request, || self.wakeup.wake(), CONFIRM_PROMPT_TIMEOUT);
        let answer = match reply {
            PromptReply::AiConfirm { allow } => json!({ "allowed": allow }),
            PromptReply::AiConfirmRemember { always } => json!({
                "allowed": true,
                "remember": if always { "always" } else { "session" },
            }),
            _ => json!({ "allowed": false }),
        };
        Answer::ok(id, ResponseData::Json(answer))
    }
}

/// Whether a window is answering at `endpoint`.
///
/// The **socket is the authority**: a window that is running answers `Ping`,
/// whatever the lock file says — and a lock file whose pid cannot be read is
/// a lock whose holder is gone, which is the other half of the same
/// decision.
///
/// The timeout is **short**: the question is "is anybody there", and a
/// window that is not there must not make the second instance wait for the
/// whole client timeout.
pub fn a_window_answers(endpoint: &Endpoint, timeout: Duration) -> bool {
    let mut client = emuterra_ipc::Client::new(endpoint.clone(), timeout, 0, u64::MAX);
    matches!(
        client.call(Command::Ping),
        Ok(answer) if matches!(answer.response, emuterra_ipc::Response::Ok(_))
    )
}
