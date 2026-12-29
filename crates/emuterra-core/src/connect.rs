//! Connect orchestration: the half of "open a session" that decides *how*, so that
//! no front-end decides it separately.
//!
//! ## Why this moved out of `examples/ssh.rs`
//!
//! The only real SSH connect in this repository lived in an **example binary**, 355
//! lines of which ~166 were the connect.
//!
//! It was also the only code that resolved a host by **hand** —
//! `std::env::var("HOME")`, `read_to_string`, `parse`, `resolve` — a second
//! implementation of "read the config", and one that reads `HOME`, which **does not
//! exist on Windows**. The same class of defect as `Session::spawn_local`'s
//! hard-coded `/bin/sh`, found the same day, in the same survey.
//!
//! ## What comes in and what comes out
//!
//! In: an alias and a `ResolvedHost` that somebody else resolved. The resolution is a
//! **config** fact, so it arrives already made — this crate must not depend on
//! `emuterra-session`, which owns the config and the bookmarks, and re-resolving here
//! would be that dependency by another name.
//!
//! Out: a [`emuterra_sshcore::sync_session::SyncSession`], which the window wraps in
//! `SshTransport::new` — a constructor that exists and that **nothing in the
//! repository called** before this.
//!
//! ## The runtime thread lives exactly as long as the session
//!
//! `russh` is async, a `SyncSession` is driven synchronously, so the tokio runtime
//! that services the connection has to outlive the call. The session is given the
//! sender of a **closed-on-drop** signal ([`SyncSession::signal_when_dropped`]), and
//! this thread awaits the receiver: the runtime — and with it the connection, the
//! worker threads and the descriptors — ends when the caller drops the session.
//!
//! **It used to park for ever** (`pending()`), and the comment here recorded the cost
//! as "one parked thread per session, for the life of the process". The soak measured
//! what that really was: **33 threads and 4 descriptors per connect** — tokio's
//! multi-thread runtime has one worker per core — and **363 threads and 46 descriptors
//! after eleven reconnects of one session**. A window that opened and closed tabs
//! leaked all of it. The signal is the fix, and
//! `crates/emuterra-core/tests/session_lifetime.rs` is the proof.

use std::num::NonZeroU8;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use emuterra_sshconf::{home_dir, ResolvedHost};

/// How long `connect` waits for the session to come up before giving up.
///
/// This is the one number this crate needs and sshconf's `defaults` has no home
/// for it — a connect timeout is an SSH-core concern, and
/// `emuterra-sshcore::ConnectLimits` is where it belongs. Until that constant
/// exists there, it is named here, once, rather than inlined at a call site.
pub const CONNECT_DEADLINE: Duration = Duration::from_secs(30);

/// The window size asked for when the caller does not say.
const DEFAULT_WINDOW: (u32, u32) = (80, 24);

/// Why a connect did not produce a session.
///
/// A named enum rather than a `String`, because the **window** has to do something
/// with it: put it in the status strip and leave the tab open. A string can be
/// printed; an enum can be matched on to decide whether a retry is worth offering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// An identity file the config names does not exist.
    IdentityMissing(PathBuf),
    /// The thread that services the connection could not start.
    RuntimeThread(String),
    /// The runtime could not be built.
    Runtime(String),
    /// The connect, the authentication, the PTY request or the shell request failed.
    Transport(String),
    /// The **authentication** did not succeed — the password was refused, the
    /// key was not accepted, or every method was used up.
    ///
    /// Its own variant and not a `Transport` string, because the two are two
    /// different facts for a **script**.
    Auth {
        /// What the server said, in the server's own words.
        detail: String,
    },
    /// The session did not come up inside [`CONNECT_DEADLINE`].
    Deadline,
    /// The host key was not accepted.
    ///
    /// Its own variant and not a `Transport` string, because this is the one failure
    /// a person can **act on**.
    ///
    /// `detail` is [`emuterra_sshcore::HostKeyVerifier::refusal_detail`] — the
    /// sentence the verifier built, which carries the two fingerprints of a changed
    /// key and the `file:line` of the recorded one. `sshcore`'s own enum cannot:
    /// it is four words wide because that crate must not know what a `known_hosts`
    /// file is.
    HostKey {
        reason: emuterra_sshcore::HostKeyRejection,
        detail: Option<String>,
    },
    /// A **hop** of the chain failed.
    ///
    /// Its own variant and not a `Transport` string: the failure of the
    /// **second** hop and the failure of the host itself are two different
    /// facts, and the message has to say which hop it was — a chain of three
    /// hops that fails at the second one is a different thing to fix than a
    /// chain that fails at the target.
    Hop {
        /// The hop — its alias, or the host name it was written as.
        hop: String,
        /// What went wrong there.
        detail: String,
    },
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::IdentityMissing(p) => {
                write!(f, "the identity file {} does not exist", p.display())
            }
            ConnectError::RuntimeThread(e) => {
                write!(f, "the runtime thread could not be started: {e}")
            }
            ConnectError::Runtime(e) => write!(f, "no async runtime: {e}"),
            ConnectError::Transport(e) => f.write_str(e),
            ConnectError::Auth { detail } => write!(f, "the authentication failed: {detail}"),
            ConnectError::HostKey { reason, detail } => match detail {
                Some(detail) => write!(f, "{reason}: {detail}"),
                None => write!(f, "{reason}"),
            },
            ConnectError::Hop { hop, detail } => {
                write!(f, "the hop `{hop}` failed: {detail}")
            }
            ConnectError::Deadline => write!(
                f,
                "the connection did not finish within {} s",
                CONNECT_DEADLINE.as_secs()
            ),
        }
    }
}

impl std::error::Error for ConnectError {}

/// The failure of a connect that ran on **the caller's own runtime**.
///
/// ## Why it is not [`ConnectError`]
///
/// Because [`ConnectError`] folds the authentication failures into **one**
/// variant with a sentence, and a caller that has to act on the difference
/// cannot: "the password was refused" and "there was no password to give" are
/// two different facts, and the parallel runner has to tell them apart to say
/// **which command fixes it**.
///
/// So this type keeps the engine's own [`emuterra_sshcore::SshError`], which
/// knows the difference, and adds the one failure that happens before the
/// engine is reached.
#[derive(Debug)]
pub enum ConnectFailure {
    /// The SSH connect failed — with the engine's own error.
    Ssh(emuterra_sshcore::SshError),
    /// The identity file the config names is not there.
    IdentityMissing(PathBuf),
    /// Anything else that went wrong before the engine was reached.
    Other(String),
}

impl std::fmt::Display for ConnectFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectFailure::Ssh(error) => write!(f, "{error}"),
            ConnectFailure::IdentityMissing(path) => {
                write!(f, "the identity file {} does not exist", path.display())
            }
            ConnectFailure::Other(detail) => f.write_str(detail),
        }
    }
}

impl std::error::Error for ConnectFailure {}

/// The window size asked for over SSH.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub cols: u32,
    pub rows: u32,
    pub width_px: Option<u32>,
    pub height_px: Option<u32>,
}

impl WindowSize {
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols,
            rows,
            width_px: None,
            height_px: None,
        }
    }

    pub fn with_pixels(mut self, width_px: u32, height_px: u32) -> Self {
        self.width_px = Some(width_px);
        self.height_px = Some(height_px);
        self
    }

    fn ssh_size(self) -> emuterra_sshcore::WindowSize {
        let size = emuterra_sshcore::WindowSize::new(self.cols, self.rows);
        match (self.width_px, self.height_px) {
            (Some(width), Some(height)) => size.with_pixels(width, height),
            _ => size,
        }
    }
}

impl Default for WindowSize {
    fn default() -> Self {
        Self {
            cols: DEFAULT_WINDOW.0,
            rows: DEFAULT_WINDOW.1,
            width_px: None,
            height_px: None,
        }
    }
}

/// How to authenticate. A caller with a keyring or a prompt supplies its own
/// [`emuterra_sshcore::PasswordSource`]; without one, a session cannot be opened.
///
/// It is a parameter rather than a hard-coded "no password" because an earlier version
/// of this had `struct NoPassword` that **cancelled** every request — so a host that
/// wanted a password failed with a bare "cancelled", which is the least useful
/// message available for the most common cause.
pub fn connect(
    resolved: &ResolvedHost,
    window: WindowSize,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = identity_files_for(resolved, &choices, options.missing_identity_is_fatal)?;
    spawn_connect(
        config,
        keys,
        OwnedSeams {
            passwords,
            kbdint,
            options,
        },
        host_key,
        choices,
        Mode::Shell(window),
    )
}

/// Opens a connection for **running commands** — no terminal, no shell.
///
/// The difference from [`connect`] is what the channel is asked for: a PTY and
/// a shell there, an `exec` request here. The session it returns is the same
/// type, and [`emuterra_sshcore::sync_session::SyncSession::run`] is what runs
/// a command on it.
///
/// It exists for the key rotation, whose step 2 edits a file on the server:
/// the file is read and written by **commands**, and a terminal cannot ask a
/// server for either.
pub fn connect_exec(
    resolved: &ResolvedHost,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = identity_files_for(resolved, &choices, options.missing_identity_is_fatal)?;
    spawn_connect(
        config,
        keys,
        OwnedSeams {
            passwords,
            kbdint,
            options,
        },
        host_key,
        choices,
        Mode::Exec,
    )
}

/// Opens a connection for an **interactive shell without a terminal** — the
/// OpenSSH `-T`.
///
/// The difference from [`connect`] is one request: no `pty-req` is sent, and
/// the channel is asked for a **shell** all the same. A session that has no
/// terminal is still a session — the remote's shell reads the bytes and
/// answers — and a program that answered `-T` with "there is no such thing"
/// would be answering a question OpenSSH answers every day.
///
/// The **chain** is not built here: a hop of a chain asks for its own terminal
/// (the core's [`connect_chain`] does), and a chain whose last hop has no
/// terminal would be a second answer to "what is a terminal". The caller
/// refuses that case before it gets here.
pub fn connect_without_pty(
    resolved: &ResolvedHost,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = identity_files_for(resolved, &choices, options.missing_identity_is_fatal)?;
    spawn_connect(
        config,
        keys,
        OwnedSeams {
            passwords,
            kbdint,
            options,
        },
        host_key,
        choices,
        Mode::ShellWithoutPty,
    )
}

/// Opens a connection for **a command on a channel of its own** — so the
/// caller can read the output as it comes.
///
/// [`connect_exec`] opens a connection and runs the command through
/// [`emuterra_sshcore::sync_session::SyncSession::run`], which collects the
/// whole output before it answers. That is the right shape for a **script**
/// and the wrong one for `emt ssh HOST -- CMD`: there the output is
/// printed while the command runs, and a person watching a long build wants to
/// see it.
///
/// `window` is the **terminal** the command runs on, and `None` is no
/// terminal at all — the same distinction as [`connect`] and
/// [`connect_without_pty`], and OpenSSH's `-t`.
///
/// The session it returns is the same type as everywhere else, so the caller
/// reads it, writes to it and resizes it exactly as it does for a shell.
pub fn connect_exec_channel(
    resolved: &ResolvedHost,
    command: &str,
    window: Option<WindowSize>,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = identity_files_for(resolved, &choices, options.missing_identity_is_fatal)?;
    spawn_connect(
        config,
        keys,
        OwnedSeams {
            passwords,
            kbdint,
            options,
        },
        host_key,
        choices,
        Mode::ExecChannel {
            command: command.to_string(),
            window,
        },
    )
}

/// The parts of a connect that the design adds: the passphrase seam, the two
/// agent decisions and the `AddKeysToAgent` policy.
///
/// ## Why they are **one** struct
///
/// Because they are **one decision** — "what may this connect do with the
/// agent, and who may open the encrypted key" — and a caller that passed
/// them one by one could put a decider in one place and the policy in
/// another. The default is the **closed** one: no passphrase source, no
/// forwarding, no key left in an agent.
pub struct ConnectOptions {
    /// The seam for the passphrase of an encrypted key.
    pub passphrases: Option<Box<dyn emuterra_sshcore::PassphraseSource>>,
    /// Who decides whether the agent is forwarded to the remote host.
    pub agent_forward: Option<Arc<dyn emuterra_sshcore::AgentForwardDecider>>,
    /// Who decides whether the key that was used is left in the agent.
    pub agent_add: Option<Arc<dyn emuterra_sshcore::AgentAddDecider>>,
    /// What happens to the key that was used (`AddKeysToAgent`).
    pub add_keys: emuterra_sshcore::AddKeysPolicy,

    /// Whether the **legacy (weak) algorithms** are offered.
    ///
    /// It is a **bool** and not a profile, because the profile is the engine's
    /// word and this is a **decision**: the decision is made by
    /// [`legacy_profile`] — the schema's `ssh.legacy_algorithms`, the schema's
    /// `ssh.allow_legacy_algorithms_per_host` and the host's own bookmark — and
    /// this crate must not depend on the schema.
    ///
    /// `false` is the **default**: a connect that nobody asked to be weak is
    /// not weak.
    pub legacy_algorithms: bool,
    /// Whether an identity file the resolution names and the disk does not have
    /// is fatal.
    ///
    /// ## Why this is a decision of the **caller**
    ///
    /// OpenSSH's own rule is two rules: an `IdentityFile` that came out of the
    /// **config** and does not exist is a warning, and the connect goes on to
    /// the next method; an identity that was asked for **explicitly** (`-i`, a
    /// field of a dialog) is fatal. The resolution cannot tell the two apart —
    /// both are `identity_files` — so the front end says which rule it asked
    /// for.
    ///
    /// The default is **`true`** (`Default` is written by hand for exactly this
    /// reason): a caller that says nothing gets yesterday's strict rule, which
    /// is what the CLI's `-i` needs. The window sets it to `false` through its
    /// [`TargetProvider`](crate::target::TargetProvider), because a bookmark's
    /// key path is a config fact and the password in the vault is the method
    /// that has to be reached.
    pub missing_identity_is_fatal: bool,
    /// The total number of authentication attempts (`ssh.max_auth_attempts`).
    ///
    /// Read by the **caller** out of the settings with
    /// [`max_auth_attempts_from_settings`] (this crate's connect does not read
    /// the schema); the default is the schema's own default.
    pub max_auth_attempts: u8,
    /// The TCP connect bound (`ssh.connect_timeout_ms`), read by the caller with
    /// [`connect_timeout_from_settings`]; the CLI's global `--timeout` overrides
    /// it. The default is the schema's own.
    pub connect_timeout: Duration,
}

/// `ssh.connect_timeout_ms`, read out of the settings (at least 1 ms). The
/// window and the CLI call this one function; the CLI's `--timeout` replaces it.
pub fn connect_timeout_from_settings(settings: &emuterra_session::Settings) -> Duration {
    Duration::from_millis(settings.int_or_default("ssh.connect_timeout_ms").max(1) as u64)
}

/// The connect bound of one run: the command line's `--timeout` in
/// milliseconds when it was given, else the setting.
pub fn connect_timeout(settings: &emuterra_session::Settings, flag_ms: Option<u64>) -> Duration {
    flag_ms.map_or_else(|| connect_timeout_from_settings(settings), flag_timeout)
}

/// A `--timeout` value as a bound (at least 1 ms).
pub fn flag_timeout(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds.max(1))
}

/// The **smallest** channel window the schema allows (64 KiB).
const MIN_CHANNEL_WINDOW: i64 = 65_536;
/// The **largest** channel window the schema allows (64 MiB).
const MAX_CHANNEL_WINDOW: i64 = 67_108_864;

/// `ssh.channel_window_size`, read out of the settings and clamped to the
/// schema's range.
///
/// The window is the number of bytes the channel lets the other side send
/// before it waits for an acknowledgement (RFC 4254 §5.2): a **small** window
/// slows a transfer down, a **large** one holds the memory of both ends. The
/// window and the CLI call this one function, so the two ends agree.
pub fn channel_window_from_settings(settings: &emuterra_session::Settings) -> u32 {
    settings
        .int_or_default("ssh.channel_window_size")
        .clamp(MIN_CHANNEL_WINDOW, MAX_CHANNEL_WINDOW) as u32
}

/// The schema's own default for `ssh.channel_window_size`.
pub fn default_channel_window() -> u32 {
    emuterra_session::defaults::default_i64("ssh.channel_window_size")
        .clamp(MIN_CHANNEL_WINDOW, MAX_CHANNEL_WINDOW) as u32
}

/// The **smallest** number of connection attempts the schema allows.
const MIN_CONNECTION_ATTEMPTS: i64 = 1;
/// The **largest** number of connection attempts the schema allows.
const MAX_CONNECTION_ATTEMPTS: i64 = 20;

/// `ssh.connection_attempts`, read out of the settings and clamped to the
/// schema's range (1 to 20).
///
/// One is the default and it means **no retry**: a connect that fails is
/// reported as failed. A number above one is a dial that is tried again when
/// the **network** refused it — the host that is not there yet, the port that
/// is not open yet — and not when the **password** was refused.
pub fn connection_attempts_from_settings(settings: &emuterra_session::Settings) -> u32 {
    settings
        .int_or_default("ssh.connection_attempts")
        .clamp(MIN_CONNECTION_ATTEMPTS, MAX_CONNECTION_ATTEMPTS) as u32
}

/// The schema's own default for `ssh.connection_attempts`.
pub fn default_connection_attempts() -> u32 {
    emuterra_session::defaults::default_i64("ssh.connection_attempts")
        .clamp(MIN_CONNECTION_ATTEMPTS, MAX_CONNECTION_ATTEMPTS) as u32
}

/// The two connect facts every door uses: the **window** the channel asks for
/// and the **number of times** the dial is tried.
///
/// ## Why they are one value
///
/// Because they travel together: they are read from the settings once, at the
/// start of the program, and every connect that follows uses them. Two
/// separate globals would be two places to forget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectTuning {
    /// The window the channel asks for (`ssh.channel_window_size`).
    pub channel_window: u32,
    /// How many times the dial is tried (`ssh.connection_attempts`).
    pub connection_attempts: u32,
    /// Whether SSH compression is enabled by application settings.
    pub compression: bool,
    /// What the program says about the **X11 display** (`ssh.x11_forwarding`),
    /// when there is something to say.
    ///
    /// `None` is the ordinary case: the setting is off, or the display is
    /// carried. The sentence is not a fault — it is a **note**, and it is
    /// here so that a setting which cannot be honoured is said and not
    /// silent.
    pub x11_note: Option<String>,
    /// The TCP connect bound (`ssh.connect_timeout_ms` or `--timeout`).
    pub connect_timeout: Duration,
    /// The authentication attempts (`ssh.max_auth_attempts`).
    pub max_auth_attempts: u8,
}

impl ConnectTuning {
    /// The tuning the settings describe.
    pub fn from_settings(settings: &emuterra_session::Settings) -> ConnectTuning {
        ConnectTuning {
            channel_window: channel_window_from_settings(settings),
            connection_attempts: connection_attempts_from_settings(settings),
            compression: settings.bool_or_default("ssh.compression"),
            x11_note: crate::x11::x11_note(settings),
            connect_timeout: connect_timeout_from_settings(settings),
            max_auth_attempts: max_auth_attempts_from_settings(settings),
        }
    }

    /// The schema's own defaults.
    pub fn defaults() -> ConnectTuning {
        ConnectTuning {
            channel_window: default_channel_window(),
            connection_attempts: default_connection_attempts(),
            compression: emuterra_session::defaults::default_bool("ssh.compression"),
            x11_note: None,
            connect_timeout: default_connect_timeout(),
            max_auth_attempts: default_max_auth_attempts(),
        }
    }
}

/// The tuning the **next** connects use.
///
/// A process-wide value, for the same reason the keepalive is one (see
/// [`current_keepalive`]): the connect paths are many — the session, the SFTP
/// channel, the tunnels' driver, the CLI — and the two settings are the same
/// for all of them. `None` means "nobody set it", and the schema's own
/// defaults apply — so a connect never runs with the wrong window because a
/// front end forgot to call [`set_connect_tuning_from_settings`].
static TUNING: std::sync::Mutex<Option<ConnectTuning>> = std::sync::Mutex::new(None);

/// Makes the connects that follow use the tuning these settings ask for.
pub fn set_connect_tuning_from_settings(settings: &emuterra_session::Settings) {
    if let Ok(mut slot) = TUNING.lock() {
        *slot = Some(ConnectTuning::from_settings(settings));
    }
}

/// Replaces the connect timeout of the **next** connects, for a front end whose
/// run has a bound of its own.
pub fn set_connect_timeout(timeout: Duration) {
    let mut tuning = current_connect_tuning();
    tuning.connect_timeout = timeout;
    if let Ok(mut slot) = TUNING.lock() {
        *slot = Some(tuning);
    }
}

/// The tuning a connect is configured with now.
pub fn current_connect_tuning() -> ConnectTuning {
    let set = TUNING.lock().ok().and_then(|slot| slot.clone());
    set.unwrap_or_else(ConnectTuning::defaults)
}

/// The keepalive the **next** connects use: `ssh.keepalive_interval_secs` and
/// `ssh.keepalive_retries` as the window read them.
///
/// A process-wide value, because the connect paths are many (the session, the
/// SFTP channel, the tunnels' driver, the CLI) and the two settings are the
/// same for all of them; `None` means "nobody set it", and the schema's own
/// defaults apply — so a connect never runs without a keepalive just because a
/// front-end forgot to call [`set_keepalive_from_settings`].
static KEEPALIVE: std::sync::Mutex<Option<(Option<Duration>, usize)>> = std::sync::Mutex::new(None);

/// The keepalive as the two settings describe it: an interval (`0` = off) and
/// the number of unanswered probes before the connection is closed (at least 1).
pub fn keepalive_from_settings(settings: &emuterra_session::Settings) -> (Option<Duration>, usize) {
    let secs = settings
        .int_or_default("ssh.keepalive_interval_secs")
        .max(0) as u64;
    let retries = settings.int_or_default("ssh.keepalive_retries").max(1) as usize;
    ((secs > 0).then(|| Duration::from_secs(secs)), retries)
}

/// Makes the connects that follow use the keepalive these settings ask for.
pub fn set_keepalive_from_settings(settings: &emuterra_session::Settings) {
    let value = keepalive_from_settings(settings);
    if let Ok(mut slot) = KEEPALIVE.lock() {
        *slot = Some(value);
    }
}

/// The keepalive a connect is configured with now.
pub fn current_keepalive() -> (Option<Duration>, usize) {
    let set = KEEPALIVE.lock().ok().and_then(|slot| *slot);
    set.unwrap_or_else(|| keepalive_from_settings(&emuterra_session::Settings::default()))
}

/// The schema's own default for `ssh.connect_timeout_ms`.
pub fn default_connect_timeout() -> Duration {
    Duration::from_millis(
        emuterra_session::defaults::default_i64("ssh.connect_timeout_ms").max(1) as u64,
    )
}

/// `ssh.max_auth_attempts`, read out of the settings and clamped to the
/// schema's range (1 to 10). One function, called by the window and the CLI.
pub fn max_auth_attempts_from_settings(settings: &emuterra_session::Settings) -> u8 {
    settings
        .int_or_default("ssh.max_auth_attempts")
        .clamp(1, 10) as u8
}

/// The schema's own default for `ssh.max_auth_attempts`.
pub fn default_max_auth_attempts() -> u8 {
    emuterra_session::defaults::default_i64("ssh.max_auth_attempts").clamp(1, 10) as u8
}

/// The connection settings are the ones the front end handed over with
/// [`set_connect_tuning_from_settings`], so every door starts from them.
impl Default for ConnectOptions {
    fn default() -> Self {
        let tuning = current_connect_tuning();
        Self {
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: emuterra_sshcore::AddKeysPolicy::default(),
            legacy_algorithms: false,
            // Strict unless a caller says otherwise: `-i PATH` is fatal and so
            // is every door that was written before this flag existed.
            missing_identity_is_fatal: true,
            max_auth_attempts: tuning.max_auth_attempts,
            connect_timeout: tuning.connect_timeout,
        }
    }
}

impl std::fmt::Debug for ConnectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectOptions")
            .field("passphrases", &self.passphrases.is_some())
            .field("agent_forward", &self.agent_forward.is_some())
            .field("agent_add", &self.agent_add.is_some())
            .field("add_keys", &self.add_keys)
            .field("missing_identity_is_fatal", &self.missing_identity_is_fatal)
            .finish()
    }
}

/// What the channel is opened for.
#[derive(Clone)]
enum Mode {
    /// A terminal: a PTY and a shell.
    Shell(WindowSize),
    /// A shell with **no terminal** — OpenSSH's `-T`.
    ShellWithoutPty,
    /// A command on a channel of its own, so the caller can read it as it
    /// comes. The window is the terminal it runs on, and `None` is none.
    ExecChannel {
        command: String,
        window: Option<WindowSize>,
    },
    /// Commands: an `exec` request and nothing else.
    Exec,
}

/// Opens the connection on a thread of its own and hands the session back.
///
/// The thread is the same for both modes, and it **parks** for ever after the
/// session is handed over: the runtime that opened the connection is the one
/// that services it, and dropping it would leave a session that answers
/// `WouldBlock` for ever with no error anywhere (see the module docs).
///
/// The cost is one parked thread per connection — recorded in the module docs,
/// not hidden.
/// The **owned** seams of a connect: everything the connect thread needs and
/// nothing it does not.
///
/// ## Why they are one struct
///
/// Because they travel **together** into the thread that opens the
/// connection, and a list of parameters that travel together is a struct.
struct OwnedSeams {
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
}

fn spawn_connect(
    config: emuterra_sshcore::ConnectConfig,
    keys: Vec<PathBuf>,
    seams: OwnedSeams,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    choices: AuthChoices,
    mode: Mode,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let (ready, answer) = std::sync::mpsc::channel();
    // The deadline counts the **network**, not the person: the meter stops while a
    // host-key, password, passphrase or keyboard-interactive dialog waits
    // (`emuterra_sshcore::pause`).
    let meter = emuterra_sshcore::pause::PauseMeter::new();
    let thread_meter = meter.clone();
    std::thread::Builder::new()
        .name("emuterra-ssh-runtime".into())
        .spawn(move || {
            // The runtime cannot be built with `?` here: this closure returns `()`,
            // so the error goes down the same channel as the session. An earlier
            // version used `?` and the compiler pointed at the closure — a thread
            // that silently gives up sends **nothing**, and the caller's
            // `recv_timeout` then reports a deadline for a failure that already
            // happened.
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready.send(Err(ConnectError::Runtime(e.to_string())));
                    return;
                }
            };
            // The signal the session fires when it is dropped; the receiver is
            // awaited below, and that await is what keeps the runtime (and the
            // connection) alive for exactly as long as the session.
            let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
            runtime.block_on(emuterra_sshcore::pause::scope(thread_meter, async move {
                let result = match mode {
                    Mode::Shell(window) => {
                        open_shell(config, &keys, host_key, Some(window), choices, seams).await
                    }
                    Mode::ShellWithoutPty => {
                        open_shell(config, &keys, host_key, None, choices, seams).await
                    }
                    Mode::ExecChannel { command, window } => {
                        open_exec_channel(config, &keys, host_key, command, window, choices, seams)
                            .await
                    }
                    Mode::Exec => open_exec(config, &keys, host_key, choices, seams).await,
                };
                // The session is about to leave this thread, and this thread's
                // runtime is what services its connection. So the session is
                // given the sender of a **closed-on-drop** signal: when the
                // caller drops it, the runtime has nothing left to service and
                // this thread ends.
                //
                // Without it the thread parked for ever (`pending()`), and the
                // soak measured the cost: 33 threads and 4 descriptors per
                // connect, never given back — 363 threads and 46 descriptors
                // after eleven reconnects of one session.
                let result = result.map(|mut session| {
                    // The guard is held by the session **and by every channel it
                    // opens**: a channel may outlive the session, and the driver
                    // and its runtime must outlive both.
                    let guard = session.connection_guard(closed_tx);
                    session.keep_alive(guard);
                    session
                });
                let wanted = ready.send(result).is_ok();
                if wanted {
                    // A session that was never built (`Err`) dropped the
                    // sender already, so this answers at once and the thread
                    // ends; a session that was built answers when it is
                    // dropped.
                    let _ = closed_rx.await;
                }
            }));
        })
        .map_err(|e| ConnectError::RuntimeThread(e.to_string()))?;

    emuterra_sshcore::pause::recv_timeout(&answer, CONNECT_DEADLINE, &meter)
        .map_err(|_| ConnectError::Deadline)?
}

/// The identity files the config names, with `~/` expanded.
///
/// `ResolvedHost` keeps `~/.ssh/common` **as written** — that is deliberate and
/// `plan_consistency.rs` pins it — so somebody has to expand it, and this is the only
/// place that does. `emuterra_sshconf::home_dir` rather than `std::env::var("HOME")`,
/// because `HOME` **does not exist on Windows** and the code that read it was a
/// defect found.
pub fn expand_identity_files(identity_files: &[String]) -> Result<Vec<PathBuf>, ConnectError> {
    let mut out = Vec::with_capacity(identity_files.len());
    for raw in identity_files {
        let path = expand_one(raw);
        if !path.exists() {
            return Err(ConnectError::IdentityMissing(path));
        }
        out.push(path);
    }
    Ok(out)
}

/// The identity files OpenSSH itself tries when nothing names one.
///
/// `ssh(1)`, with no `IdentityFile` and no `-i`, offers its **default identity
/// files** in this order: `~/.ssh/id_rsa`, `~/.ssh/id_ecdsa`,
/// `~/.ssh/id_ecdsa_sk`, `~/.ssh/id_ed25519`, `~/.ssh/id_ed25519_sk`. Only the
/// ones that **exist** are returned — a plan never names a file that is not
/// there — and a home without `.ssh` answers with an empty list rather than an
/// error.
///
/// ## Why this function exists
///
/// A host saved from a typed `ssh user@host` used a key that was already in
/// place, and the bookmark then asked for a password: Emuterra built its plan
/// with an empty list of default keys, so the key OpenSSH would have offered
/// was never offered.
pub fn default_identity_files(home: &Path) -> Vec<PathBuf> {
    /// The names, in OpenSSH's own order.
    const NAMES: [&str; 5] = [
        "id_rsa",
        "id_ecdsa",
        "id_ecdsa_sk",
        "id_ed25519",
        "id_ed25519_sk",
    ];
    let ssh = home.join(".ssh");
    NAMES
        .iter()
        .map(|name| ssh.join(name))
        .filter(|path| path.exists())
        .collect()
}

/// The default identity files **this** host may be offered.
///
/// Two rules, both OpenSSH's: a host that names an `IdentityFile` of its own
/// is left alone, and `IdentitiesOnly yes` says that only the listed keys are
/// offered. `home` is a parameter (and not `home_dir()`) so a test can prove
/// the rule against a home of its own.
fn default_identity_files_for(resolved: &ResolvedHost, home: Option<&Path>) -> Vec<PathBuf> {
    if !resolved.identity_files.is_empty() || resolved.identities_only {
        return Vec::new();
    }
    home.map(default_identity_files).unwrap_or_default()
}

/// The identity files a connect may try, applying OpenSSH's two rules.
///
/// ## The two rules, and why they are one function
///
/// `ssh_config(5)`'s `IdentityFile`: a path that does not exist is a **warning**
/// and the next method is tried; the command line's `-i` is an instruction, and
/// an instruction that cannot be carried out is a **failure**. The resolution
/// holds both spellings in one list, so this is where the difference is applied:
/// `fatal` is the caller's answer (see
/// [`ConnectOptions::missing_identity_is_fatal`]).
///
/// ## Why the path can still be the error when nothing else can work
///
/// Skipping a missing key and then failing with the engine's "the authentication
/// failed" would lose the one fact a person can act on — *which* file was not
/// there. When every key the config names is missing **and** the auth plan has
/// no method but `publickey`, the first missing path is returned as
/// [`ConnectError::IdentityMissing`], with the same sentence the strict path
/// uses. A config that allows a password or keyboard-interactive keeps going:
/// that is the owner's defect, where a bookmark saved with a password failed on
/// a `~/.ssh/id_ed25519` the Windows machine did not have.
fn identity_files_for(
    resolved: &ResolvedHost,
    choices: &AuthChoices,
    fatal: bool,
) -> Result<Vec<PathBuf>, ConnectError> {
    let mut existing = Vec::with_capacity(resolved.identity_files.len());
    let mut missing = Vec::new();
    for raw in &resolved.identity_files {
        let path = expand_one(raw);
        if path.exists() {
            existing.push(path);
        } else {
            missing.push(path);
        }
    }
    let Some(first_missing) = missing.first() else {
        return Ok(existing);
    };
    if fatal {
        return Err(ConnectError::IdentityMissing(first_missing.clone()));
    }
    for path in &missing {
        // The diagnostic OpenSSH prints before it continues. The window's log is
        // where a person (or a support report) can find the path.
        tracing::warn!(
            path = %path.display(),
            "the identity file the SSH config names does not exist; skipping it and \
             continuing with the other authentication methods"
        );
    }
    // A publickey-only plan with no key left cannot authenticate, and "the
    // authentication failed" would hide the path that explains why.
    let another_method = choices
        .preferred
        .iter()
        .any(|method| *method != emuterra_sshcore::AuthMethodKind::PublicKey);
    if existing.is_empty() && !another_method {
        return Err(ConnectError::IdentityMissing(first_missing.clone()));
    }
    Ok(existing)
}

/// The identity files that **exist**, with `~/` expanded.
///
/// The counterpart of [`expand_identity_files`] for the callers that want to
/// know which of the named files are there: a key rotation needs the file of
/// the key it replaces, and a config may name three of them of which one is
/// on this machine.
pub fn existing_identity_files(identity_files: &[String]) -> Vec<PathBuf> {
    identity_files
        .iter()
        .map(|raw| expand_one(raw))
        .filter(|path| path.exists())
        .collect()
}

/// One identity file, with `~/` expanded.
///
/// The one place the expansion happens — [`expand_identity_files`] and
/// [`existing_identity_files`] both come through here, so the two cannot
/// disagree about what a path is.
pub fn expand_identity(raw: &str) -> PathBuf {
    expand_one(raw)
}

/// [`expand_identity`]'s body — private, so every caller inside the crate goes
/// through the same expansion as the public name.
fn expand_one(raw: &str) -> PathBuf {
    match raw.strip_prefix("~/") {
        Some(rest) => match home_dir() {
            Some(home) => home.join(rest),
            None => PathBuf::from(raw),
        },
        None => PathBuf::from(raw),
    }
}

/// The **configuration** a connect to this host uses.
///
/// It is public because the window's own tests have to see what the settings
/// produced: the channel window (`ssh.channel_window_size`) and the number of
/// tries (`ssh.connection_attempts`) are read once, at the start of the
/// program, and they are only visible in the configuration a connect is built
/// from.
pub fn connect_config(
    resolved: &ResolvedHost,
    legacy: bool,
    connect_timeout: Duration,
) -> emuterra_sshcore::ConnectConfig {
    // The **X11 display** (`ssh.x11_forwarding`): the sentence the program
    // has for the person, in the log. The window and the command line say it
    // too; the log is the copy that is left behind.
    let tuning = current_connect_tuning();
    if let Some(note) = tuning.x11_note.as_deref() {
        tracing::warn!("{note}");
    }
    emuterra_sshcore::ConnectConfig {
        compression: tuning.compression || resolved.compression,
        host: resolved.hostname.clone(),
        port: resolved.port,
        user: resolved.user.clone(),
        // The legacy set is **offered in addition** to the modern one, never
        // instead of it (`policy.rs::with_legacy`), so a connect that asks for
        // it can still speak to a modern server.
        profile: if legacy {
            emuterra_sshcore::AlgorithmProfile::Legacy
        } else {
            emuterra_sshcore::AlgorithmProfile::Modern
        },
        limits: emuterra_sshcore::ConnectLimits {
            connect_timeout,
            handshake_timeout: None,
            keepalive_interval: current_keepalive().0,
            keepalive_max: current_keepalive().1,
            inactivity_timeout: None,
            // The **window** the channel asks for: `ssh.channel_window_size`,
            // read out of the settings.
            channel_window: tuning.channel_window,
            maximum_packet_size: 32_768,
        },
    }
}

/// What the schema's `ssh.legacy_algorithms` says.
///
/// ## Why it is an enum and not a `String`
///
/// Because the three words are three **decisions** and a string would make
/// every caller spell them out — and a fourth word would be a decision nobody
/// made. The spelling is the schema's (`auto`, `off`, `always`) and the
/// vocabulary is read out of it by the caller that owns the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegacySetting {
    /// `auto` — the **host** decides: a host whose bookmark says it needs the
    /// weak algorithms gets them, and no other host does.
    #[default]
    Auto,
    /// `off` — never. The weak algorithms are not offered at all.
    Off,
    /// `always` — every host gets them.
    Always,
}

impl LegacySetting {
    /// The setting's own word, or `Auto` for a word this build does not have.
    ///
    /// An unknown word is **not** an error: the schema drops an invalid enum
    /// value with a warning and the program carries on with the default, and
    /// this is where that default is applied.
    pub fn parse(word: &str) -> LegacySetting {
        match word.trim() {
            "off" => LegacySetting::Off,
            "always" => LegacySetting::Always,
            _ => LegacySetting::Auto,
        }
    }
}

/// The algorithm set a connect offers.
///
/// ## The three inputs and what each of them is
///
/// * `setting` — the schema's `ssh.legacy_algorithms`: `auto`, `off` or
///   `always`.
/// * `per_host_allowed` — the schema's `ssh.allow_legacy_algorithms_per_host`:
///   whether a host may ask for the weak algorithms on its own.
///
/// ## The rule
///
/// * `off` — never, whatever the host says.
/// * `always` — always, whatever the host says.
/// * `auto` — the host's own answer, **and only if** the product lets a host
///   ask. `ssh.allow_legacy_algorithms_per_host = false` means "no host may
///   ask", and then `auto` is `off`.
///
/// ## Why the decision is here and not in the window
///
/// Because the window and the CLI must answer it the same way, and because
/// this crate must not depend on the schema — so the schema's **words** are
/// read by the caller and the **rule** is here.
pub fn legacy_profile(
    setting: LegacySetting,
    per_host_allowed: bool,
    per_host_flag: bool,
) -> emuterra_sshcore::AlgorithmProfile {
    if legacy_allowed(setting, per_host_allowed, per_host_flag) {
        emuterra_sshcore::AlgorithmProfile::Legacy
    } else {
        emuterra_sshcore::AlgorithmProfile::Modern
    }
}

/// Whether the weak algorithms are offered — the rule, without the profile.
///
/// The same rule as [`legacy_profile`], for a caller that only needs the
/// **answer** and not the engine's word for it.
pub fn legacy_allowed(setting: LegacySetting, per_host_allowed: bool, per_host_flag: bool) -> bool {
    match setting {
        LegacySetting::Off => false,
        LegacySetting::Always => true,
        LegacySetting::Auto => per_host_allowed && per_host_flag,
    }
}

/// Who may be offered the legacy algorithms: the two settings, and the saved
/// hosts that ask for them. The window and the command line share it.
#[derive(Clone, Debug)]
pub struct LegacyRule {
    /// `ssh.legacy_algorithms`.
    pub setting: LegacySetting,
    /// `ssh.allow_legacy_algorithms_per_host`.
    pub per_host_allowed: bool,
    /// The bookmarks file, where a saved host's own answer is.
    pub bookmarks: Option<std::path::PathBuf>,
}

impl LegacyRule {
    /// The rule as the settings describe it.
    pub fn from_settings(
        settings: &emuterra_session::Settings,
        bookmarks: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            setting: LegacySetting::parse(settings.str_or_default("ssh.legacy_algorithms")),
            per_host_allowed: settings.bool_or_default("ssh.allow_legacy_algorithms_per_host"),
            bookmarks,
        }
    }

    /// Whether a connect to `name` offers them. `name` is what the person
    /// named: a saved host, an alias it covers, or `user@name[:port]`.
    ///
    /// Bookmarks that cannot be read ask for nothing.
    pub fn allows(&self, name: &str) -> bool {
        let host_asks = self.setting == LegacySetting::Auto
            && self.per_host_allowed
            && self
                .bookmarks
                .as_deref()
                .and_then(|path| crate::target::typed_saved_host(name, path))
                .is_some_and(|(bookmark, _)| bookmark.legacy_algorithms);
        legacy_allowed(self.setting, self.per_host_allowed, host_asks)
    }
}

/// What the config says about **how** to authenticate.
///
/// ## Why this is read out of the resolution and not written here
///
/// The plan used to be `preferred: &[PublicKey]` with `password_prompts: 1` — a
/// program that could **never** authenticate with a password, and one that asked
/// for a password once even when the config said three times were allowed.
///
/// The four facts are all in the resolution already: `PreferredAuthentications`
/// (as [`emuterra_sshconf::AuthPolicy`]), `PubkeyAuthentication`,
/// `PasswordAuthentication` and `NumberOfPasswordPrompts`.
///
/// The total number of attempts (`ssh.max_auth_attempts`) is not part of the
/// config: the caller reads it from the settings and hands it in through
/// [`ConnectOptions::max_auth_attempts`].
struct AuthChoices {
    /// The order of the methods, as `PreferredAuthentications` spells it.
    preferred: Vec<emuterra_sshcore::AuthMethodKind>,
    /// `PubkeyAuthentication`.
    publickey_allowed: bool,
    /// `NumberOfPasswordPrompts` — how many times a password may be asked for.
    password_prompts: u8,
    /// `IdentitiesOnly`, as the plan needs it.
    ///
    /// It is `true` — the strict rule every connect had — unless the host
    /// names **no** identity file of its own and the config does not say
    /// `IdentitiesOnly yes`. Only then are the default identity files
    /// offered, and offering them is the whole point of the flag being
    /// false.
    identities_only: bool,
    /// The default identity files this host may be offered (empty when the
    /// host names its own, or when `IdentitiesOnly yes`).
    default_identity_files: Vec<PathBuf>,
}

/// `PreferredAuthentications publickey`.
const AUTH_KEY_ONLY: &[emuterra_sshcore::AuthMethodKind] =
    &[emuterra_sshcore::AuthMethodKind::PublicKey];
/// `PreferredAuthentications password`.
const AUTH_PASSWORD_ONLY: &[emuterra_sshcore::AuthMethodKind] =
    &[emuterra_sshcore::AuthMethodKind::Password];
/// The default order: the key first, the password after it.
///
/// This is the list **before** the keyboard-interactive method joins it — and
/// the method joins **before** the password (`ssh(1)`'s order), so the order
/// the client really tries is publickey, keyboard-interactive, password.
const AUTH_KEY_THEN_PASSWORD: &[emuterra_sshcore::AuthMethodKind] = &[
    emuterra_sshcore::AuthMethodKind::PublicKey,
    emuterra_sshcore::AuthMethodKind::Password,
];
/// `PreferredAuthentications keyboard-interactive` and nothing else.
///
/// The method the server asks for, with no guess in front of it — the
/// password attempt the old order put there is the one that ended a
/// two-factor connection before its question reached the screen.
const AUTH_KEYBOARD_INTERACTIVE_ONLY: &[emuterra_sshcore::AuthMethodKind] =
    &[emuterra_sshcore::AuthMethodKind::KeyboardInteractive];
/// The password first, the key after it.
const AUTH_PASSWORD_THEN_KEY: &[emuterra_sshcore::AuthMethodKind] = &[
    emuterra_sshcore::AuthMethodKind::Password,
    emuterra_sshcore::AuthMethodKind::PublicKey,
];

/// The authentication choices of one host, out of its resolution.
///
/// ## The keyboard-interactive method, and where it goes
///
/// `ssh(1)` documents the order of the methods it supports as **publickey,
/// keyboard-interactive, password** — and that is the order this function
/// builds when the config does not say otherwise: the keyboard-interactive
/// method is joined **before** the password, not after it.
///
/// The reason for the change is the cost of being wrong: on a two-factor server
/// that uses the keyboard-interactive method, a password attempt **first** burns
/// one of the `NumberOfPasswordPrompts` the config allows — and a server that
/// counts the wrong passwords can **lock the account** before the challenge the
/// server actually asks for is ever put on the screen. `ssh(1)`'s order does not
/// have that failure mode.
///
/// ## The config's own order still wins
///
/// `ssh_config(5)`: `PreferredAuthentications` "specifies the order in which
/// the client should try authentication methods" — so a config that names the
/// keyboard-interactive method **after** the password keeps it there
/// ([`emuterra_sshconf::KbdInteractiveOrder::AfterPassword`]). The default is
/// the one `ssh(1)` documents; the config's own list is the one the config
/// wrote.
///
/// ## The method is only **tried** when the server has it
///
/// The engine skips a method the server's own list does not contain, so a
/// host that answers with a key or a password is never asked a
/// keyboard-interactive question.
///
/// ## The exception is a config that names `publickey` and nothing else
///
/// (`AuthPolicy::KeyOnly`): the person asked for one method, and the answer is
/// one method.
fn auth_choices(resolved: &ResolvedHost) -> AuthChoices {
    auth_choices_with_home(resolved, home_dir().as_deref())
}

/// [`auth_choices`] with the home directory handed in.
///
/// The home is a parameter so the rule that offers the default identity files
/// can be proved against a temporary home, and so nothing here reads the
/// person's own `~/.ssh` in a test.
fn auth_choices_with_home(resolved: &ResolvedHost, home: Option<&Path>) -> AuthChoices {
    // OpenSSH's own rule: only a host that names no identity file, and whose
    // config does not say `IdentitiesOnly yes`, is offered the default keys.
    let defaults = default_identity_files_for(resolved, home);
    let identities_only = defaults.is_empty();
    let mut preferred: Vec<emuterra_sshcore::AuthMethodKind> = match resolved.auth {
        emuterra_sshconf::AuthPolicy::KeyOnly => AUTH_KEY_ONLY.to_vec(),
        emuterra_sshconf::AuthPolicy::PasswordOnly => AUTH_PASSWORD_ONLY.to_vec(),
        emuterra_sshconf::AuthPolicy::KeyThenPassword => AUTH_KEY_THEN_PASSWORD.to_vec(),
        emuterra_sshconf::AuthPolicy::PasswordThenKey => AUTH_PASSWORD_THEN_KEY.to_vec(),
        emuterra_sshconf::AuthPolicy::KeyboardInteractiveOnly => {
            AUTH_KEYBOARD_INTERACTIVE_ONLY.to_vec()
        }
    };
    if resolved.kbd_interactive_auth
        && preferred.contains(&emuterra_sshcore::AuthMethodKind::Password)
    {
        // **Before the password** — `ssh(1)`'s order — and only once: the list
        // is the config's order plus this one method, and the engine decides
        // whether the server takes it. The config's own
        // `PreferredAuthentications` may put the method **after** the
        // password, and then it is after it.
        let at = preferred
            .iter()
            .position(|kind| *kind == emuterra_sshcore::AuthMethodKind::Password)
            .expect("the password is in the list");
        let at = match resolved.kbd_interactive_order {
            emuterra_sshconf::KbdInteractiveOrder::BeforePassword => at,
            emuterra_sshconf::KbdInteractiveOrder::AfterPassword => at + 1,
        };
        preferred.insert(at, emuterra_sshcore::AuthMethodKind::KeyboardInteractive);
    }
    AuthChoices {
        preferred,
        // `PubkeyAuthentication no` drops the key. The password's own availability
        // is in the **order**: `AuthPolicy::KeyOnly` is what a config with no
        // password at all resolves to.
        publickey_allowed: resolved.pubkey_auth,
        password_prompts: resolved.password_prompts.max(1),
        // OpenSSH's own rule: only a host that names no identity file, and
        // whose config does not say `IdentitiesOnly yes`, is offered the
        // default keys.
        default_identity_files: defaults,
        identities_only,
    }
}

/// The plan input a connect builds — the **one** place it is built.
///
/// Both connects (the single host and a chain's hop) go through here, so the
/// two cannot disagree about which keys are offered.
fn auth_plan_input<'a>(
    keys: &'a [PathBuf],
    choices: &'a AuthChoices,
    max_attempts: u8,
) -> emuterra_sshcore::AuthPlanInput<'a> {
    emuterra_sshcore::AuthPlanInput {
        preferred: choices.preferred.clone(),
        publickey_allowed: choices.publickey_allowed,
        identity_files: keys,
        identities_only: choices.identities_only,
        agent_available: std::env::var_os("SSH_AUTH_SOCK").is_some(),
        max_attempts: NonZeroU8::new(max_attempts.max(1)).expect("not zero"),
        password_prompts: NonZeroU8::new(choices.password_prompts).expect("not zero"),
        default_identity_files: &choices.default_identity_files,
    }
}

/// The authentication plan a connect to `resolved` builds, from `home`.
///
/// It is the same construction the two connects use ([`auth_plan_input`]),
/// with the identity files the host names filtered to the ones that exist —
/// so a test can ask "what would this host offer?" without a socket.
pub fn auth_plan_for(
    resolved: &ResolvedHost,
    home: Option<&Path>,
    max_attempts: u8,
) -> emuterra_sshcore::AuthPlan {
    let choices = auth_choices_with_home(resolved, home);
    let keys = existing_identity_files(&resolved.identity_files);
    emuterra_sshcore::plan(&auth_plan_input(&keys, &choices, max_attempts))
}

/// The whole async half: connect, authenticate, PTY, shell, synchronous handle.
///
/// `window` is the terminal the session runs on, and `None` is **no terminal**
/// — the OpenSSH `-T`. The shell is asked for either way: a session without a
/// terminal is still a session.
async fn open_shell(
    config: emuterra_sshcore::ConnectConfig,
    keys: &[PathBuf],
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    window: Option<WindowSize>,
    choices: AuthChoices,
    mut seams: OwnedSeams,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let connection = open_connection(
        ConnectPlan {
            config,
            keys: keys.to_vec(),
            over: None,
            choices,
        },
        seams.passwords.as_mut(),
        host_key,
        seams.kbdint.take(),
        seams.options,
    )
    .await?;
    let channel = connection
        .open_session()
        .await
        .map_err(|e| ConnectError::Transport(e.to_string()))?;
    if let Some(window) = window {
        channel
            .request_pty(&emuterra_sshcore::PtyRequest::new(
                "xterm-256color",
                window.ssh_size(),
            ))
            .await
            .map_err(|e| ConnectError::Transport(e.to_string()))?;
    }
    channel
        .shell()
        .await
        .map_err(|e| ConnectError::Transport(e.to_string()))?;

    // Driven as a task on **this** runtime — the one servicing russh.
    //
    // The **connection** is kept as well as the channel: the SFTP browser opens
    // its channel on the terminal's connection, and a connection that was
    // dropped when the shell was opened could not open one.
    Ok(
        emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_channel_and_connection(
            channel, connection,
        ),
    )
}

/// The whole async half of a connection that runs **a command on a channel of
/// its own** — so the caller can read the output while the command runs.
///
/// The channel is asked for the command (`exec`), and for a terminal when there
/// is one (`-t`).
async fn open_exec_channel(
    config: emuterra_sshcore::ConnectConfig,
    keys: &[PathBuf],
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    command: String,
    window: Option<WindowSize>,
    choices: AuthChoices,
    mut seams: OwnedSeams,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let connection = open_connection(
        ConnectPlan {
            config,
            keys: keys.to_vec(),
            over: None,
            choices,
        },
        seams.passwords.as_mut(),
        host_key,
        seams.kbdint.take(),
        seams.options,
    )
    .await?;
    let channel = connection
        .open_session()
        .await
        .map_err(|e| ConnectError::Transport(e.to_string()))?;
    if let Some(window) = window {
        channel
            .request_pty(&emuterra_sshcore::PtyRequest::new(
                "xterm-256color",
                window.ssh_size(),
            ))
            .await
            .map_err(|e| ConnectError::Transport(e.to_string()))?;
    }
    channel
        .exec(&command)
        .await
        .map_err(|e| ConnectError::Transport(e.to_string()))?;
    Ok(
        emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_channel_and_connection(
            channel, connection,
        ),
    )
}

/// The whole async half of a connection that runs **commands**: connect,
/// authenticate — and nothing else.
///
/// No PTY and no shell, and **no channel**: the channel of a command is
/// opened per command, because a server closes the channel of a command when
/// the command ends. The session holds the **connection**, which is what opens
/// the channels.
async fn open_exec(
    config: emuterra_sshcore::ConnectConfig,
    keys: &[PathBuf],
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    choices: AuthChoices,
    mut seams: OwnedSeams,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let connection = open_connection(
        ConnectPlan {
            config,
            keys: keys.to_vec(),
            over: None,
            choices,
        },
        seams.passwords.as_mut(),
        host_key,
        seams.kbdint.take(),
        seams.options,
    )
    .await?;

    // Driven as a task on **this** runtime — the one servicing russh.
    Ok(emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_connection(connection))
}

/// Everything a connect needs, decided **before** the dial.
///
/// ## Why it is a struct
///
/// Because the connect has **eight** facts and a function of eight
/// arguments is a function whose callers get them wrong: the identity files
/// and the config and the auth order and the hop's stream travel **together**
/// from the resolution to the handshake, and a caller that paired the config
/// of one host with the keys of another would authenticate as somebody else.
///
/// ## What the **hop's** stream is for
///
/// `over` is the `direct-tcpip` channel the previous hop opened: the
/// handshake then runs over that channel and not over a socket of its own.
/// `None` is the ordinary path.
struct ConnectPlan {
    /// The transport's configuration — the host, the port and the algorithms.
    config: emuterra_sshcore::ConnectConfig,
    /// The identity files the host's own resolution named.
    keys: Vec<PathBuf>,
    /// The **hop's** stream, when the connection is made through a jump host.
    /// `None` is the ordinary path.
    over: Option<Box<dyn emuterra_sshcore::HopStream>>,
    /// The order of the authentication methods.
    choices: AuthChoices,
}

/// Connect and authenticate — the half both modes share.
async fn open_connection(
    plan: ConnectPlan,
    passwords: &mut dyn emuterra_sshcore::PasswordSource,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::Connection, ConnectError> {
    // The verifier is asked again **after** the transport reports the rejection,
    // for the sentence `HostKeyRejection` cannot carry. An `Arc` clone is the
    // price, and it is paid once per connect.
    let verifier = Arc::clone(&host_key);
    open_connection_raw(plan, passwords, host_key, kbdint, options)
        .await
        .map_err(|failure| match failure {
            ConnectFailure::Ssh(error) => connect_error(error, verifier.as_ref()),
            ConnectFailure::IdentityMissing(path) => ConnectError::IdentityMissing(path),
            ConnectFailure::Other(detail) => ConnectError::Transport(detail),
        })
}

/// The same connect, with the engine's **own** error.
///
/// The split is the point: [`open_connection`] folds the authentication
/// failures into one sentence, and [`connect_on_current_runtime`] — the door
/// the parallel runner uses — needs to tell a refused password from a missing
/// one.
async fn open_connection_raw(
    plan: ConnectPlan,
    passwords: &mut dyn emuterra_sshcore::PasswordSource,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::Connection, ConnectFailure> {
    let ConnectPlan {
        config,
        keys,
        over,
        choices,
    } = plan;
    // Built here, not in `connect`, because `AuthPlanInput` **borrows** the
    // identity-file slice and that slice lives in the thread closure.
    let auth = auth_plan_input(&keys, &choices, options.max_auth_attempts);
    let request = emuterra_sshcore::ConnectRequest {
        config,
        auth,
        passwords,
        kbdint,
        passphrases: options.passphrases,
        agent_forward: options.agent_forward,
        agent_add: options.agent_add,
        add_keys: options.add_keys,
        host_key,
        agent: std::env::var_os("SSH_AUTH_SOCK")
            .map(|_| emuterra_sshcore::AgentSource::Environment),
    };
    // The **hop's** stream and the socket are the same connect with a different
    // transport underneath: the handshake is the handshake, and only the bytes
    // it travels over change.
    let connection = match over {
        Some(stream) => emuterra_sshcore::connect_over_stream(request, stream).await,
        // The dial is tried again when the network refused it: the number of
        // tries is the settings' own (`ssh.connection_attempts`).
        None => {
            emuterra_sshcore::connect_with_attempts(
                request,
                current_connect_tuning().connection_attempts,
            )
            .await
        }
    };
    let connection = connection.map_err(ConnectFailure::Ssh)?;
    Ok(connection)
}

/// Connects and authenticates **on the runtime the caller owns**.
///
/// ## Why this door exists
///
/// [`connect`] and [`connect_exec`] open the connection on a **thread of
/// their own**, with a runtime of their own, and park that thread for ever
/// (the module's own note). That is right for a window — one session, one
/// thread — and wrong for the parallel runner: forty-five hosts would mean
/// forty-five parked threads and forty-five runtimes, which is exactly what
/// the runner must not do.
///
/// So this door connects on **the runtime that awaits it**, and the runner
/// awaits it on the **one** runtime it owns.
///
/// ## What it does not do
///
/// It opens **no channel**: the channel of a command is opened per command,
/// because a server closes the channel of a command when the command ends.
/// The runner opens its own.
pub async fn connect_on_current_runtime(
    resolved: &ResolvedHost,
    mut passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::Connection, ConnectFailure> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = match identity_files_for(resolved, &choices, options.missing_identity_is_fatal) {
        Ok(keys) => keys,
        Err(ConnectError::IdentityMissing(path)) => {
            return Err(ConnectFailure::IdentityMissing(path))
        }
        Err(other) => return Err(ConnectFailure::Other(other.to_string())),
    };
    open_connection_raw(
        ConnectPlan {
            config,
            keys,
            over: None,
            choices,
        },
        passwords.as_mut(),
        host_key,
        kbdint,
        options,
    )
    .await
}

/// Opens a **raw connection** to a resolved host — no terminal, no channel.
///
/// ## Why this exists
///
/// The tunnels open **channels** of their own — a `direct-tcpip` for a local
/// forward and a `tcpip-forward` for a remote one — and a channel is opened on
/// a **connection**, not on a session. A session (a
/// [`emuterra_sshcore::sync_session::SyncSession`]) is the *terminal*'s thing:
/// it owns a channel and drives it synchronously, and it has no door for a
/// second channel of another kind.
///
/// So the tunnels need the connection itself, and they need it **through the
/// same rules** the terminal's session goes through: the same resolution, the
/// same host-key verifier, the same credential store, the same auth order.
/// This function is that path — and it is a **path**, not a **second
/// implementation**: the resolution, the identity files, the auth order and
/// the error mapping are the ones [`open_shell`] and [`open_exec`] use, and
/// this function only differs in that it stops before the channel.
///
/// ## What it does **not** do
///
/// It does not open a session, it does not ask for a PTY and it does not ask
/// for a shell, and it does not park a thread: the caller owns the runtime
/// the connection lives on.
pub async fn open_raw_connection(
    resolved: &ResolvedHost,
    mut passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::Connection, ConnectError> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = identity_files_for(resolved, &choices, options.missing_identity_is_fatal)?;
    open_connection(
        ConnectPlan {
            config,
            keys,
            over: None,
            choices,
        },
        passwords.as_mut(),
        host_key,
        kbdint,
        options,
    )
    .await
}

/// Opens a **raw connection through a jump host**.
///
/// The handshake runs over `stream` — the `direct-tcpip` channel the previous
/// hop opened — and everything else is the ordinary path. The hop's own
/// connection stays alive: the bytes of the target travel through its channel,
/// and a hop whose connection was dropped takes the target's connection with
/// it.
pub async fn open_raw_connection_over(
    resolved: &ResolvedHost,
    stream: Box<dyn emuterra_sshcore::HopStream>,
    mut passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::Connection, ConnectError> {
    let config = connect_config(resolved, options.legacy_algorithms, options.connect_timeout);
    let choices = auth_choices(resolved);
    let keys = identity_files_for(resolved, &choices, options.missing_identity_is_fatal)?;
    open_connection(
        ConnectPlan {
            config,
            keys,
            over: Some(stream),
            choices,
        },
        passwords.as_mut(),
        host_key,
        kbdint,
        options,
    )
    .await
}

/// The one mapping from `SshError` to `ConnectError`.
///
/// `SshError` is `#[non_exhaustive]`, so the `other` arm is not a placeholder: it
/// is every failure that is a plain transport fault.
fn connect_error(
    error: emuterra_sshcore::SshError,
    host_key: &dyn emuterra_sshcore::HostKeyVerifier,
) -> ConnectError {
    match error {
        emuterra_sshcore::SshError::HostKeyRejected(reason) => ConnectError::HostKey {
            reason,
            detail: host_key.refusal_detail(),
        },
        // The **authentication** failed.
        other @ (emuterra_sshcore::SshError::AuthFailed { .. }
        | emuterra_sshcore::SshError::PasswordRefused
        | emuterra_sshcore::SshError::PasswordUnavailable
        | emuterra_sshcore::SshError::AuthExhausted
        | emuterra_sshcore::SshError::KbdIntUnavailable) => ConnectError::Auth {
            detail: other.to_string(),
        },
        other => ConnectError::Transport(other.to_string()),
    }
}
/// Opens a session **through a chain of jump hosts**.
///
/// The chain is the one the chain builder produced: the hops first, the
/// target last. It has already been **validated** — a cycle or a chain that
/// is too deep was refused before this was called, so nothing here has to
/// look for one.
///
/// ## What happens, in order
///
/// 1. The first hop is dialled and authenticated — with **its own** host-key
///    verifier and **its own** password source.
/// 2. A `direct-tcpip` channel on that hop is opened **to the next hop's
///    address**, and the next hop's SSH handshake runs over that channel.
/// 3. The last step opens the **terminal** channel on the target and asks for
///    a shell.
///
/// Every hop is a full connection: its own key exchange, its own host key,
/// its own authentication. A hop that fails names itself in the error.
///
/// ## The hops stay alive
///
/// The intermediate connections are held by the session's driver and
/// **disconnected** when it ends: a `russh` session that loses its handle
/// stops serving its channels, and the target's bytes travel through the
/// hops' channels.
pub fn connect_chain(
    chain: Vec<ResolvedHost>,
    window: WindowSize,
    provider: Arc<dyn crate::chain::HopProvider>,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    connect_chain_end(chain, provider, ChainEnd::Shell(window))
}

/// Opens a **command** through a chain of jump hosts.
///
/// The chain is the one the chain builder produced: the hops first, the
/// target last. The last hop opens a **channel of its own** for the command
/// — the same shape [`connect_exec_channel`] opens without a chain — and a
/// terminal is asked for when `window` is some.
///
/// The difference from [`connect_chain`] is only what the **last** hop opens:
/// a shell there, a command here. Everything else — the hops, their own
/// trust decisions, their own passwords — is the same code.
pub fn connect_chain_command(
    chain: Vec<ResolvedHost>,
    command: &str,
    window: Option<WindowSize>,
    provider: Arc<dyn crate::chain::HopProvider>,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    connect_chain_end(
        chain,
        provider,
        ChainEnd::Command {
            command: command.to_string(),
            window,
        },
    )
}

/// Opens a **runner** through a chain of jump hosts.
///
/// The session it returns holds the **target's connection** and not a
/// channel: a command is opened on a channel of its own when it is run, and
/// the connection is what opens it — the same shape
/// [`connect_exec`](crate::connect::connect_exec) has without a chain.
///
/// The hops are held for the life of the session, exactly as they are in
/// every other chain.
pub fn connect_chain_run(
    chain: Vec<ResolvedHost>,
    provider: Arc<dyn crate::chain::HopProvider>,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    connect_chain_end(chain, provider, ChainEnd::Run)
}

/// What the **last** hop of a chain opens.
///
/// The three are the three things a front end asks a chain for: a **shell**
/// (an interactive session), a **command** (a channel of its own) and a
/// **runner** (the connection alone — a command is opened on it later).
enum ChainEnd {
    /// A terminal channel with a shell on it.
    Shell(WindowSize),
    /// A channel of its own for `command`, with a terminal when `window` is
    /// some.
    Command {
        command: String,
        window: Option<WindowSize>,
    },
    /// The target's connection, and not a channel: the session opens the
    /// channels of its commands itself.
    Run,
}

/// The one function every chain of this crate is opened by.
///
/// The runtime is a thread of its own, because the hops' connections are
/// served by it and the session outlives the call.
fn connect_chain_end(
    chain: Vec<ResolvedHost>,
    provider: Arc<dyn crate::chain::HopProvider>,
    end: ChainEnd,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    if chain.is_empty() {
        return Err(ConnectError::Transport(
            "the chain is empty: there is no host to connect to".to_string(),
        ));
    }
    let (ready, answer) = std::sync::mpsc::channel();
    let meter = emuterra_sshcore::pause::PauseMeter::new();
    let thread_meter = meter.clone();
    std::thread::Builder::new()
        .name("emuterra-ssh-chain-runtime".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready.send(Err(ConnectError::Runtime(e.to_string())));
                    return;
                }
            };
            runtime.block_on(emuterra_sshcore::pause::scope(thread_meter, async move {
                let result = open_chain(chain, provider, end).await;
                let wanted = ready.send(result).is_ok();
                if wanted {
                    // Park for ever: the runtime is what services `russh`'s
                    // connections, and the session lives on it.
                    std::future::pending::<()>().await;
                }
            }));
        })
        .map_err(|e| ConnectError::RuntimeThread(e.to_string()))?;

    emuterra_sshcore::pause::recv_timeout(&answer, CONNECT_DEADLINE, &meter)
        .map_err(|_| ConnectError::Deadline)?
}

/// The stream of a hop: the next hop's bytes travel over it.
type HopStream = Box<dyn emuterra_sshcore::HopStream>;

/// The whole chain, hop by hop.
async fn open_chain(
    chain: Vec<ResolvedHost>,
    provider: Arc<dyn crate::chain::HopProvider>,
    end: ChainEnd,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    // The **target** is the last hop of the chain, and its name is on the
    // failures of the last step — the channel that is opened on it.
    let target = chain.last().map(|hop| hop.alias.clone()).ok_or_else(|| {
        ConnectError::Transport("the chain is empty: there is no host to connect to".to_string())
    })?;
    let (connection, hops) = open_chain_raw(chain, Arc::clone(&provider)).await?;

    match end {
        // A **shell**: a terminal and a shell, as an interactive session
        // needs.
        ChainEnd::Shell(window) => {
            let channel = connection.open_session().await.map_err(|error| {
                ConnectError::Hop {
                    hop: target.clone(),
                    detail: error.to_string(),
                }
            })?;
            if let Err(error) = channel
                .request_pty(&emuterra_sshcore::PtyRequest::new(
                    "xterm-256color",
                    window.ssh_size(),
                ))
                .await
            {
                return Err(ConnectError::Hop {
                    hop: target.clone(),
                    detail: error.to_string(),
                });
            }
            if let Err(error) = channel.shell().await {
                return Err(ConnectError::Hop {
                    hop: target.clone(),
                    detail: error.to_string(),
                });
            }
            // The hops are held by the driver and disconnected with it.
            Ok(emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_chain(
                channel, hops,
            ))
        }
        // A **command**: a channel of its own, with a terminal when the
        // caller asked for one.
        ChainEnd::Command { command, window } => {
            let channel = connection.open_session().await.map_err(|error| {
                ConnectError::Hop {
                    hop: target.clone(),
                    detail: error.to_string(),
                }
            })?;
            if let Some(window) = window {
                if let Err(error) = channel
                    .request_pty(&emuterra_sshcore::PtyRequest::new(
                        "xterm-256color",
                        window.ssh_size(),
                    ))
                    .await
                {
                    return Err(ConnectError::Hop {
                        hop: target.clone(),
                        detail: error.to_string(),
                    });
                }
            }
            if let Err(error) = channel.exec(&command).await {
                return Err(ConnectError::Hop {
                    hop: target.clone(),
                    detail: error.to_string(),
                });
            }
            Ok(
                emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_channel_connection_and_hops(
                    channel, connection, hops,
                ),
            )
        }
        // A **runner**: the connection itself, and not a channel — the
        // session opens the channel of each command itself.
        ChainEnd::Run => {
            Ok(
                emuterra_sshcore::sync_session::SyncSession::on_current_runtime_with_connection_and_hops(
                    connection, hops,
                ),
            )
        }
    }
}

/// Opens a **chain on the runtime the caller owns** — the target's
/// connection and the hops' connections.
///
/// ## Why this door exists
///
/// The **parallel runner** owns **one** runtime for the whole run, and a
/// chain opened on a thread of its own — the way [`connect_chain`] opens one
/// — would be a runtime and a parked thread per host behind a jump host. So
/// the chain is opened **here**, on the runtime that awaits it, and the
/// runner's hosts share the runtime they already have.
///
/// The **hops' connections** come back with the target's, and the caller
/// must keep them alive: the target's bytes travel through their channels,
/// and a hop whose connection was dropped takes the target's with it.
pub async fn connect_chain_on_current_runtime(
    chain: Vec<ResolvedHost>,
    provider: Arc<dyn crate::chain::HopProvider>,
) -> Result<
    (
        emuterra_sshcore::Connection,
        Vec<emuterra_sshcore::Connection>,
    ),
    ConnectError,
> {
    open_chain_raw(chain, provider).await
}

/// The chain's **connections**: the target's and the hops'.
///
/// The loop is the one [`open_chain`] has always run: every hop is a full
/// connection with its own trust decision and its own password, and the next
/// hop's bytes travel through the previous one's `direct-tcpip` channel. The
/// difference is the **last** step: the target's channel is opened by the
/// caller, and not here.
async fn open_chain_raw(
    chain: Vec<ResolvedHost>,
    provider: Arc<dyn crate::chain::HopProvider>,
) -> Result<
    (
        emuterra_sshcore::Connection,
        Vec<emuterra_sshcore::Connection>,
    ),
    ConnectError,
> {
    let last = chain.len() - 1;
    let mut stream: Option<HopStream> = None;
    // The connections of the hops, kept for the target's lifetime.
    let mut hops: Vec<emuterra_sshcore::Connection> = Vec::new();

    for (index, hop) in chain.iter().enumerate() {
        // The hop's own auth plan first: it says whether a missing identity can
        // even matter (a host that allows a password still has a method).
        let choices = auth_choices(hop);
        let keys = identity_files_for(hop, &choices, provider.missing_identity_is_fatal())?;
        // Every host of the chain is asked about by itself: a jump host is
        // never offered the weak algorithms because the target asks for them.
        let legacy = provider.legacy_algorithms(hop, index == last);
        let config = connect_config(hop, legacy, provider.connect_timeout());
        let hop_parts = provider.hop(hop);
        let verifier = hop_parts.host_key;
        let mut passwords = hop_parts.passwords;
        let kbdint = hop_parts.kbdint;
        let auth = auth_plan_input(&keys, &choices, provider.max_auth_attempts());
        let request = emuterra_sshcore::ConnectRequest {
            config,
            auth,
            passwords: passwords.as_mut(),
            kbdint,
            passphrases: hop_parts.passphrases,
            agent_forward: hop_parts.agent_forward,
            agent_add: hop_parts.agent_add,
            add_keys: hop_parts.add_keys,
            host_key: Arc::clone(&verifier),
            agent: std::env::var_os("SSH_AUTH_SOCK")
                .map(|_| emuterra_sshcore::AgentSource::Environment),
        };
        // The first hop is dialled; every hop after it is reached **through**
        // the channel of the hop before it.
        let connection = match stream.take() {
            Some(stream) => emuterra_sshcore::connect_over_stream(request, stream).await,
            // The dial is tried again when the network refused it: the number
            // of tries is the settings' own (`ssh.connection_attempts`).
            None => {
                emuterra_sshcore::connect_with_attempts(
                    request,
                    current_connect_tuning().connection_attempts,
                )
                .await
            }
        };
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                if let Some(outcome) = &hop_parts.outcome {
                    outcome.failed();
                }
                return Err(hop_failure(hop, &error, verifier.as_ref()));
            }
        };
        if let Some(outcome) = &hop_parts.outcome {
            outcome.connected();
        }

        if index < last {
            let next = &chain[index + 1];
            let next_stream = match connection
                .open_direct_tcpip_stream(&next.hostname, next.port)
                .await
            {
                Ok(stream) => stream,
                Err(error) => return Err(hop_failure(hop, &error, verifier.as_ref())),
            };
            hops.push(connection);
            stream = Some(next_stream);
            continue;
        }

        // The last hop is the target: its connection is what the caller
        // opens a channel on.
        return Ok((connection, hops));
    }
    Err(ConnectError::Transport(
        "the chain is empty: there is no host to connect to".to_string(),
    ))
}

/// The failure of one hop, with the hop's name on it.
fn hop_failure(
    hop: &ResolvedHost,
    error: &emuterra_sshcore::SshError,
    verifier: &dyn emuterra_sshcore::HostKeyVerifier,
) -> ConnectError {
    let detail = match error {
        emuterra_sshcore::SshError::HostKeyRejected(reason) => match verifier.refusal_detail() {
            Some(detail) => format!("{reason}: {detail}"),
            None => reason.to_string(),
        },
        other => other.to_string(),
    };
    ConnectError::Hop {
        hop: hop.alias.clone(),
        detail,
    }
}

/// Open `alias` by reading the config at `ssh_config` and connecting.
///
/// The convenience the window and the CLI both want and neither should reimplement:
/// resolve, then connect.
///
/// The window passes a [`KnownHostsVerifier`](crate::host_key::KnownHostsVerifier)
/// that asks through the prompt bridge, `examples/ssh.rs` passes
/// [`NoDecider`](crate::host_key::NoDecider) because it has nobody to ask, and both
/// say so at the call site.
pub fn connect_by_alias(
    alias: &str,
    ssh_config: &std::path::Path,
    window: WindowSize,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    kbdint: Option<Box<dyn emuterra_sshcore::KbdIntResponder>>,
    options: ConnectOptions,
) -> Result<emuterra_sshcore::sync_session::SyncSession, ConnectError> {
    let resolved = resolve_alias(alias, ssh_config);
    connect(&resolved, window, passwords, host_key, kbdint, options)
}

/// `alias` resolved against the config at `ssh_config`.
///
/// ## Why this is public
///
/// `StrictHostKeyChecking`, the `UserKnownHostsFile` list, `GlobalKnownHostsFile`
/// and `HashKnownHosts` are all per host, and
/// [`crate::host_key::KnownHostsVerifier::new`] needs the very resolution
/// [`connect`] will use.
///
/// ## Why the resolution is **not** cached
///
/// It is two parses of a file a person can edit between two connects, and a
/// snapshot would make the trust decision depend on when the process started. The
/// store itself is re-read per connect for the same reason (`host_key.rs`).
///
/// ## A missing or unreadable config is not an error here
///
/// [`emuterra_sshconf::IncludeLoader::parse`] reports it as a diagnostic and hands
/// back what it could read, so an absent `~/.ssh/config` resolves to the alias
/// itself with the default port — the same answer `ssh <alias>` gives. Deciding
/// what to *say* about that is the front-end's: this crate returns a resolution,
/// not a verdict.
pub fn resolve_alias(alias: &str, ssh_config: &std::path::Path) -> ResolvedHost {
    let (parsed, _) = emuterra_sshconf::IncludeLoader::parse(ssh_config);
    let opts = emuterra_sshconf::ResolveOpts::new(ssh_config.parent().unwrap_or(ssh_config));
    emuterra_sshconf::resolve_with(&parsed, alias, &opts)
}

/// `alias` resolved against the config at `ssh_config`, **with the config's
/// own pieces**.
///
/// The chain builder needs a **resolver**, and the resolver needs the parsed
/// config — so the file is read **once** here and the pieces are handed over
/// together. Two reads of a file a person can edit are two answers, and the
/// chain could disagree with the resolution it was built from.
pub fn resolve_alias_with_config(
    alias: &str,
    ssh_config: &std::path::Path,
) -> (
    ResolvedHost,
    emuterra_sshconf::ParsedConfig,
    emuterra_sshconf::ResolveOpts,
) {
    let (parsed, _) = emuterra_sshconf::IncludeLoader::parse(ssh_config);
    let opts = emuterra_sshconf::ResolveOpts::new(ssh_config.parent().unwrap_or(ssh_config));
    let resolved = emuterra_sshconf::resolve_with(&parsed, alias, &opts);
    (resolved, parsed, opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A config with the given body, in a directory of its own.
    fn config_with(body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("config");
        std::fs::write(&path, body).expect("the config is written");
        (dir, path)
    }

    /// The order in which the client tries the methods, for a host of `config`.
    fn the_order(config: &std::path::Path, alias: &str) -> Vec<emuterra_sshcore::AuthMethodKind> {
        let resolved = resolve_alias(alias, config);
        auth_choices(&resolved).preferred
    }

    /// The default order is the one `ssh(1)` documents: **publickey,
    /// keyboard-interactive, password**.
    ///
    /// The order changed, and the reason is in [`auth_choices`]'s own
    /// comment.
    #[test]
    fn the_default_order_is_the_one_ssh_documents() {
        let (_dir, config) = config_with("Host web\n    HostName 192.0.2.10\n");
        assert_eq!(
            the_order(&config, "web"),
            vec![
                emuterra_sshcore::AuthMethodKind::PublicKey,
                emuterra_sshcore::AuthMethodKind::KeyboardInteractive,
                emuterra_sshcore::AuthMethodKind::Password,
            ],
            "the default order must be the one `ssh(1)` documents"
        );
    }

    /// The config's own order stands: a config that names the
    /// keyboard-interactive method **after** the password keeps it there.
    ///
    /// `ssh_config(5)`: `PreferredAuthentications` "specifies the order in
    /// which the client should try authentication methods".
    #[test]
    fn the_config_own_order_keeps_the_password_in_front() {
        let (_dir, config) = config_with(
            "Host web\n    HostName 192.0.2.10\n    \
             PreferredAuthentications password,keyboard-interactive\n",
        );
        assert_eq!(
            the_order(&config, "web"),
            vec![
                emuterra_sshcore::AuthMethodKind::PublicKey,
                emuterra_sshcore::AuthMethodKind::Password,
                emuterra_sshcore::AuthMethodKind::KeyboardInteractive,
            ],
            "the config's own order must stand"
        );
    }

    /// A home directory with the given files under `.ssh`.
    fn home_with(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temporary home");
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).expect("the .ssh directory");
        for name in files {
            std::fs::write(ssh.join(name), "not a key").expect("the fixture file");
        }
        dir
    }

    /// OpenSSH's own order: `id_rsa`, `id_ecdsa`, `id_ecdsa_sk`,
    /// `id_ed25519`, `id_ed25519_sk` — and only the files that are there.
    #[test]
    fn the_default_identity_files_are_opensshs_own_names_in_its_order() {
        let home = home_with(&["id_ed25519", "id_rsa", "id_ecdsa_sk"]);
        let found = default_identity_files(home.path());
        let names: Vec<String> = found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["id_rsa", "id_ecdsa_sk", "id_ed25519"]);
    }

    /// A name that is not on disk is not offered — the plan never names a file
    /// that is not there.
    #[test]
    fn a_default_identity_file_that_is_missing_is_not_offered() {
        let home = home_with(&["id_ed25519"]);
        let found = default_identity_files(home.path());
        assert_eq!(found, vec![home.path().join(".ssh").join("id_ed25519")]);
    }

    /// No `.ssh` at all: nothing to offer, and no error.
    #[test]
    fn a_home_without_an_ssh_directory_offers_no_key() {
        let dir = tempfile::tempdir().expect("a temporary home");
        assert!(default_identity_files(dir.path()).is_empty());
    }

    /// The report: a host that names no `IdentityFile` offers the default
    /// key **before** the password.
    #[test]
    fn a_host_without_an_identity_file_tries_the_default_key_before_the_password() {
        let home = home_with(&["id_ed25519"]);
        let resolved = emuterra_sshconf::ResolvedHost::literal("192.0.2.10", None, None);
        let plan = auth_plan_for(&resolved, Some(home.path()), 3);
        let key_at = plan
            .steps
            .iter()
            .position(|step| {
                matches!(
                    step,
                    emuterra_sshcore::AuthStep::PublicKeyFile(path)
                        if *path == home.path().join(".ssh").join("id_ed25519")
                )
            })
            .expect("the default key is offered");
        let password_at = plan
            .steps
            .iter()
            .position(|step| matches!(step, emuterra_sshcore::AuthStep::Password { .. }))
            .expect("the password is still offered");
        assert!(
            key_at < password_at,
            "the key comes first: {:?}",
            plan.steps
        );
    }

    /// A host that names its own `IdentityFile` is **unchanged**: the default
    /// keys are not added and the listed key is the only one from disk.
    #[test]
    fn a_host_that_names_an_identity_file_does_not_get_the_default_keys() {
        let home = home_with(&["id_ed25519"]);
        let mut resolved = emuterra_sshconf::ResolvedHost::literal("192.0.2.10", None, None);
        resolved.identity_files = vec!["~/.ssh/work".to_string()];
        let plan = auth_plan_for(&resolved, Some(home.path()), 3);
        assert!(
            !plan.steps.iter().any(|step| matches!(
                step,
                emuterra_sshcore::AuthStep::PublicKeyFile(path)
                    if *path == home.path().join(".ssh").join("id_ed25519")
            )),
            "the default key must not join a host that names its own: {:?}",
            plan.steps
        );
    }

    /// `IdentitiesOnly yes` says what OpenSSH says: only the listed keys.
    #[test]
    fn identities_only_keeps_the_default_keys_out() {
        let home = home_with(&["id_ed25519"]);
        let mut resolved = emuterra_sshconf::ResolvedHost::literal("192.0.2.10", None, None);
        resolved.identities_only = true;
        let plan = auth_plan_for(&resolved, Some(home.path()), 3);
        assert!(
            !plan
                .steps
                .iter()
                .any(|step| matches!(step, emuterra_sshcore::AuthStep::PublicKeyFile(_))),
            "IdentitiesOnly yes offers no scanned key: {:?}",
            plan.steps
        );
    }

    /// The keyboard-interactive method **alone** is still its own policy: the
    /// policy has no password, and the reorder does not touch it.
    #[test]
    fn the_keyboard_interactive_method_alone_is_untouched() {
        let (_dir, config) = config_with(
            "Host web\n    HostName 192.0.2.10\n    \
             PreferredAuthentications keyboard-interactive\n",
        );
        assert_eq!(
            the_order(&config, "web"),
            vec![emuterra_sshcore::AuthMethodKind::KeyboardInteractive],
            "a config that names one method gets that method"
        );
    }
}
