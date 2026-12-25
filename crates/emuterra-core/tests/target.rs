//! The **target** of a connect and the one way to open a session.
//!
//! Four claims, and each one is a different instrument:
//!
//! 1. **The target is resolved once.** `open_target_resolves_once` counts the
//!    resolutions with a resolver that counts — a claim about a number cannot be
//!    checked without an instrument, and a test that replaced the resolver
//!    would prove nothing about the count.
//! 2. **The port the person gave reaches the trust decision.**
//!    `a_port_override_reaches_the_verifier` writes the server's key into
//!    `known_hosts` under `[127.0.0.1]:<port>` — the port of the **override** —
//!    and the connect must find it. An override that stopped at the session
//!    would look for `[127.0.0.1]:22`, find nothing, and be refused: the
//!    symptom is a refused connect, and the cause is a port that never reached
//!    the verifier.
//! 3. **The overrides replace the config's values**, and they do it through
//!    the resolver's **command-line layer** — so the resolution that comes out
//!    already carries them.
//! 4. **A command-line directive is obtained first**, and the **hop's** options
//!    do not carry it: a hop is a different host.
//!
//! Nothing here names `russh`: `emuterra-core` must not depend on it, and the
//! two host keys are therefore held as values whose type is inferred.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use emuterra_core::chain::Hop;
use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::known_hosts::KnownHosts;
use emuterra_core::target::{
    ConfigTargetResolver, ConnectTarget, Resolution, TargetProvider, TargetResolver,
};
use emuterra_core::WindowSize;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_private_key, ServerOptions, TestServerHandle,
};
use emuterra_sshcore::{AddKeysPolicy, HostKeyEntry, NoPassword};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's config names.
const ALIAS: &str = "loopback";

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-t57-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    /// The directory itself.
    fn root(&self) -> &Path {
        &self.0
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

/// An ephemeral port that is then given up, so the server can bind **the same**
/// one the config names.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous server's socket is still being closed.
fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => return listener,
                Err(e) if attempt == 99 => panic!("127.0.0.1:{port} never became free: {e}"),
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

/// The fixture: a server on a port, a config that names it, and the store that
/// holds the server's key.
struct Fixture {
    /// The port the server listens on.
    port: u16,
    /// The config file.
    config: PathBuf,
    /// The `known_hosts` file — the server's key is in it, under the port.
    known_hosts: PathBuf,
    /// The runtime that serves the server. It has to outlive the connect: a
    /// runtime that is dropped takes the server with it.
    _runtime: Runtime,
    /// The server. It has to outlive the connect, so it is **kept**.
    _server: TestServerHandle,
}

/// A server, a config and a store — all three in one place, because the test's
/// claim is about the three **together**: the key in the store is looked up
/// under a port, and the question is **which** port.
///
/// `port_in_the_config` is the port the config names (and `None` for none), and
/// `key_port` is the port the store holds the key under (and `None` for the
/// server's own).
fn a_fixture(dir: &Path, port_in_the_config: Option<u16>, key_port: Option<u16>) -> Fixture {
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    // The user's identity, on disk: a connect authenticates with the files the
    // config names, so a session needs a real key file and not a key in memory.
    let user_key = ed25519_key();
    let identity = dir.join("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let host_key = ed25519_key();
    let known_hosts = dir.join("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let mut store = KnownHosts::load(std::slice::from_ref(&known_hosts)).expect("the store reads");
    store
        .append(
            &known_hosts,
            "127.0.0.1",
            key_port.unwrap_or(port),
            &HostKeyEntry::new(host_key.public_key().clone()),
            false,
        )
        .expect("the key is written into the store");

    let config = dir.join("config");
    let port_line = match port_in_the_config {
        Some(port) => format!("    Port {port}\n"),
        None => String::new(),
    };
    fs::write(
        &config,
        format!(
            "Host {ALIAS}\n    HostName 127.0.0.1\n{port_line}    User tester\n    \
             IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
             StrictHostKeyChecking yes\n",
            identity = config_value(&identity),
            known_hosts = config_value(&known_hosts),
        ),
    )
    .expect("the config is written");

    let listener = bind(&runtime, port);
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key,
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        listener,
    ));

    Fixture {
        port,
        config,
        known_hosts,
        _runtime: runtime,
        _server: server,
    }
}

/// The provider the tests use: the trust decision and the seams of one host.
///
/// The verifier is built **from the resolution the core made** — that is the
/// whole point of the provider's signature, and the test that proves the port
/// reaches the verifier depends on it.
struct TestProvider;

impl TargetProvider for TestProvider {
    fn hop(&self, _target: &ConnectTarget, resolved: &ResolvedHost) -> Hop {
        Hop {
            host_key: Arc::new(KnownHostsVerifier::new(resolved, true, Arc::new(NoDecider))),
            passwords: Box::new(NoPassword),
            kbdint: None,
            passphrases: None,
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
            outcome: None,
        }
    }
}

/// A resolver that **counts** the resolutions.
///
/// The instrument of the first claim: a claim about a number cannot be checked
/// without one, and a test that replaced the resolver would prove nothing
/// about the count.
struct CountingResolver {
    inner: ConfigTargetResolver,
    count: AtomicUsize,
}

impl CountingResolver {
    fn new(config: &Path) -> Self {
        Self {
            inner: ConfigTargetResolver::new(config),
            count: AtomicUsize::new(0),
        }
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

impl TargetResolver for CountingResolver {
    fn resolve(&self, target: &ConnectTarget) -> Resolution {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.inner.resolve(target)
    }
}

/// The depth bound the product uses (`ssh.jump_max_depth`).
fn max_depth() -> usize {
    emuterra_core::chain::default_jump_max_depth()
}

#[test]
fn open_target_resolves_once() {
    let dir = TempDir::new("once");
    let fixture = a_fixture(dir.root(), None, None);
    let resolver = CountingResolver::new(&fixture.config);

    let target = ConnectTarget {
        name: ALIAS.to_string(),
        port: Some(fixture.port),
        user: None,
        policy: None,
        command_line: vec![],
    };
    let opened = emuterra_core::open_target(
        &target,
        &resolver,
        Arc::new(TestProvider),
        WindowSize::default(),
        max_depth(),
    )
    .expect("the session comes up: the key is in the store and the port is right");

    assert_eq!(
        resolver.count(),
        1,
        "the target must be resolved **once**: the verifier and the connect are \
         built from one resolution, and two resolutions would be two reads of a \
         file a person can edit between the two reads"
    );
    assert!(
        opened.chain.is_empty(),
        "a host that is not behind a jump host has no chain"
    );
}

#[test]
fn a_port_override_reaches_the_verifier() {
    let dir = TempDir::new("port");
    // The config names **another** port: the port the person gave in the
    // Connect dialog is the one the session is opened on, and the one the
    // host key is checked against.
    let fixture = a_fixture(dir.root(), Some(22), None);
    let resolver = ConfigTargetResolver::new(&fixture.config);

    let target = ConnectTarget {
        name: ALIAS.to_string(),
        port: Some(fixture.port),
        user: None,
        policy: None,
        command_line: vec![],
    };
    emuterra_core::open_target(
        &target,
        &resolver,
        Arc::new(TestProvider),
        WindowSize::default(),
        max_depth(),
    )
    .expect(
        "the connect must find the key in the store: it is written under \
         `[127.0.0.1]:<the override>`, and a port that stopped at the session \
         would look for `[127.0.0.1]:22` and find nothing",
    );

    // The store really holds the key under the override's port — the claim
    // above is only worth anything if it does.
    assert!(
        fs::read_to_string(&fixture.known_hosts)
            .expect("the store")
            .contains(&format!("[127.0.0.1]:{}", fixture.port)),
        "the store must hold the key under the override's port"
    );
}

#[test]
fn the_verifier_looks_the_key_up_under_the_overrides_port() {
    let dir = TempDir::new("port-refusal");
    // The store holds the key under the **config's** port, and the connect
    // goes to the **override's** port. The verifier must look under the port
    // the session is opened on.
    let fixture = a_fixture(dir.root(), Some(22), Some(22));
    let resolver = ConfigTargetResolver::new(&fixture.config);

    let target = ConnectTarget {
        name: ALIAS.to_string(),
        port: Some(fixture.port),
        user: None,
        policy: None,
        command_line: vec![],
    };
    let error = match emuterra_core::open_target(
        &target,
        &resolver,
        Arc::new(TestProvider),
        WindowSize::default(),
        max_depth(),
    ) {
        Ok(_) => panic!("a key recorded under another port is not this host's key"),
        Err(error) => error,
    };

    let emuterra_core::TargetError::Connect(emuterra_core::ConnectError::HostKey {
        reason, ..
    }) = error
    else {
        panic!("the refusal must be a host-key refusal, not a transport string: {error}");
    };
    assert_eq!(
        reason,
        emuterra_sshcore::HostKeyRejection::Untrusted,
        "the host is unknown under the port the session is opened on"
    );
}

#[test]
fn the_overrides_replace_the_configs_values() {
    let dir = TempDir::new("overrides");
    let fixture = a_fixture(dir.root(), Some(2222), None);

    let plain = emuterra_core::resolve_target(&ConnectTarget::named(ALIAS), &fixture.config);
    assert_eq!(
        plain.port, 2222,
        "without an override the config's port is the port"
    );

    let target = ConnectTarget {
        name: ALIAS.to_string(),
        port: Some(2200),
        user: Some("someone".to_string()),
        policy: None,
        command_line: vec![],
    };
    let resolved = emuterra_core::resolve_target(&target, &fixture.config);
    assert_eq!(
        resolved.port, 2200,
        "the port the person gave replaces the config's value"
    );
    assert_eq!(
        resolved.user, "someone",
        "the user the person gave replaces the config's value"
    );
}

#[test]
fn the_command_line_wins_over_the_config() {
    let dir = TempDir::new("command-line");
    let fixture = a_fixture(dir.root(), Some(2222), None);
    let resolver = ConfigTargetResolver::new(&fixture.config);

    let mut target = ConnectTarget::named(ALIAS);
    target.command_line = vec![("Port".to_string(), "2300".to_string())];
    let resolution = resolver.resolve(&target);
    assert_eq!(
        resolution.host.port, 2300,
        "a directive given on the command line is obtained first, and the first \
         obtained value wins (`ssh_config(5)`)"
    );
    assert!(
        resolution.hop_opts.command_line.is_empty(),
        "the hop's options are the target's own command line — a hop is a \
         different host, and `-o Port=` was given for this one"
    );
}

// ---------------------------------------------------------------------------
// The directives this build does not honour
// ---------------------------------------------------------------------------

/// A provider that **counts** the times it is asked for a host's parts.
///
/// The instrument of the first claim: "nothing was dialled" is a claim about a
/// number, and a number cannot be checked without an instrument. The provider
/// is asked **before** the connect, so a count of zero is a count of zero
/// dials.
struct CountingProvider {
    inner: TestProvider,
    hops: AtomicUsize,
}

impl CountingProvider {
    fn new() -> Self {
        Self {
            inner: TestProvider,
            hops: AtomicUsize::new(0),
        }
    }

    fn count(&self) -> usize {
        self.hops.load(Ordering::SeqCst)
    }
}

impl TargetProvider for CountingProvider {
    fn hop(&self, target: &ConnectTarget, resolved: &ResolvedHost) -> Hop {
        self.hops.fetch_add(1, Ordering::SeqCst);
        self.inner.hop(target, resolved)
    }
}

/// Appends a line to the fixture's config — at the end of the file, which is
/// at the end of the **host's block**, because the block lasts until the next
/// `Host` line.
fn append_to_the_config(config: &Path, line: &str) {
    let mut text = fs::read_to_string(config).expect("the config is read");
    text.push_str(line);
    text.push('\n');
    fs::write(config, text).expect("the config is written");
}

/// The target of the fixture's host — on the port the **server** listens on,
/// because the fixture's config names no port.
fn the_target(port: u16) -> ConnectTarget {
    ConnectTarget {
        name: ALIAS.to_string(),
        port: Some(port),
        user: None,
        policy: None,
        command_line: vec![],
    }
}

/// A host whose config carries a directive this build does not honour is
/// **refused before the dial**.
///
/// The defect this fixes is not hypothetical: `ProxyCommand` was read and
/// reported and never acted on, so a drop-in `ssh` connected **straight** to a
/// host whose config says the connection goes through a proxy command — the
/// exact opposite of what the file says, and the person did not know.
#[test]
fn a_host_with_an_unsupported_directive_is_refused_before_the_dial() {
    let dir = TempDir::new("unsupported");
    let fixture = a_fixture(dir.root(), None, None);
    append_to_the_config(&fixture.config, "    ProxyCommand ssh -W %h:%p bastion");

    let resolver = ConfigTargetResolver::new(&fixture.config);
    let provider = Arc::new(CountingProvider::new());
    let error = match emuterra_core::open_target(
        &the_target(fixture.port),
        &resolver,
        provider.clone(),
        WindowSize::default(),
        max_depth(),
    ) {
        Ok(_) => panic!("a directive this build does not honour must be refused"),
        Err(error) => error,
    };

    assert!(
        matches!(error, emuterra_core::TargetError::Unsupported { .. }),
        "the refusal must be the unsupported directive's own, and not a transport \
         string: {error}"
    );
    assert_eq!(
        provider.count(),
        0,
        "nothing may be dialled: a session opened around a directive the person \
         wrote is a session that did something they did not ask for"
    );
}

/// The refusal names the **directive** and its **`file:line`**.
#[test]
fn the_refusal_names_the_directive_and_its_line() {
    let dir = TempDir::new("unsupported-place");
    let fixture = a_fixture(dir.root(), None, None);
    append_to_the_config(&fixture.config, "    ProxyCommand ssh -W %h:%p bastion");

    let resolver = ConfigTargetResolver::new(&fixture.config);
    let error = match emuterra_core::open_target(
        &the_target(fixture.port),
        &resolver,
        Arc::new(CountingProvider::new()),
        WindowSize::default(),
        max_depth(),
    ) {
        Ok(_) => panic!("a directive this build does not honour must be refused"),
        Err(error) => error,
    };

    let text = error.to_string();
    assert!(
        text.contains("ProxyCommand"),
        "the refusal names the directive: {text}"
    );
    let line = fs::read_to_string(&fixture.config)
        .expect("the config is read")
        .lines()
        .count();
    assert!(
        text.contains(&format!("{}:{}", fixture.config.display(), line)),
        "the refusal names the file and the line the directive was written on \
         (the last line of the config): {text}"
    );
    assert!(
        text.contains("not supported"),
        "the refusal says it is not supported: {text}"
    );
}

/// A host **without** such a directive is not refused — the check is about the
/// directive, and not about the host.
#[test]
fn a_host_without_one_is_not_refused() {
    let dir = TempDir::new("unsupported-none");
    let fixture = a_fixture(dir.root(), None, None);
    let resolver = ConfigTargetResolver::new(&fixture.config);

    let opened = emuterra_core::open_target(
        &the_target(fixture.port),
        &resolver,
        Arc::new(CountingProvider::new()),
        WindowSize::default(),
        max_depth(),
    )
    .expect("an ordinary config is not refused: the session comes up");

    assert!(
        opened.chain.is_empty(),
        "a host that is not behind a jump host has no chain"
    );
}

/// The **forwarding directives** of the config are **carried**, not refused.
///
/// The forwards are honoured: the preparation hands them to the caller, and
/// the session's forwards run them for the life of the session.
#[test]
fn the_forwards_of_the_config_are_carried_and_not_refused() {
    let dir = TempDir::new("forwards");
    let fixture = a_fixture(dir.root(), None, None);
    append_to_the_config(&fixture.config, "    LocalForward 8080 127.0.0.1:80");

    let resolver = ConfigTargetResolver::new(&fixture.config);
    let prepared = emuterra_core::prepare_target(
        &the_target(fixture.port),
        &resolver,
        max_depth(),
        emuterra_core::ConfigForwards::Start,
    )
    .expect("a forward is not a refusal any more");

    assert_eq!(
        prepared.forwards.len(),
        1,
        "the one forward of the config: {:?}",
        prepared.forwards
    );
    assert_eq!(
        prepared.forwards[0].kind,
        emuterra_sshconf::ForwardKind::Local,
        "the kind the directive names"
    );
    assert!(
        prepared.forwards[0].value.contains("8080"),
        "the value is the one the config wrote: {}",
        prepared.forwards[0].value
    );
}

/// A door that starts **no** forwards refuses the host **by name** — a
/// directive the person believes is in force must not be silently ignored.
#[test]
fn a_door_that_starts_no_forwards_refuses_the_host_by_name() {
    let dir = TempDir::new("forwards-refused");
    let fixture = a_fixture(dir.root(), None, None);
    append_to_the_config(&fixture.config, "    LocalForward 8080 127.0.0.1:80");

    let resolver = ConfigTargetResolver::new(&fixture.config);
    let error = match emuterra_core::prepare_target(
        &the_target(fixture.port),
        &resolver,
        max_depth(),
        emuterra_core::ConfigForwards::Refuse,
    ) {
        Ok(_) => panic!("a door that starts no forward must refuse the host"),
        Err(error) => error,
    };

    assert!(
        matches!(error, emuterra_core::TargetError::ForwardsNotStarted { .. }),
        "the refusal is its own: {error}"
    );
    assert!(
        error.to_string().contains("LocalForward"),
        "the refusal names the directive: {error}"
    );
    assert!(
        error.to_string().contains("emt ssh"),
        "the refusal names the door that does start them: {error}"
    );
}

/// A directive of **another** host is not this host's refusal.
#[test]
fn a_directive_of_another_host_is_not_the_refusal() {
    let dir = TempDir::new("unsupported-other");
    let fixture = a_fixture(dir.root(), None, None);
    append_to_the_config(&fixture.config, "\nHost other\n    LocalCommand echo other");

    let resolver = ConfigTargetResolver::new(&fixture.config);
    emuterra_core::open_target(
        &the_target(fixture.port),
        &resolver,
        Arc::new(CountingProvider::new()),
        WindowSize::default(),
        max_depth(),
    )
    .expect("the directive belongs to another host, and this one is not refused");

    // And the host it **does** belong to is refused.
    let other = ConnectTarget::named("other");
    let error = match emuterra_core::open_target(
        &other,
        &resolver,
        Arc::new(CountingProvider::new()),
        WindowSize::default(),
        max_depth(),
    ) {
        Ok(_) => panic!("the host the directive belongs to is refused"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("LocalCommand"),
        "the refusal names the directive: {error}"
    );
}

/// The **command line** and the **file** refuse the same way.
///
/// The command line is the door a `-L` comes through, and a rule with two
/// doors is two rules: the same variant, the same sentence, and the place the
/// directive was written.
#[test]
fn the_command_line_and_the_file_refuse_the_same_way() {
    let dir = TempDir::new("unsupported-command-line");
    let fixture = a_fixture(dir.root(), None, None);
    let resolver = ConfigTargetResolver::new(&fixture.config);

    // The **file's** copy.
    append_to_the_config(&fixture.config, "    LocalCommand echo web-1");
    let from_the_file = match emuterra_core::open_target(
        &the_target(fixture.port),
        &resolver,
        Arc::new(CountingProvider::new()),
        WindowSize::default(),
        max_depth(),
    ) {
        Ok(_) => panic!("the file's directive is refused"),
        Err(error) => error,
    };

    // The **command line's** copy, in a config that says nothing.
    let dir = TempDir::new("unsupported-command-line-2");
    let fixture = a_fixture(dir.root(), None, None);
    let resolver = ConfigTargetResolver::new(&fixture.config);
    let mut target = the_target(fixture.port);
    target.command_line = vec![("LocalCommand".to_string(), "echo web-1".to_string())];
    let from_the_command_line = match emuterra_core::open_target(
        &target,
        &resolver,
        Arc::new(CountingProvider::new()),
        WindowSize::default(),
        max_depth(),
    ) {
        Ok(_) => panic!("the command line's directive is refused"),
        Err(error) => error,
    };

    assert!(
        matches!(
            from_the_file,
            emuterra_core::TargetError::Unsupported { .. }
        ) && matches!(
            from_the_command_line,
            emuterra_core::TargetError::Unsupported { .. }
        ),
        "both are the same refusal: {from_the_file} / {from_the_command_line}"
    );
    assert!(
        from_the_file.to_string().contains("LocalCommand")
            && from_the_command_line.to_string().contains("LocalCommand"),
        "both name the directive: {from_the_file} / {from_the_command_line}"
    );
    assert!(
        from_the_command_line.to_string().contains("<command line>"),
        "the command line's directive is reported from the command line: \
         {from_the_command_line}"
    );
}
