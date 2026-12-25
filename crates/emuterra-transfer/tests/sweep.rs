//! The **sweep** of the abandoned part files.
//!
//! The claims here are one test each:
//! `the_sweep_removes_the_part_files_of_the_tasks_that_will_not_be_resumed`,
//! `a_part_file_the_journal_cannot_name_is_left_alone`,
//! `a_part_file_that_is_already_gone_is_not_an_error` and
//! `the_part_file_of_an_upload_belongs_to_the_server`.
//!
//! The **rule** is the one the decision recorded: the sweep removes **only**
//! the part files the journal can name, and a part file of a transfer that is
//! about to be resumed is one of them.

use std::path::{Path, PathBuf};

use emuterra_transfer::{
    journal::Journal, part_file_name, transfer_id, JournalState, JournalTask, TransferDirection,
};

/// A task of a download (the bytes end on this machine).
fn download(dir: &Path, name: &str, state: JournalState) -> JournalTask {
    let local = dir.join(name).to_string_lossy().into_owned();
    let remote = format!("/srv/{name}");
    JournalTask::new(transfer_id(&local, &remote), "web-1", "root@192.0.2.10:22")
        .with_paths(&local, &remote)
        .with_state(state)
        .with_direction(TransferDirection::ToLocal)
}

/// The part file of a task, as the engine would name it.
fn part_of(task: &JournalTask) -> PathBuf {
    PathBuf::from(part_file_name(&task.local, &task.id))
}

/// Writes a part file, as a killed run would leave it.
fn leave_part_file(task: &JournalTask) -> PathBuf {
    let path = part_of(task);
    std::fs::write(&path, b"half a transfer").expect("the part file is written");
    path
}

/// The sweep removes the part files of the tasks that will not be resumed.
///
/// A journal with one **finished**, one **failed** and one **resumable** task
/// and their three part files: the two that will never be resumed are gone,
/// and the one a resume needs is still there.
#[test]
fn the_sweep_removes_the_part_files_of_the_tasks_that_will_not_be_resumed() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let finished = download(dir.path(), "finished.bin", JournalState::Done);
    let failed = download(dir.path(), "failed.bin", JournalState::Failed);
    let resumable = download(dir.path(), "resumable.bin", JournalState::Running);
    let finished_part = leave_part_file(&finished);
    let failed_part = leave_part_file(&failed);
    let resumable_part = leave_part_file(&resumable);

    let mut journal = Journal::new();
    journal.push(finished);
    journal.push(failed);
    journal.push(resumable);

    let report = emuterra_transfer::sweep::sweep_part_files(&journal);

    assert_eq!(
        report.removed.len(),
        2,
        "the two part files that will never be resumed are gone: {:?}",
        report.removed
    );
    assert!(
        report.failed.is_empty(),
        "nothing failed: {:?}",
        report.failed
    );
    assert!(
        !finished_part.exists(),
        "the part file of the finished transfer is gone: {}",
        finished_part.display()
    );
    assert!(
        !failed_part.exists(),
        "the part file of the failed transfer is gone: {}",
        failed_part.display()
    );
    assert!(
        resumable_part.exists(),
        "the part file of the transfer that may be resumed is still there: {}",
        resumable_part.display()
    );
}

/// A part file the journal cannot name is left alone.
///
/// The journal was deleted, or the file belongs to another program: the
/// sweep removes what it can attribute and nothing else. A glob of
/// `*.emuterra-part-*` would remove this one too, and that is the defect the
/// decision refuses.
#[test]
fn a_part_file_the_journal_cannot_name_is_left_alone() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let stranger = dir.path().join("a.bin.emuterra-part-0123456789abcdef");
    std::fs::write(&stranger, b"not ours").expect("the file is written");

    let mut journal = Journal::new();
    let task = download(dir.path(), "ours.bin", JournalState::Done);
    leave_part_file(&task);
    journal.push(task);

    let report = emuterra_transfer::sweep::sweep_part_files(&journal);

    assert_eq!(report.removed.len(), 1, "one part file was ours");
    assert!(
        stranger.exists(),
        "a part file the journal cannot name is left alone: {}",
        stranger.display()
    );
}

/// A part file that is already gone is not an error.
///
/// The transfer was cleaned up by hand, or by the engine's own cancel path:
/// the sweep finds nothing to do and says so.
#[test]
fn a_part_file_that_is_already_gone_is_not_an_error() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let task = download(dir.path(), "gone.bin", JournalState::Cancelled);
    let path = part_of(&task);
    assert!(
        !path.exists(),
        "the part file is not there to begin with: {}",
        path.display()
    );

    let mut journal = Journal::new();
    journal.push(task);

    let report = emuterra_transfer::sweep::sweep_part_files(&journal);

    assert!(
        report.removed.is_empty(),
        "nothing was removed: {:?}",
        report.removed
    );
    assert!(
        report.failed.is_empty(),
        "a file that is not there is not a failure: {:?}",
        report.failed
    );
}

/// The part file of an upload belongs to the server.
///
/// The bytes of an upload end on the server, so its part file is **there**:
/// a local sweep must not touch it, and it needs a connection to remove it.
#[test]
fn the_part_file_of_an_upload_belongs_to_the_server() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let local = dir.path().join("up.bin").to_string_lossy().into_owned();
    let remote = "/srv/up.bin".to_string();
    let task = JournalTask::new(transfer_id(&remote, &local), "web-1", "root@192.0.2.10:22")
        .with_paths(&local, &remote)
        .with_state(JournalState::Failed)
        .with_direction(TransferDirection::ToServer);

    let mut journal = Journal::new();
    journal.push(task);

    assert!(
        emuterra_transfer::sweep::abandoned_part_files(&journal).is_empty(),
        "the part file of an upload is on the server: {:?}",
        emuterra_transfer::sweep::abandoned_part_files(&journal)
    );
    let report = emuterra_transfer::sweep::sweep_part_files(&journal);
    assert!(
        report.removed.is_empty() && report.failed.is_empty(),
        "a local sweep leaves the server's part files alone: {report:?}"
    );
}
