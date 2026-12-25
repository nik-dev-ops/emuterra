//! The IPC protocol of Emuterra: a length-prefixed, versioned JSON frame.
//!
//! # What a frame is
//!
//! A frame is a **4-byte little-endian length** and a **JSON body**. The
//! length is the length of the body in bytes and nothing else.
//!
//! The request on the wire is
//!
//! ```json
//! {"v":1,"id":7,"cmd":"OpenTab","args":{"hosts":["web-1"],"layout":null,"focus":true,"title":null}}
//! ```
//!
//! and the answer is one of two shapes:
//!
//! ```json
//! {"v":1,"id":7,"ok":true,"data":null}
//! {"v":1,"id":7,"ok":false,"error":{"code":"version","message":"…"}}
//! ```
//!
//! # Three rules, and they are the reason this module exists
//!
//! 1. **The length is checked before the body is read.** A frame that declares
//!    a body larger than `cli.ipc_max_message_bytes` is refused with
//!    [`FrameError::TooLarge`] and the connection is closed — a client must not
//!    be able to make the window allocate what it says it will send. The
//!    refusal happens after four bytes and **before** the body is read, and
//!    the test proves it with a reader that panics if it is asked for more
//!    than four bytes.
//! 2. **An unknown version is answered, not dropped.** A client that speaks
//!    another version gets
//!    `{"ok":false,"error":{"code":"version",…}}` whose message **names the
//!    versions this build speaks**, so an old CLI talking to a new window says
//!    why instead of hanging.
//! 3. **A retry does not act twice.** The `id` is the request's identity and the server's dedup
//!    table replays the answer of an `id` it has already answered. The crate carries the `id` and
//!    nothing else of the dedup: the table is the server's business.
//!
//! # The commands
//!
//! The one command this build still **reserves** is `ParallelRun`, and it is answered with
//! `{"code":"not_built","message":"… phase N"}`. The names are in the protocol from the start so
//! that the version does not have to change when they arrive. **Adding a command is not a break**:
//! the version describes the framing, and a peer that does not know a name is answered with an
//! error rather than a hang.
//!
//! # The secret
//!
//! `SecretPrompt` is the one command whose answer carries a secret, so the
//! answer is its own type ([`SecretAnswer`]) with a **hand-written `Debug`**
//! that prints `«redacted»`. A derived `Debug` would print the password into
//! a test failure and into a log line, and the whole point of a type like this
//! is that the compiler cannot be talked out of it.
//!
//! # What this module is not
//!
//! It is **not** the transport: there is no socket here, no thread and no clock. It is also not the
//! server's policy: the dedup table, the peer check and the timeout are the transport's.

use std::fmt;
use std::io::{self, Read, Write};
use std::time::Duration;

use serde::de::{self, Deserializer};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version of the protocol this build speaks.
///
/// A **protocol constant**, and not a setting: A person's `settings.toml`
/// cannot move it, because a peer that speaks another version has to be
/// **answered**, not accommodated.
pub const PROTOCOL_VERSION: u32 = 1;

/// Every protocol version this build speaks.
///
/// The list has one element today and the answer names it either way.
pub const SUPPORTED_VERSIONS: &[u32] = &[PROTOCOL_VERSION];

/// The number of bytes of the length prefix.
pub const LENGTH_PREFIX_BYTES: usize = 4;

/// The numbers for the commands that are **reserved** and not built yet. The
/// number a command waits for is part of its **answer**.
pub const PHASE_TRANSFER: u32 = 6;
pub const PHASE_PARALLEL: u32 = 7;

/// How long a **long** command may take before the answer is a fault.
///
/// Most commands are answered in a tick — the window's own — and the
/// transport's ordinary deadline (`cli.ipc_timeout_ms`) is the bound for
/// them. `Exec` is the one command that **runs something**: a command on a
/// host, with the output captured, and the host may take as long as the
/// product's own `parallel.default_timeout_ms` allows. Both sides of the
/// socket use this bound for it: the client waits this long, and the
/// window's server holds the connection this long.
///
/// It is a **bound and not a setting**: the schema names no key for it, and a
/// command that waits for ever is the hang the protocol's own rules forbid.
pub const LONG_COMMAND_TIMEOUT: Duration = Duration::from_secs(300);

/// How long a command that **waits for session output** may take.
///
/// `RunInSession` and `WaitOutput` carry a timeout of up to ten minutes
/// (`ai.mcp.run_timeout_ms`, max 600000); the transport and the window's
/// server hold the connection a little longer than that, so the answer is
/// always the command's own timeout and never the socket's.
pub const LONG_WAIT_TIMEOUT: Duration = Duration::from_secs(630);

/// How long a **person** may take to type a secret into the window's panel
/// (`SecretPrompt`, SEC-B-8b).
///
/// `cli.ipc_timeout_ms` (two seconds) is the bound on a peer that is a
/// program; a person typing a password is not one. Both sides use this bound:
/// the `askpass` client waits this long for the answer, and the window keeps
/// the panel open this long. A **bound and not a setting**, like
/// [`LONG_COMMAND_TIMEOUT`]: a prompt that waits for ever is the hang the
/// protocol's own rules forbid.
pub const SECRET_PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

/// What went wrong with a frame.
///
/// The variants are the **kinds** of failure and not a single "error", because
/// the three that a caller can do something about are different things: a
/// frame that is too large is the *peer's* fault and the connection is
/// closed, a frame that is truncated is a broken stream, and a frame whose
/// body is not JSON is a peer that does not speak this protocol.
#[derive(Debug)]
pub enum FrameError {
    /// The stream ended **between** frames — nothing was read at all.
    ///
    /// This is not a failure of the protocol: it is how a peer says "I am
    /// done", and a server that reads a request and gets this has answered
    /// everything it was asked.
    Eof,
    /// The frame ended in the middle: `read` bytes of an expected `expected`.
    Truncated {
        /// How many bytes the frame needed.
        expected: u64,
        /// How many bytes there were.
        read: u64,
    },
    /// The declared length is above the bound — **refused before the body is
    /// read**.
    TooLarge {
        /// The length the frame declared.
        length: u64,
        /// The bound it was measured against.
        max: u64,
    },
    /// The declared length does not fit the 4-byte prefix.
    ///
    /// A body of more than 4 GiB cannot be expressed by the framing at all,
    /// so this is a different fault from "too large": the bound was not the
    /// reason, the **framing** was.
    LengthOverflow {
        /// The length the frame declared.
        length: u64,
    },
    /// The stream failed.
    Io(io::Error),
    /// The body is not the JSON this protocol speaks.
    Json(serde_json::Error),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Eof => write!(f, "the stream ended between frames"),
            FrameError::Truncated { expected, read } => write!(
                f,
                "the frame is truncated: {read} of {expected} bytes arrived"
            ),
            FrameError::TooLarge { length, max } => write!(
                f,
                "the frame declares {length} bytes, which is over the bound of {max}"
            ),
            FrameError::LengthOverflow { length } => write!(
                f,
                "the frame declares {length} bytes, which does not fit the \
                 {LENGTH_PREFIX_BYTES}-byte length prefix"
            ),
            FrameError::Io(e) => write!(f, "the stream failed: {e}"),
            FrameError::Json(e) => write!(
                f,
                "the frame's body is not the JSON this protocol speaks: {e}"
            ),
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FrameError::Io(e) => Some(e),
            FrameError::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for FrameError {
    fn from(e: io::Error) -> Self {
        FrameError::Io(e)
    }
}

/// Reads up to `buf.len()` bytes and answers how many arrived.
///
/// **Why not `read_exact`.** `read_exact` does not say how much it read when
/// it fails, and the difference between "the stream ended between two frames"
/// ([`FrameError::Eof`]) and "the stream ended in the middle of one"
/// ([`FrameError::Truncated`]) is a difference a person has to be able to act
/// on. `read_exact` cannot tell them apart, so the count is kept here.
///
/// `Ok(0)` is the end of the stream and stops the loop — which is what makes a
/// truncated frame an **error** and not a wait: a reader that keeps handing
/// out nothing would otherwise be read for ever.
fn read_upto<R: Read>(reader: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut read = 0;
    while read < buf.len() {
        match reader.read(&mut buf[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(read)
}

/// Writes one frame: the 4-byte little-endian length and the JSON body.
///
/// The bound is checked **before** anything is written, so a caller that
/// built too large a body finds out before the stream is half a frame.
///
/// The length is `u32` because the prefix is four bytes; a body that does not
/// fit it is [`FrameError::LengthOverflow`], which is a different fault from
/// "over the bound" — the bound was not the reason, the framing was.
pub fn write_frame<W: Write, T: Serialize>(
    writer: &mut W,
    value: &T,
    max: u64,
) -> Result<(), FrameError> {
    let body = serde_json::to_vec(value).map_err(FrameError::Json)?;
    let length = body.len() as u64;
    if length > max {
        return Err(FrameError::TooLarge { length, max });
    }
    let prefix = u32::try_from(length).map_err(|_| FrameError::LengthOverflow { length })?;
    writer.write_all(&prefix.to_le_bytes())?;
    writer.write_all(&body)?;
    writer.flush()?;
    Ok(())
}

/// Reads one frame: the 4-byte length and then **exactly that many** bytes of
/// body, parsed as `T`.
///
/// The length is checked against `max` **before the body is read**: the reader
/// is asked for four bytes and for nothing more until the declared length has
/// been measured against the bound. A peer that declares a gigabyte costs the
/// reader four bytes and an error.
pub fn read_frame<R: Read, T: for<'de> Deserialize<'de>>(
    reader: &mut R,
    max: u64,
) -> Result<T, FrameError> {
    let mut prefix = [0u8; LENGTH_PREFIX_BYTES];
    let read = read_upto(reader, &mut prefix)?;
    if read == 0 {
        return Err(FrameError::Eof);
    }
    if read < LENGTH_PREFIX_BYTES {
        return Err(FrameError::Truncated {
            expected: LENGTH_PREFIX_BYTES as u64,
            read: read as u64,
        });
    }
    let length = u32::from_le_bytes(prefix) as u64;
    if length > max {
        // **Before** the body is read: this is the whole point of the rule.
        return Err(FrameError::TooLarge { length, max });
    }
    let mut body = vec![0u8; length as usize];
    let read = read_upto(reader, &mut body)?;
    if (read as u64) < length {
        return Err(FrameError::Truncated {
            expected: length,
            read: read as u64,
        });
    }
    serde_json::from_slice(&body).map_err(FrameError::Json)
}

/// The **command** of a request.
///
/// The names are **reserved**: four of them are answered `not_built` with the
/// phase that builds them, so that the protocol version does not have to
/// change when they arrive. The wire form is `{"cmd":"<name>","args":{…}}`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", content = "args")]
pub enum Command {
    /// Open a tab (or a split) for one or more hosts.
    ///
    /// `hosts` are the **aliases** of the hosts to open, `layout` names the
    /// layout to open them in, `focus` says whether the new tab takes the
    /// focus, and `title` overrides the tab's own title.
    OpenTab {
        /// The aliases of the hosts to open.
        hosts: Vec<String>,
        /// The layout to open them in (`None` = the program's own).
        layout: Option<String>,
        /// Whether the new tab takes the focus.
        focus: bool,
        /// A title for the new tab, overriding the host's own.
        title: Option<String>,
    },
    /// Open a **new window** of the running process with a fresh local shell
    /// (`emt open --new-window`).
    NewWindow,
    /// Close the tab with this id.
    CloseTab {
        /// The id of the tab to close.
        id: u64,
    },
    /// The tabs the window has open.
    ListTabs,
    /// Write text into the window's panes.
    Broadcast {
        /// Which pane to write into (`None` = every pane).
        target: Option<String>,
        /// The text to write.
        text: String,
    },
    /// Play a macro of the window's store on a tab (`emt macro play`).
    PlayMacro {
        /// The name of the macro.
        name: String,
        /// The id of the tab (`None` = the active tab).
        tab: Option<u64>,
    },
    /// The last lines of a session's output.
    ///
    /// The read-only MCP tools need the window's **output**, and the output
    /// lives in the window's grid: a client has no session of its own.
    /// `session` names a tab or a pane by the id `ListTabs` gave, and `lines`
    /// is how many of the newest lines to read.
    ReadOutput {
        /// The id of the tab or the pane.
        session: String,
        /// How many of the newest lines to read.
        lines: i64,
    },
    /// The lines of a session's output that match a query.
    ///
    /// The match is a **literal, case-insensitive substring**, because the
    /// window's own search panel's grammar (a literal or a regular expression,
    /// a case switch) is more than a tool's argument carries; the caller that
    /// wants the full grammar asks for the lines and searches them itself.
    SearchOutput {
        /// The id of the tab or the pane.
        session: String,
        /// What to look for.
        query: String,
    },
    /// The screen of a session as it is now: its rows and the cursor.
    ReadScreen {
        /// The id of the tab or the pane.
        session: String,
    },
    /// Press one named key in a session.
    SendKey {
        /// The id of the tab or the pane.
        session: String,
        /// The key's name, for example `ctrl+c`.
        key: String,
    },
    /// Type a command into a session and wait for it to finish.
    RunInSession {
        /// The id of the tab or the pane.
        session: String,
        /// The command line to type and run.
        command: String,
        /// The longest to wait for it to finish.
        timeout_ms: Option<u64>,
    },
    /// Wait for new output in a session: a pattern, quiet, or the timeout.
    WaitOutput {
        /// The id of the tab or the pane.
        session: String,
        /// A literal, case-insensitive substring to wait for.
        pattern: Option<String>,
        /// How long output must stay quiet before the wait completes.
        quiet_ms: Option<u64>,
        /// The longest the wait may take.
        timeout_ms: Option<u64>,
    },
    /// The files of a session at a path.
    ///
    /// A **local** session's directory is read from the filesystem; a remote
    /// session's listing is the file browser's worker and this command
    /// refuses it with the reason.
    ListFiles {
        /// The id of the tab or the pane.
        session: String,
        /// The directory to list — empty means the session's current one.
        path: String,
    },
    /// An MCP tool call's **activity** event for the window: the badge, the
    /// status strip and the activity list are fed from these.
    McpActivity {
        /// The tool's name, as the registry gives it.
        tool: String,
        /// The session the call acts on, when it names one.
        session: Option<String>,
        /// The host the call acts on, when it names one.
        host: Option<String>,
        /// `start` or `finish`.
        phase: String,
        /// `allowed`, `refused` or `error` on a finish.
        outcome: Option<String>,
        /// The exact text for Execute tools, redacted by the receiver.
        text: Option<String>,
        /// The command rule's verdict and rule (`asked: destructive (rm)`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Ask the person to confirm a tool's **exact** text before it is sent.
    ///
    /// The answer is `{"allowed": <bool>}`: **only `true`** means the person
    /// pressed *Allow*. The panel shows the tool's name, the text **verbatim**
    /// and the host, and its default button is *Refuse* — a confirmation whose
    /// default is yes is a confirmation nobody read.
    Confirm {
        /// The tool that is asking — `send_input` today.
        tool: String,
        /// The text the person is shown and the tool would send, byte for
        /// byte — no normalisation and no line ending added.
        text: String,
        /// The host (or the local machine's own name) the text goes to.
        host: String,
        /// Why the person is asked, from the command rules ("Destructive:
        /// rm"); empty when there is no rule behind the question.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        reason: String,
        /// The rule the answer may be remembered as ("cargo test"); empty
        /// when the person can only answer for this once.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        rule: String,
    },
    /// Ask the person for a secret — the `SSH_ASKPASS` dialogue.
    ///
    /// The **answer** carries the secret and is a [`SecretAnswer`], whose
    /// `Debug` prints `«redacted»`.
    SecretPrompt {
        /// What the panel says.
        prompt: String,
        /// Whether the answer is typed twice.
        confirm: bool,
    },
    /// Ask the window how it is.
    Status,
    /// Ask the window to close.
    Quit,
    /// Ask whether the window is there at all.
    Ping,
    /// Run a command on a host — **built: the window answers it with the
    /// **parallel runner's** own path (one command on one host, the output
    /// captured).
    Exec {
        /// The alias of the host.
        host: String,
        /// The command line.
        cmd: String,
    },
    /// Run a command on many hosts — **not built**: .
    ParallelRun {
        /// The aliases of the hosts.
        targets: Vec<String>,
        /// The command line.
        cmd: String,
        /// How many at a time.
        parallelism: Option<u32>,
        /// How long one of them may take.
        timeout_ms: Option<u64>,
        /// Where the output goes.
        output: Option<String>,
    },
    /// `put`/`get`/`ls`/`pause`/`resume`/`cancel` — answered by the window's queue.
    Transfer {
        /// The operation.
        op: String,
        /// Its arguments.
        args: Vec<String>,
    },
    /// `tunnel ls`/`start`/`stop` — answered by the window's Tunnels panel.
    Tunnel {
        /// The operation.
        op: String,
        /// Its arguments.
        args: Vec<String>,
    },
}

impl Command {
    /// The command's own name, as it is on the wire.
    pub fn name(&self) -> &'static str {
        match self {
            Command::OpenTab { .. } => "OpenTab",
            Command::NewWindow => "NewWindow",
            Command::CloseTab { .. } => "CloseTab",
            Command::ListTabs => "ListTabs",
            Command::Broadcast { .. } => "Broadcast",
            Command::PlayMacro { .. } => "PlayMacro",
            Command::ReadOutput { .. } => "ReadOutput",
            Command::SearchOutput { .. } => "SearchOutput",
            Command::ReadScreen { .. } => "ReadScreen",
            Command::SendKey { .. } => "SendKey",
            Command::RunInSession { .. } => "RunInSession",
            Command::WaitOutput { .. } => "WaitOutput",
            Command::ListFiles { .. } => "ListFiles",
            Command::McpActivity { .. } => "McpActivity",
            Command::Confirm { .. } => "Confirm",
            Command::SecretPrompt { .. } => "SecretPrompt",
            Command::Status => "Status",
            Command::Quit => "Quit",
            Command::Ping => "Ping",
            Command::Exec { .. } => "Exec",
            Command::ParallelRun { .. } => "ParallelRun",
            Command::Transfer { .. } => "Transfer",
            Command::Tunnel { .. } => "Tunnel",
        }
    }

    /// Whether this build implements the command.
    pub fn is_built(&self) -> bool {
        self.phase().is_none()
    }

    /// Whether the command's answer takes **longer than a tick**.
    ///
    /// Two commands do: `Exec` runs a command on a host and waits for it, and
    /// `ListFiles` on a **remote** session is a round trip to the server. The
    /// transport's ordinary deadline is too short for them, so both sides of
    /// the socket use [`LONG_COMMAND_TIMEOUT`] for them — the client waits
    /// that long, and the window's server holds the connection that long.
    pub fn is_long(&self) -> bool {
        matches!(
            self,
            Command::Exec { .. }
                | Command::ListFiles { .. }
                | Command::PlayMacro { .. }
                | Command::RunInSession { .. }
                | Command::WaitOutput { .. }
        )
    }

    /// The transport's bound for a command that takes longer than a tick.
    pub fn timeout_bound(&self) -> Duration {
        match self {
            Command::RunInSession { .. } | Command::WaitOutput { .. } => LONG_WAIT_TIMEOUT,
            _ => LONG_COMMAND_TIMEOUT,
        }
    }

    /// The phase that builds this command, or `None` when it is built.
    ///
    /// `Transfer` and `Tunnel` are built (the window answers them: its
    /// queue and its Tunnels panel) and `Exec` (the window answers it with
    /// the parallel runner's own path).
    pub fn phase(&self) -> Option<u32> {
        match self {
            Command::ParallelRun { .. } => Some(PHASE_PARALLEL),
            _ => None,
        }
    }

    /// The answer for a command that this build does not have yet.
    ///
    /// `None` for a command that **is** built — the caller then answers it
    /// with whatever the command means.
    pub fn not_built_answer(&self, id: u64) -> Option<Answer> {
        let phase = self.phase()?;
        Some(Answer::not_built(id, self.name(), phase))
    }
}

/// A request: the version, the id and the command.
///
/// The `id` is the request's **identity** and it is what makes a retry safe:
/// the server's dedup table answers an `id` it has already answered with the
/// answer it gave then, so a client that did not see the first answer does
/// not act twice.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Request {
    /// The protocol version the client speaks.
    pub v: u32,
    /// The request's identity.
    pub id: u64,
    /// What the client wants.
    pub cmd: Command,
}

impl Request {
    /// Whether this build speaks the request's version.
    pub fn version_is_supported(&self) -> bool {
        SUPPORTED_VERSIONS.contains(&self.v)
    }

    /// The answer for a request whose version this build does not speak.
    ///
    /// The message **names the versions this build speaks**: an old CLI
    /// talking to a new window has to be able to say why.
    pub fn version_refusal(&self) -> Answer {
        Answer::version_refused(self.id, self.v)
    }
}

impl Serialize for Request {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("v", &self.v)?;
        map.serialize_entry("id", &self.id)?;
        // The command's own fields are **beside** the request's, not inside a
        // nested object: the wire shape is `{"v":…,"id":…,"cmd":"…","args":{…}}`.
        let command = serde_json::to_value(&self.cmd).map_err(serde::ser::Error::custom)?;
        if let serde_json::Value::Object(fields) = command {
            for (key, value) in fields {
                map.serialize_entry(&key, &value)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The body is JSON and the format is self-describing, so the request is
        // read as a `Value` and taken apart by hand. That is deliberate: the
        // alternative — a derived struct with a flattened enum — puts the
        // wire shape in the type system's hands, and the wire shape is the one
        // thing two versions of this protocol have to agree about.
        let value = Value::deserialize(deserializer)?;
        let object = value
            .as_object()
            .ok_or_else(|| de::Error::custom("a request is a JSON object"))?;
        let version = object
            .get("v")
            .ok_or_else(|| de::Error::custom("a request has no \"v\""))?
            .as_u64()
            .ok_or_else(|| de::Error::custom("\"v\" is not a number"))?;
        let version = u32::try_from(version)
            .map_err(|_| de::Error::custom("\"v\" does not fit in 32 bits"))?;
        let id = object
            .get("id")
            .ok_or_else(|| de::Error::custom("a request has no \"id\""))?
            .as_u64()
            .ok_or_else(|| de::Error::custom("\"id\" is not a number"))?;
        let name = object
            .get("cmd")
            .ok_or_else(|| de::Error::custom("a request has no \"cmd\""))?
            .as_str()
            .ok_or_else(|| de::Error::custom("\"cmd\" is not a string"))?;
        let mut command = serde_json::Map::new();
        command.insert("cmd".to_string(), Value::String(name.to_string()));
        if let Some(args) = object.get("args") {
            command.insert("args".to_string(), args.clone());
        }
        let cmd = Command::deserialize(Value::Object(command))
            .map_err(|e| de::Error::custom(format!("\"{name}\" is not a command: {e}")))?;
        Ok(Request {
            v: version,
            id,
            cmd,
        })
    }
}

/// The **code** of a failed request.
///
/// The codes are the **kinds** of failure, so that a client can act on them
/// without reading the English of a message: `version` is a protocol that
/// does not match, `too_large` is a frame over the bound, `not_built` is a
/// command this build does not have yet, `not_found` is a thing that is not
/// there, `refused` is a thing that is there and may not be done, and
/// `internal` is the one nobody can act on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ErrorCode {
    /// The request speaks another protocol version.
    Version,
    /// The frame was over the bound.
    TooLarge,
    /// The command is reserved and this build does not have it yet.
    NotBuilt {
        /// The phase that builds it.
        phase: u32,
    },
    /// The thing the command names is not there.
    NotFound,
    /// The thing the command names is there and may not be done.
    Refused,
    /// A fault nobody can act on.
    Internal,
}

impl ErrorCode {
    /// The code as it is on the wire.
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::Version => "version",
            ErrorCode::TooLarge => "too_large",
            ErrorCode::NotBuilt { .. } => "not_built",
            ErrorCode::NotFound => "not_found",
            ErrorCode::Refused => "refused",
            ErrorCode::Internal => "internal",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        match text.as_str() {
            "version" => Ok(ErrorCode::Version),
            "too_large" => Ok(ErrorCode::TooLarge),
            // The **phase** is not in the code on the wire — it is in the
            // message, and the message is what a person reads. The code that
            // comes back carries the phase as `PHASE_UNKNOWN` because the
            // wire form of the code is the string and not a pair.
            "not_built" => Ok(ErrorCode::NotBuilt {
                phase: PHASE_UNKNOWN,
            }),
            "not_found" => Ok(ErrorCode::NotFound),
            "refused" => Ok(ErrorCode::Refused),
            "internal" => Ok(ErrorCode::Internal),
            other => Err(de::Error::custom(format!(
                "\"{other}\" is not an error code this build speaks"
            ))),
        }
    }
}

/// The phase of a `not_built` answer whose **phase field was missing**.
///
/// The wire form of the code is the string `not_built` and the phase travels
/// in a field of its own (`"phase":6`), so a code that was read back without
/// that field cannot say which phase it was about. The constant is `0` — a
/// phase nobody is in — and it is a named value rather than a bare `0` so
/// that a reader is not left guessing.
pub const PHASE_UNKNOWN: u32 = 0;

/// The **payload** of a successful answer.
///
/// Two shapes, and the difference between them is the difference between a
/// value and a **secret**: a [`ResponseData::Secret`] is written with the
/// plaintext (the peer has to have it) and **printed** with `«redacted»`.
#[derive(Clone, PartialEq)]
pub enum ResponseData {
    /// An ordinary value.
    Json(Value),
    /// A secret — the answer to a `SecretPrompt`.
    Secret(SecretAnswer),
}

/// The key under which a secret travels on the wire.
///
/// It is an **unlikely** name and not `secret`, because the payload of an
/// answer is an ordinary value and a value that happens to be
/// `{"secret": "…"}` must not be read as a secret: this key is the **only**
/// shape that is read as one, and it is reserved for it.
const SECRET_KEY: &str = "__secret";

impl Serialize for ResponseData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            // An ordinary value is written as itself: the payload of an answer
            // is the data, and a wrapper around it would be a shape every
            // reader would have to unwrap.
            ResponseData::Json(value) => value.serialize(serializer),
            // A secret is written with the **plaintext**, because the peer
            // asked for it and cannot use a digest of it. It is printed with
            // `«redacted»` — the two are different things and the type keeps
            // them apart.
            ResponseData::Secret(secret) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry(SECRET_KEY, secret.expose())?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for ResponseData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let is_secret = value.as_object().is_some_and(|object| {
            object.len() == 1 && object.get(SECRET_KEY).is_some_and(|v| v.is_string())
        });
        if is_secret {
            let text = value
                .get(SECRET_KEY)
                .and_then(Value::as_str)
                .ok_or_else(|| de::Error::custom("the secret is not a string"))?;
            Ok(ResponseData::Secret(SecretAnswer::new(text)))
        } else {
            Ok(ResponseData::Json(value))
        }
    }
}

impl fmt::Debug for ResponseData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResponseData::Json(value) => f.debug_tuple("Json").field(value).finish(),
            ResponseData::Secret(_) => f.debug_tuple("Secret").field(&"«redacted»").finish(),
        }
    }
}

/// A secret on its way back to the peer that asked for it.
///
/// The `Debug` is **hand-written** and prints `«redacted»`. A derived
/// `Debug` would print the password into every test failure and every log
/// line that ever holds an answer — and a password in a log file is a
/// password in the world.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretAnswer(String);

impl SecretAnswer {
    /// Wraps a secret.
    pub fn new(secret: impl Into<String>) -> Self {
        SecretAnswer(secret.into())
    }

    /// The secret itself — the **only** way out of this type.
    ///
    /// Named `expose` and not `as_str`, because every call of it is a place
    /// where a secret becomes a value that can be printed, and the name is
    /// the warning.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SecretAnswer").field(&"«redacted»").finish()
    }
}

/// The answer to a request: a payload or a fault.
#[derive(Clone, PartialEq, Debug)]
pub enum Response {
    /// The request was carried out; here is what it produced.
    Ok(ResponseData),
    /// It was not; here is the kind of fault and the sentence about it.
    Err {
        /// The kind of fault.
        code: ErrorCode,
        /// The sentence about it.
        message: String,
    },
}

impl Response {
    /// A successful answer carrying an ordinary value.
    pub fn ok(value: Value) -> Self {
        Response::Ok(ResponseData::Json(value))
    }

    /// A successful answer carrying a secret.
    pub fn secret(secret: impl Into<String>) -> Self {
        Response::Ok(ResponseData::Secret(SecretAnswer::new(secret)))
    }

    /// A failed answer.
    pub fn err(code: ErrorCode, message: impl Into<String>) -> Self {
        Response::Err {
            code,
            message: message.into(),
        }
    }
}

/// The **envelope** of an answer: the version, the id of the request it
/// answers and the answer itself.
///
/// The wire form is `{"v":1,"id":7,"ok":true,"data":…}` or
/// `{"v":1,"id":7,"ok":false,"error":{"code":…,"message":…}}`.
#[derive(Clone, PartialEq, Debug)]
pub struct Answer {
    /// The protocol version this build speaks.
    pub v: u32,
    /// The id of the request this answers.
    pub id: u64,
    /// The answer.
    pub response: Response,
}

impl Answer {
    /// A successful answer.
    pub fn ok(id: u64, data: ResponseData) -> Answer {
        Answer {
            v: PROTOCOL_VERSION,
            id,
            response: Response::Ok(data),
        }
    }

    /// A successful answer carrying an ordinary value.
    pub fn ok_value(id: u64, value: Value) -> Answer {
        Answer::ok(id, ResponseData::Json(value))
    }

    /// A failed answer.
    pub fn err(id: u64, code: ErrorCode, message: impl Into<String>) -> Answer {
        Answer {
            v: PROTOCOL_VERSION,
            id,
            response: Response::Err {
                code,
                message: message.into(),
            },
        }
    }

    /// The answer for a request whose version this build does not speak.
    ///
    /// The message **names the versions this build speaks**, which is the
    /// whole point of answering instead of dropping: an old CLI talking to
    /// a new window has to be able to say why.
    pub fn version_refused(id: u64, asked: u32) -> Answer {
        let spoken = SUPPORTED_VERSIONS
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        Answer::err(
            id,
            ErrorCode::Version,
            format!(
                "the request speaks protocol version {asked}, and this build speaks \
                 version {spoken}"
            ),
        )
    }

    /// The answer for a command this build does not have yet.
    pub fn not_built(id: u64, command: &str, phase: u32) -> Answer {
        Answer::err(
            id,
            ErrorCode::NotBuilt { phase },
            format!("the `{command}` command is not supported"),
        )
    }
}

impl Serialize for Answer {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("v", &self.v)?;
        map.serialize_entry("id", &self.id)?;
        match &self.response {
            Response::Ok(data) => {
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("data", data)?;
            }
            Response::Err { code, message } => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("error", &ErrorBodyRef::new(code, message))?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Answer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let object = value
            .as_object()
            .ok_or_else(|| de::Error::custom("an answer is a JSON object"))?;
        let version = object
            .get("v")
            .ok_or_else(|| de::Error::custom("an answer has no \"v\""))?
            .as_u64()
            .ok_or_else(|| de::Error::custom("\"v\" is not a number"))?;
        let version = u32::try_from(version)
            .map_err(|_| de::Error::custom("\"v\" does not fit in 32 bits"))?;
        let id = object
            .get("id")
            .ok_or_else(|| de::Error::custom("an answer has no \"id\""))?
            .as_u64()
            .ok_or_else(|| de::Error::custom("\"id\" is not a number"))?;
        let ok = object
            .get("ok")
            .ok_or_else(|| de::Error::custom("an answer has no \"ok\""))?
            .as_bool()
            .ok_or_else(|| de::Error::custom("\"ok\" is not a boolean"))?;
        let response = if ok {
            let data = object.get("data").cloned().unwrap_or(Value::Null);
            Response::Ok(ResponseData::deserialize(data).map_err(de::Error::custom)?)
        } else {
            let error = object
                .get("error")
                .ok_or_else(|| de::Error::custom("a failed answer has no \"error\""))?;
            let body: ErrorBodyOwned =
                ErrorBodyOwned::deserialize(error).map_err(de::Error::custom)?;
            // The phase travels in a field of its own, so the code that comes
            // back is the **whole** code and not a "not_built" with an unknown
            // phase in it.
            let code = match (body.code, body.phase) {
                (ErrorCode::NotBuilt { .. }, Some(phase)) => ErrorCode::NotBuilt { phase },
                (code, _) => code,
            };
            Response::Err {
                code,
                message: body.message,
            }
        };
        Ok(Answer {
            v: version,
            id,
            response,
        })
    }
}

/// The `error` object of a failed answer, **as it is written**.
///
/// It borrows, because the answer holds the code and the message and the
/// object is only a view of them.
///
/// The **phase** is a field of its own and not part of the code's string: a
/// peer that has to know *when* the command arrives must not have to read it
/// out of an English sentence.
#[derive(Serialize)]
struct ErrorBodyRef<'a> {
    code: &'a ErrorCode,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    phase: Option<u32>,
}

impl<'a> ErrorBodyRef<'a> {
    fn new(code: &'a ErrorCode, message: &'a str) -> Self {
        ErrorBodyRef {
            code,
            message,
            phase: match code {
                ErrorCode::NotBuilt { phase } => Some(*phase),
                _ => None,
            },
        }
    }
}

/// The `error` object of a failed answer, **as it is read**.
///
/// It owns, because a value that was read off the wire has nothing to borrow
/// from.
#[derive(Deserialize)]
struct ErrorBodyOwned {
    code: ErrorCode,
    message: String,
    #[serde(default)]
    phase: Option<u32>,
}

impl fmt::Display for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.response {
            Response::Ok(_) => write!(f, "answer {}: ok", self.id),
            Response::Err { code, message } => write!(f, "answer {}: {code}: {message}", self.id),
        }
    }
}

/// An id that no other request of this machine carries.
///
/// The window's dedup table answers a request whose id it has already answered
/// — that is what makes a **retry** safe. But the table is **shared by every
/// client of the socket**, and a client's own counter starts at one in **every
/// process**: two `emt open` runs would both carry the id `1`, and the
/// second one would be answered with the **first** one's answer — and would
/// open no tab at all.
///
/// So the id of a request is **unique per request**: the clock's nanoseconds
/// mixed with the process's id. The clock alone could repeat itself on a
/// coarse timer, and the process id alone repeats itself in every process.
///
/// The function is here and not in the client, because **both** sides of the
/// protocol need it: the window's own hand-over and the command line's
/// questions are two programs that ask the same socket.
pub fn unique_request_id() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ (u64::from(std::process::id()) << 32)
}

/// The names of the commands this build has, and of the two it
/// reserves.
///
/// The two lists are **the same fact** as [`Command::is_built`] and
/// [`Command::phase`], written out so that a reader can see the whole table
/// at once — and so that a test can check the table against the enum.
pub const BUILT_COMMANDS: &[&str] = &[
    "OpenTab",
    "NewWindow",
    "CloseTab",
    "ListTabs",
    "Broadcast",
    "PlayMacro",
    "SecretPrompt",
    "Status",
    "Quit",
    "Ping",
    "ReadOutput",
    "SearchOutput",
    "ReadScreen",
    "SendKey",
    "RunInSession",
    "WaitOutput",
    "ListFiles",
    "McpActivity",
    "Confirm",
    "Transfer",
    "Tunnel",
    "Exec",
];

/// The name of the command this build **reserves** and does not build.
pub const RESERVED_COMMANDS: &[&str] = &["ParallelRun"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_body_carries_the_code_and_the_message() {
        let code = ErrorCode::NotFound;
        let body = ErrorBodyRef::new(&code, "no such tab");
        let json = serde_json::to_value(&body).expect("the error body is a map");
        assert_eq!(json["code"], "not_found");
        assert_eq!(json["message"], "no such tab");
    }

    #[test]
    fn a_secret_answers_debug_is_redacted() {
        let answer = SecretAnswer::new("MARKER-SECRET-123");
        let text = format!("{answer:?}");
        assert!(text.contains("«redacted»"), "{text}");
        assert!(!text.contains("MARKER-SECRET-123"), "{text}");
    }

    #[test]
    fn an_unknown_error_code_is_refused_rather_than_guessed() {
        let result: Result<ErrorCode, _> = serde_json::from_str("\"nonsense\"");
        assert!(result.is_err(), "an unknown code must not become a code");
    }
}
