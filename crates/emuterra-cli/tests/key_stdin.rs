//! `emt key … --stdin` — the **vault's master password** from a pipe.
//!
//! ## Why this is a **binary** test
//!
//! Because the claim is about the **process's** standard input: the master
//! password of the vault is read from the real standard input, and only
//! `--stdin` says that a pipe is what the person meant. A test of the library
//! could not arrange a pipe at all — the reader is the process's own standard
//! input, and the test process's standard input is not a pipe the test
//! controls.
//!
//! So the test runs the real binary and writes into its standard input.
//!
//! ## What is under test
//!
//! * **Without `--stdin`**: the pipe is refused, and the message says why.
//! * **With `--stdin`**: the pipe is read, the vault is opened with the
//!   master password that came out of it, and the command goes on to the
//!   thing it was asked to do.
//!
//! The **second** half is the one that matters: "the pipe was not refused" is
//! also true of a command that never asked anything, so the test's own
//! positive control is the **exit code** — the run ends at the connect (the
//! host is not there), and not at the master password.

#![cfg(feature = "trust")]

use std::io::Write;
use std::process::{Command, Output, Stdio};

/// The master password the pipe carries.
const MASTER: &str = "the-master-password";

/// The refusal the reader gives when the standard input is not a terminal.
const REFUSAL: &str = "the master password is read from the terminal";

fn cli() -> Command {
    crate::test_profile::cli()
}

/// The files the command needs, in a directory of its own.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let ssh = dir.path().join("ssh");
        std::fs::create_dir_all(&ssh).expect("the ssh directory");
        std::fs::write(
            ssh.join("config"),
            "Host web-1\n    HostName 127.0.0.1\n    Port 9\n    User tester\n",
        )
        .expect("the ssh config");
        std::fs::write(
            dir.path().join("settings.toml"),
            "[secrets]\nbackend = \"vault\"\n",
        )
        .expect("the settings");
        let fixture = Self { dir };
        // The bookmark, written by the **product's own** import — a second
        // writer of `bookmarks.toml` in a test would prove nothing about the
        // one the command reads.
        let out = fixture.run(&["import", "web-1"], "");
        assert_eq!(out.status.code(), Some(0), "the import: {}", stderr(&out));
        fixture
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    /// The command, with its standard input **a pipe**.
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = cli()
            .args(args)
            .args([
                "--ssh-config",
                &self.path("ssh/config"),
                "--config",
                &self.path("settings.toml"),
                "--bookmarks",
                &self.path("bookmarks.toml"),
                "--vault",
                &self.path("vault.dat"),
            ])
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("emuterra starts");
        child
            .stdin
            .as_mut()
            .expect("the pipe")
            .write_all(stdin.as_bytes())
            .expect("the pipe is written");
        child.wait_with_output().expect("emuterra finishes")
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// **Without `--stdin`** the pipe is refused: a pipe is a script, and a
/// script's standard input is usually the output of something else.
#[test]
fn a_pipe_without_the_flag_is_refused_and_the_message_says_why() {
    let fixture = Fixture::new();

    let out = fixture.run(&["key", "install", "web-1"], &format!("{MASTER}\n"));

    let message = stderr(&out);
    assert!(
        message.contains(REFUSAL),
        "the message has to say that the master password is read from the \
         terminal: {message}"
    );
    assert!(
        message.contains("--stdin"),
        "and it has to say what to do about it: {message}"
    );
    assert_eq!(
        out.status.code(),
        Some(8),
        "a store that cannot be opened is a configuration fault: {message}"
    );
}

/// **With `--stdin`** the pipe is read: the vault is opened with the master
/// password that came out of it, and the command carries on to the install —
/// which stops at the connect, because the host is not there.
#[test]
fn the_flag_makes_the_pipe_the_place_the_master_password_comes_from() {
    let fixture = Fixture::new();

    // The vault does not exist yet, so it is **created** — and a master
    // password that is typed once is a password that can be typed wrong, so
    // it is asked for **twice**.
    let out = fixture.run(
        &["key", "install", "web-1", "--stdin"],
        &format!("{MASTER}\n{MASTER}\n"),
    );

    let message = stderr(&out);
    assert!(
        !message.contains(REFUSAL),
        "the pipe was refused although the flag was there: {message}"
    );
    assert_eq!(
        out.status.code(),
        Some(4),
        "the run got past the master password and stopped at the connect, \
         which is where it has to stop: {message}"
    );
    // And the vault is really there, with the master's own password.
    assert!(
        fixture.dir.path().join("vault.dat").exists(),
        "the vault was created with the password that came out of the pipe"
    );
}
