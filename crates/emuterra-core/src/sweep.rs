//! The **sweep** of the abandoned part files — the one place the window and
//! the command line share.
//!
//! ## Why it is here
//!
//! The **window** and the **command line** open the same journal and must
//! answer the same question the same way: *which part files are left behind,
//! and may they be removed?* The rule itself is in the transfer crate
//! ([`emuterra_transfer::sweep`]) — the journal and the part file's name are
//! its business — and this module is the **front ends'** half: it opens the
//! journal, calls the sweep and **says what it did**.
//!
//! ## The rule
//!
//! Only the part files the journal can **name** are removed: the part file of
//! every task that is **not resumable** (finished, failed or cancelled). A
//! part file whose journal was deleted has no owner and is left alone — a
//! sweep that removes files it cannot attribute could remove a file another
//! program wrote.
//!
//! ## Never a crash
//!
//! A journal that cannot be read is a **warning** and not a fault: the window
//! opens and the command answers. A part file that cannot be removed is a
//! **warning** too: housekeeping that cannot do its work says so and stops.

use std::path::Path;

use emuterra_session::Settings;
use emuterra_transfer::journal::Journal;
use emuterra_transfer::sweep::SweepReport;

/// The sweep's answer: the files that are gone and the files that could not
/// be removed.
pub type Report = SweepReport;

/// Opens the journal at the settings' path and sweeps the part files it names.
///
/// This is the **start-up** sweep: the window runs it on a worker thread and
/// the command line runs it when it opens the journal.
pub fn sweep_abandoned_part_files(settings: &Settings) -> SweepReport {
    let path = emuterra_session::Paths::resolve().transfers_journal(settings);
    sweep_journal_at(&path)
}

/// Opens the journal at **the path it is given** and sweeps the part files it
/// names.
///
/// The window's own paths are the resolved ones — a capture reads the
/// directories the caller named and not the person's own — so the path is an
/// argument and not something this module resolves again.
pub fn sweep_journal_at(path: &Path) -> SweepReport {
    match emuterra_transfer::journal::load(path, std::time::SystemTime::now()) {
        Ok(journal) => sweep_journal(&journal),
        Err(error) => {
            // A journal that cannot be read is **no sweep**: there is nothing
            // to name a part file with, and a fault here would keep the
            // window from opening.
            tracing::warn!(
                path = %path.display(),
                reason = %error,
                "the journal could not be read, so no part file was swept"
            );
            SweepReport::default()
        }
    }
}

/// Sweeps the part files a journal names, and says what it did.
///
/// Every removal is a **fact in the log** (`tracing::info!`), and every file
/// that could not be removed is a **warning** (`tracing::warn!`).
pub fn sweep_journal(journal: &Journal) -> SweepReport {
    let report = emuterra_transfer::sweep::sweep_part_files(journal);
    for path in &report.removed {
        tracing::info!(
            path = %path.display(),
            "the abandoned part file of a transfer that will not be resumed was removed"
        );
    }
    for (path, reason) in &report.failed {
        tracing::warn!(
            path = %path.display(),
            reason = %reason,
            "the abandoned part file could not be removed"
        );
    }
    report
}
