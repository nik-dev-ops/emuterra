//! The **record of the last check** — the moment the program asked, kept so
//! that the next run knows it asked.
//!
//! ## Why a file and not a setting
//!
//! `settings.toml` is what the **person** wrote. The moment of the last check
//! is what the **program** did, and the tree already keeps the two apart: the
//! window's place is `window.toml` and the browser's folders are
//! `sftp_state.toml`, both in the data directory and neither a setting. The
//! record is the updater's own such file, in the updater's own directory, and
//! writing it never rewrites a person's settings.
//!
//! ## The shape
//!
//! ```text
//! epoch=1700000000
//! ```
//!
//! One key, and the same `key=value` reader as the staging's `meta` record: a
//! file that cannot be read is **no check**, exactly as a half-written `meta`
//! is no staged update. The writer replaces it whole and never appends, so a
//! garbage file cannot outlive one recorded check.
//!
//! ## The time is an argument
//!
//! Like [`crate::fetch::UpdateSettings::check_due`], this module reads no
//! clock: `record(now)` is handed the moment, and `due_for(&settings, now)` is
//! handed the next one. The crate's sans-IO rule — the crate's own test
//! `the_crate_has_no_clock_and_no_thread` — is why a check's schedule is
//! testable at a fixed moment.

use crate::fetch::UpdateSettings;
use crate::manifest::Version;
use emuterra_fsutil::write_atomic_detailed;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The record of the last check the program made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckLog {
    path: PathBuf,
}

impl CheckLog {
    /// The record in `path`.
    pub fn new(path: impl Into<PathBuf>) -> CheckLog {
        CheckLog { path: path.into() }
    }

    /// The file itself.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The moment of the last check, in seconds since the epoch — or `None`
    /// when there is no readable record.
    #[must_use]
    pub fn last_check(&self) -> Option<u64> {
        let text = fs::read_to_string(&self.path).ok()?;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim() == "epoch" {
                return value.trim().parse::<u64>().ok();
            }
        }
        None
    }

    /// Whether a check is due, given the record and the moment.
    ///
    /// This is the crate's rule with the crate's record in front of it: the
    /// program that has never written a record has never asked, and the
    /// program that has is bound by the interval.
    #[must_use]
    pub fn due_for(&self, settings: &UpdateSettings, now: u64) -> bool {
        settings.check_due(self.last_check(), now)
    }

    /// Writes the moment of a check that has just been made.
    ///
    /// The directory is created when it is missing — the first check a program
    /// makes is also the first file it leaves in its update directory — and the
    /// file is written **atomically and whole**: a record two writers added
    /// lines to would be a record that says which of them asked last, which is
    /// the one question it must answer unambiguously.
    ///
    /// # Errors
    ///
    /// The `io::Error` of the directory that could not be made, of the
    /// temporary file the atomic write starts as, or of the rename that puts
    /// the record where it belongs. A failure leaves the **old** record in
    /// place, which is the safe half: the next start asks again rather than
    /// believing a moment that was never written.
    pub fn record(&self, now: u64) -> Result<(), io::Error> {
        self.write(Some(now), self.highest_seen())
    }

    /// The highest manifest version this installation has been offered, or
    /// `None` when none was recorded. A later manifest with a **lower**
    /// version is a replay and is refused ([`crate::Manifest::check_fresh`]).
    #[must_use]
    pub fn highest_seen(&self) -> Option<Version> {
        let text = fs::read_to_string(&self.path).ok()?;
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == "seen")
            .and_then(|(_, v)| Version::parse(v.trim()).ok())
    }

    /// Records `version` as seen when it is higher than the recorded one.
    ///
    /// # Errors
    ///
    /// As [`CheckLog::record`].
    pub fn record_seen(&self, version: &Version) -> Result<(), io::Error> {
        match self.highest_seen() {
            Some(old) if old >= *version => Ok(()),
            _ => self.write(self.last_check(), Some(version.clone())),
        }
    }

    /// A check (at `now`, seconds since the epoch, supplied by the caller) against the **compiled-in key** that is also **fresh** and
    /// **monotonic**: a manifest that expired, or that offers a version below
    /// the highest one this record has seen, is refused; a good one raises the
    /// record.
    pub fn check(
        &self,
        transport: &impl crate::fetch::Transport,
        settings: &UpdateSettings,
        current: &Version,
        target: &str,
        now: u64,
    ) -> Result<crate::fetch::Check, crate::fetch::FetchError> {
        let key = crate::key::public_key().map_err(crate::fetch::FetchError::Refused)?;
        self.check_with(transport, settings, current, target, &key, now)
    }

    /// [`CheckLog::check`] with the key the caller names (the tests' seam).
    pub fn check_with(
        &self,
        transport: &impl crate::fetch::Transport,
        settings: &UpdateSettings,
        current: &Version,
        target: &str,
        key: &crate::verify::PublicKey,
        now: u64,
    ) -> Result<crate::fetch::Check, crate::fetch::FetchError> {
        let found = crate::fetch::check_fresh_with(
            transport,
            settings,
            current,
            target,
            key,
            now,
            self.highest_seen().as_ref(),
        )?;
        // A record that cannot be written leaves the old floor: the safe half.
        let _ = self.record_seen(&found.manifest.version);
        Ok(found)
    }

    fn write(&self, epoch: Option<u64>, seen: Option<Version>) -> Result<(), io::Error> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut text = String::new();
        if let Some(epoch) = epoch {
            text.push_str(&format!(
                "epoch={epoch}
"
            ));
        }
        if let Some(seen) = seen {
            text.push_str(&format!(
                "seen={seen}
"
            ));
        }
        write_atomic_detailed(&self.path, text.as_bytes())
            .map_err(|error| io::Error::other(error.to_string()))
    }
}
