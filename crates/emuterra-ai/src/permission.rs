//! The **permission model** — one pure function over a tool's class.
//!
//! "The permission model is one pure function over a tool's class."
//! `decide(permission, tool, host, deny, allow_hosts)` answers `Allow`, `Ask`
//! or `Refuse { reason }`, and it is **pure**: the whole matrix — three levels
//! × thirteen tools, plus the deny rule and the host rule — is a table of
//! cases and not an integration test.
//!
//! It lives in the AI crate and **not** in the window, because the MCP server,
//! the window's confirmation panel and the CLI must all answer the same
//! question: a permission rule that exists in two places is two answers to one
//! question, and the second one is the one a person does not see.
//!
//! ## The three levels
//!
//! - **`ask`** — `Meta` is allowed; every other class **asks**. `Read` asks
//!   too, and the reason is this: its answer *leaves the
//!   machine* through the MCP client.
//! - **`auto-safe`** — `Meta` and `Read` are allowed; the rest asks.
//! - **`auto`** — `Meta`, `Read`, `Change` and `Egress` are allowed; it is
//!   **off by default** and it warns at start-up.
//!
//! ## The three command levels
//!
//! `auto-nondestructive`, `auto-all` and `auto-all-destructive` allow what
//! `auto` allows and let the **command classifier**
//! ([`crate::command_rules`]) decide what happens to an `Execute` call (and to
//! the upload of a script): see [`exec_decision`]. The rule below still holds for
//! the first three levels.
//!
//! ## The order of the rules is the rule
//!
//! 1. a tool in `ai.mcp.deny` → **`Refuse`** — never a question;
//! 2. a host outside a non-empty `ai.mcp.allow_hosts` → **`Refuse`**;
//! 3. `Execute` → **`Ask`, under every level**;
//! 4. the level decides the rest.
//!
//! ## A command is never executed without a person's click
//!
//! `send_input` and `run_command` **ask under every level**, `auto` included.
//! The cost is one click per command under `auto`; the gain is that no
//! configuration — a mistyped settings file, a copied profile — can make a
//! model's text run unattended, which is the risk register's R27 closed by
//! construction rather than by default.
//!
//! The rule is therefore **rule 3**, above the level, and not a clause of it:
//! the level can widen what a tool may do, and it can never widen what may
//! *run*.
//!
//! ## An `Ask` with nobody to ask is a `Refuse`
//!
//! The MCP server's question is put to the person in the window. With no
//! window there is nobody to ask, and the honest answer is a **refusal** —
//! "refused: no window to confirm in" — and not a hang and not a silent
//! `Allow`.
//!
//! ## What the host rule does and does not do
//!
//! `ai.mcp.allow_hosts` restricts the targets a call may **act on** (SEC-B-1):
//! a host-addressed tool must name an allowed host, and a session-addressed
//! tool's host is the **program's** answer for the session, never a `host`
//! argument the client supplied. When the list is not empty the rule **fails
//! closed**: a session whose host cannot be resolved is refused, and a session
//! the program knows is **local** is allowed only when the list contains the
//! literal `local`. A `Target::None` tool acts on the program's own state and
//! is not host-scoped. The list is not a filter over what the program may
//! *tell* the client — `list_hosts` is a `Read` tool, and under the default
//! level it asks before its answer leaves the machine.

use crate::command_rules::Verdict;
use emuterra_session::defaults;
use emuterra_session::settings::Settings;

// ---------------------------------------------------------------------------
// The classes
// ---------------------------------------------------------------------------

/// The **class** of a tool — what it does, and therefore what it needs.
///
/// `Meta` (names and states, no output), `Read` (content that leaves the
/// window for the MCP client), `Change` (something is changed), `Egress`
/// (content goes to a model) and `Execute` (something runs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolClass {
    /// Names and states, no output — `list_sessions`, `list_tunnels`.
    Meta,
    /// Content that leaves the window for the MCP client — `list_hosts`,
    /// `read_output`, `search_output`, `list_files`.
    Read,
    /// Something is changed — `open_session`, `close_session`,
    /// `download_file`, `upload_file`.
    Change,
    /// Content goes to a model — `explain_output`.
    Egress,
    /// Something runs — `send_input`, `run_command`.
    Execute,
}

impl ToolClass {
    /// The five classes.
    pub const ALL: [ToolClass; 5] = [
        ToolClass::Meta,
        ToolClass::Read,
        ToolClass::Change,
        ToolClass::Egress,
        ToolClass::Execute,
    ];

    /// The class's own name.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolClass::Meta => "meta",
            ToolClass::Read => "read",
            ToolClass::Change => "change",
            ToolClass::Egress => "egress",
            ToolClass::Execute => "execute",
        }
    }

    /// Whether the class only **reads** — it changes nothing.
    ///
    /// This is the set the `auto-safe` level allows: `Meta` and `Read`.
    pub fn is_read_only(self) -> bool {
        matches!(self, ToolClass::Meta | ToolClass::Read)
    }

    /// Whether the class **changes** something — a file, a session, or the
    /// state of a program on a host.
    pub fn writes(self) -> bool {
        matches!(self, ToolClass::Change | ToolClass::Execute)
    }
}

/// The classes the **`auto-safe`** level allows.
///
/// "`auto-safe` allows `Meta` and `Read` and asks for the rest." The set is
/// a constant and not a copy of the rule, so that the rule and the set
/// cannot drift apart.
pub const AUTO_SAFE_CLASSES: &[ToolClass] = &[ToolClass::Meta, ToolClass::Read];

// ---------------------------------------------------------------------------
// The tools
// ---------------------------------------------------------------------------

/// The tools of the design.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    // Meta
    ListSessions,
    ListTunnels,
    // Read
    ListHosts,
    ReadOutput,
    SearchOutput,
    WaitOutput,
    ReadScreen,
    ListFiles,
    // Change
    OpenSession,
    CloseSession,
    DownloadFile,
    UploadFile,
    // Egress
    ExplainOutput,
    // Execute
    SendInput,
    SendKey,
    RunCommand,
    RunInSession,
}

impl Tool {
    /// The tool's name on the wire — the name the MCP registry of lists,
    /// and the name `ai.mcp.deny` holds.
    pub fn name(self) -> &'static str {
        match self {
            Tool::ListSessions => "list_sessions",
            Tool::ListTunnels => "list_tunnels",
            Tool::ListHosts => "list_hosts",
            Tool::ReadOutput => "read_output",
            Tool::SearchOutput => "search_output",
            Tool::WaitOutput => "wait_output",
            Tool::ReadScreen => "read_screen",
            Tool::ListFiles => "list_files",
            Tool::OpenSession => "open_session",
            Tool::CloseSession => "close_session",
            Tool::DownloadFile => "download_file",
            Tool::UploadFile => "upload_file",
            Tool::ExplainOutput => "explain_output",
            Tool::SendInput => "send_input",
            Tool::SendKey => "send_key",
            Tool::RunCommand => "run_command",
            Tool::RunInSession => "run_in_session",
        }
    }

    /// The tool of that name — `None` for a name this build does not know.
    pub fn from_name(name: &str) -> Option<Tool> {
        TOOL_CLASSES
            .iter()
            .map(|(tool, _)| *tool)
            .find(|tool| tool.name() == name)
    }

    /// The tool's **class** — out of the one table.
    pub fn class(self) -> ToolClass {
        class_of(self)
    }
}

/// The class of each of the tools — **one table**.
pub const TOOL_CLASSES: &[(Tool, ToolClass)] = &[
    (Tool::ListSessions, ToolClass::Meta),
    (Tool::ListTunnels, ToolClass::Meta),
    (Tool::ListHosts, ToolClass::Read),
    (Tool::ReadOutput, ToolClass::Read),
    (Tool::SearchOutput, ToolClass::Read),
    (Tool::WaitOutput, ToolClass::Read),
    (Tool::ReadScreen, ToolClass::Read),
    (Tool::ListFiles, ToolClass::Read),
    (Tool::OpenSession, ToolClass::Change),
    (Tool::CloseSession, ToolClass::Change),
    (Tool::DownloadFile, ToolClass::Change),
    (Tool::UploadFile, ToolClass::Change),
    (Tool::ExplainOutput, ToolClass::Egress),
    (Tool::SendInput, ToolClass::Execute),
    (Tool::SendKey, ToolClass::Execute),
    (Tool::RunCommand, ToolClass::Execute),
    (Tool::RunInSession, ToolClass::Execute),
];

/// **How a tool names its target** — the fact the host rule needs.
///
/// A tool that addresses a session names a session id, and the host of that
/// session is resolved by the **program** (the window's tab list) — never by
/// a `host` argument the client sent. A tool that addresses a host names the
/// host itself, and the meta tools name neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// The argument `session` names a tab or a pane; the program knows its
    /// host.
    Session,
    /// The argument `host` names the host itself (`run_command`,
    /// `open_session`).
    Host,
    /// Neither: the call acts on the program's own state.
    None,
}

/// The **target** of each of the tools — **one table**.
pub const TOOL_TARGETS: &[(Tool, Target)] = &[
    (Tool::ListSessions, Target::None),
    (Tool::ListTunnels, Target::None),
    (Tool::ListHosts, Target::None),
    (Tool::ReadOutput, Target::Session),
    (Tool::SearchOutput, Target::Session),
    (Tool::WaitOutput, Target::Session),
    (Tool::ReadScreen, Target::Session),
    (Tool::ListFiles, Target::Session),
    (Tool::OpenSession, Target::Host),
    (Tool::CloseSession, Target::Session),
    (Tool::DownloadFile, Target::Session),
    (Tool::UploadFile, Target::Session),
    (Tool::ExplainOutput, Target::None),
    (Tool::SendInput, Target::Session),
    (Tool::SendKey, Target::Session),
    (Tool::RunCommand, Target::Host),
    (Tool::RunInSession, Target::Session),
];

impl Tool {
    /// The tool's **target** — out of the one table.
    pub fn target(self) -> Target {
        TOOL_TARGETS
            .iter()
            .find(|(t, _)| *t == self)
            .map(|(_, target)| *target)
            .unwrap_or(Target::None)
    }
}

/// The **resolved host** of a call's target, as the gate sees it.
///
/// The program resolves a session id to one of these facts (SEC-B-1): a
/// remote host name, a **local** session (the program knows it has no remote
/// host), or `Unknown` when the session's host cannot be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedHost<'a> {
    /// A target whose host is known — the host argument of a host-addressed
    /// tool, or the program's answer for a session.
    Host(&'a str),
    /// A session the program knows is local (no remote host).
    Local,
    /// The target's host could not be resolved (or was not supplied).
    Unknown,
}

impl<'a> ResolvedHost<'a> {
    /// The resolved host of a plain `host` argument.
    pub fn from_argument(host: Option<&'a str>) -> ResolvedHost<'a> {
        match host {
            Some("") | None => ResolvedHost::Unknown,
            Some(host) => ResolvedHost::Host(host),
        }
    }
}

/// The class of a tool, out of [`TOOL_CLASSES`].
fn class_of(tool: Tool) -> ToolClass {
    TOOL_CLASSES
        .iter()
        .find(|(t, _)| *t == tool)
        .map(|(_, class)| *class)
        .unwrap_or(ToolClass::Read)
}

// ---------------------------------------------------------------------------
// The levels
// ---------------------------------------------------------------------------

/// The **level** — how much the assistant may do without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    /// The default: `Meta` is allowed and everything else asks.
    Ask,
    /// `Meta` and `Read` are allowed; the rest asks.
    AutoSafe,
    /// Everything but `Execute` is allowed; it is off by default and it warns
    /// at start-up.
    Auto,
    /// As `auto`, and a command the classifier calls safe runs without a
    /// question; destructive and unknown ask; denied is refused.
    AutoNonDestructive,
    /// As `auto`, and every command runs unless the classifier says denied
    /// (refused with no question). Warns at start-up.
    AutoAll,
    /// As `auto`, and every command runs, the deny list ignored. Warns at
    /// start-up, in the strongest words.
    AutoAllDestructive,
}

impl Permission {
    /// The six levels, in the schema's order.
    pub const ALL: [Permission; 6] = [
        Permission::Ask,
        Permission::AutoNonDestructive,
        Permission::AutoAll,
        Permission::AutoSafe,
        Permission::Auto,
        Permission::AutoAllDestructive,
    ];

    /// The level's own word — the schema's `ai.permission` value.
    pub fn as_str(self) -> &'static str {
        match self {
            Permission::Ask => "ask",
            Permission::AutoSafe => "auto-safe",
            Permission::Auto => "auto",
            Permission::AutoNonDestructive => "auto-nondestructive",
            Permission::AutoAll => "auto-all",
            Permission::AutoAllDestructive => "auto-all-destructive",
        }
    }

    /// Whether the classifier decides `Execute` under this level.
    pub fn classifies_commands(self) -> bool {
        matches!(
            self,
            Permission::AutoNonDestructive | Permission::AutoAll | Permission::AutoAllDestructive
        )
    }

    /// The level of that word — `None` for a word this build does not know.
    pub fn from_name(name: &str) -> Option<Permission> {
        Permission::ALL
            .into_iter()
            .find(|level| level.as_str() == name)
    }

    /// Whether the level lets the tool through **without a question**.
    ///
    /// The `Execute` class is **never** in the answer, under any level — so the answer for `Execute` is `false` even under `auto`.
    pub fn allows(self, class: ToolClass) -> bool {
        match self {
            Permission::Ask => class == ToolClass::Meta,
            Permission::AutoSafe => AUTO_SAFE_CLASSES.contains(&class),
            Permission::Auto
            | Permission::AutoNonDestructive
            | Permission::AutoAll
            | Permission::AutoAllDestructive => class != ToolClass::Execute,
        }
    }
}

// ---------------------------------------------------------------------------
// The decision
// ---------------------------------------------------------------------------

/// The gate's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The tool may act.
    Allow,
    /// The tool may act **after a person says so**.
    Ask,
    /// The tool may not act, and the reason says why.
    Refuse { reason: String },
}

impl Decision {
    /// Whether the answer is a refusal.
    pub fn is_refusal(&self) -> bool {
        matches!(self, Decision::Refuse { .. })
    }

    /// The reason of a refusal — `None` for the other two answers.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Decision::Refuse { reason } => Some(reason),
            _ => None,
        }
    }
}

/// The **reason** an `Ask` with nobody to ask is refused with.
pub const NO_ONE_TO_ASK: &str = "refused: no window to confirm in";

/// The **warning** the `auto` level writes at start-up.
///
/// `auto` "writes a warning to the status strip and the log at start-up".
/// The sentence names the level and the key, because a warning that does
/// not say what is on cannot be acted on.
pub const AUTO_WARNING: &str = "the AI permission level is `auto`: the assistant may open \
sessions, change things and send content to a model without asking (ai.permission = auto) — \
a command is still asked about";

/// The **warning** the `auto-all` level writes at start-up.
pub const AUTO_ALL_WARNING: &str = "the AI permission level is `auto-all`: the assistant may \
run any command without asking unless it matches ai.mcp.rules.deny (ai.permission = auto-all)";

/// The **warning** the `auto-all-destructive` level writes at start-up — the
/// strongest.
pub const AUTO_ALL_DESTRUCTIVE_WARNING: &str = "WARNING: the AI permission level is \
`auto-all-destructive`: the assistant may run EVERY command without asking, including \
destructive ones, and the deny list is ignored (ai.permission = auto-all-destructive)";

/// What happens to a command, by level and verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecDecision {
    /// Runs without a question.
    Allow,
    /// Asks; the reason line (`Destructive: rm`) goes above the exact text.
    Ask { reason: Option<String> },
    /// Refused with no question.
    Refuse { reason: String },
}

/// **The classifier's rule for a command**. Pure.
///
/// The three older levels ask whatever the verdict is. It never turns a
/// `Denied` into an allow except under `auto-all-destructive`.
pub fn exec_decision(permission: Permission, verdict: &Verdict) -> ExecDecision {
    let reason_line = || Some(verdict.reason_line());
    match permission {
        Permission::Ask | Permission::AutoSafe | Permission::Auto => {
            ExecDecision::Ask { reason: None }
        }
        Permission::AutoAllDestructive => ExecDecision::Allow,
        Permission::AutoAll => match verdict {
            Verdict::Denied(rule) => ExecDecision::Refuse {
                reason: format!("refused by the rule `{rule}` (ai.mcp.rules.deny)"),
            },
            _ => ExecDecision::Allow,
        },
        Permission::AutoNonDestructive => match verdict {
            Verdict::Safe => ExecDecision::Allow,
            Verdict::Denied(rule) => ExecDecision::Refuse {
                reason: format!("refused by the rule `{rule}` (ai.mcp.rules.deny)"),
            },
            Verdict::Destructive(_) | Verdict::Unknown(_) => ExecDecision::Ask {
                reason: reason_line(),
            },
        },
    }
}

/// The gate.
///
/// The function is **pure**: it reads nothing, writes nothing and asks
/// nobody. The question of *who* answers an `Ask` is
/// [`decide_with_asker`]'s.
pub fn decide(
    permission: Permission,
    tool: Tool,
    host: Option<&str>,
    deny: &[String],
    allow_hosts: &[String],
) -> Decision {
    decide_target(
        permission,
        tool,
        ResolvedHost::from_argument(host),
        deny,
        allow_hosts,
    )
}

/// The gate over a **resolved** target — the host-addressed and
/// session-addressed rules share this one function (SEC-B-1).
///
/// `target` is the program's own answer for a session tool and the `host`
/// argument for a host-addressed one; a `Target::None` tool is not host-scoped
/// and the list does not restrict it.
pub fn decide_target(
    permission: Permission,
    tool: Tool,
    target: ResolvedHost<'_>,
    deny: &[String],
    allow_hosts: &[String],
) -> Decision {
    decide_target_verdict(permission, tool, target, deny, allow_hosts, None)
}

/// [`decide_target`] with the **classifier's verdict** on the call's text.
///
/// The verdict is read for an `Execute` tool, and for `upload_file` (whose
/// verdict is that of the file's content, and only when it is a script), and
/// only under a level that classifies commands. Under every other level the
/// verdict changes nothing. `None` means "not classified" and an `Execute` tool
/// then asks.
pub fn decide_target_verdict(
    permission: Permission,
    tool: Tool,
    target: ResolvedHost<'_>,
    deny: &[String],
    allow_hosts: &[String],
    verdict: Option<&Verdict>,
) -> Decision {
    // Rule 1 — a tool that is turned off is refused, and is **never** asked
    // about: a question about a tool the person has turned off is a question
    // about something that cannot happen.
    if deny.iter().any(|name| name == tool.name()) {
        return Decision::Refuse {
            reason: format!("the tool `{}` is disabled (ai.mcp.deny)", tool.name()),
        };
    }

    // Rule 2 — a host outside the allowed list is refused, and a non-empty
    // list **fails closed**: an unresolved target is refused and a local
    // session is allowed only when the list names `local`. A target that is
    // not host-scoped (`Target::None`) is not restricted by the list.
    if tool.target() != Target::None && !allow_hosts.is_empty() {
        match target {
            ResolvedHost::Host(host) if !host.is_empty() => {
                if !allow_hosts.iter().any(|allowed| allowed == host) {
                    return Decision::Refuse {
                        reason: format!("the host `{host}` is not in ai.mcp.allow_hosts"),
                    };
                }
            }
            ResolvedHost::Local => {
                if !allow_hosts.iter().any(|allowed| allowed == "local") {
                    return Decision::Refuse {
                        reason: "the host `local` is not in ai.mcp.allow_hosts".to_string(),
                    };
                }
            }
            ResolvedHost::Host(_) | ResolvedHost::Unknown => {
                return Decision::Refuse {
                    reason: "the host of the target could not be resolved, so it is \
                             not in ai.mcp.allow_hosts"
                        .to_string(),
                };
            }
        }
    }

    // Rule 3 — `Execute` asks under the first three levels; under the
    // three command levels the classifier decides.
    let class = tool.class();
    if permission.classifies_commands() {
        if let Some(verdict) = verdict {
            if class == ToolClass::Execute || tool == Tool::UploadFile {
                return match exec_decision(permission, verdict) {
                    ExecDecision::Allow => Decision::Allow,
                    ExecDecision::Ask { .. } => Decision::Ask,
                    ExecDecision::Refuse { reason } => Decision::Refuse { reason },
                };
            }
        }
    }
    if class == ToolClass::Execute {
        return Decision::Ask;
    }

    // Rule 4 — the level.
    if permission.allows(class) {
        Decision::Allow
    } else {
        Decision::Ask
    }
}

/// The **question** put to a person when the gate says `Ask`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskRequest {
    /// The tool that wants to act.
    pub tool: Tool,
    /// The tool's class.
    pub class: ToolClass,
    /// The host the call acts on, when it names one.
    pub host: Option<String>,
    /// **What the tool was asked to do**, in one sentence — the tool's name
    /// and its arguments.
    ///
    /// A question needs something to read: the window's confirmation panel
    /// shows `send_input`'s **exact text** from the handler, and for every
    /// other `Ask` this summary is what the panel shows. It is the tool's own
    /// arguments and never a paraphrase of the terminal's output.
    pub summary: String,
    /// Why the person is asked although the level would not ask, or empty.
    pub reason: String,
    /// The rule the answer may be **remembered** as, or empty when only this
    /// one call can be answered.
    pub rule: String,
}

/// The **answer** of a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskAnswer {
    /// The person said yes.
    Allow,
    /// The person said yes, and the same rule on the same host needs no
    /// further question: until the agent disconnects, or `always`.
    AllowAndRemember {
        /// Whether the answer outlives the agent's session.
        always: bool,
    },
    /// The person said no.
    Refuse,
}

/// The **door** a question goes through.
///
/// It is a trait and not a function, because the person is not always there:
/// the window's panel is one implementation, the CLI is another, and **no**
/// implementation is a refusal.
pub trait Asker {
    /// Puts the question to a person and answers with what they said.
    fn ask(&self, request: &AskRequest) -> AskAnswer;
}

/// The gate, and then the question.
///
/// The gate's answer is taken as it is, and only an `Ask` is put to a person.
/// With **nobody to ask** the answer is a **refusal**. "An `Ask` with nobody
/// to ask is a `Refuse`" — and never an `Allow` and never a hang.
pub fn decide_with_asker(
    permission: Permission,
    tool: Tool,
    host: Option<&str>,
    deny: &[String],
    allow_hosts: &[String],
    asker: Option<&dyn Asker>,
) -> Decision {
    let decision = decide(permission, tool, host, deny, allow_hosts);
    if decision != Decision::Ask {
        return decision;
    }
    let Some(asker) = asker else {
        return Decision::Refuse {
            reason: NO_ONE_TO_ASK.to_string(),
        };
    };
    let request = AskRequest {
        tool,
        class: tool.class(),
        host: host.map(str::to_string),
        summary: tool.name().to_string(),
        reason: String::new(),
        rule: String::new(),
    };
    match asker.ask(&request) {
        AskAnswer::Allow | AskAnswer::AllowAndRemember { .. } => Decision::Allow,
        AskAnswer::Refuse => Decision::Refuse {
            reason: format!("the person refused the tool `{}`", tool.name()),
        },
    }
}

// ---------------------------------------------------------------------------
// The settings
// ---------------------------------------------------------------------------

/// The **settings** of the gate — the three keys it reads.
///
/// `ai.permission`, `ai.mcp.deny` and `ai.mcp.allow_hosts` are their
/// **first readers**. Nothing here holds a copy of a default: a key that is
/// absent falls back to the schema's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionSettings {
    /// `ai.permission` — the level.
    pub permission: Permission,
    /// `ai.mcp.deny` — the tools that are turned off entirely.
    pub deny: Vec<String>,
    /// `ai.mcp.allow_hosts` — the hosts a call may act on; empty = all.
    pub allow_hosts: Vec<String>,
    /// `ai.mcp.host_permission` — `"<host or folder>=<level>"` entries.
    pub host_permission: Vec<String>,
    /// `ai.mcp.grants` — `"<host>=<rule>"`, the answers a person remembered.
    pub grants: Vec<String>,
}

impl PermissionSettings {
    /// **Reads the three keys out of the settings.**
    ///
    /// A word the schema does not name is the **default** level (`ask`) —
    /// the safe direction: a level nobody recognises must not be the one
    /// that lets the assistant act.
    pub fn from_settings(settings: &Settings) -> PermissionSettings {
        PermissionSettings {
            permission: Permission::from_name(settings.str_or_default("ai.permission"))
                .unwrap_or(Permission::Ask),
            deny: settings
                .get_list("ai.mcp.deny")
                .unwrap_or_else(|| defaults::default_list("ai.mcp.deny")),
            allow_hosts: settings
                .get_list("ai.mcp.allow_hosts")
                .unwrap_or_else(|| defaults::default_list("ai.mcp.allow_hosts")),
            host_permission: settings
                .get_list("ai.mcp.host_permission")
                .unwrap_or_else(|| defaults::default_list("ai.mcp.host_permission")),
            grants: settings
                .get_list("ai.mcp.grants")
                .unwrap_or_else(|| defaults::default_list("ai.mcp.grants")),
        }
    }

    /// The remembered rules of one host.
    pub fn grants_of(&self, host: &str) -> Vec<String> {
        self.grants
            .iter()
            .filter_map(|entry| entry.split_once('='))
            .filter(|(at, rule)| at.trim() == host && !rule.trim().is_empty())
            .map(|(_, rule)| rule.trim().to_string())
            .collect()
    }

    /// The level in force for a call on `host` (an alias) in `folder` (the
    /// host's folder path), after `ai.mcp.host_permission`.
    pub fn effective_permission(&self, host: Option<&str>, folder: Option<&str>) -> Permission {
        host_override(&self.host_permission, host, folder).unwrap_or(self.permission)
    }

    /// The gate over a resolved target **and the verdict** of the call's text,
    /// under the level that `host_permission` picks for the target.
    pub fn decide_target_verdict(
        &self,
        tool: Tool,
        target: ResolvedHost<'_>,
        folder: Option<&str>,
        verdict: Option<&Verdict>,
    ) -> Decision {
        let host = match target {
            ResolvedHost::Host(h) => Some(h),
            ResolvedHost::Local => Some("local"),
            ResolvedHost::Unknown => None,
        };
        decide_target_verdict(
            self.effective_permission(host, folder),
            tool,
            target,
            &self.deny,
            &self.allow_hosts,
            verdict,
        )
    }

    /// The gate, over this settings.
    pub fn decide(&self, tool: Tool, host: Option<&str>) -> Decision {
        decide(self.permission, tool, host, &self.deny, &self.allow_hosts)
    }

    /// The gate over a **resolved** target (SEC-B-1).
    pub fn decide_target(&self, tool: Tool, target: ResolvedHost<'_>) -> Decision {
        decide_target(self.permission, tool, target, &self.deny, &self.allow_hosts)
    }

    /// The gate, over this settings, and then the question.
    pub fn decide_with_asker(
        &self,
        tool: Tool,
        host: Option<&str>,
        asker: Option<&dyn Asker>,
    ) -> Decision {
        decide_with_asker(
            self.permission,
            tool,
            host,
            &self.deny,
            &self.allow_hosts,
            asker,
        )
    }

    /// **The warnings the program writes at start-up.**
    ///
    /// There is exactly one warning, and it is there only under `auto` — the
    /// level that lets the assistant act without asking.
    pub fn startup_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        let levels = std::iter::once(self.permission).chain(
            self.host_permission.iter().filter_map(|entry| {
                entry
                    .rsplit_once('=')
                    .and_then(|(_, l)| Permission::from_name(l.trim()))
            }),
        );
        let (mut auto, mut all, mut destructive) = (false, false, false);
        for level in levels {
            match level {
                Permission::Auto => auto = true,
                Permission::AutoAll => all = true,
                Permission::AutoAllDestructive => destructive = true,
                _ => {}
            }
        }
        if auto {
            warnings.push(AUTO_WARNING.to_string());
        }
        if all {
            warnings.push(AUTO_ALL_WARNING.to_string());
        }
        if destructive {
            warnings.push(AUTO_ALL_DESTRUCTIVE_WARNING.to_string());
        }
        warnings
    }
}

/// The level `ai.mcp.host_permission` picks, if any entry matches.
///
/// An entry is `<host or folder>=<level>`. A **host alias** that equals the
/// call's host wins over any folder; among folders the **deepest** that is the
/// call's folder or contains it wins. An entry with an unknown level is
/// ignored (never a wider level than the one that was meant).
pub fn host_override(
    entries: &[String],
    host: Option<&str>,
    folder: Option<&str>,
) -> Option<Permission> {
    let mut by_folder: Option<(usize, Permission)> = None;
    for entry in entries {
        let Some((key, level)) = entry.rsplit_once('=') else {
            continue;
        };
        let (key, Some(level)) = (key.trim(), Permission::from_name(level.trim())) else {
            continue;
        };
        if host.is_some_and(|h| h == key) {
            return Some(level);
        }
        if let Some(folder) = folder {
            let key_n = key.trim_matches('/');
            let folder_n = folder.trim_matches('/');
            let inside = !key_n.is_empty()
                && (folder_n == key_n
                    || folder_n
                        .strip_prefix(key_n)
                        .is_some_and(|rest| rest.starts_with('/')));
            if inside {
                let depth = key_n.split('/').count();
                if by_folder.is_none_or(|(d, _)| depth > d) {
                    by_folder = Some((depth, level));
                }
            }
        }
    }
    by_folder.map(|(_, level)| level)
}
