//! `emt put`, `emt get` and `emt transfer`.
//!
//! ## What is under test
//!
//! The **command's** side: the exit codes, the two streams, the JSON
//! contract, the journal the queue commands act on, and the verification that
//! decides whether a file may replace the destination. The runner's side is
//! `crates/emuterra-core/src/transfer.rs`.
//!
//! ## The fixture
//!
//! **No host**, no `~/.ssh` and no network beyond the loopback.
//!
//! ## The streams
//!
//! The progress goes to **stderr** as it happens and the result to
//! **stdout**, and writing the progress to
//! stdout — makes the stream test red.

#![cfg(feature = "trust")]

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_cli::cmd_transfer::{self, GetArgs, PutArgs, TransferProgress, EXIT_TRANSFER_FAILED};
use emuterra_cli::progress;
use emuterra_cli::{Ctx, TransferAction, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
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
        let mut faults = faults.clone();
        // The pretend sudo's channel (its name is the command line) runs as
        // root: the folder only root may change is writable there.
        if request.name != "sftp" {
            faults.root_only_prefix = None;
        }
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
    /// The configuration that authenticates with a **password**.
    password_config: PathBuf,
    /// The port the fixture's server listens on.
    port: u16,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Raises the fixture server and writes its files.
fn harness() -> Harness {
    harness_with_faults(Faults::default())
}

/// Raises the fixture server with **faults** the SFTP server injects.
///
/// The faults are the deterministic half of a test: what the server does to
/// the bytes is decided here and not by a write that races the runner.
fn harness_with_faults(faults: Faults) -> Harness {
    harness_full(faults, None)
}

/// [`harness_with_faults`], over a server with a pretend `sudo` too.
fn harness_full(faults: Faults, sudo: Option<emuterra_sshcore::test_support::SudoSim>) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-cli-transfer-{}-{:?}",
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
        password_config: files.password_config,
        port,
    }
}

/// The command's context: the fixture's config, the fixture's settings and a
/// journal inside the fixture's own directory.
fn ctx(harness: &Harness) -> Ctx {
    ctx_with_config(harness, harness.config.clone())
}

/// The command's context with **another** configuration.
///
/// The fixture writes two: one that authenticates with the **key** and one
/// that authenticates with a **password**. The second one is what makes the
/// refused credentials reachable.
fn ctx_with_config(harness: &Harness, config: PathBuf) -> Ctx {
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
        ssh_config: Some(config),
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

/// Runs one command of the **browser** — `emt sftp HOST <command>`.
///
/// The browser is the other door to the same engine, and its claims are the
/// same claims `emt put` and `emt get` make.
fn browser(ctx: &Ctx, words: &[&str]) -> emuterra_cli::Output {
    let args = emuterra_cli::cmd_sftp::SftpArgs {
        host: ALIAS.to_string(),
        command: words.iter().map(|word| word.to_string()).collect(),
        batch: None,
        stdin: false,
        scp: false,
        sudo: false,
    };
    let mut input = std::io::Cursor::new(Vec::new());
    emuterra_cli::cmd_sftp::output_with_store(ctx, &args, store(), &mut input)
}

/// The bytes of a file of the given size — a pattern, so the content of a
/// kilobyte costs the test nothing.
fn content(seed: u32, size: usize) -> Vec<u8> {
    (0..size)
        .map(|index| ((seed * 7 + index as u32) % 251) as u8)
        .collect()
}

/// A local file with known bytes.
fn local_file(harness: &Harness, name: &str, bytes: &[u8]) -> PathBuf {
    let path = harness.dir.join(name);
    std::fs::write(&path, bytes).expect("the local file");
    path
}

/// The path of a file on the server.
fn served_path(harness: &Harness, name: &str) -> PathBuf {
    harness.root.join(SERVED).join(name)
}

// ---------------------------------------------------------------------------
// The transfers
// ---------------------------------------------------------------------------

/// A **folder** goes up into a destination that already exists, and into one
/// that does not. OpenSSH answers a `mkdir` of an existing folder with the
/// bare `SSH_FX_FAILURE`, and the runner took it for a refusal: exit 6 and no
/// file.
///
/// The **merge** says where the tree lands, and the rule has three
/// answers:
///
/// * a destination that is a folder **of the same name** is **merged**: the
///   tree's root is the destination **itself**, the files that are only in
///   the source are added, and **nothing on the target is removed**;
/// * a destination that is a folder **of another name** takes the tree under
///   its own name (the way `cp -r` does);
/// * a destination that is **not there** becomes the tree's root.
#[test]
fn put_of_a_folder_uploads_the_tree_into_an_existing_or_a_new_destination() {
    let harness = harness();
    let ctx = ctx(&harness);
    let tree = harness.root.join("tree");
    std::fs::create_dir_all(tree.join("sub/deeper")).unwrap();
    std::fs::write(tree.join("a.txt"), content(1, 1000)).unwrap();
    std::fs::write(tree.join("sub/b.bin"), content(2, 5000)).unwrap();
    std::fs::write(tree.join("sub/deeper/c.bin"), content(3, 70)).unwrap();
    let served = harness.root.join(SERVED);
    std::fs::create_dir_all(served.join("existing/tree")).unwrap();
    std::fs::create_dir_all(served.join("existing/other")).unwrap();
    // A file that is **only on the target**: the merge adds what is in the
    // source and **removes nothing**.
    std::fs::write(served.join("existing/tree/keep.txt"), content(9, 11)).unwrap();

    // The destination, and the root the tree lands in under it.
    let cases = [
        // The folder of the **same name**: the merge — the destination is
        // the root itself.
        ("existing/tree", served.join("existing/tree")),
        // A folder of **another name**: the tree lands under its own name.
        ("existing/other", served.join("existing/other/tree")),
        // A name that is **not there**: the tree becomes that name.
        ("fresh/one/tree", served.join("fresh/one/tree")),
    ];
    for (destination, root) in cases {
        let out = cmd_transfer::put_with(
            &ctx,
            &PutArgs {
                paths: &[
                    tree.to_string_lossy().into_owned(),
                    format!("{ALIAS}:/{SERVED}/{destination}"),
                ],
                verify: None,
                parallel: None,
                stdin: false,
                sudo: false,
            },
            store(),
            Arc::new(Mutex::new(|_: TransferProgress| {})),
        );
        assert_eq!(
            out.code, EXIT_OK,
            "{destination}: {} {}",
            out.stdout, out.stderr
        );
        for file in ["a.txt", "sub/b.bin", "sub/deeper/c.bin"] {
            let up = std::fs::read(root.join(file))
                .unwrap_or_else(|e| panic!("{destination}/{file} is not there: {e}"));
            assert_eq!(
                up,
                std::fs::read(tree.join(file)).unwrap(),
                "{destination}/{file}"
            );
        }
    }

    // The merge removed nothing: the file that was only on the target is
    // still there.
    assert!(
        served.join("existing/tree/keep.txt").exists(),
        "the merge left the file that was only on the target"
    );
}

/// A file goes up and comes back, byte for byte.
#[test]
fn put_uploads_and_get_downloads_byte_identical() {
    let harness = harness();
    let ctx = ctx(&harness);
    let bytes = content(3, 4096);
    let local = local_file(&harness, "up.bin", &bytes);

    // Up.
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);
    assert_eq!(
        harness.server.authentications(),
        1,
        "the transfer rides **one** authentication — the connection and the SFTP \
        channel are the same one"
    );
    let on_server = served_path(&harness, "up.bin");
    assert!(
        on_server.exists(),
        "the file is on the server: {}",
        on_server.display()
    );
    assert_eq!(
        std::fs::read(&on_server).expect("the file on the server"),
        bytes,
        "the file that arrived is the file that went"
    );

    // And back down again.
    let back = harness.dir.join("back");
    std::fs::create_dir_all(&back).expect("the directory");
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/up.bin"),
                back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download: {} / {}",
        out.stdout, out.stderr
    );
    let downloaded = back.join("up.bin");
    assert_eq!(
        std::fs::read(&downloaded).expect("the downloaded file"),
        bytes,
        "the file that came back is the file that went up"
    );
}

/// `put` and `get` accept SFTP paths relative to the server's home, including
/// the OpenSSH `~/path` form.
#[test]
fn put_and_get_resolve_home_and_relative_remote_paths() {
    let harness = harness();
    let ctx = ctx(&harness);
    let tilde_bytes = content(7, 4096);
    let relative_bytes = content(11, 2048);
    let tilde_local = local_file(&harness, "home-path.bin", &tilde_bytes);
    let relative_local = local_file(&harness, "relative-path.bin", &relative_bytes);

    let tilde_upload = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                tilde_local.to_string_lossy().into_owned(),
                format!("{ALIAS}:~/srv/home-path.bin"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        tilde_upload.code, EXIT_OK,
        "the home-relative upload: {}",
        tilde_upload.stderr
    );

    let relative_upload = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                relative_local.to_string_lossy().into_owned(),
                format!("{ALIAS}:srv/relative-path.bin"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        relative_upload.code, EXIT_OK,
        "the relative upload: {}",
        relative_upload.stderr
    );
    assert_eq!(
        fs::read(served_path(&harness, "home-path.bin")).unwrap(),
        tilde_bytes
    );
    assert_eq!(
        fs::read(served_path(&harness, "relative-path.bin")).unwrap(),
        relative_bytes
    );

    let back = harness.dir.join("back-relative");
    fs::create_dir_all(&back).unwrap();
    let download = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:~/srv/home-path.bin"),
                format!("{ALIAS}:srv/relative-path.bin"),
                back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(download.code, EXIT_OK, "the download: {}", download.stderr);
    assert_eq!(fs::read(back.join("home-path.bin")).unwrap(), tilde_bytes);
    assert_eq!(
        fs::read(back.join("relative-path.bin")).unwrap(),
        relative_bytes
    );
}

/// The progress is on **stderr** and the result is on **stdout**.
///
/// "Stdout = data, stderr = messages/progress". Writing the progress to stdout — makes this red.
#[test]
fn progress_is_on_stderr_and_the_result_on_stdout() {
    let harness = harness();
    let ctx = ctx(&harness);
    let bytes = content(5, 2048);
    let local = local_file(&harness, "streams.new", &bytes);

    let out = cmd_transfer::put_output(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/streams.new"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);
    assert!(
        out.stdout.contains("put"),
        "the result is on stdout: {:?}",
        out.stdout
    );
    assert!(
        out.stderr.contains("bytes"),
        "the progress is on stderr: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("done in") && out.stderr.contains("/s"),
        "the final line has duration and average speed: {:?}",
        out.stderr
    );
    assert!(
        !out.stdout.contains("bytes"),
        "the progress must not be on stdout: {:?}",
        out.stdout
    );
}

/// A mebibyte.
const MIB: u64 = 1024 * 1024;

/// The line says **no rate** while the sample is too young — and it says it
/// by saying nothing at all.
///
/// The rule: the time that is left is **blank** while the
/// rate is not there — not a `0`, not a `-`, not an `∞`. A placeholder is a
/// claim, and the claim is not true yet. The line without a rate is the line
/// the command line always printed.
#[test]
fn the_progress_line_falls_back_to_its_short_average_before_250ms() {
    let base = Instant::now();
    let mut tracker = progress::RateTracker::new();

    // The first sample: the bytes that are there, and no moment to measure.
    let first = tracker.line("big.bin", 4096, 64 * 1024, base);
    assert_eq!(
        first, "big.bin — 4096/65536 bytes",
        "a line with no rate is the line the command line always printed"
    );

    // A second sample a tenth of a second later: the window is still shorter
    // than the span a rate needs, so the rate is still not there.
    let second = tracker.line(
        "big.bin",
        8192,
        64 * 1024,
        base + Duration::from_millis(100),
    );
    assert!(
        second.contains("40.0 KiB/s"),
        "the short average appears before the measured window: {second}"
    );
    assert!(
        second.contains("left"),
        "the short average also gives the remaining-time estimate: {second}"
    );
    assert!(
        !second.contains('∞'),
        "the line does not promise an infinity it cannot know: {second}"
    );
}

#[test]
fn a_300ms_transfer_reports_live_and_finished_average_speed() {
    let start = Instant::now();
    let mut tracker = progress::RateTracker::new();
    tracker.line("small.bin", 0, 3 * MIB, start);
    let live = tracker.line(
        "small.bin",
        2 * MIB,
        3 * MIB,
        start + Duration::from_millis(250),
    );
    assert!(
        live.contains("8.0 MiB/s"),
        "short live transfer has its rate: {live}"
    );
    tracker.line(
        "small.bin",
        3 * MIB,
        3 * MIB,
        start + Duration::from_millis(300),
    );
    let finished = tracker.finished_line("small.bin", start + Duration::from_millis(300));
    assert!(
        finished.contains("done in 0.3s"),
        "short transfer has its duration: {finished}"
    );
    assert!(
        finished.contains("10.0 MiB/s"),
        "finished transfer keeps its average: {finished}"
    );
}

#[test]
fn a_zero_duration_transfer_is_reported_as_instant_without_infinity() {
    let now = Instant::now();
    let mut tracker = progress::RateTracker::new();
    tracker.line("instant.bin", 0, 3 * MIB, now);
    tracker.line("instant.bin", 3 * MIB, 3 * MIB, now);
    let finished = tracker.finished_line("instant.bin", now);
    assert!(
        finished.contains("instant"),
        "zero duration is instant: {finished}"
    );
    assert!(
        !finished.contains("inf"),
        "zero duration never divides by zero: {finished}"
    );
}

/// The line carries the rate and the time that is left once the samples are
/// old enough to measure them.
#[test]
fn the_progress_line_carries_the_rate_and_the_time_left() {
    let base = Instant::now();
    let mut tracker = progress::RateTracker::new();

    // A mebibyte a second, measured over the last second.
    tracker.line("big.bin", 0, 4 * MIB, base);
    let line = tracker.line("big.bin", MIB, 4 * MIB, base + Duration::from_secs(1));

    assert_eq!(
        line, "big.bin — 1048576/4194304 bytes (1.0 MiB/s, 3s left)",
        "the line names the rate and the time that is left"
    );
    assert!(
        !line.contains('∞'),
        "the time that is left is a number, not an infinity: {line}"
    );
}

/// The rate is the speed of the **last** seconds and not the average since
/// the transfer began.
///
/// The average since the beginning is the number that lies at the start of a
/// transfer: a hundred mebibytes in the first nine seconds and one more in
/// the tenth say nothing about how fast the file is moving **now**.
#[test]
fn the_rate_is_the_speed_of_the_last_seconds_and_not_the_average() {
    let base = Instant::now();
    let mut tracker = progress::RateTracker::new();

    tracker.line("big.bin", 0, 200 * MIB, base);
    tracker.line(
        "big.bin",
        100 * MIB,
        200 * MIB,
        base + Duration::from_secs(9),
    );
    let line = tracker.line(
        "big.bin",
        101 * MIB,
        200 * MIB,
        base + Duration::from_secs(10),
    );

    assert!(
        line.contains("(1.0 MiB/s"),
        "the rate is the last second's speed: {line}"
    );
    assert!(
        !line.contains("10.1 MiB/s"),
        "the rate is not the average since the transfer began: {line}"
    );
}

/// A file that is there has no time left — and the line says so by not
/// saying it.
#[test]
fn the_progress_line_of_a_finished_file_carries_the_total_and_no_eta() {
    let base = Instant::now();
    let mut tracker = progress::RateTracker::new();

    tracker.line("big.bin", 0, 4 * MIB, base);
    let line = tracker.line("big.bin", 4 * MIB, 4 * MIB, base + Duration::from_secs(2));

    assert_eq!(
        line, "big.bin — 4194304/4194304 bytes",
        "the line names the bytes that are there and nothing else"
    );
    assert!(
        !line.contains("left"),
        "a file that is there has no time left: {line}"
    );
}

/// The JSON names every file.
///
/// "`--json` is a contract, not output" — a stable schema a script can read.
#[test]
fn json_names_every_file() {
    let harness = harness();
    let mut ctx = ctx(&harness);
    ctx.json = true;
    let first = local_file(&harness, "one.bin", &content(1, 512));
    let second = local_file(&harness, "two.bin", &content(2, 512));

    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                first.to_string_lossy().into_owned(),
                second.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);
    let document: serde_json::Value =
        serde_json::from_str(&out.stdout).expect("the output is JSON");
    assert_eq!(document["command"], "put");
    let files = document["files"].as_array().expect("the files");
    assert_eq!(files.len(), 2, "both files are named: {files:?}");
    let names: Vec<String> = files
        .iter()
        .map(|file| file["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        names.iter().any(|name| name.ends_with("one.bin")),
        "the first file is named: {names:?}"
    );
    assert!(
        names.iter().any(|name| name.ends_with("two.bin")),
        "the second file is named: {names:?}"
    );
    for file in files {
        assert_eq!(file["state"], "done", "the file made it: {file}");
        assert_eq!(file["done"], file["total"], "every byte moved: {file}");
    }
}

// ---------------------------------------------------------------------------
// The queue
// ---------------------------------------------------------------------------

/// `transfer ls` reads the journal.
///
/// The journal is what the queue commands act on, and it is what the runner
/// leaves behind.
#[test]
fn transfer_ls_reads_the_journal() {
    let harness = harness();
    let ctx = ctx(&harness);
    let bytes = content(7, 1024);
    let local = local_file(&harness, "queued.bin", &bytes);

    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/queued.bin"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);

    let listing = cmd_transfer::output(&ctx, TransferAction::Ls);
    assert_eq!(listing.code, EXIT_OK, "the listing: {}", listing.stderr);
    assert!(
        listing.stdout.contains("queued.bin"),
        "the journal holds the transfer: {:?}",
        listing.stdout
    );
    assert!(
        listing.stdout.contains("done"),
        "the task is done: {:?}",
        listing.stdout
    );
    let mut json_ctx = ctx;
    json_ctx.json = true;
    let listing = cmd_transfer::output(&json_ctx, TransferAction::Ls);
    let document: serde_json::Value =
        serde_json::from_str(&listing.stdout).expect("the listing is JSON");
    let task = &document["tasks"][0];
    assert_eq!(task["phase"], "transferring");
    assert_eq!(task["phase_done"], 1024);
    assert_eq!(task["phase_total"], 1024);
    assert!(task["speed_bps"].is_number());
}

/// `transfer sweep` removes the part files the journal names.
///
/// A transfer killed between the write and the rename leaves its part file
/// next to the destination. The sweep removes the ones the **journal** names
/// — the tasks that will not be resumed — and leaves the part file of a task
/// that may be resumed alone.
#[test]
fn transfer_sweep_removes_the_part_files_the_journal_names() {
    let harness = harness();
    let ctx = ctx(&harness);
    let local = harness.dir.join("abandoned.bin");
    let remote = format!("/{SERVED}/abandoned.bin");
    let running_local = harness.dir.join("running.bin");
    let running_remote = format!("/{SERVED}/running.bin");

    // The two part files, as a killed run would leave them.
    let abandoned = PathBuf::from(emuterra_transfer::part_file_name(
        &local.to_string_lossy(),
        &emuterra_transfer::transfer_id(&local.to_string_lossy(), &remote),
    ));
    let running = PathBuf::from(emuterra_transfer::part_file_name(
        &running_local.to_string_lossy(),
        &emuterra_transfer::transfer_id(&running_local.to_string_lossy(), &running_remote),
    ));
    std::fs::write(&abandoned, b"half a transfer").expect("the part file");
    std::fs::write(&running, b"half a transfer").expect("the part file");

    // The journal: one task that failed and one that is still running.
    let mut journal = emuterra_transfer::journal::Journal::new();
    journal.push(
        emuterra_transfer::journal::JournalTask::new(
            emuterra_transfer::transfer_id(&local.to_string_lossy(), &remote),
            ALIAS,
            "tester@127.0.0.1:22",
        )
        .with_paths(local.to_string_lossy().into_owned(), remote.clone())
        .with_state(emuterra_transfer::journal::JournalState::Failed)
        .with_direction(emuterra_transfer::journal::TransferDirection::ToLocal),
    );
    journal.push(
        emuterra_transfer::journal::JournalTask::new(
            emuterra_transfer::transfer_id(&running_local.to_string_lossy(), &running_remote),
            ALIAS,
            "tester@127.0.0.1:22",
        )
        .with_paths(
            running_local.to_string_lossy().into_owned(),
            running_remote.clone(),
        )
        .with_state(emuterra_transfer::journal::JournalState::Running)
        .with_direction(emuterra_transfer::journal::TransferDirection::ToLocal),
    );
    std::fs::write(
        harness.dir.join("transfers.json"),
        journal.to_bytes().expect("the journal's bytes"),
    )
    .expect("the journal");

    let out = cmd_transfer::output(&ctx, TransferAction::Sweep);
    assert_eq!(out.code, EXIT_OK, "the sweep: {}", out.stderr);
    assert!(
        !abandoned.exists(),
        "the part file of the transfer that will not be resumed is gone: {}",
        abandoned.display()
    );
    assert!(
        running.exists(),
        "the part file of the transfer that may be resumed is still there: {}",
        running.display()
    );
    assert!(
        out.stdout.contains("abandoned.bin"),
        "the sweep says what it removed: {:?}",
        out.stdout
    );
}

/// A journal of fictional tasks in the given states, written for the tests of
/// `transfer rm` and `transfer clear`.
fn journal_of_states(
    harness: &Harness,
    states: &[(&str, emuterra_transfer::journal::JournalState)],
) {
    let mut journal = emuterra_transfer::journal::Journal::new();
    for (name, state) in states {
        let local = harness.dir.join(name).to_string_lossy().into_owned();
        let remote = format!("/{SERVED}/{name}");
        journal.push(
            emuterra_transfer::journal::JournalTask::new(
                (*name).to_string(),
                ALIAS,
                "tester@127.0.0.1:22",
            )
            .with_paths(local, remote)
            .with_state(*state)
            .with_direction(emuterra_transfer::journal::TransferDirection::ToServer),
        );
    }
    std::fs::write(
        harness.dir.join("transfers.json"),
        journal.to_bytes().expect("the journal's bytes"),
    )
    .expect("the journal");
}

/// `transfer rm ID` is the dock's *Remove*: the finished task leaves the
/// journal, `ls` no longer names it, and a task that can still move is
/// refused.
#[test]
fn transfer_rm_removes_a_finished_task_and_refuses_a_live_one() {
    use emuterra_transfer::journal::JournalState;
    let harness = harness();
    let ctx = ctx(&harness);
    journal_of_states(
        &harness,
        &[
            ("cancelled.bin", JournalState::Cancelled),
            ("paused.bin", JournalState::Paused),
        ],
    );
    let out = cmd_transfer::output(
        &ctx,
        TransferAction::Rm {
            id: "cancelled.bin".to_string(),
        },
    );
    assert_eq!(out.code, EXIT_OK, "the removal: {}", out.stderr);
    let listing = cmd_transfer::output(&ctx, TransferAction::Ls);
    assert!(
        !listing.stdout.contains("cancelled.bin"),
        "{}",
        listing.stdout
    );
    assert!(listing.stdout.contains("paused.bin"), "{}", listing.stdout);

    let live = cmd_transfer::output(
        &ctx,
        TransferAction::Rm {
            id: "paused.bin".to_string(),
        },
    );
    assert_eq!(live.code, emuterra_cli::EXIT_USAGE, "{}", live.stderr);
    let missing = cmd_transfer::output(
        &ctx,
        TransferAction::Rm {
            id: "nothing.bin".to_string(),
        },
    );
    assert_eq!(
        missing.code,
        emuterra_cli::EXIT_NOT_FOUND,
        "{}",
        missing.stderr
    );
}

/// `transfer clear` is the dock's *Clear finished*: done and cancelled tasks
/// go, a failed one and a paused one stay.
#[test]
fn transfer_clear_removes_done_and_cancelled_tasks_only() {
    use emuterra_transfer::journal::JournalState;
    let harness = harness();
    let ctx = ctx(&harness);
    journal_of_states(
        &harness,
        &[
            ("done.bin", JournalState::Done),
            ("cancelled.bin", JournalState::Cancelled),
            ("failed.bin", JournalState::Failed),
            ("paused.bin", JournalState::Paused),
        ],
    );
    let out = cmd_transfer::output(&ctx, TransferAction::Clear);
    assert_eq!(out.code, EXIT_OK, "the clear: {}", out.stderr);
    let listing = cmd_transfer::output(&ctx, TransferAction::Ls);
    assert!(!listing.stdout.contains("done.bin"), "{}", listing.stdout);
    assert!(
        !listing.stdout.contains("cancelled.bin"),
        "{}",
        listing.stdout
    );
    assert!(listing.stdout.contains("failed.bin"), "{}", listing.stdout);
    assert!(listing.stdout.contains("paused.bin"), "{}", listing.stdout);
}

/// A paused task is marked, and the resume finishes it.
///
/// The pause marks the **journal**, and the resume runs the marked task
/// **here**.
#[test]
fn pause_marks_and_resume_finishes() {
    let harness = harness();
    let ctx = ctx(&harness);

    // A file on the server, and the local copy that is **not** there yet.
    let bytes = content(11, 900);
    std::fs::write(served_path(&harness, "resume.bin"), &bytes).expect("the file on the server");
    let mtime = std::fs::metadata(served_path(&harness, "resume.bin"))
        .expect("the metadata")
        .modified()
        .expect("the modification time")
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the epoch")
        .as_secs() as i64;
    let local = harness.dir.join("resume.bin");

    // A journal with the task in it, **queued**.
    let journal = harness.dir.join("transfers.json");
    let task = emuterra_transfer::journal::JournalTask::new(
        format!("/{SERVED}/resume.bin"),
        ALIAS,
        "tester@127.0.0.1:22",
    )
    .with_paths(
        local.to_string_lossy().into_owned(),
        format!("/{SERVED}/resume.bin"),
    )
    .with_source(bytes.len() as u64, mtime, 4096 * 1024)
    // The journal's names are crossed (the core's module says so): a
    // **download** — the server to this machine — is the journal's `upload`.
    .with_direction(emuterra_transfer::journal::TransferDirection::ToLocal);
    let mut journal_document = emuterra_transfer::journal::Journal::new();
    journal_document.push(task);
    std::fs::write(
        &journal,
        journal_document.to_bytes().expect("the journal's bytes"),
    )
    .expect("the journal");

    // The pause marks it.
    let paused = cmd_transfer::output(
        &ctx,
        TransferAction::Pause {
            id: Some(format!("/{SERVED}/resume.bin")),
            all: false,
        },
    );
    assert_eq!(paused.code, EXIT_OK, "the pause: {}", paused.stderr);
    let written = emuterra_transfer::journal::load(&journal, std::time::SystemTime::now())
        .expect("the journal is read");
    assert_eq!(
        written.tasks()[0].state,
        emuterra_transfer::journal::JournalState::Paused,
        "the task is marked in the journal"
    );

    // And the resume runs it.
    let resumed = cmd_transfer::output_with_store_and_sink(
        &ctx,
        TransferAction::Resume {
            id: Some(format!("/{SERVED}/resume.bin")),
            all: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(resumed.code, EXIT_OK, "the resume: {}", resumed.stderr);
    // The resume counts the files it moved. The sentence is a
    // row of the catalogue and its **plural rule** names the word, so the
    // English reads `1 file moved` and not `1 file(s) moved`.
    assert!(
        resumed.stdout.contains("1 file moved"),
        "the resume counts what it moved: {}",
        resumed.stdout
    );
    assert!(local.exists(), "the file came down: {}", local.display());
    assert_eq!(
        std::fs::read(&local).expect("the downloaded file"),
        bytes,
        "the file that came down is the file on the server"
    );
}

/// A verification that does not pass ends with the **transfer** code.
///
/// The bytes that arrived are not the bytes that were sent: the **server**
/// appends junk to every write, so the file that lands is longer than the
/// file that was sent.
///
/// ## Why the corruption is a **fault of the server**
///
/// An earlier version of this test corrupted the **part file** from the
/// progress sink, on the last chunk — and the runner's verify-and-rename
/// could win that race: the transfer then succeeded and the test failed
/// (`left: 0, right: 6`). It was reproduced **1 of 10** runs with no load.
///
/// The corruption is therefore made by the **in-process server**
/// (`Faults::pad_written_bytes`): the file on the server is already longer
/// than the source **before** the verification reads it, and nothing races
/// the runner. The level is the `length` one — the two sizes are compared —
/// and the sizes differ by exactly the padding.
///
/// The mutation the task names — the fault switched off — makes this test
/// red: without the corruption the sizes match and the transfer succeeds.
#[test]
fn a_failed_verification_exits_with_the_transfer_code() {
    let harness = harness_with_faults(Faults {
        pad_written_bytes: Some(4),
        ..Default::default()
    });
    let ctx = ctx(&harness);
    let bytes = content(13, 2048);
    let local = local_file(&harness, "verified.bin", &bytes);

    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/verified.bin"),
            ],
            // The `length` level: the two sizes are compared.
            verify: Some("length"),
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_TRANSFER_FAILED,
        "the transfer failed: {:?} / {:?}",
        out.stdout, out.stderr
    );
    assert!(
        !served_path(&harness, "verified.bin").exists(),
        "the destination was not replaced — the bytes that did not match are \
         never put there"
    );
}

// ---------------------------------------------------------------------------
// The verification level
// ---------------------------------------------------------------------------

/// The `--verify` flag reaches the verifier — and it **changes the outcome**.
///
/// The server writes **other bytes** of the **same length**
/// (`Faults::corrupt_written_bytes`): the file that lands is the size the
/// file that was sent was, and it holds **different bytes**. So:
///
/// * at the settings' own level (the schema's default is `length`) the two
///   sizes are the same, the transfer **passes**, and the corrupted file is
///   put in place;
///
/// The flag is a no-op if the runner takes the level from the settings only,
/// ignoring `TransferRequest::verify`, which the CLI writes.

#[test]
fn the_verify_flag_reaches_the_verifier() {
    let harness = harness_with_faults(Faults {
        corrupt_written_bytes: Some(16),
        ..Default::default()
    });
    let ctx = ctx(&harness);
    let bytes = content(17, 4096);

    // The settings' own level: `transfer.verify` is not in the settings file
    // the fixture writes, so the schema's default (`length`) is in force.
    let local = local_file(&harness, "by-settings.bin", &bytes);
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/by-settings.bin"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the transfer at the settings' level passes: {:?} / {:?}",
        out.stdout, out.stderr
    );
    let landed = served_path(&harness, "by-settings.bin");
    let landed_bytes = std::fs::read(&landed).expect("the file that landed");
    assert_eq!(
        landed_bytes.len(),
        bytes.len(),
        "the corruption did **not** change the length — that is the point of it"
    );
    assert_ne!(
        landed_bytes, bytes,
        "the bytes that landed are **other** bytes than the ones that were sent"
    );

    // The same transfer at `full`: the hash of the destination is read back
    // and it does not match.
    let local = local_file(&harness, "by-flag.bin", &bytes);
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/by-flag.bin"),
            ],
            verify: Some("full"),
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_TRANSFER_FAILED,
        "the transfer at `full` fails: {:?} / {:?}",
        out.stdout, out.stderr
    );
    assert!(
        !served_path(&harness, "by-flag.bin").exists(),
        "the destination was not replaced — the bytes that did not match are \
         never put there"
    );
}

// ---------------------------------------------------------------------------
// The build
// ---------------------------------------------------------------------------

/// The **default** build has no `put`.
///
/// The command needs the `trust` feature, and a build without it does not
/// have the command **at all**: its help does not advertise it, and
/// `emt put` is an unknown subcommand.
///
/// The check is made on the **source** of the command line, because the
/// default build is not the one this test is compiled in — the suite builds
/// the workspace with `--features emuterra-cli/trust`. The unit test in
/// `main.rs` is the other half: it runs in the default build and asserts the
/// same thing there.
#[test]
fn the_default_cli_build_has_no_transfer_command() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"))
        .expect("the command line's source");
    for command in ["    Put {", "    Get {", "    Transfer(TransferAction)"] {
        let index = source
            .find(command)
            .unwrap_or_else(|| panic!("the command {command} is in the source"));
        // The attribute is on the line above the command (or two lines above,
        // when a doc comment stands between them).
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

/// A destination that is not `HOST:REMOTE` is a usage fault.
#[test]
fn a_destination_without_a_host_is_a_usage_fault() {
    let harness = harness();
    let ctx = ctx(&harness);
    let local = local_file(&harness, "usage.bin", b"x");
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[local.to_string_lossy().into_owned(), "/srv/".to_string()],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_USAGE, "the fault: {}", out.stderr);
}

/// The journal of the queue lives where the settings say.
#[test]
fn the_journal_is_where_the_settings_say() {
    let harness = harness();
    let ctx = ctx(&harness);
    let listing = cmd_transfer::output(&ctx, TransferAction::Ls);
    assert_eq!(listing.code, EXIT_OK, "the listing: {}", listing.stderr);
    assert!(
        listing.stdout.contains("no transfers"),
        "an empty journal says so: {:?}",
        listing.stdout
    );
    assert!(
        !harness.dir.join("transfers.json").exists(),
        "a listing must not write the journal — it only reads it"
    );
}

// ---------------------------------------------------------------------------
// The argument's spelling and the exit codes
// ---------------------------------------------------------------------------

/// A `HOST:PATH` argument is read in the form it is written.
///
/// The forms that are **not** a `HOST:PATH` are refused, and each of them is
/// refused for a reason:
///
/// * a **Windows drive letter** (`C:\srv`, `C:/srv`) is a path of this
///   machine — the drive's letter is not a host's name;
/// * an **IPv6 literal** (`fe80::1:/srv`, `[::1]:/srv`) has more than one
///   colon, so "the part before the first colon" is not the host;
/// * the **port** is read in the `host:port:path` form, and a middle part
///   that is not a number is refused rather than read as a path with a colon
///   in it.
#[test]
fn a_host_path_argument_is_read_in_the_form_it_is_written() {
    // The ordinary form.
    let plain = cmd_transfer::split_host_path("web-1:/srv/logs").expect("the form");
    assert_eq!(plain.host, "web-1", "the alias is the host");
    assert_eq!(plain.port, None, "no port was written");
    assert_eq!(plain.path, "/srv/logs", "the path is the rest");

    // The **port** form.
    let with_port = cmd_transfer::split_host_path("web-1:2222:/srv/logs").expect("the form");
    assert_eq!(with_port.host, "web-1", "the alias is the host");
    assert_eq!(with_port.port, Some(2222), "the port is the middle part");
    assert_eq!(with_port.path, "/srv/logs", "the path is the last part");

    // A **Windows drive letter** is a path of this machine.
    assert!(
        cmd_transfer::split_host_path(r"C:\srv\logs").is_none(),
        "a drive letter is not a host"
    );
    assert!(
        cmd_transfer::split_host_path("C:/srv/logs").is_none(),
        "a drive letter is not a host"
    );

    // An **IPv6 literal** is not a host either.
    assert!(
        cmd_transfer::split_host_path("fe80::1:/srv/logs").is_none(),
        "an IPv6 literal is not a host"
    );
    assert!(
        cmd_transfer::split_host_path("[::1]:/srv/logs").is_none(),
        "an IPv6 literal is not a host"
    );

    // A path of this machine is not a `HOST:PATH` at all.
    assert!(
        cmd_transfer::split_host_path("/srv/logs").is_none(),
        "a path is not a HOST:PATH"
    );
    // A host without a path is not a form either.
    assert!(
        cmd_transfer::split_host_path("web-1:").is_none(),
        "a host without a path is not a form"
    );
    // A middle part that is not a number is not a port.
    assert!(
        cmd_transfer::split_host_path("web-1:port:/srv").is_none(),
        "the port is a number"
    );
}

/// A **Windows server's** path carries a drive letter, and the drive's letter
/// is a colon of its own.
///
/// The Windows OpenSSH server names its paths `/C:/srv/logs` (the SFTP
/// subsystem's own form) and a person writes `C:/srv/logs` — both are a
/// `HOST:PATH` whose **path** holds a colon, and a form that is refused is a
/// file that cannot be sent to a Windows server at all.
#[test]
fn a_windows_servers_drive_letter_is_read_as_a_path_and_not_as_a_port() {
    // The SFTP subsystem's own form: the path is absolute and starts with a slash.
    let absolute = cmd_transfer::split_host_path("win-1:/C:/srv/logs").expect("the form");
    assert_eq!(absolute.host, "win-1", "the alias is the host");
    assert_eq!(absolute.port, None, "no port was written");
    assert_eq!(
        absolute.path, "/C:/srv/logs",
        "the drive's letter is part of the path"
    );

    // The form a person types.
    let typed = cmd_transfer::split_host_path("win-1:C:/srv/logs").expect("the form");
    assert_eq!(typed.host, "win-1", "the alias is the host");
    assert_eq!(typed.port, None, "no port was written");
    assert_eq!(
        typed.path, "C:/srv/logs",
        "the drive's letter is part of the path"
    );

    // The **port** form is still the port form.
    let with_port = cmd_transfer::split_host_path("win-1:2222:/C:/srv/logs").expect("the form");
    assert_eq!(with_port.port, Some(2222), "the port is the middle part");
    assert_eq!(with_port.path, "/C:/srv/logs", "the path is the last part");

    // A middle part that is not a number and not a drive's letter is still refused.
    assert!(
        cmd_transfer::split_host_path("win-1:port:/srv").is_none(),
        "the port is a number"
    );
}

/// The exit codes are the design's: the refused credentials are **3** and a
/// host that is not there is **5**.
///
/// The two are different facts and a script has to be able to tell them
/// apart: "the password was wrong" is worth another try and "there is no
/// such host" is not.
///
/// ## Why the refused password runs in a child
///
/// Because a refused password is a **question**: the program asks the person
/// for another one, and a person is a **terminal**. A test that runs with the
/// developer's own console on its standard input asks *that* person — and the
/// test waits for ever.
///
/// The child runs the same claim with a **pipe** on its standard input: the
/// question has nobody to answer it, the program refuses it at once, and the
/// exit code is the same on every machine.
#[test]
fn a_refused_password_exits_three_and_an_unknown_alias_exits_five() {
    let harness = harness();
    // The configuration that authenticates with a **password**: the fixture's
    // server knows the key and not the password, so the password is refused.
    let ctx = ctx_with_config(&harness, harness.password_config.clone());
    let local = local_file(&harness, "auth.bin", b"x");

    // The store holds a password the server does not accept.
    let memory = MemoryStore::new();
    let key = emuterra_secrets::SecretKey::ssh("127.0.0.1", harness.port, "tester");
    memory
        .set(&key, &emuterra_secrets::Secret::new("not-the-password"))
        .expect("the store");
    let store: Arc<dyn SecretStore> = Arc::new(memory);

    // The **refused password** — in the child, whose standard input is a pipe.
    let settings_path = ctx.settings_path.clone().expect("the settings");
    let port = harness.port.to_string();
    let child = crate::drive::child_with_a_pipe(
        "transfer::the_refused_password_helper",
        "EMUTERRA_TRANSFER_HELPER",
        &[
            (
                "EMUTERRA_TRANSFER_CONFIG",
                harness.password_config.to_string_lossy().as_ref(),
            ),
            (
                "EMUTERRA_TRANSFER_SETTINGS",
                settings_path.to_string_lossy().as_ref(),
            ),
            ("EMUTERRA_TRANSFER_FILE", local.to_string_lossy().as_ref()),
            ("EMUTERRA_TRANSFER_PORT", port.as_str()),
        ],
    );
    let output = child.wait_with_output().expect("the child ends");
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains(&format!("CODE-{}", cmd_transfer::EXIT_AUTH)),
        "the refused password is the code 3: {text}{errors}"
    );

    // A host the **config does not know** is the code 5 — and nothing is
    // dialled for it.
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                "no-such-host:/srv/".to_string(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store,
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_NOT_FOUND,
        "there is no such host: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("no-such-host"),
        "the message names the host: {}",
        out.stderr
    );
}

// ---------------------------------------------------------------------------
// The tree
// ---------------------------------------------------------------------------

/// A folder goes up as a **tree** and comes back byte for byte.
///
/// `emt put` takes paths, and a folder is a path.
#[test]
fn a_folder_is_copied_as_a_tree_byte_for_byte() {
    let harness = harness();
    let ctx = ctx(&harness);
    let project = harness.dir.join("project");
    fs::create_dir_all(project.join("inner/deeper")).expect("the folders");
    let one = b"the first file".to_vec();
    let two = content(2, 3000);
    let three = b"the third file".to_vec();
    fs::write(project.join("one.txt"), &one).expect("the file");
    fs::write(project.join("inner/two.bin"), &two).expect("the file");
    fs::write(project.join("inner/deeper/three.txt"), &three).expect("the file");

    // Up: the folder is copied into the folder on the server.
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                project.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);
    let on_server = served_path(&harness, "project");
    assert!(
        on_server.join("one.txt").exists(),
        "the file is on the server: {}",
        on_server.display()
    );
    assert!(
        on_server.join("inner/deeper/three.txt").exists(),
        "the folders are on the server too: {}",
        on_server.display()
    );
    assert_eq!(
        fs::read(on_server.join("inner/two.bin")).expect("the file on the server"),
        two,
        "the bytes that went up are the bytes that were there"
    );

    // And back down again: the tree is copied as a tree.
    let back = harness.dir.join("back");
    fs::create_dir_all(&back).expect("the directory");
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/project"),
                back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download: {} / {}",
        out.stdout, out.stderr
    );
    let copied = back.join("project");
    assert_eq!(
        fs::read(copied.join("one.txt")).expect("the file"),
        one,
        "the first file is the file that was there"
    );
    assert_eq!(
        fs::read(copied.join("inner/two.bin")).expect("the file"),
        two,
        "the second file is the file that was there"
    );
    assert_eq!(
        fs::read(copied.join("inner/deeper/three.txt")).expect("the file"),
        three,
        "the third file is the file that was there"
    );
}

/// The tree is a list of **ordinary tasks**.
///
/// Every file of the tree is in the journal with **its own** paths and **its
/// own** direction — a tree is not a second kind of transfer, and the journal
/// is what a resume reads.
#[test]
fn the_tree_is_a_list_of_ordinary_tasks() {
    let harness = harness();
    let ctx = ctx(&harness);
    let project = harness.dir.join("project");
    fs::create_dir_all(project.join("inner")).expect("the folders");
    fs::write(project.join("one.txt"), b"one").expect("the file");
    fs::write(project.join("inner/two.txt"), b"two").expect("the file");

    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                project.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);

    // The journal holds **one task per file** of the tree.
    let journal = harness.dir.join("transfers.json");
    let written = emuterra_transfer::journal::load(&journal, std::time::SystemTime::now())
        .expect("the journal is read");
    assert_eq!(
        written.tasks.len(),
        2,
        "the journal holds the two files of the tree: {:?}",
        written.tasks
    );
    let mut remotes: Vec<String> = written
        .tasks
        .iter()
        .map(|task| task.remote.clone())
        .collect();
    remotes.sort();
    assert_eq!(
        remotes,
        vec![
            format!("/{SERVED}/project/inner/two.txt"),
            format!("/{SERVED}/project/one.txt"),
        ],
        "every file of the tree is in the journal, with its own path"
    );
    for task in &written.tasks {
        // The bytes go **from this machine to the server**, and the
        // journal's names are crossed (the core's module says so).
        assert_eq!(
            task.direction,
            emuterra_transfer::journal::TransferDirection::ToServer,
            "the task carries its own direction: {:?}",
            task
        );
        assert_eq!(
            task.state,
            emuterra_transfer::journal::JournalState::Done,
            "the task is done: {:?}",
            task
        );
    }
}

/// The browser's `put` and `get` take a **folder** too.
///
/// The REPL is the other door to the same engine, and a door that moves a
/// file but not a folder is a door that answers half the question.
#[test]
fn the_browsers_put_and_get_take_a_folder() {
    let harness = harness();
    let ctx = ctx(&harness);
    let project = harness.dir.join("project");
    fs::create_dir_all(project.join("inner")).expect("the folders");
    let bytes = content(11, 2048);
    fs::write(project.join("one.txt"), b"one").expect("the file");
    fs::write(project.join("inner/two.bin"), &bytes).expect("the file");

    // Up, through the browser.
    let out = browser(
        &ctx,
        &[
            "put",
            &project.to_string_lossy(),
            &format!("/{SERVED}/project"),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);
    let on_server = served_path(&harness, "project");
    assert!(
        on_server.join("inner/two.bin").exists(),
        "the tree is on the server: {}",
        on_server.display()
    );
    assert_eq!(
        fs::read(on_server.join("inner/two.bin")).expect("the file on the server"),
        bytes,
        "the bytes that went up are the bytes that were there"
    );

    // And back down, through the browser.
    let back = harness.dir.join("back");
    fs::create_dir_all(&back).expect("the directory");
    let out = browser(
        &ctx,
        &[
            "get",
            &format!("/{SERVED}/project"),
            &back.to_string_lossy(),
        ],
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download: {} / {}",
        out.stdout, out.stderr
    );
    assert_eq!(
        fs::read(back.join("project/inner/two.bin")).expect("the file"),
        bytes,
        "the tree came back byte for byte"
    );
    assert!(
        back.join("project/one.txt").exists(),
        "the tree landed under its own name inside the folder that was named"
    );
}

/// The two doors of a **download** put the tree in the **same** place.
///
/// The command is `emt get HOST:REMOTE LOCAL` and the browser is
/// `emt sftp HOST get REMOTE LOCAL`. One rule for both: the tree lands
/// **under its own name inside** the destination, the way `scp -r` puts a
/// folder into a destination — `back/project/…`, and not `back/…`.
///
/// Two doors that answer the same question differently are two answers to
/// one question, and the suite would then pin both of them instead of
/// reconciling them.
#[test]
fn the_two_doors_of_a_download_put_the_tree_in_the_same_place() {
    let harness = harness();
    let ctx = ctx(&harness);
    let project = served_path(&harness, "project");
    fs::create_dir_all(project.join("inner")).expect("the folders");
    let bytes = content(13, 1024);
    fs::write(project.join("one.txt"), b"one").expect("the file");
    fs::write(project.join("inner/two.bin"), &bytes).expect("the file");

    // The **command**.
    let command_back = harness.dir.join("by-command");
    fs::create_dir_all(&command_back).expect("the directory");
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/project"),
                command_back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download by the command: {} / {}",
        out.stdout, out.stderr
    );

    // The **browser**.
    let browser_back = harness.dir.join("by-browser");
    fs::create_dir_all(&browser_back).expect("the directory");
    let out = browser(
        &ctx,
        &[
            "get",
            &format!("/{SERVED}/project"),
            &browser_back.to_string_lossy(),
        ],
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download by the browser: {} / {}",
        out.stdout, out.stderr
    );

    // The **same shape**: the tree under its own name inside the destination.
    for (door, back) in [
        ("the command", &command_back),
        ("the browser", &browser_back),
    ] {
        assert_eq!(
            fs::read(back.join("project/inner/two.bin")).expect("the file"),
            bytes,
            "the tree came back byte for byte through {door}"
        );
        assert!(
            back.join("project/one.txt").exists(),
            "the tree landed under its own name inside the destination through {door}"
        );
        assert!(
            !back.join("one.txt").exists(),
            "the tree did not land **in** the destination through {door}"
        );
    }
}

/// A **trailing slash** does not change the shape of the tree.
///
/// `/srv/project/` names `project`, and the tree lands under **that** name —
/// a trailing slash must not turn the tree's own name into the empty string
/// and the tree's contents into the destination itself.
#[test]
fn a_trailing_slash_does_not_change_the_shape_of_the_tree() {
    let harness = harness();
    let ctx = ctx(&harness);
    let project = served_path(&harness, "project");
    fs::create_dir_all(&project).expect("the folder");
    fs::write(project.join("one.txt"), b"one").expect("the file");

    let back = harness.dir.join("back");
    fs::create_dir_all(&back).expect("the directory");
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/project/"),
                back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download: {} / {}",
        out.stdout, out.stderr
    );
    assert!(
        back.join("project/one.txt").exists(),
        "the tree landed under its own name: {:?}",
        std::fs::read_dir(&back)
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                    .collect::<Vec<PathBuf>>()
            })
            .unwrap_or_default()
    );
    assert!(
        !back.join("one.txt").exists(),
        "the tree did not land **in** the destination"
    );
}

/// A **flat** folder — one that holds files and no subfolder — is copied.
///
/// The tree's **root** is made before its files, because a file cannot be
/// written into a folder that is not there. A flat folder is the shape that
/// proves it: it has **no subfolder** whose creation would make the root as
/// a side effect, so a copy that does not make the root fails with *No such
/// file or directory* — and the destination here is **not** made by the test
/// either.
///
/// The folder is made **on the server** before its files for the same
/// reason, and the server of the fixture **does not create the parents** —
/// it is a stand-in for OpenSSH's own `sftp-server`, and a stand-in that is
/// more forgiving than the real thing hides exactly this class of defect.
#[test]
fn a_flat_folder_is_copied_in_both_directions() {
    let harness = harness();
    let ctx = ctx(&harness);

    // A flat folder on the server: two files and **no** subfolder.
    let flat = served_path(&harness, "flat");
    fs::create_dir_all(&flat).expect("the folder");
    let one = b"the first file".to_vec();
    let two = content(17, 512);
    fs::write(flat.join("one.txt"), &one).expect("the file");
    fs::write(flat.join("two.bin"), &two).expect("the file");

    // **Down**: the tree's root is made here, and the test does not make it.
    let back = harness.dir.join("back");
    fs::create_dir_all(&back).expect("the directory");
    assert!(
        !back.join("flat").exists(),
        "the destination of the tree is not there before the copy"
    );
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/flat"),
                back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download: {} / {}",
        out.stdout, out.stderr
    );
    assert_eq!(
        fs::read(back.join("flat/one.txt")).expect("the file"),
        one,
        "the first file came down"
    );
    assert_eq!(
        fs::read(back.join("flat/two.bin")).expect("the file"),
        two,
        "the second file came down"
    );

    // **Up**: the tree's root is made **on the server**, with its parents —
    // SFTP v3 has no `mkdir -p`, so the root is made one level at a time.
    let source = harness.dir.join("source");
    fs::create_dir_all(&source).expect("the folder");
    fs::write(source.join("three.txt"), b"the third file").expect("the file");
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                source.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/made/deep"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the upload: {} / {}",
        out.stdout, out.stderr
    );
    let on_server = served_path(&harness, "made/deep");
    assert!(
        on_server.join("three.txt").exists(),
        "the file is on the server: {}",
        on_server.display()
    );
    assert_eq!(
        fs::read(on_server.join("three.txt")).expect("the file on the server"),
        b"the third file".to_vec(),
        "the bytes that went up are the bytes that were there"
    );
}

/// An **empty** folder is copied too.
///
/// A folder with no file in it is still a folder: the walk finds it, and the
/// folders of a tree are made whether they hold a file or not — the tree a
/// person copies is the tree they have, and a folder that vanishes because
/// it happened to be empty is a folder the copy lost.
///
/// The claim is made **both ways**: up (the folder is made on the server) and
/// down (the folder is made here).
#[test]
fn an_empty_folder_is_copied_in_both_directions() {
    let harness = harness();
    let ctx = ctx(&harness);

    // **Up**: a local tree with an empty folder in it.
    let project = harness.dir.join("with-empty");
    fs::create_dir_all(project.join("empty")).expect("the folders");
    fs::write(project.join("one.txt"), b"one").expect("the file");
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                project.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, EXIT_OK, "the upload: {}", out.stderr);
    let on_server = served_path(&harness, "with-empty");
    assert!(
        on_server.join("empty").is_dir(),
        "the empty folder is on the server: {}",
        on_server.display()
    );

    // **Down**: the same tree, copied back.
    let back = harness.dir.join("back");
    fs::create_dir_all(&back).expect("the directory");
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/with-empty"),
                back.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(
        out.code, EXIT_OK,
        "the download: {} / {}",
        out.stdout, out.stderr
    );
    assert!(
        back.join("with-empty/empty").is_dir(),
        "the empty folder is here too: {}",
        back.display()
    );
}

/// The journal's words say what happened (`upload` for a
/// `put`), a refused `put` has no note about a part file that never existed,
/// and a `get` of a missing file carries the server's reason.
#[test]
fn the_journal_says_upload_and_the_faults_say_why() {
    let harness = harness();
    let ctx = ctx(&harness);
    let local = local_file(&harness, "words.bin", b"abc");
    let put = |remote: &str| {
        cmd_transfer::put_with(
            &ctx,
            &PutArgs {
                paths: &[local.to_string_lossy().into_owned(), remote.to_string()],
                verify: None,
                parallel: None,
                stdin: false,
                sudo: false,
            },
            store(),
            Arc::new(Mutex::new(|_: TransferProgress| {})),
        )
    };
    let out = put(&format!("{ALIAS}:/{SERVED}/"));
    assert_eq!(out.code, EXIT_OK, "{}", out.stderr);
    let text = fs::read_to_string(harness.dir.join("transfers.json")).expect("the journal");
    assert!(
        text.contains("\"direction\": \"upload\""),
        "a put is an upload in the journal: {text}"
    );

    // A put whose open the server refuses: no part file ever existed.
    let out = put(&format!("{ALIAS}:/{SERVED}/no-such-dir/words.bin"));
    assert_ne!(out.code, EXIT_OK, "{}", out.stdout);
    let all = format!("{}{}", out.stdout, out.stderr);
    assert!(
        !all.contains("part file could not be removed"),
        "no note about a part file that was never created: {all}"
    );

    // A get of a file that is not there: the server's reason is in the line.
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/ghost.bin"),
                harness.dir.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    assert_eq!(out.code, emuterra_cli::EXIT_NOT_FOUND, "{}", out.stderr);
    assert!(
        out.stderr.to_lowercase().contains("no such file"),
        "the server's reason: {}",
        out.stderr
    );
}

/// Ctrl-C **before the transfer has
/// started** (here the server accepts and never speaks, so the command is still
/// connecting) exits 130 quietly, as `ssh` does — the "kept on purpose, run
/// again" note belongs to a transfer that has begun
/// (`cmd_transfer::interrupt_tests` covers the decision).
#[cfg(unix)]
#[test]
fn an_interrupt_before_the_transfer_starts_is_quiet_and_exits_130() {
    use std::process::{Command, Stdio};
    let dir = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = dir.path().join("ssh_config");
    fs::write(
        &config,
        format!("Host hang\n  HostName 127.0.0.1\n  Port {port}\n  User tester\n"),
    )
    .unwrap();
    let file = dir.path().join("f.bin");
    fs::write(&file, b"abc").unwrap();
    let child = crate::test_profile::cli()
        .args(["--ssh-config"])
        .arg(&config)
        .arg("--config")
        .arg(dir.path().join("settings.toml"))
        .arg("put")
        .arg(&file)
        .arg("hang:/tmp/")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let killed = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(killed.success());
    let out = child.wait_with_output().expect("the command ends");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(130), "stderr: {err}");
    assert!(!err.contains("interrupted"), "no transfer note yet: {err}");
}

/// The child half of [`a_refused_password_exits_three_and_an_unknown_alias_exits_five`],
/// run **by name** with a **pipe** on its standard input.
///
/// The child is the one that talks to the fixture's server: the fixture lives
/// in the parent's process, and the server is a TCP listener on the loopback,
/// so the child reaches it exactly as the parent would.
///
/// The standard input is a **pipe**, and that is the whole point: a refused
/// password is a question for a person, a person is a terminal, and a pipe is
/// not one — so the question is refused at once and the exit code is the same
/// on a developer's console and on a build machine.
#[test]
#[ignore = "the child half of the refused-password test: it asks for a password"]
fn the_refused_password_helper() {
    if std::env::var_os("EMUTERRA_TRANSFER_HELPER").is_none() {
        // Nobody arranged the run. There is nothing to prove and no line to
        // wait for: say so and end.
        eprintln!("the helper runs only as the child of its own test");
        return;
    }
    let config = std::env::var_os("EMUTERRA_TRANSFER_CONFIG").expect("the config");
    let settings = std::env::var_os("EMUTERRA_TRANSFER_SETTINGS").expect("the settings");
    let local = std::env::var_os("EMUTERRA_TRANSFER_FILE").expect("the file");
    let port: u16 = std::env::var("EMUTERRA_TRANSFER_PORT")
        .expect("the port")
        .parse()
        .expect("the port is a number");

    let ctx = Ctx {
        json: false,
        ssh_config: Some(config.into()),
        settings_path: Some(settings.into()),
        bookmarks_path: None,
        vault_path: None,
        ..Default::default()
    };

    // The store holds a password the server does not accept.
    let memory = MemoryStore::new();
    let key = emuterra_secrets::SecretKey::ssh("127.0.0.1", port, "tester");
    memory
        .set(&key, &emuterra_secrets::Secret::new("not-the-password"))
        .expect("the store");
    let store: Arc<dyn SecretStore> = Arc::new(memory);

    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &[
                local.to_string_lossy().into_owned(),
                format!("{ALIAS}:/{SERVED}/"),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store,
        Arc::new(Mutex::new(|_: TransferProgress| {})),
    );
    println!("CODE-{}", out.code);
    if !out.stderr.is_empty() {
        println!("ERR-{}", out.stderr.trim().replace('\n', " "));
    }
    println!("TRANSFER-DONE");
    use std::io::Write as _;
    std::io::stdout().flush().expect("the lines are written");
}

// ---------------------------------------------------------------------------
// `put` and `get` with `--sudo` (Files commander spec section 4)
// ---------------------------------------------------------------------------

/// A folder only root may change: the plain `put` is refused, and `put --sudo`
/// (the pretend sudo's channel) writes it; `get --sudo` reads it back. The
/// bytes are identical and the server saw `sudo -n -- <sftp-server>`.
#[test]
fn put_and_get_with_sudo_reach_a_root_owned_folder_the_plain_user_cannot_write() {
    const SERVER: &str = "/usr/lib/openssh/sftp-server";
    let harness = harness_full(
        Faults {
            root_only_prefix: Some(format!("/{SERVED}/rootdir")),
            ..Faults::default()
        },
        Some(emuterra_sshcore::test_support::SudoSim {
            server_path: Some(SERVER.to_string()),
            password: None,
            refuse: None,
        }),
    );
    std::fs::create_dir_all(harness.root.join(SERVED).join("rootdir")).unwrap();
    let ctx = ctx(&harness);
    let bytes = content(7, 4096);
    let local = local_file(&harness, "payload.bin", &bytes);
    let paths = vec![
        local.to_string_lossy().into_owned(),
        format!("{ALIAS}:/{SERVED}/rootdir/payload.bin"),
    ];
    let sink = || Arc::new(Mutex::new(|_: TransferProgress| {}));
    let put = |sudo: bool| {
        cmd_transfer::put_with(
            &ctx,
            &PutArgs {
                paths: &paths,
                verify: None,
                parallel: None,
                stdin: false,
                sudo,
            },
            store(),
            sink(),
        )
    };
    // Plain: Permission denied, nothing written.
    let plain = put(false);
    assert_ne!(plain.code, EXIT_OK, "{} {}", plain.stdout, plain.stderr);
    assert!(!harness
        .root
        .join(SERVED)
        .join("rootdir/payload.bin")
        .exists());
    // Through sudo: written.
    let rooted = put(true);
    assert_eq!(rooted.code, EXIT_OK, "{} {}", rooted.stdout, rooted.stderr);
    assert_eq!(
        std::fs::read(harness.root.join(SERVED).join("rootdir/payload.bin")).unwrap(),
        bytes
    );
    assert!(
        harness
            .server
            .execs()
            .iter()
            .any(|c| c == &format!("sudo -n -- {SERVER}")),
        "{:?}",
        harness.server.execs()
    );
    // And read back through sudo.
    let down = harness.dir.join("down");
    std::fs::create_dir_all(&down).unwrap();
    let got = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &[
                format!("{ALIAS}:/{SERVED}/rootdir/payload.bin"),
                down.to_string_lossy().into_owned(),
            ],
            verify: None,
            parallel: None,
            stdin: false,
            sudo: true,
        },
        store(),
        sink(),
    );
    assert_eq!(got.code, EXIT_OK, "{} {}", got.stdout, got.stderr);
    assert_eq!(std::fs::read(down.join("payload.bin")).unwrap(), bytes);
}
