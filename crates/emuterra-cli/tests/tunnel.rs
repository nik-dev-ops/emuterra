//! `emt tunnel` — the tunnels from the shell.
//!
//! ## What is proved here
//!
//! 1. **the listing names every tunnel and its source** — of `tunnels.toml`
//!    and of the bookmarks, and it says which is which;
//! 2. **a tunnel is added and removed** — the file is written, the listing
//!    carries it, and the removal takes it away;
//! 3. **a taken port exits seven, with the reason** — and the port is
//!    checked **before** the tunnel is opened, so the code is chosen from the
//!    check;
//! 4. **a bind outside the loopback is refused** without `--expose`;
//! 5. **`start` forwards until it is interrupted** — the bytes go through the
//!    tunnel and the program answers `130` when it is stopped.
//!
//! ## The fixture
//!
//! The server is the in-process `russh` fixture of `emuterra-sshcore`
//! (`test-support`): a real key exchange over the loopback, a real
//! authentication and a real `direct-tcpip` channel. **No real host is
//! contacted** — every alias names `127.0.0.1` and a port this test opened
//! itself, and the alias is an example name (`web-1`).
//!
//! The far end of the tunnel is a **loopback echo server** of the test's own:
////! the fixture's `direct-tcpip` really connects to the address the client
//! asked for.
//!
//! The test that interrupts the program is **Unix only** — a `SIGINT` is the
//! program's own way of stopping and Windows has no such signal — and it skips
//! with a printed reason elsewhere.
//!
//! The build **without** the `trust` feature has no `tunnel` command at all,
//! and that half of the claim is a unit test of the command tree in
//! `crates/emuterra-cli/src/main.rs` (`the_default_build_has_no_tunnel_command`):
//! an integration test of this build cannot ask the question.

#![cfg(feature = "trust")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::ServerOptions;
use emuterra_sshcore::test_support::{ed25519_key, public_key_line, spawn, write_private_key};
use tokio::net::TcpListener as TokioListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses — an **example** name.
const ALIAS: &str = "web-1";

/// The user every alias of the fixture connects as.
const USER: &str = "tester";

/// Every wait in this file is bounded.
const BOUND: Duration = Duration::from_secs(20);

/// The reason the test that interrupts the program skips on Windows.
const NO_SIGNAL: &str = "the interrupt is a POSIX signal, and this platform has none";

// ── the scratch directory ────────────────────────────────────────────────────

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-t15-{tag}-{}-{:?}",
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

/// The path as a configuration file spells it: **`/`** and never `\`.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// ── the command ─────────────────────────────────────────────────────────────

/// The command line of the program, with the files of the test.
struct Program {
    dir: TempDir,
    settings: PathBuf,
    bookmarks: PathBuf,
    ssh_config: PathBuf,
    vault: PathBuf,
}

impl Program {
    /// A program over the files of a directory of the test's own.
    ///
    /// The settings file names the **vault** as the credential store, so the
    /// program never probes the machine's keyring: a test must not depend on
    /// what the machine it runs on has.
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        let settings = dir.path("settings.toml");
        std::fs::write(&settings, "secrets.backend = \"vault\"\ncli.quiet = true\n")
            .expect("the settings are written");
        let bookmarks = dir.path("bookmarks.toml");
        std::fs::write(&bookmarks, "schema = 1\n").expect("the bookmarks are written");
        let ssh_config = dir.path("config");
        std::fs::write(&ssh_config, "").expect("the ssh config is written");
        let vault = dir.path("vault.dat");
        Self {
            dir,
            settings,
            bookmarks,
            ssh_config,
            vault,
        }
    }

    /// The command, with the files of the test already named.
    fn command(&self) -> Command {
        let mut command = crate::test_profile::cli();
        command
            .arg("--config")
            .arg(&self.settings)
            .arg("--bookmarks")
            .arg(&self.bookmarks)
            .arg("--ssh-config")
            .arg(&self.ssh_config)
            .arg("--vault")
            .arg(&self.vault)
            .env("EMUTERRA_SSH_CONFIG", &self.ssh_config)
            .env("EMUTERRA_CONFIG", &self.settings)
            .env("EMUTERRA_BOOKMARKS", &self.bookmarks)
            .env("EMUTERRA_VAULT", &self.vault);
        command
    }

    /// Runs the command and gives back what it answered.
    fn run(&self, args: &[&str]) -> (String, String, i32) {
        let output = self
            .command()
            .args(args)
            .output()
            .expect("the program runs");
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
            output.status.code().unwrap_or(-1),
        )
    }

    /// The path of the tunnels file — **beside** the bookmarks file.
    fn tunnels_file(&self) -> PathBuf {
        self.dir.path("tunnels.toml")
    }
}

// ── 1. the listing names every tunnel and its source ────────────────────────

#[test]
fn the_listing_names_every_tunnel_and_its_source() {
    let program = Program::new("listing");

    // The **file**: an ad-hoc tunnel, with the host it rides in its own key.
    std::fs::write(
        program.tunnels_file(),
        "schema = 1\n\n\
         [[tunnel]]\n\
         name = \"pg\"\n\
         kind = \"local\"\n\
         bind = \"127.0.0.1\"\n\
         local_port = 15432\n\
         remote_host = \"localhost\"\n\
         remote_port = 5432\n\
         autostart = false\n\
         label = \"\"\n\
         host = \"web-1\"\n",
    )
    .expect("the tunnels file is written");

    // The **bookmark**: a tunnel that rides a host of its own.
    std::fs::write(
        &program.bookmarks,
        "schema = 1\n\n\
         [[bookmark]]\n\
         name = \"web-1\"\n\
         alias = \"web-1\"\n\
         hostname = \"127.0.0.1\"\n\
         port = 22\n\
         user = \"tester\"\n\
         auth = { mode = \"\", remember = false }\n\
         legacy_algorithms = false\n\
         note = \"\"\n\
         tags = []\n\
         [[bookmark.tunnels]]\n\
         name = \"logs\"\n\
         kind = \"remote\"\n\
         bind = \"127.0.0.1\"\n\
         local_port = 0\n\
         remote_host = \"127.0.0.1\"\n\
         remote_port = 9000\n\
         autostart = false\n\
         label = \"\"\n",
    )
    .expect("the bookmarks are written");

    let (stdout, stderr, code) = program.run(&["--json", "tunnel", "ls"]);
    assert_eq!(code, 0, "the listing must succeed: {stderr}");

    let document: serde_json::Value =
        serde_json::from_str(&stdout).expect("the listing is JSON: {stdout}");
    let tunnels = document["tunnels"]
        .as_array()
        .expect("the listing holds the tunnels");
    assert_eq!(tunnels.len(), 2, "both tunnels are listed: {stdout}");

    let pg = tunnels
        .iter()
        .find(|entry| entry["name"] == "pg")
        .expect("the tunnel of the file is listed");
    assert_eq!(pg["source"], "tunnels.toml", "the source is named");
    assert_eq!(pg["host"], "web-1", "the host it rides is named");
    assert_eq!(pg["kind"], "local", "the kind is named");
    assert_eq!(pg["port"], 15432, "the port is named");

    let logs = tunnels
        .iter()
        .find(|entry| entry["name"] == "logs")
        .expect("the tunnel of the bookmark is listed");
    assert_eq!(
        logs["source"], "web-1",
        "the bookmark is named as the source"
    );
    assert_eq!(
        logs["host"], "web-1",
        "the bookmark's host is the tunnel's host"
    );
    assert_eq!(logs["kind"], "remote", "the kind is named");

    // The **text** listing names them too — a script reads the text and a
    // person reads the text.
    let (stdout, stderr, code) = program.run(&["tunnel", "ls"]);
    assert_eq!(code, 0, "the listing must succeed: {stderr}");
    assert!(
        stdout.contains("pg"),
        "the tunnel of the file is named: {stdout}"
    );
    assert!(
        stdout.contains("logs"),
        "the tunnel of the bookmark is named: {stdout}"
    );
    assert!(
        stdout.contains("tunnels.toml"),
        "the source of the file's tunnel is named: {stdout}"
    );
}

// ── 2. a tunnel is added and removed ────────────────────────────────────────

#[test]
fn a_tunnel_is_added_and_removed() {
    let program = Program::new("add-rm");

    let (stdout, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "pg",
        "-L",
        "127.0.0.1:15432:localhost:5432",
        ALIAS,
    ]);
    assert_eq!(code, 0, "the tunnel must be added: {stderr}");
    assert!(stdout.contains("pg"), "the name is answered: {stdout}");

    // The **file** carries the tunnel, and the host it rides.
    let file = std::fs::read_to_string(program.tunnels_file()).expect("the tunnels file");
    assert!(
        file.contains("name = \"pg\""),
        "the tunnel is in the file: {file}"
    );
    assert!(
        file.contains("kind = \"local\""),
        "the kind is in the file: {file}"
    );
    assert!(
        file.contains("local_port = 15432"),
        "the port is in the file: {file}"
    );
    assert!(
        file.contains("host = \"web-1\""),
        "the host is in the file: {file}"
    );

    let (stdout, stderr, code) = program.run(&["tunnel", "ls"]);
    assert_eq!(code, 0, "the listing must succeed: {stderr}");
    assert!(stdout.contains("pg"), "the tunnel is listed: {stdout}");

    // The **status** names the tunnel and says whether the port is free.
    let (stdout, stderr, code) = program.run(&["tunnel", "status", "pg"]);
    assert_eq!(code, 0, "the status must succeed: {stderr}");
    assert!(stdout.contains("pg"), "the name is answered: {stdout}");
    assert!(stdout.contains("free"), "the port is free: {stdout}");

    // The **removal** takes it away.
    let (_stdout, stderr, code) = program.run(&["tunnel", "rm", "pg"]);
    assert_eq!(code, 0, "the tunnel must be removed: {stderr}");
    let (stdout, stderr, code) = program.run(&["tunnel", "ls"]);
    assert_eq!(code, 0, "the listing must succeed: {stderr}");
    assert!(!stdout.contains("pg"), "the tunnel is gone: {stdout}");

    // A tunnel that is **not there** is exit five.
    let (_, _, code) = program.run(&["tunnel", "status", "pg"]);
    assert_eq!(code, 5, "there is no tunnel of that name");
}

// ── 3. a taken port exits seven, with the reason ────────────────────────────

#[test]
fn a_taken_port_exits_seven_with_the_reason() {
    let program = Program::new("taken");

    // A listener that holds the port for the length of the test.
    let taken = TcpListener::bind(("127.0.0.1", 0)).expect("the port is taken");
    let port = taken.local_addr().expect("the address").port();

    let (_, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "pg",
        "-L",
        &format!("127.0.0.1:{port}:localhost:5432"),
        ALIAS,
    ]);
    assert_eq!(code, 0, "the tunnel must be added: {stderr}");

    let (_, stderr, code) = program.run(&["tunnel", "start", "pg"]);
    assert_eq!(
        code, 7,
        "a taken port is a conflict and the code is seven: {stderr}"
    );
    assert!(
        stderr.contains(&port.to_string()),
        "the reason names the port: {stderr}"
    );
}

// ── 4. a bind outside the loopback is refused ───────────────────────────────

#[test]
fn a_network_bind_without_expose_is_refused() {
    let program = Program::new("expose");

    let (_, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "wide",
        "-L",
        "0.0.0.0:15432:localhost:5432",
        ALIAS,
    ]);
    assert_eq!(
        code, 2,
        "a bind outside the loopback is a usage fault: {stderr}"
    );
    assert!(
        stderr.contains("0.0.0.0"),
        "the refusal names the bind: {stderr}"
    );

    // **Nothing was written** — a refused tunnel is not a stored tunnel.
    assert!(
        !program.tunnels_file().exists(),
        "the refused tunnel was not written"
    );

    // With `--expose` it is what the person asked for.
    let (_, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "wide",
        "-L",
        "0.0.0.0:15432:localhost:5432",
        ALIAS,
        "--expose",
    ]);
    assert_eq!(code, 0, "the confirmed bind must be accepted: {stderr}");
    let file = std::fs::read_to_string(program.tunnels_file()).expect("the tunnels file");
    assert!(
        file.contains("bind = \"0.0.0.0\""),
        "the bind is in the file: {file}"
    );
}

// ── 5. an open proxy on a network bind is refused ───────────────────────────

#[test]
fn an_open_proxy_on_a_network_bind_is_refused() {
    let program = Program::new("proxy");

    // A SOCKS5 proxy outside the loopback **without a password** is an open
    // proxy into the network: it is refused outright, and **no confirmation
    // changes that**.
    let (_, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "proxy",
        "-D",
        "0.0.0.0:1080",
        ALIAS,
        "--expose",
    ]);
    assert_eq!(code, 2, "an open proxy on the network is refused: {stderr}");
    assert!(
        stderr.contains("open proxy"),
        "the refusal says what it is: {stderr}"
    );
    assert!(
        !program.tunnels_file().exists(),
        "the refused proxy was not written"
    );

    // With a **password** the proxy is not an open one, and the confirmation
    // is what it needs.
    std::fs::write(
        &program.settings,
        "secrets.backend = \"vault\"\ntunnels.socks_auth = \"password\"\n",
    )
    .expect("the settings are written");
    let (_, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "proxy",
        "-D",
        "0.0.0.0:1080",
        ALIAS,
        "--expose",
    ]);
    assert_eq!(code, 0, "a proxy with a password may be exposed: {stderr}");
}

// ── 6. `start` forwards until it is interrupted ──────────────────────────────
#[test]
fn start_forwards_until_interrupted() {
    if !cfg!(unix) {
        eprintln!("skipped: {NO_SIGNAL}");
        return;
    }
    let program = Program::new("start");

    // The **SSH server** and the **echo server** the tunnel reaches.
    let runtime = Runtime::new().expect("the runtime of the test");
    let listener = runtime
        .block_on(TokioListener::bind(("127.0.0.1", 0)))
        .expect("the listener is bound");
    let ssh_port = listener.local_addr().expect("the address").port();
    let host_key = ed25519_key();
    let client_key = ed25519_key();
    let _server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            authorized_keys: vec![client_key.public_key().clone()],
            ..Default::default()
        },
        listener,
    ));
    let echo = echo_server();

    // The **identity** the client offers, and the **store** of the host key.
    let identity = program.dir.path("id_ed25519");
    write_private_key(&identity, &client_key).expect("the identity file is written");
    let known_hosts = program.dir.path("known_hosts");
    let host_line = public_key_line(&host_key).expect("the host key's line");
    std::fs::write(
        &known_hosts,
        format!("[127.0.0.1]:{ssh_port} {host_line}\n"),
    )
    .expect("the store is written");
    std::fs::write(
        &program.ssh_config,
        format!(
            "Host {ALIAS}\n    HostName 127.0.0.1\n    Port {ssh_port}\n    User {USER}\n    \
             UserKnownHostsFile {}\n    StrictHostKeyChecking yes\n    IdentityFile {}\n    \
             IdentitiesOnly yes\n    PreferredAuthentications publickey\n",
            config_value(&known_hosts),
            config_value(&identity),
        ),
    )
    .expect("the config is written");

    // The **port** of the tunnel: one this test opened and let go of.
    let free = TcpListener::bind(("127.0.0.1", 0)).expect("the port is free");
    let local_port = free.local_addr().expect("the address").port();
    drop(free);

    let (_, stderr, code) = program.run(&[
        "tunnel",
        "add",
        "--name",
        "pg",
        "-L",
        &format!("127.0.0.1:{local_port}:127.0.0.1:{}", echo.port()),
        ALIAS,
    ]);
    assert_eq!(code, 0, "the tunnel must be added: {stderr}");

    // The program runs the tunnel in the **foreground**.
    let mut child = program
        .command()
        .args(["tunnel", "start", "pg"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let notes = Arc::new(Mutex::new(Vec::<String>::new()));
    let reader = Arc::clone(&notes);
    let stderr_pipe = child.stderr.take().expect("the program's errors");
    let pump = std::thread::spawn(move || {
        for line in BufReader::new(stderr_pipe).lines() {
            let Ok(line) = line else { break };
            reader.lock().expect("the notes' lock").push(line);
        }
    });

    // The tunnel is up: the program says so.
    let deadline = Instant::now() + BOUND;
    while Instant::now() < deadline {
        if notes
            .lock()
            .expect("the notes' lock")
            .iter()
            .any(|line| line.contains("is up"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let said = notes.lock().expect("the notes' lock").clone();
    assert!(
        said.iter().any(|line| line.contains("is up")),
        "the program must say that the tunnel is up: {said:?}"
    );

    // The **bytes** go through the tunnel: the far end is an echo server.
    let mut client =
        std::net::TcpStream::connect(("127.0.0.1", local_port)).expect("the tunnel accepts");
    client
        .set_read_timeout(Some(BOUND))
        .expect("the read is bounded");
    client.write_all(b"hello tunnel").expect("the write");
    let mut answer = [0u8; 12];
    client.read_exact(&mut answer).expect("the bytes come back");
    assert_eq!(&answer, b"hello tunnel", "the tunnel carries the bytes");

    // The **interrupt** stops it, and the program answers `130`.
    //
    // The signal is sent with the **`kill` program** and not with a call
    // into `libc`: this crate forbids `unsafe`, and a signal sent to a
    // program of the test's own is the one thing `kill` is for.
    let pid = child.id().to_string();
    let sent = Command::new("kill")
        .arg("-INT")
        .arg(&pid)
        .status()
        .expect("the kill program runs");
    assert!(sent.success(), "the interrupt was sent to the program");
    let status = wait_for(&mut child);
    let _ = pump.join();
    assert_eq!(
        status, 130,
        "the interrupted program answers 130: the notes were {said:?}"
    );
}

/// Waits for the program to end — **bounded**.
fn wait_for(child: &mut Child) -> i32 {
    let deadline = Instant::now() + BOUND;
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().expect("the program's state") {
            return status.code().unwrap_or(-1);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    -1
}

/// A **loopback echo server** — the far end of the tunnel.
///
/// A thread of its own and not a task of the runtime: the test's runtime
/// serves the SSH server, and a task that parks for ever would keep it alive
/// after the test has ended.
fn echo_server() -> Echo {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("the echo listener");
    let port = listener.local_addr().expect("the echo address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut buffer = [0u8; 4096];
                loop {
                    match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => return,
                        Ok(read) => {
                            if stream.write_all(&buffer[..read]).is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        }
    });
    Echo { port }
}

/// The port of the echo server.
struct Echo {
    port: u16,
}

impl Echo {
    fn port(&self) -> u16 {
        self.port
    }
}
