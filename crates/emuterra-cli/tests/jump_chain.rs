//! The **jump host**, walked for real.
//!
//! ## What is measured here
//!
//! The `ProxyJump` chain is not a picture of a flag: two fixture servers on
//! the loopback, a real key exchange on the jump host, a real
//! `direct-tcpip` channel on it, and the **target's** bytes travelling
//! **through** that channel.
//!
//! 1. **The config's `ProxyJump`** — the target's own block names the hop,
//!    and the session reaches the target through it.
//! 2. **The command line's `-J`** — the hop is named on the command line and
//!    the session reaches the target through it.
//! 3. **A command through the hop** — `emt ssh -J jump target -- CMD`
//!    runs the command on the far side of the chain.
//! 4. **`emt exec -J`** — the same, through the other command.
//! 5. **`emt run -J`** — the parallel runner walks the chain the command
//!    line named, and not only the one the configuration names.
//!
//! Every address is the loopback and every host name is an alias of the
//! fixture's own configuration. **No real host is contacted.**
//!
//! ## The fixture
//!
//! The servers are the in-process `russh::server` of `emuterra-sshcore`'s
//! `test-support` feature. The jump host's `direct-tcpip` is the **real**
//! forwarding: the fixture opens a TCP connection to the address the client
//! asked for and copies the bytes both ways — so the target is dialled
//! **through** the hop and not beside it.

#![cfg(feature = "trust")]

use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_cli::cmd_exec;
use emuterra_cli::cmd_run;
use emuterra_cli::cmd_ssh::{self, Input, Screen, Seams, SshArgs};
use emuterra_cli::Ctx;
use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, UnknownDecision, UnknownRequest,
};
use emuterra_secrets::MemoryStore;
use emuterra_sshcore::test_support::{
    ed25519_key, public_key_line, spawn, write_private_key, ServerOptions, TestServerHandle,
};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias of the **jump host** in the fixture's configuration.
const JUMP: &str = "jump";
/// The alias of the **target** in the fixture's configuration.
const TARGET: &str = "target";

/// What the target's shell says — the greeting that has to arrive.
const GREETING: &str = "hello from the target";
/// What the target's `exec` answers.
const ANSWER: &str = "the command ran on the target";

/// The chain: the jump host, the target and the files a client needs.
struct Chain {
    /// The runtime that serves the servers.
    _runtime: Runtime,
    /// The jump host's handle.
    jump: TestServerHandle,
    /// The target's handle.
    target: TestServerHandle,
    /// The target's port — the port the hop is asked to forward to.
    target_port: u16,
    /// The configuration the client reads.
    config: PathBuf,
    /// The directory the files are in.
    dir: PathBuf,
    /// Removes the directory when the fixture is dropped.
    _guard: tempfile::TempDir,
}

impl Chain {
    /// The context the commands run with.
    fn ctx(&self) -> Ctx {
        let settings_path = self.dir.join("settings.toml");
        std::fs::write(&settings_path, "").expect("the settings are written");
        Ctx {
            ssh_config: Some(self.config.clone()),
            settings_path: Some(settings_path),
            ..Ctx::default()
        }
    }
}

/// The configuration of the fixture: the hop and the target.
///
/// The target's block names the hop in the **`with_proxy_jump`** variant only
/// — the other one leaves it to the command line's `-J`.
fn a_chain(with_proxy_jump: bool) -> Chain {
    let runtime = Runtime::new().expect("a runtime");
    let jump_listener = runtime
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .expect("the listener of the jump host is bound");
    let jump_port = jump_listener.local_addr().expect("the address").port();
    let target_listener = runtime
        .block_on(TcpListener::bind(("127.0.0.1", 0)))
        .expect("the listener of the target is bound");
    let target_port = target_listener.local_addr().expect("the address").port();

    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let guard = tempfile::Builder::new()
        .prefix("emuterra-jump-")
        .tempdir()
        .expect("the directory of the test");
    let dir = guard.path().to_path_buf();

    // The **identity** the client offers, and the **known hosts** that hold
    // the key of both servers — the same key on both, so the trust store has
    // one entry per port.
    let identity = dir.join("id_ed25519");
    write_private_key(&identity, &client_key).expect("the identity is written");
    let host_line = public_key_line(&host_key).expect("the host key's line");
    let known_hosts = dir.join("known_hosts");
    std::fs::write(
        &known_hosts,
        format!("[127.0.0.1]:{jump_port} {host_line}\n[127.0.0.1]:{target_port} {host_line}\n"),
    )
    .expect("the known hosts are written");

    let identity_line = identity.to_string_lossy().replace('\\', "/");
    let known_line = known_hosts.to_string_lossy().replace('\\', "/");
    let mut config = format!(
        "# A chain on the loopback. 127.0.0.1 only.\n\
         Host {JUMP}\n\
         \x20   HostName 127.0.0.1\n\
         \x20   Port {jump_port}\n\
         \x20   User tester\n\
         \x20   StrictHostKeyChecking ask\n\
         \x20   UserKnownHostsFile {known_line}\n\
         \x20   IdentityFile {identity_line}\n\
         \x20   IdentitiesOnly yes\n\
         \x20   PreferredAuthentications publickey\n\
         Host {TARGET}\n\
         \x20   HostName 127.0.0.1\n\
         \x20   Port {target_port}\n\
         \x20   User tester\n\
         \x20   StrictHostKeyChecking ask\n\
         \x20   UserKnownHostsFile {known_line}\n\
         \x20   IdentityFile {identity_line}\n\
         \x20   IdentitiesOnly yes\n\
         \x20   PreferredAuthentications publickey\n"
    );
    if with_proxy_jump {
        config.push_str(&format!("\x20   ProxyJump {JUMP}\n"));
    }
    let config_path = dir.join("ssh_config");
    std::fs::write(&config_path, config).expect("the configuration is written");

    // The **jump host**: it accepts the client's key and says nothing — its
    // work is the forwarding.
    let jump_options = ServerOptions {
        host_key: host_key.clone(),
        authorized_keys: vec![client_key.public_key().clone()],
        ..ServerOptions::default()
    };
    let jump = runtime.block_on(spawn(jump_options, jump_listener));

    // The **target**: the same key, and a shell that greets and ends.
    let target_options = ServerOptions {
        host_key,
        authorized_keys: vec![client_key.public_key().clone()],
        greeting: Some(format!("{GREETING}\n")),
        shell_exits_with: Some("bye\n".to_string()),
        exec_reply: Some(format!("{ANSWER}\n")),
        ..ServerOptions::default()
    };
    let target = runtime.block_on(spawn(target_options, target_listener));

    Chain {
        _runtime: runtime,
        jump,
        target,
        target_port,
        config: config_path,
        dir,
        _guard: guard,
    }
}

/// A decider that **accepts** every host key.
struct Accepting;

impl HostKeyDecider for Accepting {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::ConnectOnce
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::ConnectAnyway
    }
}

/// An input that waits for the bytes **the test** sends, and ends when the
/// test drops the sender.
struct ChannelInput {
    receiver: Receiver<Vec<u8>>,
    /// Whether that place is a **terminal** — it is, in the session's test.
    terminal: bool,
}

impl Input for ChannelInput {
    fn is_terminal(&self) -> bool {
        self.terminal
    }

    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.receiver.recv() {
            Ok(bytes) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                Ok(n)
            }
            Err(_) => Ok(0),
        }
    }
}

/// An input that is **over** at once — the command's input.
struct NoInput;

impl Input for NoInput {
    fn is_terminal(&self) -> bool {
        false
    }

    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

/// The terminal's size — a fact **the test** changes.
struct FakeScreen;

impl Screen for FakeScreen {
    fn size(&mut self) -> Option<(u16, u16)> {
        Some((80, 24))
    }

    fn changed(&mut self) -> Option<(u16, u16)> {
        None
    }
}

/// A **sink** that keeps what was written to it.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the sink")).into_owned()
    }
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the sink").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The seams of a test.
fn seams(input: Box<dyn Input>) -> (Seams, Sink) {
    let output = Sink::default();
    (
        Seams {
            store: Arc::new(MemoryStore::new()),
            decider: Arc::new(Accepting),
            password_input: Arc::new(Mutex::new(Box::new(std::io::empty()))),
            password_input_is_terminal: true,
            notes: Arc::new(Mutex::new(|_line: String| {})),
            input,
            screen: Box::new(FakeScreen),
            output: Box::new(output.clone()),
            record: None,
        },
        output,
    )
}

/// Waits until `what` is true, and fails rather than hanging the test.
fn wait_until(what: impl Fn() -> bool, within: Duration, what_is: &str) {
    let deadline = std::time::Instant::now() + within;
    while std::time::Instant::now() < deadline {
        if what() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{what_is} did not happen within {within:?}");
}

// ---------------------------------------------------------------------------
// 1. The session
// ---------------------------------------------------------------------------

/// The **config's** `ProxyJump`: the session reaches the target through the
/// hop, and the hop's forwarding is what carried it.
#[test]
fn a_session_through_the_configs_jump_host_reaches_the_target() {
    let chain = a_chain(true);
    let (sender, receiver) = mpsc::channel();
    let (mut seams, output) = seams(Box::new(ChannelInput {
        receiver,
        terminal: true,
    }));
    let args = SshArgs {
        host: TARGET.to_string(),
        ..SshArgs::default()
    };

    let result = cmd_ssh::session_with(&chain.ctx(), &args, &mut seams);
    assert_eq!(result.code, 0, "the session ended: {}", result.message);

    assert!(
        output.text().contains(GREETING),
        "the target's greeting must arrive through the hop: {:?}",
        output.text()
    );
    assert!(
        chain.jump.connections() >= 1,
        "the hop must have been dialled"
    );
    assert!(
        chain.target.connections() >= 1,
        "the target must have been dialled **through** the hop"
    );
    // The hop was asked to forward to the **target's** port — the claim that
    // the bytes really travelled through it.
    let forwarded = chain.jump.direct_tcpip_requests();
    assert!(
        forwarded
            .iter()
            .any(|request| request.port == u32::from(chain.target_port)),
        "the hop must have forwarded to the target's port: {forwarded:?}"
    );
    drop(sender);
}

/// The **command line's** `-J`: the hop is named on the command line, and the
/// session reaches the target through it.
#[test]
fn a_session_through_the_command_lines_jump_host_reaches_the_target() {
    let chain = a_chain(false);
    let (sender, receiver) = mpsc::channel();
    let (mut seams, output) = seams(Box::new(ChannelInput {
        receiver,
        terminal: true,
    }));
    let args = SshArgs {
        host: TARGET.to_string(),
        jump_host: Some(JUMP.to_string()),
        ..SshArgs::default()
    };

    let result = cmd_ssh::session_with(&chain.ctx(), &args, &mut seams);
    assert_eq!(result.code, 0, "the session ended: {}", result.message);

    assert!(
        output.text().contains(GREETING),
        "the target's greeting must arrive through the hop: {:?}",
        output.text()
    );
    assert!(
        chain.jump.connections() >= 1,
        "the hop must have been dialled"
    );
    assert!(
        chain.target.connections() >= 1,
        "the target must have been dialled **through** the hop"
    );
    drop(sender);
}

// ---------------------------------------------------------------------------
// 2. The command
// ---------------------------------------------------------------------------

/// A **command** through the hop: the command runs on the far side of the
/// chain, and its answer comes back through it.
#[test]
fn a_command_through_a_jump_host_runs_on_the_target() {
    let chain = a_chain(false);
    let (mut seams, output) = seams(Box::new(NoInput));
    let args = SshArgs {
        host: TARGET.to_string(),
        jump_host: Some(JUMP.to_string()),
        command: vec!["echo".to_string(), "hello".to_string()],
        ..SshArgs::default()
    };

    let result = cmd_ssh::session_with(&chain.ctx(), &args, &mut seams);
    assert_eq!(result.code, 0, "the command ended: {}", result.message);

    assert!(
        output.text().contains(ANSWER),
        "the target's answer must arrive through the hop: {:?}",
        output.text()
    );
    assert!(
        chain.jump.connections() >= 1,
        "the hop must have been dialled"
    );
    assert!(
        chain.target.connections() >= 1,
        "the target must have been dialled **through** the hop"
    );
}

/// `emt exec -J`: the same chain, through the other command.
#[test]
fn the_exec_command_through_a_jump_host_runs_on_the_target() {
    let chain = a_chain(false);
    let args = cmd_exec::ExecArgs {
        host: TARGET.to_string(),
        jump_host: Some(JUMP.to_string()),
        command: vec!["echo".to_string(), "hello".to_string()],
        ..cmd_exec::ExecArgs::default()
    };
    let mut input: &[u8] = b"";
    let mut seams = cmd_exec::Seams {
        store: Arc::new(MemoryStore::new()),
        input: &mut input,
        stdin_is_terminal: false,
        decider: Arc::new(Accepting),
    };

    let result = cmd_exec::output_with(&chain.ctx(), &args, &mut seams);
    assert_eq!(result.code, 0, "the command ended: {:?}", result.stderr);
    let stdout = String::from_utf8_lossy(&result.stdout).into_owned();
    assert!(
        stdout.contains(ANSWER),
        "the target's answer must arrive through the hop: {stdout:?}"
    );
    assert!(
        chain.jump.connections() >= 1,
        "the hop must have been dialled"
    );
    assert!(
        chain.target.connections() >= 1,
        "the target must have been dialled **through** the hop"
    );
}

/// `emt run **-J**`: the hop is named on the **command line**, and every
/// host of the run is reached **through** it.
///
/// The claim is the flag and not only the configuration: `a_chain(false)` names
/// **no** `ProxyJump` anywhere, so the only way the hop gets dialled is the
/// directive `-J` puts on the command line. The runner resolves it through the
/// core's **one** `prepare_target` and dials it through the core's **one**
/// chain loop — the same two doors `emt exec -J` walks.
#[test]
fn a_run_through_the_command_lines_jump_host_reaches_the_target() {
    let chain = a_chain(false);
    let args = cmd_run::RunArgs {
        aliases: vec![TARGET.to_string()],
        jump_host: Some(JUMP.to_string()),
        command: vec!["cat".to_string()],
        ..cmd_run::RunArgs::default()
    };
    let seams = cmd_run::Seams {
        store: Arc::new(MemoryStore::new()),
    };

    let result = cmd_run::output_with(&chain.ctx(), &args, &seams);
    assert_eq!(
        result.code, 0,
        "the run ended: {}\n{}",
        result.stdout, result.stderr
    );
    assert!(
        result.stdout.contains(ANSWER),
        "the target's answer must arrive through the hop: {:?}",
        result.stdout
    );
    assert!(
        chain.jump.connections() >= 1,
        "the hop must have been dialled"
    );
    assert!(
        chain.target.connections() >= 1,
        "the target must have been dialled **through** the hop"
    );
    let forwarded = chain.jump.direct_tcpip_requests();
    assert!(
        forwarded
            .iter()
            .any(|request| request.port == u32::from(chain.target_port)),
        "the hop must have forwarded to the target's port: {forwarded:?}"
    );
}

/// The command line's `-J` **replaces** the configuration's `ProxyJump`: the
/// directive layer is one layer, and the pair it carries wins over the file's.
///
/// `a_chain(true)` names the fixture's hop in the target's own block, so a run
/// that honoured the file would reach the target and say so. Here the command
/// line names a hop **nothing listens on** — a port of the loopback the
/// listener was dropped from — and the run must fail on **that** hop: neither
/// the target nor the configuration's own hop is ever dialled.
#[test]
fn the_command_lines_jump_host_replaces_the_configs_one() {
    let chain = a_chain(true);

    // A port of the loopback with **nobody** behind it: bind, read the number,
    // drop the listener.
    let closed = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
        listener
            .local_addr()
            .expect("the address of the closed port")
            .port()
    };

    let args = cmd_run::RunArgs {
        aliases: vec![TARGET.to_string()],
        jump_host: Some(format!("127.0.0.1:{closed}")),
        command: vec!["cat".to_string()],
        ..cmd_run::RunArgs::default()
    };
    let seams = cmd_run::Seams {
        store: Arc::new(MemoryStore::new()),
    };

    let result = cmd_run::output_with(&chain.ctx(), &args, &seams);
    assert_eq!(result.code, 1, "the row failed: {}", result.stderr);
    assert!(
        !result.stdout.contains(ANSWER),
        "nothing reached the target through the file's hop: {:?}",
        result.stdout
    );
    assert_eq!(
        chain.target.connections(),
        0,
        "the target is never dialled when the hop the command line named is not there"
    );
    assert_eq!(
        chain.jump.connections(),
        0,
        "the hop of the configuration is **replaced**, so it is never dialled"
    );
    let reason = format!("{}{}", result.stdout, result.stderr);
    assert!(
        reason.contains("hop"),
        "the row says which hop it dialled and could not reach: {reason:?}"
    );
}

/// The **empty** hop is a usage fault (exit `2`), and it is one before the
/// selection is read: `-J ""` names no host, and a run must not dial forty-five
/// hosts to find that out.
#[test]
fn an_empty_jump_host_is_a_usage_fault() {
    let chain = a_chain(false);
    let args = cmd_run::RunArgs {
        aliases: vec![TARGET.to_string()],
        jump_host: Some("  ".to_string()),
        command: vec!["cat".to_string()],
        ..cmd_run::RunArgs::default()
    };
    let seams = cmd_run::Seams {
        store: Arc::new(MemoryStore::new()),
    };

    let result = cmd_run::output_with(&chain.ctx(), &args, &seams);
    assert_eq!(result.code, 2, "the flag is refused: {}", result.stderr);
    assert!(
        result.stderr.contains("the jump host may not be empty"),
        "the fault names the rule: {:?}",
        result.stderr
    );
    assert_eq!(chain.jump.connections(), 0, "a refused flag dials nothing");
}
#[test]
fn the_hop_is_asked_for_the_targets_port() {
    let chain = a_chain(true);
    let (sender, receiver) = mpsc::channel();
    let (mut seams, _output) = seams(Box::new(ChannelInput {
        receiver,
        terminal: true,
    }));
    let args = SshArgs {
        host: TARGET.to_string(),
        ..SshArgs::default()
    };
    let _ = cmd_ssh::session_with(&chain.ctx(), &args, &mut seams);
    drop(sender);

    wait_until(
        || !chain.jump.direct_tcpip_requests().is_empty(),
        Duration::from_secs(30),
        "the hop's forwarding",
    );
    let forwarded = chain.jump.direct_tcpip_requests();
    assert_eq!(
        forwarded[0].port,
        u32::from(chain.target_port),
        "the hop forwarded to the target's port"
    );
    assert_eq!(
        forwarded[0].host, "127.0.0.1",
        "the hop forwarded to the loopback"
    );
}

// ---------------------------------------------------------------------------
// 5. The parallel run
// ---------------------------------------------------------------------------

/// `emt run` reaches a target **through** the hop.
///
/// The run is a **parallel** run: the runner owns one runtime for the whole
/// run and asks nobody, and a host behind a jump host used to be **refused**
/// — "a parallel run connects directly". Now the chain is opened on the
/// runner's own runtime, every hop with its own trust decision and its own
/// credential, and the command runs on the far side of it.
#[test]
fn a_run_reaches_the_target_through_the_jump_host() {
    let chain = a_chain(true);
    let args = cmd_run::RunArgs {
        aliases: vec![TARGET.to_string()],
        command: vec!["cat".to_string()],
        ..cmd_run::RunArgs::default()
    };
    let seams = cmd_run::Seams {
        store: Arc::new(MemoryStore::new()),
    };

    let result = cmd_run::output_with(&chain.ctx(), &args, &seams);
    assert_eq!(
        result.code, 0,
        "the run ended: {}\n{}",
        result.stdout, result.stderr
    );
    assert!(
        result.stdout.contains(ANSWER),
        "the target's answer must arrive through the hop: {:?}",
        result.stdout
    );
    assert!(
        chain.jump.connections() >= 1,
        "the hop must have been dialled"
    );
    assert!(
        chain.target.connections() >= 1,
        "the target must have been dialled **through** the hop"
    );
    let forwarded = chain.jump.direct_tcpip_requests();
    assert!(
        forwarded
            .iter()
            .any(|request| request.port == u32::from(chain.target_port)),
        "the hop must have forwarded to the target's port: {forwarded:?}"
    );
}
