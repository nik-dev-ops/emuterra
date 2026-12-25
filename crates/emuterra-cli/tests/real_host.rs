//! The transfer engine against a **real** `sshd`.
//!
//! ## What is under test
//!
//! Every other transfer test in this repository runs against the
//! **in-process** `russh` server of `emuterra-sshcore`'s `test-support`
//! feature. That proves the engine's own protocol — the SFTP requests, the
//! pipeline, the verification — but the server on the other end is one **this
//! repository wrote**, and it answers the way the tests assume.
//!
//! A real OpenSSH answers differently in the ways that matter: its own
//! `sftp-server` renames the part file with `posix-rename@openssh.com`, it
//! fills in the attributes a stand-in never bothers to fill in, and it
//! advertises **no** hash extension. The four tests below put the **real
//! binary** against a real server, and let the **server's own `sha256sum`**
//! say what arrived — the truth comes from the machine, not from the code
//! under test.
//!
//! ## The gate
//!
//! `EMUTERRA_REAL_ADDRESS` and `EMUTERRA_REAL_KEY` name the host and the key. Without them the
//! tests **skip**, and the skip **prints the name of the variable that is
//! missing**: a skip that says nothing is a test that was never run, and the
//! output has to say so.
//!
//! `EMUTERRA_REAL_USER` (default `root`) and `EMUTERRA_REAL_DIR` say who and where. **Nothing
//! outside `EMUTERRA_REAL_DIR` is touched**: every file these tests make is named
//! `rt-<test>-<pid>`, and every one of them is removed by the test itself and
//! by a guard that runs even when the test panics.
//!
//! ## The key
//!
//! The key's path is an **input**, never a constant: it is never written into
//! this tree and never printed. There is no password anywhere in this file —
//! the tests are key-only on purpose, and a test that could fall back to a
//! password is a test that stops testing the key.
//!
//! ## The measurements
//!
//! The round trips move **4 MiB**: big enough that the transfer is
//! *streamed* — the engine's window is 16 requests of 128 KiB, so a file that
//! fits in one window would never show the pipeline working — and small
//! enough that a run over a slow link is a run of seconds.

#![cfg(feature = "trust")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use sha2::{Digest, Sha256};

/// The alias the fixture's configuration uses.
const ALIAS: &str = "real-host";

/// How many bytes the round trips move: 4 MiB.
const FOUR_MIB: u64 = 4 * 1024 * 1024;

// ---------------------------------------------------------------------------
// The gate
// ---------------------------------------------------------------------------

/// The host and the key, or `None` with the reason on stderr.
///
/// The address and the key are the **only** way to name the machine: neither
/// is written into this tree, so a run on somebody else's computer cannot
/// touch a computer it does not own.
fn gate() -> Option<(String, PathBuf)> {
    let address = std::env::var("EMUTERRA_REAL_ADDRESS")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let key = std::env::var("EMUTERRA_REAL_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    match (address, key) {
        (Some(address), Some(key)) => Some((address, PathBuf::from(key))),
        (address, key) => {
            if address.is_none() {
                eprintln!("skipping: `EMUTERRA_REAL_ADDRESS` is not set");
            }
            if key.is_none() {
                eprintln!("skipping: `EMUTERRA_REAL_KEY` is not set");
            }
            None
        }
    }
}

// ---------------------------------------------------------------------------
// The host
// ---------------------------------------------------------------------------

/// The host's own `ssh` — the key, the address and the user.
///
/// The system client is used for the things the **product** does not do: make
/// a file on the host, hash it there, and change it there. The transfers
/// themselves go through `emuterra`, which is the code under test.
#[derive(Clone)]
struct Ssh {
    /// The address of the host.
    address: String,
    /// The user on the host.
    user: String,
    /// The private key.
    key: PathBuf,
    /// The trust store of **this** client — its own file, so that the two
    /// clients cannot fight over one.
    known_hosts: PathBuf,
}

impl Ssh {
    /// Runs one command on the host.
    ///
    /// `BatchMode=yes` is what keeps a failure a failure: without it the
    /// client would **ask** for a password on a terminal that is not there,
    /// and the test would hang instead of failing.
    fn run(&self, command: &str) -> Output {
        Command::new("ssh")
            .arg("-i")
            .arg(&self.key)
            .args(["-o", "IdentitiesOnly=yes"])
            .args(["-o", "StrictHostKeyChecking=accept-new"])
            .arg("-o")
            .arg(format!("UserKnownHostsFile={}", self.known_hosts.display()))
            .args(["-o", "BatchMode=yes"])
            .args(["-o", "ConnectTimeout=15"])
            .arg(format!("{}@{}", self.user, self.address))
            .arg(command)
            .output()
            .expect("ssh runs")
    }
}

/// Everything one test needs: the host, the key, and the files the client
/// reads.
struct RealHost {
    /// The system client — for the things the product does not do.
    ssh: Ssh,
    /// The directory the tests may write in, on the host.
    remote_dir: String,
    /// The scratch directory on this machine.
    local: tempfile::TempDir,
    /// The client's own ssh config.
    ssh_config: PathBuf,
    /// The client's own settings.
    settings: PathBuf,
    /// The client's own bookmarks — so that the run touches nobody's.
    bookmarks: PathBuf,
    /// The client's own vault — so that the run touches nobody's.
    vault: PathBuf,
}

impl RealHost {
    /// The host, or `None` with the reason printed.
    fn new() -> Option<RealHost> {
        let (address, key) = gate()?;
        let user = std::env::var("EMUTERRA_REAL_USER")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "root".to_string());
        let remote_dir = std::env::var("EMUTERRA_REAL_DIR")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "/tmp/emuterra-test".to_string());

        let local = tempfile::Builder::new()
            .prefix("emuterra-real-host-")
            .tempdir()
            .expect("the scratch directory");
        let known_hosts = local.path().join("known_hosts.ssh");
        let ssh_config = local.path().join("ssh_config");
        let settings = local.path().join("settings.toml");
        let bookmarks = local.path().join("bookmarks.toml");
        let vault = local.path().join("vault.dat");

        // The config names the host, the key and the trust store. The paths are
        // written with `/` on every platform: OpenSSH accepts it everywhere,
        // and the product's own parser keeps the value as it is written, so a
        // `C:\…` would name a path with a backslash in it.
        std::fs::write(
            &ssh_config,
            format!(
                "Host {ALIAS}\n    HostName {address}\n    User {user}\n    \
                 IdentityFile {key}\n    IdentitiesOnly yes\n    \
                 StrictHostKeyChecking accept-new\n    UserKnownHostsFile {known_hosts}\n",
                key = slash(&key),
                known_hosts = slash(&known_hosts),
            ),
        )
        .expect("the ssh config");

        // The settings are the test's own: `transfer.verify` is the level the
        // plain round trips run at, and the journal is written **here** so that
        // the run leaves nothing in the person's own configuration directory.
        //
        // The credential store is the **vault** — the file in this scratch
        // directory — and not the OS keyring: the tests authenticate with a
        // key and ask for nothing, and a test that reaches into the
        // person's own keyring is a test that touches somebody's machine.
        //
        // The engine's own defaults — 16 requests in flight, 128 KiB each —
        // are what run: nothing here changes them.
        std::fs::write(
            &settings,
            format!(
                "transfer.verify = \"length\"\ntransfer.journal_path = \"{}\"\n\
                 secrets.backend = \"vault\"\n",
                slash(&local.path().join("transfers.json"))
            ),
        )
        .expect("the settings");

        Some(RealHost {
            ssh: Ssh {
                address,
                user,
                key,
                known_hosts,
            },
            remote_dir: remote_dir.trim_end_matches('/').to_string(),
            local,
            ssh_config,
            settings,
            bookmarks,
            vault,
        })
    }

    /// Runs the **real binary** — the program a script would run.
    fn cli(&self, args: &[&str]) -> Output {
        let settings = self.settings.to_string_lossy().into_owned();
        let ssh_config = self.ssh_config.to_string_lossy().into_owned();
        let bookmarks = self.bookmarks.to_string_lossy().into_owned();
        let vault = self.vault.to_string_lossy().into_owned();
        crate::test_profile::cli()
            .args(["--config", &settings])
            .args(["--ssh-config", &ssh_config])
            .args(["--bookmarks", &bookmarks])
            .args(["--vault", &vault])
            .args(args)
            .env("NO_COLOR", "1")
            .output()
            .expect("emuterra starts")
    }

    /// The path of a file this test owns, on the host.
    fn remote_path(&self, name: &str) -> String {
        format!("{}/{}", self.remote_dir, name)
    }

    /// The hash the **host** computes for a file of its own.
    ///
    /// The server's own `sha256sum`, not the product's checksum: the point of
    /// the comparison is that the two sides do not share a line of code.
    fn host_sha256(&self, path: &str) -> String {
        let output = self.ssh.run(&format!("sha256sum -- {}", quote(path)));
        assert!(
            output.status.success(),
            "the host hashes the file: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        let digest = text
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            digest.len(),
            64,
            "the host answered with a sha256 and not with something else: {text}"
        );
        digest
    }

    /// A guard that removes the remote files when it goes out of scope.
    fn guard(&self, paths: &[String]) -> RemoteGuard {
        RemoteGuard {
            ssh: self.ssh.clone(),
            paths: paths.to_vec(),
        }
    }
}

/// The name of a file this test owns, on the host.
///
/// `rt-<test>-<pid>`: the prefix says what the file is, the test's own name
/// says which test made it, and the pid says which **run** made it — two
/// runs of the suite at the same time must not fight over one file.
fn owned_name(test: &str) -> String {
    format!("rt-{test}-{}", std::process::id())
}

/// Removes the remote files when it is dropped.
///
/// The guard is what makes the cleanup **certain**: a test that panics
/// before its last line would otherwise leave four megabytes on somebody's
/// server. The removal happens in `Drop`, so it runs on the panic path too.
struct RemoteGuard {
    /// The client that does the removal.
    ssh: Ssh,
    /// The paths to remove — every one of them a path this test made.
    paths: Vec<String>,
}

impl Drop for RemoteGuard {
    fn drop(&mut self) {
        if self.paths.is_empty() {
            return;
        }
        let quoted: Vec<String> = self.paths.iter().map(|path| quote(path)).collect();
        // `rm -rf` on a path the test owns, and nothing else: every path in
        // the list carries the `rt-` prefix and the pid of this run.
        let _ = self.ssh.run(&format!("rm -rf -- {}", quoted.join(" ")));
    }
}

// ---------------------------------------------------------------------------
// The small helpers
// ---------------------------------------------------------------------------

/// A path in the form the ssh config and the settings write, on every
/// platform.
fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A path in the form a shell reads as **one** path.
fn quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// The exit code of a finished process.
fn code_of(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

/// What the program wrote to stdout.
fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// What the program wrote to stderr.
fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The JSON document the program printed on stdout.
fn json_of(output: &Output) -> serde_json::Value {
    serde_json::from_str(&stdout_of(output)).unwrap_or_else(|error| {
        panic!(
            "the output is not JSON ({error})\nstdout: {}\nstderr: {}",
            stdout_of(output),
            stderr_of(output)
        )
    })
}

/// The sha256 of a file of this machine.
fn sha256_of(path: &Path) -> String {
    let bytes = std::fs::read(path)
        .unwrap_or_else(|error| panic!("the file {} could not be read: {error}", path.display()));
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The size of a file of this machine.
fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path)
        .unwrap_or_else(|error| {
            panic!("the file {} could not be measured: {error}", path.display())
        })
        .len()
}

/// How fast a transfer ran, in MiB per second.
///
/// The number is **printed and not asserted**: a link's speed is the link's
/// business, and a test that failed because the network was slow would be a
/// test about the network. What the number is for is the record — a run that
/// moved four megabytes in a tenth of a second and a run that moved them in
/// ten seconds make the same claim about the bytes, and the claim is in the
/// hashes.
fn report_speed(what: &str, bytes: u64, elapsed: std::time::Duration) {
    let seconds = elapsed.as_secs_f64();
    let mib = bytes as f64 / (1024.0 * 1024.0);
    eprintln!(
        "{what}: {bytes} bytes in {seconds:.2} s — {:.2} MiB/s",
        mib / seconds
    );
}

/// The level, the answer and the note of one file's verification.
fn verification_line(file: &serde_json::Value) -> String {
    let level = file["verification"]["level"].as_str().unwrap_or("?");
    let passed = file["verification"]["passed"].as_bool().unwrap_or(false);
    let note = file["verification"]["note"].as_str().unwrap_or("");
    if note.is_empty() {
        format!("{level}: passed={passed}")
    } else {
        format!("{level}: passed={passed} — {note}")
    }
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// A file that comes down from a real server is the file that was there.
///
/// The JSON is part of the claim, because it is what a script reads: the
/// file's state is `done`, every byte moved, and the verification says it
/// passed.
#[test]
fn a_get_round_trip_holds_over_a_real_server() {
    let Some(host) = RealHost::new() else {
        return;
    };
    let name = owned_name("a_get_round_trip_holds_over_a_real_server");
    let remote = host.remote_path(&name);
    let _guard = host.guard(std::slice::from_ref(&remote));

    // The file is made **on the host**, by the host's own tools.
    let made = host.ssh.run(&format!(
        "dd if=/dev/urandom of={} bs=1048576 count=4 status=none",
        quote(&remote)
    ));
    assert!(
        made.status.success(),
        "the file is made on the host: {}",
        String::from_utf8_lossy(&made.stderr)
    );
    let expected = host.host_sha256(&remote);

    // And it comes down.
    let destination = host.local.path().join("down");
    std::fs::create_dir_all(&destination).expect("the destination");
    let started = std::time::Instant::now();
    let output = host.cli(&[
        "get",
        "--json",
        &format!("{ALIAS}:{remote}"),
        &destination.to_string_lossy(),
    ]);
    report_speed("the download", FOUR_MIB, started.elapsed());
    assert_eq!(
        code_of(&output),
        0,
        "the download has to succeed: {}{}",
        stdout_of(&output),
        stderr_of(&output)
    );

    let document = json_of(&output);
    assert_eq!(document["command"], "get", "the JSON names the command");
    let files = document["files"].as_array().expect("the files");
    assert_eq!(files.len(), 1, "one file was moved: {files:?}");
    let file = &files[0];
    assert_eq!(file["state"], "done", "the file made it: {file}");
    assert_eq!(file["done"], FOUR_MIB, "every byte moved: {file}");
    assert_eq!(file["total"], FOUR_MIB, "the file was that long: {file}");
    assert_eq!(
        file["verification"]["level"], "length",
        "the settings' own level is the one that ran: {file}"
    );
    assert_eq!(
        file["verification"]["passed"], true,
        "the verification passed: {file}"
    );

    // The bytes that came down are the bytes that were there.
    let arrived = destination.join(&name);
    assert_eq!(
        size_of(&arrived),
        FOUR_MIB,
        "the file that came down is the whole file"
    );
    assert_eq!(
        sha256_of(&arrived),
        expected,
        "the hash of the file that came down is the host's own hash"
    );
}

/// A file that goes up to a real server is the file that was sent — and it
/// comes back the same.
///
/// The claim is made **both ways**, because a backend that only reads is not a
/// backend: up, the host's own `sha256sum`; down, the hash of the file that
/// came back. The three hashes are one.
#[test]
fn a_put_round_trip_holds_over_a_real_server() {
    let Some(host) = RealHost::new() else {
        return;
    };
    let name = owned_name("a_put_round_trip_holds_over_a_real_server");
    let remote = host.remote_path(&name);
    let _guard = host.guard(std::slice::from_ref(&remote));

    // Four megabytes of bytes, made here.
    let source = host.local.path().join("up.bin");
    let bytes: Vec<u8> = (0..FOUR_MIB).map(|index| (index % 251) as u8).collect();
    std::fs::write(&source, &bytes).expect("the local file");
    let expected = sha256_of(&source);

    // Up.
    let started = std::time::Instant::now();
    let output = host.cli(&[
        "put",
        "--json",
        &source.to_string_lossy(),
        &format!("{ALIAS}:{remote}"),
    ]);
    report_speed("the upload", FOUR_MIB, started.elapsed());
    assert_eq!(
        code_of(&output),
        0,
        "the upload has to succeed: {}{}",
        stdout_of(&output),
        stderr_of(&output)
    );
    let document = json_of(&output);
    assert_eq!(document["command"], "put", "the JSON names the command");
    let files = document["files"].as_array().expect("the files");
    assert_eq!(files.len(), 1, "one file was moved: {files:?}");
    let file = &files[0];
    assert_eq!(file["state"], "done", "the file made it: {file}");
    assert_eq!(file["done"], FOUR_MIB, "every byte moved: {file}");
    assert_eq!(file["total"], FOUR_MIB, "the file was that long: {file}");
    assert_eq!(
        file["verification"]["passed"], true,
        "the verification passed: {file}"
    );

    // The host's own hash of the file that arrived.
    assert_eq!(
        host.host_sha256(&remote),
        expected,
        "the host's own sha256 of the file that arrived is the hash of the file that went"
    );

    // And back down again.
    let back = host.local.path().join("back");
    std::fs::create_dir_all(&back).expect("the destination");
    let started = std::time::Instant::now();
    let output = host.cli(&[
        "get",
        "--json",
        &format!("{ALIAS}:{remote}"),
        &back.to_string_lossy(),
    ]);
    report_speed("the download", FOUR_MIB, started.elapsed());
    assert_eq!(
        code_of(&output),
        0,
        "the download has to succeed: {}{}",
        stdout_of(&output),
        stderr_of(&output)
    );
    let arrived = back.join(&name);
    assert_eq!(
        size_of(&arrived),
        FOUR_MIB,
        "the file that came back is the whole file"
    );
    assert_eq!(
        sha256_of(&arrived),
        expected,
        "the three hashes are one: here, on the host, and back"
    );
}

/// The verification levels answer **honestly** over a real server.
///
/// A real OpenSSH is the server that makes the claim sharp, because it advertises **no** hash
/// extension and because its `sftp-server` is not this repository's own.
///
/// ## What the levels said over a real server
///
/// | the run | the level that ran | the answer |
/// |---|---|---|
/// | `get` | `local` | passed, and nothing had to be said |
/// | `get` | `length` | passed, and nothing had to be said |
/// | `get` | `full` | passed, and nothing had to be said |
/// | `put` | `local` | passed, **with the note** that the destination is on the server, so the length was compared instead of the hash |
/// | `put` | `full` | passed, and nothing had to be said |
/// | `put` | `remote-hash` | passed as `length`, **with the note** that the server does not advertise a hash extension |
///
/// ## The one thing a reader may expect and must not find
///
/// **A download at `full` cannot report a difference, and that is not a
/// defect.** For a download the destination is on **this** machine, so the
/// two sides of the comparison are the bytes that left the server and the
/// bytes that landed — the **same file**, and the hash of a file with itself
/// is equal. The level that compares a hash against a **remote** destination
/// is `full` on an **upload**, where the destination is read back from the
/// server; that one is checked here too, and it passes with the hashes
/// equal.
///
/// So a server-side change that a `length` comparison cannot see is not
/// something a download can be caught by. The test below says so rather than
/// pretending otherwise: the file on the host is shortened by one byte, the
/// download at `length` **passes** — the two sizes do match — and the bytes
/// that came down are the server's bytes, hash for hash.
#[test]
fn the_verify_levels_answer_honestly_over_a_real_server() {
    let Some(host) = RealHost::new() else {
        return;
    };
    let name = owned_name("the_verify_levels_answer_honestly_over_a_real_server");
    let remote = host.remote_path(&name);
    let _guard = host.guard(std::slice::from_ref(&remote));

    // The file is made here and put up: four megabytes of bytes this test
    // owns, on the server under this test's own name.
    let source = host.local.path().join("levels.bin");
    let bytes: Vec<u8> = (0..FOUR_MIB).map(|index| (index % 241) as u8).collect();
    std::fs::write(&source, &bytes).expect("the local file");
    let original = sha256_of(&source);

    let put = host.cli(&[
        "put",
        "--json",
        &source.to_string_lossy(),
        &format!("{ALIAS}:{remote}"),
    ]);
    assert_eq!(
        code_of(&put),
        0,
        "the upload has to succeed: {}{}",
        stdout_of(&put),
        stderr_of(&put)
    );
    assert_eq!(
        host.host_sha256(&remote),
        original,
        "the file on the host is the file that went up"
    );

    // **`local` on a download** — the destination is on this machine, so the
    // bytes that left the server are compared with the bytes that landed.
    let down = host.local.path().join("down");
    std::fs::create_dir_all(&down).expect("the destination");
    let get = host.cli(&[
        "get",
        "--json",
        "--verify",
        "local",
        &format!("{ALIAS}:{remote}"),
        &down.to_string_lossy(),
    ]);
    assert_eq!(
        code_of(&get),
        0,
        "the download at `local` has to succeed: {}{}",
        stdout_of(&get),
        stderr_of(&get)
    );
    let file = &json_of(&get)["files"][0];
    eprintln!("get --verify local: {}", verification_line(file));
    assert_eq!(file["state"], "done", "the file made it: {file}");
    assert_eq!(
        file["verification"]["level"], "local",
        "the level that ran is the one that was asked for: {file}"
    );
    assert_eq!(
        file["verification"]["passed"], true,
        "the comparison passed: {file}"
    );
    assert_eq!(
        file["verification"]["note"],
        serde_json::Value::Null,
        "nothing had to be said: the level compared what it promised: {file}"
    );
    assert_eq!(
        sha256_of(&down.join(&name)),
        original,
        "the file that came down is the file that was there"
    );

    // **The server's own file changes** — one byte less, and the host's own
    // hash says so.
    let shortened = FOUR_MIB - 1;
    let changed = host
        .ssh
        .run(&format!("truncate -s {} -- {}", shortened, quote(&remote)));
    assert!(
        changed.status.success(),
        "the file is changed on the host: {}",
        String::from_utf8_lossy(&changed.stderr)
    );
    let after_change = host.host_sha256(&remote);
    assert_ne!(
        after_change, original,
        "the host's own hash says the file on the host is a different file now"
    );

    // **`length` on the same download** — the level compares the two sizes,
    // and the two sizes **do** match: the file that comes down is the file
    // the server has, and the server's length is what it is.
    //
    // The level is honest about what it compared, and the honest answer here
    // is "the sizes match" — which is **not** the claim "the bytes are the
    // same". The file that comes down is the server's file, byte for byte,
    // and the hash below proves it: the level is narrow, and the transfer is
    // not.
    let narrowed = host.local.path().join("narrowed");
    std::fs::create_dir_all(&narrowed).expect("the destination");
    let get = host.cli(&[
        "get",
        "--json",
        "--verify",
        "length",
        &format!("{ALIAS}:{remote}"),
        &narrowed.to_string_lossy(),
    ]);
    assert_eq!(
        code_of(&get),
        0,
        "the download at `length` has to succeed: {}{}",
        stdout_of(&get),
        stderr_of(&get)
    );
    let file = &json_of(&get)["files"][0];
    eprintln!("get --verify length: {}", verification_line(file));
    assert_eq!(file["state"], "done", "the file made it: {file}");
    assert_eq!(
        file["verification"]["level"], "length",
        "the level that ran is the one that was asked for: {file}"
    );
    assert_eq!(
        file["verification"]["passed"], true,
        "the two sizes matched: {file}"
    );
    let arrived = narrowed.join(&name);
    assert_eq!(
        size_of(&arrived),
        shortened,
        "the length that came down is the server's length"
    );
    assert_eq!(
        sha256_of(&arrived),
        after_change,
        "the bytes that came down are the bytes the server has — the level is \
         narrow, the transfer is not"
    );

    // **`full` on the same download** — the destination is on **this**
    // machine, so the two sides of the comparison are the bytes that left the
    // server and the bytes that landed: the **same file**. The level reads
    // the server's file back and hashes it, and the hashes are equal — a
    // download at `full` cannot report a difference, and the test says so
    // instead of pretending it can.
    let full = host.local.path().join("full");
    std::fs::create_dir_all(&full).expect("the destination");
    let get = host.cli(&[
        "get",
        "--json",
        "--verify",
        "full",
        &format!("{ALIAS}:{remote}"),
        &full.to_string_lossy(),
    ]);
    assert_eq!(
        code_of(&get),
        0,
        "the download at `full` has to succeed: {}{}",
        stdout_of(&get),
        stderr_of(&get)
    );
    let file = &json_of(&get)["files"][0];
    eprintln!("get --verify full: {}", verification_line(file));
    assert_eq!(file["state"], "done", "the file made it: {file}");
    assert_eq!(
        file["verification"]["level"], "full",
        "the level that ran is the one that was asked for: {file}"
    );
    assert_eq!(
        file["verification"]["passed"], true,
        "the two hashes matched: {file}"
    );
    assert_eq!(
        file["verification"]["note"],
        serde_json::Value::Null,
        "nothing had to be said: the level compared what it promised: {file}"
    );
    assert_eq!(
        sha256_of(&full.join(&name)),
        after_change,
        "the bytes that came down are the bytes the server has"
    );

    // **`local` on an upload** — the destination is on the **server**, and
    // the bytes that landed there cannot be hashed on this machine. The level
    // says so instead of answering with the length and pretending.
    let put = host.cli(&[
        "put",
        "--json",
        "--verify",
        "local",
        &source.to_string_lossy(),
        &format!("{ALIAS}:{remote}"),
    ]);
    assert_eq!(
        code_of(&put),
        0,
        "the upload at `local` has to succeed: {}{}",
        stdout_of(&put),
        stderr_of(&put)
    );
    let file = &json_of(&put)["files"][0];
    eprintln!("put --verify local: {}", verification_line(file));
    assert_eq!(
        file["verification"]["level"], "local",
        "the level that ran is the one that was asked for: {file}"
    );
    let note = file["verification"]["note"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        note.contains("the destination is on the server")
            && note.contains("the length was compared instead of the hash"),
        "the level has to say what it compared instead of the hash: {note}"
    );
    assert_eq!(
        file["verification"]["passed"], true,
        "the level it fell back to did pass: {file}"
    );

    // **`full` on the same upload** — the destination is read **back** from
    // the server and hashed, so the two hashes are compared for real. There
    // is nothing to say this time: the level did what it promised.
    let put = host.cli(&[
        "put",
        "--json",
        "--verify",
        "full",
        &source.to_string_lossy(),
        &format!("{ALIAS}:{remote}"),
    ]);
    assert_eq!(
        code_of(&put),
        0,
        "the upload at `full` has to succeed: {}{}",
        stdout_of(&put),
        stderr_of(&put)
    );
    let file = &json_of(&put)["files"][0];
    eprintln!("put --verify full: {}", verification_line(file));
    assert_eq!(file["state"], "done", "the file made it: {file}");
    assert_eq!(
        file["verification"]["level"], "full",
        "the level that ran is the one that was asked for: {file}"
    );
    assert_eq!(
        file["verification"]["passed"], true,
        "the two hashes matched: {file}"
    );
    assert_eq!(
        file["verification"]["note"],
        serde_json::Value::Null,
        "nothing had to be said: the level compared what it promised: {file}"
    );
    assert_eq!(
        host.host_sha256(&remote),
        original,
        "the file on the host is the file that went up"
    );

    // **`remote-hash`** asks the server for its own hash — through an
    // extension a real OpenSSH does not advertise. The level has to say that
    // it fell back, and it has to say it in the JSON a script reads.
    let put = host.cli(&[
        "put",
        "--json",
        "--verify",
        "remote-hash",
        &source.to_string_lossy(),
        &format!("{ALIAS}:{remote}"),
    ]);
    assert_eq!(
        code_of(&put),
        0,
        "the upload at `remote-hash` has to succeed: {}{}",
        stdout_of(&put),
        stderr_of(&put)
    );
    let file = &json_of(&put)["files"][0];
    eprintln!("put --verify remote-hash: {}", verification_line(file));
    let note = file["verification"]["note"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        note.contains("the server does not advertise a hash extension")
            && note.contains("the length was compared instead of the hash"),
        "the level has to say that the server cannot hash for it: {note}"
    );
}

/// A folder comes down as a **tree**, with its own name and its own files.
///
/// `emt get` takes a path, and a folder is a path.
///
/// The three files are made **on the host**, so the tree that comes down is a
/// tree the server had, and not one the client made on the way.
#[test]
fn a_folder_moves_as_a_tree_over_a_real_server() {
    let Some(host) = RealHost::new() else {
        return;
    };
    let folder = format!("rt-tree-{}", std::process::id());
    let remote = host.remote_path(&folder);
    let _guard = host.guard(std::slice::from_ref(&remote));

    // The folder and its three files, made on the host.
    let made = host.ssh.run(&format!(
        "mkdir -p -- {} && head -c 100 /dev/urandom > {} && head -c 2000 /dev/urandom > {} && \
         head -c 30 /dev/urandom > {}",
        quote(&remote),
        quote(&format!("{remote}/a")),
        quote(&format!("{remote}/b")),
        quote(&format!("{remote}/c")),
    ));
    assert!(
        made.status.success(),
        "the folder is made on the host: {}",
        String::from_utf8_lossy(&made.stderr)
    );

    // And it comes down.
    let destination = host.local.path().join("down");
    std::fs::create_dir_all(&destination).expect("the destination");
    let output = host.cli(&[
        "get",
        "--json",
        &format!("{ALIAS}:{remote}"),
        &destination.to_string_lossy(),
    ]);
    assert_eq!(
        code_of(&output),
        0,
        "the download has to succeed: {}{}",
        stdout_of(&output),
        stderr_of(&output)
    );

    // The tree lands **under its own name** inside the destination — the way
    // `scp -r` puts a folder into a directory.
    let tree = destination.join(&folder);
    assert!(
        tree.is_dir(),
        "the tree landed under its own name: {}",
        destination.display()
    );
    for (name, size) in [("a", 100u64), ("b", 2000), ("c", 30)] {
        let file = tree.join(name);
        assert!(file.is_file(), "{name} is in the tree: {}", tree.display());
        assert_eq!(
            size_of(&file),
            size,
            "{name} is the size it was on the host"
        );
    }

    // The JSON names every file of the tree, and every one of them is done.
    let document = json_of(&output);
    let files = document["files"].as_array().expect("the files");
    assert_eq!(files.len(), 3, "the three files of the tree: {files:?}");
    for file in files {
        assert_eq!(file["state"], "done", "the file made it: {file}");
        assert_eq!(
            file["verification"]["passed"], true,
            "the verification passed: {file}"
        );
    }
}
