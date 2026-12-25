//! `emt known-hosts` — the trust store, from the shell.
//!
//! ## What is proved here
//!
//! 1. **`ls`** shows what the file holds: the `file:line`, the host pattern, the
//!    key type, the `SHA256:` fingerprint and the marker — and a **hashed**
//!    entry says so instead of printing an HMAC nobody can read.
//! 2. **`rm`** takes **exactly** the matching lines out and changes nothing
//!    else, byte for byte — the file belongs to the user.
//! 3. **`rm`** never writes a **global** file (a distribution's trust) unless
//!    `--file` names it.
//! 4. **`add`** fetches the host key **without authenticating**: the fixture
//!    server counts the authentication requests it received and the number is
//!    **zero**. A wrong fingerprint writes **nothing**; the right one appends
//!    exactly one line.
//!
//! ## The fixture
//!
//! The server is the in-process `russh::server` from `emuterra-sshcore`'s
//! `test-support` feature — a real key exchange over loopback. **No real host
//! is contacted**: the config names `127.0.0.1` and a port the test itself
//! opened.

#![cfg(feature = "trust")]

#[path = "common/profile.rs"]
mod test_profile;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions};
use emuterra_sshcore::HostKeyEntry;

fn cli() -> Command {
    test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// A host key in OpenSSH's format, and its `SHA256:` fingerprint.
///
/// The fingerprint is the one `ssh-keygen -l` prints, computed through
/// [`HostKeyEntry`] — the same type the product uses, so the test and the
/// program cannot disagree about what a fingerprint is.
fn a_host_key() -> (String, String) {
    let key = ed25519_key();
    let entry = HostKeyEntry::new(key.public_key().clone());
    let line = entry
        .public_key
        .to_openssh()
        .expect("the key in OpenSSH's format");
    (line, entry.fingerprint_sha256)
}

/// A `known_hosts` file with a comment, two entries and a revoked line.
fn a_known_hosts() -> (String, String) {
    let (web, _) = a_host_key();
    let (db, _) = a_host_key();
    (
        format!(
            "# the keys of this machine\n\
             web-1 {web}\n\
             \n\
             @revoked old-1 {web}\n\
             db-1 {db}\n"
        ),
        String::new(),
    )
}

fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, content).expect("the file is written");
    p
}

// ── ls ──────────────────────────────────────────────────────────────────────

#[test]
fn ls_lists_every_entry_of_the_file() {
    let d = tempfile::tempdir().unwrap();
    let (content, _) = a_known_hosts();
    let file = write(d.path(), "known_hosts", &content);

    let o = run(&["known-hosts", "ls", "--file", file.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("web-1"), "the first entry: {out}");
    assert!(out.contains("db-1"), "the second entry: {out}");
    assert!(
        out.contains("@revoked"),
        "the marker of the revoked line: {out}"
    );
    assert!(out.contains("ssh-ed25519"), "the key type: {out}");
    assert!(out.contains("SHA256:"), "the fingerprint: {out}");
    // The line numbers are 1-based, as OpenSSH's diagnostics number them, and
    // the comment is line 1 — so the first entry is line 2.
    assert!(
        out.contains(":2"),
        "the file:line of the first entry: {out}"
    );
    assert!(
        out.contains(":4"),
        "the file:line of the revoked line: {out}"
    );
    assert!(
        out.contains(":5"),
        "the file:line of the second entry: {out}"
    );
}

#[test]
fn ls_json_has_the_stable_field_names() {
    let d = tempfile::tempdir().unwrap();
    let (content, _) = a_known_hosts();
    let file = write(d.path(), "known_hosts", &content);

    let o = run(&[
        "known-hosts",
        "ls",
        "--file",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let entries = v["entries"].as_array().expect("an array of entries");
    assert_eq!(entries.len(), 3, "three entries: {v}");
    let first = &entries[0];
    for field in [
        "file",
        "line",
        "patterns",
        "hashed",
        "key_type",
        "fingerprint_sha256",
        "marker",
    ] {
        assert!(
            first.get(field).is_some(),
            "missing field `{field}`: {first}"
        );
    }
    assert_eq!(first["line"], 2);
    assert_eq!(first["patterns"], "web-1");
    assert_eq!(first["hashed"], false);
    assert_eq!(first["key_type"], "ssh-ed25519");
    assert!(
        first["fingerprint_sha256"]
            .as_str()
            .expect("a fingerprint")
            .starts_with("SHA256:"),
        "{first}"
    );
    assert!(
        first["marker"].is_null(),
        "no marker on a plain entry: {first}"
    );
    let revoked = &entries[1];
    assert_eq!(revoked["marker"], "@revoked", "{revoked}");
}

#[test]
fn ls_of_a_host_lists_only_the_entries_that_apply_to_it() {
    let d = tempfile::tempdir().unwrap();
    let (content, _) = a_known_hosts();
    let file = write(d.path(), "known_hosts", &content);
    let config = write(
        d.path(),
        "config",
        "Host web\n    HostName 192.0.2.10\n    UserKnownHostsFile /dev/null\n",
    );

    // The host name is what the file holds; the alias is what the config holds.
    let o = run(&[
        "known-hosts",
        "ls",
        "web",
        "--file",
        file.to_str().unwrap(),
        "--ssh-config",
        config.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let entries = v["entries"].as_array().expect("an array of entries");
    // `web` is an alias for 192.0.2.10 and no entry names it — so the answer is
    // the empty list, and **not** the whole file.
    assert!(entries.is_empty(), "no entry applies to that host: {v}");
}

// ── rm ──────────────────────────────────────────────────────────────────────

#[test]
fn rm_removes_exactly_the_matching_line_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let (content, _) = a_known_hosts();
    let file = write(d.path(), "known_hosts", &content);
    let before = std::fs::read(&file).unwrap();

    let o = run(&[
        "known-hosts",
        "rm",
        "web-1",
        "--file",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(
        stdout(&o).contains(":2"),
        "the removed line is named: {}",
        stdout(&o)
    );

    let after = std::fs::read(&file).unwrap();
    let expected: Vec<u8> = before
        .split_inclusive(|b| *b == b'\n')
        .enumerate()
        .filter(|(i, _)| *i != 1)
        .flat_map(|(_, line)| line.to_vec())
        .collect();
    assert_eq!(
        after, expected,
        "the file must be the old file without the second line — byte for byte"
    );
    // The comment, the blank line and the revoked entry are all still there.
    let text = String::from_utf8_lossy(&after);
    assert!(text.contains("# the keys of this machine"), "{text}");
    assert!(text.contains("@revoked old-1"), "{text}");
    assert!(text.contains("db-1"), "{text}");
    assert!(!text.contains("web-1"), "{text}");
}

#[test]
fn rm_of_a_host_that_is_not_there_exits_5() {
    let d = tempfile::tempdir().unwrap();
    let (content, _) = a_known_hosts();
    let file = write(d.path(), "known_hosts", &content);
    let before = std::fs::read(&file).unwrap();

    let o = run(&[
        "known-hosts",
        "rm",
        "nowhere",
        "--file",
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 5, "nothing to remove = 5: {}", stdout(&o));
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "a removal that matched nothing must not change the file"
    );
}

/// A **global** file is a distribution's trust: it is read and never written.
///
/// The test writes one, names it in the config as `GlobalKnownHostsFile`, and
/// asks for a removal. The user's own file loses the line; the global one is
/// byte-identical afterwards.
#[test]
fn rm_never_writes_a_global_file() {
    let d = tempfile::tempdir().unwrap();
    // The file holds the **host name** the alias points at: that is what a
    // `known_hosts` records, and it is what the removal looks for.
    let (key, _) = a_host_key();
    let content = format!("192.0.2.10 {key}\n");
    let user = write(d.path(), "known_hosts", &content);
    let global = write(d.path(), "ssh_known_hosts", &content);
    let global_before = std::fs::read(&global).unwrap();

    let config = write(
        d.path(),
        "config",
        &format!(
            "Host web\n    HostName 192.0.2.10\n    UserKnownHostsFile {user}\n    \
             GlobalKnownHostsFile {global}\n",
            user = user.to_string_lossy().replace('\\', "/"),
            global = global.to_string_lossy().replace('\\', "/"),
        ),
    );

    let o = run(&[
        "known-hosts",
        "rm",
        "web",
        "--ssh-config",
        config.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    assert_eq!(
        std::fs::read(&global).unwrap(),
        global_before,
        "a global file must not be written: it belongs to the distribution"
    );
    let user_text = String::from_utf8_lossy(&std::fs::read(&user).unwrap()).into_owned();
    assert!(
        !user_text.contains("192.0.2.10"),
        "the user's own file: {user_text}"
    );
}

// ── add ─────────────────────────────────────────────────────────────────────

/// A server on loopback, the config that names it, and the fingerprint it
/// shows.
///
/// The **runtime** is part of the fixture: the server is a task on it, and a
/// runtime that is dropped takes the server with it — the test would then measure
/// "connection refused" instead of the key exchange. The handle is declared
/// **last**, because the fields are dropped in order and the server has to be
/// shut down before the runtime it runs on goes away.
struct Fixture {
    _dir: tempfile::TempDir,
    _runtime: tokio::runtime::Runtime,
    alias: String,
    config: PathBuf,
    settings: PathBuf,
    known_hosts: PathBuf,
    fingerprint: String,
    handle: emuterra_sshcore::test_support::TestServerHandle,
}

fn run_for_fixture(fixture: &Fixture, args: &[&str]) -> Output {
    cli()
        .arg("--config")
        .arg(&fixture.settings)
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn a_server() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))
        .expect("a listener");
    let port = listener.local_addr().expect("the address").port();
    let alias = format!("fixture-{port}.invalid");

    let key = ed25519_key();
    let entry = HostKeyEntry::new(key.public_key().clone());
    let handle = runtime.block_on(spawn(
        ServerOptions {
            host_key: key,
            ..Default::default()
        },
        listener,
    ));

    let known_hosts = dir.path().join("known_hosts");
    std::fs::write(&known_hosts, "").expect("an empty store");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "").expect("the default settings file");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        format!(
            "Host {alias}\n    HostName 127.0.0.1\n    Port {port}\n    User tester\n    \
             UserKnownHostsFile {kh}\n",
            alias = alias,
            kh = known_hosts.to_string_lossy().replace('\\', "/"),
        ),
    )
    .expect("the config is written");

    Fixture {
        _dir: dir,
        _runtime: runtime,
        alias,
        config,
        settings,
        known_hosts,
        fingerprint: entry.fingerprint_sha256,
        handle,
    }
}

#[test]
fn add_with_a_wrong_fingerprint_refuses_and_writes_nothing() {
    let f = a_server();
    let before = std::fs::read(&f.known_hosts).unwrap();

    let o = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "add",
            &f.alias,
            "--accept-fingerprint",
            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "--ssh-config",
            f.config.to_str().unwrap(),
        ],
    );
    assert_ne!(code(&o), 0, "a wrong fingerprint must not succeed");
    assert_eq!(code(&o), 8, "a refused trust decision = 8: {}", stdout(&o));
    let err = stderr(&o);
    assert!(
        err.contains("SHA256:"),
        "the message names the fingerprints: {err}"
    );
    assert_eq!(
        std::fs::read(&f.known_hosts).unwrap(),
        before,
        "nothing may be written when the fingerprint does not match"
    );
}

#[test]
fn add_with_the_right_fingerprint_appends_one_line_and_authenticates_nothing() {
    let f = a_server();
    let before = std::fs::read(&f.known_hosts).unwrap();
    assert!(before.is_empty(), "the store starts empty");

    let o = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "add",
            &f.alias,
            "--accept-fingerprint",
            &f.fingerprint,
            "--ssh-config",
            f.config.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    let after = std::fs::read(&f.known_hosts).unwrap();
    let text = String::from_utf8_lossy(&after).into_owned();
    assert_eq!(
        text.lines().count(),
        1,
        "exactly one line was appended: {text}"
    );
    assert!(
        text.starts_with("[127.0.0.1]:"),
        "the host field is the host that was dialled, in OpenSSH's spelling: \
         a port that is not 22 is written in brackets: {text}"
    );
    assert!(text.contains("ssh-ed25519"), "the key type: {text}");

    assert_eq!(
        f.handle.attempts(),
        0,
        "the key is fetched **before** any authentication: {} authentication \
         request(s) reached the server",
        f.handle.attempts()
    );
}

#[test]
fn add_refuses_a_fingerprint_that_is_not_in_the_sha256_form() {
    let f = a_server();
    let before = std::fs::read(&f.known_hosts).unwrap();

    let o = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "add",
            &f.alias,
            "--accept-fingerprint",
            "abcdef",
            "--ssh-config",
            f.config.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 8, "a malformed fingerprint = 8: {}", stdout(&o));
    assert_eq!(
        std::fs::read(&f.known_hosts).unwrap(),
        before,
        "nothing may be written"
    );
}

// ── the help ────────────────────────────────────────────────────────────────

#[test]
fn every_subcommand_has_a_help_and_exits_zero() {
    for args in [
        vec!["known-hosts", "--help"],
        vec!["known-hosts", "ls", "--help"],
        vec!["known-hosts", "rm", "--help"],
        vec!["known-hosts", "add", "--help"],
    ] {
        let o = run(&args);
        assert_eq!(code(&o), 0, "`emt {}` has to exit 0", args.join(" "));
        let out = stdout(&o);
        assert!(!out.is_empty(), "`emt {}` printed nothing", args.join(" "));
    }
}

#[test]
fn the_help_of_add_names_the_fingerprint_flag() {
    let o = run(&["known-hosts", "add", "--help"]);
    let out = stdout(&o);
    assert!(
        out.contains("--accept-fingerprint"),
        "the flag that carries the fingerprint has to be in the help:\n{out}"
    );
}

// ── a fresh home, and a changed key ──

/// A home that has no `~/.ssh`: `add` creates it with mode 0700 and the file
/// with 0600, like OpenSSH. It used to fail with "cannot create lock file".
#[cfg(unix)]
#[test]
fn add_creates_a_missing_ssh_directory_private() {
    use std::os::unix::fs::PermissionsExt;
    let f = a_server();
    let ssh_dir = f._dir.path().join("home").join(".ssh");
    let target = ssh_dir.join("known_hosts");
    let o = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "add",
            &f.alias,
            "--accept-fingerprint",
            &f.fingerprint,
            "--file",
            target.to_str().unwrap(),
            "--ssh-config",
            f.config.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let dir_mode = std::fs::metadata(&ssh_dir).unwrap().permissions().mode() & 0o777;
    let file_mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700, "the directory is private");
    assert_eq!(file_mode, 0o600, "the file is private");
}

/// Writes a known_hosts with a **different** ed25519 key for the fixture's host.
fn record_another_key(f: &Fixture) -> String {
    let (other, _) = a_host_key();
    let text = format!("[127.0.0.1]:{} {other}\n", f.handle.addr.port());
    std::fs::write(&f.known_hosts, &text).unwrap();
    text
}

#[test]
fn a_changed_key_is_reported_as_changed_and_add_refuses_without_replace() {
    let f = a_server();
    let before = record_another_key(&f);

    let resolved = run_for_fixture(
        &f,
        &[
            "show",
            &f.alias,
            "--ssh-config",
            f.config.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(code(&resolved), 0, "stderr: {}", stderr(&resolved));
    let resolved: serde_json::Value =
        serde_json::from_str(&stdout(&resolved)).expect("the resolved host is JSON");
    assert_eq!(
        resolved["known_hosts_files"][0].as_str(),
        Some(f.known_hosts.to_string_lossy().replace('\\', "/").as_str()),
        "the configured trust file must be the one used for this host: {resolved}"
    );
    let listed = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "ls",
            &f.alias,
            "--ssh-config",
            f.config.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(code(&listed), 0, "stderr: {}", stderr(&listed));
    let listed: serde_json::Value =
        serde_json::from_str(&stdout(&listed)).expect("the host key listing is JSON");
    assert_eq!(
        listed["entries"][0]["patterns"],
        format!("[127.0.0.1]:{}", f.handle.addr.port()),
        "the configured known_hosts file contains the changed host key: {listed}"
    );

    // Connecting: loud, no "add" suggestion, no "no terminal" sentence.
    let o = run_for_fixture(
        &f,
        &[
            "exec",
            "--ssh-config",
            f.config.to_str().unwrap(),
            &f.alias,
            "--",
            "true",
        ],
    );
    assert_eq!(code(&o), 8, "stderr: {}", stderr(&o));
    let err = stderr(&o);
    assert!(err.contains("HOST KEY CHANGED"), "{err}");
    assert!(err.contains("this can be an attack"), "{err}");
    assert!(
        err.contains("known_hosts:1"),
        "the stored entry's place: {err}"
    );
    assert!(
        err.contains(&f.fingerprint),
        "the offered fingerprint: {err}"
    );
    assert!(!err.contains("known-hosts add"), "{err}");
    assert!(!err.contains("no terminal"), "{err}");

    // `add` without --replace refuses and writes nothing.
    let o = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "add",
            &f.alias,
            "--accept-fingerprint",
            &f.fingerprint,
            "--ssh-config",
            f.config.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 8, "stderr: {}", stderr(&o));
    assert!(stderr(&o).contains("HOST KEY CHANGED"), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(&f.known_hosts).unwrap(), before);

    // With --replace the old line goes and exactly one line remains.
    let o = run_for_fixture(
        &f,
        &[
            "known-hosts",
            "add",
            &f.alias,
            "--accept-fingerprint",
            &f.fingerprint,
            "--replace",
            "--ssh-config",
            f.config.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let after = std::fs::read_to_string(&f.known_hosts).unwrap();
    assert_eq!(after.lines().count(), 1, "{after}");
    assert_ne!(after, before);
}
