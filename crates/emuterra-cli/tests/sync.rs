//! `emt sync` and `emt diff`.
//!
//! ## What is under test
//!
//! * a dry run writes **nothing**;
//! * a sync **never deletes** without `--delete`, and the flag removes **only**
//!   what is extra on the destination;
//! * the comparison is **one** comparison, and `--checksum` finds a change
//!   that kept the size and the time;
//! * the text diff of two files is the unified form and the exit code `diff`
//!   gives.
//!
//! ## The fixture
//!
//! Two kinds of test, and both are real:
//!
//! * the **local** tests use two temporary folders — a test that touches a
//!   file of the developer's machine is a test that changes the world;

#![cfg(feature = "trust")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_cli::cmd_sync::{DiffArgs, SyncArgs};
use emuterra_cli::cmd_transfer::{Progress, TransferProgress};
use emuterra_cli::{Ctx, EXIT_OK, EXIT_USAGE};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshfs::test_server::{Faults, Stats, TestServer};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The size of the file that is **over the bound** — and **bigger than one
/// read**: the reader asks for 64 KiB at a time, so a program that read this
/// file would cost several round trips.
const BIG: usize = 256 * 1024;

/// The directory the SFTP server serves.
const SERVED: &str = "srv";

/// The handler that serves the **SFTP server** over the channel's stream.
fn sftp_handler(root: PathBuf, servers: Arc<Mutex<Vec<Arc<Stats>>>>) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        let servers = Arc::clone(&servers);
        tokio::spawn(async move {
            let server = TestServer::new(root, Faults::default());
            // The **counters** of this server are kept: a test that asks
            // "was the file read?" asks the server, because the server is
            // the only one that saw the requests.
            let stats = server.stats();
            if let Ok(mut servers) = servers.lock() {
                servers.push(stats);
            }
            server.serve(request.stream).await;
        });
    })
}

/// Everything one test needs: the server, the files and the runtime.
struct Harness {
    /// The runtime the fixture's server runs on — it has to outlive the test.
    #[allow(dead_code, reason = "the runtime has to be kept alive with the server")]
    runtime: Runtime,
    /// The fixture's server.
    #[allow(dead_code, reason = "the server's counters are the claims")]
    server: TestServerHandle,
    /// The directory the fixture's files live in.
    dir: PathBuf,
    /// The directory the SFTP server serves.
    root: PathBuf,
    /// The configuration that authenticates with the **key**.
    config: PathBuf,
    /// The counters of every SFTP server this harness raised — one per
    /// connection.
    servers: Arc<Mutex<Vec<Arc<Stats>>>>,
}

impl Harness {
    /// How many requests the SFTP servers have answered, in all.
    ///
    /// It is the number of round trips the program made, and it is how a
    /// test sees that a file was **not read**: a read costs an `OPEN`, a
    /// `READ` and a `CLOSE`, and a refusal that only asks for the size
    /// costs none of them.
    fn requests(&self) -> usize {
        self.servers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|stats| stats.requests.load(std::sync::atomic::Ordering::SeqCst))
            .sum()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Raises the fixture server and writes its files.
fn harness() -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-cli-sync-{}-{:?}",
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
    let servers: Arc<Mutex<Vec<Arc<Stats>>>> = Arc::new(Mutex::new(Vec::new()));
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host.clone(),
            authorized_keys: vec![client.public_key().clone()],
            subsystem: Some(sftp_handler(root.clone(), Arc::clone(&servers))),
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
        servers,
    }
}

/// The command's context: the fixture's config and the fixture's settings.
fn ctx(harness: &Harness) -> Ctx {
    ctx_with(harness, "")
}

/// The command's context with **one more setting**.
///
/// The extra line is the person's own settings, so a test can put the
/// program under a bound of its own — the text diff's `sftp.diff_text_max_kb`
/// is the one that matters here.
fn ctx_with(harness: &Harness, extra: &str) -> Ctx {
    let settings = harness.dir.join("settings.toml");
    std::fs::write(
        &settings,
        format!(
            "transfer.journal_path = \"{}\"\n{extra}",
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

/// A sink that keeps nothing.
fn sink() -> Progress {
    Arc::new(Mutex::new(|_: TransferProgress| {}))
}

/// A folder of this machine, inside the test's own directory.
fn folder(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.join(name);
    std::fs::create_dir_all(&path).expect("the folder");
    path
}

/// A file with bytes, and the time it was written at.
fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the folder of the file");
    }
    std::fs::write(path, bytes).expect("the file");
}

/// The names of the files of a folder, sorted.
fn names_of(root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return names;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() {
            let mut inner = names_of(&entry.path());
            inner.sort();
            names.push(format!("{name}/{}", inner.join(",")));
        } else {
            names.push(name);
        }
    }
    names.sort();
    names
}

/// The bytes of a file, or the marker that it is not there.
fn bytes_of(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// The arguments of a sync of two folders of this machine.
fn sync_args(source: &Path, destination: &Path) -> SyncArgs {
    SyncArgs {
        source: source.to_string_lossy().into_owned(),
        destination: destination.to_string_lossy().into_owned(),
        delete: false,
        dry_run: false,
        checksum: false,
        stdin: false,
    }
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// A dry run writes **nothing**.
///
/// Not a file, not a directory, not the destination folder itself: the plan
/// is the answer and the plan is enough. The names **and** the bytes of the
/// destination are compared before and after.
#[test]
fn a_dry_run_writes_nothing() {
    let harness = harness();
    let ctx = ctx(&harness);
    let source = folder(&harness, "dry-source");
    let destination = folder(&harness, "dry-destination");
    write_file(&source.join("new.txt"), b"new");
    write_file(&destination.join("old.txt"), b"old");

    let before = names_of(&destination);
    let before_bytes = bytes_of(&destination.join("old.txt"));

    let mut args = sync_args(&source, &destination);
    args.dry_run = true;
    let out = emuterra_cli::cmd_sync::sync_output(&ctx, &args, store(), sink());
    assert_eq!(out.code, EXIT_OK, "the dry run: {}", out.stderr);
    assert!(
        out.stdout.contains("nothing was written"),
        "the plan says that nothing was written: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("new.txt"),
        "the plan names the file it would have copied: {:?}",
        out.stdout
    );

    assert_eq!(
        names_of(&destination),
        before,
        "a dry run must not write a thing"
    );
    assert_eq!(
        bytes_of(&destination.join("old.txt")),
        before_bytes,
        "a dry run must not change a byte"
    );
    assert!(
        !destination.join("new.txt").exists(),
        "the file of the plan was not copied"
    );
}

/// A sync without `--delete` leaves the extra files alone.
///
/// The removals are the one destructive thing a sync can do, and they need
/// the flag **every time**: there is no setting that turns them on.
#[test]
fn sync_without_delete_leaves_extra_files() {
    let harness = harness();
    let ctx = ctx(&harness);
    let source = folder(&harness, "keep-source");
    let destination = folder(&harness, "keep-destination");
    write_file(&source.join("same.txt"), b"the same");
    write_file(&source.join("sub").join("new.txt"), b"new");
    write_file(&destination.join("same.txt"), b"the same");
    write_file(&destination.join("extra.txt"), b"extra");

    // The file that is the same on both sides must have the same **time**,
    // or the comparison would call it different for the wrong reason.
    let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    set_time(&source.join("same.txt"), time);
    set_time(&destination.join("same.txt"), time);

    let out = emuterra_cli::cmd_sync::sync_output(
        &ctx,
        &sync_args(&source, &destination),
        store(),
        sink(),
    );
    assert_eq!(out.code, EXIT_OK, "the sync: {}", out.stderr);

    assert!(
        destination.join("extra.txt").exists(),
        "the extra file is left alone without --delete"
    );
    assert_eq!(
        bytes_of(&destination.join("sub").join("new.txt")),
        Some(b"new".to_vec()),
        "the file of the source was copied"
    );
}

/// With `--delete`, **only** the extras go.
#[test]
fn sync_with_delete_removes_only_extras() {
    let harness = harness();
    let ctx = ctx(&harness);
    let source = folder(&harness, "delete-source");
    let destination = folder(&harness, "delete-destination");
    write_file(&source.join("kept.txt"), b"kept");
    write_file(&destination.join("kept.txt"), b"kept");
    write_file(&destination.join("extra.txt"), b"extra");
    write_file(&destination.join("extra-dir").join("inside.txt"), b"inside");

    let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    set_time(&source.join("kept.txt"), time);
    set_time(&destination.join("kept.txt"), time);

    let mut args = sync_args(&source, &destination);
    args.delete = true;
    let out = emuterra_cli::cmd_sync::sync_output(&ctx, &args, store(), sink());
    assert_eq!(out.code, EXIT_OK, "the sync: {}", out.stderr);

    assert!(
        destination.join("kept.txt").exists(),
        "the file that is on both sides stays"
    );
    assert!(
        !destination.join("extra.txt").exists(),
        "the extra file was removed"
    );
    assert!(
        !destination.join("extra-dir").exists(),
        "the extra directory was removed"
    );
}

/// The JSON names **every** difference.
#[test]
fn diff_json_names_every_difference() {
    let harness = harness();
    let mut ctx = ctx(&harness);
    ctx.json = true;
    let left = folder(&harness, "diff-left");
    let right = folder(&harness, "diff-right");
    write_file(&left.join("only-left.txt"), b"left");
    write_file(&right.join("only-right.txt"), b"right");

    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: false,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_eq!(out.code, 1, "the folders differ: {}", out.stdout);
    let document: serde_json::Value =
        serde_json::from_str(&out.stdout).expect("the output is JSON");
    let differences = document["differences"].as_array().expect("the differences");
    assert_eq!(
        differences.len(),
        2,
        "both differences are named: {differences:?}"
    );
    let kinds: Vec<String> = differences
        .iter()
        .map(|difference| difference["kind"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        kinds.contains(&"only-left".to_string()),
        "the file of the left side is named: {kinds:?}"
    );
    assert!(
        kinds.contains(&"only-right".to_string()),
        "the file of the right side is named: {kinds:?}"
    );
}

/// The text diff of two files exits **1** when they differ.
#[test]
fn diff_text_exits_one_when_files_differ() {
    let harness = harness();
    let ctx = ctx(&harness);
    let left = harness.dir.join("left.txt");
    let right = harness.dir.join("right.txt");
    write_file(&left, b"one\ntwo\n");
    write_file(&right, b"one\nthree\n");

    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    assert_eq!(out.code, 1, "the files differ: {}", out.stdout);
    assert!(
        out.stdout.contains("@@"),
        "the unified form is printed: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("-two"),
        "the line that is gone is shown: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("+three"),
        "the line that came is shown: {:?}",
        out.stdout
    );

    // The same file against itself: the same answer, and the code of `diff`.
    let same = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: left.to_string_lossy().into_owned(),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    assert_eq!(same.code, EXIT_OK, "the file is the same: {}", same.stdout);
}

/// `--checksum` finds a change that kept the size **and** the time.
///
/// Without it the two files are the same — the size is the same and the
/// time is the same — and with it the **content** is what is compared.
#[test]
fn checksum_finds_a_same_size_same_mtime_change() {
    let harness = harness();
    let ctx = ctx(&harness);
    let left = folder(&harness, "hash-left");
    let right = folder(&harness, "hash-right");
    write_file(&left.join("x.txt"), b"aaaa");
    write_file(&right.join("x.txt"), b"bbbb");
    let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    set_time(&left.join("x.txt"), time);
    set_time(&right.join("x.txt"), time);

    // Without the checksum the two folders are the same.
    let plain = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: false,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_eq!(
        plain.code, EXIT_OK,
        "the size and the time are the same: {:?}",
        plain.stdout
    );

    // With it the content is what is compared, and the change is found.
    let hashed = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: true,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_eq!(hashed.code, 1, "the content differs: {:?}", hashed.stdout);
    assert!(
        hashed.stdout.contains("the content differs"),
        "the difference is named: {:?}",
        hashed.stdout
    );
}

/// A file is not a folder: the command says so and points at `--text`.
#[test]
fn a_file_compared_with_another_file_needs_the_text_flag() {
    let harness = harness();
    let ctx = ctx(&harness);
    let left = harness.dir.join("one.txt");
    let right = harness.dir.join("two.txt");
    write_file(&left, b"one");
    write_file(&right, b"two");
    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: false,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_eq!(out.code, EXIT_USAGE, "the fault: {}", out.stderr);
    assert!(
        out.stderr.contains("--text"),
        "the message says what to do: {:?}",
        out.stderr
    );
}

// ---------------------------------------------------------------------------
// The remote side
// ---------------------------------------------------------------------------

/// A folder goes up to the server and comes back.
///
/// The bytes ride the **same runner** the transfers use — the engine, the
/// chunking, the verification and the atomic replace — and the connection is
/// **one**.
#[test]
fn sync_uploads_a_folder_to_the_server() {
    let harness = harness();
    let ctx = ctx(&harness);
    let source = folder(&harness, "upload-source");
    write_file(&source.join("up.txt"), b"the bytes");
    write_file(&source.join("sub").join("deep.txt"), b"deeper");

    let mut args = sync_args(&source, Path::new("/"));
    args.source = source.to_string_lossy().into_owned();
    args.destination = format!("{ALIAS}:/{SERVED}");
    let out = emuterra_cli::cmd_sync::sync_output(&ctx, &args, store(), sink());
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);

    let served = harness.root.join(SERVED);
    assert_eq!(
        bytes_of(&served.join("up.txt")),
        Some(b"the bytes".to_vec()),
        "the file is on the server"
    );
    assert_eq!(
        bytes_of(&served.join("sub").join("deep.txt")),
        Some(b"deeper".to_vec()),
        "the file of the sub-folder is on the server"
    );
    assert_eq!(
        harness.server.authentications(),
        1,
        "the sync rides **one** authentication"
    );
}

/// A folder comes down from the server.
#[test]
fn sync_downloads_a_folder_from_the_server() {
    let harness = harness();
    let ctx = ctx(&harness);
    let served = harness.root.join(SERVED);
    write_file(&served.join("down.txt"), b"from the server");

    let destination = folder(&harness, "download-destination");
    let mut args = sync_args(Path::new("/"), &destination);
    args.source = format!("{ALIAS}:/{SERVED}");
    args.destination = destination.to_string_lossy().into_owned();
    let out = emuterra_cli::cmd_sync::sync_output(&ctx, &args, store(), sink());
    assert_eq!(out.code, EXIT_OK, "the download: {}", out.stderr);

    assert_eq!(
        bytes_of(&destination.join("down.txt")),
        Some(b"from the server".to_vec()),
        "the file came down"
    );
}

/// The **default** build has neither `sync` nor `diff`.
///
/// The commands may open a connection, so they are behind the `trust`
/// feature, and a build without it does not have them **at all**: its help
/// does not advertise them and the parser calls them unknown.
///
/// The check is made on the **source** of the command line, because the
/// default build is not the one this test is compiled in — the suite builds
/// the workspace with `--features emuterra-cli/trust`. The unit test in
/// `main.rs` is the other half: it runs in the default build and asserts the
/// same thing there.
#[test]
fn the_default_cli_build_has_no_sync_or_diff_command() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"))
        .expect("the command line's source");
    for command in ["    Sync {", "    Diff {"] {
        let index = source
            .find(command)
            .unwrap_or_else(|| panic!("the command {command} is in the source"));
        let above = &source[..index];
        let guarded = above
            .lines()
            .rev()
            .take(3)
            .any(|line| line.trim() == "#[cfg(feature = \"trust\")]");
        assert!(
            guarded,
            "the command {command} must be behind the `trust` feature: a build without it \
             must not have the command"
        );
    }
}

/// A file that is **over the bound** is refused — and it is **not read**.
///
/// The bound is the person's own `sftp.diff_text_max_kb`, and the refusal
/// happens **before** the file is read: the size is asked for and the reading
/// never starts. The proof is the file's **mode** — it is `000`, so a read
/// would fail with "Permission denied" — and the answer is still the
/// refusal, which means the size was taken without reading a byte of it.
#[test]
fn a_text_diff_refuses_an_oversized_local_file_without_reading_it() {
    let harness = harness();
    let ctx = ctx_with(&harness, "sftp.diff_text_max_kb = 1\n");
    let left = harness.dir.join("small.txt");
    write_file(&left, b"one\n");
    let right = harness.dir.join("big.txt");
    write_file(&right, &vec![b'x'; 4096]);
    // The file cannot be read: a read would fail with "Permission denied".
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&right, std::fs::Permissions::from_mode(0o000))
            .expect("the mode of the file");
    }

    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    assert_eq!(out.code, EXIT_USAGE, "the fault: {}", out.stderr);
    assert!(
        out.stderr.contains("too large to compare as text"),
        "the file is refused for its size: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("4096 bytes"),
        "the size is named: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("1024 bytes"),
        "the limit is named: {:?}",
        out.stderr
    );
    assert!(
        !out.stderr.contains("Permission denied"),
        "the file was not read: {:?}",
        out.stderr
    );
}

/// A file of the **server** that is over the bound is refused as well.
///
/// The bound is asked of the server — the size comes with the `STAT` — and
/// the file is **not read**: the answer names the size the server reported,
/// and the server's own counters show that the second run — of a file that
/// **is** under the bound — cost three requests more (the `OPEN`, the
/// `READ` and the `CLOSE` of a file that is read).
#[test]
fn a_text_diff_refuses_an_oversized_remote_file() {
    let harness = harness();
    let ctx = ctx_with(&harness, "sftp.diff_text_max_kb = 1\n");
    let served = harness.root.join(SERVED);
    // The file is **bigger than one read** (the reader asks for 64 KiB at a
    // time), so a program that read it would cost several `READ`s.
    write_file(&served.join("big.txt"), &vec![b'x'; BIG]);
    write_file(&served.join("small.txt"), b"one\n");
    let left = harness.dir.join("small.txt");
    write_file(&left, b"one\n");

    // The **oversized** file: refused, and the requests are counted.
    let before = harness.requests();
    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}/big.txt"),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    let after_big = harness.requests();
    assert_eq!(out.code, EXIT_USAGE, "the fault: {}", out.stderr);
    assert!(
        out.stderr.contains("too large to compare as text"),
        "the file is refused for its size: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains(&format!("{BIG} bytes")),
        "the size is named: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("1024 bytes"),
        "the limit is named: {:?}",
        out.stderr
    );

    // The **small** file: read, and the requests are counted again.
    let small = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}/small.txt"),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    assert_eq!(small.code, EXIT_OK, "the small file: {}", small.stderr);
    let after_small = harness.requests();
    assert!(
        after_big - before <= 2,
        "the oversized file was not read: the refusal cost {} request(s) — it asked for \
         the size and stopped, and a read of this file would cost an OPEN, {} READs and \
         a CLOSE",
        after_big - before,
        BIG / (64 * 1024)
    );
    assert!(
        after_small > after_big,
        "the read of a small file costs more round trips than the refusal: {} and {}",
        after_small,
        after_big
    );
}

/// The **checksum** of a file that is over the text bound is still taken.
///
/// The two paths answer **differently** and both answers are right: the
/// checksum hashes the **whole** file — in chunks, so the file is never in
/// memory — and the text diff **refuses** a file that is too big to compare
/// as text. The file here is the same size and has the same time on both
/// sides, so the checksum is the **only** thing that finds the difference.
#[test]
fn a_checksum_compares_a_file_that_is_bigger_than_the_text_bound() {
    let harness = harness();
    let ctx = ctx_with(&harness, "sftp.diff_text_max_kb = 1\n");
    let served = harness.root.join(SERVED);
    write_file(&served.join("big.txt"), &vec![b'x'; 4096]);
    let local = folder(&harness, "big-local");
    write_file(&local.join("big.txt"), &vec![b'x'; 4095]);
    write_file(
        &local.join("big.txt"),
        &[&vec![b'x'; 4095][..], b"y"].concat(),
    );
    // The same time on both sides: the size and the time are the same, so
    // only the **content** differs.
    let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    set_time(&served.join("big.txt"), time);
    set_time(&local.join("big.txt"), time);

    // The checksum: the whole file is hashed, and the difference is found.
    let hashed = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: local.to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}"),
            checksum: true,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_eq!(hashed.code, 1, "the content differs: {:?}", hashed.stdout);
    assert!(
        hashed.stdout.contains("the content differs"),
        "the difference is named: {:?}",
        hashed.stdout
    );

    // The text diff: the same file is **too large** to compare as text.
    let text = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: local.join("big.txt").to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}/big.txt"),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    assert_eq!(text.code, EXIT_USAGE, "the fault: {}", text.stderr);
    assert!(
        text.stderr.contains("too large to compare as text"),
        "the file is refused for its size: {:?}",
        text.stderr
    );
}

/// A file of **exactly** the bound is read whole.
///
/// The bound is the allowance and the read asks for the allowance **and one
/// probe byte**: the probe is what proves that the file is over the bound,
/// and for a file that is exactly the bound the probe finds **nothing** — so
/// the file is read and nothing is refused.
#[test]
fn a_remote_file_of_exactly_the_bound_is_read_whole() {
    let harness = harness();
    let ctx = ctx_with(&harness, "sftp.diff_text_max_kb = 1\n");
    let served = harness.root.join(SERVED);
    let bytes = vec![b'x'; 1024];
    write_file(&served.join("exact.txt"), &bytes);
    let left = harness.dir.join("exact.txt");
    write_file(&left, &bytes);

    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}/exact.txt"),
            checksum: false,
            text: true,
            stdin: false,
        },
        store(),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "a file of exactly the bound is not too large: {:?}",
        out.stderr
    );
    assert!(
        out.stdout.contains("the two files are the same"),
        "the two files were compared: {:?}",
        out.stdout
    );
}

/// The checksum of a file of the server is taken **in chunks**.
///
/// The whole file is never in memory: the reader asks for one buffer at a
/// time and the hasher is updated with every chunk. "The file is never in
/// memory" is not a thing a test can see from the outside, so the rule is
/// checked on the **source** of the module — the way the transfer crate
/// checks that no level runs a command on the server.
#[test]
fn the_checksum_of_a_remote_file_is_taken_in_chunks() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../emuterra-core/src/sync.rs"
    ))
    .expect("the core's source");
    let body = body_of(&source, "fn hash_remote(");
    assert!(
        !body.contains("read_remote("),
        "the hashing must not read the whole file into memory: {body}"
    );
    assert!(
        body.contains("hasher.update("),
        "the hasher is updated with every chunk: {body}"
    );
    assert!(
        body.contains("READ_BUFFER"),
        "the chunks are one buffer at a time: {body}"
    );
    assert!(
        !source.contains("read_remote(path, client, runtime, u64::MAX)"),
        "the whole-file reader is never asked for an unbounded read"
    );
}

/// The body of the function that starts at `marker`.
///
/// The body ends at the **closing brace of the function** — the one in the
/// first column — so the next function of the file is not part of it.
fn body_of(source: &str, marker: &str) -> String {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("{marker} is in the source"));
    let rest = &source[start..];
    let end = rest
        .find("\n}\n")
        .map(|index| index + 3)
        .unwrap_or(rest.len());
    rest[..end].to_string()
}

/// The time of a file — set, so the test can say what it means.
fn set_time(path: &Path, time: std::time::SystemTime) {
    let file = std::fs::File::options()
        .write(true)
        .open(path)
        .expect("the file of the time");
    file.set_modified(time).expect("the time of the file");
}

// ---------------------------------------------------------------------------
// The guards
// ---------------------------------------------------------------------------

/// A source that is **not there** is a fault, and nothing is changed.
///
/// One typo in the path would delete the folder.
///
/// The rule is the same on both sides, and the **names and the bytes** of
/// the destination are compared before and after.
#[test]
fn a_sync_with_a_missing_source_refuses_and_changes_nothing() {
    let harness = harness();
    let ctx = ctx(&harness);
    // The source is **not there**: the folder was never made.
    let source = harness.dir.join("no-such-source");
    let destination = folder(&harness, "missing-source-destination");
    write_file(&destination.join("keep.txt"), b"keep");
    write_file(&destination.join("sub").join("deep.txt"), b"deep");

    let before = names_of(&destination);
    let before_bytes = bytes_of(&destination.join("keep.txt"));

    let mut args = sync_args(&source, &destination);
    // The removals are the destructive half, and they are exactly what must
    // not happen here.
    args.delete = true;
    let out = emuterra_cli::cmd_sync::sync_output(&ctx, &args, store(), sink());
    assert_eq!(
        out.code,
        emuterra_cli::EXIT_NOT_FOUND,
        "a source that is not there is the code 5: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("not there"),
        "the message says the source is not there: {}",
        out.stderr
    );
    assert!(
        !out.stderr.trim_start().starts_with("✗ ✗"),
        "the fault carries **one** marker, not two: {}",
        out.stderr
    );

    assert_eq!(
        names_of(&destination),
        before,
        "a refused sync must not remove a thing"
    );
    assert_eq!(
        bytes_of(&destination.join("keep.txt")),
        before_bytes,
        "a refused sync must not change a byte"
    );
    assert!(
        destination.join("sub").join("deep.txt").exists(),
        "the folder of the destination is still there"
    );
}

/// A destination that **holds the source** is refused.
///
/// The destination's own listing then holds the source, and the removals of
/// the plan would take the source away again. The refusal comes **before**
/// any write, so the source is still there when the command says no.
#[test]
fn a_destination_that_holds_the_source_is_refused() {
    let harness = harness();
    let ctx = ctx(&harness);
    // The destination is the **parent** of the source: it holds it.
    let destination = folder(&harness, "holds-destination");
    let source = destination.join("child");
    std::fs::create_dir_all(&source).expect("the source");
    write_file(&source.join("file.txt"), b"the source");

    let before = names_of(&destination);
    let before_bytes = bytes_of(&source.join("file.txt"));

    let mut args = sync_args(&source, &destination);
    args.delete = true;
    let out = emuterra_cli::cmd_sync::sync_output(&ctx, &args, store(), sink());
    assert_eq!(
        out.code, EXIT_USAGE,
        "a destination that holds the source is a usage fault: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("holds the source"),
        "the message says what is wrong: {}",
        out.stderr
    );

    assert_eq!(
        names_of(&destination),
        before,
        "a refused sync must not remove a thing"
    );
    assert_eq!(
        bytes_of(&source.join("file.txt")),
        before_bytes,
        "the source is still there, byte for byte"
    );
}

/// A nested file is named with **one** slash, on a local and on a
/// remote walk.
#[test]
fn a_nested_path_is_printed_with_one_slash() {
    let harness = harness();
    let ctx = ctx(&harness);
    let left = folder(&harness, "slash-left");
    let right = folder(&harness, "slash-right");
    write_file(&left.join("dir one").join("file with space.txt"), b"left");
    write_file(&right.join("dir one").join("other.txt"), b"right");
    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            checksum: false,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("dir one/file with space.txt"),
        "{}",
        out.stdout
    );
    assert!(
        !out.stdout.contains("//"),
        "no double slash: {}",
        out.stdout
    );

    // And the remote side of the same tree.
    let served = harness.root.join(SERVED);
    write_file(&served.join("dir one").join("file with space.txt"), b"x");
    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}"),
            checksum: false,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert!(!out.stdout.contains("//"), "remote: {}", out.stdout);
}

/// A diff against a remote folder that is not there says
/// `✗ the server failed: …` with one marker and no blank line after it.
#[test]
fn a_diff_fault_has_one_marker_and_no_blank_line() {
    let harness = harness();
    let ctx = ctx(&harness);
    let left = folder(&harness, "fault-left");
    let out = emuterra_cli::cmd_sync::diff_output(
        &ctx,
        &DiffArgs {
            left: left.to_string_lossy().into_owned(),
            right: format!("{ALIAS}:/{SERVED}/nonexistent"),
            checksum: false,
            text: false,
            stdin: false,
        },
        store(),
    );
    assert_ne!(out.code, 0, "{}", out.stderr);
    assert!(!out.stderr.contains("✗ ✗"), "one marker: {:?}", out.stderr);
    assert!(out.stderr.starts_with("✗ "), "{:?}", out.stderr);
    assert!(
        !out.stderr.ends_with("\n\n"),
        "no blank line: {:?}",
        out.stderr
    );
}
