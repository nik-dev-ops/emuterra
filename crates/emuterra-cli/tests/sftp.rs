//! `emt sftp` — the REPL and the one-shot commands.
//!
//! ## What is under test
//!
//! The **command's** side: the exit codes, the two streams, the JSON
//! contract, the REPL's line-at-a-time reading, the batch file's
//! stop-at-the-first-failure rule and the `chmod` mode's two forms.
//!
//! ## The fixture
//!
//! **No host**, no `~/.ssh` and no network beyond the loopback.
//!
//! ## The two halves of the claim
//!
//! The command needs the `trust` feature, so the **default** build does not
//! have it: the help does not advertise `sftp` and the parser calls it
//! unknown. The integration test checks the **source**, because the suite
//! builds the workspace with the feature on; the unit test in `main.rs` runs
//! in the build **without** it and checks the command tree itself.

#![cfg(feature = "trust")]

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use emuterra_cli::cmd_sftp::{self, SftpArgs};
use emuterra_cli::{Ctx, EXIT_OK, EXIT_USAGE};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshfs::test_server::{Faults, TestServer};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The directory the SFTP server serves.
const SERVED: &str = "srv";

/// The handler that serves the **SFTP server** over the channel's stream.
///
/// The fixture knows nothing about SFTP: it hands the stream over and steps
/// back, which is what keeps `emuterra-sshcore` free of any dependency on
/// `emuterra-sshfs`.
fn sftp_handler(root: PathBuf, faults: Faults) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        let faults = faults.clone();
        // The handler is called inside the server's event loop, so the serving
        // has to happen in a task of its own.
        tokio::spawn(async move {
            let server = TestServer::new(root, faults);
            server.serve(request.stream).await;
        });
    })
}

/// Everything one test needs: the server, the files and the runtime.
struct Harness {
    /// The runtime the fixture's server runs on — it has to outlive the test.
    #[allow(dead_code, reason = "the runtime has to be kept alive with the server")]
    runtime: Runtime,
    /// The fixture's server — the counts it keeps are the claims.
    server: TestServerHandle,
    /// The directory the fixture's files live in.
    dir: PathBuf,
    /// The directory the SFTP server serves.
    root: PathBuf,
    /// The configuration that authenticates with the **key**.
    config: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Raises the fixture server and writes its files.
fn harness() -> Harness {
    harness_with(Faults::default())
}

/// [`harness`], over a server that injects the faults it is given.
fn harness_with(faults: Faults) -> Harness {
    harness_sudo(faults, None)
}

/// [`harness_with`], over a server with a pretend `sudo`.
fn harness_sudo(faults: Faults, sudo: Option<emuterra_sshcore::test_support::SudoSim>) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-cli-sftp-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory of the test");

    let root = dir.join("served");
    std::fs::create_dir_all(root.join(SERVED)).expect("the served directory");

    let listener = runtime.block_on(async {
        TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a listener on the loopback")
    });
    let port = listener.local_addr().expect("the address").port();

    let host = ed25519_key();
    let client = ed25519_key();
    let files = write_fixture(&dir, port, "tester", &host, &client).expect("the fixture's files");
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host.clone(),
            authorized_keys: vec![client.public_key().clone()],
            subsystem: Some(sftp_handler(root.clone(), faults)),
            sudo,
            ..Default::default()
        },
        listener,
    ));

    Harness {
        runtime,
        server,
        dir,
        root,
        config: files.session_config,
    }
}

/// The command's context: the fixture's config, the fixture's settings and a
/// journal inside the fixture's own directory.
fn ctx(harness: &Harness) -> Ctx {
    let settings = harness.dir.join("settings.toml");
    std::fs::write(
        &settings,
        format!(
            "transfer.journal_path = \"{}\"\n",
            harness
                .dir
                .join("transfers.json")
                .to_string_lossy()
                .replace('\\', "/")
        ),
    )
    .expect("the settings");
    Ctx {
        json: false,
        ssh_config: Some(harness.config.clone()),
        settings_path: Some(settings),
        bookmarks_path: Some(harness.dir.join("bookmarks.toml")),
        vault_path: Some(harness.dir.join("vault.dat")),
        ..Default::default()
    }
}

/// The store the command is handed — never the OS keyring.
fn store() -> Arc<dyn SecretStore> {
    Arc::new(MemoryStore::new())
}

/// Runs one command — the **one-shot** shape.
fn one_shot(ctx: &Ctx, command: &[&str]) -> emuterra_cli::Output {
    let words: Vec<String> = command.iter().map(|word| (*word).to_string()).collect();
    let args = SftpArgs {
        host: ALIAS.to_string(),
        command: words,
        batch: None,
        stdin: false,
        scp: false,
        sudo: false,
    };
    let mut input = Cursor::new(Vec::new());
    cmd_sftp::output_with_store(ctx, &args, store(), &mut input)
}

/// Runs the **REPL** — the lines of `input`, one command per line.
fn repl(ctx: &Ctx, input: &str) -> emuterra_cli::Output {
    let args = SftpArgs {
        host: ALIAS.to_string(),
        command: Vec::new(),
        batch: None,
        stdin: false,
        scp: false,
        sudo: false,
    };
    let mut reader = Cursor::new(input.as_bytes().to_vec());
    cmd_sftp::output_with_store(ctx, &args, store(), &mut reader)
}

/// The path of a file on the server.
fn served_path(harness: &Harness, name: &str) -> PathBuf {
    harness.root.join(SERVED).join(name)
}

// ---------------------------------------------------------------------------
// The listing
// ---------------------------------------------------------------------------

/// The JSON of a listing names every file and its attributes.
///
/// "`--json` is a contract, not output" — a stable schema a script can read.
/// The attributes are the ones the server sent: the size, the mode, the owner
/// and the time.
#[test]
fn ls_json_lists_with_attributes() {
    let harness = harness();
    let mut ctx = ctx(&harness);
    ctx.json = true;
    std::fs::write(served_path(&harness, "one.bin"), b"12345").expect("the file on the server");

    let out = one_shot(&ctx, &["ls", &format!("/{SERVED}")]);
    assert_eq!(out.code, EXIT_OK, "the listing: {}", out.stderr);
    let document: serde_json::Value =
        serde_json::from_str(&out.stdout).expect("the output is JSON");
    assert_eq!(document["command"], "ls");
    let entries = document["entries"].as_array().expect("the entries");
    assert_eq!(
        entries.len(),
        1,
        "the directory holds one file: {entries:?}"
    );
    let entry = &entries[0];
    assert_eq!(entry["name"], "one.bin", "the file is named: {entry}");
    assert_eq!(entry["size"], 5, "the size is the server's: {entry}");
    assert_eq!(entry["type"], "file", "the kind is named: {entry}");
    assert!(
        entry["mode"].as_str().unwrap_or_default().starts_with('-'),
        "the mode is the letters: {entry}"
    );
    assert!(
        entry["mtime"].as_u64().is_some(),
        "the modification time is there: {entry}"
    );
}

/// A name that is not valid UTF-8 is printed **escaped**.
#[test]
fn a_non_utf8_name_is_printed_escaped() {
    if cfg!(windows) {
        eprintln!(
            "skipped: a name that is not valid UTF-8 cannot exist on Windows, so the \
             listing cannot be arranged there"
        );
        return;
    }
    let harness = harness();
    let ctx = ctx(&harness);
    let mut name: Vec<u8> = b"caf".to_vec();
    name.push(0xFF);
    name.extend_from_slice(b"-1.bin");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = harness
            .root
            .join(SERVED)
            .join(std::ffi::OsStr::from_bytes(&name));
        std::fs::write(&path, b"the bytes").expect("the file on the server");
    }

    let out = one_shot(&ctx, &["ls", &format!("/{SERVED}")]);
    assert_eq!(out.code, EXIT_OK, "the listing: {}", out.stderr);
    assert!(
        out.stdout.contains("caf\\xFF-1.bin"),
        "the bad byte is written out: {:?}",
        out.stdout
    );
    assert!(
        !out.stdout.contains('\u{FFFD}'),
        "the bad byte is not replaced: {:?}",
        out.stdout
    );
}

// ---------------------------------------------------------------------------
// The permissions
// ---------------------------------------------------------------------------

/// `chmod` takes the **octal** form and the **symbolic** form.
///
/// A mode is a number in base eight: `chmod 755` means `rwxr-xr-x`. Reading
/// the octal digits as decimal makes this
/// test red.
#[test]
fn chmod_accepts_octal_and_symbolic() {
    let harness = harness();
    let ctx = ctx(&harness);
    let path = served_path(&harness, "modes.bin");
    std::fs::write(&path, b"x").expect("the file on the server");

    // The **octal** form.
    let out = one_shot(&ctx, &["chmod", "755", &format!("/{SERVED}/modes.bin")]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    assert!(
        out.stdout.contains("-rwxr-xr-x"),
        "755 is rwxr-xr-x and not something else: {:?}",
        out.stdout
    );

    // The **symbolic** form, on top of what is there now: `u-x` takes the
    // user's execute bit away and leaves the rest alone.
    let out = one_shot(&ctx, &["chmod", "u-x", &format!("/{SERVED}/modes.bin")]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    // The mode this command works from is the **server's** answer to a
    // second `stat`, so the two platforms differ by the file's own rule and
    // not by the arithmetic: on Unix the `755` above is still there and
    // `-rw-r-xr-x` comes back; a Windows file carries no permission bits
    // (only the read-only attribute), so its server reports `0644` before
    // and after a `chmod` and there is no execute bit to take away. The
    // arithmetic itself is platform-free and is asserted on both platforms
    // by `the_symbolic_mode_is_chmod_ones` in
    // `crates/emuterra-ui/tests/file_ops.rs`.
    #[cfg(unix)]
    assert!(
        out.stdout.contains("-rw-r-xr-x"),
        "u-x takes the user's execute bit away: {:?}",
        out.stdout
    );
    #[cfg(windows)]
    assert!(
        out.stdout.contains("-rw-r--r--"),
        "a Windows file has no execute bit to take away, so the mode the server reports \
         is the platform's own: {:?}",
        out.stdout
    );
}

// ---------------------------------------------------------------------------
// The capacity
// ---------------------------------------------------------------------------

/// `df` reports the **statvfs** numbers.
///
/// The extension is OpenSSH's own, and the numbers are the server's — the
/// command prints them and does not compute them.
#[test]
fn df_reports_statvfs() {
    let harness = harness();
    let ctx = ctx(&harness);

    let out = one_shot(&ctx, &["df", &format!("/{SERVED}")]);
    assert_eq!(out.code, EXIT_OK, "df: {}", out.stderr);
    assert!(
        out.stdout.contains("4096"),
        "the block size is the server's: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("1000"),
        "the number of blocks is the server's: {:?}",
        out.stdout
    );
}

// ---------------------------------------------------------------------------
// The REPL and the batch
// ---------------------------------------------------------------------------

/// The REPL runs every line, and the session stays open.
///
/// The prompt is on **stderr** and the results are on **stdout** (stdout is
/// data).
#[test]
fn the_repl_runs_every_line_on_one_session() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "repl.bin"), b"x").expect("the file on the server");

    let out = repl(&ctx, &format!("ls /{SERVED}\nls -a /{SERVED}\npwd\nquit\n"));
    assert_eq!(out.code, EXIT_OK, "the REPL: {}", out.stderr);
    assert!(
        out.stdout.contains("repl.bin"),
        "the listing is on stdout: {:?}",
        out.stdout
    );
    assert!(
        out.stderr.contains("sftp> "),
        "the prompt is on stderr: {:?}",
        out.stderr
    );
    assert_eq!(
        harness.server.authentications(),
        1,
        "the whole REPL rides **one** authentication — the listing and the \
        transfer are the same session"
    );
}

/// A batch file runs every line and stops at the **first** failure.
///
/// A batch that keeps going after a failure is a batch that hides it: the
/// lines after the failure must not run, and the exit code is the failure's.
#[test]
fn a_batch_file_runs_every_line_and_stops_at_the_first_failure() {
    let harness = harness();
    let ctx = ctx(&harness);
    let batch = harness.dir.join("batch.txt");
    std::fs::write(
        &batch,
        format!("# the lines of a batch\nls /{SERVED}\nnosuchcommand\nmkdir /{SERVED}/never\n"),
    )
    .expect("the batch file");

    let args = SftpArgs {
        host: ALIAS.to_string(),
        command: Vec::new(),
        batch: Some(batch),
        stdin: false,
        scp: false,
        sudo: false,
    };
    let mut input = Cursor::new(Vec::new());
    let out = cmd_sftp::output_with_store(&ctx, &args, store(), &mut input);
    assert_eq!(
        out.code, EXIT_USAGE,
        "the unknown command is a usage fault: {:?} / {:?}",
        out.stdout, out.stderr
    );
    assert!(
        out.stderr.contains("nosuchcommand"),
        "the reason is named: {:?}",
        out.stderr
    );
    assert!(
        !harness.root.join(SERVED).join("never").exists(),
        "the line after the failure did not run"
    );
}

/// An unknown command is a **usage fault**.
#[test]
fn an_unknown_command_is_a_usage_fault() {
    let harness = harness();
    let ctx = ctx(&harness);

    let out = one_shot(&ctx, &["nosuchcommand"]);
    assert_eq!(
        out.code, EXIT_USAGE,
        "the fault: {:?} / {:?}",
        out.stdout, out.stderr
    );
    assert!(
        out.stderr.contains("nosuchcommand"),
        "the reason names the command: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("ls"),
        "the reason lists the commands: {:?}",
        out.stderr
    );
}

// ---------------------------------------------------------------------------
// The build
// ---------------------------------------------------------------------------

/// The **default** build has no `sftp`.
///
/// The command needs the `trust` feature, and a build without it does not
/// have the command **at all**: its help does not advertise it, and
/// `emt sftp` is an unknown subcommand.
///
/// The check is made on the **source** of the command line, because the
/// default build is not the one this test is compiled in — the suite builds
/// the workspace with `--features emuterra-cli/trust`. The unit test in
/// `main.rs` is the other half: it runs in the default build and asserts the
/// same thing there.
#[test]
fn the_default_cli_build_has_no_sftp_command() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"))
        .expect("the command line's source");
    let index = source
        .find("    Sftp {")
        .unwrap_or_else(|| panic!("the command `sftp` is in the source"));
    let above = &source[..index];
    let guarded = above
        .lines()
        .rev()
        .take(3)
        .any(|line| line.trim() == "#[cfg(feature = \"trust\")]");
    assert!(
        guarded,
        "the command `sftp` must be behind the `trust` feature: a build without it \
         must not have the command"
    );
}

/// The listing and the transfer ride **one** authentication.
///
/// A `put` into a **folder that is there already** keeps the file's own name.
///
/// The **merge** rule: a destination that names a folder is the
/// destination, and the file lands under it under its own name. A put that
/// took the folder's path for the file's own name would put the file where
/// nobody asked for it, and the bytes would be nowhere the person can see.
#[test]
fn a_put_into_an_existing_folder_keeps_the_files_own_name() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::create_dir_all(served_path(&harness, "into")).expect("the folder on the server");
    let local = harness.dir.join("merge-me.txt");
    std::fs::write(&local, b"the bytes that go up").expect("the local file");
    let local = local.to_string_lossy().replace('\\', "/");

    let out = one_shot(&ctx, &["put", &local, &format!("/{SERVED}/into")]);
    assert_eq!(out.code, EXIT_OK, "the put: {}", out.stderr);
    let landed = served_path(&harness, "into/merge-me.txt");
    assert!(
        landed.exists(),
        "the file kept its own name under the folder: {:?} / {:?}",
        out.stdout,
        out.stderr
    );
    assert_eq!(
        std::fs::read(&landed).expect("the file that went up"),
        b"the bytes that go up",
        "the bytes are the bytes that were sent"
    );
}

/// The REPL browses and moves files on the same session, so the person is
/// asked for the password **once**.
#[test]
fn the_session_authenticates_once() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "once.bin"), b"x").expect("the file on the server");
    // The file that goes up is one this test wrote, in its own directory:
    // `/etc/hostname` is a Unix path and says nothing about the command on a
    // machine that does not have it. The **forward slashes** keep the line a
    // single word on both platforms.
    let local = harness.dir.join("upload-me.txt");
    std::fs::write(&local, b"the bytes that go up").expect("the local file");
    let local = local.to_string_lossy().replace('\\', "/");

    let out = repl(
        &ctx,
        &format!("ls /{SERVED}\nput {local} /{SERVED}/host.txt\n"),
    );
    assert_eq!(out.code, EXIT_OK, "the REPL: {}", out.stderr);
    assert!(
        served_path(&harness, "host.txt").exists(),
        "the file went up: {:?} / {:?}",
        out.stdout,
        out.stderr
    );
    assert_eq!(
        harness.server.authentications(),
        1,
        "the browsing and the transfer are the same session"
    );
}

/// The symbolic `chmod` applies to the classes it **names**.
///
/// The `who` of a symbolic mode may name **more than one** class (`ug`, `go`,
/// `uo`, `aou`), and each of them is applied to **its own** class: a `who`
/// that was read as "all" would give `chmod ug=rw` the world-writable `0666`
/// and would take the **user's** write bit away with `chmod go-w`.
#[test]
fn the_symbolic_chmod_applies_to_the_classes_it_names() {
    let harness = harness();
    let ctx = ctx(&harness);
    let path = served_path(&harness, "who.bin");
    std::fs::write(&path, b"x").expect("the file on the server");
    let remote = format!("/{SERVED}/who.bin");

    // The file starts at `0644`.
    let out = one_shot(&ctx, &["chmod", "644", &remote]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    assert!(
        out.stdout.contains("-rw-r--r--"),
        "the file starts at 0644: {:?}",
        out.stdout
    );

    // `ug=rw` — the user and the group get the read and the write bits, and
    // the class that was not named does not.
    let out = one_shot(&ctx, &["chmod", "ug=rw", &remote]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    assert!(
        out.stdout.contains("-rw-rw----"),
        "ug=rw on a 0644 file gives 0660 and not 0666: {:?}",
        out.stdout
    );

    // `go-w` — the group and the other lose the write bit, and the **user**
    // keeps it.
    let out = one_shot(&ctx, &["chmod", "644", &remote]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    let out = one_shot(&ctx, &["chmod", "go-w", &remote]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    assert!(
        out.stdout.contains("-rw-r--r--"),
        "go-w leaves the user's write bit alone: {:?}",
        out.stdout
    );

    // `uo+x` — the user and the other get the execute bit, and the group
    // does not.
    let out = one_shot(&ctx, &["chmod", "644", &remote]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    let out = one_shot(&ctx, &["chmod", "uo+x", &remote]);
    assert_eq!(out.code, EXIT_OK, "the chmod: {}", out.stderr);
    assert!(
        out.stdout.contains("-rwxr--r-x"),
        "uo+x gives the user and the other the execute bit: {:?}",
        out.stdout
    );
}

// ---------------------------------------------------------------------------
// The copy
// ---------------------------------------------------------------------------

/// The command line's `cp` copies what the **pane's** copy copies.
///
/// The two are one operation — *copy entries into a folder* — and the rule
/// that decides **where** a copied entry lands is
/// [`emuterra_core::copy`]'s, so the window and the command line cannot
/// answer the question differently.
#[test]
fn the_cli_copies_what_the_pane_copies() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "one.bin"), b"the bytes").expect("the file on the server");
    std::fs::create_dir_all(served_path(&harness, "into")).expect("the folder on the server");

    let out = one_shot(
        &ctx,
        &[
            "cp",
            &format!("/{SERVED}/one.bin"),
            &format!("/{SERVED}/into"),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "the copy: {}", out.stderr);

    // The bytes arrived, and they are the bytes that were there.
    let copied = served_path(&harness, "into/one.bin");
    assert_eq!(
        std::fs::read(&copied).expect("the copy is there"),
        b"the bytes",
        "the copy holds the source's bytes"
    );

    // And the destination is the one the **pane's** rule decides.
    let expected = emuterra_core::copy::destination_path(&format!("/{SERVED}/into"), "one.bin")
        .expect("the name is a safe component");
    assert_eq!(expected, format!("/{SERVED}/into/one.bin"));
    assert!(
        out.stdout.contains(&expected),
        "the command names the destination the pane's rule decides: {:?}",
        out.stdout
    );
}

/// A name with a shell character is copied as a **name**.
///
/// The name is **data**: it is never a command and never a fragment of one,
/// and the copy puts it where the rule says — as one component of a path.
#[test]
fn a_name_with_a_shell_character_is_copied_as_a_name() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "a&calc.exe"), b"the bytes")
        .expect("the file on the server");
    std::fs::create_dir_all(served_path(&harness, "into")).expect("the folder on the server");

    let out = one_shot(
        &ctx,
        &[
            "cp",
            &format!("/{SERVED}/a&calc.exe"),
            &format!("/{SERVED}/into"),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "the copy: {}", out.stderr);
    assert!(
        served_path(&harness, "into/a&calc.exe").exists(),
        "the file is there under its own name: {:?}",
        out.stdout
    );
}

/// A name that may not become a path component is **refused**, and nothing is
/// copied.
///
/// `..` is not a file's name: it means "the folder above", and a copy that
/// took it out of the folder the person named would be a copy nobody asked
/// for.
#[test]
fn a_name_that_may_not_be_a_component_is_refused() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::create_dir_all(served_path(&harness, "into")).expect("the folder on the server");

    let out = one_shot(
        &ctx,
        &["cp", &format!("/{SERVED}/.."), &format!("/{SERVED}/into")],
    );
    assert_ne!(out.code, EXIT_OK, "the copy was refused: {:?}", out.stdout);
    assert!(
        out.stderr.contains("refused"),
        "the reason says so: {:?}",
        out.stderr
    );
}

/// `cp SRC DST` with a `DST` that is not a folder copies **one file to a new
/// name** — the shell's half of the window's *Duplicate* — on the server when
/// it advertises `copy-data`, and it refuses a name that is already there.
#[test]
fn the_cli_copies_one_file_to_a_new_name_and_refuses_an_existing_one() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "a.log"), b"the bytes").expect("the file");
    std::fs::write(served_path(&harness, "taken.log"), b"other").expect("the file");

    let out = one_shot(
        &ctx,
        &[
            "cp",
            &format!("/{SERVED}/a.log"),
            &format!("/{SERVED}/a copy.log"),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "the copy: {}", out.stderr);
    assert_eq!(
        std::fs::read(served_path(&harness, "a copy.log")).expect("the copy"),
        b"the bytes"
    );
    assert!(
        out.stdout.contains("copied on the server"),
        "the output says which way: {:?}",
        out.stdout
    );

    let out = one_shot(
        &ctx,
        &[
            "cp",
            &format!("/{SERVED}/a.log"),
            &format!("/{SERVED}/taken.log"),
        ],
    );
    assert_ne!(out.code, EXIT_OK, "an existing name is refused");
    assert_eq!(
        std::fs::read(served_path(&harness, "taken.log")).expect("untouched"),
        b"other"
    );
}

// --------------------------------------------------------------------------:
// the destination of `get`, its exit code, the missing identity
// ---------------------------------------------------------------------------

/// `get FILE DIR` and `get FILE DIR/` put the file into the existing directory
/// under the remote name, as OpenSSH's `sftp` does.
#[test]
fn get_into_an_existing_directory_uses_the_remote_name() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "one.bin"), b"the bytes").unwrap();
    for (tag, slash) in [("plain", ""), ("slash", "/")] {
        let dir = harness.dir.join(format!("into-{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        let out = one_shot(
            &ctx,
            &[
                "get",
                &format!("/{SERVED}/one.bin"),
                &format!("{}{slash}", dir.display()),
            ],
        );
        assert_eq!(out.code, EXIT_OK, "{tag}: {} {}", out.stdout, out.stderr);
        assert_eq!(std::fs::read(dir.join("one.bin")).unwrap(), b"the bytes");
    }
}

/// A one-command `get` whose transfer failed exits non-zero, with one cross.
#[test]
fn a_failed_get_exits_non_zero() {
    let harness = harness();
    let ctx = ctx(&harness);
    std::fs::write(served_path(&harness, "one.bin"), b"x").unwrap();
    let blocker = harness.dir.join("a-file");
    std::fs::write(&blocker, b"x").unwrap();
    let out = one_shot(
        &ctx,
        &[
            "get",
            &format!("/{SERVED}/one.bin"),
            &format!("{}/inside", blocker.display()),
        ],
    );
    assert_ne!(out.code, EXIT_OK, "{} {}", out.stdout, out.stderr);
    assert!(out.stdout.contains("✗ get"), "{:?}", out.stdout);
}

/// An `IdentityFile` the config names and the disk lacks is skipped: the next
/// key authenticates (`ssh_config(5)`, and what the window does).
#[test]
fn a_missing_identity_file_is_skipped() {
    let harness = harness();
    let mut ctx = ctx(&harness);
    let original = std::fs::read_to_string(&harness.config).unwrap();
    let config = harness.dir.join("missing-identity.config");
    std::fs::write(
        &config,
        format!(
            "Host *\n  IdentityFile {}/no-such-key\n\n{original}",
            harness.dir.display()
        ),
    )
    .unwrap();
    ctx.ssh_config = Some(config);
    let out = one_shot(&ctx, &["pwd"]);
    assert_eq!(out.code, EXIT_OK, "{} {}", out.stdout, out.stderr);
}

/// Builds `srv/tree` with hidden folders, a file with a hidden name and a
/// link to a folder **outside** it.
fn a_tree(harness: &Harness) {
    let tree = served_path(harness, "tree");
    std::fs::create_dir_all(tree.join(".cachedata/deep/.hidden")).expect("the folders");
    std::fs::write(tree.join(".cachedata/index.db"), b"db").expect("a file");
    std::fs::write(tree.join(".cachedata/index.db-wal"), b"wal").expect("a file");
    std::fs::write(tree.join(".cachedata/deep/.hidden/x"), b"x").expect("a file");
    std::fs::write(tree.join("a.json"), b"{}").expect("a file");
    std::fs::create_dir_all(served_path(harness, "outside")).expect("the outside folder");
    std::fs::write(served_path(harness, "outside/keep.txt"), b"keep").expect("a file");
}

/// `rm -r` is the window's recursive *Delete*: without `--yes` it removes
/// nothing and exits 2; with it the folder goes with hidden folders and a
/// link that is unlinked and never followed.
#[test]
fn rm_r_removes_a_folder_with_everything_in_it_and_needs_yes() {
    let harness = harness();
    let ctx = ctx(&harness);
    a_tree(&harness);
    let refused = one_shot(&ctx, &["rm", "-r", "/srv/tree"]);
    assert_eq!(refused.code, EXIT_USAGE, "{}", refused.stderr);
    assert!(refused.stderr.contains("--yes"), "{}", refused.stderr);
    assert!(
        served_path(&harness, "tree/a.json").exists(),
        "nothing was removed"
    );

    let made = one_shot(&ctx, &["ln", "-s", "/srv/outside", "/srv/tree/to-outside"]);
    assert_eq!(made.code, EXIT_OK, "{}", made.stderr);
    let out = one_shot(&ctx, &["rm", "-r", "--yes", "/srv/tree"]);
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    assert!(out.stdout.contains("removed"), "{}", out.stdout);
    assert!(!served_path(&harness, "tree").exists());
    assert!(
        served_path(&harness, "outside/keep.txt").exists(),
        "the link was not followed"
    );
}

/// A remove that leaves entries behind exits 1, names each entry and the
/// reason, and still removes what it can.
#[test]
fn rm_r_reports_each_entry_the_server_refuses() {
    let harness = harness_with(Faults {
        refuse_remove_names: vec!["index.db-wal".to_string()],
        ..Faults::default()
    });
    let ctx = ctx(&harness);
    a_tree(&harness);
    let out = one_shot(&ctx, &["rm", "-r", "-y", "/srv/tree"]);
    assert_eq!(out.code, emuterra_cli::EXIT_GENERAL, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("could not remove \"/srv/tree/.cachedata/index.db-wal\""),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("SSH_FX_FAILURE"), "{}", out.stderr);
    assert!(!out.stderr.contains("listing"), "{}", out.stderr);
    assert!(served_path(&harness, "tree/.cachedata/index.db-wal").exists());
    assert!(!served_path(&harness, "tree/a.json").exists());
}

// ---------------------------------------------------------------------------
// `--sudo`
// ---------------------------------------------------------------------------

/// A one-shot command with the `sudo` and `scp` flags as given.
fn one_shot_sudo(ctx: &Ctx, scp: bool, command: &[&str]) -> emuterra_cli::Output {
    let args = SftpArgs {
        host: ALIAS.to_string(),
        command: command.iter().map(|word| (*word).to_string()).collect(),
        batch: None,
        stdin: false,
        scp,
        sudo: true,
    };
    cmd_sftp::output_with_store(ctx, &args, store(), &mut Cursor::new(Vec::new()))
}

const SUDO_SERVER: &str = "/usr/lib/openssh/sftp-server";

#[test]
fn sudo_runs_the_server_under_sudo_n_on_an_exec_channel() {
    let harness = harness_sudo(
        Faults::default(),
        Some(emuterra_sshcore::test_support::SudoSim {
            server_path: Some(SUDO_SERVER.to_string()),
            password: None,
            refuse: None,
        }),
    );
    std::fs::write(served_path(&harness, "rooted.txt"), b"x").unwrap();
    let out = one_shot_sudo(&ctx(&harness), false, &["ls", "/srv"]);
    assert_eq!(
        out.code,
        emuterra_cli::EXIT_OK,
        "{:?} {:?}",
        out.stdout,
        out.stderr
    );
    assert!(out.stdout.contains("rooted.txt"), "{:?}", out.stdout);
    let execs = harness.server.execs();
    assert!(
        execs
            .iter()
            .any(|c| c == &format!("sudo -n -- {SUDO_SERVER}")),
        "{execs:?}"
    );
}

#[test]
fn sudo_with_scp_is_refused_with_the_reason_before_any_connection() {
    let harness = harness();
    let out = one_shot_sudo(&ctx(&harness), true, &["ls", "/"]);
    assert_eq!(out.code, emuterra_cli::EXIT_USAGE, "{:?}", out.stderr);
    assert!(out.stderr.contains("--sudo needs SFTP"), "{:?}", out.stderr);
    assert_eq!(harness.server.authentications(), 0, "nothing connected");
}

#[test]
fn a_sudo_password_is_not_read_from_a_pipe_and_nothing_runs_under_sudo() {
    let harness = harness_sudo(
        Faults::default(),
        Some(emuterra_sshcore::test_support::SudoSim {
            server_path: Some(SUDO_SERVER.to_string()),
            password: Some("sudo-p4ss-fixture".to_string()),
            refuse: None,
        }),
    );
    let out = one_shot_sudo(&ctx(&harness), false, &["ls", "/srv"]);
    assert_ne!(out.code, emuterra_cli::EXIT_OK);
    assert!(!out.stderr.contains("sudo-p4ss-fixture") && !out.stdout.contains("sudo-p4ss-fixture"));
    assert!(
        !harness
            .server
            .execs()
            .iter()
            .any(|c| c.starts_with("sudo -S") || c.starts_with("sudo -n --")),
        "{:?}",
        harness.server.execs()
    );
}

// ---------------------------------------------------------------------------
// Compare
// ---------------------------------------------------------------------------

/// `compare LOCAL REMOTE` prints the classification the Files page marks its
/// rows with (`emuterra_transfer::compare_listings`): only-left, only-right,
/// newer-left, newer-right and different, one line per name that differs.
#[test]
fn compare_prints_the_files_page_classification() {
    let harness = harness();
    let ctx = ctx(&harness);
    let local = harness.dir.join("local-side");
    std::fs::create_dir_all(&local).expect("the local folder");
    let remote = harness.root.join(SERVED);
    let at = |secs: u64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    let put = |dir: &std::path::Path, name: &str, body: &[u8], secs: u64| {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("a file");
        std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_modified(at(secs))
            .expect("the time");
    };
    put(&local, "same.txt", b"abc", 1_000_000);
    put(&remote, "same.txt", b"abc", 1_000_000);
    put(&local, "mine.txt", b"1", 1_000_000);
    put(&remote, "yours.txt", b"1", 1_000_000);
    put(&local, "fresh.txt", b"abc", 2_000_000);
    put(&remote, "fresh.txt", b"abc", 1_000_000);
    put(&local, "stale.txt", b"abc", 1_000_000);
    put(&remote, "stale.txt", b"abc", 2_000_000);
    put(&local, "size.txt", b"abc", 1_000_000);
    put(&remote, "size.txt", b"abcdef", 1_000_000);

    let out = one_shot(
        &ctx,
        &["compare", &local.to_string_lossy(), &format!("/{SERVED}")],
    );
    assert_eq!(out.code, EXIT_OK, "the compare: {}", out.stderr);
    let lines: Vec<Vec<&str>> = out
        .stdout
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    let class_of = |name: &str| {
        lines
            .iter()
            .find(|words| words.last() == Some(&name))
            .map(|words| words[0])
    };
    assert_eq!(class_of("same.txt"), None, "{}", out.stdout);
    assert_eq!(class_of("mine.txt"), Some("only-left"));
    assert_eq!(class_of("yours.txt"), Some("only-right"));
    assert_eq!(class_of("fresh.txt"), Some("newer-left"));
    assert_eq!(class_of("stale.txt"), Some("newer-right"));
    assert_eq!(class_of("size.txt"), Some("different"));
    assert!(
        out.stdout.contains("3 different · 2 only on one side"),
        "the summary: {}",
        out.stdout
    );
}
