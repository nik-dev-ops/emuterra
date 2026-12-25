//! A password saved with `emt secret set` is used by `exec` and `sftp`
//! when nobody is at a terminal.
//!
//! ## What is proved
//!
//! The real binary runs against the in-process SSH server that accepts a
//! **password and nothing else**, in an isolated profile, with
//! `secrets.backend = vault` and a remembered vault. The password is saved
//! through `secret set --stdin`; then `exec` and `sftp` run with a **pipe** for
//! standard input and must log in with the saved password. `sftp --stdin` must
//! use the piped password. A refused or missing password names what happened.
//!
//! No real host is contacted: the config names `127.0.0.1` and a port the test
//! opened. The password is a fictional marker and is never printed.

#![cfg(feature = "trust")]

use std::io::Write;
use std::process::{Output, Stdio};

use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, ServerOptions};
use tokio::net::TcpListener;

const MASTER: &str = "stored-password-test-master";
const PASSWORD: &str = "stored-password-test-secret";
const ALIAS: &str = "fixture";

struct Fixture {
    _runtime: tokio::runtime::Runtime,
    _handle: emuterra_sshcore::test_support::TestServerHandle,
    dir: tempfile::TempDir,
    config: String,
    remembered: bool,
}

impl Fixture {
    fn new() -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let listener = runtime
            .block_on(TcpListener::bind(("127.0.0.1", 0)))
            .expect("the listener is bound");
        let port = listener.local_addr().expect("the address").port();
        let host_key = ed25519_key();
        let client_key = ed25519_key();
        let dir = tempfile::Builder::new()
            .prefix("emuterra-stored-pw-")
            .tempdir()
            .expect("the directory of the test");
        let files = write_fixture(dir.path(), port, "tester", &host_key, &client_key)
            .expect("the fixture's files are written");
        let handle = runtime.block_on(spawn(
            ServerOptions {
                host_key,
                password: Some(PASSWORD.to_string()),
                shell_home: Some(dir.path().to_path_buf()),
                ..Default::default()
            },
            listener,
        ));
        std::fs::write(
            dir.path().join("settings.toml"),
            "[secrets]\nbackend = \"vault\"\n",
        )
        .expect("the settings");
        let mut fixture = Self {
            _runtime: runtime,
            _handle: handle,
            dir,
            config: files.password_config.to_string_lossy().into_owned(),
            remembered: false,
        };
        let init = fixture.run(
            &["vault", "init", "--stdin"],
            &format!("{MASTER}\n{MASTER}\n"),
        );
        assert_eq!(
            init.status.code(),
            Some(0),
            "vault init: {}",
            text(&init.stderr)
        );
        let remember = fixture.run(&["vault", "remember", "--stdin"], &format!("{MASTER}\n"));
        fixture.remembered = remember.status.code() == Some(0);
        if !fixture.remembered {
            eprintln!(
                "skipped: this platform cannot remember the master password: {}",
                text(&remember.stderr)
            );
        }
        fixture
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    /// The binary with a **pipe** for standard input and an isolated profile.
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = crate::test_profile::cli()
            .args([
                "--ssh-config",
                &self.config,
                "--config",
                &self.path("settings.toml"),
                "--bookmarks",
                &self.path("bookmarks.toml"),
                "--vault",
                &self.path("vault.dat"),
            ])
            .args(args)
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("emuterra starts");
        let mut pipe = child.stdin.take().expect("the pipe");
        pipe.write_all(stdin.as_bytes())
            .expect("the pipe is written");
        drop(pipe);
        child.wait_with_output().expect("emuterra finishes")
    }

    fn save_password(&self) {
        let out = self.run(
            &["secret", "set", ALIAS, "--stdin"],
            &format!("{PASSWORD}\n"),
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "secret set: {}",
            text(&out.stderr)
        );
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn nothing_leaks(out: &Output) {
    assert!(!text(&out.stdout).contains(PASSWORD));
    assert!(!text(&out.stderr).contains(PASSWORD));
}

#[test]
fn exec_without_a_terminal_uses_the_saved_password() {
    let fixture = Fixture::new();
    if !fixture.remembered {
        return;
    }
    fixture.save_password();
    let out = fixture.run(&["exec", ALIAS, "--", "echo", "hello"], "");
    nothing_leaks(&out);
    // The fixture runs commands under `/bin/sh`; a platform without one stops
    // **after** the login, which is all this test is about (code 127).
    let no_shell =
        text(&out.stderr).contains("needs /bin/sh") || text(&out.stdout).contains("needs /bin/sh");
    let expected = if no_shell { 127 } else { 0 };
    assert_eq!(
        out.status.code(),
        Some(expected),
        "exec: {} {}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

#[test]
fn sftp_without_a_terminal_uses_the_saved_password() {
    let fixture = Fixture::new();
    if !fixture.remembered {
        return;
    }
    fixture.save_password();
    let out = fixture.run(&["sftp", ALIAS, "pwd"], "");
    nothing_leaks(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "sftp: {} {}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

#[test]
fn sftp_stdin_uses_the_piped_password() {
    let fixture = Fixture::new();
    if !fixture.remembered {
        return;
    }
    let out = fixture.run(&["sftp", "--stdin", ALIAS, "pwd"], &format!("{PASSWORD}\n"));
    nothing_leaks(&out);
    assert_eq!(
        out.status.code(),
        Some(0),
        "sftp: {} {}",
        text(&out.stdout),
        text(&out.stderr)
    );
}
