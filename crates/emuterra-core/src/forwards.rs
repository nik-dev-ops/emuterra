//! The **forwards** a session runs — the config's and the command line's.
//!
//! ## What this module is
//!
//! The tunnels runtime is built and the core has the SSH side of it (`crate::tunnels`
//! opens the channels, `crate::tunnel_runtime` drives them). What was missing is the
//! **door** the person comes through:
//!
//! * a `~/.ssh/config` that carries `LocalForward`, `RemoteForward` or
//!   `DynamicForward` — read by the resolution ([`emuterra_sshconf::forwards`])
//!   and **refused** before the dial, because the build did not honour them;
//! * the flags `-L`, `-R` and `-D` of `emt ssh` — **parsed and refused**,
//!   because the flag on a session command was not built.
//!
//! This module is that door: it reads **OpenSSH's two spellings** of a
//! forward, turns them into the runtime's [`TunnelSpec`], and **runs them for
//! the life of the session**.
//!
//! ## The two spellings, and the one rule
//!
//! OpenSSH writes a forward in two places and they are the same rule:
//!
//! * the **flag**: `-L [bind_address:]port:host:hostport` — the colon
//!   separates the three fields;
//! * the **config**: `LocalForward [bind_address:]port host:hostport` — the
//!   space separates the first field from the target.
//!
//! So the two are parsed by **one** set of rules here: the *fields* are the
//! same, and only the separator between the first field and the target
//! differs. A second parser would be a second answer to "what does this
//! forward mean".
//!
//! ## What runs them
//!
//! [`SessionForwards`] — the handle of a session's forwards. It owns a **thread** with
//! a runtime of its own, because the session's own thread is busy pumping the terminal,
//! and a `russh` connection is serviced by the tasks of the runtime that opened it: a
//! connection opened on a runtime nobody keeps is a connection that stops answering
//! with no error anywhere.
//!
//! The handle is dropped when the session ends, and the drop **stops** the
//! forwards: a forward that outlived the session that asked for it would be a
//! service nobody owns.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use emuterra_session::Settings;
use emuterra_sshconf::forwards::{ForwardDirective, ForwardKind};
use emuterra_tunnels::model::{TunnelKind, TunnelSpec};
use emuterra_tunnels::SocksVerifier;

use crate::tunnels::HostConnections;

/// A forward, read out of OpenSSH's spelling.
///
/// ## Why it is not the model's spec
///
/// The model's [`TunnelSpec`] is **what the program runs**: it has an id, a
/// name and the flags of the panel's tunnel. This is **what the person
/// wrote**: the bind they named (or none), the port, and the address the
/// server connects to. The conversion is [`Forward::to_spec`] — and it is the
/// only place the two meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forward {
    /// Which kind of forward it is.
    pub kind: TunnelKind,
    /// The address the listener binds — `None` is the schema's own default.
    pub bind: Option<String>,
    /// The port the listener binds (the **remote** port, for `-R`).
    pub port: u16,
    /// The host the **server** connects to — none for a proxy.
    pub target_host: Option<String>,
    /// The port the **server** connects to — none for a proxy.
    pub target_port: Option<u16>,
    /// Where the forward came from — the sentence a person reads when it
    /// cannot be run.
    pub source: String,
}

impl Forward {
    /// The **name** the tunnel gets in the runtime.
    ///
    /// It is the letter and the port (`L-8080`), because a name is what the
    /// panel and the log call the tunnel, and a session's forwards have no
    /// name of the person's own — the flag and the config's line are the two
    /// ways of writing the same thing, and they must not be two tunnels.
    pub fn name(&self) -> String {
        format!("{}-{}", self.kind.letter(), self.port)
    }

    /// The **specification** of the tunnel, for the session `session`.
    ///
    /// The bind is written as the person wrote it — an empty bind is the
    /// schema's default, and the runtime reads that default from the schema
    /// itself.
    pub fn to_spec(&self, session: &str) -> TunnelSpec {
        let mut spec = TunnelSpec::new(self.name(), self.kind, session).with_port(self.port);
        if let Some(bind) = &self.bind {
            spec = spec.with_bind(bind.clone());
        }
        if let (Some(host), Some(port)) = (&self.target_host, self.target_port) {
            spec = spec.with_target(host.clone(), port);
        }
        spec
    }

    /// Whether the forward's bind is **outside the loopback**.
    pub fn binds_outside_the_loopback(&self, default_bind: &str) -> bool {
        let bind = self.bind.as_deref().unwrap_or(default_bind);
        !emuterra_tunnels::is_loopback(bind)
    }
}

/// Why a forward specification, or its bind, was refused.
///
/// `Display` is the sentence the person reads; `From<ForwardError> for String`
/// keeps the callers that carry the text as a `String`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForwardError {
    /// The flag's specification is empty.
    EmptySpec,
    /// A directive has no value.
    NoValue { source: String },
    /// A flag is not `[bind:]port:host:hostport`.
    NotASpec { spec: String },
    /// A directive is not `[bind:]port host:hostport`.
    DirectiveNotASpec { source: String },
    /// A bracketed bind is never closed.
    BindNotClosed { spec: String },
    /// A `host:hostport` target is malformed.
    NotATarget { text: String },
    /// The specification names no target host.
    NoTargetHost,
    /// A local forward has port 0.
    LocalNeedsPort,
    /// The target port is 0.
    TargetNeedsPort,
    /// A port is not a number between 1 and 65535.
    NotAPort { text: String },
    /// The bind rule refused the bind (the reason is the tunnel crate's).
    Bind(String),
}

impl std::fmt::Display for ForwardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptySpec => f.write_str("the specification is empty"),
            Self::NoValue { source } => write!(f, "{source} has no value"),
            Self::NotASpec { spec } => write!(
                f,
                "`{spec}` is not a specification\n  the form is [bind:]port:host:hostport"
            ),
            Self::DirectiveNotASpec { source } => write!(
                f,
                "{source} is not a specification\n  the form is [bind:]port host:hostport"
            ),
            Self::BindNotClosed { spec } => {
                write!(f, "`{spec}` has a bind that is never closed")
            }
            Self::NotATarget { text } => {
                write!(f, "`{text}` is not a target\n  the form is host:hostport")
            }
            Self::NoTargetHost => f.write_str("the specification names no target host"),
            Self::LocalNeedsPort => f.write_str("a local forward needs a port of its own"),
            Self::TargetNeedsPort => f.write_str("the target of a forward needs a port"),
            Self::NotAPort { text } => write!(
                f,
                "`{text}` is not a port\n  a port is a number between 1 and 65535"
            ),
            Self::Bind(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for ForwardError {}

impl From<ForwardError> for String {
    fn from(error: ForwardError) -> String {
        error.to_string()
    }
}

/// Whether the forward's bind may be bound.
///
/// ## Why it is here and not in the caller
///
/// Because the **config's** line and the **command line's** flag are **one
/// rule** (OpenSSH's), and a bind outside the loopback is a question the
/// person answers with `--expose` — the **same** answer the panel's tunnels
/// ask for (`emt tunnel add --expose`). One rule and not two doors.
///
/// The three rules, in the order they are the rules:
///
/// 1. the **loopback** needs nothing — a tunnel there is reachable from this
///    machine only;
/// 2. a bind **outside the loopback** needs the confirmation;
/// 3. a **proxy** outside the loopback **without a password** is refused
///    **outright** — an open proxy into a private network is not a question,
///    and no confirmation changes that.
pub fn check_bind(
    forward: &Forward,
    settings: &Settings,
    expose: bool,
) -> Result<(), ForwardError> {
    let default_bind = settings.str_or_default("tunnels.default_bind");
    let bind = forward.bind.as_deref().unwrap_or(default_bind);
    match forward.kind {
        TunnelKind::Dynamic => {
            let auth = emuterra_tunnels::SocksAuth::from_settings(settings);
            emuterra_tunnels::check_proxy_bind(bind, auth, expose)
                .map_err(|refusal| ForwardError::Bind(refusal.reason))
        }
        _ => emuterra_tunnels::bind_ok(bind, expose).map_err(ForwardError::Bind),
    }
}

/// Reads a forward out of a **flag** — `-L 8080:host:80`, `-R …`, `-D 1080`.
///
/// The spelling is OpenSSH's: `[bind_address:]port:host:hostport` for the two
/// forwards that have a target, and `[bind_address:]port` for the proxy.
pub fn parse_flag(kind: TunnelKind, spec: &str, source: &str) -> Result<Forward, ForwardError> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err(ForwardError::EmptySpec);
    }
    match kind {
        TunnelKind::Dynamic => {
            let (bind, port) = split_bind_and_port(spec)?;
            Ok(Forward {
                kind,
                bind,
                port,
                target_host: None,
                target_port: None,
                source: source.to_string(),
            })
        }
        TunnelKind::Local | TunnelKind::Remote => {
            let (bind, rest) = split_leading_bind(spec)?;
            let fields: Vec<&str> = rest.split(':').map(str::trim).collect();
            let (bind, fields): (Option<String>, Vec<&str>) = match (bind, fields.len()) {
                (Some(bind), 3) => (Some(bind), fields),
                (None, 3) => (None, fields),
                (None, 4) => {
                    let mut fields = fields;
                    let bind = fields.remove(0).to_string();
                    (Some(bind), fields)
                }
                _ => {
                    return Err(ForwardError::NotASpec {
                        spec: spec.to_string(),
                    })
                }
            };
            let port = parse_port(fields[0])?;
            let target_host = fields[1].to_string();
            if target_host.is_empty() {
                return Err(ForwardError::NoTargetHost);
            }
            let target_port = parse_port(fields[2])?;
            if kind == TunnelKind::Local && port == 0 {
                return Err(ForwardError::LocalNeedsPort);
            }
            if target_port == 0 {
                return Err(ForwardError::TargetNeedsPort);
            }
            Ok(Forward {
                kind,
                bind,
                port,
                target_host: Some(target_host),
                target_port: Some(target_port),
                source: source.to_string(),
            })
        }
    }
}

/// Reads a forward out of a **directive** of the config —
/// `LocalForward [bind_address:]port host:hostport`.
///
/// The value is the one the config writes, and the **separator** between the
/// first field and the target is a space — the rest is the same rule as the
/// flag's.
pub fn parse_directive(directive: &ForwardDirective) -> Result<Forward, ForwardError> {
    let value = directive.value.trim();
    let source = format!(
        "{} at {}",
        directive.kind.as_str(),
        directive.location.text()
    );
    let kind = match directive.kind {
        ForwardKind::Local => TunnelKind::Local,
        ForwardKind::Remote => TunnelKind::Remote,
        ForwardKind::Dynamic => TunnelKind::Dynamic,
    };
    if value.is_empty() {
        return Err(ForwardError::NoValue { source });
    }
    match kind {
        TunnelKind::Dynamic => {
            let (bind, port) = split_bind_and_port(value)?;
            Ok(Forward {
                kind,
                bind,
                port,
                target_host: None,
                target_port: None,
                source,
            })
        }
        TunnelKind::Local | TunnelKind::Remote => {
            let (first, rest) = match value.split_once(char::is_whitespace) {
                Some((first, rest)) => (first, rest.trim()),
                None => return Err(ForwardError::DirectiveNotASpec { source }),
            };
            let (bind, port) = split_bind_and_port(first)?;
            let (target_host, target_port) = split_target(rest)?;
            if kind == TunnelKind::Local && port == 0 {
                return Err(ForwardError::LocalNeedsPort);
            }
            Ok(Forward {
                kind,
                bind,
                port,
                target_host: Some(target_host),
                target_port: Some(target_port),
                source,
            })
        }
    }
}

/// Splits a **bracketed** bind off the front of a specification.
///
/// A bind in brackets is the only way an IPv6 address can be written, because
/// a bare `::1` and the fields around it cannot be told apart.
fn split_leading_bind(spec: &str) -> Result<(Option<String>, &str), ForwardError> {
    let Some(rest) = spec.strip_prefix('[') else {
        return Ok((None, spec));
    };
    let Some(end) = rest.find(']') else {
        return Err(ForwardError::BindNotClosed {
            spec: spec.to_string(),
        });
    };
    let bind = rest[..end].trim().to_string();
    let tail = &rest[end + 1..];
    let tail = tail.strip_prefix(':').unwrap_or(tail);
    Ok((Some(bind), tail))
}

/// Splits `[bind:]port` into the bind and the port.
fn split_bind_and_port(text: &str) -> Result<(Option<String>, u16), ForwardError> {
    let (bind, rest) = split_leading_bind(text)?;
    let port = parse_port(rest.trim())?;
    Ok((bind, port))
}

/// Splits `host:hostport` into the host and the port.
fn split_target(text: &str) -> Result<(String, u16), ForwardError> {
    let Some((host, port)) = text.rsplit_once(':') else {
        return Err(ForwardError::NotATarget {
            text: text.to_string(),
        });
    };
    let host = host.trim();
    if host.is_empty() {
        return Err(ForwardError::NoTargetHost);
    }
    let port = parse_port(port.trim())?;
    Ok((host.to_string(), port))
}

/// Reads a port — a number between 1 and 65535.
fn parse_port(text: &str) -> Result<u16, ForwardError> {
    let not_a_port = || ForwardError::NotAPort {
        text: text.to_string(),
    };
    let port: u32 = text.parse().map_err(|_| not_a_port())?;
    if port == 0 || port > 65535 {
        return Err(not_a_port());
    }
    Ok(port as u16)
}

/// What happened to one forward of the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardReport {
    /// The name the tunnel has (`L-8080`).
    pub name: String,
    /// The bind the listener uses.
    pub bind: String,
    /// The port the listener binds.
    pub port: u16,
    /// The outcome — the reason when it is `Err`.
    pub outcome: Result<(), String>,
}

impl ForwardReport {
    /// The sentence a person reads.
    pub fn sentence(&self) -> String {
        match &self.outcome {
            Ok(()) => format!(
                "the forward `{}` is up — {}:{}",
                self.name, self.bind, self.port
            ),
            Err(reason) => format!("the forward `{}` is not up: {reason}", self.name),
        }
    }
}

/// The **forwards of one session**, and the thread they run on.
///
/// ## Why it is a handle and not a function
///
/// Because the forwards live **as long as the session** and not longer: the
/// session's own thread is busy pumping the terminal, so the forwards need a
/// thread of their own, and the session has to **keep** it — a handle that is
/// dropped stops the forwards.
pub struct SessionForwards {
    /// The thread that runs them.
    handle: Option<std::thread::JoinHandle<()>>,
    /// The signal the thread sends when it has **stopped**.
    stopped: Option<std::sync::mpsc::Receiver<()>>,
    /// The flag the thread watches.
    stop: Arc<AtomicBool>,
    /// What happened to each of them.
    reports: Vec<ForwardReport>,
}

impl SessionForwards {
    /// What happened to each forward.
    pub fn reports(&self) -> &[ForwardReport] {
        &self.reports
    }

    /// Whether every forward is up.
    pub fn all_up(&self) -> bool {
        self.reports.iter().all(|report| report.outcome.is_ok())
    }

    /// The reason of the first forward that is not up.
    pub fn first_failure(&self) -> Option<&str> {
        self.reports
            .iter()
            .find_map(|report| report.outcome.as_ref().err().map(String::as_str))
    }
}

impl Drop for SessionForwards {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The thread is **asked** to stop and is **waited for with a bound**.
        //
        // The wait used to be `join()`, which waits for ever: a forward whose
        // socket never answers would keep the end of the session waiting, and
        // the session's end is the person's "the connection is over". The
        // bound is the thread's own rule — it looks at the flag every 200 ms
        // — with room for a slow machine.
        let stopped = match self.stopped.take() {
            Some(stopped) => wait_for_stop(&stopped, FORWARD_STOP_TIMEOUT),
            None => true,
        };
        if let Some(handle) = self.handle.take() {
            if stopped {
                let _ = handle.join();
            }
            // A thread that did not stop in time is **detached** here: the
            // handle is dropped, and the session's end is not held by a
            // forward that will not stop.
        }
    }
}

/// How long the forwards' thread has to stop after it was asked to.
///
/// The thread looks at the flag every 200 ms, so a normal stop takes a
/// fraction of this; the bound is there for the thread that is stuck.
const FORWARD_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Waits for the thread's "I stopped" signal, within a bound.
///
/// The answer is **whether the thread said it stopped**: a thread that did
/// not answer in time is not waited for, and the session's end is not held by
/// it. The unit test below proves the bound with a thread that never stops.
fn wait_for_stop(stopped: &std::sync::mpsc::Receiver<()>, bound: std::time::Duration) -> bool {
    match stopped.recv_timeout(bound) {
        Ok(()) => true,
        // The thread is gone: its channel is closed, so it has stopped.
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => true,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => false,
    }
}

impl std::fmt::Debug for SessionForwards {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionForwards")
            .field("reports", &self.reports)
            .finish()
    }
}

/// Starts the forwards of a session and runs them until the handle is dropped.
///
/// `expose` is the person's answer to "this bind is outside the loopback":
/// without it a bind outside the loopback is **refused**, and the refusal
/// names the tunnel. The rule is the **same** one the panel's tunnels obey
/// (`tunnels add --expose`) — one rule and not two doors.
///
/// The **verifier** is the SOCKS5 proxy's door to the credential store, and it
/// is the caller's: the store's key is built from the tunnel's name, and the
/// name of a session's proxy is the session's own (there is no name of the
/// person's own for a flag's `-D`).
pub fn start(
    forwards: Vec<Forward>,
    session: &str,
    connections: Arc<HostConnections>,
    settings: &Settings,
    verifier: Arc<dyn SocksVerifier>,
    expose: bool,
) -> Result<SessionForwards, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (outbox, inbox) = std::sync::mpsc::channel::<Vec<ForwardReport>>();
    // The signal the thread sends when it has **stopped**: the drop waits for
    // it with a bound, so a thread that will not stop does not hold the end
    // of the session.
    let (stopped_tx, stopped_rx) = std::sync::mpsc::channel::<()>();
    let thread_stop = Arc::clone(&stop);
    let specs: Vec<(Forward, TunnelSpec)> = forwards
        .iter()
        .map(|forward| (forward.clone(), forward.to_spec(session)))
        .collect();
    let settings = settings.clone();
    let handle = std::thread::Builder::new()
        .name("emuterra-forwards".to_string())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = outbox.send(Vec::new());
                return;
            };
            let driver = crate::tunnel_runtime::SshTunnelDriver::new(
                Arc::clone(&connections),
                &settings,
                verifier,
            );
            let driver: Arc<dyn crate::tunnel_runtime::TunnelDriver> = driver;
            runtime.block_on(async move {
                let mut tunnels = crate::tunnel_runtime::TunnelRuntime::new(
                    &settings,
                    driver,
                    Arc::new(crate::tunnel_runtime::SystemClock),
                );
                let mut reports = Vec::new();
                for (forward, spec) in specs {
                    let name = forward.name();
                    let bind = spec.effective_bind(settings.str_or_default("tunnels.default_bind"));
                    let bind = bind.to_string();
                    let port = spec.port;
                    let outcome = match tunnels.add(spec) {
                        Ok(id) => match tunnels.start(id, expose).await {
                            Ok(()) => Ok(()),
                            Err(error) => Err(error.to_string()),
                        },
                        Err(error) => Err(error.to_string()),
                    };
                    reports.push(ForwardReport {
                        name,
                        bind,
                        port,
                        outcome,
                    });
                }
                let _ = outbox.send(reports);
                // The forwards live until the session ends: the runtime's step
                // is what the reconnect rule lives in.
                loop {
                    if thread_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    tunnels.tick().await;
                }
            });
            // The thread has stopped: the drop is told, and the drop waits
            // for this signal with a bound.
            let _ = stopped_tx.send(());
        })
        .map_err(|error| format!("the forwards' thread could not be started: {error}"))?;
    // The reports come back as soon as the forwards are **asked for** — a
    // forward that is refused is said out loud, and the session does not wait
    // for a tunnel that is up.
    let reports = inbox
        .recv_timeout(std::time::Duration::from_secs(30))
        .unwrap_or_default();
    Ok(SessionForwards {
        handle: Some(handle),
        stopped: Some(stopped_rx),
        stop,
        reports,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_spelling_is_read() {
        let forward = parse_flag(TunnelKind::Local, "8080:192.0.2.10:80", "-L").expect("read");
        assert_eq!(forward.bind, None);
        assert_eq!(forward.port, 8080);
        assert_eq!(forward.target_host.as_deref(), Some("192.0.2.10"));
        assert_eq!(forward.target_port, Some(80));
    }

    #[test]
    fn the_bind_of_the_flag_spelling_is_read() {
        let forward =
            parse_flag(TunnelKind::Local, "127.0.0.1:8080:192.0.2.10:80", "-L").expect("read");
        assert_eq!(forward.bind.as_deref(), Some("127.0.0.1"));
        assert_eq!(forward.port, 8080);
        assert_eq!(forward.target_host.as_deref(), Some("192.0.2.10"));
    }

    #[test]
    fn an_ipv6_bind_is_read() {
        let forward = parse_flag(TunnelKind::Dynamic, "[::1]:1080", "-D").expect("read");
        assert_eq!(forward.bind.as_deref(), Some("::1"));
        assert_eq!(forward.port, 1080);
        assert!(forward.target_host.is_none());
    }

    #[test]
    fn the_config_spelling_is_read() {
        let directive = ForwardDirective::in_file(
            ForwardKind::Local,
            "8080 192.0.2.10:80",
            std::path::PathBuf::from("/tmp/config"),
            12,
        );
        let forward = parse_directive(&directive).expect("read");
        assert_eq!(forward.port, 8080);
        assert_eq!(forward.target_host.as_deref(), Some("192.0.2.10"));
        assert_eq!(forward.target_port, Some(80));
    }

    #[test]
    fn a_bad_port_is_refused_with_a_sentence() {
        let error = parse_flag(TunnelKind::Local, "eighty:192.0.2.10:80", "-L")
            .expect_err("the port is not a number");
        assert!(error.to_string().contains("port"), "{error}");
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    /// The thread that will not stop is **not** waited for.
    ///
    /// The wait the drop does is bounded, and the bound is what keeps the end
    /// of a session from being held by a forward that will not stop.
    #[test]
    fn a_thread_that_will_not_stop_is_not_waited_for() {
        let (sender, receiver) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(30));
            let _ = sender.send(());
        });
        let started = std::time::Instant::now();
        let stopped = wait_for_stop(&receiver, std::time::Duration::from_millis(50));
        assert!(
            !stopped,
            "a thread that did not answer in time is not stopped"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the wait is bounded: {:?}",
            started.elapsed()
        );
        // The thread is detached: it sleeps and ends on its own.
        drop(thread);
    }

    /// A thread that says it stopped **is** waited for.
    #[test]
    fn a_thread_that_says_it_stopped_is_stopped() {
        let (sender, receiver) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            let _ = sender.send(());
        });
        assert!(
            wait_for_stop(&receiver, std::time::Duration::from_secs(5)),
            "the thread said it stopped"
        );
        let _ = thread.join();
    }
}
