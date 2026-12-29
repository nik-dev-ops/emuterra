//! The **runner** — the transfer engine and the SFTP backend driven together.
//!
//! ## What is under test
//!
//! The **verification**: the level that compares the destination must look at
//! the file that is **really** there, and a name that is not valid UTF-8 is a
//! name whose *display* is a path that does not exist. The runner used to
//! rebuild the path under test from the engine's `String` — the escaped
//! display — so the file it measured was not the file the bytes were written
//! to, and a transfer that had written every byte correctly failed the
//! verification.
//!
//! ## The fixture
//!
//! **No host**, no `~/.ssh` and no network beyond the loopback.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::sync::{Folder, Sync, SyncOptions};
use emuterra_core::transfer::{Direction, TransferFile, TransferRequest, TransferRunner};
use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshcore::NoPassword;
use emuterra_sshfs::test_server::{Faults, Stats, TestServer};
use emuterra_sshfs::RemotePath;
use emuterra_transfer::engine::FileState;
use emuterra_transfer::verify::ChecksumAlgo;
use emuterra_transfer::verify::Verify;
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
fn sftp_handler(root: PathBuf, faults: Faults, counted: Counted) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        let faults = faults.clone();
        // The handler is called inside the server's event loop, so the serving
        // has to happen in a task of its own.
        let server = TestServer::new(root, faults);
        counted.lock().expect("the counters").push(server.stats());
        tokio::spawn(async move {
            server.serve(request.stream).await;
        });
    })
}

/// What each SFTP server of a fixture counted.
type Counted = Arc<std::sync::Mutex<Vec<Arc<Stats>>>>;

/// Everything one test needs: the server, the files and the runtime.
struct Harness {
    /// The runtime the fixture's server runs on — it has to outlive the test.
    #[allow(dead_code, reason = "the runtime has to be kept alive with the server")]
    runtime: Runtime,
    /// The fixture's server.
    #[allow(dead_code, reason = "the server has to be kept alive with the runtime")]
    server: TestServerHandle,
    /// The directory the fixture's files live in.
    dir: PathBuf,
    /// The directory the SFTP server serves.
    ///
    /// It is read on Unix only: a name that is not valid UTF-8 cannot exist
    /// on Windows, so the assertion that reads the directory is behind
    /// `cfg(unix)` and the field is unused there.
    #[cfg_attr(
        windows,
        allow(
            dead_code,
            reason = "a name that is not valid UTF-8 cannot exist on Windows"
        )
    )]
    root: PathBuf,
    /// The counters of the SFTP servers that have been opened.
    counted: Counted,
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
    harness_with_faults(Faults::default())
}

/// Raises the fixture server with the SFTP server's **faults**.
fn harness_with_faults(faults: Faults) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-core-transfer-6-26-{}-{:?}",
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
    let counted = Counted::default();
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host.clone(),
            authorized_keys: vec![client.public_key().clone()],
            subsystem: Some(sftp_handler(root.clone(), faults, counted.clone())),
            ..Default::default()
        },
        listener,
    ));

    Harness {
        runtime,
        server,
        dir,
        root,
        counted,
        config: files.session_config,
    }
}

/// The host as the config resolves it.
fn resolve(config: &Path) -> ResolvedHost {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    emuterra_sshconf::resolve(&parsed, ALIAS)
}

/// The settings of the test: the schema's own defaults.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the key is in the schema");
    settings
}

/// The bytes of a file — a pattern, so the content of a kilobyte costs the
/// test nothing.
fn content(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// A name that is **not** valid UTF-8: `caf\xFF-1.bin`.
///
/// The bytes are the name and the display is its escaped form — and the
/// escaped form is a path that does not exist.
fn non_utf8_name() -> Vec<u8> {
    let mut name: Vec<u8> = b"caf".to_vec();
    name.push(0xFF);
    name.extend_from_slice(b"-1.bin");
    name
}

/// The remote path of a file whose name is not valid UTF-8.
fn non_utf8_remote(name: &[u8]) -> RemotePath {
    let mut bytes = format!("/{SERVED}/").into_bytes();
    bytes.extend_from_slice(name);
    RemotePath::new(bytes)
}

/// A name that is not valid UTF-8 **is** verified against its bytes.
///
/// The file is uploaded under a name that is not text, and the verification
/// has to look at **that** file: the runner used to rebuild the path from the
/// engine's `String` — the escaped display — so the size it measured was the
/// size of a file that does not exist, the `length` level failed, and a
/// transfer that had written every byte correctly was reported as a failure.
///
/// The file really is on the server afterwards, and the bytes are the bytes
/// that went up.
#[test]
fn a_name_that_is_not_utf8_is_verified_against_its_bytes() {
    if cfg!(windows) {
        eprintln!(
            "skipped: a name that is not valid UTF-8 cannot exist on Windows, so the round \
             trip cannot be arranged there"
        );
        return;
    }
    let harness = harness();
    let settings = settings();
    let resolved = resolve(&harness.config);

    // The bytes that go up.
    let bytes = content(4096);
    let local = harness.dir.join("up.bin");
    std::fs::write(&local, &bytes).expect("the local file");

    // The channel, and the runner over it.
    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let mut runner = TransferRunner::new(&settings, stream).expect("the runner");

    let name = non_utf8_name();
    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local: local.clone(),
            remote: non_utf8_remote(&name),
            size: bytes.len() as u64,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    });

    assert!(
        report.all_done(),
        "the transfer finished: {:?} / {:?}",
        report.files,
        report.notes
    );
    let verification = report.files[0]
        .verification
        .clone()
        .expect("the file was verified");
    assert!(
        verification.passed,
        "the verification passed: {verification:?}"
    );
    assert_eq!(
        verification.level,
        Verify::Length,
        "the level is the one the request asked for"
    );

    // And the file is really on the server, under the name that is not text.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let on_server = harness
            .root
            .join(SERVED)
            .join(std::ffi::OsStr::from_bytes(&name));
        let arrived = std::fs::read(&on_server).expect("the file is on the server");
        assert_eq!(
            arrived, bytes,
            "the bytes that arrived are the bytes that went"
        );
    }
}

/// Two transfers with the **same destination** have two journal ids.
///
/// The shell reaches it: `emt put a/x.txt b/x.txt host:/dest/` maps
/// **both** locals to the remote `/dest/x.txt`, because the remote name is
/// the local's `file_name()`. The two transfers are two transfers, and the
/// journal's id has to say so:
///
/// * the id has to be **unique inside the journal** — the journal's own
///   lookup answers the **first** match, so two tasks with one id would give
///   the second task the first task's paths on a resume; and
/// * it has to be **stable across the runs** — the part file's name carries
///   it, and a resumed transfer has to find the part file the killed run
///   left.
///
/// The id is therefore the destination **and the source**: the source is the
/// one fact about the two transfers that does not change between the run
/// that was killed and the run that resumes it.
#[test]
fn two_transfers_with_the_same_destination_have_two_journal_ids() {
    let harness = harness();
    let settings = settings();
    let resolved = resolve(&harness.config);

    let bytes = content(4096);
    let first = harness.dir.join("a.bin");
    let second = harness.dir.join("b.bin");
    std::fs::write(&first, &bytes).expect("the first file");
    std::fs::write(&second, &bytes).expect("the second file");
    // **The same** remote destination for both of them.
    let remote = RemotePath::from_text(&format!("/{SERVED}/x.bin"));

    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let journal_path = harness.dir.join("transfers.json");
    let mut runner = TransferRunner::new(&settings, stream)
        .expect("the runner")
        .with_journal(&journal_path);

    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![
            TransferFile {
                local: first.clone(),
                remote: remote.clone(),
                size: bytes.len() as u64,
                mtime: 0,
            },
            TransferFile {
                local: second.clone(),
                remote: remote.clone(),
                size: bytes.len() as u64,
                mtime: 0,
            },
        ],
        trees: Vec::new(),
        verify: Verify::Length,
    });
    assert!(
        report.all_done(),
        "the transfer finished: {:?} / {:?}",
        report.files,
        report.notes
    );

    let journal = emuterra_transfer::journal::load(&journal_path, std::time::SystemTime::now())
        .expect("the journal is readable");
    let ids: Vec<String> = journal.tasks().iter().map(|task| task.id.clone()).collect();
    assert_eq!(ids.len(), 2, "the journal holds the two transfers: {ids:?}");
    assert_ne!(
        ids[0], ids[1],
        "two transfers with the same destination have two ids: {ids:?}"
    );
    for task in journal.tasks() {
        assert_eq!(
            task.id,
            emuterra_transfer::transfer_id(&task.remote, &task.local),
            "the id is the destination and the source: the journal says {:?}",
            task.id
        );
    }
}

/// A folder copied onto a folder that is there already is **merged**.
///
/// The **merge** is the rule of a file manager: the files that are only in
/// the source are **added**, the files that are on **both** sides follow the
/// person's own conflict choice, and **nothing on the target is removed**.
///
/// The fixture's server holds `/srv/docs` with two files: `a.txt`, which is
/// on both sides, and `only-remote.txt`, which is only on the target. The
/// source holds `a.txt` and `b.txt`. After the copy the target holds all
/// three — `a.txt` with the source's bytes, `b.txt` new, and
/// `only-remote.txt` exactly as it was.
#[test]
fn a_folder_copied_onto_an_existing_folder_merges_the_two_sets_of_contents() {
    let harness = harness();
    let settings = settings();
    let resolved = resolve(&harness.config);

    // The target: the folder that is there already.
    let target = harness.root.join(SERVED).join("docs");
    std::fs::create_dir_all(&target).expect("the target folder");
    std::fs::write(target.join("a.txt"), b"the old bytes").expect("the old file");
    std::fs::write(target.join("only-remote.txt"), b"the server's own").expect("the server's file");

    // The source: the folder that is copied.
    let source = harness.dir.join("source");
    std::fs::create_dir_all(source.join("sub")).expect("the source folder");
    std::fs::write(source.join("a.txt"), b"the new bytes").expect("the new file");
    std::fs::write(source.join("b.txt"), b"the added file").expect("the added file");
    std::fs::write(source.join("sub").join("c.txt"), b"the nested file").expect("the nested file");

    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let mut runner = TransferRunner::new(&settings, stream).expect("the runner");

    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/docs")),
            local: source,
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        }],
        verify: Verify::Length,
    });

    assert!(
        report.all_done(),
        "the transfer finished: {:?} / {:?}",
        report.files,
        report.notes
    );
    assert_eq!(
        std::fs::read(target.join("a.txt")).expect("the merged file"),
        b"the new bytes".to_vec(),
        "the file that is on both sides is the source's"
    );
    assert_eq!(
        std::fs::read(target.join("b.txt")).expect("the added file"),
        b"the added file".to_vec(),
        "the file that is only in the source is added"
    );
    assert_eq!(
        std::fs::read(target.join("sub").join("c.txt")).expect("the nested file"),
        b"the nested file".to_vec(),
        "the folder below it is made and its file is copied"
    );
    assert_eq!(
        std::fs::read(target.join("only-remote.txt")).expect("the server's file"),
        b"the server's own".to_vec(),
        "nothing on the target is removed"
    );
}

/// The **skip** of the merge leaves the files that are on both sides as
/// they are.
///
/// The **skip** is the person's own conflict choice, and it is the choice
/// the command line makes when the settings' `sftp.copy_mode` says *skip*:
/// the files that are on both sides are left as they are, the files that are
/// only in the source are added, and the run **names** the file it did not
/// copy.
#[test]
fn the_skip_of_the_merge_leaves_the_files_that_are_on_both_sides() {
    let harness = harness();
    let settings = settings();
    let resolved = resolve(&harness.config);

    let target = harness.root.join(SERVED).join("docs");
    std::fs::create_dir_all(&target).expect("the target folder");
    std::fs::write(target.join("a.txt"), b"the old bytes").expect("the old file");

    let source = harness.dir.join("source");
    std::fs::create_dir_all(&source).expect("the source folder");
    std::fs::write(source.join("a.txt"), b"the new bytes").expect("the new file");
    std::fs::write(source.join("b.txt"), b"the added file").expect("the added file");

    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let mut runner = TransferRunner::new(&settings, stream).expect("the runner");

    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/docs")),
            local: source,
            conflict: emuterra_core::transfer::ConflictRule::Skip,
        }],
        verify: Verify::Length,
    });

    assert!(
        report.all_done(),
        "the transfer finished: {:?} / {:?}",
        report.files,
        report.notes
    );
    assert_eq!(
        std::fs::read(target.join("a.txt")).expect("the file that was there"),
        b"the old bytes".to_vec(),
        "the file that is on both sides is left as it is"
    );
    assert_eq!(
        std::fs::read(target.join("b.txt")).expect("the added file"),
        b"the added file".to_vec(),
        "the file that is only in the source is added"
    );
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("a.txt") && note.contains("there already")),
        "the run names the file it did not copy: {:?}",
        report.notes
    );
}

// ---------------------------------------------------------------------------
// The full disk
// ---------------------------------------------------------------------------

/// A refused write on a **full disk** is reported as the disk being full.
///
/// SFTP v3 has no code for "out of space", and OpenSSH's server answers a
/// refused write with the word *"Failure"* and nothing else: the reason is
/// not in the message. The client asks the server how much room is left
/// (`statvfs@openssh.com`) and says so when the disk is the reason.
///
/// The sentence the person reads is the one that matters here: the transfer
/// did **not** claim to have finished, and it says that the server's disk is
/// full.
#[test]
fn a_refused_write_on_a_full_disk_is_reported_as_out_of_space() {
    let harness = harness_with_faults(Faults {
        refused_write_after: Some(0),
        full_disk: true,
        ..Faults::default()
    });
    let settings = settings();
    let resolved = resolve(&harness.config);

    let bytes = content(4096);
    let local = harness.dir.join("up.bin");
    std::fs::write(&local, &bytes).expect("the local file");

    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let mut runner = TransferRunner::new(&settings, stream).expect("the runner");

    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local: local.clone(),
            remote: RemotePath::from_text(&format!("/{SERVED}/data.bin")),
            size: bytes.len() as u64,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    });

    assert!(
        !report.all_done(),
        "the transfer did not claim to have finished: {:?}",
        report.files
    );
    let outcome = format!("{:?}", report.files[0].outcome);
    assert!(
        outcome.contains("out of space") && outcome.contains("remote"),
        "the report says the server's disk is full: {outcome}"
    );
    assert!(
        outcome.contains("paused"),
        "the report says the task was paused and not failed: {outcome}"
    );
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("disk") && note.contains("free")),
        "the run says how much room is left: {:?}",
        report.notes
    );
}

fn make_directory_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).unwrap();
    }
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .unwrap();
        assert!(status.success(), "the junction is created");
    }
}

/// A local symlink or junction directory inside the chosen destination cannot
/// redirect an SFTP tree download outside it; the other files still arrive and
/// the refused entry is reported as a failed file.
#[test]
fn a_local_symlink_directory_cannot_redirect_a_download() {
    let harness = harness();
    let settings = settings();
    let resolved = resolve(&harness.config);

    let served = harness.root.join(SERVED);
    std::fs::create_dir_all(served.join("dir")).expect("the remote folder");
    std::fs::write(served.join("dir").join("file.txt"), b"from the server")
        .expect("the remote file");
    std::fs::write(served.join("keep.txt"), b"kept").expect("the other remote file");

    let destination = harness.dir.join("download-destination");
    let outside = harness.dir.join("outside");
    std::fs::create_dir_all(&destination).expect("the destination");
    std::fs::create_dir_all(&outside).expect("the outside folder");
    make_directory_link(&outside, &destination.join("dir"));

    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let mut runner = TransferRunner::new(&settings, stream).expect("the runner");

    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Download,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}")),
            local: destination.clone(),
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        }],
        verify: Verify::Length,
    });

    assert!(
        !outside.join("file.txt").exists(),
        "nothing is written through the link"
    );
    assert_eq!(
        std::fs::read(destination.join("keep.txt")).expect("the other file arrived"),
        b"kept",
        "the other files of the same tree are still downloaded"
    );
    assert!(
        report.files.iter().any(|file| matches!(
            file.outcome,
            emuterra_core::transfer::Outcome::Failed(ref reason)
                if reason.contains("symbolic link") || reason.contains("reparse point")
        )),
        "the refused entry is a failed file: {:?}",
        report.files
    );
    assert!(
        !report.all_done(),
        "the run does not claim every file was written"
    );
}

/// A local file symlink as the final component of a download is refused, and
/// the file it points at stays untouched.
#[cfg(unix)]
#[test]
fn a_local_symlink_file_cannot_redirect_a_download() {
    let harness = harness();
    let settings = settings();
    let resolved = resolve(&harness.config);

    let served = harness.root.join(SERVED);
    std::fs::write(served.join("file.txt"), b"new bytes").expect("the remote file");
    std::fs::write(served.join("keep.txt"), b"kept").expect("the other remote file");

    let destination = harness.dir.join("download-destination");
    let outside = harness.dir.join("outside");
    std::fs::create_dir_all(&destination).expect("the destination");
    std::fs::create_dir_all(&outside).expect("the outside folder");
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, b"untouched").expect("the victim");
    std::os::unix::fs::symlink(&victim, destination.join("file.txt")).unwrap();

    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    let mut runner = TransferRunner::new(&settings, stream).expect("the runner");

    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Download,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}")),
            local: destination.clone(),
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        }],
        verify: Verify::Length,
    });

    assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
    assert!(
        report.files.iter().any(|file| matches!(
            file.outcome,
            emuterra_core::transfer::Outcome::Failed(ref reason)
                if reason.contains("symbolic link") || reason.contains("reparse point")
        )),
        "the symlink file is a failed file: {:?}",
        report.files
    );
    assert_eq!(
        std::fs::read(destination.join("keep.txt")).expect("the other file arrived"),
        b"kept"
    );
}

/// Opens the SFTP channel of the harness and builds a runner over it.
fn runner_of(
    harness: &Harness,
    settings: &Settings,
) -> TransferRunner<impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static> {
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
    TransferRunner::new(settings, stream).expect("the runner")
}

/// Sets a file's modification time, in seconds since the epoch.
fn touch(path: &Path, seconds: u64) {
    let file = std::fs::File::options()
        .write(true)
        .open(path)
        .expect("the file opens");
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
        .expect("the modification time is set");
}

/// **Replace if newer** on a merged folder: the file whose source is newer is
/// replaced, the one whose source is not newer is left as it is, and the run
/// names the one it left.
#[test]
fn replace_if_newer_replaces_only_the_files_whose_source_is_newer() {
    let harness = harness();
    let settings = settings();
    let target = harness.root.join(SERVED).join("docs");
    std::fs::create_dir_all(&target).expect("the target folder");
    std::fs::write(target.join("newer.txt"), b"old bytes").expect("the old file");
    std::fs::write(target.join("older.txt"), b"keep these").expect("the old file");
    touch(&target.join("newer.txt"), 1_000_000);
    touch(&target.join("older.txt"), 3_000_000);

    let source = harness.dir.join("source");
    std::fs::create_dir_all(&source).expect("the source folder");
    std::fs::write(source.join("newer.txt"), b"fresh bytes").expect("the source");
    std::fs::write(source.join("older.txt"), b"stale bytes").expect("the source");
    touch(&source.join("newer.txt"), 2_000_000);
    touch(&source.join("older.txt"), 2_000_000);

    let mut runner = runner_of(&harness, &settings);
    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/docs")),
            local: source,
            conflict: emuterra_core::transfer::ConflictRule::OverwriteIfNewer,
        }],
        verify: Verify::Length,
    });
    assert!(report.all_done(), "{:?} / {:?}", report.files, report.notes);
    assert_eq!(
        std::fs::read(target.join("newer.txt")).unwrap(),
        b"fresh bytes"
    );
    assert_eq!(
        std::fs::read(target.join("older.txt")).unwrap(),
        b"keep these"
    );
    assert!(
        report.notes.iter().any(|note| note.contains("older.txt")),
        "the run names the file it left: {:?}",
        report.notes
    );
}

/// **Resume**: a shorter destination that starts like the source is
/// continued, not rewritten — the part that was there is **not sent again**.
#[test]
fn resume_continues_a_shorter_remote_destination_with_the_missing_bytes_only() {
    let harness = harness();
    let settings = settings();
    let bytes = content(1_000_000);
    let local = harness.dir.join("big.bin");
    std::fs::write(&local, &bytes).expect("the source");
    // 600_000 bytes are there already: two whole 256 KiB chunks and a bit. The
    // bytes are a marker, not the source's: what the run does not send again
    // is still the marker afterwards, which is how the test sees it.
    let remote_file = harness.root.join(SERVED).join("big.bin");
    std::fs::write(&remote_file, vec![0xAAu8; 600_000]).expect("the partial destination");

    let mut runner = runner_of(&harness, &settings);
    let request = TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local: local.clone(),
            remote: RemotePath::from_text(&format!("/{SERVED}/big.bin")),
            size: bytes.len() as u64,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    };
    let resume: std::collections::BTreeSet<PathBuf> = [local].into_iter().collect();
    let ids = runner.enqueue_resuming(&request, &resume);
    assert_eq!(ids.len(), 1);
    let started = Instant::now();
    while runner.step_one(Instant::now()) {
        assert!(started.elapsed() < Duration::from_secs(60), "the run hangs");
    }
    let views = runner.snapshot();
    assert!(
        matches!(views[0].state, FileState::Done { .. }),
        "{:?} / {:?}",
        views[0].state,
        runner.notes()
    );
    let after = std::fs::read(&remote_file).unwrap();
    assert_eq!(after.len(), bytes.len());
    assert!(
        after[..524_288].iter().all(|byte| *byte == 0xAA),
        "the two whole chunks that were there are kept, not sent again"
    );
    assert_eq!(
        &after[524_288..],
        &bytes[524_288..],
        "the rest is the source's"
    );
    assert!(
        !runner.notes().iter().any(|note| note.contains("replaced")),
        "{:?}",
        runner.notes()
    );
    // The part file the run used is gone.
    let leftovers: Vec<_> = std::fs::read_dir(harness.root.join(SERVED))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("emuterra-part")
        })
        .collect();
    assert!(leftovers.is_empty(), "no part file is left: {leftovers:?}");
}

/// **Resume** of a download: the local destination is continued.
#[test]
fn resume_continues_a_shorter_local_destination() {
    let harness = harness();
    let settings = settings();
    let bytes = content(900_000);
    std::fs::write(harness.root.join(SERVED).join("movie.bin"), &bytes).expect("the source");
    let local = harness.dir.join("movie.bin");
    std::fs::write(&local, &bytes[..524_288]).expect("the partial destination");

    let mut runner = runner_of(&harness, &settings);
    let request = TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Download,
        files: vec![TransferFile {
            local: local.clone(),
            remote: RemotePath::from_text(&format!("/{SERVED}/movie.bin")),
            size: bytes.len() as u64,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    };
    let resume: std::collections::BTreeSet<PathBuf> = [local.clone()].into_iter().collect();
    runner.enqueue_resuming(&request, &resume);
    let started = Instant::now();
    while runner.step_one(Instant::now()) {
        assert!(started.elapsed() < Duration::from_secs(60), "the run hangs");
    }
    assert!(
        matches!(runner.snapshot()[0].state, FileState::Done { .. }),
        "{:?}",
        runner.notes()
    );
    assert_eq!(std::fs::read(&local).unwrap(), bytes);
}

/// **Resume** of a destination that is **not shorter** replaces it, and says so.
#[test]
fn resume_of_a_destination_that_is_not_shorter_replaces_it_and_says_so() {
    let harness = harness();
    let settings = settings();
    let local = harness.dir.join("same.bin");
    std::fs::write(&local, content(300_000)).expect("the source");
    let remote_file = harness.root.join(SERVED).join("same.bin");
    std::fs::write(&remote_file, vec![9u8; 400_000]).expect("the longer destination");

    let mut runner = runner_of(&harness, &settings);
    let request = TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local: local.clone(),
            remote: RemotePath::from_text(&format!("/{SERVED}/same.bin")),
            size: 300_000,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    };
    let resume: std::collections::BTreeSet<PathBuf> = [local].into_iter().collect();
    runner.enqueue_resuming(&request, &resume);
    let started = Instant::now();
    while runner.step_one(Instant::now()) {
        assert!(started.elapsed() < Duration::from_secs(60), "the run hangs");
    }
    assert_eq!(std::fs::read(&remote_file).unwrap(), content(300_000));
    assert!(
        runner
            .notes()
            .iter()
            .any(|note| note.contains("not shorter")),
        "{:?}",
        runner.notes()
    );
}

/// The **speed limit** holds the chunks back: a 1 MiB file at 512 KiB/s takes
/// about a second, and the same file with no limit takes far less.
#[test]
fn the_speed_limit_holds_the_bytes_to_the_rate() {
    let harness = harness();
    let mut limited = settings();
    limited
        .set("transfer.speed_limit_kib", "512")
        .expect("the key is in the schema");
    let local = harness.dir.join("rate.bin");
    std::fs::write(&local, content(1_048_576)).expect("the source");
    let mut runner = runner_of(&harness, &limited);
    let request = TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local,
            remote: RemotePath::from_text(&format!("/{SERVED}/rate.bin")),
            size: 1_048_576,
            mtime: 0,
        }],
        trees: Vec::new(),
        verify: Verify::Length,
    };
    runner.enqueue(&request);
    let started = Instant::now();
    while runner.step_one(Instant::now()) {
        assert!(started.elapsed() < Duration::from_secs(60), "the run hangs");
    }
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(800),
        "held to the rate: {took:?}"
    );
    assert_eq!(
        std::fs::metadata(harness.root.join(SERVED).join("rate.bin"))
            .unwrap()
            .len(),
        1_048_576
    );
    assert_eq!(runner.speed_limit().kib(), 512);
}

#[test]
fn the_copy_mode_setting_names_the_newer_and_resume_rules_of_a_command_line() {
    use emuterra_core::transfer::{conflict_rule, ConflictRule};
    let rule = |mode: &str| {
        let mut settings = Settings::default();
        settings
            .set("sftp.copy_mode", mode)
            .expect("a schema value");
        conflict_rule(&settings)
    };
    assert_eq!(rule("newer"), ConflictRule::OverwriteIfNewer);
    assert_eq!(rule("resume"), ConflictRule::Resume);
    assert_eq!(rule("skip"), ConflictRule::Skip);
    assert_eq!(rule("overwrite"), ConflictRule::Overwrite);
}

/// A link on the server is left out of the copy and named, and `--delete`
/// leaves what the destination holds at its path.
#[test]
fn delete_leaves_what_a_server_holds_as_a_link() {
    let harness = harness();
    let settings = settings();
    let runner =
        TransferRunner::new(&settings, open_stream(&harness, &settings)).expect("the runner");
    runner
        .shared_runtime()
        .block_on(runner.sftp_client().symlink(
            &RemotePath::from_text("/elsewhere"),
            &RemotePath::from_text(&format!("/{SERVED}/data")),
        ))
        .expect("the link is made");

    let destination = harness.dir.join("destination");
    std::fs::create_dir_all(destination.join("data")).expect("the folder");
    std::fs::write(destination.join("data").join("own.txt"), b"own").expect("the file");

    let mut sync = Sync::new(ChecksumAlgo::Blake3).with_runner(runner);
    let report = sync
        .run(
            &Folder::Remote(RemotePath::from_text(&format!("/{SERVED}"))),
            &Folder::Local(destination.clone()),
            &SyncOptions {
                delete: true,
                ..SyncOptions::default()
            },
        )
        .expect("the sync runs");

    assert!(
        destination.join("data").join("own.txt").exists(),
        "{report:?}"
    );
    assert_eq!(report.skipped_links, vec!["data".to_string()]);
}

/// An SFTP channel to the fixture's server.
fn open_stream(harness: &Harness, settings: &Settings) -> emuterra_core::transfer::SftpStream {
    let resolved = resolve(&harness.config);
    emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        settings,
    )
    .expect("the SFTP channel opens")
}

/// A folder that cannot be listed while the guard lives.
struct Unlistable {
    #[cfg(windows)]
    _held: std::fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Unlistable {
    fn new(path: &Path) -> Unlistable {
        std::fs::create_dir_all(path).expect("the folder");
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Held open and shared with nobody: listing it is refused.
            let held = std::fs::File::options()
                .read(true)
                .share_mode(0)
                .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
                .open(path)
                .expect("the folder is held");
            Unlistable { _held: held }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000))
                .expect("the mode");
            Unlistable {
                path: path.to_path_buf(),
            }
        }
    }
}

#[cfg(unix)]
impl Drop for Unlistable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o755));
    }
}

/// Copies a tree holding `a.txt` over a destination that holds an older
/// `a.txt` beside a folder that cannot be listed, keeping what is there.
fn skip_over_an_unlistable_destination(direction: Direction) {
    let harness = harness();
    let settings = settings();
    let remote = harness.root.join(SERVED).join("docs");
    let local = harness.dir.join("local");
    let (source, destination) = match direction {
        Direction::Upload => (&local, &remote),
        Direction::Download => (&remote, &local),
    };
    std::fs::create_dir_all(source).expect("the source");
    std::fs::create_dir_all(destination).expect("the destination");
    std::fs::write(source.join("a.txt"), b"the new bytes").expect("the new file");
    std::fs::write(destination.join("a.txt"), b"the old bytes").expect("the old file");
    let _locked = Unlistable::new(&destination.join("locked"));

    let mut runner = runner_of(&harness, &settings);
    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/docs")),
            local: local.clone(),
            conflict: emuterra_core::transfer::ConflictRule::Skip,
        }],
        verify: Verify::Length,
    });

    assert_eq!(
        std::fs::read(destination.join("a.txt")).expect("the file that was there"),
        b"the old bytes".to_vec(),
        "{:?}",
        report.notes
    );
    assert!(!report.all_done(), "a refused folder is a failed transfer");
    assert_eq!(
        report.refused_trees.len(),
        1,
        "the run says which folder: {:?}",
        report.refused_trees
    );
    assert!(!report.refused_trees[0].reason.is_empty());
}

#[test]
fn a_download_that_skips_is_refused_when_the_destination_cannot_be_walked() {
    skip_over_an_unlistable_destination(Direction::Download);
}

#[test]
fn an_upload_that_skips_is_refused_when_the_destination_cannot_be_walked() {
    skip_over_an_unlistable_destination(Direction::Upload);
}

/// Stepping a queue of many files does not build a view of every task on
/// every step: the journal's record is built when a write is due, and the
/// progress needs none.
#[test]
fn stepping_a_queue_builds_few_task_views() {
    const FILES: u64 = 200;
    let harness = harness();
    let settings = settings();
    let source = harness.dir.join("source");
    std::fs::create_dir_all(&source).expect("the source");
    for index in 0..FILES {
        std::fs::write(source.join(format!("{index}.bin")), b"bytes").expect("a file");
    }
    let mut runner = runner_of(&harness, &settings).with_journal(&harness.dir.join("journal.json"));
    runner.set_progress(Box::new(|_| {}));
    let ids = runner.enqueue(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/many")),
            local: source,
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        }],
        verify: Verify::Length,
    });
    assert_eq!(ids.len() as u64, FILES);

    let before = runner.views_built();
    let mut steps = 0u64;
    while runner.step_one(std::time::Instant::now()) {
        steps += 1;
    }
    let built = runner.views_built() - before;

    assert!(
        built <= steps * FILES / 10,
        "{built} views built in {steps} steps over {FILES} files"
    );
}

/// A folder that has been made or seen is not asked about again: uploading a
/// tree of folders costs a few requests per folder, however deep its root is.
#[test]
fn a_tree_of_folders_is_made_without_asking_about_every_parent_again() {
    const FOLDERS: usize = 40;
    let harness = harness();
    let settings = settings();
    let source = harness.dir.join("source");
    for index in 0..FOLDERS {
        std::fs::create_dir_all(source.join(format!("folder-{index}"))).expect("a folder");
    }
    let mut runner = runner_of(&harness, &settings);
    let requests = || {
        harness.counted.lock().expect("the counters")[0]
            .requests
            .load(std::sync::atomic::Ordering::SeqCst)
    };
    let before = requests();

    runner.enqueue(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction: Direction::Upload,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/a/b/c")),
            local: source,
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        }],
        verify: Verify::Length,
    });

    let asked = requests() - before;
    assert!(harness.root.join(SERVED).join("a/b/c/folder-7").is_dir());
    assert!(
        asked <= 2 * FOLDERS + 16,
        "{asked} requests to make {FOLDERS} folders"
    );
}

/// Copies a tree with a subfolder that cannot be read: the rest arrives, and
/// the run is a failure that names the subfolder.
fn an_unreadable_subfolder_fails_the_copy(direction: Direction) {
    let harness = harness();
    let settings = settings();
    let remote = harness.root.join(SERVED).join("docs");
    let local = harness.dir.join("local");
    let (source, destination) = match direction {
        Direction::Upload => (&local, &remote),
        Direction::Download => (&remote, &local),
    };
    std::fs::create_dir_all(source).expect("the source");
    std::fs::write(source.join("a.txt"), b"readable").expect("a file");
    let _locked = Unlistable::new(&source.join("locked"));

    let mut runner = runner_of(&harness, &settings);
    let report = runner.run(&TransferRequest {
        session: ALIAS.to_string(),
        target: "root@192.0.2.10:22".to_string(),
        direction,
        files: Vec::new(),
        trees: vec![emuterra_core::transfer::TransferTree {
            remote: RemotePath::from_text(&format!("/{SERVED}/docs")),
            local: local.clone(),
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        }],
        verify: Verify::Length,
    });

    assert_eq!(
        std::fs::read(destination.join("a.txt")).expect("the readable part"),
        b"readable".to_vec(),
        "{:?}",
        report.notes
    );
    assert!(!report.all_done(), "an incomplete copy is a failure");
    assert!(
        report
            .refused_trees
            .iter()
            .any(|tree| tree.reason.contains("locked")),
        "{:?}",
        report.refused_trees
    );
}

#[test]
fn a_download_of_a_tree_with_an_unreadable_subfolder_fails() {
    an_unreadable_subfolder_fails_the_copy(Direction::Download);
}

#[test]
fn an_upload_of_a_tree_with_an_unreadable_subfolder_fails() {
    an_unreadable_subfolder_fails_the_copy(Direction::Upload);
}
