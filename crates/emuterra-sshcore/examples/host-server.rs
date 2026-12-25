//! A **real SSH server** on `127.0.0.1`, for the photographs.
//!
//! ## What it is for
//!
//! The pictures that show a **real connect** — the
//! unknown-host panel, the password panel and the open session — need a server
//! that behaves like one: a key exchange, an authentication, a PTY and a shell.
//! The in-process fixture the tests use ([`emuterra_sshcore::test_support`]) is
//! exactly that, but it lives **inside** a test process, and a photograph needs
//! the server and the window to be **two processes on the same machine** — on
//! the Windows side, because a native `.exe` cannot be photographed from Linux.
//!
//! So this program is the same fixture, as a program: it raises the server,
//! writes the files a client needs (an `ssh/config`, a `known_hosts`, a private
//! key), prints the port and then serves until it is killed.
//!
//! ## What it writes, and why three configs
//!
//! Three photographs, three **states** of the same host, and each state needs
//! its own configuration:
//!
//! | File | The state it produces |
//! |---|---|
//! | `unknown.config` | the host key is **not** in `known_hosts` — the window asks |
//! | `password.config` | the host key **is** known and the server wants a password — the window asks for one |
//! | `session.config` | the host key is known and the client has a key the server accepts — the session opens |
//!
//! ## The rules it obeys
//!
//! * **`127.0.0.1` only**, and the port is ephemeral unless `--port` says
//!   otherwise. The rule "no real host" is not a preference here: this program's
//!   output is copied into a picture.
//! * **Example names only** — the user is `tester` unless `--user` says
//!   otherwise, and the alias is `fixture`.
//! * **The password is a fixture's**, written down here and in the config, and
//!   it is not a secret of anything: it is the password of a server that exists
//!   only while this program runs.
//!
//! ## Usage
//!
//! ```text
//! host-server --dir <DIR> [--port N] [--user NAME] [--password TEXT]
//!              [--aliases N] [--exec-reply TEXT]
//! ```
//!
//! The paths written into the configuration files are the ones `--dir` was
//! given, spelled with `/`: the program runs on the side that reads them, and
//! a Windows path in, a Windows path out — with the separators the
//! `ssh/config` parser reads.
//!
//! ## The two flags the **budget rows** need
//!
//! `--aliases N` writes `<DIR>/aliases.config`: **N** `Host` blocks
//! (`web-1` … `web-N`), every one of them on the **same** loopback port, with
//! the fixture's own `known_hosts` and `IdentityFile`. It exists because the
//! row `cli_run_45_hosts` is a run over **45** hosts, and a run needs a
//! config that names 45 hosts.
//!
//! **One server serves all of them**, and the reason is the fixture's own
//! shape: the table of the commands it is asked to run is keyed by the
//! **channel number**, and that number is counted **per connection** — so two
//! connections of the *same* server would overwrite each other's command.
//! The table is only used by the fixture's **shell mode**; with
//! `--exec-reply` the server answers every `exec` with a fixed text and a
//! status of `0`, and **nothing is kept per connection** — so one server can
//! serve every alias of a run at the same time.
//!
//! `--exec-reply TEXT` is that answer. Without it the server does not answer
//! `exec` at all, which is what the photographs want (they open a **shell**,
//! not a command).

use std::path::PathBuf;

use tokio::net::TcpListener;

use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, ServerOptions};

/// The address the server listens on. **The loopback and nothing else.**
const LOOPBACK: &str = "127.0.0.1";

/// The user the client authenticates as.
const DEFAULT_USER: &str = "tester";

/// The password the server accepts.
///
/// A **fixture's** password, written down in a file that is committed nowhere
/// and read by nobody but the two programs in this proof. It is not a secret:
/// the server it opens exists only while this program runs, on the loopback,
/// and dies with it.
const DEFAULT_PASSWORD: &str = "fixture-password";

/// The text the server sends when a shell is requested.
///
/// It exists so the photograph of the open session shows **something that
/// crossed the connection**: a pane with nothing in it is a photograph of an
/// empty pane, and it cannot be told apart from a photograph of a session that
/// never came up.
const GREETING: &str = "emuterra fixture server: this line crossed a real SSH connection.\r\n";

/// The name of the file the `--aliases` flag writes.
const ALIASES_FILE: &str = "aliases.config";

/// The name of the file the `--kbdint` flag writes.
const KBDINT_FILE: &str = "kbdint.config";

/// The one prompt the `--kbdint` server asks, and the answer it accepts.
///
/// The answer is a **fixture's** one-time code — the fake second factor of a
/// server that exists while this program runs. The prompt is echoed, which is
/// what a one-time code looks like; the panel that asks it is the picture.
const KBDINT_PROMPT: &str = "Verification code: ";
const KBDINT_ANSWER: &str = "000000";

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = match value(&args, "--dir") {
        Some(d) => PathBuf::from(d),
        None => {
            eprintln!("host-server: --dir <DIR> is where the fixture files are written");
            return std::process::ExitCode::from(2);
        }
    };
    let port = match value(&args, "--port") {
        Some(p) => match p.parse::<u16>() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("host-server: --port wants a number, not `{p}`");
                return std::process::ExitCode::from(2);
            }
        },
        None => 0,
    };
    let user = value(&args, "--user").unwrap_or_else(|| DEFAULT_USER.to_string());
    let password = value(&args, "--password").unwrap_or_else(|| DEFAULT_PASSWORD.to_string());
    let aliases = match value(&args, "--aliases") {
        Some(a) => match a.parse::<usize>() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("host-server: --aliases wants a number, not `{a}`");
                return std::process::ExitCode::from(2);
            }
        },
        None => 0,
    };
    let exec_reply = value(&args, "--exec-reply");
    let kbdint = args.iter().any(|a| a == "--kbdint");

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("host-server: no async runtime: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve(
        dir, port, user, password, aliases, exec_reply, kbdint,
    )) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("host-server: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// The value of `flag`, or `None` when the flag is not on the command line.
fn value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).cloned()
}

/// The path as a configuration file spells it: **`/`** and never `\`.
///
/// The same rule the fixture's own writer uses, for the same reason: the
/// `ssh/config` parser reads a backslash as an escape.
fn config_path(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The config with **N** aliases, every one of them on the same port.
///
/// The names are `web-1` … `web-N`: **example names only**, and the address is
/// the loopback. The block is the fixture's own `session.config` block,
/// repeated: the same user, the same `known_hosts`, the same `IdentityFile`,
/// and `StrictHostKeyChecking yes` — a run must never ask a person, and a
/// host key that is not known is a row error, not a question.
fn write_aliases_config(
    dir: &std::path::Path,
    port: u16,
    user: &str,
    aliases: usize,
    known_hosts: &std::path::Path,
    identity: &std::path::Path,
) -> Result<(), String> {
    let mut text = String::new();
    for n in 1..=aliases {
        text.push_str(&format!(
            "Host web-{n}\n    HostName 127.0.0.1\n    Port {port}\n    User {user}\n    \
             UserKnownHostsFile {known_hosts}\n    StrictHostKeyChecking yes\n    \
             IdentityFile {identity}\n    IdentitiesOnly yes\n    \
             PreferredAuthentications publickey\n\n",
            known_hosts = config_path(known_hosts),
            identity = config_path(identity),
        ));
    }
    let path = dir.join(ALIASES_FILE);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

/// The config a **keyboard-interactive** connect reads.
///
/// One host on the loopback, its key already in `known_hosts`, and the one
/// method the server asks for named first: the window then opens the panel
/// with the server's own prompt and never asks about the key. The name is an
/// example name, and the address is the loopback, for the reason every other
/// fixture in this repository is.
fn write_kbdint_config(
    dir: &std::path::Path,
    port: u16,
    user: &str,
    known_hosts: &std::path::Path,
) -> Result<(), String> {
    let text = format!(
        "Host fixture-kbdint\n    HostName 127.0.0.1\n    Port {port}\n    User {user}\n    \
         UserKnownHostsFile {known_hosts}\n    StrictHostKeyChecking yes\n    \
         PubkeyAuthentication no\n    PasswordAuthentication yes\n    \
         NumberOfPasswordPrompts 0\n    \
         PreferredAuthentications keyboard-interactive\n    \
         KbdInteractiveAuthentication yes\n",
        known_hosts = config_path(known_hosts),
    );
    let path = dir.join(KBDINT_FILE);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

/// Raise the server, write the fixture files, and serve until the process ends.
async fn serve(
    dir: PathBuf,
    port: u16,
    user: String,
    password: String,
    aliases: usize,
    exec_reply: Option<String>,
    kbdint: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    // The **host** key: the one the client compares against `known_hosts`.
    let host_key = ed25519_key();
    // The **client** key: the one the client offers and the server accepts.
    let client_key = ed25519_key();

    let listener = TcpListener::bind((LOOPBACK, port))
        .await
        .map_err(|e| format!("cannot listen on {LOOPBACK}:{port}: {e}"))?;
    let bound = listener
        .local_addr()
        .map_err(|e| format!("the listener has no address: {e}"))?;

    let options = ServerOptions {
        host_key: host_key.clone(),
        password: Some(password),
        authorized_keys: vec![client_key.public_key().clone()],
        greeting: Some(GREETING.to_string()),
        // **The answer to `exec`.** Without it the server does not answer
        // `exec` at all — which is what a photograph wants (it opens a shell).
        // A run over many hosts wants the opposite: every command has to end,
        // or the run waits for a status that never comes.
        exec_reply,
        // A server that asks a question of its own, for the
        // keyboard-interactive panel's picture and the sweep's real connect.
        keyboard_interactive: kbdint.then(|| emuterra_sshcore::test_support::KbdIntScript {
            exchanges: vec![emuterra_sshcore::test_support::KbdIntScriptExchange::one(
                KBDINT_PROMPT,
                true,
                KBDINT_ANSWER,
            )],
        }),
        ..Default::default()
    };
    let handle = spawn(options, listener).await;

    // The files are written by the **library's** fixture writer, not here: the
    // test that proves the connect and the example that photographs it must
    // describe the same fixture, and two writers are two fixtures.
    let files = write_fixture(&dir, bound.port(), &user, &host_key, &client_key)?;
    let _ = &files;

    // The config with N aliases, when the caller asked for one.
    if aliases > 0 {
        write_aliases_config(
            &dir,
            bound.port(),
            &user,
            aliases,
            &files.known_hosts,
            &files.identity,
        )?;
        println!("aliases {}", dir.join(ALIASES_FILE).display());
    }

    // The keyboard-interactive host, when the caller asked for one. Its known
    // host key is the fixture's own, so the panel that asks is the one this
    // flag is about and not the host-key panel.
    if kbdint {
        write_kbdint_config(&dir, bound.port(), &user, &files.known_hosts)?;
        println!("kbdint {}", dir.join(KBDINT_FILE).display());
    }

    // The two lines a script reads: the port, and the fact that the files are
    // ready. A script that waits for a file is a script that cannot race the
    // server's start-up.
    println!("port {}", bound.port());
    println!("dir {}", dir.display());
    println!("ready");
    use std::io::Write;
    let _ = std::io::stdout().flush();

    // Serve until the process is killed. The handle is held so the server is
    // not shut down by the `Drop` that would otherwise run at the end of this
    // function.
    let _ = handle;
    std::future::pending::<()>().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The two flags the **budget rows** need.
    //!
    //! The config with N aliases is what a run over 45 hosts reads, and it is
    //! the file that names **example hosts only** — the loopback and `web-N`
    //! — so the two properties are proved here rather than assumed.

    use super::*;

    /// The aliases config of `aliases` hosts, written into a directory of its
    /// own.
    fn write(aliases: usize) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("the directory of the test");
        let known_hosts = dir.path().join("known_hosts");
        let identity = dir.path().join("id_ed25519");
        write_aliases_config(dir.path(), 2222, "tester", aliases, &known_hosts, &identity)
            .expect("the config is written");
        let text =
            std::fs::read_to_string(dir.path().join(ALIASES_FILE)).expect("the config is readable");
        (dir, text)
    }

    /// Every alias is named, and **every** alias is on the loopback and on the
    /// fixture's own port.
    #[test]
    fn the_aliases_config_names_every_alias_on_the_loopback() {
        let (_dir, text) = write(3);
        for n in 1..=3 {
            assert!(
                text.contains(&format!("Host web-{n}\n")),
                "the config does not name web-{n}:\n{text}"
            );
        }
        assert_eq!(
            text.matches("Host web-").count(),
            3,
            "the config does not hold exactly three aliases:\n{text}"
        );
        assert_eq!(
            text.matches("HostName 127.0.0.1").count(),
            3,
            "an alias names something else than the loopback:\n{text}"
        );
        assert_eq!(
            text.matches("Port 2222").count(),
            3,
            "an alias names another port:\n{text}"
        );
    }

    /// The config names the fixture's **own** files and asks for **no**
    /// question: a parallel run must never ask a person, and a host key
    /// that is not known is a row error and not a question.
    #[test]
    fn the_aliases_config_trusts_the_fixture_and_asks_nobody() {
        let (dir, text) = write(1);
        let known_hosts = dir.path().join("known_hosts");
        let identity = dir.path().join("id_ed25519");
        assert!(
            text.contains(&format!("UserKnownHostsFile {}", known_hosts.display())),
            "the config does not read the fixture's known_hosts:\n{text}"
        );
        assert!(
            text.contains(&format!("IdentityFile {}", identity.display())),
            "the config does not offer the fixture's key:\n{text}"
        );
        assert!(
            text.contains("StrictHostKeyChecking yes"),
            "the config does not refuse an unknown host key:\n{text}"
        );
        assert!(
            text.contains("PreferredAuthentications publickey"),
            "the config asks for something the fixture does not take:\n{text}"
        );
    }

    /// **No real host** is named: the address is the loopback and the names
    /// are examples. A fixture that could name a real machine is a fixture
    /// that could photograph one.
    #[test]
    fn the_aliases_config_names_no_real_host() {
        let (_dir, text) = write(45);
        assert!(
            !text.contains("192.0.2")
                && !text.contains("198.51.100")
                && !text.contains("203.0.113"),
            "the config names an address that is not the loopback"
        );
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("Host ") {
                assert!(
                    name.starts_with("web-"),
                    "the alias {name:?} is not an example name"
                );
            }
        }
    }
}
