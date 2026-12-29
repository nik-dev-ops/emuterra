//! The **bridge to the running window** — the MCP tools' live-session half, over
//! `emuterra-ipc`.
//!
//! ## What this module is
//!
//! The MCP server answers a tool that needs a live session by calling
//! [`crate::mcp::tools::Bridge`]. [`NoWindow`] is the answer for a process with no window;
//! **this** module is the answer for a process with one: every method becomes an IPC
//! command to the window —
//!
//! | tool | IPC command |
//! |---|---|
//! | `list_sessions` | `ListTabs` |
//! | `read_output` | `ReadOutput { session, lines }` |
//! | `search_output` | `SearchOutput { session, query }` |
//! | `list_files` | `ListFiles { session, path }` |
//! | `open_session` | `OpenTab { hosts: [host], layout: None, focus: true, title: None }` |
//! | `close_session` | `CloseTab { id }` |
//! | `send_input` | `Confirm { … }`, then `Broadcast { target: Some(session), text }` |
//! | `list_tunnels` | `Tunnel { op: "ls" }` |
//! | `download_file` | `Transfer { op: "get", args: ["@tab", remote, local] }` |
//! | `upload_file` | `Transfer { op: "put", args: ["@tab", local, remote] }` |
//! | `run_command` | `Exec { host, cmd }` |
//!
//! The last four are the commands the **window** answers: its Tunnels panel, its transfer
//! queue and its own `Exec` (the parallel runner's path, with the output captured).
//!
//! ## A long command has a long bound
//!
//! `Exec` runs a command on a host, and a host may take as long as the
//! product's own `parallel.default_timeout_ms` allows. The transport's
//! ordinary bound (`cli.ipc_timeout_ms`, two seconds by default) is the bound
//! of a **tick**, not of a command: the `Exec` call waits
//! [`emuterra_ipc::LONG_COMMAND_TIMEOUT`] instead.
//!
//! ## No window is a **refusal**, never a hang
//!
//! The transport's timeout (`cli.ipc_timeout_ms`) bounds every call, and a
//! call that fails because nobody is there — the socket is missing, the
//! connection is refused, or the deadline passed — becomes
//! [`BridgeError::NoWindow`], whose sentence is "no window is running". The
//! bridge never retries a failure into a loop and never waits without a
//! deadline.
//!
//! ## `send_input` reaches the pane **only after the person allows it**
//!
//! The text travels to the window in a `Confirm` **and nowhere else** until
//! the answer says `{"allowed": true}`. Only then is the **same string** —
//! byte for byte, with no normalisation and no line ending added — written
//! into the session with `Broadcast`. A refusal, a cancelled panel, a closed
//! window and an answer that is not a `true` are all [`BridgeError::Refused`],
//! and the pane receives nothing.
//!
//! ## The confirmation waits on a **person**, not on a machine
//!
//! `cli.ipc_timeout_ms` is the bound on a peer that is a program; a person
//! reading the exact text is not a program, and the transport's two seconds
//! would close the panel before it was read. So the `Confirm` call gets
//! [`CONFIRM_TIMEOUT`], and every other call keeps the configured timeout.

use std::path::PathBuf;
use std::time::Duration;

use emuterra_ipc::{
    Answer, Client, Command, Endpoint, ErrorCode, IpcError, Response, ResponseData,
};
use emuterra_session::{lock_options, FileLock, IpcSettings, Paths, Settings};
use serde_json::Value;

use crate::mcp::tools::{Approval, Bridge, BridgeError, SessionHost};

/// How long the bridge waits for a **person** to answer a confirmation.
///
/// Five minutes, and it is a **bound and not a setting**: the schema names no
/// key for it, and a confirmation that
/// waits for ever is a hang. It is long enough to read a command
/// several times and short enough that a forgotten panel does not hold a
/// connection for the whole session.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(300);

/// The complete host information an MCP client may learn through `list_hosts`.
/// Keep this projection separate from the bookmark model, which also carries
/// credential paths, sealed startup macros, notes, and tunnel configuration.
#[derive(serde::Serialize)]
struct McpHostSummary<'a> {
    name: &'a str,
    alias: Option<&'a str>,
    group: Option<&'a str>,
    hostname: &'a str,
    port: u16,
    user: &'a str,
}

/// The **asker** a bridge uses: one command in, one answer out.
///
/// A trait and not `Client` outright, for the same reason [`Bridge`] is one:
/// a test records what was asked and answers without a socket, and the real
/// implementation is one `Client::call_with_id` a line.
pub trait Transport {
    /// Sends one command and returns the window's answer.
    fn call(&self, command: Command, timeout: Duration) -> Result<Answer, IpcError>;
}

/// The **real** transport: one connection, one request, one answer.
///
/// The id is [`emuterra_ipc::unique_request_id`] and not the client's own
/// counter: the window's dedup table is shared by every client of the socket,
/// and a counter that starts at one in every process would let one MCP server
/// be answered with another's answer (the same defect the command line's
/// calls already avoid).
#[derive(Debug, Clone)]
pub struct ClientTransport {
    endpoint: Endpoint,
    retries: u32,
    max_message: u64,
}

impl ClientTransport {
    /// A transport to `endpoint`, with the retry count and the frame bound
    /// the settings name.
    pub fn new(endpoint: Endpoint, retries: u32, max_message: u64) -> ClientTransport {
        ClientTransport {
            endpoint,
            retries,
            max_message,
        }
    }

    /// The endpoint this transport talks to.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }
}

impl Transport for ClientTransport {
    fn call(&self, command: Command, timeout: Duration) -> Result<Answer, IpcError> {
        let mut client = Client::new(
            self.endpoint.clone(),
            timeout,
            self.retries,
            self.max_message,
        );
        client.call_with_id(emuterra_ipc::unique_request_id(), command)
    }
}

/// The **window**, as the MCP tools' [`Bridge`].
#[derive(Debug, Clone)]
pub struct WindowBridge<T: Transport = ClientTransport> {
    transport: T,
    bookmarks_path: PathBuf,
    settings_path: PathBuf,
    /// The bound on every ordinary call — `cli.ipc_timeout_ms`.
    timeout: Duration,
    /// The bound on a confirmation — [`CONFIRM_TIMEOUT`].
    confirm_timeout: Duration,
    /// The bound on a **long** command — `emuterra_ipc::LONG_COMMAND_TIMEOUT`.
    ///
    /// `Exec` runs a command on a host, and the host may take as long as the
    /// product's own `parallel.default_timeout_ms` allows. The transport's
    /// ordinary bound (two seconds by default) is the bound of a **tick**, not
    /// of a command.
    exec_timeout: Duration,
}

impl WindowBridge<ClientTransport> {
    /// The bridge a process with settings builds: the endpoint, the timeout,
    /// the retries and the frame bound are the settings' own — `cli.ipc_path`,
    /// `cli.ipc_timeout_ms`, `cli.ipc_retries` and
    /// `cli.ipc_max_message_bytes`, read through `IpcSettings`.
    pub fn from_settings(settings: &Settings) -> WindowBridge<ClientTransport> {
        let paths = Paths::resolve();
        let ipc = IpcSettings::from_settings(&paths, settings);
        let endpoint = Endpoint::resolve(settings.str_or_default("cli.ipc_path"), &ipc.socket);
        WindowBridge::from_settings_at(settings, endpoint)
    }

    /// A bridge for a window at a given endpoint.
    pub fn from_settings_at(
        settings: &Settings,
        endpoint: Endpoint,
    ) -> WindowBridge<ClientTransport> {
        let paths = Paths::resolve();
        let ipc = IpcSettings::from_settings(&paths, settings);
        WindowBridge::new(
            ClientTransport::new(endpoint, ipc.retries, ipc.max_message_bytes),
            ipc.timeout(),
        )
    }
}

impl<T: Transport> WindowBridge<T> {
    /// A bridge over a transport, with the timeout an ordinary call gets.
    pub fn new(transport: T, timeout: Duration) -> WindowBridge<T> {
        let paths = Paths::resolve();
        WindowBridge {
            transport,
            bookmarks_path: paths.bookmarks_file(),
            settings_path: paths.settings_file(),
            timeout,
            confirm_timeout: CONFIRM_TIMEOUT,
            exec_timeout: emuterra_ipc::LONG_COMMAND_TIMEOUT,
        }
    }

    /// The bridge that reads hosts from an explicit local bookmark store.
    pub fn with_bookmark_paths(mut self, bookmarks: PathBuf, settings: PathBuf) -> Self {
        self.bookmarks_path = bookmarks;
        self.settings_path = settings;
        self
    }

    /// The bridge with another bound on a confirmation — a test's own.
    pub fn with_confirm_timeout(mut self, timeout: Duration) -> WindowBridge<T> {
        self.confirm_timeout = timeout;
        self
    }

    /// The bridge with another bound on a **long** command — a test's own.
    pub fn with_exec_timeout(mut self, timeout: Duration) -> WindowBridge<T> {
        self.exec_timeout = timeout;
        self
    }

    /// The transport the bridge asks.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// **One call**, with the configured timeout, as the answer's value.
    fn call(&self, command: Command) -> Result<Value, BridgeError> {
        self.call_with(command, self.timeout)
    }

    /// One call with an explicit timeout.
    fn call_with(&self, command: Command, timeout: Duration) -> Result<Value, BridgeError> {
        match self.transport.call(command, timeout) {
            Ok(answer) => value_of(answer),
            // **Nobody is there** — the two failures a missing window
            // produces, and the same two the command line treats as "no
            // window is running" (`cmd_ipc::no_window_answered`).
            Err(error) if no_window_answered(&error) => Err(BridgeError::NoWindow),
            Err(error) => Err(BridgeError::Failed {
                reason: error.to_string(),
            }),
        }
    }

    /// The value as the tool's text — the answer a client reads.
    fn text(&self, value: Value) -> Result<String, BridgeError> {
        serde_json::to_string(&value).map_err(|error| BridgeError::Failed {
            reason: format!("the window's answer is not text: {error}"),
        })
    }

    /// The **host** of a session, from the window's own tab list.
    ///
    /// The gate (SEC-B-1) and the confirmation panel both need the host the
    /// program knows for a session, never the client's word: a tab's `host`
    /// field is the pane's own origin (empty for a **local** pane), and a tab
    /// that is not there is refused **before** anything is shown, so a
    /// confirmation cannot be about a session that does not exist. An empty
    /// host is [`SessionHost::Local`] — a fact the panel may name as the local
    /// machine; anything else is never treated as local.
    fn resolve_session_host(&self, session: &str) -> Result<SessionHost, BridgeError> {
        let id = session_id(session)?;
        let value = self.call(Command::ListTabs)?;
        let tabs =
            value
                .get("tabs")
                .and_then(Value::as_array)
                .ok_or_else(|| BridgeError::Failed {
                    reason: "the window's tab list is not a list".to_string(),
                })?;
        let tab = tabs
            .iter()
            .find(|tab| tab.get("id").and_then(Value::as_u64) == Some(id))
            .ok_or_else(|| BridgeError::Refused {
                reason: format!("no session has the id {id}"),
            })?;
        let host = tab.get("host").and_then(Value::as_str).unwrap_or("");
        if host.trim().is_empty() {
            Ok(SessionHost::Local)
        } else {
            Ok(SessionHost::Remote(host.to_string()))
        }
    }
}

/// **The gate's question**, answered by the window's own panel.
///
/// The server asks this for every `Ask` that is **not** an `Execute` tool; an
/// `Execute` tool's handler asks with the exact text instead (`send_input`
/// does, and [`Bridge::confirms_before_acting`] is how the server knows). The
/// panel is the same `ai_confirm` panel, and its heading says whether the
/// tool would type into a session or act on a window resource.
///
/// **No window, no answer:** a transport failure is a **refusal**, never an
/// `Allow` and never a hang.
impl<T: Transport> crate::permission::Asker for WindowBridge<T> {
    fn ask(&self, request: &crate::permission::AskRequest) -> crate::permission::AskAnswer {
        let command = Command::Confirm {
            tool: request.tool.name().to_string(),
            text: request.summary.clone(),
            host: request.host.clone().unwrap_or_default(),
            reason: request.reason.clone(),
            rule: request.rule.clone(),
        };
        match self.call_with(command, self.confirm_timeout) {
            Ok(value) => {
                if value
                    .get("allowed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    match remembered(&value) {
                        Some(always) => crate::permission::AskAnswer::AllowAndRemember { always },
                        None => crate::permission::AskAnswer::Allow,
                    }
                } else {
                    crate::permission::AskAnswer::Refuse
                }
            }
            Err(_) => crate::permission::AskAnswer::Refuse,
        }
    }
}

/// What a person's *Allow* said about the next calls: `Some(true)` for always,
/// `Some(false)` for this agent session, `None` for this once. A word this
/// build does not know is "this once".
fn remembered(answer: &Value) -> Option<bool> {
    match answer.get("remember").and_then(Value::as_str) {
        Some("always") => Some(true),
        Some("session") => Some(false),
        _ => None,
    }
}

impl<T: Transport> Bridge for WindowBridge<T> {
    /// Forwards a tool call's activity to the window. It is **best effort**: a
    /// window that is gone must not turn a tool's answer into a wait, and the
    /// event carries no content the tool itself did not send.
    fn activity(&self, event: &crate::mcp::tools::ActivityEvent) {
        let command = Command::McpActivity {
            tool: event.tool.clone(),
            session: event.session.clone(),
            host: event.host.clone(),
            phase: event.phase.as_str().to_string(),
            outcome: event.outcome.map(|outcome| outcome.as_str().to_string()),
            text: event.text.clone(),
            note: event.note.clone(),
        };
        let _ = self.call_with(command, Duration::from_millis(500));
    }

    /// **Yes**: `send_input` asks through the window's own confirmation panel
    /// (the exact text, the tool and the host) before it broadcasts. The
    /// folder of a host is its bookmark's group, looked up by name or by
    /// alias in the local bookmark store (the window's own file).
    fn host_folder(&self, host: &str) -> Option<String> {
        let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
            self.bookmarks_path.clone(),
            self.settings_path.clone(),
        );
        let bookmarks = store.load().ok()?;
        bookmarks
            .iter()
            .find(|b| b.name == host || b.alias.as_deref() == Some(host))
            .and_then(|b| b.group.clone())
            .filter(|g| !g.trim().is_empty())
    }

    /// The window's own answer: the hosts of its connected panes. A window
    /// that does not answer, or that does not send the list, has none.
    fn host_is_open(&self, host: &str) -> bool {
        self.call(Command::ListTabs).is_ok_and(|value| {
            value
                .get("connected_hosts")
                .and_then(Value::as_array)
                .is_some_and(|hosts| hosts.iter().any(|open| open.as_str() == Some(host)))
        })
    }

    fn confirms_before_acting(&self) -> bool {
        true
    }

    fn list_sessions(&self) -> Result<String, BridgeError> {
        let value = self.call(Command::ListTabs)?;
        self.text(value)
    }

    /// The hosts are read from the local bookmark file; they are not an IPC
    /// command and therefore remain available when no session is open.
    fn list_hosts(&self) -> Result<String, BridgeError> {
        let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
            self.bookmarks_path.clone(),
            self.settings_path.clone(),
        );
        let bookmarks = store.load().map_err(|error| BridgeError::Failed {
            reason: format!("the local host bookmarks could not be read: {error}"),
        })?;
        let hosts: Vec<_> = bookmarks
            .iter()
            .map(|bookmark| McpHostSummary {
                name: &bookmark.name,
                alias: bookmark.alias.as_deref(),
                group: bookmark.group.as_deref(),
                hostname: &bookmark.hostname,
                port: bookmark.port,
                user: &bookmark.user,
            })
            .collect();
        serde_json::to_string(&hosts).map_err(|error| BridgeError::Failed {
            reason: format!("the local host list could not be encoded: {error}"),
        })
    }

    /// The **tunnels** are the window's Tunnels panel, asked over the IPC's
    /// own `Tunnel` command — the same command the command line's
    /// `emt tunnel ls --window` asks.
    fn list_tunnels(&self) -> Result<String, BridgeError> {
        let value = self.call(Command::Tunnel {
            op: "ls".to_string(),
            args: Vec::new(),
        })?;
        self.text(value)
    }

    /// A **download** is the window's transfer queue, asked over the IPC's
    /// own `Transfer` command — the same command the command line's
    /// `emt get --window` asks.
    ///
    /// The **session** is the tab the queue runs on, and the window's own
    /// form of a remote path is `@TAB:PATH`: the queue uses the connection of
    /// that tab's Files pane, so the path is relative to that host.
    fn download_file(
        &self,
        session: &str,
        remote_path: &str,
        local_path: &str,
    ) -> Result<String, BridgeError> {
        let tab = tab_of(session)?;
        let value = self.call(Command::Transfer {
            op: "get".to_string(),
            args: vec![tab, remote_path.to_string(), local_path.to_string()],
        })?;
        self.text(value)
    }

    /// An **upload** is the window's transfer queue, asked over the IPC's own
    /// `Transfer` command — the same command the command line's
    /// `emt put --window` asks.
    fn upload_file(
        &self,
        session: &str,
        local_path: &str,
        remote_path: &str,
    ) -> Result<String, BridgeError> {
        let tab = tab_of(session)?;
        let value = self.call(Command::Transfer {
            op: "put".to_string(),
            args: vec![tab, local_path.to_string(), remote_path.to_string()],
        })?;
        self.text(value)
    }

    /// A **command in a session** is the window's own `RunInSession`
    /// command: the command is typed into the session's pane and the window
    /// answers when it finishes. The connection is held with the **long**
    /// bound.
    fn run_in_session(
        &self,
        session: &str,
        command: &str,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        let value = self.call_with(
            Command::RunInSession {
                session: session.to_string(),
                command: command.to_string(),
                timeout_ms,
            },
            self.exec_timeout,
        )?;
        self.text(value)
    }

    /// A **command on a host** is the window's own `Exec` command — the
    /// parallel runner's path, with the output captured.
    ///
    /// The call waits the **long** bound and not the ordinary one: a command
    /// that runs on a host is not a tick.
    fn run_command(&self, host: &str, command: &str) -> Result<String, BridgeError> {
        let value = self.call_with(
            Command::Exec {
                host: host.to_string(),
                cmd: command.to_string(),
            },
            self.exec_timeout,
        )?;
        self.text(value)
    }

    /// The **host** of a session — the program's own answer, for the gate and
    /// for a panel that has to name where the action would go (SEC-B-1).
    fn session_host(&self, session: &str) -> SessionHost {
        self.resolve_session_host(session)
            .unwrap_or(SessionHost::Unknown)
    }

    /// The **door** of a tool that acts on the machine: the window's own
    /// confirmation panel, with the tool's name, the exact text and the host.
    ///
    /// Only an *Allow* answers `Ok`; a refused panel, a closed window and an
    /// answer that is not a `true` are all a refusal.
    fn confirm(&self, tool: &str, text: &str, host: &str) -> Result<(), BridgeError> {
        self.confirm_with_reason(tool, text, host, "")
    }

    /// The same door, with the command rule behind the question on the panel.
    fn confirm_with_reason(
        &self,
        tool: &str,
        text: &str,
        host: &str,
        reason: &str,
    ) -> Result<(), BridgeError> {
        self.confirm_and_remember(tool, text, host, reason, "")
            .map(|_| ())
    }

    fn remember_always(&self, host: &str, rule: &str) -> Result<(), BridgeError> {
        let failed = |error: String| BridgeError::Failed {
            reason: format!("the answer could not be saved: {error}"),
        };
        let load =
            || Settings::load(&self.settings_path).map_err(|error| failed(error.to_string()));
        // One lock over the read and the write, so that of two answers given at
        // once neither is lost.
        let lock = FileLock::acquire_with(&self.settings_path, lock_options(&load()?))
            .map_err(|error| failed(error.to_string()))?;
        let mut settings = load()?;
        let mut grants = settings.get_list("ai.mcp.grants").unwrap_or_default();
        let entry = format!("{host}={rule}");
        if grants.contains(&entry) {
            return Ok(());
        }
        grants.push(entry);
        let value = serde_json::to_string(&grants).map_err(|error| failed(error.to_string()))?;
        settings
            .set("ai.mcp.grants", &value)
            .and_then(|()| settings.save_under_lock(&self.settings_path, &lock))
            .map_err(|error| failed(error.to_string()))
    }

    fn confirm_and_remember(
        &self,
        tool: &str,
        text: &str,
        host: &str,
        reason: &str,
        rule: &str,
    ) -> Result<Option<bool>, BridgeError> {
        let answer = self.call_with(
            Command::Confirm {
                tool: tool.to_string(),
                text: text.to_string(),
                host: host.to_string(),
                reason: reason.to_string(),
                rule: rule.to_string(),
            },
            self.confirm_timeout,
        )?;
        let allowed = answer
            .get("allowed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if allowed {
            Ok(remembered(&answer))
        } else {
            Err(BridgeError::Refused {
                reason: "the person refused to allow it".to_string(),
            })
        }
    }

    fn read_output(&self, session: &str, lines: i64) -> Result<String, BridgeError> {
        let value = self.call(Command::ReadOutput {
            session: session.to_string(),
            lines,
        })?;
        self.text(value)
    }

    fn read_screen(&self, session: &str) -> Result<String, BridgeError> {
        let value = self.call(Command::ReadScreen {
            session: session.to_string(),
        })?;
        self.text(value)
    }

    fn send_key(&self, session: &str, key: &str) -> Result<String, BridgeError> {
        let value = self.call(Command::SendKey {
            session: session.to_string(),
            key: key.to_string(),
        })?;
        self.text(value)
    }

    fn search_output(&self, session: &str, query: &str) -> Result<String, BridgeError> {
        let value = self.call(Command::SearchOutput {
            session: session.to_string(),
            query: query.to_string(),
        })?;
        self.text(value)
    }

    /// A wait for new output is the window's own pending request: the
    /// connection is held with the **long** bound and the window answers it
    /// from its tick, never by blocking its frame.
    fn wait_output(
        &self,
        session: &str,
        pattern: Option<&str>,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        let value = self.call_with(
            Command::WaitOutput {
                session: session.to_string(),
                pattern: pattern.map(str::to_string),
                quiet_ms,
                timeout_ms,
            },
            self.exec_timeout,
        )?;
        self.text(value)
    }

    fn list_files(&self, session: &str, path: &str) -> Result<String, BridgeError> {
        let value = self.call(Command::ListFiles {
            session: session.to_string(),
            path: path.to_string(),
        })?;
        self.text(value)
    }

    fn open_session(&self, host: &str) -> Result<String, BridgeError> {
        let value = self.call(Command::OpenTab {
            hosts: vec![host.to_string()],
            layout: None,
            // The tool opened a session for the **agent**: it must not steal
            // the focus from the tab the owner is typing in.
            focus: false,
            title: None,
        })?;
        self.text(value)
    }

    fn close_session(&self, session: &str) -> Result<String, BridgeError> {
        let id = session_id(session)?;
        let value = self.call(Command::CloseTab { id })?;
        self.text(value)
    }

    /// **The confirmation is the door**: the exact text reaches the pane
    /// only after a person pressed *Allow*, and then it is the same bytes.
    fn send_input(&self, session: &str, text: &str) -> Result<String, BridgeError> {
        self.send_input_with(session, text, &Approval::default())
    }

    /// `send_input` under the command rules: a pre-approved call skips the
    /// panel, any other asks with the rule's reason on it.
    fn send_input_with(
        &self,
        session: &str,
        text: &str,
        approval: &Approval,
    ) -> Result<String, BridgeError> {
        let host = match self.resolve_session_host(session)? {
            SessionHost::Remote(host) => host,
            SessionHost::Local => String::new(),
            SessionHost::Unknown => {
                return Err(BridgeError::Refused {
                    reason: format!("the host of session {session} is unknown"),
                });
            }
        };
        let allowed = if approval.pre_approved {
            true
        } else {
            let answer = self.call_with(
                Command::Confirm {
                    tool: "send_input".to_string(),
                    text: text.to_string(),
                    host,
                    reason: approval.reason.clone(),
                    rule: String::new(),
                },
                self.confirm_timeout,
            )?;
            answer
                .get("allowed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        if !allowed {
            return Err(BridgeError::Refused {
                reason: "the person refused to send the text".to_string(),
            });
        }
        let value = self.call(Command::Broadcast {
            target: Some(session.to_string()),
            text: text.to_string(),
        })?;
        self.text(value)
    }
}

/// A session id — a tab or a pane — as the number the window's commands take.
fn session_id(session: &str) -> Result<u64, BridgeError> {
    session.trim().parse().map_err(|_| BridgeError::Refused {
        reason: format!("`{session}` is not a tab or a pane id"),
    })
}

/// A session id, as the **tab** the window's transfer queue runs on.
///
/// The queue's own form of a tab is `@<id>` (the same form the command
/// line's `emt get --window` uses), and a name that is not an id is
/// refused **before** anything is asked of the window.
fn tab_of(session: &str) -> Result<String, BridgeError> {
    let id = session_id(session)?;
    Ok(format!("@{id}"))
}

/// Whether the failure means **no window answered** — the same rule the
/// command line's own calls use (`crates/emuterra-cli/src/cmd_ipc.rs`).
fn no_window_answered(error: &IpcError) -> bool {
    matches!(error, IpcError::Io(_) | IpcError::Timeout { .. })
}

/// The window's answer, as a value — or the refusal it carries.
///
/// A `Secret` answer is **not** a tool's answer: no tool of the registry asks
/// for a secret, and a secret that wandered into a tool's text would be the
/// one thing this crate exists to keep off the wire.
fn value_of(answer: Answer) -> Result<Value, BridgeError> {
    match answer.response {
        Response::Ok(ResponseData::Json(value)) => Ok(value),
        Response::Ok(ResponseData::Secret(_)) => Err(BridgeError::Failed {
            reason: "the window answered with a secret, and no tool asked for one".to_string(),
        }),
        Response::Err { code, message } => match code {
            // The window refused the command, or the thing it names is not
            // there: both are the tool's refusal with the window's own
            // sentence.
            ErrorCode::Refused | ErrorCode::NotFound => {
                Err(BridgeError::Refused { reason: message })
            }
            // Everything else is a fault the client cannot act on.
            other => Err(BridgeError::Failed {
                reason: format!("{other}: {message}"),
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::*;

    struct Silent;

    impl Transport for Silent {
        fn call(&self, _: Command, _: Duration) -> Result<Answer, IpcError> {
            unreachable!("saving an answer asks the window nothing")
        }
    }

    #[test]
    fn answers_saved_at_once_are_all_kept() {
        let dir = tempfile::tempdir().expect("a directory");
        let settings = dir.path().join("settings.toml");
        const ROUNDS: usize = 25;
        let start = Barrier::new(2);
        std::thread::scope(|scope| {
            for writer in ["one", "two"] {
                let bridge = WindowBridge::new(Silent, Duration::from_secs(1))
                    .with_bookmark_paths(dir.path().join("bookmarks.toml"), settings.clone());
                let start = &start;
                scope.spawn(move || {
                    for round in 0..ROUNDS {
                        start.wait();
                        bridge
                            .remember_always(writer, &format!("rule-{round}"))
                            .expect("saved");
                    }
                });
            }
        });
        let grants = Settings::load(&settings)
            .expect("the settings")
            .get_list("ai.mcp.grants")
            .expect("the list");
        assert_eq!(grants.len(), 2 * ROUNDS, "{grants:?}");
    }
}
