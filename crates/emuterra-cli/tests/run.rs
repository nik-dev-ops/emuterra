//! `emt run` — one command on many hosts, from the shell.
//!
//! ## What is proved here
//!
//! 1. **The run reaches every host.** Every alias of the selection gets its
//!    own `exec` request, with the tokens filled in from that host's own
//!    values, and the row is the server's own exit status.
//! 2. **A dry run runs nothing.** The commands are printed and the server
//!    receives no `exec` at all.
//! 3. **The JSON and the CSV carry every row.**
//! 4. **One failed host makes the exit one.** The rows say which host and
//!    why, and the run's code is `1` — not `0`, and not the failed host's own
//!    code, because a run is not a host.
//! 5. **A selection that names nothing exits five.** A typo is refused with
//!    the name, and no host is dialled.
//!
//! ## The fixture
//!
//! The server is the in-process `russh` fixture of `emuterra-sshcore`
//! (`test-support`), in its **shell mode**: a real key exchange over the
//! loopback, a real `exec` request, and a command that really runs under
//! `/bin/sh`. **No real host is contacted**: every alias names `127.0.0.1`
//! and a port this test opened itself, and every alias is an example name
//! (`web-1`, `db-1`).
//!
//! **Every alias has a server of its own**, and the reason is the fixture's
//! own limit: it keeps the commands it is asked to run in one table, keyed by
//! the channel number — a number counted **per connection** — so two
//! connections of the *same* server would overwrite each other's command.
//! A real run talks to a different host, and so to a different server, for
//! every alias.
//!
//! The shell mode needs `/bin/sh`, so the tests that run a command **skip**
//! with a printed reason on a platform that has none.
//!
//! The build **without** the `trust` feature has no `run` command at all, and
//! that half of the claim is a unit test of the command tree in
//! `crates/emuterra-cli/src/main.rs` (`the_default_build_has_no_run_command`):
//! an integration test of this build cannot ask the question.

#![cfg(feature = "trust")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_cli::cmd_run::{self, Mode, RunArgs, Seams};
use emuterra_cli::Ctx;
use emuterra_core::known_hosts::KnownHosts;
use emuterra_secrets::MemoryStore;
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_private_key, ServerOptions};
use emuterra_sshcore::{HostKeyEntry, PublicKey};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The user every alias of the fixture connects as.
const USER: &str = "tester";

/// The reason the tests that run a command skip on a platform without a shell.
const NO_SHELL: &str = "the fixture's shell mode needs /bin/sh, which this platform does not have";

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-t20-{tag}-{}-{:?}",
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

/// The config with `aliases`, every one of them on the port of **its own**
/// server.
fn write_config(
    dir: &TempDir,
    aliases: &[&str],
    ports: &[u16],
    identity: Option<&Path>,
    known_hosts: &Path,
) -> PathBuf {
    let config = dir.path("config");
    let mut text = String::new();
    for (alias, port) in aliases.iter().zip(ports) {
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
fn record_the_host_key(dir: &TempDir, ports: &[u16], key: &PublicKey) -> PathBuf {
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let mut store = KnownHosts::load(std::slice::from_ref(&known_hosts)).expect("the store reads");
    for port in ports {
        store
            .append(
                &known_hosts,
                "127.0.0.1",
                *port,
                &HostKeyEntry::new(key.clone()),
                false,
            )
            .expect("the key is recorded");
    }
    known_hosts
}

/// The context a run uses: the fixture's config and a settings file of the
/// test's own.
fn a_ctx(dir: &TempDir, config: &Path) -> Ctx {
    let settings_path = dir.path("settings.toml");
    // A run of a test never needs the notes, and a note with a timing in it
    // would make an output assertion flaky.
    fs::write(&settings_path, "cli.quiet = true\n").expect("the settings are written");
    Ctx {
        ssh_config: Some(config.to_path_buf()),
        settings_path: Some(settings_path),
        ..Ctx::default()
    }
}

/// The store the tests use — never the OS keyring.
fn a_store() -> Arc<dyn emuterra_secrets::SecretStore> {
    Arc::new(MemoryStore::new())
}

/// The arguments of a run of `aliases` with `command`.
fn a_run(aliases: &[&str], command: &[&str]) -> RunArgs {
    RunArgs {
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        command: command.iter().map(|word| word.to_string()).collect(),
        ..RunArgs::default()
    }
}

/// Runs the command with the seams a test chooses.
fn run(ctx: &Ctx, args: &RunArgs) -> cmd_run::RunOutput {
    let seams = Seams { store: a_store() };
    cmd_run::output_with(ctx, args, &seams)
}

/// The server of **one** alias.
///
/// ## Why every alias has a server of its own
///
/// The fixture keeps the commands it is asked to run in **one** table, and
/// the table is keyed by the **channel number** — a number that is counted
/// **per connection** (RFC 4254 §5.1). So two connections of the **same**
/// server both use channel `0`, and the second one **overwrites** the first
/// one's command: the first connection's end-of-file then finds **no**
/// command, the command never runs, and the client waits for an exit status
/// that never comes.
///
/// That is a **fixture** limit and not a product one: a run of a real fleet
/// talks to a different host — and so to a different server — for every
/// alias. The fixture of this test therefore raises **one server per alias**,
/// on a port of its own, which is also the shape of a real run.
struct HostServer {
    /// The alias the server answers to.
    alias: String,
    /// The server: it dies with the fixture, and its `execs()` is the record
    /// of what it was asked to run.
    server: emuterra_sshcore::test_support::TestServerHandle,
}

/// The server, its runtime and the files a client needs.
struct Fixture {
    /// The runtime that serves the servers.
    _runtime: Runtime,
    /// The servers: one per alias.
    hosts: Vec<HostServer>,
    /// The directory the fixture lives in.
    dir: TempDir,
    /// The client's configuration.
    config: PathBuf,
}

impl Fixture {
    /// The context of the fixture.
    fn ctx(&self) -> Ctx {
        a_ctx(&self.dir, &self.config)
    }

    /// The commands **one** alias's server was asked to run.
    fn execs(&self, alias: &str) -> Vec<String> {
        self.hosts
            .iter()
            .find(|host| host.alias == alias)
            .expect("the fixture has a server for every alias")
            .server
            .execs()
    }

    /// The commands **every** server was asked to run.
    fn all_execs(&self) -> Vec<String> {
        let mut execs: Vec<String> = self
            .hosts
            .iter()
            .flat_map(|host| host.server.execs())
            .collect();
        execs.sort();
        execs
    }
}

/// Raises the fixture: a server in its shell mode for **every** alias, each
/// on a port of its own, and a config whose every alias points at its own
/// server.
fn a_fixture(tag: &str, aliases: &[&str]) -> Fixture {
    let runtime = Runtime::new().expect("a runtime");

    let dir = TempDir::new(tag);
    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");

    let host_key = ed25519_key();

    // Every server is raised first, so that the ports are known before the
    // store and the config are written.
    let mut hosts: Vec<HostServer> = Vec::with_capacity(aliases.len());
    let mut ports: Vec<u16> = Vec::with_capacity(aliases.len());
    for alias in aliases {
        let listener = runtime
            .block_on(TcpListener::bind(("127.0.0.1", 0)))
            .expect("the listener is bound");
        let port = listener.local_addr().expect("the address").port();
        ports.push(port);

        let home = dir.path(&format!("home-{alias}"));
        fs::create_dir_all(&home).expect("the home of the commands");
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                authorized_keys: vec![user_key.public_key().clone()],
                // The **shell mode**: the command really runs, under `/bin/sh`.
                shell_home: Some(home),
                ..Default::default()
            },
            listener,
        ));
        hosts.push(HostServer {
            alias: (*alias).to_string(),
            server,
        });
    }

    let known_hosts = record_the_host_key(&dir, &ports, &host_key.public_key().clone());
    let config = write_config(&dir, aliases, &ports, Some(&identity), &known_hosts);

    Fixture {
        _runtime: runtime,
        hosts,
        dir,
        config,
    }
}

// ---------------------------------------------------------------------------
// 1. The run reaches every host
// ---------------------------------------------------------------------------

#[test]
fn the_run_reaches_every_host() {
    if !cfg!(unix) {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let aliases = ["web-1", "web-2", "db-1"];
    let fixture = a_fixture("reaches", &aliases);
    let ctx = fixture.ctx();

    // The token is the host's **own** alias, so a row that says `web-1` was
    // reached by the task of `web-1` and not by a shared command.
    let output = run(&ctx, &a_run(&aliases, &["echo", "%n"]));

    assert_eq!(
        output.code,
        emuterra_cli::EXIT_OK,
        "every host of the selection must succeed: {}",
        output.stderr
    );
    let mut reached: Vec<String> = vec![
        "web-1$".to_string(),
        "web-2$".to_string(),
        "db-1$".to_string(),
    ];
    reached.sort();
    let mut in_stream: Vec<String> = output
        .stdout
        .lines()
        .filter(|line| line.ends_with('$'))
        .map(str::to_string)
        .collect();
    in_stream.sort();
    assert_eq!(
        in_stream, reached,
        "the stream must hold one block per host: {}",
        output.stdout
    );
    for alias in aliases {
        assert!(
            output.stdout.contains(&format!("{alias}$\n{alias}\n")),
            "`{alias}` must have printed its own alias: {}",
            output.stdout
        );
    }

    let mut execs = fixture.all_execs();
    execs.sort();
    assert_eq!(
        execs,
        vec![
            "echo db-1".to_string(),
            "echo web-1".to_string(),
            "echo web-2".to_string()
        ],
        "every alias must have run its own command"
    );
    for alias in aliases {
        assert_eq!(
            fixture.execs(alias),
            vec![format!("echo {alias}")],
            "`{alias}` must have run its own command, on its own server"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. A dry run runs nothing
// ---------------------------------------------------------------------------

#[test]
fn dry_run_runs_nothing_and_lists_the_commands() {
    let fixture = a_fixture("dry", &["web-1", "db-1"]);
    let ctx = fixture.ctx();
    let args = RunArgs {
        dry_run: true,
        ..a_run(&["web-1", "db-1"], &["systemctl", "restart", "%n"])
    };

    let output = run(&ctx, &args);

    assert_eq!(output.code, emuterra_cli::EXIT_OK, "{}", output.stderr);
    assert_eq!(
        output.stdout, "web-1: systemctl restart web-1\ndb-1: systemctl restart db-1\n",
        "the dry run must list every host and its substituted command"
    );
    assert_eq!(
        fixture.all_execs(),
        Vec::<String>::new(),
        "a dry run must not ask the server for anything"
    );
}

// ---------------------------------------------------------------------------
// 3. The command line parses the selection and the command
// ---------------------------------------------------------------------------

/// The **parser** is part of the contract: a dry run through the real binary
/// proves that the aliases and the words after `--` land where the command
/// expects them, which a test of the function alone cannot see.
#[test]
fn the_binary_parses_the_selection_and_the_command() {
    let dir = TempDir::new("binary");
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let config = write_config(&dir, &["web-1", "db-1"], &[2222, 2223], None, &known_hosts);
    let settings = dir.path("settings.toml");
    fs::write(&settings, "cli.quiet = true\n").expect("the settings are written");

    let output = crate::test_profile::cli()
        .arg("--ssh-config")
        .arg(&config)
        .arg("--config")
        .arg(&settings)
        .args(["run", "web-1", "db-1", "--dry-run", "--", "echo", "%n"])
        .output()
        .expect("the binary runs");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "web-1: echo web-1\ndb-1: echo db-1\n",
        "the aliases and the command must be parsed as the command documents"
    );
}

/// The **short** form of the jump host belongs to `run` too, and the real
/// binary is the only place that answers: `-J` is `emt ssh -J`'s own
/// flag, and a `run` that took it only in its long form would be two commands
/// wearing one flag.
///
/// The dry run proves the parse **and** the boundary in the same breath: the
/// hop is carried, the plan is printed, and **nothing is dialled** — `-J` is a
/// directive of the resolution, and a dry run resolves nothing.
#[test]
fn the_binary_takes_the_jump_host_flag() {
    let dir = TempDir::new("binary-jump");
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let config = write_config(&dir, &["web-1", "db-1"], &[2244, 2245], None, &known_hosts);
    let settings = dir.path("settings.toml");
    fs::write(&settings, "cli.quiet = true\n").expect("the settings are written");

    let output = crate::test_profile::cli()
        .arg("--ssh-config")
        .arg(&config)
        .arg("--config")
        .arg(&settings)
        .args([
            "run",
            "-J",
            "bastion",
            "web-1",
            "db-1",
            "--dry-run",
            "--",
            "echo",
            "%n",
        ])
        .output()
        .expect("the binary runs");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "web-1: echo web-1\ndb-1: echo db-1\n",
        "the flag is carried and the dry run still dials nothing"
    );

    // And the **empty** hop is the usage fault the command says it is.
    let refused = crate::test_profile::cli()
        .arg("--ssh-config")
        .arg(&config)
        .arg("--config")
        .arg(&settings)
        .args(["run", "-J", "", "web-1", "--", "true"])
        .output()
        .expect("the binary runs");
    assert_eq!(
        refused.status.code(),
        Some(2),
        "an empty hop is a usage fault: {}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("the jump host may not be empty"),
        "the fault names the rule: {}",
        String::from_utf8_lossy(&refused.stderr)
    );
}

// ---------------------------------------------------------------------------
// 4. The JSON and the CSV carry every row
// ---------------------------------------------------------------------------

#[test]
fn the_json_carries_every_row() {
    if !cfg!(unix) {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let aliases = ["web-1", "db-1"];
    let fixture = a_fixture("json", &aliases);
    let ctx = fixture.ctx();
    let args = RunArgs {
        mode: Mode::Json,
        ..a_run(&aliases, &["echo", "%n"])
    };

    let output = run(&ctx, &args);

    assert_eq!(output.code, emuterra_cli::EXIT_OK, "{}", output.stderr);
    let document: serde_json::Value =
        serde_json::from_str(&output.stdout).expect("the JSON must parse");
    assert_eq!(
        document["command"], "echo %n",
        "the record must carry the command as it was written"
    );
    let hosts = document["hosts"].as_array().expect("the hosts array");
    assert_eq!(hosts.len(), aliases.len(), "one object per host");
    let mut names: Vec<&str> = hosts
        .iter()
        .map(|host| host["host"].as_str().expect("the host's name"))
        .collect();
    names.sort_unstable();
    assert_eq!(names, vec!["db-1", "web-1"]);
    for host in hosts {
        assert_eq!(host["state"], "ok", "the row of {}", host["host"]);
        assert_eq!(host["exit"], 0, "the row of {}", host["host"]);
    }
}

#[test]
fn the_csv_carries_every_row() {
    if !cfg!(unix) {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let aliases = ["web-1", "db-1"];
    let fixture = a_fixture("csv", &aliases);
    let ctx = fixture.ctx();
    let args = RunArgs {
        mode: Mode::Csv,
        ..a_run(&aliases, &["echo", "%n"])
    };

    let output = run(&ctx, &args);

    assert_eq!(output.code, emuterra_cli::EXIT_OK, "{}", output.stderr);
    let lines: Vec<&str> = output
        .stdout
        .split("\r\n")
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(
        lines[0], "host,state,exit,duration_ms,omitted_bytes,reason,stdout,stderr",
        "the header names the columns"
    );
    assert_eq!(
        lines.len(),
        aliases.len() + 1,
        "one row per host, after the header: {}",
        output.stdout
    );
    for alias in aliases {
        assert!(
            lines[1..]
                .iter()
                .any(|line| line.starts_with(&format!("{alias},"))),
            "the CSV must hold `{alias}`: {}",
            output.stdout
        );
    }
}

// ---------------------------------------------------------------------------
// 5. One failed host makes the exit one
// ---------------------------------------------------------------------------

#[test]
fn one_failed_host_makes_the_exit_one() {
    if !cfg!(unix) {
        eprintln!("skipped: {NO_SHELL}");
        return;
    }
    let aliases = ["web-1", "db-1"];
    let fixture = a_fixture("failed", &aliases);
    let ctx = fixture.ctx();
    // `db-1` exits 1 and the others exit 0 — the command names the host, so
    // the difference is the host's and not the command's.
    let args = RunArgs {
        mode: Mode::Json,
        ..a_run(&aliases, &["[ %n = db-1 ] && exit 1; exit 0"])
    };

    let output = run(&ctx, &args);

    assert_eq!(
        output.code,
        emuterra_cli::EXIT_GENERAL,
        "a run with one failed host must exit 1: {}",
        output.stderr
    );
    let document: serde_json::Value =
        serde_json::from_str(&output.stdout).expect("the JSON must parse");
    let hosts = document["hosts"].as_array().expect("the hosts array");
    let failed: Vec<&serde_json::Value> = hosts
        .iter()
        .filter(|host| host["state"] == "failed")
        .collect();
    assert_eq!(
        failed.len(),
        1,
        "exactly one host failed: {}",
        output.stdout
    );
    assert_eq!(failed[0]["host"], "db-1", "the row names the host");
    assert_eq!(failed[0]["exit"], 1, "the row carries the remote's status");
    assert!(
        hosts
            .iter()
            .filter(|host| host["host"] == "web-1")
            .all(|host| host["state"] == "ok"),
        "the other host must have succeeded: {}",
        output.stdout
    );
}

// ---------------------------------------------------------------------------
// 6. A selection that names nothing exits five
// ---------------------------------------------------------------------------

#[test]
fn an_empty_selection_exits_five() {
    let fixture = a_fixture("empty", &["web-1"]);
    let ctx = fixture.ctx();

    let output = run(&ctx, &a_run(&["nope-1"], &["true"]));

    assert_eq!(
        output.code,
        emuterra_cli::EXIT_NOT_FOUND,
        "a name that is no host is exit 5: {}",
        output.stderr
    );
    assert!(
        output.stderr.contains("nope-1"),
        "the refusal must name the name it did not find: {}",
        output.stderr
    );
    assert_eq!(
        fixture.all_execs(),
        Vec::<String>::new(),
        "a refused selection must dial nothing"
    );

    // The same answer when **nothing** is named at all.
    let output = run(&ctx, &a_run(&[], &["true"]));
    assert_eq!(
        output.code,
        emuterra_cli::EXIT_NOT_FOUND,
        "a run that names no host is exit 5: {}",
        output.stderr
    );
}

// ---------------------------------------------------------------------------
// 9. Saved hosts
// ---------------------------------------------------------------------------

/// The text of one bookmark.
fn a_bookmark(name: &str, values: &str) -> String {
    format!(
        "[[bookmark]]\nname = \"{name}\"\n{values}auth = {{ mode = \"ask\", remember = true }}\n\
         legacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n\n"
    )
}

/// A context whose ssh config has `web-1` and whose bookmarks hold two hosts of
/// their own and one that points at `web-1`.
fn a_saved_ctx(dir: &TempDir, port: u16) -> Ctx {
    let known_hosts = dir.path("known_hosts");
    fs::write(&known_hosts, "").expect("an empty store");
    let config = write_config(dir, &["web-1"], &[2222], None, &known_hosts);
    let bookmarks = dir.path("bookmarks.toml");
    let own =
        format!("hostname = \"127.0.0.1\"\nport = {port}\nuser = \"deploy\"\ngroup = \"prod\"\n");
    fs::write(
        &bookmarks,
        a_bookmark("db-1", &own)
            + &a_bookmark("db-2", &own)
            + &a_bookmark(
                "My web",
                "hostname = \"\"\nport = 0\nuser = \"\"\nalias = \"web-1\"\ngroup = \"prod\"\n",
            ),
    )
    .expect("the bookmarks are written");
    Ctx {
        bookmarks_path: Some(bookmarks),
        ..a_ctx(dir, &config)
    }
}

/// A saved host is selected by its name, its folder and a filter, and the ssh
/// config's own name still selects the saved host that points at it — once.
#[test]
fn saved_hosts_are_selected_by_name_folder_and_filter() {
    let dir = TempDir::new("saved-select");
    let ctx = a_saved_ctx(&dir, 2222);
    let listed = |args: RunArgs| {
        let output = run(
            &ctx,
            &RunArgs {
                dry_run: true,
                command: vec!["%u@%h".to_string()],
                ..args
            },
        );
        assert_eq!(output.code, emuterra_cli::EXIT_OK, "{}", output.stderr);
        output.stdout
    };

    assert_eq!(listed(a_run(&["db-1"], &[])), "db-1: deploy@127.0.0.1\n");
    assert_eq!(
        listed(a_run(&["web-1", "My web"], &[])),
        "My web: tester@127.0.0.1\n"
    );
    for args in [
        RunArgs {
            group: Some("prod".to_string()),
            ..a_run(&[], &[])
        },
        RunArgs {
            filter: Some("group:prod".to_string()),
            ..a_run(&[], &[])
        },
    ] {
        let mut rows: Vec<String> = listed(args).lines().map(str::to_string).collect();
        rows.sort();
        assert_eq!(
            rows,
            [
                "My web: tester@127.0.0.1",
                "db-1: deploy@127.0.0.1",
                "db-2: deploy@127.0.0.1"
            ]
        );
    }
}

/// A saved host is dialled at its own address, and not under its name.
#[test]
fn a_saved_host_is_dialled_at_its_own_address() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("the address").port();
    let (reached, dialled) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            drop(connection);
            let _ = reached.send(());
        }
    });
    let dir = TempDir::new("saved-dial");
    let ctx = a_saved_ctx(&dir, port);

    let output = run(&ctx, &a_run(&["db-1"], &["true"]));

    // The listener hangs up, so the row fails; the claim is that it was reached.
    assert_eq!(output.code, emuterra_cli::EXIT_GENERAL, "{}", output.stderr);
    dialled
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the saved address was dialled");
}
