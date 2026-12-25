//! The **MCP server** — JSON-RPC 2.0 over stdio, with the permission gate in
//! front of every call.
//!
//! "The MCP server is `emt mcp --stdio`, and it reaches the window over
//! the IPC protocol. JSON-RPC 2.0 over stdio, because stdio opens no port
//! (R31).
//!
//! ## What this module is and what it is not
//!
//! It is the **library**: the handshake, the four methods, the registry and
//! the gate.
//!
//! It is also **not** the window. A tool that needs a live session is answered
//! by the **program**, over the [`Bridge`] trait; the window's implementation
//! over the IPC protocol is [`window::WindowBridge`]. With no program there is
//! nobody to ask, and the answer is a refusal with the sentence "no window is
//! running" and not a hang.
//!
//! ## The gate is in front of **every** call
//!
//! The gate is [`crate::permission::decide`] — **one** function, shared with
//! the window's panel and with the CLI, and not a second copy of the rules.
//!
//! ## The audit
//!
//! Every decision is written to the **audit log**: the time, the profile, the
//! tool, a short summary and the decision — and **never** the text the client
//! sent. The summary names the tool and the host, and the text a client typed
//! is not in it: the audit log holds the decision and not the content.
//!
//! ## The transport
//!
//! The network half is [`listen`] — the **loopback** by default, a **token**
//! for anything else, and the plan the settings describe. The stdio half
//! opens **no socket** (the risk register's R31): the socket lives in
//! [`listen`] and nowhere else, and
//! `the_socket_lives_only_in_the_listener` says so.

pub mod client;
pub mod listen;
pub mod protocol;
pub mod resources;
pub mod tools;
pub mod window;

use std::io::{self, BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use emuterra_session::settings::Settings;
use serde_json::{json, Value};

use std::collections::HashMap;
use std::sync::{Mutex, RwLock};

use crate::audit::{AuditRecord, AuditWriter};
use crate::command_rules::{self, Kind, RuleSet, Uploads, Verdict};
use crate::permission::{
    AskAnswer, AskRequest, Decision, PermissionSettings, ResolvedHost, Target,
};
use crate::redact::Redactor;
use crate::AuditDecision;

use protocol::{
    Answer, ErrorResponse, FrameRead, Request, Response, ERROR_INVALID_PARAMS,
    ERROR_INVALID_REQUEST, ERROR_METHOD_NOT_FOUND, ERROR_PARSE, ERROR_REFUSED, JSONRPC_VERSION,
    MAX_BODY_BYTES, PROTOCOL_REVISION,
};
use tools::{
    ActivityEvent, ActivityOutcome, ActivityPhase, Approval, Bridge, Call, Explainer, NoWindow,
    SessionHost, ToolError,
};

/// The host of one call's target, owned so the gate, the audit, the activity
/// event and the question can all read the same resolution (SEC-B-1).
#[derive(Debug, Clone)]
enum OwnedHost {
    Host(String),
    Local,
    Unknown,
}

impl OwnedHost {
    fn as_resolved(&self) -> ResolvedHost<'_> {
        match self {
            OwnedHost::Host(host) => ResolvedHost::Host(host),
            OwnedHost::Local => ResolvedHost::Local,
            OwnedHost::Unknown => ResolvedHost::Unknown,
        }
    }

    /// The host the audit and the activity record — `local` for a session the
    /// program knows is local; `None` when it could not be resolved.
    fn recorded(&self) -> Option<&str> {
        match self {
            OwnedHost::Host(host) => Some(host),
            OwnedHost::Local => Some("local"),
            OwnedHost::Unknown => None,
        }
    }
}

/// The **resolved target** of a tool call: the host the gate checks, the host
/// the audit and activity carry, and the host the question names.
struct CallTarget {
    host: OwnedHost,
    /// The `host` field of the question put to a person: `None` means "the
    /// local machine" only when the program **knows** the session is local;
    /// an unknown session names its own id instead (SEC-B-3).
    ask_host: Option<String>,
}

impl CallTarget {
    fn recorded_host(&self) -> Option<&str> {
        self.host.recorded()
    }
}

/// The transport this build speaks — **stdio**, and nothing else.
///
/// The schema's `ai.mcp.transport` names `listen` as the other value, and
/// this server refuses it with the sentence below.
pub const TRANSPORT_STDIO: &str = "stdio";

/// The **version** this server gives itself in the handshake.
///
/// It is the crate's own version — the program that answers is the program
/// that was built, and a server that named another version would be lying.
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The bridge of a program that **is not there**.
///
/// A `static` and not a `const`, because the server holds a **reference** to
/// the bridge and a reference to a temporary would not live long enough.
static NO_WINDOW: NoWindow = NoWindow;

// ---------------------------------------------------------------------------
// The clock
// ---------------------------------------------------------------------------

/// The **clock** — the time of a decision.
///
/// The audit log's rule is that the time is an **argument**, so the server
/// takes a clock and not the wall time: a test writes a fixed time and the
/// record says that time.
pub trait Clock {
    /// The current time, as an **RFC 3339** string.
    fn now(&self) -> String;
}

/// The **system clock**.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> String {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_secs() as i64)
            .unwrap_or_default();
        crate::audit::rfc3339(seconds)
    }
}

// ---------------------------------------------------------------------------
// The settings
// ---------------------------------------------------------------------------

/// **Whether the MCP server may run**, over the settings.
///
/// `ai.mcp.enabled` and `ai.mcp.transport` are their **first readers**. The
/// answer is a `Result` and not a boolean, because "no" has two reasons and
/// a person needs to know which one it is.
///
/// The transport may be **stdio** or **listen**.
pub fn start_decision(settings: &Settings) -> Result<(), String> {
    if !settings.bool_or_default("ai.mcp.enabled") {
        return Err("the MCP server is turned off (ai.mcp.enabled = false)".to_string());
    }
    let transport = settings.str_or_default("ai.mcp.transport");
    if transport != TRANSPORT_STDIO && transport != listen::TRANSPORT_LISTEN {
        return Err(format!(
            "the transport `{transport}` is not one this build speaks — the MCP server speaks \
             over stdio or over the network (ai.mcp.transport = {TRANSPORT_STDIO} or {})",
            listen::TRANSPORT_LISTEN
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The server
// ---------------------------------------------------------------------------

/// Where a running server gets the gate and the command rules in force: the
/// current settings, or `None` when they cannot be read at this moment.
pub type GateSource<'a> = Box<dyn Fn() -> Option<(PermissionSettings, RuleSet)> + Send + Sync + 'a>;

/// The **server** — the gate, the program and the answers.
///
/// The parts it borrows are `Sync`: the network listener answers several
/// connections at once, and every one of them asks the **same** server.
pub struct McpServer<'a> {
    /// The gate — the level, the denied tools and the allowed hosts. Replaced
    /// by the [`GateSource`] before every tool call and resource reading.
    gate: RwLock<PermissionSettings>,
    /// The person who answers a question, when there is one.
    asker: Option<&'a (dyn crate::permission::Asker + Sync)>,
    /// The program the tools are answered by.
    bridge: &'a (dyn Bridge + Sync),
    /// The model, when one is in use.
    explainer: Option<&'a (dyn Explainer + Sync)>,
    /// Where the decisions are written.
    audit: Option<&'a AuditWriter>,
    /// The clock of the decisions.
    clock: Option<&'a (dyn Clock + Sync)>,
    /// The name of the profile in force — the audit's second fact.
    profile: String,
    /// The command rules (`ai.mcp.rules.*`).
    rules: RwLock<RuleSet>,
    /// Where the **current** gate and rules come from, when they can change
    /// while the server runs.
    source: Option<GateSource<'a>>,
    /// The script files the agent uploaded in this session, by host.
    uploads: Mutex<HashMap<String, Uploads>>,
    /// Those of the scripts that connect to another host, by host.
    connecting: Mutex<HashMap<String, Uploads>>,
    /// The answers a person remembered until the agent disconnects, by host.
    session_grants: Mutex<HashMap<String, Vec<String>>>,
    /// Masks credentials in the terminal output a tool answers with.
    redactor: Redactor,
}

impl<'a> McpServer<'a> {
    /// A server over a gate and a program.
    pub fn new(gate: PermissionSettings, bridge: &'a (dyn Bridge + Sync)) -> McpServer<'a> {
        McpServer {
            gate: RwLock::new(gate),
            asker: None,
            bridge,
            explainer: None,
            audit: None,
            clock: None,
            profile: String::new(),
            rules: RwLock::new(RuleSet::defaults()),
            source: None,
            uploads: Mutex::new(HashMap::new()),
            connecting: Mutex::new(HashMap::new()),
            session_grants: Mutex::new(HashMap::new()),
            redactor: Redactor::new(true),
        }
    }

    /// The server with another **redactor** (`ai.redact`); the default masks.
    pub fn with_redactor(mut self, redactor: Redactor) -> McpServer<'a> {
        self.redactor = redactor;
        self
    }

    /// The server with the **command rules** that classify a command under the
    /// three command levels.
    pub fn with_rules(mut self, rules: RuleSet) -> McpServer<'a> {
        self.rules = RwLock::new(rules);
        self
    }

    /// The server whose gate and command rules **follow the settings**: the
    /// source is asked before every tool call and resource reading, so a level
    /// changed in the Settings page (or the settings file) is in force on the
    /// next call. A source that answers `None` (the settings cannot be read
    /// now) leaves the last good gate in place: a fault never loosens the gate.
    pub fn with_gate_source(mut self, source: GateSource<'a>) -> McpServer<'a> {
        self.source = Some(source);
        self
    }

    /// Takes the source's current gate and rules, and returns the gate in force.
    fn refresh_gate(&self) -> (PermissionSettings, RuleSet) {
        if let Some((gate, rules)) = self.source.as_ref().and_then(|source| source()) {
            if let Ok(mut held) = self.gate.write() {
                *held = gate;
            }
            if let Ok(mut held) = self.rules.write() {
                *held = rules;
            }
        }
        (
            self.gate.read().unwrap_or_else(|e| e.into_inner()).clone(),
            self.rules.read().unwrap_or_else(|e| e.into_inner()).clone(),
        )
    }

    /// The server with **a person to ask** — the window's panel.
    pub fn with_asker(mut self, asker: &'a (dyn crate::permission::Asker + Sync)) -> McpServer<'a> {
        self.asker = Some(asker);
        self
    }

    /// The server with **a model** — for the `explain_output` tool.
    pub fn with_explainer(mut self, explainer: &'a (dyn Explainer + Sync)) -> McpServer<'a> {
        self.explainer = Some(explainer);
        self
    }

    /// The server that **writes its decisions** to the audit log.
    pub fn with_audit(
        mut self,
        audit: &'a AuditWriter,
        clock: &'a (dyn Clock + Sync),
    ) -> McpServer<'a> {
        self.audit = Some(audit);
        self.clock = Some(clock);
        self
    }

    /// The server that names the **profile** in force.
    pub fn with_profile(mut self, profile: impl Into<String>) -> McpServer<'a> {
        self.profile = profile.into();
        self
    }

    /// The gate this server decides with.
    pub fn gate(&self) -> PermissionSettings {
        self.gate.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// **Answers one frame** — and `None` for a notification, which is
    /// **never** answered (the JSON-RPC rule).
    pub fn handle(&self, frame: &str) -> Option<String> {
        let request: Request = match serde_json::from_str(frame) {
            Ok(request) => request,
            Err(error) => {
                let answer = ErrorResponse::new(
                    Value::Null,
                    ERROR_PARSE,
                    format!("the frame is not JSON: {error}"),
                );
                return Some(protocol::to_frame(&answer));
            }
        };

        if request.jsonrpc != JSONRPC_VERSION {
            let answer = ErrorResponse::new(
                request.id_or_null(),
                ERROR_INVALID_REQUEST,
                format!(
                    "the message does not speak JSON-RPC {JSONRPC_VERSION} (it says `{}`)",
                    request.jsonrpc
                ),
            );
            return Some(protocol::to_frame(&answer));
        }

        let outcome = self.dispatch(&request);

        // A notification is **never** answered — not with a result and not
        // with an error.
        if request.is_notification() {
            return None;
        }

        let id = request.id_or_null();
        let answer = match outcome {
            Ok(result) => Answer::Result(Response::new(id, result)),
            Err((code, message)) => Answer::Error(ErrorResponse::new(id, code, message)),
        };
        Some(answer.to_frame())
    }

    /// **Serves** the reader until it ends, answering every frame.
    ///
    /// An over-long frame (SEC-B-7) is refused without being held: when the
    /// reader can resynchronise at the next newline the server answers a
    /// JSON-RPC parse error and keeps serving; when the stream ends before a
    /// newline it ends the session with an error (the caller reports it on
    /// stderr).
    pub fn serve<R: BufRead, W: Write>(&self, reader: &mut R, writer: &mut W) -> io::Result<()> {
        loop {
            match protocol::read_frame(reader)? {
                None => return Ok(()),
                Some(FrameRead::TooLong) => {
                    let answer = ErrorResponse::new(
                        Value::Null,
                        ERROR_PARSE,
                        format!("the frame is larger than {MAX_BODY_BYTES} bytes and was refused"),
                    );
                    protocol::write_frame(writer, &protocol::to_frame(&answer))?;
                }
                Some(FrameRead::TooLongEof) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "the MCP frame exceeded {MAX_BODY_BYTES} bytes before a newline and \
                             the stream ended"
                        ),
                    ));
                }
                Some(FrameRead::Frame(frame)) => {
                    if let Some(answer) = self.handle(&frame) {
                        protocol::write_frame(writer, &answer)?;
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // The methods
    // -----------------------------------------------------------------------

    fn dispatch(&self, request: &Request) -> Result<Value, (i64, String)> {
        match request.method.as_str() {
            "initialize" => Ok(self.initialize()),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(tools::list_payload()),
            "tools/call" => self.call_tool(&request.params_or_empty()),
            "resources/list" => Ok(resources::list_payload()),
            "resources/read" => self.read_resource(&request.params_or_empty()),
            other => Err((
                ERROR_METHOD_NOT_FOUND,
                format!("the method `{other}` is not one this server answers"),
            )),
        }
    }

    /// The **handshake** — the MCP lifecycle's `initialize` answer.
    fn initialize(&self) -> Value {
        json!({
            "protocolVersion": PROTOCOL_REVISION,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "listChanged": false, "subscribe": false },
            },
            "serverInfo": {
                "name": protocol::SERVER_NAME,
                "version": SERVER_VERSION,
            },
            "instructions": "The tools of Emuterra. A command is asked about before it runs, \
             and the answer names the tool and the exact text the person is shown.",
        })
    }

    /// The **`tools/call`** — the gate, and then the tool.
    fn call_tool(&self, params: &Value) -> Result<Value, (i64, String)> {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return Err((ERROR_INVALID_PARAMS, "the call names no tool".to_string()));
        };
        let Some(spec) = tools::spec_by_name(name) else {
            return Err((
                ERROR_INVALID_PARAMS,
                format!("there is no tool named `{name}`"),
            ));
        };
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(Default::default()));
        let (gate, rules) = self.refresh_gate();
        let target = self.resolve_target(spec, &arguments);
        let host = target.recorded_host();

        // The gate — the permission model's own function, and not a second
        // copy of the rules. The host is the **resolved** target, never a
        // client-supplied `host` argument for a session tool (SEC-B-1).
        let alias = match &target.host {
            OwnedHost::Host(h) => Some(h.as_str()),
            OwnedHost::Local => Some("local"),
            OwnedHost::Unknown => None,
        };
        // The bookmark folder of the host, for the folder entries of
        // `ai.mcp.host_permission` (the deepest folder wins).
        let folder = match &target.host {
            OwnedHost::Host(h) if !gate.host_permission.is_empty() => self.bridge.host_folder(h),
            _ => None,
        };
        let level = gate.effective_permission(alias, folder.as_deref());
        // The command rules: only under a level that classifies commands, and
        // only for a command or the upload of a script.
        let verdict = if level.classifies_commands() {
            self.classify_call(spec, &arguments, host, &rules)
        } else {
            None
        };
        let decision = gate.decide_target_verdict(
            spec.tool,
            target.host.as_resolved(),
            folder.as_deref(),
            verdict.as_ref(),
        );
        // **A new host is always asked about**, whatever the level says: a
        // host-addressed tool may act without a question only where the window
        // already has a connected session, and a command that connects onwards
        // leaves the session the person can see.
        let new_connection = if matches!(decision, Decision::Refuse { .. }) {
            None
        } else {
            self.new_connection(spec, &arguments, host)
        };
        let decision = match (&decision, &new_connection) {
            (Decision::Refuse { .. }, _) => decision,
            (_, Some(_)) => Decision::Ask,
            // Another session on an open host is not a new connection.
            (_, None) if spec.tool == crate::permission::Tool::OpenSession => Decision::Allow,
            _ => decision,
        };
        // What the person already answered for this host, and what this
        // question may be remembered as. A new connection has neither.
        let place = match &target.host {
            OwnedHost::Host(h) => h.as_str(),
            OwnedHost::Local => "local",
            OwnedHost::Unknown => "",
        };
        let rule = if decision == Decision::Ask && new_connection.is_none() && !place.is_empty() {
            rule_of(spec, &arguments, &rules)
        } else {
            None
        };
        let granted = decision == Decision::Ask
            && new_connection.is_none()
            && !place.is_empty()
            && self.is_granted(spec, &arguments, place, &gate, &rules);
        let decision = if granted { Decision::Allow } else { decision };
        let rule = rule.unwrap_or_default();
        let mut outcome = AuditDecision::Allowed;
        let approval = match (&decision, &verdict) {
            (Decision::Ask, _) if new_connection.is_some() => Approval {
                reason: new_connection.clone().unwrap_or_default(),
                ..Approval::default()
            },
            (Decision::Allow, _) if granted => Approval {
                pre_approved: true,
                ..Approval::default()
            },
            (Decision::Allow, Some(_)) => Approval {
                pre_approved: true,
                ..Approval::default()
            },
            (Decision::Ask, Some(v)) => Approval {
                reason: v.reason_line(),
                rule: rule.clone(),
                ..Approval::default()
            },
            _ => Approval {
                rule: rule.clone(),
                ..Approval::default()
            },
        };
        let note = verdict.as_ref().map(|v| {
            let action = match &decision {
                Decision::Allow => "allowed",
                Decision::Ask => "asked",
                Decision::Refuse { .. } => "refused",
            };
            format!("{action}: {}", v.describe())
        });
        match decision {
            Decision::Refuse { reason } => {
                self.record_note(spec.name(), host, AuditDecision::Refused, note.as_deref());
                self.report_activity(
                    spec,
                    &arguments,
                    host,
                    ActivityPhase::Finished,
                    Some(ActivityOutcome::Refused),
                    note.as_deref(),
                );
                return Ok(tool_error(&reason));
            }
            Decision::Allow | Decision::Ask => {}
        }
        match decision {
            Decision::Refuse { .. } => {}
            Decision::Allow => outcome = AuditDecision::Allowed,
            Decision::Ask => {
                // A tool that asks the person **itself** asks through the
                // program: the window's panel shows the exact text and the
                // host, and the generic question here has neither the text
                // nor the host (the host is the window's answer to
                // `ListTabs`, asked inside `send_input`). Asking here as
                // well would be a second panel with less on it. The handler
                // records its own refusal, so the audit still says what
                // happened; a success is «allowed after approval».
                if spec.confirms_itself && self.bridge.confirms_before_acting() {
                    outcome = AuditDecision::AllowedAfterApproval;
                } else {
                    // The question goes to a person — or to nobody, and an
                    // `Ask` with nobody to ask is a **refusal**.
                    let Some(asker) = self.asker else {
                        self.record_note(
                            spec.name(),
                            host,
                            AuditDecision::Refused,
                            note.as_deref(),
                        );
                        self.report_activity(
                            spec,
                            &arguments,
                            host,
                            ActivityPhase::Finished,
                            Some(ActivityOutcome::Refused),
                            note.as_deref(),
                        );
                        return Ok(tool_error(crate::permission::NO_ONE_TO_ASK));
                    };
                    // A request that cannot be shown whole is refused **before**
                    // the person is asked, never silently cut (SEC-B-3).
                    let summary = match ask_summary(spec.name(), &arguments) {
                        Ok(summary) => summary,
                        Err(reason) => {
                            self.record_note(
                                spec.name(),
                                host,
                                AuditDecision::Refused,
                                note.as_deref(),
                            );
                            self.report_activity(
                                spec,
                                &arguments,
                                host,
                                ActivityPhase::Finished,
                                Some(ActivityOutcome::Refused),
                                note.as_deref(),
                            );
                            return Ok(tool_error(&reason));
                        }
                    };
                    let request = AskRequest {
                        tool: spec.tool,
                        class: spec.class(),
                        host: target.ask_host.clone(),
                        summary,
                        reason: new_connection.clone().unwrap_or_default(),
                        rule: rule.clone(),
                    };
                    match asker.ask(&request) {
                        AskAnswer::Allow => outcome = AuditDecision::AllowedAfterApproval,
                        AskAnswer::AllowAndRemember { always } => {
                            outcome = AuditDecision::AllowedAfterApproval;
                            self.remember_grant(place, &rule, always);
                        }
                        AskAnswer::Refuse => {
                            self.record_note(
                                spec.name(),
                                host,
                                AuditDecision::Refused,
                                note.as_deref(),
                            );
                            self.report_activity(
                                spec,
                                &arguments,
                                host,
                                ActivityPhase::Finished,
                                Some(ActivityOutcome::Refused),
                                note.as_deref(),
                            );
                            return Ok(tool_error(&format!(
                                "the person refused the tool `{name}`"
                            )));
                        }
                    }
                }
            }
        }

        self.report_activity(spec, &arguments, host, ActivityPhase::Started, None, None);
        let call = Call {
            approval,
            args: &arguments,
            bridge: self.bridge,
            explainer: self.explainer,
        };
        let answer = (spec.handler)(&call);
        if let Some(always) = call.approval.remembered.get() {
            self.remember_grant(place, &rule, always);
        }
        match answer {
            Ok(text) => {
                self.record_note(spec.name(), host, outcome, note.as_deref());
                if spec.tool == crate::permission::Tool::UploadFile {
                    self.remember_connecting_script(&arguments, host);
                }
                if verdict.is_some() && spec.tool == crate::permission::Tool::UploadFile {
                    self.remember_upload(&arguments, host, verdict.as_ref());
                }
                self.report_activity(
                    spec,
                    &arguments,
                    host,
                    ActivityPhase::Finished,
                    Some(ActivityOutcome::Allowed),
                    note.as_deref(),
                );
                if returns_output(spec.tool) {
                    return Ok(tool_text(&redact_answer(&self.redactor, &text)));
                }
                Ok(tool_text(&text))
            }
            Err(ToolError::InvalidParams { reason }) => {
                self.record_note(spec.name(), host, AuditDecision::Refused, note.as_deref());
                self.report_activity(
                    spec,
                    &arguments,
                    host,
                    ActivityPhase::Finished,
                    Some(ActivityOutcome::Error),
                    note.as_deref(),
                );
                Err((ERROR_INVALID_PARAMS, reason))
            }
            // Allowed, and it did not work: the log keeps what was decided, so
            // a host that does not answer is not read as a person who said no.
            Err(ToolError::Failed { reason }) => {
                let note = note.map_or("failed".to_string(), |note| format!("{note}; failed"));
                self.record_note(spec.name(), host, outcome, Some(&note));
                self.report_activity(
                    spec,
                    &arguments,
                    host,
                    ActivityPhase::Finished,
                    Some(ActivityOutcome::Error),
                    Some(&note),
                );
                Ok(tool_error(&reason))
            }
            Err(ToolError::Refused { reason }) => {
                self.record_note(spec.name(), host, AuditDecision::Refused, note.as_deref());
                self.report_activity(
                    spec,
                    &arguments,
                    host,
                    ActivityPhase::Finished,
                    Some(ActivityOutcome::Refused),
                    note.as_deref(),
                );
                Ok(tool_error(&reason))
            }
        }
    }

    /// Why the call would make a **new connection**, or `None` when it stays
    /// on a host the window has open.
    fn new_connection(
        &self,
        spec: &tools::ToolSpec,
        arguments: &Value,
        host: Option<&str>,
    ) -> Option<String> {
        if spec.target() == Target::Host && !host.is_some_and(|h| self.bridge.host_is_open(h)) {
            return Some("New host: it is not open in the window".to_string());
        }
        if spec.class() != crate::permission::ToolClass::Execute {
            return None;
        }
        let text = arguments
            .get("command")
            .or_else(|| arguments.get("text"))
            .and_then(Value::as_str)?;
        let scripts = self
            .connecting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(host.unwrap_or(""))
            .cloned()
            .unwrap_or_default();
        command_rules::connects_elsewhere(text, &Kind::Shell, &scripts)
            .map(|program| format!("Connects to another host: {program}"))
    }

    /// Whether the person already answered this kind of call on this host.
    fn is_granted(
        &self,
        spec: &tools::ToolSpec,
        arguments: &Value,
        place: &str,
        gate: &PermissionSettings,
        rules: &RuleSet,
    ) -> bool {
        let mut granted = gate.grants_of(place);
        if let Some(held) = self
            .session_grants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(place)
        {
            granted.extend(held.iter().cloned());
        }
        match command_of(spec, arguments) {
            Some(command) => {
                granted.retain(|rule| !rule.starts_with(TOOL_RULE));
                command_rules::covered_by(command, &granted, rules)
            }
            None => rule_of(spec, arguments, rules).is_some_and(|rule| granted.contains(&rule)),
        }
    }

    /// Keeps a remembered answer: in memory until the agent disconnects, and
    /// in the settings when it is for always. An empty rule is nothing to keep.
    fn remember_grant(&self, place: &str, rule: &str, always: bool) {
        if place.is_empty() || rule.is_empty() {
            return;
        }
        let mut grants = self
            .session_grants
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let held = grants.entry(place.to_string()).or_default();
        if !held.iter().any(|r| r == rule) {
            held.push(rule.to_string());
        }
        drop(grants);
        if always {
            if let Err(error) = self.bridge.remember_always(place, rule) {
                eprintln!("{error}");
            }
        }
    }

    /// Remembers an uploaded script that connects to another host, so the
    /// command that runs it is asked about like the connection itself.
    fn remember_connecting_script(&self, arguments: &Value, host: Option<&str>) {
        use std::io::Read;
        let text = |name: &str| arguments.get(name).and_then(Value::as_str);
        let (Some(local), Some(dir)) = (text("local_path"), text("remote_path")) else {
            return;
        };
        let mut bytes = Vec::new();
        let limit = command_rules::MAX_CONTENT_BYTES as u64;
        if std::fs::File::open(local)
            .and_then(|file| file.take(limit).read_to_end(&mut bytes))
            .is_err()
        {
            return;
        }
        let content = String::from_utf8_lossy(&bytes);
        let Some(program) =
            command_rules::connects_elsewhere(&content, &Kind::Shell, &Uploads::default())
        else {
            return;
        };
        let name = local.rsplit(['/', '\\']).next().unwrap_or(local);
        let remote = format!("{}/{name}", dir.trim_end_matches('/'));
        self.connecting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(host.unwrap_or("").to_string())
            .or_default()
            .insert(&remote, Verdict::Denied(program));
    }

    /// The **classifier's verdict** on a call's text: the command of an
    /// `Execute` tool, or the content of a script a call uploads. `None` when
    /// the call has nothing to classify (an upload of another kind of file).
    fn classify_call(
        &self,
        spec: &tools::ToolSpec,
        arguments: &Value,
        host: Option<&str>,
        rules: &RuleSet,
    ) -> Option<Verdict> {
        let text = |name: &str| arguments.get(name).and_then(Value::as_str);
        let uploads = {
            let map = self.uploads.lock().ok()?;
            map.get(host.unwrap_or("")).cloned().unwrap_or_default()
        };
        match spec.tool {
            crate::permission::Tool::SendInput => {
                text("text").map(|t| command_rules::classify_with(t, &Kind::Shell, rules, &uploads))
            }
            crate::permission::Tool::RunCommand | crate::permission::Tool::RunInSession => {
                text("command")
                    .map(|t| command_rules::classify_with(t, &Kind::Shell, rules, &uploads))
            }
            // A key is not a command, except the one that runs what is typed.
            crate::permission::Tool::SendKey => Some(if runs_the_line(text("key")?) {
                Verdict::Unknown("Enter runs what is typed on the line".to_string())
            } else {
                Verdict::Safe
            }),
            crate::permission::Tool::UploadFile => {
                let path = text("local_path")?;
                let ext = std::path::Path::new(path)
                    .extension()?
                    .to_str()?
                    .to_ascii_lowercase();
                if !SCRIPT_EXTENSIONS.contains(&ext.as_str()) {
                    return None;
                }
                Some(self.classify_file(path, &ext, rules))
            }
            _ => None,
        }
    }

    /// The verdict of a local file's content, read with a size bound.
    fn classify_file(&self, path: &str, ext: &str, rules: &RuleSet) -> Verdict {
        use std::io::Read;
        let Ok(file) = std::fs::File::open(path) else {
            return Verdict::Unknown("the file cannot be read".to_string());
        };
        let mut bytes = Vec::new();
        let limit = command_rules::MAX_CONTENT_BYTES as u64 + 1;
        if file.take(limit).read_to_end(&mut bytes).is_err() {
            return Verdict::Unknown("the file cannot be read".to_string());
        }
        command_rules::classify_bytes(&bytes, &Kind::of_extension(ext), rules)
    }

    /// Remembers the verdict of a script the agent uploaded, so a command that
    /// runs it is classified by its content.
    fn remember_upload(&self, arguments: &Value, host: Option<&str>, verdict: Option<&Verdict>) {
        let (Some(verdict), Some(local), Some(dir)) = (
            verdict,
            arguments.get("local_path").and_then(Value::as_str),
            arguments.get("remote_path").and_then(Value::as_str),
        ) else {
            return;
        };
        let name = local.rsplit(['/', '\\']).next().unwrap_or(local);
        let remote = format!("{}/{name}", dir.trim_end_matches('/'));
        if let Ok(mut map) = self.uploads.lock() {
            map.entry(host.unwrap_or("").to_string())
                .or_default()
                .insert(&remote, verdict.clone());
        }
    }

    /// **The resolved target of a tool call** (SEC-B-1): the host a session
    /// tool acts on is the program's answer for the session id; a client's
    /// `host` argument is read only for a host-addressed tool, and a meta tool
    /// is not host-scoped.
    fn resolve_target(&self, spec: &tools::ToolSpec, arguments: &Value) -> CallTarget {
        let session = arguments.get("session").and_then(Value::as_str);
        match spec.target() {
            Target::None => CallTarget {
                host: OwnedHost::Unknown,
                ask_host: None,
            },
            Target::Host => {
                let host = arguments
                    .get("host")
                    .and_then(Value::as_str)
                    .filter(|host| !host.is_empty());
                CallTarget {
                    host: match host {
                        Some(host) => OwnedHost::Host(host.to_string()),
                        None => OwnedHost::Unknown,
                    },
                    ask_host: host.map(str::to_string),
                }
            }
            Target::Session => {
                let resolved = match session {
                    Some(session) => self.bridge.session_host(session),
                    None => SessionHost::Unknown,
                };
                let host = match resolved {
                    SessionHost::Remote(host) => OwnedHost::Host(host),
                    SessionHost::Local => OwnedHost::Local,
                    SessionHost::Unknown => OwnedHost::Unknown,
                };
                let ask_host = match &host {
                    OwnedHost::Host(host) => Some(host.clone()),
                    // A local session is the one case the panel may name as
                    // "the local machine" (the empty host).
                    OwnedHost::Local => None,
                    // Unknown: name the session id, never "the local machine".
                    OwnedHost::Unknown => Some(
                        session
                            .map(str::to_string)
                            .unwrap_or_else(|| "unknown session".to_string()),
                    ),
                };
                CallTarget { host, ask_host }
            }
        }
    }

    /// Reports one tool call's **activity** to the program: the badge, the
    /// status strip and the activity list read these events. The exact text
    /// travels only for `Execute` tools; the window redacts it. The host is
    /// the **resolved** target host (SEC-B-1), never the client's argument.
    #[allow(clippy::too_many_arguments, reason = "the event's own fields")]
    fn report_activity(
        &self,
        spec: &tools::ToolSpec,
        arguments: &Value,
        resolved_host: Option<&str>,
        phase: ActivityPhase,
        outcome: Option<ActivityOutcome>,
        note: Option<&str>,
    ) {
        let session = arguments
            .get("session")
            .and_then(Value::as_str)
            .map(str::to_string);
        let host = resolved_host.map(str::to_string);
        let text = if spec.class() == crate::permission::ToolClass::Execute {
            arguments
                .get("command")
                .and_then(Value::as_str)
                .or_else(|| arguments.get("text").and_then(Value::as_str))
                .map(str::to_string)
        } else {
            None
        };
        self.bridge.activity(&ActivityEvent {
            tool: spec.name().to_string(),
            session,
            host,
            phase,
            outcome,
            text,
            note: note.map(str::to_string),
        });
    }

    /// The **`resources/read`** — the gate, and then the resource.
    fn read_resource(&self, params: &Value) -> Result<Value, (i64, String)> {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return Err((ERROR_INVALID_PARAMS, "the reading names no URI".to_string()));
        };
        let Some(spec) = resources::spec_of(uri) else {
            return Err((
                ERROR_INVALID_PARAMS,
                format!("there is no resource named `{uri}`"),
            ));
        };
        // The resource's class guards the reading — the gate of the tool it
        // names. Without it a resource would be the unguarded door next to
        // the gate.
        let outcome;
        match self.refresh_gate().0.decide(spec.tool, None) {
            Decision::Refuse { reason } => {
                self.record(spec.uri, None, AuditDecision::Refused);
                return Err((ERROR_REFUSED, reason));
            }
            Decision::Allow => outcome = AuditDecision::Allowed,
            Decision::Ask => {
                let Some(asker) = self.asker else {
                    self.record(spec.uri, None, AuditDecision::Refused);
                    return Err((ERROR_REFUSED, crate::permission::NO_ONE_TO_ASK.to_string()));
                };
                let request = AskRequest {
                    tool: spec.tool,
                    class: spec.tool.class(),
                    host: None,
                    summary: spec.uri.to_string(),
                    reason: String::new(),
                    rule: String::new(),
                };
                match asker.ask(&request) {
                    AskAnswer::Allow | AskAnswer::AllowAndRemember { .. } => {
                        outcome = AuditDecision::AllowedAfterApproval;
                    }
                    AskAnswer::Refuse => {
                        self.record(spec.uri, None, AuditDecision::Refused);
                        return Err((
                            ERROR_REFUSED,
                            format!("the person refused the resource `{}`", spec.uri),
                        ));
                    }
                }
            }
        }

        match spec.read(self.bridge) {
            Ok(text) => {
                self.record(spec.uri, None, outcome);
                Ok(resources::read_payload(spec, &text))
            }
            Err(ToolError::InvalidParams { reason }) => Err((ERROR_INVALID_PARAMS, reason)),
            Err(error) => {
                self.record(spec.uri, None, AuditDecision::Refused);
                Err((ERROR_REFUSED, error.message()))
            }
        }
    }

    /// **Records** a decision — the decision and not the content.
    fn record(&self, tool: &str, host: Option<&str>, decision: AuditDecision) {
        self.record_note(tool, host, decision, None);
    }

    /// [`McpServer::record`] with the **command rule's verdict** in the
    /// summary (`asked: destructive (rm)`) — the rule and never the text.
    fn record_note(
        &self,
        tool: &str,
        host: Option<&str>,
        decision: AuditDecision,
        note: Option<&str>,
    ) {
        let (Some(audit), Some(clock)) = (self.audit, self.clock) else {
            return;
        };
        let mut summary = match host {
            Some(host) => format!("{tool} on {host}"),
            None => tool.to_string(),
        };
        if let Some(note) = note {
            let clean: String = note
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(100)
                .collect();
            summary = format!("{summary} - {clean}");
        }
        let record = AuditRecord::new(clock.now(), self.profile.clone(), tool, summary, decision);
        // A record that breaks the rules is refused by the writer and the
        // file is not touched — the server does not panic over a log line.
        let _ = audit.append(&record);
    }
}

/// The extensions of the files whose upload is classified by content.
const SCRIPT_EXTENSIONS: &[&str] = &["sql", "sh", "bash", "ps1", "py", "pl", "rb"];

/// **The largest request the confirmation panel can show whole** (SEC-B-3).
///
/// A request longer than this is **refused before asking**, never silently
/// cut: the person approving a change must read all of it.
///
/// At a window of 1169 × 635 with the default chrome and
/// the bundled font, the panel's wrapped summary row holds five lines, which
/// is **344** characters of unbroken text; **345** take a sixth line and the
/// panel scrolls (and says so). The limit is **300**, leaving one line of room
/// for a longer host alias or a longer localized label.
pub const MAX_ASK_SUMMARY_CHARS: usize = 300;

/// **What a tool was asked to do**, for the question the gate puts to a person.
///
/// The window's panel for an `Execute` tool shows the handler's **exact text**;
/// every other `Ask` — a read, a session change — shows this: the tool's name
/// and its arguments as JSON. A request over [`MAX_ASK_SUMMARY_CHARS`] is a
/// refusal before the person is asked, never a cut.
fn ask_summary(name: &str, arguments: &Value) -> Result<String, String> {
    let body = if arguments
        .as_object()
        .is_some_and(|object| object.is_empty())
    {
        String::new()
    } else {
        format!(" {arguments}")
    };
    let text = format!("{name}{body}");
    if text.chars().count() > MAX_ASK_SUMMARY_CHARS {
        return Err(emuterra_session::tr!("ai-confirm.too-long"));
    }
    Ok(text)
}

/// The **tool's answer** — the content, and no error.
fn tool_text(text: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false,
    })
}

/// The **tool's refusal** — the content is the reason.
fn tool_error(reason: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": reason }],
        "isError": true,
    })
}

/// **Serves** the reader until it ends, over a gate and a program.
///
/// This is the function the CLI's `emt mcp --stdio` wraps.
pub fn serve<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    gate: &PermissionSettings,
    window: &(dyn Bridge + Sync),
) -> io::Result<()> {
    McpServer::new(gate.clone(), window).serve(reader, writer)
}

/// The **server with no program** — every session tool refuses.
///
/// It is what the CLI runs when no window is there, and it is the honest
/// answer: the refusal names the reason and the client is not left waiting.
pub fn server_without_window(gate: PermissionSettings) -> McpServer<'static> {
    McpServer::new(gate, &NO_WINDOW)
}

/// Whether the tool answers with what a terminal or a command printed.
fn returns_output(tool: crate::permission::Tool) -> bool {
    use crate::permission::Tool;
    matches!(
        tool,
        Tool::ReadOutput
            | Tool::SearchOutput
            | Tool::WaitOutput
            | Tool::ReadScreen
            | Tool::RunInSession
            | Tool::RunCommand
    )
}

/// The answer with the credentials in it masked.
///
/// The window answers with JSON, so the text **inside** the values is masked
/// and the answer stays JSON; anything else is masked as it is.
fn redact_answer(redactor: &Redactor, text: &str) -> String {
    fn walk(redactor: &Redactor, value: &mut Value) {
        match value {
            Value::String(s) => *s = redactor.redact(s),
            Value::Array(items) => items.iter_mut().for_each(|v| walk(redactor, v)),
            Value::Object(map) => map.values_mut().for_each(|v| walk(redactor, v)),
            _ => {}
        }
    }
    match serde_json::from_str::<Value>(text) {
        Ok(mut value) => {
            walk(redactor, &mut value);
            value.to_string()
        }
        Err(_) => redactor.redact(text),
    }
}

/// The start of a remembered rule that is a **tool** and not a command.
const TOOL_RULE: &str = "tool:";

/// The command line of a tool that runs one. `send_input` is not one: it types
/// pieces of text, and a piece says nothing about the line it completes.
fn command_of<'v>(spec: &tools::ToolSpec, arguments: &'v Value) -> Option<&'v str> {
    use crate::permission::Tool;
    matches!(spec.tool, Tool::RunCommand | Tool::RunInSession)
        .then(|| arguments.get("command").and_then(Value::as_str))
        .flatten()
}

/// What an answer to this call may be remembered as: the command's rule, or
/// the tool itself for a tool that only reads. Everything else is asked about
/// each time.
fn rule_of(spec: &tools::ToolSpec, arguments: &Value, rules: &RuleSet) -> Option<String> {
    if let Some(command) = command_of(spec, arguments) {
        return command_rules::rule_to_remember(command, rules);
    }
    if spec.tool == crate::permission::Tool::SendKey {
        let key = arguments.get("key").and_then(Value::as_str)?;
        return (!runs_the_line(key)).then(|| format!("{TOOL_RULE}{}", spec.name()));
    }
    (spec.class() == crate::permission::ToolClass::Read && spec.target() == Target::Session)
        .then(|| format!("{TOOL_RULE}{}", spec.name()))
}

/// Whether the key may run what is typed on the line.
///
/// Enter does, and so do Ctrl+M, Ctrl+J and Ctrl+O, which a shell reads as
/// Enter. A name that is not known here is taken for one that does.
fn runs_the_line(key: &str) -> bool {
    const MOVES: &[&str] = &[
        "tab",
        "escape",
        "esc",
        "backspace",
        "delete",
        "del",
        "insert",
        "up",
        "down",
        "left",
        "right",
        "home",
        "end",
        "pageup",
        "pgup",
        "pagedown",
        "pgdn",
        "space",
    ];
    let name = key.trim().to_ascii_lowercase();
    let base = name
        .rsplit_once('+')
        .map_or(name.as_str(), |(_, base)| base);
    let function_key = base
        .strip_prefix('f')
        .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
    let letter = base.chars().count() == 1 && !matches!(base, "m" | "j" | "o" | "\r" | "\n");
    !(MOVES.contains(&base) || function_key || letter)
}
