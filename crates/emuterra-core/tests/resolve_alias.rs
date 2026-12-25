//! [`emuterra_core::resolve_alias`]: the resolution a host-key verifier and a
//! connect must **share**.
//!
//! ## Why this is a public function and not three lines inside `connect_by_alias`
//!
//! `emuterra-core` decides the host-key policy, and [`KnownHostsVerifier::new`]
//! needs a `ResolvedHost` to read the policy, the `UserKnownHostsFile` list and
//! `HashKnownHosts` out of.
//!
//! So the resolution is made once, by the caller, and both halves take it. This
//! file is the claim that the function it exposes produces the resolution the
//! connect uses: the same port, the same identity, the same `known_hosts` — read
//! off a file on disk, not off a literal.
//!
//! It is deliberately **not** a test of `connect`; that is
//! `tests/host_key_connect.rs`, and this one runs in milliseconds and needs no
//! server.

use std::path::{Path, PathBuf};

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-resolve-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones Windows
/// accepts too — this test runs on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A config naming one host, with every field the verifier reads set to something
/// **recognisable**, so "it read the file" and "it used a default" cannot look alike.
fn a_config(dir: &TempDir) -> (PathBuf, PathBuf, PathBuf) {
    let identity = dir.path("id_ed25519");
    let known_hosts = dir.path("known_hosts");
    let config = dir.path("config");
    std::fs::write(&config, a_config_text(&identity, &known_hosts, 2222)).expect("the config");
    (config, identity, known_hosts)
}

fn a_config_text(identity: &Path, known_hosts: &Path, port: u16) -> String {
    format!(
        "Host loopback\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
         IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
         HashKnownHosts yes\n    StrictHostKeyChecking accept-new\n",
        identity = config_value(identity),
        known_hosts = config_value(known_hosts),
    )
}

/// The claim the verifier depends on: the resolution carries **every** value the
/// design reads the policy from, and none of them is a default.
#[test]
fn the_resolution_carries_what_a_host_key_verifier_reads() {
    let dir = TempDir::new("fields");
    let (config, identity, known_hosts) = a_config(&dir);

    let resolved = emuterra_core::resolve_alias("loopback", &config);

    assert_eq!(resolved.hostname, "127.0.0.1", "HostName");
    assert_eq!(resolved.port, 2222, "Port — and not the sshconf default");
    assert_eq!(resolved.user, "tester", "User");
    assert_eq!(
        resolved.identity_files,
        vec![config_value(&identity)],
        "IdentityFile, as written — `connect::expand_identity_files` is what expands `~/`"
    );
    assert_eq!(
        resolved.known_hosts_files,
        vec![config_value(&known_hosts)],
        "the known_hosts store is built from UserKnownHostsFile"
    );
    assert!(
        resolved.hash_known_hosts,
        "HashKnownHosts yes — the store's write format"
    );
    assert_eq!(
        resolved.strict_host_key_checking,
        emuterra_sshconf::StrictMode::AcceptNew,
        "StrictHostKeyChecking is the whole of the host key policy"
    );
}

/// The same file read twice gives the same answer, so the caller may resolve once
/// and hand the result to two halves.
///
/// Trivial for a pure function and asserted anyway, because the caller *will*
/// hold one value across a connect and the only thing that could break it is a
/// cache that aged — and there is no cache, which is the point being recorded.
#[test]
fn resolving_twice_gives_the_same_answer() {
    let dir = TempDir::new("twice");
    let (config, _, _) = a_config(&dir);

    let first = emuterra_core::resolve_alias("loopback", &config);
    let second = emuterra_core::resolve_alias("loopback", &config);

    assert_eq!(first.hostname, second.hostname);
    assert_eq!(first.port, second.port);
    assert_eq!(first.user, second.user);
    assert_eq!(
        first.strict_host_key_checking,
        second.strict_host_key_checking
    );
    assert_eq!(first.known_hosts_files, second.known_hosts_files);
    assert_eq!(first.identity_files, second.identity_files);
}

/// A config that is **not there** is not a fault here: the resolution falls back
/// the way the parser's own fallback does, and the caller — the window — decides
/// what to say about it.
///
/// The reason this is asserted is that `resolve_alias` is now on the path a
/// double click takes, and "a missing `~/.ssh/config` crashes the window" is a
/// regression this change would otherwise introduce silently.
#[test]
fn a_config_that_is_not_there_resolves_to_the_alias_and_does_not_panic() {
    let dir = TempDir::new("missing");
    let absent = dir.path("no-such-config");

    let resolved = emuterra_core::resolve_alias("somehost", &absent);

    assert_eq!(
        resolved.hostname, "somehost",
        "with no config to read, the alias is the hostname — which is what a person \
         typing `ssh somehost` meant"
    );
    assert_eq!(resolved.port, 22, "and the default port");
}
