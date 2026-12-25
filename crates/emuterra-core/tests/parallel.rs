//! The **SSH runner** of a parallel run — end to end over the loopback.
//!
//! Six claims, and each one is a different instrument:
//!
//! 1. **Five hosts run and report their exit codes.** Five aliases on **one**
//!    port, five commands, five exit codes — the exit status is the server's
//!    own, not the runner's guess.
//! 2. **A host without a saved password fails its row and asks nobody.** The
//!    provider's password source **panics** if it is asked, so a runner that
//!    fell back to the window's asking provider would take the test down.
//! 3. **An unknown host key fails its row.** The row names the command that
//!    fixes it, and the server sees **no** authentication attempt — the
//!    refusal is before the dial's other half.
//! 4. **A refused connection is one error row.** One host, one row, one kind.
//! 5. **A cancelled task closes the channel, and the server sees it.** The
//!    remote command is **not** killed: the connection goes, the command stays.
//! 6. **Forty-five hosts use one runtime.** The thread count of the process
//!    before and after, read from `/proc/self/task`.
//!
//! No real host, no real address: the server is the in-process `russh`
//! fixture, and every name is an example name (`web-1`, `db-1`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::parallel::{NonInteractiveProvider, RunProvider, RunSeams, SshRunner};
use emuterra_core::password::SessionCache;
use emuterra_parallel::{CancelSignal, HostFacts, OutputSink, RunErrorKind, Target, TaskRequest};
use emuterra_secrets::MemoryStore;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_private_key, ServerOptions};
use emuterra_sshcore::{
    AcceptAnyHostKey, BoxFuture, HostKeyEntry, PasswordRequest, PasswordResponse, PasswordSource,
    Secret,
};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The user every alias of the fixture connects as.
const USER: &str = "tester";

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-t19-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones
/// Windows accepts too — this test runs on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// An ephemeral port that is then given up, so the server and the config can
/// agree on **one** port.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while a previous server's socket is still closing.
fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => return listener,
                Err(error) if attempt == 99 => {
                    panic!("127.0.0.1:{port} never became free: {error}")
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

/// The sink of a test: the two streams, apart.
#[derive(Default)]
struct Collect {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl OutputSink for Collect {
    fn stdout(&mut self, bytes: &[u8]) {
        self.stdout.extend_from_slice(bytes);
    }

    fn stderr(&mut self, bytes: &[u8]) {
        self.stderr.extend_from_slice(bytes);
    }
}

/// A cancel signal that never fires.
struct Never;

impl CancelSignal for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A cancel signal that fires after a while.
struct CancelAfter {
    at: Instant,
}

impl CancelAfter {
    fn after(wait: Duration) -> Self {
        Self {
            at: Instant::now() + wait,
        }
    }
}

impl CancelSignal for CancelAfter {
    fn is_cancelled(&self) -> bool {
        Instant::now() >= self.at
    }
}

/// The task of one host.
fn task(alias: &str, command: &str) -> TaskRequest {
    TaskRequest {
        target: Target {
            facts: HostFacts {
                alias: alias.to_string(),
                user: USER.to_string(),
                group: String::new(),
                port: String::new(),
                hostname: "127.0.0.1".to_string(),
                tags: Vec::new(),
            },
        },
        command: command.to_string(),
        missing_tokens: Vec::new(),
    }
}

/// The config with `aliases`, every one of them on the same port.
///
/// The names are fictional example names (`web-1`, `db-1`), and
/// the address is the loopback.
fn write_config(
    dir: &TempDir,
    aliases: &[&str],
    port: u16,
    identity: Option<&Path>,
    known_hosts: &Path,
) -> PathBuf {
    let config = dir.path("config");
    let mut text = String::new();
    for alias in aliases {
        text.push_str(&format!(
            "Host {alias}\n    HostName 127.0.0.1\n    Port {port}\n    User {USER}\n    \
             UserKnownHostsFile {known_hosts}\n    StrictHostKeyChecking yes\n",
            known_hosts = config_value(known_hosts),
        ));
        if let Some(identity) = identity {
            text.push_str(&format!("    IdentityFile {}\n", config_value(identity)));
        }
        text.push('\n');
    }
    fs::write(&config, text).expect("the config is written");
    config
}

/// The host key of the fixture, written into the store.
///
/// The store is **empty** when the test wants an unknown key, and this is the
/// other half: a key that is there, so the trust decision passes.
fn record_the_host_key(dir: &TempDir, port: u16, key: &emuterra_sshcore::PublicKey) -> PathBuf {
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let mut store = KnownHosts::load(std::slice::from_ref(&known_hosts)).expect("the store reads");
    store
        .append(
            &known_hosts,
            "127.0.0.1",
            port,
            &HostKeyEntry::new(key.clone()),
            false,
        )
        .expect("the key is recorded");
    known_hosts
}

/// The provider the product uses: the store, the cache and nobody.
fn the_provider() -> Arc<NonInteractiveProvider> {
    Arc::new(NonInteractiveProvider::new(
        Arc::new(MemoryStore::new()),
        Arc::new(SessionCache::new(Duration::from_secs(300))),
        true,
    ))
}

/// The runner over a config and a provider.
fn the_runner(config: &Path, provider: Arc<dyn RunProvider>) -> SshRunner {
    SshRunner::over_config(config, provider).expect("the runner is built")
}

// ---------------------------------------------------------------------------
// 1. Five hosts, five exit codes
// ---------------------------------------------------------------------------

#[test]
fn five_hosts_run_and_report_their_exit_codes() {
    // The fixture's shell mode runs a real `/bin/sh`, and there is no
    // `/bin/sh` on Windows: the test says so instead of pretending.
    if !cfg!(unix) {
        eprintln!("skipped: the fixture's shell mode needs /bin/sh");
        return;
    }
    let dir = TempDir::new("five");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let host_key = ed25519_key();
    let known_hosts = record_the_host_key(&dir, port, &host_key.public_key().clone());

    let aliases = ["web-1", "web-2", "db-1", "db-2", "cache-1"];
    let config = write_config(&dir, &aliases, port, Some(&identity), &known_hosts);

    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            shell_home: Some(dir.path("home")),
            ..Default::default()
        },
        bind(&runtime, port),
    ));
    fs::create_dir_all(dir.path("home")).expect("the home of the commands");

    let runner = the_runner(&config, the_provider());
    let mut sink = Collect::default();
    for (index, alias) in aliases.iter().enumerate() {
        let code = index as u32;
        let result = runner.run_blocking(task(alias, &format!("exit {code}")), &mut sink, &Never);
        let code = result.unwrap_or_else(|error| panic!("{alias} must run: {error}"));
        assert_eq!(
            code, index as u32,
            "{alias} must report the exit code of its own command"
        );
    }

    assert_eq!(
        server.execs(),
        aliases
            .iter()
            .enumerate()
            .map(|(index, _)| format!("exit {}", index))
            .collect::<Vec<String>>(),
        "every alias must have run its own command"
    );
}

// ---------------------------------------------------------------------------
// 2. A host without a saved password fails its row and asks nobody
// ---------------------------------------------------------------------------

/// A provider whose password source **panics** when it is asked.
///
/// The panic is the instrument: a runner that handed this source to the engine
/// would ask it, and the ask would have been a question to a **person** —
/// which a parallel run must never do.
struct PanicsWhenAsked {
    /// The credential of the host — `None` means there is none.
    credential: Option<Secret>,
}

impl RunProvider for PanicsWhenAsked {
    fn credential(&self, _resolved: &ResolvedHost) -> Option<Secret> {
        self.credential.clone()
    }

    fn seams(&self, _resolved: &ResolvedHost) -> RunSeams {
        RunSeams {
            host_key: Arc::new(AcceptAnyHostKey),
            passwords: Box::new(PanicsIfAsked),
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: emuterra_sshcore::AddKeysPolicy::No,
        }
    }
}

/// The password source that must never be asked.
struct PanicsIfAsked;

impl PasswordSource for PanicsIfAsked {
    fn request(&mut self, _request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        panic!("a parallel run must never ask anybody for a password");
    }
}

#[test]
fn a_host_without_a_saved_password_fails_its_row_and_asks_nobody() {
    let dir = TempDir::new("nopassword");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let host_key = ed25519_key();
    let known_hosts = record_the_host_key(&dir, port, &host_key.public_key().clone());
    let config = write_config(&dir, &["web-1"], port, None, &known_hosts);

    // The server wants a password and there is no key it accepts.
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            password: Some("secret".to_string()),
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let runner = the_runner(&config, Arc::new(PanicsWhenAsked { credential: None }));
    let mut sink = Collect::default();
    let error = runner
        .run_blocking(task("web-1", "true"), &mut sink, &Never)
        .expect_err("a host without a saved password cannot run");

    assert_eq!(
        error.kind,
        RunErrorKind::MissingCredential,
        "the row must say that the credential is missing, not that the host failed: {error}"
    );
    assert!(
        error.message.contains("emt secret set web-1"),
        "the row must name the command that fixes it: {error}"
    );
    assert!(
        server.connections() >= 1,
        "the server must have been reached — a run that never dialled would prove nothing"
    );
}

// ---------------------------------------------------------------------------
// 3. An unknown host key fails its row
// ---------------------------------------------------------------------------

#[test]
fn an_unknown_host_key_fails_its_row() {
    let dir = TempDir::new("hostkey");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let host_key = ed25519_key();
    // The store is **empty**: nobody has recorded this host.
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let config = write_config(&dir, &["web-1"], port, Some(&identity), &known_hosts);

    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let runner = the_runner(&config, the_provider());
    let mut sink = Collect::default();
    let error = runner
        .run_blocking(task("web-1", "true"), &mut sink, &Never)
        .expect_err("an unknown host key cannot run");

    assert_eq!(
        error.kind,
        RunErrorKind::HostKey,
        "the row must say that the host key is the problem: {error}"
    );
    assert!(
        error.message.contains("emt known-hosts add web-1"),
        "the row must name the command that fixes it: {error}"
    );
    assert_eq!(
        server.attempts(),
        0,
        "the refusal must come **before** the authentication — {} attempt(s) reached \
         the server",
        server.attempts()
    );
}

// ---------------------------------------------------------------------------
// 4. A refused connection is one error row
// ---------------------------------------------------------------------------

#[test]
fn a_refused_connection_is_one_error_row() {
    let dir = TempDir::new("refused");
    let port = a_free_port();
    let host_key = ed25519_key();
    let known_hosts = record_the_host_key(&dir, port, &host_key.public_key().clone());
    let config = write_config(&dir, &["web-1"], port, None, &known_hosts);

    // **Nothing** listens on that port: the connect is refused.
    let runner = the_runner(&config, the_provider());
    let mut sink = Collect::default();
    let error = runner
        .run_blocking(task("web-1", "true"), &mut sink, &Never)
        .expect_err("a host that is not there cannot run");

    assert_eq!(
        error.kind,
        RunErrorKind::Connection,
        "the row must say that the host could not be reached: {error}"
    );
    assert!(
        error.message.contains("web-1"),
        "the row must name the host: {error}"
    );
}

// ---------------------------------------------------------------------------
// 5. A cancelled task closes the channel, and the server sees it
// ---------------------------------------------------------------------------

#[test]
fn a_timeout_closes_the_channel_and_the_server_sees_the_close() {
    if !cfg!(unix) {
        eprintln!("skipped: the fixture's shell mode needs /bin/sh");
        return;
    }
    let dir = TempDir::new("timeout");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let host_key = ed25519_key();
    let known_hosts = record_the_host_key(&dir, port, &host_key.public_key().clone());
    let config = write_config(&dir, &["web-1"], port, Some(&identity), &known_hosts);

    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            // The server answers the command and **keeps the channel open**:
            // the client is then the only one who can close it, and the
            // server's own loop is free to see the close.
            exec_reply: Some("ok".to_string()),
            exec_keeps_the_channel_open: true,
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let runner = the_runner(&config, the_provider());
    let mut sink = Collect::default();
    // The command is still running when the task is cancelled.
    let cancel = CancelAfter::after(Duration::from_millis(300));
    let error = runner
        .run_blocking(task("web-1", "sleep 30"), &mut sink, &cancel)
        .expect_err("a cancelled task is not a finished task");
    assert!(
        error.message.contains("cancelled"),
        "the row must say that the task was cancelled: {error}"
    );

    // The server must **see** the close: the client closed the channel.
    let deadline = Instant::now() + Duration::from_secs(10);
    while server.closed_channels().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !server.closed_channels().is_empty(),
        "the server must see the channel close — the client is the only one that can \
         send it"
    );
}

// ---------------------------------------------------------------------------
// 6. Forty-five hosts, one runtime
// ---------------------------------------------------------------------------

/// How many threads this process has — the number `/proc/self/task` holds.
#[cfg(target_os = "linux")]
fn thread_count() -> usize {
    std::fs::read_dir("/proc/self/task")
        .map(|entries| entries.count())
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn thread_count() -> usize {
    0
}

#[test]
fn forty_five_hosts_use_one_runtime() {
    if !cfg!(target_os = "linux") {
        eprintln!("skipped: the thread count is read from /proc/self/task");
        return;
    }
    let dir = TempDir::new("fortyfive");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let host_key = ed25519_key();
    let known_hosts = record_the_host_key(&dir, port, &host_key.public_key().clone());

    let aliases: Vec<String> = (1..=45).map(|index| format!("web-{index}")).collect();
    let borrowed: Vec<&str> = aliases.iter().map(String::as_str).collect();
    let config = write_config(&dir, &borrowed, port, Some(&identity), &known_hosts);

    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            exec_reply: Some("ok".to_string()),
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    // The runner is built **before** the measurement: its runtime's workers
    // exist from the start, and the claim is that the **hosts** do not add
    // threads of their own.
    let runner = the_runner(&config, the_provider());
    let before = thread_count();

    let mut sink = Collect::default();
    for alias in &aliases {
        let code = runner
            .run_blocking(task(alias, "true"), &mut sink, &Never)
            .unwrap_or_else(|error| panic!("{alias} must run: {error}"));
        assert_eq!(code, 0, "{alias} must report the exit code of its command");
    }

    let after = thread_count();
    let grown = after.saturating_sub(before);
    assert!(
        grown < 16,
        "45 hosts must not add a thread each — the runner owns **one** runtime, and \
         the thread count grew by {grown} ({before} → {after})"
    );
    assert_eq!(
        server.connections(),
        45,
        "every alias must have connected — a run that skipped a host would prove \
         nothing about the others"
    );
}

// ---------------------------------------------------------------------------
// 7. The shared answers of a run
//    ---------------------------------------------------------------------------

/// **The window and the command line build the same provider.**
///
/// The window does not have a provider of its own: `emt run` already
/// built one, and two answers to "how does a run reach a host" would be a run
/// that behaves differently depending on which front-end started it. This
/// test reads the **shared** builder — the store, the session cache and
/// **nobody** — and says what it answers.
#[test]
fn the_shared_provider_answers_from_the_store_and_asks_nobody() {
    let dir = TempDir::new("shared-provider");
    let config = dir.path("ssh_config");
    fs::write(
        &config,
        "Host web-1\n  HostName web-1.example.com\n  User deploy\n",
    )
    .expect("the config is written");
    let host = emuterra_core::connect::resolve_alias("web-1", &config);

    let store = Arc::new(MemoryStore::new());
    let settings = emuterra_session::Settings::default();
    let provider = emuterra_core::parallel::run_provider(
        store.clone(),
        Arc::new(SessionCache::new(Duration::from_secs(300))),
        &settings,
    );

    // Nobody saved a password: there is **no** credential.
    assert!(
        provider.credential(&host).is_none(),
        "a host without a saved password has no credential"
    );

    // The store has one: the credential is the **value**, and the answer is
    // the value the store holds.
    let key = emuterra_secrets::SecretKey::ssh(&host.hostname, host.port, &host.user);
    emuterra_secrets::SecretStore::set(
        store.as_ref(),
        &key,
        &emuterra_secrets::Secret::new("a-saved-password"),
    )
    .expect("the secret is stored");
    let credential = provider
        .credential(&host)
        .expect("the stored credential is the answer");
    assert_eq!(credential.expose(), "a-saved-password");
}

/// **The weak algorithms of a run are the run's decision.**
#[test]
fn the_weak_algorithms_of_a_run_are_the_runs_decision() {
    let mut settings = emuterra_session::Settings::default();

    // The schema's own default is `auto`, and a run's `auto` is **off**.
    assert!(
        !emuterra_core::parallel::run_legacy_allowed(&settings),
        "a run's `auto` is off — no host of a run asks for the weak algorithms"
    );

    settings
        .set("ssh.legacy_algorithms", "always")
        .expect("the setting is set");
    assert!(
        emuterra_core::parallel::run_legacy_allowed(&settings),
        "`always` turns the weak algorithms on for every host of the run"
    );

    settings
        .set("ssh.legacy_algorithms", "off")
        .expect("the setting is set");
    assert!(
        !emuterra_core::parallel::run_legacy_allowed(&settings),
        "`off` turns them off, whatever else the settings say"
    );
}

// ---------------------------------------------------------------------------
// 7. A host behind a jump host
// ---------------------------------------------------------------------------

/// A parallel run **through a jump host** keeps the hop's connection alive
/// while the target's channel is used (CODE-B-2).
///
/// The hop's connections come back from the chain beside the target's, and the
/// target's bytes travel through their channels. The binding that held them
/// used to live inside the match arm, so it was dropped before
/// `open_session` — which is not what `connect_chain_on_current_runtime` asks
/// its caller for.
///
/// ## What this test does and does not prove
///
/// It proves that a run behind a `ProxyJump` works end to end: the hop is
/// dialled, the target is reached through it, the command runs and its output
/// arrives. It **passes without the hoist too**. So this is a test of the
/// contract and of the path, and not a reproduction of a failure; the hoist is
/// the caller doing what the function's own documentation asks.
#[test]
fn a_parallel_run_through_a_jump_host_keeps_the_hop_connection_alive() {
    let dir = TempDir::new("jump");
    let runtime = Runtime::new().expect("a runtime");
    let hop_port = a_free_port();
    let target_port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let hop_key = ed25519_key();
    let target_key = ed25519_key();

    // Both keys are in the store: a parallel run trusts what is recorded and
    // asks nobody, so an unrecorded key is a row error and not a question.
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let mut store = KnownHosts::load(std::slice::from_ref(&known_hosts)).expect("the store reads");
    for (port, key) in [(hop_port, &hop_key), (target_port, &target_key)] {
        store
            .append(
                &known_hosts,
                "127.0.0.1",
                port,
                &HostKeyEntry::new(key.public_key().clone()),
                false,
            )
            .expect("the key is recorded");
    }

    let config = dir.path("config");
    fs::write(
        &config,
        format!(
            "Host hop\n    HostName 127.0.0.1\n    Port {hop_port}\n    User {USER}\n    \
             UserKnownHostsFile {known_hosts}\n    StrictHostKeyChecking yes\n    \
             IdentityFile {identity}\n    IdentitiesOnly yes\n\n\
             Host target\n    HostName 127.0.0.1\n    Port {target_port}\n    User {USER}\n    \
             ProxyJump hop\n    UserKnownHostsFile {known_hosts}\n    \
             StrictHostKeyChecking yes\n    IdentityFile {identity}\n    IdentitiesOnly yes\n",
            known_hosts = config_value(&known_hosts),
            identity = config_value(&identity),
        ),
    )
    .expect("the config is written");

    let hop = runtime.block_on(spawn(
        ServerOptions {
            host_key: hop_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        bind(&runtime, hop_port),
    ));
    let target = runtime.block_on(spawn(
        ServerOptions {
            host_key: target_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            exec_reply: Some("through-the-hop\n".to_string()),
            ..Default::default()
        },
        bind(&runtime, target_port),
    ));

    let runner = the_runner(&config, the_provider());
    let mut sink = Collect::default();
    let code = runner
        .run_blocking(task("target", "echo through-the-hop"), &mut sink, &Never)
        .unwrap_or_else(|error| panic!("the run through the jump host must work: {error}"));

    assert_eq!(code, 0, "the command must report its own exit status");
    assert_eq!(
        target.execs(),
        vec!["echo through-the-hop".to_string()],
        "the target must have run the command"
    );
    assert!(
        !hop.direct_tcpip_requests().is_empty(),
        "the target must have been reached **through** the hop"
    );
    assert!(
        String::from_utf8_lossy(&sink.stdout).contains("through-the-hop"),
        "the output of the target must arrive: {:?}",
        String::from_utf8_lossy(&sink.stdout)
    );
}
