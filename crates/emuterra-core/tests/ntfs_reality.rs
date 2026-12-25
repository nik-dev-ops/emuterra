//! The **NTFS reality** of a transfer.
//!
//! The engine's own tests ask what it does with a byte at the wrong offset or
//! a hash that does not match. This file asks the four questions a Windows
//! person actually meets, on a **real NTFS directory** and over the
//! **loopback SFTP fixture** — no host, no network beyond the loopback:
//!
//! * [`a_destination_another_process_holds_open_is_said_and_survives`] — the
//!   file the bytes are going into is held by **another process**;
//! * [`a_stale_journal_and_its_part_file_resume_into_a_whole_file`] — the
//!   record and the part file a **killed run** left behind;
//! * [`two_names_that_differ_only_in_case_do_not_land_on_one_file_silently`] —
//!   `A.txt` and `a.txt` on a **case-insensitive** volume;
//! * [`a_destination_beyond_max_path_is_transferred_and_read_back`] and
//!   [`a_settings_tree_a_bookmark_and_a_directory_with_a_space_and_a_diacritic_all_open`]
//!   — a path **longer than 260 characters**, and the spaced, diacritic-named
//!   directory.
//!
//! Every test is about the **answer the person gets**, not about the errno: a
//! refusal that is *said* and leaves the disk as it was is correct behaviour,
//! and a silent overwrite or a half-written destination is not. Where the
//! behaviour is platform-shaped the test says so: the held-open file is a
//! Windows lock, and the long path is met by Rust's own extended-length
//! conversion, so the test's claim is that the program neither adds a `\\?\`
//! of its own nor loses the file when the path is long.
//!
//! ## The shape of the fixture
//!
//! The server side is `emuterra-sshfs`'s own in-process SFTP server, rooted at
//! a real directory, behind `emuterra-sshcore`'s test sshd on `127.0.0.1:0`.
//! The client side is the product's own `TransferRunner`. Both ends are files
//! on this machine's NTFS.

#[cfg(windows)]
use std::io::BufRead;
use std::io::Write;
use std::path::{Path, PathBuf};
// The child-process lock helper below is the Windows half of the held-open
// test; on Linux nothing spawns it, so the imports go with it.
#[cfg(windows)]
use std::process::{Command as OsCommand, Stdio};
use std::sync::Arc;
#[cfg(windows)]
use std::time::Duration;
use std::time::SystemTime;

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::transfer::{Direction, TransferFile, TransferRequest, TransferRunner};
use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshcore::NoPassword;
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::RemotePath;
use emuterra_transfer::journal::{self, Journal, JournalState, JournalTask, TransferDirection};
use emuterra_transfer::verify::Verify;
use emuterra_transfer::{part_file_name, transfer_id};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The directory the SFTP server serves.
const SERVED: &str = "srv";

/// The environment key that turns this binary into the process that holds a
/// file open.
const HOLD_KEY: &str = "EMUTERRA_NTFS_HOLD";

/// The word the holding child says once the lock is real.
const HELD: &str = "held";

/// The handler that serves the **SFTP server** over the channel's stream.
fn sftp_handler(root: PathBuf) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        tokio::spawn(async move {
            let server = TestServer::new(root, Faults::default());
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
    #[allow(dead_code, reason = "the server has to be kept alive with the runtime")]
    server: TestServerHandle,
    /// This test's own directory, on the machine's real NTFS.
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

/// Raises the fixture server and its files in a fresh temporary directory.
fn harness(tag: &str) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-ntfs-{tag}-{}-{:?}",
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
            subsystem: Some(sftp_handler(root.clone())),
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

/// The host as the config resolves it.
fn resolve(config: &Path) -> ResolvedHost {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    emuterra_sshconf::resolve(&parsed, ALIAS)
}

/// The settings of the test: the schema's own defaults, a small chunk and a
/// journal written as often as the schema allows.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    // The schema's **minimum** chunk is 256 KiB, and a smaller number is
    // clamped with a warning — the tests below count chunks, so they count
    // this one.
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the key is in the schema");
    settings
        .set("transfer.journal_interval_ms", "100")
        .expect("the key is in the schema");
    settings
}

/// The bytes of a file — a pattern, so a megabyte costs the test nothing.
fn content(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// The runner over the fixture's channel, with its journal in `dir`.
fn the_runner(
    harness: &Harness,
    settings: &Settings,
    journal: &Path,
) -> TransferRunner<emuterra_core::transfer::SftpStream> {
    let resolved = resolve(&harness.config);
    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        settings,
    )
    .expect("the SFTP channel opens");
    TransferRunner::new(settings, stream)
        .expect("the runner")
        .with_journal(journal)
}

/// One download: the server's `/srv/<name>` into the local path `into`.
fn download(local: PathBuf, remote: &str, size: u64) -> TransferRequest {
    TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Download,
        files: vec![TransferFile {
            local,
            remote: RemotePath::new(format!("/{SERVED}/{remote}").into_bytes()),
            size,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    }
}

/// The server's own file for a test: written into the served directory, which
/// is the directory the fixture's SFTP server reads.
fn served_file(harness: &Harness, name: &str, bytes: &[u8]) -> PathBuf {
    let path = harness.root.join(SERVED).join(name);
    std::fs::write(&path, bytes).expect("the server's file");
    path
}

// ---------------------------------------------------------------------------
// The process that holds a file open
// ---------------------------------------------------------------------------

/// The child half: it opens the named file **and does not let anybody else
/// near it**, says so, and ends when its parent closes the pipe.
///
/// On Windows the lock is the share mode, and `share_mode(0)` shares nothing:
/// every later open of that file — from this process or from another one — is
/// refused with a sharing violation. That is the state of a document in Word,
/// a log a service is writing and a file an antivirus has just taken.
#[test]
#[ignore = "the child half of the locked-destination test: it must be a process of its own"]
fn the_child_holds_the_file_until_its_parent_ends_it() {
    let Some(path) = std::env::var_os(HOLD_KEY) else {
        eprintln!("the helper runs only as the child of its own test");
        return;
    };
    #[cfg(windows)]
    let opened = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
    };
    #[cfg(not(windows))]
    let opened: std::io::Result<std::fs::File> = std::fs::File::open(&path);

    let held = match opened {
        Ok(held) => held,
        Err(why) => {
            // The child has no lock to offer, so the parent's test cannot mean
            // anything. Saying so on the child's own stdout, with a line the
            // parent reads, is the whole answer.
            println!("refused {why}");
            std::io::stdout().flush().expect("the line is written");
            panic!("the child could not lock {}", path.display());
        }
    };
    println!("{HELD}");
    std::io::stdout().flush().expect("the line is written");
    // **The lock is the local.** The parent's half of the pipe closing is the
    // end of the test, and the handle goes with it — no `process::exit`, because
    // a helper that ends by itself is a helper whose lock was never tested.
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    drop(held);
}

/// Reads the child's `held` line, with a bound.
#[cfg(windows)]
fn the_word_that_the_child_gave(child: &mut std::process::Child) -> String {
    let stdout = child
        .stdout
        .take()
        .expect("the child's standard output is a pipe");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let _ = sender.send(line.trim().to_string());
            line.clear();
        }
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut saw = String::new();
    loop {
        let waited = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            !waited.is_zero(),
            "the child never said it held the file; it said: {saw}"
        );
        let Ok(line) = receiver.recv_timeout(waited) else {
            continue;
        };
        saw.push_str(&line);
        saw.push('\n');
        if line == HELD {
            return saw;
        }
        if line.starts_with("refused") {
            panic!("the child could not lock the file it was given: {line}");
        }
    }
}

/// A destination **another process holds open** is refused, **said**, and left
/// exactly as it was.
///
/// This is the transfer every Windows user has tried: the file is open in
/// another program, and a terminal that copies over it either says so or
/// destroys something. The engine's own rule is that the bytes go into
/// a **part file** and the part file is renamed over the destination — so the
/// lock is met at the last step, and the test asks three things of that moment:
/// the run **failed**, the sentence **names** the file, and the destination
/// still holds **its own** bytes.
#[cfg(windows)]
#[test]
fn a_destination_another_process_holds_open_is_said_and_survives() {
    let harness = harness("locked");
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    // The server's file: the bytes that want to come down.
    let new = content(256 * 1024);
    served_file(&harness, "locked.bin", &new);

    // The destination: a real file, with the machine's own old bytes.
    let old = b"the bytes that were already here".to_vec();
    let destination = harness.dir.join("locked.bin");
    std::fs::write(&destination, &old).expect("the destination file");

    // **Another process** takes it, sharing nothing.
    let mut child = OsCommand::new(std::env::current_exe().expect("this test binary"))
        .args([
            "ntfs_reality::the_child_holds_the_file_until_its_parent_ends_it",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env(HOLD_KEY, &destination)
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the child starts");
    the_word_that_the_child_gave(&mut child);

    let mut runner = the_runner(&harness, &settings, &journal_path);
    let report = runner.run(&download(
        destination.clone(),
        "locked.bin",
        new.len() as u64,
    ));

    // 1. The run did **not** claim success.
    let failures = report.failures();
    assert!(
        !failures.is_empty(),
        "a destination another process holds cannot be replaced, and the run said \
         {report:?}"
    );

    // 2. The refusal is **said**, and it is about that file.
    let said = report
        .files
        .iter()
        .map(|file| format!("{} {:?}", file.name, file.outcome))
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(
        said.contains("locked.bin"),
        "the report names the file it could not write: {said}"
    );

    // The child ends, and with it the lock. `share_mode(0)` shares nothing, so
    // even this test's own read is refused while it lives — which is the point
    // of the lock, and the reason the destination is looked at **after** it.
    drop(child.stdin.take());
    let _ = child.wait();

    // 3. The destination is **what it was**: not half-written and not replaced,
    //    and nothing was left under the aside name the move-aside path uses.
    assert_eq!(
        std::fs::read(&destination).expect("the destination is still there"),
        old,
        "a locked destination is never half-written and never replaced"
    );
    let left = std::fs::read_dir(&harness.dir)
        .expect("the destination's directory")
        .filter_map(|entry| {
            entry
                .ok()
                .map(|e| e.file_name().to_string_lossy().into_owned())
        })
        .filter(|name| name.contains(".emuterra-aside-"))
        .collect::<Vec<_>>();
    assert!(
        left.is_empty(),
        "the refused replace moved the destination aside and never put it back: {left:?}"
    );

    // 4. A refused last step that threw the transferred bytes away would make
    //    the person start the whole download again.
    let id = transfer_id(
        &destination.display().to_string(),
        &format!("/{SERVED}/locked.bin"),
    );
    let part = PathBuf::from(part_file_name(&destination.display().to_string(), &id));
    assert!(
        part.exists(),
        "the part file of the refused replace is kept for a resume"
    );

    // 5. The record says **failed**, and a failed task is not offered for a
    //    resume — that is the journal's own rule (`is_resumable` is queued,
    //    running, paused) and the reason `emt transfer sweep` exists: the
    //    part file of a task nobody will resume is taken away, on purpose, in
    //    the open. What the person does after a lock is to run the transfer
    //    again, and the test does exactly that.
    let loaded = journal::load(&journal_path, SystemTime::now()).expect("the journal reads");
    assert_eq!(
        loaded.tasks().len(),
        1,
        "the refused transfer is in the record the CLI reads: {:?}",
        loaded.tasks()
    );
    assert_eq!(
        loaded.tasks()[0].state,
        JournalState::Failed,
        "a refused replace is a failure the person is told about, not a task that hides"
    );

    // 6. The lock is gone: the same transfer, asked again, **lands**.
    let mut again = the_runner(&harness, &settings, &journal_path);
    let report = again.run(&download(
        destination.clone(),
        "locked.bin",
        new.len() as u64,
    ));
    assert!(
        report.all_done(),
        "with the lock gone the download lands: {:?} / {:?}",
        report.files,
        report.notes
    );
    assert_eq!(
        std::fs::read(&destination).expect("the file that arrived"),
        new,
        "the bytes that arrived are the bytes the server held"
    );
}

// ---------------------------------------------------------------------------
// The journal and the part file a killed run left behind
// ---------------------------------------------------------------------------

/// A **stale journal and its part file** — what a killed run leaves on NTFS —
/// resume into a whole, correct file.
///
/// The record is put on disk the way the killed run put it there: a task in
/// `Running`, its first chunk already marked done, and the **part file beside
/// the destination holding exactly those bytes**. Nothing here is a mock: the
/// journal is the product's own file format, read back through the product's
/// own loader, and the resume is the product's own `TransferRunner::resume`.
/// The claim is *kill mid-transfer, then restart*, and the answer the person
/// has to get is a file that is complete.
#[test]
fn a_stale_journal_and_its_part_file_resume_into_a_whole_file() {
    let harness = harness("journal");
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    // The server's file is three chunks; the killed run got one of them.
    let chunk = 256 * 1024;
    let whole = content(chunk * 3);
    let remote_name = "half.bin";
    let served = served_file(&harness, remote_name, &whole);
    // The resume compares the journal's two facts against the **source as it
    // is now**, so the record carries the served file's own size and mtime.
    let served_meta = std::fs::metadata(&served).expect("the served file's facts");
    let mtime = emuterra_core::transfer::mtime_seconds(&served_meta);

    let destination = harness.dir.join(remote_name);
    let remote_text = format!("/{SERVED}/{remote_name}");
    // The id is the **destination and the source**, in that order: for a
    // download the destination is the local file.
    let id = transfer_id(&destination.display().to_string(), &remote_text);
    let part = PathBuf::from(part_file_name(&destination.display().to_string(), &id));

    // The part file the killed run left: the first chunk, at the right offsets.
    std::fs::write(&part, &whole[..chunk]).expect("the part file the run left behind");

    // ...and the journal that says so, written through the product's own
    // format and read back through its own loader.
    let mut task = JournalTask::new(id.clone(), ALIAS, "root@192.0.2.10:22")
        .with_paths(destination.display().to_string(), remote_text.clone())
        .with_source(whole.len() as u64, mtime, chunk as u64)
        .with_state(JournalState::Running)
        .with_direction(TransferDirection::ToLocal);
    task.mark_done(0);
    let mut stale = Journal::new();
    stale.push(task);
    std::fs::write(
        &journal_path,
        stale.to_bytes().expect("the journal is written"),
    )
    .expect("the journal file");

    let loaded = journal::load(&journal_path, SystemTime::now()).expect("the stale journal reads");
    assert_eq!(
        loaded.tasks().len(),
        1,
        "the record of the killed run is there"
    );
    assert!(
        loaded.tasks()[0].state.is_resumable(),
        "and it is offered: {:?}",
        loaded.tasks()[0].state
    );

    // The restart: a runner of its own, as the relaunched window's is.
    let mut runner = the_runner(&harness, &settings, &journal_path);
    let report = runner.resume(&loaded);
    assert!(
        report.all_done(),
        "the resume finished: {:?} / {:?}",
        report.files,
        report.notes
    );

    // The destination is the **whole** file, and the part file is gone.
    let arrived = std::fs::read(&destination).expect("the file that arrived");
    assert_eq!(
        arrived, whole,
        "a resumed transfer lands every byte, not only the part the second run wrote"
    );
    assert!(
        !part.exists(),
        "the part file the killed run left is taken away with the finished transfer"
    );

    // And the journal no longer offers the task: a resume of a finished
    // transfer is not a transfer that runs twice.
    let after = journal::load(&journal_path, SystemTime::now()).expect("the journal reads");
    assert!(
        after.tasks().iter().all(|task| !task.state.is_resumable()),
        "the finished task is not offered again: {:?}",
        after.tasks()
    );
}

// ---------------------------------------------------------------------------
// The two names that are one file
// ---------------------------------------------------------------------------

/// Two local names that differ **only in case** are one file on this volume,
/// and the run says so instead of quietly landing one of the two.
///
/// The shape is the ordinary one: a download of two server files into one
/// directory, named `report-A.txt` and `report-a.txt`. On NTFS they are **the
/// same file**, so the second transfer replaces the bytes the first wrote and
/// both rows of the report still say *done* — a folder that holds one file
/// where the person asked for two, and a sentence nobody said. The rule the
/// runner keeps is the one the row names: the destination of a flow is on
/// **this** machine, so this machine's own case rule decides, and it is asked
/// of the volume (a probe) and not guessed from the operating system's name —
/// a case-sensitive NTFS directory is a thing, and so is a Linux volume that
/// folds nothing.
///
/// The **first** name wins and the second is refused with a sentence that
/// carries both paths: refusing the second is a decision the person can see
/// and re-run under another name, while letting either one land is a coin toss
/// over the bytes.
#[test]
fn two_names_that_differ_only_in_case_do_not_land_on_one_file_silently() {
    let harness = harness("case");
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    // Two **different** server files under names that cannot collide on the
    // server: it is the two **local** names that are one file.
    let upper_bytes = content(2048);
    let lower_bytes = b"the other file's own bytes".to_vec();
    served_file(&harness, "first.txt", &upper_bytes);
    served_file(&harness, "second.txt", &lower_bytes);
    // **The premise, probed and not assumed**: a mixed-case name written and
    // read back under the other case is this volume's own answer.
    let probe = harness.root.join(SERVED).join("CaseProbe-MiXeD.txt");
    std::fs::write(&probe, b"one byte").expect("the probe file");
    let one_volume = harness
        .root
        .join(SERVED)
        .join("caseprobe-mixed.txt")
        .exists();
    let _ = std::fs::remove_file(&probe);
    if !one_volume {
        eprintln!(
            "skipped: this volume is case-sensitive, so the two names are two files and              there is no collision to answer"
        );
        return;
    }

    // The destination directory, and the two names that are one file on it.
    let into = harness.dir.join("out");
    std::fs::create_dir_all(&into).expect("the destination directory");
    let upper = into.join("summary-A.txt");
    let lower = into.join("summary-a.txt");

    let mut runner = the_runner(&harness, &settings, &journal_path);
    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Download,
        files: vec![
            TransferFile {
                local: upper.clone(),
                remote: RemotePath::new(format!("/{SERVED}/first.txt").into_bytes()),
                size: upper_bytes.len() as u64,
                mtime: 0,
            },
            TransferFile {
                local: lower.clone(),
                remote: RemotePath::new(format!("/{SERVED}/second.txt").into_bytes()),
                size: lower_bytes.len() as u64,
                mtime: 0,
            },
        ],
        trees: Vec::new(),
        verify: Verify::Length,
    });

    // One of the two rows is **not** done, and the sentence says why in the
    // two names the person typed.
    let failures = report.failures();
    assert_eq!(
        failures.len(),
        1,
        "two names that are one file on this volume cannot both quietly succeed: {:?}",
        report.files
    );
    let reason = match &failures[0].outcome {
        emuterra_core::transfer::Outcome::Failed(reason) => reason.clone(),
        other => panic!("the refused row says {other:?}, not a fault"),
    };
    assert!(
        reason.to_lowercase().contains("case"),
        "the refusal names the rule that refused it: {reason}"
    );
    assert!(
        reason.contains("summary-A.txt") && reason.contains("summary-a.txt"),
        "and it carries both names, so the person can see which two: {reason}"
    );

    // The file that landed is the **first** one, whole, and it is the only
    // file the directory holds under that folded name.
    let landed = std::fs::read(&upper).expect("the first name holds a file");
    assert_eq!(landed, upper_bytes, "the first file's bytes are the bytes");
    let same: Option<u64> = std::fs::metadata(&lower).ok().map(|m| m.len());
    assert!(
        same.is_none() || same == Some(upper_bytes.len() as u64),
        "the refused name is not a second file holding the other bytes: {same:?}"
    );
}

// ---------------------------------------------------------------------------
// The long path, and the path with a space and a diacritic
// ---------------------------------------------------------------------------

/// A destination **beyond `MAX_PATH`** is transferred and read back.
///
/// The question is whether the program survives a path longer than 260
/// characters. It does not build a `\\?\` string of its own and there is no
/// `longPathAware` manifest; what it has instead is Rust's own path handling,
/// which hands the operating system an extended-length path when the name is
/// absolute and long. The test therefore does not assert *how* the path is
/// spelled — it asserts that a **300-character** destination is written, read
/// back byte for byte, and that no half-written file is left beside it.
#[test]
fn a_destination_beyond_max_path_is_transferred_and_read_back() {
    let harness = harness("long");
    let settings = settings();
    let journal_path = harness.dir.join("transfers.json");

    // The deep tree: segments of 50 characters, to well past 260 in all.
    let segment = "emuterra-acceptance-row-eighteen-three-deep-dir-50";
    let mut deep = harness.dir.clone();
    for _ in 0..5 {
        deep = deep.join(segment);
    }
    std::fs::create_dir_all(&deep).expect("the deep tree");
    let text = deep.display().to_string();
    assert!(
        text.chars().count() > 260,
        "the premise: this path is past 260 characters, and it is {text}"
    );

    let bytes = content(1024);
    served_file(&harness, "deep.bin", &bytes);
    let destination = deep.join("deep.bin");

    let mut runner = the_runner(&harness, &settings, &journal_path);
    let report = runner.run(&download(
        destination.clone(),
        "deep.bin",
        bytes.len() as u64,
    ));
    assert!(
        report.all_done(),
        "a long destination is not a reason to refuse: {:?} / {:?}",
        report.files,
        report.notes
    );
    assert_eq!(
        std::fs::read(&destination).expect("the file at the end of the long path"),
        bytes,
        "the bytes that arrived are the bytes the server held"
    );
    // No orphan part file beside it.
    let id = transfer_id(
        &destination.display().to_string(),
        &format!("/{SERVED}/deep.bin"),
    );
    assert!(
        !PathBuf::from(part_file_name(&destination.display().to_string(), &id)).exists(),
        "the part file of a finished transfer is gone"
    );
}

/// A **settings tree**, a **bookmark** and a **directory with a space and a
/// diacritic** all open, on the same long path.
///
/// The same path shapes, on the files
/// the program owns. `<root>\acceptanțe dir\` — a space and a diacritic — and
/// the settings file and the bookmark file **past 260 characters** inside it.
/// The claim is small and real: `Settings::load` writes and reads there, the
/// `BookmarkStore` lists what it saved, and neither invents a second file nor
/// answers with a fault.
#[test]
fn a_settings_tree_a_bookmark_and_a_directory_with_a_space_and_a_diacritic_all_open() {
    let harness = harness("paths");

    // A space and a diacritic, and then the depth.
    let segment = "emuterra-acceptance-row-eighteen-three-deep-dir-50";
    let mut deep = harness.dir.join("acceptanțe dir");
    for _ in 0..5 {
        deep = deep.join(segment);
    }
    std::fs::create_dir_all(&deep).expect("the tree");
    assert!(
        deep.display().to_string().chars().count() > 260,
        "the premise: this is a path past 260 characters"
    );

    // The settings file: written, read back, with a value the reader can see.
    let settings_path = deep.join("settings.toml");
    std::fs::write(&settings_path, "terminal.font_size = 14.0\n").expect("the settings file");
    let settings =
        Settings::load(&settings_path).expect("the settings file opens at the long path");
    assert_eq!(
        settings.get_num("terminal.font_size"),
        Some(14.0_f32),
        "the value that was written is the value that is read"
    );

    // The bookmarks file beside it: the store saves a host and lists it back.
    let store = BookmarkStore::with_settings(deep.join("bookmarks.toml"), settings_path.clone());
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "deep-1".to_string(),
            hostname: "192.0.2.60".to_string(),
            ..Default::default()
        })
        .expect("the bookmark is saved at the long path");
    let listed = store.load().expect("the bookmarks file reads back");
    assert_eq!(
        listed.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        vec!["deep-1"],
        "the bookmark the tree holds is the bookmark the list names"
    );

    // And a transfer whose **directory** carries the space and the diacritic.
    // The settings file above is the one the runner is handed, so the test also
    // says the settings tree it lives in is open for the whole run.
    let journal_path = deep.join("transfers.json");
    let bytes = content(1024);
    served_file(&harness, "one more.bin", &bytes);
    let destination = deep.join("acceptanțe download.bin");
    let mut runner = the_runner(&harness, &settings, &journal_path);
    let report = runner.run(&download(
        destination.clone(),
        "one more.bin",
        bytes.len() as u64,
    ));
    assert!(
        report.all_done(),
        "a name with a space and a diacritic is not a fault: {:?} / {:?}",
        report.files,
        report.notes
    );
    assert_eq!(
        std::fs::read(&destination).expect("the file with the diacritic in its name"),
        bytes
    );
}
