//! The SFTP backend and the transfer engine, as tests.
//!
//! Everything here runs over `tokio::io::duplex` against the crate's own
//! in-process server — **no SSH, no host, no network** — and the faults are
//! the server's switches: a refused rename, a refused offset write, a full
//! disk, a dropped stream, a refused `setstat`.
//!
//! `a_hundred_files_upload_and_download_byte_identical`,
//! `a_dropped_stream_leaves_the_target_untouched`,
//! `a_cancelled_upload_leaves_no_part_file_behind`,
//! `a_server_without_rename_falls_back_without_loss`,
//! `a_refused_offset_write_switches_to_append`, `enospc_pauses_with_the_reason`,
//! `a_non_utf8_name_survives_list_download_and_upload`,
//! `a_name_windows_cannot_hold_is_refused_with_the_reason`,
//! `a_directory_symlink_is_skipped_with_a_reason` and
//! `attributes_are_kept_when_asked_and_ownership_never_fails_the_transfer`.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_sshfs::backend::{
    local_name_problem, local_os_name, replace_local, walk_tree, Direction, EntryFacts, EntryKind,
    Flusher, NameTarget, OsRenamer, Planned, Renamer, SftpBackend, SyncToDisk, TransferSpec,
    WriteMode,
};
use emuterra_sshfs::client::SftpError;
use emuterra_sshfs::test_server::{Faults, Stats, TestServer};
use emuterra_sshfs::{BackendError, RemotePath, StatusCode, TreeLister};
use emuterra_transfer::{Action, Backend, Engine, Event, FileState, FileTask, Side, TaskId};
use tempfile::TempDir;
use tokio::io::DuplexStream;

/// The size of the in-memory channel the two ends talk over.
const CHANNEL: usize = 256 * 1024;

/// The backend, the server and the directory the server serves.
struct Harness {
    /// The backend under test.
    backend: SftpBackend<DuplexStream>,
    /// The directory the server serves.
    root: TempDir,
    /// What the server counted.
    stats: Arc<Stats>,
}

/// The settings of a test.
///
/// The adaptive controller is **off**, so the run is deterministic: the
/// controller's decisions depend on measurements, and a test that measures
/// the order of the work must not also measure the controller. The chunk size
/// is small, so a file is cut into several chunks and every chunk is written
/// in the pieces the server's own limit allows.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.chunk_size_kb", "256")
        .expect("the key is in the schema");
    settings
        .set("transfer.small_file_kb", "1")
        .expect("the key is in the schema");
    settings
}

/// The settings of a test, with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = settings();
    settings.set(key, value).expect("the key is in the schema");
    settings
}

/// A backend, a server and the directory the server serves.
fn make_harness(settings: &Settings, faults: Faults) -> Harness {
    let root = tempfile::tempdir().expect("a temporary directory");
    // The served root holds a **directory**: the server does **not** create
    // the parents of a file (OpenSSH's own `sftp-server` does not either),
    // and a test that leans on a server which does is a test that hides the
    // defect the product has to answer for.
    fs::create_dir_all(root.path().join("srv")).expect("the served directory");
    let mut backend = SftpBackend::new(settings).expect("the runtime is built");
    let (client_side, server_side) = tokio::io::duplex(CHANNEL);
    let server = TestServer::new(root.path(), faults);
    let stats = server.stats();
    backend.runtime().spawn(server.serve(server_side));
    backend
        .add_channel(client_side)
        .expect("the handshake works");
    Harness {
        backend,
        root,
        stats,
    }
}

/// The engine's task of a transfer, as the engine sees it.
fn file_task(spec: &TransferSpec) -> FileTask {
    let (source, destination, source_side, destination_side) = match spec.direction {
        Direction::Upload => (
            spec.local_display.clone(),
            spec.remote_display.clone(),
            Side::Local,
            Side::Remote,
        ),
        Direction::Download => (
            spec.remote_display.clone(),
            spec.local_display.clone(),
            Side::Remote,
            Side::Local,
        ),
    };
    FileTask::new(source, destination, spec.size)
        .with_sides(source_side, destination_side)
        .with_mtime(spec.mtime)
}

/// Puts a file into the queue and tells the backend about it.
fn enqueue(
    engine: &mut Engine,
    backend: &mut SftpBackend<DuplexStream>,
    spec: TransferSpec,
) -> TaskId {
    let task = file_task(&spec);
    let id = engine.enqueue(task);
    backend.register(id, spec);
    id
}

#[test]
fn the_backend_pipelines_upload_and_download_requests() {
    let mut settings = settings_with("transfer.chunk_size_kb", "1024");
    settings
        .set("transfer.pipeline_depth", "16")
        .expect("the key is in the schema");
    let mut harness = make_harness(
        &settings,
        Faults {
            hold_replies: true,
            ..Faults::default()
        },
    );
    let local = harness.root.path().join("local.bin");
    let bytes = content(31, 4 * 1024 * 1024);
    fs::write(&local, &bytes).expect("the local file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        &local,
        RemotePath::from_text("/srv/pipeline.bin"),
        bytes.len() as u64,
        0,
    );
    enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);
    assert!(
        harness.stats.max_outstanding() > 1,
        "the product upload should keep multiple SFTP writes outstanding"
    );
    assert_eq!(
        fs::read(harness.root.path().join("srv/pipeline.bin")).expect("uploaded bytes"),
        bytes
    );

    harness.stats.max_outstanding.store(0, Ordering::SeqCst);
    let destination = harness.root.path().join("downloaded.bin");
    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::download(
        RemotePath::from_text("/srv/pipeline.bin"),
        &destination,
        bytes.len() as u64,
        0,
    );
    enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);
    assert!(
        harness.stats.max_outstanding() > 1,
        "the product download should keep multiple SFTP reads outstanding"
    );
    assert_eq!(fs::read(destination).expect("downloaded bytes"), bytes);
}

/// Performs the actions and answers the events they cause.
///
/// The driver is the other half of the sans-IO arrangement: it asks the
/// engine what to do, performs the actions and feeds the answers back. The
/// clock is **synthetic** — the engine never reads a clock, so a backoff is
/// waited out by moving the time and not by sleeping.
fn drive(
    engine: &mut Engine,
    backend: &mut SftpBackend<DuplexStream>,
    limit: Option<usize>,
) -> usize {
    let mut pending: VecDeque<Action> = VecDeque::new();
    let mut now = Instant::now();
    let mut actions = 0usize;
    let mut rounds = 0usize;
    loop {
        rounds += 1;
        assert!(
            rounds <= 100_000,
            "the engine did not settle in {rounds} rounds: a driver that waits for ever is a \
             hung test, not a slow one"
        );
        pending.extend(engine.handle(Event::Tick, now));
        while let Some(action) = pending.pop_front() {
            actions += 1;
            let events = backend.perform(action, now);
            now += Duration::from_millis(1);
            for event in events {
                pending.extend(engine.handle(event, now));
            }
            if let Some(limit) = limit {
                if actions >= limit {
                    return actions;
                }
            }
        }
        if engine.is_idle() {
            return actions;
        }
        if pending.is_empty() {
            // Nothing is happening: let the backoff of a waiting chunk pass.
            now += Duration::from_millis(50);
        }
    }
}

/// The names of the files the server holds under a directory.
fn server_names(root: &std::path::Path, directory: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let Ok(entries) = fs::read_dir(root.join(directory)) else {
        return names;
    };
    for entry in entries.flatten() {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    names
}

/// The bytes of a file of the given size — a pattern, so the content of a
/// megabyte costs the test nothing.
fn content(seed: u32, size: usize) -> Vec<u8> {
    (0..size)
        .map(|index| ((seed * 7 + index as u32) % 251) as u8)
        .collect()
}

// ---------------------------------------------------------------------------
// The hundred files
// ---------------------------------------------------------------------------

/// A hundred files go up and come back, byte for byte.
#[test]
fn a_hundred_files_upload_and_download_byte_identical() {
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    let local = harness.root.path().join("local");
    fs::create_dir_all(&local).expect("the local directory");

    let mut contents: Vec<(String, Vec<u8>)> = Vec::new();
    let mut engine = Engine::new(&settings);
    for index in 0..100u32 {
        let name = format!("file-{index:03}.bin");
        let bytes = content(index, 4096);
        fs::write(local.join(&name), &bytes).expect("the file is written");
        let spec = TransferSpec::upload(
            local.join(&name),
            RemotePath::from_text(format!("/srv/{name}").as_str()),
            bytes.len() as u64,
            0,
        );
        enqueue(&mut engine, &mut harness.backend, spec);
        contents.push((name, bytes));
    }
    drive(&mut engine, &mut harness.backend, None);

    for view in engine.snapshot() {
        assert!(
            matches!(view.state, FileState::Done { .. }),
            "every file is done: {:?}",
            view.state
        );
    }
    for (name, bytes) in &contents {
        let on_server = fs::read(harness.root.path().join("srv").join(name))
            .expect("the file is on the server");
        assert_eq!(&on_server, bytes, "{name} is byte for byte the same");
    }

    // And back down again.
    let back = harness.root.path().join("back");
    fs::create_dir_all(&back).expect("the directory");
    let mut engine = Engine::new(&settings);
    for (name, bytes) in &contents {
        let spec = TransferSpec::download(
            RemotePath::from_text(format!("/srv/{name}").as_str()),
            back.join(name),
            bytes.len() as u64,
            0,
        );
        enqueue(&mut engine, &mut harness.backend, spec);
    }
    drive(&mut engine, &mut harness.backend, None);

    for view in engine.snapshot() {
        assert!(
            matches!(view.state, FileState::Done { .. }),
            "every file is downloaded: {:?}",
            view.state
        );
    }
    for (name, bytes) in &contents {
        let local_copy = fs::read(back.join(name)).expect("the file is here");
        assert_eq!(&local_copy, bytes, "{name} is byte for byte the same");
    }
}

// ---------------------------------------------------------------------------
// The dropped stream
// ---------------------------------------------------------------------------

/// A dropped stream leaves the destination exactly as it was.
///
/// The stream is measured before it dies, so it dies **during** the
/// transfer: a fault that killed it during the handshake would prove nothing
/// about the part file.
#[test]
fn a_dropped_stream_leaves_the_target_untouched() {
    let settings = settings();
    // The handshake's own size, measured with a server that does not die.
    let handshake = {
        let probe = make_harness(&settings, Faults::default());
        probe.stats.bytes_written.load(Ordering::SeqCst) as u64
    };
    let faults = Faults {
        drop_after: Some(handshake + 450),
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    // The destination that is there already.
    fs::create_dir_all(harness.root.path().join("srv")).expect("the directory");
    fs::write(harness.root.path().join("srv/data.log"), b"original").expect("the file");
    let local = harness.root.path().join("data.log");
    let bytes = content(3, 2 * 1024 * 1024);
    fs::write(&local, &bytes).expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        &local,
        RemotePath::from_text("/srv/data.log"),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        !matches!(view.state, FileState::Done { .. }),
        "the transfer did not finish: {:?}",
        view.state
    );
    assert!(
        harness.stats.dropped.load(Ordering::SeqCst),
        "the server dropped the stream on purpose"
    );
    // The bytes that got through went to the **part file**, and the
    // destination was never written to.
    let names = server_names(harness.root.path(), "srv");
    assert!(
        names.iter().any(|name| name.contains("emuterra-part")),
        "the bytes went to the part file: {names:?}"
    );
    let target = fs::read(harness.root.path().join("srv/data.log")).expect("the file");
    assert_eq!(
        target, b"original",
        "the destination is exactly as it was: the bytes went to the part file"
    );
}

// ---------------------------------------------------------------------------
// The cancelled transfer
// ---------------------------------------------------------------------------

/// A cancelled upload leaves no part file behind.
///
/// The part file is the transfer's own debris, and a transfer that was
/// cancelled is not one that may leave debris on the server.
#[test]
fn a_cancelled_upload_leaves_no_part_file_behind() {
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    let local = harness.root.path().join("data.bin");
    fs::write(&local, content(1, 8192)).expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(&local, RemotePath::from_text("/srv/data.bin"), 8192, 0);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    // The stat, the read and the write: the part file is there now.
    drive(&mut engine, &mut harness.backend, Some(3));
    // The part file's name is the **engine's own**: the name carries the
    // transfer's id and not the run's number, and the test asks the engine
    // for the path it will write to rather than writing a name out by hand.
    let part_name = engine
        .write_path(id)
        .expect("the task is in the engine")
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let names = server_names(harness.root.path(), "srv");
    assert!(
        names.iter().any(|name| name.contains("emuterra-part")),
        "the part file is on the server while the transfer runs: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == &part_name),
        "the part file is named the way the engine names it: {names:?} and the name is \
         {part_name}"
    );

    assert!(engine.cancel(id), "the task is cancelled");
    drive(&mut engine, &mut harness.backend, None);

    let names = server_names(harness.root.path(), "srv");
    assert!(
        !names.iter().any(|name| name.contains("emuterra-part")),
        "the part file is gone: {names:?}"
    );
    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Cancelled),
        "the task is cancelled: {:?}",
        view.state
    );
}

// ---------------------------------------------------------------------------
// The code decides
// ---------------------------------------------------------------------------

/// A rename over an existing target is refused **by the code**.
///
/// The v3 `RENAME` refuses an existing target with the status code **9**
/// (`SSH_FX_FILE_ALREADY_EXISTS`) and the message *"rename"* — the one word
/// OpenSSH's own server sends. The sentence does not mention existence, and
/// a client that read the **English** instead of the **code** would not know
/// what the refusal meant: it would fall through to a **direct write** and
/// leave a **partial** file where the old one had been.
///
/// The claim is made twice: on the refusal itself — the code is **9** and
/// the message is one word — and on what the backend **did** with it: the
/// destination was moved **aside** and the part file was renamed over it,
/// and the bytes were **not** copied over it.
#[test]
fn a_rename_over_an_existing_target_is_refused_by_the_code() {
    let settings = settings();
    let faults = Faults {
        // The v3 `RENAME` is the only rename there is.
        no_posix_rename: true,
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    // Two files: the rename is refused because its **target** is there.
    fs::write(harness.root.path().join("srv/data.bin"), b"the old content").expect("the source");
    fs::write(harness.root.path().join("srv/other.bin"), b"the target").expect("the target");
    let client = harness.backend.client(0);
    let error = harness
        .backend
        .runtime()
        .block_on(client.rename(
            &RemotePath::from_text("/srv/data.bin"),
            &RemotePath::from_text("/srv/other.bin"),
        ))
        .expect_err("the rename over an existing target is refused");
    match error {
        SftpError::Status { code, message } => {
            assert_eq!(
                code,
                StatusCode::FileAlreadyExists,
                "the code is the protocol's own: the sentence is not evidence"
            );
            assert_eq!(
                message, "rename",
                "the message is the one word OpenSSH's own server sends — and it does not say \
                 \"exist\", which is why the code is the evidence"
            );
        }
        other => panic!("the error is the server's refusal: {other:?}"),
    }

    // And now the backend's answer to the same refusal.
    let local = harness.root.path().join("local");
    fs::create_dir_all(&local).expect("the local directory");
    let bytes = content(7, 4096);
    fs::write(local.join("data.bin"), &bytes).expect("the file");
    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        local.join("data.bin"),
        RemotePath::from_text("/srv/other.bin"),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    let notes = harness.backend.notes();
    assert!(
        notes.iter().any(|note| note.contains("moved aside")),
        "the destination was moved aside and the part file was renamed over it: the code said \
         the target was there: {notes:?}"
    );
    assert!(
        !notes
            .iter()
            .any(|note| note.contains("copied over the destination")),
        "the bytes were not copied over the destination: a direct write leaves a partial file \
         where the old one was: {notes:?}"
    );
    let on_server = fs::read(harness.root.path().join("srv/other.bin")).expect("the file");
    assert_eq!(
        on_server, bytes,
        "the destination holds the bytes that were sent"
    );
}

/// A refusal that **merely mentions** existence does not delete the
/// destination.
///
/// The server refuses the v3 `RENAME` with the message *"the parent
/// directory does not exist"* and with the code `Failure` — a sentence that
/// contains *"exist"* and a code that says **nothing** about the target
/// being there.
///
/// The client that read the **English** took the destination for a file that
/// was already there, **removed** it, and then renamed again — and the
/// rename was refused as well, so the good file was gone and the transfer
/// had failed.
///
/// The claim is made on what the server was asked to **delete**: the
/// destination is never removed, and the transfer ends with the bytes in
/// place.
#[test]
fn a_refusal_that_merely_mentions_existence_does_not_delete_the_destination() {
    let settings = settings();
    let faults = Faults {
        // The v3 `RENAME` is the only rename there is.
        no_posix_rename: true,
        rename_refusal_mentions_existence: true,
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    // The destination is there, with the old content.
    fs::write(harness.root.path().join("srv/data.bin"), b"the old content")
        .expect("the destination");

    let local = harness.root.path().join("local");
    fs::create_dir_all(&local).expect("the local directory");
    let bytes = content(9, 4096);
    fs::write(local.join("data.bin"), &bytes).expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        local.join("data.bin"),
        RemotePath::from_text("/srv/data.bin"),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let removed = harness.stats.removed();
    assert!(
        !removed.iter().any(|path| path == "/srv/data.bin"),
        "the destination was never removed: the code of the refusal says nothing about the \
         target being there, and the server's sentence is not evidence: {removed:?}"
    );
    assert!(
        harness.root.path().join("srv/data.bin").exists(),
        "the destination is still there: it was rewritten and not deleted"
    );
    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    let on_server = fs::read(harness.root.path().join("srv/data.bin")).expect("the file");
    assert_eq!(
        on_server, bytes,
        "the destination holds the bytes that were sent"
    );
}

/// A failed local replace leaves the **old file** and the **new bytes**.
///
/// The part file is the half that is easy to lose: the engine asks for a
/// cleanup when a task fails, and a cleanup that throws the part file away
/// leaves nothing at all — the old file is at the destination and the new
/// bytes are gone.
///
/// The rename is made to fail through the backend's own **seam**, because a
/// failure cannot be arranged on a machine whose filesystem does the rename
/// over an existing file in one step (on Linux it simply works).
#[test]
fn a_failed_local_replace_leaves_the_old_file_and_the_new_bytes() {
    // The retry is **off**: the failure is final, and the claim is about
    // what a failed replace leaves behind — the old file at the
    // destination and the new bytes in the part file.
    let settings = settings_with("transfer.retry.max_attempts", "0");
    let mut harness = make_harness(&settings, Faults::default());
    harness
        .backend
        .set_renamer(Arc::new(FailingRenamer::default()) as Arc<dyn Renamer>);

    // The file is on the server, and the destination is here with the old
    // content.
    let bytes = content(11, 4096);
    fs::write(harness.root.path().join("srv/data.bin"), &bytes).expect("the file");
    let back = harness.root.path().join("back");
    fs::create_dir_all(&back).expect("the directory");
    let destination = back.join("data.bin");
    fs::write(&destination, b"the old content").expect("the destination");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::download(
        RemotePath::from_text("/srv/data.bin"),
        &destination,
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Failed { .. }),
        "the task failed: the rename of the part file over the destination was refused: {:?}",
        view.state
    );
    assert_eq!(
        fs::read(&destination).expect("the destination is there"),
        b"the old content",
        "the old content is still at the destination: it was moved aside and put back"
    );
    let part = engine.write_path(id).expect("the task is in the engine");
    assert!(
        Path::new(&part).exists(),
        "the part file is still there: it holds the new bytes, and the cleanup kept it"
    );
    assert_eq!(
        fs::read(&part).expect("the part file is there"),
        bytes,
        "the part file holds the bytes that could not be put in place"
    );
    assert!(
        harness
            .backend
            .notes()
            .iter()
            .any(|note| note.contains("the part file was kept")),
        "the kept part file is recorded: {:?}",
        harness.backend.notes()
    );
}

// ---------------------------------------------------------------------------
// The server without a rename
// ---------------------------------------------------------------------------

/// A server without a rename falls back without loss.
///
/// The server refuses the v3 `RENAME` and does not offer
/// `posix-rename@openssh.com`, so the backend copies the bytes over the
/// destination instead. The **bytes are not lost** and the fallback is
/// **logged**.
#[test]
fn a_server_without_rename_falls_back_without_loss() {
    let settings = settings();
    let faults = Faults {
        no_rename: true,
        no_posix_rename: true,
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    let local = harness.root.path().join("data.bin");
    let bytes = content(5, 4096);
    fs::write(&local, &bytes).expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        &local,
        RemotePath::from_text("/srv/data.bin"),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    let on_server = fs::read(harness.root.path().join("srv/data.bin")).expect("the file");
    assert_eq!(
        on_server, bytes,
        "the bytes are the same: the fallback loses nothing"
    );
    assert!(
        harness
            .backend
            .notes()
            .iter()
            .any(|note| note.contains("rename")),
        "the fallback is logged: {:?}",
        harness.backend.notes()
    );
}

/// The same fallback on a server that also lacks `copy-data`: the bytes
/// go through the client.
///
/// The server refuses the v3 `RENAME` and does not offer
/// `posix-rename@openssh.com`, so the backend copies the bytes over the
/// destination instead. The **bytes are not lost** and the fallback is
/// **logged**.
#[test]
fn a_server_without_rename_or_copy_data_falls_back_through_the_client() {
    let settings = settings();
    let faults = Faults {
        no_rename: true,
        no_posix_rename: true,
        no_copy_data: true,
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    let local = harness.root.path().join("data.bin");
    let bytes = content(5, 4096);
    fs::write(&local, &bytes).expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        &local,
        RemotePath::from_text("/srv/data.bin"),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    let on_server = fs::read(harness.root.path().join("srv/data.bin")).expect("the file");
    assert_eq!(
        on_server, bytes,
        "the bytes are the same: the fallback loses nothing"
    );
    assert!(
        harness
            .backend
            .notes()
            .iter()
            .any(|note| note.contains("rename")),
        "the fallback is logged: {:?}",
        harness.backend.notes()
    );
}

// ---------------------------------------------------------------------------
// The refused offset write
// ---------------------------------------------------------------------------

/// A refused offset write switches that file to an append stream.
///
/// The engine writes its chunks in the order it read them, so the refusal is
/// provoked the way a **chunk-parallel** upload provokes it: a write that is
/// not at the end of the file. The answer is an append stream — the bytes go
/// to the end of the file — and the answer is recorded.
#[test]
fn a_refused_offset_write_switches_to_append() {
    let settings = settings();
    let faults = Faults {
        refuse_offset_write: true,
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    let local = harness.root.path().join("data.bin");
    fs::write(&local, b"0123456789").expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(&local, RemotePath::from_text("/srv/data.bin"), 10, 0);
    let local_display = spec.local_display.clone();
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    let now = Instant::now();

    // The first chunk, at the beginning of the file.
    let events = harness.backend.perform(
        Action::Read {
            task: id,
            chunk: 0,
            offset: 0,
            len: 5,
            channel: 0,
            source: local_display.clone(),
        },
        now,
    );
    assert!(
        matches!(events.first(), Some(Event::ChunkRead { .. })),
        "the chunk is read: {events:?}"
    );
    let events = harness.backend.perform(
        Action::Write {
            task: id,
            chunk: 0,
            offset: 0,
            len: 5,
            channel: 0,
            path: "/srv/data.bin".to_string(),
            resumed: false,
        },
        now,
    );
    assert!(
        matches!(events.first(), Some(Event::ChunkWritten { .. })),
        "the first write is at the end of the file and is allowed: {events:?}"
    );

    // The second chunk, at an offset the server refuses.
    let events = harness.backend.perform(
        Action::Read {
            task: id,
            chunk: 1,
            offset: 5,
            len: 5,
            channel: 0,
            source: local_display.clone(),
        },
        now,
    );
    assert!(
        matches!(events.first(), Some(Event::ChunkRead { .. })),
        "the chunk is read: {events:?}"
    );
    let events = harness.backend.perform(
        Action::Write {
            task: id,
            chunk: 1,
            offset: 3,
            len: 5,
            channel: 0,
            path: "/srv/data.bin".to_string(),
            resumed: false,
        },
        now,
    );
    assert!(
        matches!(events.first(), Some(Event::ChunkWritten { .. })),
        "the refused write is answered by an append stream: {events:?}"
    );
    assert_eq!(
        harness.backend.write_mode(id),
        Some(WriteMode::Append),
        "the file is an append stream now"
    );
    let on_server = fs::read(harness.root.path().join("srv/data.bin")).expect("the file");
    assert_eq!(
        on_server, b"01256789",
        "the file is cut back to the refused offset (3) and the whole chunk is re-sent: nothing is inferred from the size"
    );
    assert!(
        harness
            .backend
            .notes()
            .iter()
            .any(|note| note.contains("append")),
        "the switch is logged: {:?}",
        harness.backend.notes()
    );
}

// ---------------------------------------------------------------------------
// The full disk
// ---------------------------------------------------------------------------

/// A full disk pauses every task on that side, with the reason.
///
/// `ENOSPC` → pause + a message. The pause is the **engine's** work, and the
/// backend's work is to tell "the disk is full" from "the write failed" —
/// SFTP v3 has no code for it, so the server's own sentence is the signal.
#[test]
fn enospc_pauses_with_the_reason() {
    let settings = settings();
    let faults = Faults {
        enospc_after: Some(0),
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);

    let mut engine = Engine::new(&settings);
    let mut ids = Vec::new();
    for index in 0..2u32 {
        let local = harness.root.path().join(format!("data-{index}.bin"));
        fs::write(&local, content(index, 8192)).expect("the file");
        let spec = TransferSpec::upload(
            &local,
            RemotePath::from_text(format!("/srv/data-{index}.bin").as_str()),
            8192,
            0,
        );
        ids.push(enqueue(&mut engine, &mut harness.backend, spec));
    }
    drive(&mut engine, &mut harness.backend, None);

    for id in ids {
        let view = engine.task(id).expect("the task is there");
        match view.state {
            FileState::Paused { reason, .. } => assert!(
                reason.contains("out of space") && reason.contains("remote"),
                "the reason says what happened: {reason}"
            ),
            other => panic!("the task is paused: {other:?}"),
        }
    }
}

// ---------------------------------------------------------------------------
// The name that is not UTF-8
// ---------------------------------------------------------------------------

/// A name that is not UTF-8 survives a listing, a download and an upload.
///
/// A name is **bytes**: the listing shows the bytes, the download writes the
/// bytes into the name, and the upload sends the bytes back unchanged. A
/// name that this machine cannot hold is refused with the reason — that is
/// the other half of the rule, and it has its own test.
///
/// The test is skipped on Windows: a name that is not valid UTF-8 cannot
/// exist there, and a test that cannot run is **skipped with a reason**, not
/// quietly passed.
#[test]
fn a_non_utf8_name_survives_list_download_and_upload() {
    if cfg!(windows) {
        eprintln!(
            "skipped: a name that is not valid UTF-8 cannot exist on Windows, so the round \
             trip cannot be arranged there"
        );
        return;
    }
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    let mut name: Vec<u8> = b"caf".to_vec();
    name.push(0xFF);
    name.extend_from_slice(b"-1.bin");

    // The file on the server, under a name that is not text.
    let served = harness.root.path().join("srv");
    fs::create_dir_all(&served).expect("the directory");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = served.join(std::ffi::OsStr::from_bytes(&name));
        fs::write(&path, b"the bytes").expect("the file is written");
    }

    // The listing shows the bytes.
    let planned = harness
        .backend
        .plan_directory(&RemotePath::from_text("/srv"))
        .expect("the listing works");
    assert_eq!(
        planned.len(),
        1,
        "the directory holds one entry: {planned:?}"
    );
    match &planned[0] {
        Planned::File { name: listed, .. } => assert_eq!(
            listed.as_bytes(),
            name.as_slice(),
            "the listing holds the bytes of the name"
        ),
        other => panic!("the entry is a file: {other:?}"),
    }

    // The download writes the bytes into the name.
    let local_dir = harness.root.path().join("local");
    fs::create_dir_all(&local_dir).expect("the directory");
    let local_name = local_os_name(&name).expect("this machine holds the name");
    let local = local_dir.join(&local_name);
    let remote = RemotePath::new({
        let mut bytes = b"/srv/".to_vec();
        bytes.extend_from_slice(&name);
        bytes
    });
    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::download(remote.clone(), &local, 9, 0);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);
    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the file is downloaded: {:?}",
        view.state
    );
    assert_eq!(
        fs::read(&local).expect("the file is here"),
        b"the bytes",
        "the bytes came down"
    );

    // And the upload sends the same bytes back.
    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(&local, remote, 9, 0);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);
    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the file is uploaded: {:?}",
        view.state
    );
    let on_server = fs::read(served.join(&local_name)).expect("the file is on the server");
    assert_eq!(on_server, b"the bytes", "the bytes went up unchanged");
}

// ---------------------------------------------------------------------------
// The name Windows cannot hold
// ---------------------------------------------------------------------------

/// A name Windows cannot hold is refused with the reason.
///
/// The rule is a **pure function**, so it is checked on every platform — even
/// where the platform's own rules are not in force.
#[test]
fn a_name_windows_cannot_hold_is_refused_with_the_reason() {
    let cases: &[(&[u8], &str)] = &[
        (b"a:b", "Windows does not allow"),
        (b"a*b", "Windows does not allow"),
        (b"a?b", "Windows does not allow"),
        (b"a<b", "Windows does not allow"),
        (b"a>b", "Windows does not allow"),
        (b"a|b", "Windows does not allow"),
        (b"a\"b", "Windows does not allow"),
        (b"NUL", "Windows reserves"),
        (b"com1", "Windows reserves"),
        (b"trailing.", "Windows drops"),
    ];
    for (name, expected) in cases {
        let problem = local_name_problem(name, NameTarget::Windows)
            .unwrap_or_else(|| panic!("{name:?} is refused on Windows"));
        assert!(
            problem.contains(expected),
            "the reason names the rule: {problem}"
        );
    }
    // A name that is not text is refused on Windows and kept everywhere else.
    let problem =
        local_name_problem(b"caf\xFF", NameTarget::Windows).expect("Windows cannot hold the name");
    assert!(problem.contains("UTF-8"), "the reason says so: {problem}");
    if !cfg!(windows) {
        assert!(
            local_name_problem(b"caf\xFF", NameTarget::ThisMachine).is_none(),
            "a Unix machine holds a name that is not UTF-8"
        );
    }
}

// ---------------------------------------------------------------------------
// The symbolic link to a directory
// ---------------------------------------------------------------------------

/// A symbolic link to a directory is skipped with a reason.
///
/// The link could loop, and a copy that loops is a copy that never
/// finishes. The reason is **recorded** — a person looking at a listing has
/// to know that an entry was left out and why.
#[test]
fn a_directory_symlink_is_skipped_with_a_reason() {
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    let served = harness.root.path().join("srv");
    fs::create_dir_all(served.join("dir")).expect("the directory");
    fs::write(served.join("dir/file.txt"), b"inside").expect("the file");

    // The link is emulated by the server, so the test says the same thing on
    // every platform.
    let client = harness.backend.client(0);
    harness
        .backend
        .runtime()
        .block_on(client.symlink(
            &RemotePath::from_text("/srv/dir"),
            &RemotePath::from_text("/srv/link"),
        ))
        .expect("the link is made");

    let planned = harness
        .backend
        .plan_directory(&RemotePath::from_text("/srv"))
        .expect("the listing works");
    let skipped = planned.iter().find_map(|entry| match entry {
        Planned::Skipped { name, reason } => Some((name.clone(), reason.clone())),
        _ => None,
    });
    let (name, reason) = skipped.expect("the link is skipped: {planned:?}");
    assert_eq!(name.as_bytes(), b"link", "it is the link that was skipped");
    assert!(
        reason.contains("symbolic link") && reason.contains("loop"),
        "the reason says why: {reason}"
    );

    // And with `sftp.follow_symlinks` the link is followed.
    let settings = settings_with("sftp.follow_symlinks", "true");
    let mut harness = make_harness(&settings, Faults::default());
    let served = harness.root.path().join("srv");
    fs::create_dir_all(served.join("dir")).expect("the directory");
    let client = harness.backend.client(0);
    harness
        .backend
        .runtime()
        .block_on(client.symlink(
            &RemotePath::from_text("/srv/dir"),
            &RemotePath::from_text("/srv/link"),
        ))
        .expect("the link is made");
    let planned = harness
        .backend
        .plan_directory(&RemotePath::from_text("/srv"))
        .expect("the listing works");
    assert!(
        planned.iter().any(
            |entry| matches!(entry, Planned::Directory { name } if name.as_bytes() == b"link")
        ),
        "the link is followed: {planned:?}"
    );
}

// ---------------------------------------------------------------------------
// The atomic replace that is off
// ---------------------------------------------------------------------------

/// With the atomic replace off the bytes go over the destination itself, and
/// the log says so.
///
/// `transfer.atomic_replace` is the engine's decision and the backend reads
/// the same two keys to be able to say **why** a transfer wrote over the
/// destination instead of beside it.
#[test]
fn the_atomic_replace_being_off_is_reported_and_the_bytes_are_written_in_place() {
    let settings = settings_with("transfer.atomic_replace", "false");
    let mut harness = make_harness(&settings, Faults::default());
    let local = harness.root.path().join("data.bin");
    let bytes = content(9, 4096);
    fs::write(&local, &bytes).expect("the file");

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(
        &local,
        RemotePath::from_text("/srv/data.bin"),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    let on_server = fs::read(harness.root.path().join("srv/data.bin")).expect("the file");
    assert_eq!(on_server, bytes, "the bytes are the same");
    let names = server_names(harness.root.path(), "srv");
    assert_eq!(
        names,
        vec!["data.bin".to_string()],
        "no part file was left behind: {names:?}"
    );
    assert!(
        harness
            .backend
            .notes()
            .iter()
            .any(|note| note.contains("atomic replace")),
        "the decision is reported: {:?}",
        harness.backend.notes()
    );
}

// ---------------------------------------------------------------------------
// The attributes
// ---------------------------------------------------------------------------

/// The attributes are kept when they are asked for, and the ownership never
/// fails the transfer.
///
/// The first half is the setting: `sftp.preserve_attributes` keeps the
/// permissions and the times of the source on the destination. The second
/// half is the rule: a server that refuses the owner is asked again without
/// it, and a server that refuses that too is **recorded** — and the transfer
/// carries on, because a file that kept no owner is a file that arrived.
#[test]
fn attributes_are_kept_when_asked_and_ownership_never_fails_the_transfer() {
    let settings = settings_with("sftp.preserve_attributes", "true");
    let mut harness = make_harness(&settings, Faults::default());
    let local = harness.root.path().join("data.bin");
    fs::write(&local, b"the bytes").expect("the file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&local, fs::Permissions::from_mode(0o640)).expect("the mode is set");
    }

    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(&local, RemotePath::from_text("/srv/data.bin"), 9, 0);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    assert!(
        harness.backend.setstat_calls() > 0,
        "the attributes were set on the server"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(harness.root.path().join("srv/data.bin"))
            .expect("the file is there")
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(mode, 0o640, "the permissions are kept: {mode:o}");
    }

    // And a server that refuses the attributes does not fail the transfer.
    let settings = settings_with("sftp.preserve_attributes", "true");
    let faults = Faults {
        refuse_setstat: true,
        ..Faults::default()
    };
    let mut harness = make_harness(&settings, faults);
    let local = harness.root.path().join("data.bin");
    fs::write(&local, b"the bytes").expect("the file");
    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::upload(&local, RemotePath::from_text("/srv/data.bin"), 9, 0);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);
    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished even though the attributes were refused: {:?}",
        view.state
    );
    assert!(
        harness
            .backend
            .notes()
            .iter()
            .any(|note| note.contains("attributes")),
        "the refusal is recorded: {:?}",
        harness.backend.notes()
    );
}

// ---------------------------------------------------------------------------
// The walk of a tree
// ---------------------------------------------------------------------------

/// A folder is copied as a **tree**, byte for byte.
///
/// The tree is copied by the **same** code a single file is: every file of
/// the walk is an ordinary task of the ordinary engine.
#[test]
fn a_folder_is_copied_as_a_tree_byte_for_byte() {
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    let served = harness.root.path().join("srv");
    fs::create_dir_all(served.join("project/inner/deeper")).expect("the folders");
    let one = b"the first file".to_vec();
    let two = content(2, 3000);
    let three = b"the third file".to_vec();
    fs::write(served.join("project/one.txt"), &one).expect("the file");
    fs::write(served.join("project/inner/two.bin"), &two).expect("the file");
    fs::write(served.join("project/inner/deeper/three.txt"), &three).expect("the file");

    // The walk: three files and two folders.
    let tree = harness
        .backend
        .walk_tree(&RemotePath::from_text("/srv/project"))
        .expect("the walk works");
    assert_eq!(
        tree.files.len(),
        3,
        "the walk holds the three files: {:?}",
        tree.files
    );
    assert_eq!(
        tree.directories.len(),
        2,
        "the walk holds the two folders: {:?}",
        tree.directories
    );
    assert!(
        tree.skipped.is_empty(),
        "nothing was left out: {:?}",
        tree.skipped
    );

    // Every file of the tree is an **ordinary** task.
    let copy = harness.root.path().join("copy");
    fs::create_dir_all(&copy).expect("the tree's root");
    // The **folders** are made the way the product makes them: the tree's
    // root first, and then every folder of the walk. A test that creates the
    // parent of every file it writes papers over a missing root — that is
    // how a flat folder, whose copy has **no** subfolder to make the root
    // as a side effect, was never noticed.
    for directory in &tree.directories {
        let relative = String::from_utf8_lossy(&directory.relative).into_owned();
        fs::create_dir_all(copy.join(&relative)).expect("the folder of the tree");
    }
    let mut engine = Engine::new(&settings);
    for file in &tree.files {
        let relative = String::from_utf8_lossy(&file.relative).into_owned();
        let local = copy.join(&relative);
        let spec = TransferSpec::download(file.remote.clone(), &local, file.size, file.mtime);
        let id = enqueue(&mut engine, &mut harness.backend, spec);
        drive(&mut engine, &mut harness.backend, None);
        let view = engine.task(id).expect("the task is there");
        assert!(
            matches!(view.state, FileState::Done { .. }),
            "the file {relative} came down: {:?}",
            view.state
        );
    }

    // And the tree is the tree, byte for byte.
    assert_eq!(
        fs::read(copy.join("one.txt")).expect("the file"),
        one,
        "the first file is the file that was there"
    );
    assert_eq!(
        fs::read(copy.join("inner/two.bin")).expect("the file"),
        two,
        "the second file is the file that was there"
    );
    assert_eq!(
        fs::read(copy.join("inner/deeper/three.txt")).expect("the file"),
        three,
        "the third file is the file that was there"
    );
}

/// A link to an **ancestor** stops the walk with a reason.
///
/// The link is followed — the person asked for it with
/// `sftp.follow_symlinks` — and the walk would go round for ever: the link
/// names a folder the walk has already been in. The **visited set** is what
/// stops it, and the reason says so.
///
/// Removing the visited set makes this red:
/// the walk then goes as deep as the depth bound allows and stops there, and
/// the reason is a different one.
#[test]
fn a_link_to_an_ancestor_stops_the_walk_with_a_reason() {
    let settings = settings_with("sftp.follow_symlinks", "true");
    let mut harness = make_harness(&settings, Faults::default());
    let served = harness.root.path().join("srv");
    fs::create_dir_all(served.join("project/inner")).expect("the folders");
    fs::write(served.join("project/inner/file.txt"), b"inside").expect("the file");

    // The link names the **ancestor** of the folder it is in.
    let client = harness.backend.client(0);
    harness
        .backend
        .runtime()
        .block_on(client.symlink(
            &RemotePath::from_text("/srv/project"),
            &RemotePath::from_text("/srv/project/inner/loop"),
        ))
        .expect("the link is made");

    let tree = harness
        .backend
        .walk_tree(&RemotePath::from_text("/srv/project"))
        .expect("the walk works");
    let skipped = tree
        .skipped
        .iter()
        .find(|entry| entry.relative == b"inner/loop".to_vec())
        .unwrap_or_else(|| panic!("the link is skipped: {:?}", tree.skipped));
    assert!(
        skipped.reason.contains("loop"),
        "the reason says why the walk stopped: {}",
        skipped.reason
    );
    assert!(
        skipped.reason.contains("already"),
        "the reason names the visited set: {}",
        skipped.reason
    );
    assert_eq!(
        tree.files.len(),
        1,
        "the walk came back with the one real file: {:?}",
        tree.files
    );
}

/// A link to a **sibling** folder does not copy the same files twice.
///
/// The link is followed — the person asked for it with
/// `sftp.follow_symlinks` — and it names a folder that is in the **same
/// listing**. The **visited set** is what stops the second copy: the same
/// file under two names, and two tasks for it in the journal, is a copy
/// nobody asked for.
///
/// The link is named so that the listing meets it **first** — a listing is
/// sorted, and the entries are read in that order — and the folder it names
/// is met afterwards, the ordinary way. That is the order in which the
/// **real** folder has to be stopped: the link's own check (the folder it
/// names was already walked) has not fired yet, so the real folder is the
/// one that has to be stopped.
///
/// The lister is the **seam**: the walk's rules are asked about a listing
/// that a server may send, and the in-process server of this repository
/// cannot walk **through** a link (its links are emulated in a table), so
/// the rule is asked about the walk itself.
///
/// Reading the visited set for the **links** only
/// makes this red: the walk holds the file twice.
#[test]
fn a_link_to_a_sibling_folder_is_walked_once() {
    let mut lister = ScriptedLister {
        listings: vec![
            (
                b"/srv".to_vec(),
                vec![(b"holder".to_vec(), directory_facts())],
            ),
            (
                b"/srv/holder".to_vec(),
                vec![
                    (
                        b"alink".to_vec(),
                        EntryFacts {
                            kind: EntryKind::SymlinkToDirectory,
                            size: 0,
                            mtime: 0,
                            link_target: Some(b"/srv/holder/target".to_vec()),
                        },
                    ),
                    (b"target".to_vec(), directory_facts()),
                ],
            ),
            (
                b"/srv/holder/alink".to_vec(),
                vec![(b"file.txt".to_vec(), file_facts())],
            ),
            (
                b"/srv/holder/target".to_vec(),
                vec![(b"file.txt".to_vec(), file_facts())],
            ),
        ],
    };
    let tree =
        walk_tree(&mut lister, &RemotePath::from_text("/srv"), true, 8).expect("the walk works");
    assert_eq!(
        tree.files.len(),
        1,
        "the file of the folder is copied **once**: {:?}",
        tree.files
    );
    assert!(
        tree.skipped
            .iter()
            .any(|entry| entry.reason.contains("already")),
        "the second copy is skipped with a reason: {:?}",
        tree.skipped
    );
}

/// A server that fabricates a fresh folder on every listing is
/// stopped by the total entry budget, with a note, not walked forever.
#[test]
fn an_endless_tree_stops_at_the_entry_budget() {
    struct Endless;
    impl TreeLister for Endless {
        fn entries(
            &mut self,
            _dir: &RemotePath,
        ) -> Result<Vec<(Vec<u8>, EntryFacts)>, BackendError> {
            Ok((0..10)
                .map(|index| (format!("d{index}").into_bytes(), directory_facts()))
                .collect())
        }
    }
    let budget = emuterra_sshfs::TreeBudget {
        max_entries: 100,
        max_time: Duration::from_secs(60),
    };
    let tree = emuterra_sshfs::walk_tree_budgeted(
        &mut Endless,
        &RemotePath::from_text("/srv"),
        false,
        1000,
        budget,
    )
    .expect("the walk ends");
    assert!(tree.directories.len() <= 200, "{}", tree.directories.len());
    assert!(
        tree.skipped
            .iter()
            .any(|entry| entry.reason.contains("stopped")),
        "the stop is said: {:?}",
        tree.skipped
    );
}

/// The facts of an ordinary **folder**.
fn directory_facts() -> EntryFacts {
    EntryFacts {
        kind: EntryKind::Directory,
        size: 0,
        mtime: 0,
        link_target: None,
    }
}

/// The entries of one listing of the scripted lister.
type Listing = Vec<(Vec<u8>, EntryFacts)>;

/// A lister that answers with a listing **the test writes down**.
struct ScriptedLister {
    /// The listings, and the path each of them answers for.
    listings: Vec<(Vec<u8>, Listing)>,
}

impl TreeLister for ScriptedLister {
    fn entries(&mut self, dir: &RemotePath) -> Result<Vec<(Vec<u8>, EntryFacts)>, BackendError> {
        for (path, entries) in &self.listings {
            if path == dir.as_bytes() {
                return Ok(entries.clone());
            }
        }
        Ok(Vec::new())
    }
}

/// A name the server sends that is **not a name** is refused with a reason.
///
/// The relative path of the tree is joined under the folder the person named,
/// so a name that is not one component — `../escape`, a name with a
/// separator — would take the copy **out** of that folder. The rest of the
/// folder is still walked: one hostile name does not cost the person the
/// whole copy.
///
/// The lister here answers with a listing **no honest server would send** —
/// that is what the seam is for.
#[test]
fn a_server_name_that_is_not_a_component_is_refused_with_a_reason() {
    let mut lister = HostileLister {
        entries: vec![
            (b"../escape".to_vec(), file_facts()),
            (b"app.log".to_vec(), file_facts()),
        ],
    };
    let tree =
        walk_tree(&mut lister, &RemotePath::from_text("/srv"), false, 8).expect("the walk works");
    assert_eq!(
        tree.files.len(),
        1,
        "the honest name is still copied: {:?}",
        tree.files
    );
    assert_eq!(
        tree.skipped.len(),
        1,
        "the hostile name is refused: {:?}",
        tree.skipped
    );
    assert!(
        tree.skipped[0].reason.contains("not a name"),
        "the reason says why: {}",
        tree.skipped[0].reason
    );
}

/// The facts of an ordinary file.
fn file_facts() -> EntryFacts {
    EntryFacts {
        kind: EntryKind::File,
        size: 3,
        mtime: 0,
        link_target: None,
    }
}

/// A lister that answers with a listing **no honest server would send**.
struct HostileLister {
    /// The entries it answers with, whatever it is asked for.
    entries: Vec<(Vec<u8>, EntryFacts)>,
}

impl TreeLister for HostileLister {
    fn entries(&mut self, _dir: &RemotePath) -> Result<Vec<(Vec<u8>, EntryFacts)>, BackendError> {
        Ok(self.entries.clone())
    }
}

// ---------------------------------------------------------------------------
// The part file: the truncation, and the flush
// ---------------------------------------------------------------------------

/// The flusher that **counts** the flushes.
///
/// So the flush goes through the backend's seam, and this is the seam that
/// counts.
#[derive(Debug, Default)]
struct CountingFlusher {
    /// The paths that were flushed, in order.
    paths: Mutex<Vec<PathBuf>>,
}

impl CountingFlusher {
    /// The paths that were flushed.
    fn paths(&self) -> Vec<PathBuf> {
        self.paths.lock().expect("the lock").clone()
    }
}

impl Flusher for CountingFlusher {
    fn flush(&self, path: &Path) -> std::io::Result<()> {
        self.paths
            .lock()
            .expect("the lock")
            .push(path.to_path_buf());
        // The real flush happens too: the file is really on the disk, and the
        // test is about the *order* and not about a stub.
        SyncToDisk.flush(path)
    }
}

/// A part file left behind by an earlier run is **truncated** before the
/// first write, whatever offset that write is at.
///
/// The part file is the transfer's file, and a transfer that starts from the
/// beginning says that what is in it is not ours: the bytes an earlier run
/// left there must not end up in the destination. The truncation used to
/// happen only when the first write was at offset **zero** — and with more
/// than one chunk of a file in flight the first write is not chunk zero, so
/// the file was not truncated and the new bytes were written over the old
/// ones: the destination was a mixture of the old and the new content.
#[test]
fn a_part_file_left_by_an_earlier_run_is_truncated_before_the_first_write() {
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    // The file on the server.
    fs::create_dir_all(harness.root.path().join("srv")).expect("the directory");
    fs::write(
        harness.root.path().join("srv/data.bin"),
        b"0123456789abcdef",
    )
    .expect("the file");
    // The destination on this machine, and the part file an earlier run left.
    let local = harness.root.path().join("data.bin");
    let spec = TransferSpec::download(RemotePath::from_text("/srv/data.bin"), local.clone(), 16, 0);
    // The part file's name is the **engine's own** name: the destination and
    // the source, folded. A name written out by hand would not be the name
    // the engine gives the file, and the test would be about a file the
    // product never writes. The path on this machine is the backend's own
    // rule — the suffix put on the real name.
    let local_display = spec.local_display.clone();
    let mut engine = Engine::new(&settings);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    // The part file's name is the **engine's own** — the test asks the
    // engine for the path it will write to, and the backend for the file on
    // this machine. A name written out by hand would not be the name the
    // engine gives the file, and the test would be about a file the product
    // never writes.
    let part_name = engine.write_path(id).expect("the task is in the engine");
    let part = emuterra_sshfs::path::local_write_path(&local, &local_display, &part_name);
    fs::write(&part, b"XXXXXXXXXXXXXXXX").expect("the stale part file");
    let now = Instant::now();

    // The chunk is read from the server …
    let events = harness.backend.perform(
        Action::Read {
            task: id,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            source: "/srv/data.bin".to_string(),
        },
        now,
    );
    assert!(
        matches!(events.first(), Some(Event::ChunkRead { .. })),
        "the chunk is read: {events:?}"
    );

    // … and written at an offset that is **not** zero: the first write of a
    // transfer with more than one chunk in flight is not chunk zero.
    let events = harness.backend.perform(
        Action::Write {
            task: id,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            path: part_name.clone(),
            resumed: false,
        },
        now,
    );
    assert!(
        matches!(events.first(), Some(Event::ChunkWritten { .. })),
        "the chunk is written: {events:?}"
    );

    let landed = fs::read(&part).expect("the part file");
    assert_eq!(
        landed.len(),
        16,
        "the file is the length of the chunk that was written"
    );
    assert_eq!(
        &landed[..8],
        &[0u8; 8],
        "the bytes an earlier run left are gone: the file was truncated before the first write"
    );
    assert_eq!(
        &landed[8..],
        b"89abcdef",
        "the bytes that were written are at their offset"
    );
}

/// A **resumed** transfer keeps the bytes that are already in the part file.
///
/// The chunks that were transferred before the program stopped are in the
/// part file, and they are wanted: a resumed transfer that truncated the file
/// would lose them, and the destination would be replaced with a file of
/// holes.
#[test]
fn a_resumed_transfer_keeps_the_bytes_that_are_already_in_the_part_file() {
    let settings = settings();
    let mut harness = make_harness(&settings, Faults::default());
    fs::create_dir_all(harness.root.path().join("srv")).expect("the directory");
    fs::write(
        harness.root.path().join("srv/data.bin"),
        b"0123456789abcdef",
    )
    .expect("the file");
    let local = harness.root.path().join("data.bin");
    let spec = TransferSpec::download(RemotePath::from_text("/srv/data.bin"), local.clone(), 16, 0);
    let local_display = spec.local_display.clone();
    let mut engine = Engine::new(&settings);
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    // The part file's name is the **engine's own** — the test asks the
    // engine for the path it will write to, and the backend for the file on
    // this machine. A name written out by hand would not be the name the
    // engine gives the file, and the test would be about a file the product
    // never writes.
    let part_name = engine.write_path(id).expect("the task is in the engine");
    let part = emuterra_sshfs::path::local_write_path(&local, &local_display, &part_name);
    fs::write(&part, b"XXXXXXXXXXXXXXXX").expect("the stale part file");
    let now = Instant::now();

    harness.backend.perform(
        Action::Read {
            task: id,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            source: "/srv/data.bin".to_string(),
        },
        now,
    );
    harness.backend.perform(
        Action::Write {
            task: id,
            chunk: 1,
            offset: 8,
            len: 8,
            channel: 0,
            path: part_name.clone(),
            resumed: true,
        },
        now,
    );

    let landed = fs::read(&part).expect("the part file");
    assert_eq!(landed.len(), 16, "the file kept its length");
    assert_eq!(
        &landed[..8],
        b"XXXXXXXX",
        "the bytes that were already in the file are still there: the file was not truncated"
    );
    assert_eq!(
        &landed[8..],
        b"89abcdef",
        "the new bytes are at their offset"
    );
}

/// The part file is **flushed to the disk** before it is renamed over the
/// destination.
///
/// The rename publishes a **name**, and a name without the data behind it is
/// the outcome the part file exists to prevent. The flush goes through the
/// backend's seam, and the seam **counts** — a crash harness is not a test.
#[test]
fn the_part_file_is_flushed_to_the_disk_before_the_rename() {
    let settings = settings_with("transfer.atomic_replace", "true");
    let mut harness = make_harness(&settings, Faults::default());
    fs::create_dir_all(harness.root.path().join("srv")).expect("the directory");
    let bytes = content(7, 4096);
    fs::write(harness.root.path().join("srv/data.bin"), &bytes).expect("the file");

    let counter = Arc::new(CountingFlusher::default());
    harness
        .backend
        .set_flusher(Arc::clone(&counter) as Arc<dyn Flusher>);

    let local = harness.root.path().join("data.bin");
    let mut engine = Engine::new(&settings);
    let spec = TransferSpec::download(
        RemotePath::from_text("/srv/data.bin"),
        local.clone(),
        bytes.len() as u64,
        0,
    );
    let id = enqueue(&mut engine, &mut harness.backend, spec);
    drive(&mut engine, &mut harness.backend, None);

    let view = engine.task(id).expect("the task is there");
    assert!(
        matches!(view.state, FileState::Done { .. }),
        "the transfer finished: {:?}",
        view.state
    );
    let flushed = counter.paths();
    assert_eq!(
        flushed.len(),
        1,
        "the part file was flushed once, before the rename: {flushed:?}"
    );
    let flushed_name = flushed[0]
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        flushed_name.starts_with("data.bin.emuterra-part-"),
        "the file that was flushed is the part file and not the destination: {flushed_name}"
    );
    assert_eq!(
        fs::read(&local).expect("the destination"),
        bytes,
        "the destination holds the bytes of the source"
    );
}

/// The flush opens the part file **for writing**.
///
/// Win32's `FlushFileBuffers` — which `sync_all` calls — needs a handle with
/// `GENERIC_WRITE` and **refuses** a read-only one with `ERROR_ACCESS_DENIED`.
/// A read-only open therefore makes the flush fail on Windows, and the flush
/// is the last step of every download: the file would never reach its
/// destination, and the transfer would answer "the file could not be put in
/// place: Access is denied".
///
/// **A Linux run cannot prove this.** `sync_all` on a read-only handle works
/// on Linux, so the behaviour is invisible on this machine — and the defect
/// would reach a merge unseen. The check is therefore made on the **code**,
/// the same shape as the repository's other "the rule is checked on the code"
/// tests (the codec's purity, the crate's manifest), and it says what the
/// rule is.
#[test]
fn the_flush_opens_the_part_file_for_writing() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/backend.rs"))
        .expect("the backend's own source");
    let body = source
        .split("impl Flusher for SyncToDisk")
        .nth(1)
        .expect("the default flusher is in the source")
        .split('}')
        .next()
        .expect("the body of the implementation");
    // The flush opens through `emuterra_fsutil::open_write_no_follow` (which
    // refuses a final link). That helper must itself open for writing and
    // must not create the file.
    let opens_through_helper = body.contains("open_write_no_follow(path, false, false)");
    if opens_through_helper {
        let links = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../emuterra-fsutil/src/links.rs"
        ))
        .expect("the fsutil links source");
        let helper = links
            .split("pub fn open_write_no_follow")
            .nth(1)
            .expect("the helper is in the source")
            .split("let file = options.open(path)?;")
            .next()
            .expect("the body of the helper");
        assert!(
            helper.contains("write(true)"),
            "the helper opens for writing: {helper}"
        );
    }
    assert!(
        opens_through_helper || body.contains("write(true)"),
        "the part file is opened for writing: Win32's FlushFileBuffers needs a handle with \
         GENERIC_WRITE and refuses a read-only one with ERROR_ACCESS_DENIED. The body is: {body}"
    );
    assert!(
        !body.contains("File::open"),
        "the part file is not opened read-only: the flush would fail on every download on \
         Windows. The body is: {body}"
    );
    assert!(
        !body.contains("create(true)"),
        "the part file is not created by the flush: a part file that is not there is a fault, and \
         a flush that made an empty file would hide it. The body is: {body}"
    );
}

/// The renamer that **fails** on the rename of the part file.
///
/// It stands in for Windows, where a rename over an existing file fails, and
/// for the disk that is full or the file that is locked — the failures the
/// rule has to survive.
#[derive(Debug, Default)]
struct FailingRenamer {
    /// The renames that were asked for, in order.
    calls: Mutex<Vec<(PathBuf, PathBuf)>>,
}

impl FailingRenamer {
    /// The renames that were asked for.
    fn calls(&self) -> Vec<(PathBuf, PathBuf)> {
        self.calls.lock().expect("the lock").clone()
    }
}

impl Renamer for FailingRenamer {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.calls
            .lock()
            .expect("the lock")
            .push((from.to_path_buf(), to.to_path_buf()));
        if from.to_string_lossy().contains("emuterra-part") {
            // The rename of the **part file** over the destination fails: the
            // destination is there and the platform refuses to overwrite it.
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "the destination exists",
            ));
        }
        fs::rename(from, to)
    }
}

/// A failed replace leaves the **old file** where it was.
///
/// The rule is the order of two renames: the destination is moved **aside**,
/// the part file is renamed over it, and only then is the temporary thrown
/// away. If the second rename fails, the old file goes **back**.
///
/// The old code removed the destination and renamed again, and a failure
/// between the two destroyed the old content **and** the only copy of the
/// new bytes: the task failed, the engine asked for a cleanup, and the
/// cleanup deleted the part file. There was nothing left at all.
#[test]
fn a_failed_replace_leaves_the_old_file_in_place() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let destination = dir.path().join("data.bin");
    let part = dir.path().join("data.bin.emuterra-part-0123456789abcdef");
    fs::write(&destination, b"the old content").expect("the destination");
    fs::write(&part, b"the new content").expect("the part file");

    let renamer = FailingRenamer::default();
    let result = replace_local(&SyncToDisk, &renamer, &part, &destination);

    assert!(
        result.is_err(),
        "the replace failed: the rename of the part file over the destination was refused"
    );
    assert_eq!(
        fs::read(&destination).expect("the destination is there"),
        b"the old content",
        "the old content is still at the destination: the old file was moved aside and put back"
    );
    assert_eq!(
        fs::read(&part).expect("the part file is there"),
        b"the new content",
        "the new bytes are still in the part file: the cleanup has not run yet, and the old \
         code would have thrown them away with the old file"
    );
    let calls = renamer.calls();
    assert!(
        calls.len() >= 3,
        "the destination was moved aside, the part file was renamed over it, and the old file \
         was put back: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(from, to)| from == &destination && to != &destination),
        "the destination was moved aside and not deleted: {calls:?}"
    );
}

/// The replace that **works** leaves the new content at the destination.
///
/// The control of the test above: the same code, the platform's own rename,
/// and the destination holds the new bytes.
#[test]
fn a_replace_that_works_leaves_the_new_content_at_the_destination() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let destination = dir.path().join("data.bin");
    let part = dir.path().join("data.bin.emuterra-part-0123456789abcdef");
    fs::write(&destination, b"the old content").expect("the destination");
    fs::write(&part, b"the new content").expect("the part file");

    let result = replace_local(&SyncToDisk, &OsRenamer, &part, &destination);

    assert!(result.is_ok(), "the replace worked: {result:?}");
    assert_eq!(
        fs::read(&destination).expect("the destination is there"),
        b"the new content",
        "the destination holds the new bytes"
    );
    assert!(
        !part.exists(),
        "the part file is gone: it was renamed over the destination"
    );
    let leftovers: Vec<String> = std::fs::read_dir(dir.path())
        .expect("the directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("emuterra-aside"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "the file that was moved aside is thrown away: {leftovers:?}"
    );
}

// ---------------------------------------------------------------------------
// The in-flight window over a link with a round trip.
//
// The module is **not** a `duplex` test: it raises the fixture's own SSH
// server and puts a relay with a 375 ms round trip in front of it, so the
// window the backend's read path uses is measured against a link that has
// one.
//
// It lives in this target and not in the `client` one because the `client`
// target holds a listing of a hundred thousand entries, and that listing is
// measured against a **timeout**: a second test that walks a link with a
// round trip would push it over the window and turn a green test red.
// ---------------------------------------------------------------------------

#[path = "window/latency_window.rs"]
mod latency_window;
