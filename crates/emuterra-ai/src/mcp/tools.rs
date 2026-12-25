//! The **tool registry** — the thirteen tools of the design as **data**.
//!
//! ## Why the registry is a table and not a `match`
//!
//! Three things would otherwise be written three times and could disagree:
//! the **name** a client calls, the **description** the client reads, and the
//! **class** the permission gate decides on. The class is already one table —
//! `crate::permission::TOOL_CLASSES` — and this module **reads** it instead
//! of repeating it: a tool's class is a fact about the tool, and a second copy
//! of it is a fact that can be wrong.
//!
//! ## The bridge
//!
//! A tool that needs a live session is answered by **the program**, and the
//! program is reached over a **trait** ([`Bridge`]). With no program there is
//! nobody to ask, and the answer is a **refusal** with the sentence "no window
//! is running" and not a hang.
//!
//! ## The four tools that were **reserved**
//!
//! Four of the thirteen tools need the window: `run_command` (the IPC's
//! `Exec`), `download_file` and `upload_file` (its `Transfer`) and
//! `list_tunnels` (its `Tunnel`). The window answers the
//! IPC's own commands, so the tools ask the window and answer with its words.

use std::fmt;

use serde_json::{json, Value};

use crate::permission::{Target, Tool, ToolClass};

/// **What the program knows about a session's host** (SEC-B-1).
///
/// A session is a tab or a pane; only the program's own tab list can say
/// which host it runs on. `Unknown` is the honest answer when there is no
/// program or the id names no tab — and with a non-empty
/// `ai.mcp.allow_hosts` the gate fails closed on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionHost {
    /// The session runs on this remote host (the host alias).
    Remote(String),
    /// The session is a **local** one: the program knows it has no remote
    /// host.
    Local,
    /// The host could not be resolved.
    Unknown,
}

/// The **sentence** a call is refused with when there is no program to ask.
pub const NO_WINDOW: &str = "no window is running";

/// How a tool call ended, for the window's activity list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityOutcome {
    /// The call was allowed and succeeded.
    Allowed,
    /// The call was refused (by the gate or the person).
    Refused,
    /// The call failed (bad arguments or a bridge fault).
    Error,
}

impl ActivityOutcome {
    /// The word the window reads.
    pub fn as_str(self) -> &'static str {
        match self {
            ActivityOutcome::Allowed => "allowed",
            ActivityOutcome::Refused => "refused",
            ActivityOutcome::Error => "error",
        }
    }

    /// The outcome of that word.
    pub fn parse(word: &str) -> Option<ActivityOutcome> {
        match word {
            "allowed" => Some(ActivityOutcome::Allowed),
            "refused" => Some(ActivityOutcome::Refused),
            "error" => Some(ActivityOutcome::Error),
            _ => None,
        }
    }
}

/// Which half of a tool call an activity event describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityPhase {
    /// The call has started and has not answered yet.
    Started,
    /// The call ended, with an outcome.
    Finished,
}

impl ActivityPhase {
    /// The word the window reads.
    pub fn as_str(self) -> &'static str {
        match self {
            ActivityPhase::Started => "start",
            ActivityPhase::Finished => "finish",
        }
    }
}

/// One tool call's **activity** event, for the window's badge, status strip
/// and activity list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityEvent {
    /// The tool's name.
    pub tool: String,
    /// The session the call acts on, when it names one.
    pub session: Option<String>,
    /// The host the call acts on, when it names one.
    pub host: Option<String>,
    /// Start or finish.
    pub phase: ActivityPhase,
    /// The outcome, on a finish.
    pub outcome: Option<ActivityOutcome>,
    /// The exact text for Execute tools.
    pub text: Option<String>,
    /// The command rule's verdict and rule, when one decided the call
    /// (`asked: destructive (rm)`).
    pub note: Option<String>,
}

// ---------------------------------------------------------------------------
// The bridge
// ---------------------------------------------------------------------------

/// What went wrong on the way to the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    /// **Nobody is there** — no window, no program.
    ///
    /// "Until it lands, every session tool refuses with the sentence 'no
    /// window is running' rather than hanging".
    NoWindow,
    /// The program **refused** the call, and the reason says why.
    Refused {
        /// Why the call was refused.
        reason: String,
    },
    /// The call **failed**, and the reason says how.
    Failed {
        /// What went wrong.
        reason: String,
    },
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::NoWindow => f.write_str(NO_WINDOW),
            BridgeError::Refused { reason } | BridgeError::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for BridgeError {}

/// The **bridge** to the running program — the window, over the IPC.
///
/// Every method answers with **text**: the answer a client reads. The trait
/// is a trait and not a function, because the program is not always there
/// and because a test must be able to answer without one.
pub trait Bridge {
    /// The sessions the window has open.
    fn list_sessions(&self) -> Result<String, BridgeError>;

    /// The hosts the program knows.
    fn list_hosts(&self) -> Result<String, BridgeError>;

    /// The tunnels the program has open.
    fn list_tunnels(&self) -> Result<String, BridgeError>;

    /// Downloads a file from a session into a local directory.
    fn download_file(
        &self,
        session: &str,
        remote_path: &str,
        local_path: &str,
    ) -> Result<String, BridgeError>;

    /// Uploads a local file into a session.
    fn upload_file(
        &self,
        session: &str,
        local_path: &str,
        remote_path: &str,
    ) -> Result<String, BridgeError>;

    /// Runs a command on a host and answers with what it printed.
    fn run_command(&self, host: &str, command: &str) -> Result<String, BridgeError>;

    /// Runs a command in a visible terminal session and waits for its end.
    fn run_in_session(
        &self,
        session: &str,
        command: &str,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError>;

    /// The **host** of a session — resolved by the program for the host rule
    /// and for a panel that has to name where the action would go (SEC-B-1).
    ///
    /// `Unknown` when the program does not know (a bridge that has no window
    /// knows nothing): the gate fails closed on it when a list is set, and the
    /// panel names the session id rather than claiming the local machine.
    fn session_host(&self, _session: &str) -> SessionHost {
        SessionHost::Unknown
    }

    /// Whether the window has a **connected** session on this host.
    ///
    /// An agent may open more sessions on such a host without a question; any
    /// other host is a new connection and is always asked about. A program
    /// that does not know answers `false`, so the person is asked.
    fn host_is_open(&self, _host: &str) -> bool {
        false
    }

    /// [`Bridge::confirm_with_reason`] whose answer may be **remembered** as
    /// `rule`. `Some(true)` is "always on this host", `Some(false)` "until the
    /// agent disconnects" and `None` "this once". A program that has no such
    /// panel answers for this once.
    fn confirm_and_remember(
        &self,
        tool: &str,
        text: &str,
        host: &str,
        reason: &str,
        _rule: &str,
    ) -> Result<Option<bool>, BridgeError> {
        self.confirm_with_reason(tool, text, host, reason)
            .map(|()| None)
    }

    /// Writes an "always" answer to the settings, as `host=rule`.
    fn remember_always(&self, _host: &str, _rule: &str) -> Result<(), BridgeError> {
        Ok(())
    }

    /// The **bookmark folder** (the group path, `Prod/Web`) of a host, for the
    /// folder entries of `ai.mcp.host_permission`. `None` when the program does
    /// not know it; the default knows nothing.
    fn host_folder(&self, _host: &str) -> Option<String> {
        None
    }

    /// Asks the person to allow the tool's **exact** text.
    ///
    /// The default **refuses**: a program that cannot ask is not a program
    /// that may act. The window's bridge asks through the window's own
    /// confirmation panel (the tool's name, the exact text and the host), and
    /// only an *Allow* answers `Ok`.
    fn confirm(&self, _tool: &str, _text: &str, _host: &str) -> Result<(), BridgeError> {
        Err(BridgeError::Refused {
            reason: "this program cannot ask the person to allow it".to_string(),
        })
    }

    /// [`Bridge::confirm`] with the **command rule** behind the question
    /// ("Destructive: rm"), which the panel shows above the exact text. The
    /// default ignores the reason.
    fn confirm_with_reason(
        &self,
        tool: &str,
        text: &str,
        host: &str,
        reason: &str,
    ) -> Result<(), BridgeError> {
        let _ = reason;
        self.confirm(tool, text, host)
    }

    /// [`Bridge::send_input`] under an [`Approval`]: a pre-approved call is
    /// written without the bridge's own question. The default is
    /// [`Bridge::send_input`] — a bridge that does not know approvals keeps
    /// asking, which is the safe direction.
    fn send_input_with(
        &self,
        session: &str,
        text: &str,
        approval: &Approval,
    ) -> Result<String, BridgeError> {
        let _ = approval;
        self.send_input(session, text)
    }

    /// The last `lines` lines of a session's output.
    fn read_output(&self, session: &str, lines: i64) -> Result<String, BridgeError>;

    /// The lines of a session's output that match a query.
    fn search_output(&self, session: &str, query: &str) -> Result<String, BridgeError>;

    /// Waits for new output in a session: a pattern, quiet, or the timeout.
    fn wait_output(
        &self,
        session: &str,
        pattern: Option<&str>,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError>;

    /// The **screen** of a session as it is now: its rows, the cursor and
    /// whether a full-screen program owns it.
    fn read_screen(&self, _session: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    /// Presses one **named key** in a session (`ctrl+c`, `up`, `f10`). The
    /// caller has already asked the person.
    fn send_key(&self, _session: &str, _key: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    /// The files of a session, at a path.
    fn list_files(&self, session: &str, path: &str) -> Result<String, BridgeError>;

    /// Opens a session on a host.
    fn open_session(&self, host: &str) -> Result<String, BridgeError>;

    /// Closes a session.
    fn close_session(&self, session: &str) -> Result<String, BridgeError>;

    /// Writes text into a session.
    fn send_input(&self, session: &str, text: &str) -> Result<String, BridgeError>;

    /// Reports a tool call's **activity** to the program, when the program
    /// keeps an activity list (the window does). The default does nothing.
    fn activity(&self, _event: &ActivityEvent) {}

    /// Whether this bridge **asks the person itself** before an `Execute` tool
    /// acts.
    ///
    /// The window's bridge shows the tool's name, the **exact text** and the
    /// host in its confirmation panel, and only then broadcasts (the panel is
    /// inside [`Bridge::send_input`]). The MCP server's gate asks a **generic**
    /// question — the tool, its class and a host — and for an `Execute` tool
    /// that question would be a second panel with **less** than the first and
    /// no host (the host is the window's answer to `ListTabs`, which the gate
    /// has not asked). So a bridge that confirms itself says so, and the
    /// server lets its own question be the door.
    ///
    /// The default is **false**, and it is the safe direction: a bridge that
    /// does not ask is refused by the gate when nobody can be asked.
    fn confirms_before_acting(&self) -> bool {
        false
    }
}

/// The **explainer** — the program that answers a question with a model.
///
/// It is a second trait and not a method of [`Bridge`], because the answer
/// comes from a **model** and not from the window: a window is on the other
/// side of the IPC and a model is not.
pub trait Explainer {
    /// Explains the text and answers with the model's words.
    fn explain(&self, text: &str) -> Result<String, BridgeError>;
}

/// The bridge of a program that **is not there**.
///
/// Every call is refused with the sentence "no window is running".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoWindow;

impl Bridge for NoWindow {
    fn list_sessions(&self) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn list_hosts(&self) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn list_tunnels(&self) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn download_file(
        &self,
        _session: &str,
        _remote_path: &str,
        _local_path: &str,
    ) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn upload_file(
        &self,
        _session: &str,
        _local_path: &str,
        _remote_path: &str,
    ) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn run_command(&self, _host: &str, _command: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn run_in_session(
        &self,
        _session: &str,
        _command: &str,
        _timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn read_output(&self, _session: &str, _lines: i64) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn search_output(&self, _session: &str, _query: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn wait_output(
        &self,
        _session: &str,
        _pattern: Option<&str>,
        _quiet_ms: Option<u64>,
        _timeout_ms: Option<u64>,
    ) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn list_files(&self, _session: &str, _path: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn open_session(&self, _host: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn close_session(&self, _session: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }

    fn send_input(&self, _session: &str, _text: &str) -> Result<String, BridgeError> {
        Err(BridgeError::NoWindow)
    }
}

// ---------------------------------------------------------------------------
// The call
// ---------------------------------------------------------------------------

/// What the **command rules** decided about a call before the handler runs.
///
/// `pre_approved` means the level and the classifier let the command run
/// without a question, so the handler does not ask; otherwise the handler asks
/// as it always did, and `reason` ("Destructive: rm") goes on the panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Approval {
    /// The command may run without the handler's own question.
    pub pre_approved: bool,
    /// The rule behind the question, or empty.
    pub reason: String,
    /// The rule the answer may be remembered as, or empty.
    pub rule: String,
    /// What the person chose: `Some(always)` when the answer is remembered.
    pub remembered: std::cell::Cell<Option<bool>>,
}

/// One **call** of a tool — the arguments, the program and the model.
pub struct Call<'a> {
    /// What the command rules decided; the default asks with no reason.
    pub approval: Approval,
    /// The arguments, as the client sent them.
    pub args: &'a Value,
    /// The program the call is answered by.
    pub bridge: &'a dyn Bridge,
    /// The model, when one is in use.
    pub explainer: Option<&'a (dyn Explainer + Sync)>,
}

impl<'a> Call<'a> {
    /// A named string argument.
    pub fn str_arg(&self, name: &str) -> Result<&'a str, ToolError> {
        match self.args.get(name).and_then(Value::as_str) {
            Some(value) => Ok(value),
            None => Err(ToolError::InvalidParams {
                reason: format!("the argument `{name}` is missing or is not a string"),
            }),
        }
    }

    /// A named string argument, when the client sent one.
    pub fn opt_str_arg(&self, name: &str) -> Option<&'a str> {
        self.args.get(name).and_then(Value::as_str)
    }

    /// A named integer argument.
    pub fn int_arg(&self, name: &str) -> Result<i64, ToolError> {
        match self.args.get(name).and_then(Value::as_i64) {
            Some(value) => Ok(value),
            None => Err(ToolError::InvalidParams {
                reason: format!("the argument `{name}` is missing or is not a number"),
            }),
        }
    }

    /// An **optional** non-negative integer argument.
    pub fn opt_u64_arg(&self, name: &str) -> Result<Option<u64>, ToolError> {
        match self.args.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .map(Some)
                .ok_or_else(|| ToolError::InvalidParams {
                    reason: format!("the argument `{name}` is not a non-negative integer"),
                }),
        }
    }
}

/// What a tool's answer can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// The call was **refused** — the gate said no, or the program did.
    Refused {
        /// Why it was refused.
        reason: String,
    },
    /// The call was **allowed** and did not work: no such host, a connection
    /// that failed, a session that is gone.
    Failed {
        /// What went wrong.
        reason: String,
    },
    /// The **arguments** do not fit the tool.
    InvalidParams {
        /// What is wrong with them.
        reason: String,
    },
}

impl ToolError {
    /// The sentence a client reads.
    pub fn message(&self) -> String {
        match self {
            ToolError::Refused { reason } | ToolError::Failed { reason } => reason.clone(),
            ToolError::InvalidParams { reason } => reason.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// The registry
// ---------------------------------------------------------------------------

/// The **handler** of a tool — the function that answers a call.
pub type Handler = fn(&Call<'_>) -> Result<String, ToolError>;

/// One **entry** of the registry.
#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    /// The tool itself.
    pub tool: Tool,
    /// The description the client reads.
    pub description: &'static str,
    /// The **input schema**, as the JSON the client is given.
    pub schema: &'static str,
    /// Whether the **handler** asks the person itself, with the exact text.
    ///
    /// The window's panel shows the tool's name, the **exact** text and the
    /// host, and a generic question has neither the text nor the host. A tool
    /// that asks itself is the door, and the server does not ask a second
    /// question beside it.
    ///
    /// A tool that acts on the machine — `run_command`, `upload_file` — asks
    /// itself: a file that leaves the machine and a command that runs on a
    /// host are **always** put to a person, under every permission level.
    pub confirms_itself: bool,
    /// The handler that answers a call.
    pub handler: Handler,
}

impl ToolSpec {
    /// The tool's name on the wire.
    pub fn name(&self) -> &'static str {
        self.tool.name()
    }

    /// The tool's **class** — out of the permission model's own table.
    pub fn class(&self) -> ToolClass {
        self.tool.class()
    }

    /// **How the tool names its target** — the session, a host, or neither.
    pub fn target(&self) -> Target {
        self.tool.target()
    }

    /// The **display host** of a session resolution: the remote alias, the
    /// local panel's empty host, or the session id when the program does not
    /// know the host (SEC-B-3: never "the local machine" for an unknown).
    pub fn display_host(session: &str, host: &SessionHost) -> String {
        match host {
            SessionHost::Remote(host) => host.clone(),
            SessionHost::Local => String::new(),
            SessionHost::Unknown => session.to_string(),
        }
    }

    /// The **input schema**, parsed.
    ///
    /// The schemas are written out as JSON text and parsed here, so that the
    /// table stays a table of constants and a malformed schema is a **panic
    /// in a test** and not a bad answer to a client.
    pub fn schema_value(&self) -> Value {
        serde_json::from_str(self.schema).unwrap_or_else(|error| {
            panic!(
                "the schema of the tool `{}` is not JSON: {error}",
                self.name()
            )
        })
    }
}

/// The **registry** — the thirteen tools, as data.
pub const REGISTRY: &[ToolSpec] = &[
    ToolSpec {
        tool: Tool::ListSessions,
        description: "The sessions the window has open, with their ids and their hosts.",
        schema: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        confirms_itself: false,
        handler: list_sessions,
    },
    ToolSpec {
        tool: Tool::ListTunnels,
        description: "The tunnels the program has open.",
        schema: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        confirms_itself: false,
        handler: list_tunnels,
    },
    ToolSpec {
        tool: Tool::ListHosts,
        description: "The hosts the program knows, with their aliases.",
        schema: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        confirms_itself: false,
        handler: list_hosts,
    },
    ToolSpec {
        tool: Tool::ReadOutput,
        description: "The last lines of a session's output.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"lines":{"type":"integer","description":"How many lines to read."}},"required":["session","lines"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: read_output,
    },
    ToolSpec {
        tool: Tool::SearchOutput,
        description: "The lines of a session's output that match a query.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"query":{"type":"string","description":"What to look for."}},"required":["session","query"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: search_output,
    },
    ToolSpec {
        tool: Tool::WaitOutput,
        description: "Waits for new output in a session: a pattern, quiet, or the timeout. The first wait after send_input or send_key also counts what arrived since that input.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"pattern":{"type":"string","description":"The text to wait for."},"quiet_ms":{"type":"integer","description":"How long the output must stay quiet, in milliseconds."},"timeout_ms":{"type":"integer","description":"The longest to wait, in milliseconds."}},"required":["session"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: wait_output,
    },
    ToolSpec {
        tool: Tool::ReadScreen,
        description: "The screen of a session as it is now, row by row, with the cursor. Use it for full-screen programs (an editor, a menu, top); use read_output for a command's output.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."}},"required":["session"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: read_screen,
    },
    ToolSpec {
        tool: Tool::ListFiles,
        description: "The files of a session, at a path.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"path":{"type":"string","description":"The directory to list."}},"required":["session"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: list_files,
    },
    ToolSpec {
        tool: Tool::OpenSession,
        description: "Opens a session on a host.",
        schema: r#"{"type":"object","properties":{"host":{"type":"string","description":"The alias of the host."}},"required":["host"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: open_session,
    },
    ToolSpec {
        tool: Tool::CloseSession,
        description: "Closes a session.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."}},"required":["session"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: close_session,
    },
    ToolSpec {
        tool: Tool::DownloadFile,
        description: "Downloads a file from a session into a local directory.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"remote_path":{"type":"string","description":"The path on the host."},"local_path":{"type":"string","description":"The local directory the file is written into."}},"required":["session","remote_path","local_path"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: download_file,
    },
    ToolSpec {
        tool: Tool::UploadFile,
        description: "Uploads a local file into a session. The person is asked first, with the exact paths.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"local_path":{"type":"string","description":"The file to send."},"remote_path":{"type":"string","description":"The directory on the host it is written into."}},"required":["session","local_path","remote_path"],"additionalProperties":false}"#,
        confirms_itself: true,
        handler: upload_file,
    },
    ToolSpec {
        tool: Tool::ExplainOutput,
        description: "Explains a piece of terminal output with a model.",
        schema: r#"{"type":"object","properties":{"text":{"type":"string","description":"The output to explain."}},"required":["text"],"additionalProperties":false}"#,
        confirms_itself: false,
        handler: explain_output,
    },
    ToolSpec {
        tool: Tool::SendInput,
        description: "Writes text into a session, as keyboard input.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"text":{"type":"string","description":"The text to type."}},"required":["session","text"],"additionalProperties":false}"#,
        confirms_itself: true,
        handler: send_input,
    },
    ToolSpec {
        tool: Tool::SendKey,
        description: "Presses one key in a session: enter, tab, escape, backspace, delete, up, down, left, right, home, end, pageup, pagedown, insert, f1 to f12, or a character with ctrl+ or alt+ (ctrl+c).",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"key":{"type":"string","description":"The key, for example ctrl+c."}},"required":["session","key"],"additionalProperties":false}"#,
        confirms_itself: true,
        handler: send_key,
    },
    ToolSpec {
        tool: Tool::RunCommand,
        description: "Runs a command on a host and answers with what it printed. The person is asked first, with the exact command.",
        schema: r#"{"type":"object","properties":{"host":{"type":"string","description":"The alias of the host."},"command":{"type":"string","description":"The command line."}},"required":["host","command"],"additionalProperties":false}"#,
        confirms_itself: true,
        handler: run_command,
    },
    ToolSpec {
        tool: Tool::RunInSession,
        description: "Runs a command in the visible terminal session and waits for its output. The person is asked first, with the exact command.",
        schema: r#"{"type":"object","properties":{"session":{"type":"string","description":"The id of the session."},"command":{"type":"string","description":"The command line to type and run."},"timeout_ms":{"type":"integer","description":"The longest to wait for it to finish, in milliseconds."}},"required":["session","command"],"additionalProperties":false}"#,
        confirms_itself: true,
        handler: run_in_session,
    },
];

/// The **entry** of a tool — `None` for a name this build does not know.
pub fn spec_of(tool: Tool) -> Option<&'static ToolSpec> {
    REGISTRY.iter().find(|spec| spec.tool == tool)
}

/// The **entry** of a tool **by name** — `None` for a name this build does not
/// know.
///
/// A name that is not a tool is **not** a tool that is allowed: the server
/// answers such a call with the JSON-RPC's "invalid params" and the name it
/// did not know.
pub fn spec_by_name(name: &str) -> Option<&'static ToolSpec> {
    REGISTRY.iter().find(|spec| spec.name() == name)
}

/// The **names** of the thirteen tools, in the registry's order.
pub fn names() -> Vec<&'static str> {
    REGISTRY.iter().map(|spec| spec.name()).collect()
}

// ---------------------------------------------------------------------------
// The handlers
// ---------------------------------------------------------------------------

fn list_sessions(call: &Call<'_>) -> Result<String, ToolError> {
    bridge_answer(call.bridge.list_sessions())
}

fn list_hosts(call: &Call<'_>) -> Result<String, ToolError> {
    bridge_answer(call.bridge.list_hosts())
}

fn list_tunnels(call: &Call<'_>) -> Result<String, ToolError> {
    bridge_answer(call.bridge.list_tunnels())
}

fn read_output(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let lines = call.int_arg("lines")?;
    bridge_answer(call.bridge.read_output(session, lines))
}

fn search_output(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let query = call.str_arg("query")?;
    bridge_answer(call.bridge.search_output(session, query))
}

fn wait_output(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let pattern = call.opt_str_arg("pattern");
    if pattern.is_some_and(|text| text.trim().is_empty()) {
        return Err(ToolError::InvalidParams {
            reason: "the argument `pattern` is empty".to_string(),
        });
    }
    let quiet_ms = call.opt_u64_arg("quiet_ms")?;
    let timeout_ms = call.opt_u64_arg("timeout_ms")?;
    bridge_answer(
        call.bridge
            .wait_output(session, pattern, quiet_ms, timeout_ms),
    )
}

fn list_files(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let path = call.opt_str_arg("path").unwrap_or(".");
    bridge_answer(call.bridge.list_files(session, path))
}

fn open_session(call: &Call<'_>) -> Result<String, ToolError> {
    let host = call.str_arg("host")?;
    bridge_answer(call.bridge.open_session(host))
}

fn close_session(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    bridge_answer(call.bridge.close_session(session))
}

/// Downloads a file from a session into a local directory.
///
/// The **window's queue** does the work: the transfer is queued on the
/// session's own Files tab, and the answer is the window's own.
fn download_file(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let remote_path = call.str_arg("remote_path")?;
    let local_path = call.str_arg("local_path")?;
    bridge_answer(call.bridge.download_file(session, remote_path, local_path))
}

/// Uploads a local file into a session — **after a person said so**.
///
/// The door is the window's own confirmation panel, and the text it shows is
/// the **exact** pair of paths: a file that leaves the machine is a thing a
/// person decides, under every permission level.
fn upload_file(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let local_path = call.str_arg("local_path")?;
    let remote_path = call.str_arg("remote_path")?;
    let host = ToolSpec::display_host(session, &call.bridge.session_host(session));
    confirm(
        call,
        "upload_file",
        &format!("{local_path} → {remote_path}"),
        &host,
    )?;
    bridge_answer(call.bridge.upload_file(session, local_path, remote_path))
}

fn explain_output(call: &Call<'_>) -> Result<String, ToolError> {
    let text = call.str_arg("text")?;
    let Some(explainer) = call.explainer else {
        return Err(ToolError::Refused {
            reason: "the model is not in use (no profile is in force)".to_string(),
        });
    };
    bridge_answer(explainer.explain(text))
}

fn read_screen(call: &Call<'_>) -> Result<String, ToolError> {
    bridge_answer(call.bridge.read_screen(call.str_arg("session")?))
}

/// Presses a key in a session — **after a person said so**, like the text of
/// `send_input`. The window knows the keys, and refuses a name that is none.
fn send_key(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let key = call.str_arg("key")?;
    let host = ToolSpec::display_host(session, &call.bridge.session_host(session));
    confirm(call, "send_key", key, &host)?;
    bridge_answer(call.bridge.send_key(session, key))
}

fn send_input(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let text = call.str_arg("text")?;
    // The window asks and types in one step here, so its refusal is the
    // person's and stays one.
    call.bridge
        .send_input_with(session, text, &call.approval)
        .map_err(|error| match error {
            BridgeError::Refused { reason } => ToolError::Refused { reason },
            other => ToolError::Failed {
                reason: other.to_string(),
            },
        })
}

/// Runs a command on a host — **after a person said so**.
///
/// The door is the window's own confirmation panel, and the text it shows is
/// the **exact** command: a command that runs on a host is a thing a person
/// decides, under every permission level.
fn run_command(call: &Call<'_>) -> Result<String, ToolError> {
    let host = call.str_arg("host")?;
    let command = call.str_arg("command")?;
    confirm(call, "run_command", command, host)?;
    bridge_answer(call.bridge.run_command(host, command))
}

/// Runs a command in a visible session — **after a person said so**.
///
/// The confirmation panel shows the exact command and the host (or the
/// session's own name when the program does not know its host), and a
/// refusal runs nothing.
fn run_in_session(call: &Call<'_>) -> Result<String, ToolError> {
    let session = call.str_arg("session")?;
    let command = call.str_arg("command")?;
    // The command is typed as **one line** plus Enter (SEC-B-2): a C0 or C1
    // control inside it would be a second line or a terminal command hidden
    // in the single line the panel showed. Refuse before any panel is shown.
    if let Some(control) = command
        .chars()
        .find(|c| (*c as u32) < 0x20 || *c == '\u{7f}' || (0x80..=0x9f).contains(&(*c as u32)))
    {
        return Err(ToolError::InvalidParams {
            reason: format!(
                "the command must be one line: it contains the control character U+{:04X}",
                control as u32
            ),
        });
    }
    let timeout_ms = call.opt_u64_arg("timeout_ms")?;
    let host = ToolSpec::display_host(session, &call.bridge.session_host(session));
    confirm(call, "run_in_session", command, &host)?;
    bridge_answer(call.bridge.run_in_session(session, command, timeout_ms))
}

/// The **door** of a tool that acts on the machine — the program's own
/// question, with the exact text.
///
/// A refusal is a refusal: the tool does not act, and the reason says why.
fn confirm(call: &Call<'_>, tool: &str, text: &str, host: &str) -> Result<(), ToolError> {
    if call.approval.pre_approved {
        return Ok(());
    }
    let approval = &call.approval;
    call.bridge
        .confirm_and_remember(tool, text, host, &approval.reason, &approval.rule)
        .map(|answer| approval.remembered.set(answer))
        .map_err(|error| ToolError::Refused {
            reason: error.to_string(),
        })
}

/// The bridge's answer, as a tool's answer.
fn bridge_answer(answer: Result<String, BridgeError>) -> Result<String, ToolError> {
    answer.map_err(|error| ToolError::Failed {
        reason: error.to_string(),
    })
}

/// The **`tools/list`** payload — the registry, as the client is given it.
pub fn list_payload() -> Value {
    let tools: Vec<Value> = REGISTRY
        .iter()
        .map(|spec| {
            json!({
                "name": spec.name(),
                "description": spec.description,
                "inputSchema": spec.schema_value(),
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// The **permission** a tool's class carries — the gate's own table.
pub fn class_of(name: &str) -> Option<ToolClass> {
    spec_by_name(name).map(|spec| spec.class())
}
