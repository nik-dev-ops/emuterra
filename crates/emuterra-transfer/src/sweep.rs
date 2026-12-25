//! The **sweep** of the part files a killed transfer left behind.
//!
//! ## The defect
//!
//! A transfer that is killed between the **write** and the **rename** leaves
//! its `.emuterra-part-<token>` file next to the destination, with the bytes
//! of a half-finished transfer in it. The engine's own cleanup
//! ([`crate::engine`]'s `fail_task` and `cancel_task`) removes the part file
//! of a task that **failed** or was **cancelled** — but a process that was
//! killed leaves nothing behind to run that cleanup, and the file stays for
//! ever.
//!
//! ## The rule: only what the journal can name
//!
//! The sweep removes **only** the part files the journal can name — the part
//! file of every task that is **not resumable** (finished, failed or
//! cancelled; see [`crate::journal::JournalState::is_resumable`]). It is
//! **never** a glob of `*.emuterra-part-*`:
//!
//! * a part file whose **journal was deleted** has no owner left, and a
//!   sweep that removes files it cannot attribute could remove a file another
//!   program — or another install of this one — wrote;
//! * a part file of a task that **is** resumable is the half-finished
//!   transfer a resume needs, and removing it would throw away the bytes that
//!   were already transferred.
//!
//! ## The local side only
//!
//! A part file belongs to the **destination** of its task. When the bytes end
//! on the server (an upload), the part file is **there**, and removing it
//! needs a connection — this sweep is local, and it leaves the remote part
//! files alone.
//!
//! ## The IO
//!
//! This module touches the filesystem, and the crate is **sans-IO** for the
//! *engine* — the state machine that never opens a socket. The **journal**
//! already reads and writes files for the same reason (it is a file on the
//! disk), and the sweep is the journal's own housekeeping.

use std::path::PathBuf;

use crate::engine::part_file_name;
use crate::journal::{Journal, JournalTask, TransferDirection};

/// What a sweep did.
///
/// The report is the sweep's **whole** answer: the files that are gone, and
/// the files that could not be removed. A file that was **not there** is in
/// neither list — it was already gone, and that is not a fault.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// The part files that are gone.
    pub removed: Vec<PathBuf>,
    /// The part files that could not be removed, and why.
    pub failed: Vec<(PathBuf, String)>,
}

impl SweepReport {
    /// Whether the sweep removed anything.
    pub fn removed_any(&self) -> bool {
        !self.removed.is_empty()
    }
}

/// The destination of a task, when the bytes end on **this** machine.
///
/// `None` for a task whose bytes end on the server: its part file is there,
/// and a local sweep must not touch it.
fn local_destination(task: &JournalTask) -> Option<&str> {
    match task.direction {
        // The bytes are read on the server and written here: the destination
        // is the **local** path.
        TransferDirection::ToLocal => Some(task.local.as_str()),
        // The bytes are read here and written on the server: the destination
        // is the remote path, and the part file is on the server.
        TransferDirection::ToServer => None,
    }
}

/// The part file of a task, when the task has one on this machine.
///
/// The name is the **engine's own** ([`part_file_name`]): the destination and
/// the transfer's id — and the journal's task id **is** the transfer's id
/// (see [`crate::journal::JournalTask::id`]).
pub fn part_file_of(task: &JournalTask) -> Option<PathBuf> {
    let destination = local_destination(task)?;
    Some(PathBuf::from(part_file_name(destination, &task.id)))
}

/// The part files of every task of the journal that is **not resumable**.
///
/// The list is what the sweep *would* remove: a part file that is not there
/// is still in the list, because the list is the journal's answer and not the
/// disk's.
pub fn abandoned_part_files(journal: &Journal) -> Vec<PathBuf> {
    journal
        .tasks()
        .iter()
        .filter(|task| !task.state.is_resumable())
        .filter_map(part_file_of)
        .collect()
}

/// Removes the part files of every task of the journal that is not resumable.
///
/// * A part file that is **not there** is not an error: it is already gone.
/// * A part file that **cannot** be removed is reported, never a panic and
///   never a crash: the sweep is housekeeping, and a file that is locked by
///   another program is the other program's business.
pub fn sweep_part_files(journal: &Journal) -> SweepReport {
    let mut report = SweepReport::default();
    for path in abandoned_part_files(journal) {
        match std::fs::remove_file(&path) {
            Ok(()) => report.removed.push(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => report.failed.push((path, error.to_string())),
        }
    }
    report
}
