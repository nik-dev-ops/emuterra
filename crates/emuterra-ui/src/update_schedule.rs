//! The window's **scheduled** update check.
//!
//! ## What this is
//!
//! The updater's rules are in [`emuterra_update`] and the panel's facts are in
//! [`crate::update_panel`]; what was missing was the thing that **asks by
//! itself**. This module is that, and it is deliberately small: it decides
//! *when* the window asks, it holds the worker that is asking, and it remembers
//! that it asked.
//!
//! ```text
//! start ──due?──▶ a thread asks ──▶ the tick reads the answer
//!                    │                        (logged, not shown)
//!                    ▼
//!          remember the attempt
//!        (in memory, and in a file)
//! ```
//!
//! ## The three rules, and where each one lives
//!
//! 1. **the interval** — [`UpdateSettings::check_due`] and
//!    [`UpdateSettings::next_check_at`], which are pure functions of the
//!    settings, the moment of the last check and the moment now;
//! 2. **the moment of the last check** — [`CheckLog`], a file in the program's
//!    own update directory, so a check that happened before this run still
//!    counts and the person's `update.check_interval_h` means what it says;
//! 3. **the attempt** — remembered **twice**, and the schedule waits for the
//!    later of the two: in memory, the moment the request goes out, and in the
//!    record for the next start to read. A failed check is a check that
//!    happened, and a window that asked again on the next frame would be a
//!    window that retried on every frame while a server was down — which is
//!    exactly what it did when the record could not be written. The write of the
//!    record is retried on its own clock ([`RECORD_RETRY_AFTER`]) and never as a
//!    reason to ask again.
//!
//! ## The check never waits
//!
//! The window's thread draws; it does not wait for a server. So the request
//! runs on a thread of its own and reaches the window through a channel that
//! the tick drains — the same shape as the panel's own check
//! ([`crate::update_panel::spawn_check`]) and the rotation's worker.
//!
//! ## What the scheduled check does **not** do
//!
//! It does not **install**: installing always asks
//! ([`crate::update_panel::install_step`]), and a build that replaced itself
//! because a timer went off would be a build nobody consented to. It does not
//! **open a panel** and it does not **write to the status strip**: what it found
//! is in [`crate::update_panel::UpdateFacts`] the next time the person opens
//! *Help → Check for updates…*, and the sentence about a failure goes to the
//! log, where a person who looks for it will find it.

use crate::update_panel::{CheckOutcome, UpdateCheckError, UpdateFacts};
use emuterra_update::{CheckLog, UpdateSettings};
use std::sync::mpsc::Receiver;

/// The door a scheduled check goes out through.
///
/// It takes the panel's facts — the server, the channel — and answers the
/// worker's inbox, or `None` when there is nobody to ask. The product's own is
/// [`crate::update_panel::spawn_check`], and a proof hands another one over so
/// that the flow is proved **without a server behind it**.
pub type Starter = Box<
    dyn Fn(&UpdateFacts) -> Option<Receiver<Result<CheckOutcome, UpdateCheckError>>> + Send + Sync,
>;

/// The sentence for a worker that ended without ever answering.
///
/// It is a **reason** and not a catalogue string, for the same reason a fetch
/// error is one: the panel shows it inside its own sentence — the
/// *cannot check for updates* line — and a translated fragment inside a
/// translated sentence is two languages.
pub const DISCONNECTED: &str = "the update check ended without an answer";

/// The window's clock, in the unit the schedule keeps time in.
///
/// Seconds since the epoch, because that is what the record holds and what
/// [`UpdateSettings::check_due`] is handed. A proof does not call this: it
/// hands the schedule a moment of its own, because an interval is hours and a
/// test that waited for one would be a test that timed out.
#[must_use]
pub fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

/// How long the schedule waits between two tries at **writing its record**.
///
/// The attempt is remembered in memory the moment it is made, so a record the
/// disk would not take costs nothing but the memory of the **next run**.
///
/// A **bound and not a setting**: the schema names no key for it, and a person
/// has no opinion about how fast the program recovers its own record.
pub const RECORD_RETRY_AFTER: u64 = 60;

/// What the last scheduled check said.
///
/// The three answers are the three the update page can show, and they are kept
/// apart because a failure is not "up to date": the page that printed "nothing
/// newer to install" beside a fetch error was the finding this enum exists to
/// prevent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastCheck {
    /// The server offers this version.
    Available(String),
    /// The server answered and offers nothing newer.
    UpToDate,
    /// The check could not be made, and this is why.
    Failed(String),
}

impl LastCheck {
    /// The scheduled check's answer, as the panel's facts take it.
    ///
    /// `facts.available` is the version on offer and `facts.error` the reason
    /// there is none, and the two are never both set: the sentence the page
    /// prints is one of the three above and not a mixture.
    pub fn apply(&self, facts: &mut crate::update_panel::UpdateFacts) {
        facts.checked = true;
        match self {
            LastCheck::Available(version) => {
                facts.available = Some(version.clone());
                facts.error = None;
            }
            LastCheck::UpToDate => {
                facts.available = None;
                facts.error = None;
            }
            LastCheck::Failed(why) => {
                facts.available = None;
                facts.error = Some(why.clone());
            }
        }
    }
}

/// The window's scheduled check.
#[derive(Debug)]
pub struct Scheduler {
    /// The file the moment of the last check is kept in.
    log: CheckLog,
    /// The worker that is asking, when one is.
    running: Option<Receiver<Result<CheckOutcome, UpdateCheckError>>>,
    /// What the last scheduled check said.
    last: Option<LastCheck>,
    /// The moment of the last attempt **this run** made, kept in memory
    /// whatever the file says.
    ///
    /// The record is the memory of the **next** start; this is the memory of
    /// the one that is running, and it is the reason an unwritable record
    /// costs a person one check per interval and not one per frame.
    attempted: Option<u64>,
    /// The attempt the record does **not** hold — retried on its own clock, by
    /// [`Scheduler::retry_record`], and cleared the moment the write works.
    unsaved: Option<u64>,
    /// The moment the unsaved attempt was last written at.
    last_retry: Option<u64>,
}

impl Scheduler {
    /// The scheduler over the record in `path`.
    pub fn new(path: impl Into<std::path::PathBuf>) -> Scheduler {
        Scheduler {
            log: CheckLog::new(path),
            running: None,
            last: None,
            attempted: None,
            unsaved: None,
            last_retry: None,
        }
    }

    /// The moment of the last check the program made — `None` when it has never
    /// made one.
    ///
    /// The **later** of the two memories: what this run remembers and what the
    /// record holds. A record from an older run is the memory of a check this
    /// window did not make, and an attempt this window made is a check the
    /// record may not have lost yet — the schedule waits for whichever of the
    /// two says the interval is not over.
    #[must_use]
    pub fn last_check(&self) -> Option<u64> {
        match (self.attempted, self.log.last_check()) {
            (Some(made), Some(written)) => Some(made.max(written)),
            (made, written) => made.or(written),
        }
    }

    /// Whether a scheduled check is in flight.
    ///
    /// The window has to wake at the frame cap for it, because its answer
    /// arrives on a thread of its own and the thread does not wake the window.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// What the last scheduled check said, if one has answered in this run.
    #[must_use]
    pub fn last(&self) -> Option<&LastCheck> {
        self.last.as_ref()
    }

    /// Whether the window must ask **now**.
    ///
    /// The rule is the crate's, and the in-flight check is the window's: a
    /// window does not start a second request while the first one is still on
    /// its way, however long the server takes.
    #[must_use]
    pub fn due(&self, settings: &UpdateSettings, now: u64) -> bool {
        !self.is_running() && settings.check_due(self.last_check(), now)
    }

    /// The moment of the next check, or `None` when the window never asks on
    /// its own. This is the deadline the loop sleeps until.
    #[must_use]
    pub fn next_check_at(&self, settings: &UpdateSettings, now: u64) -> Option<u64> {
        settings.next_check_at(self.last_check(), now)
    }

    /// Makes the attempt: the request goes out, and the moment it went out is
    /// remembered **twice** — in this run's memory at once, and in the record
    /// for the next start to read.
    ///
    /// `spawn` is the request itself and it answers `None` when there is nobody
    /// to ask — a window with no server named starts no thread and writes no
    /// record, because a check that was never made must not buy an interval of
    /// silence. An attempt that *was* made is remembered whatever the disk
    /// does with it: that is what makes a server that is down cost one request
    /// per interval and not one per frame.
    ///
    /// The answer is whether a worker is now running.
    pub fn start(
        &mut self,
        settings: &UpdateSettings,
        now: u64,
        spawn: impl FnOnce() -> Option<Receiver<Result<CheckOutcome, UpdateCheckError>>>,
    ) -> bool {
        if !self.due(settings, now) {
            return false;
        }
        let Some(worker) = spawn() else {
            return false;
        };
        // The attempt is **remembered** the moment it is made.
        self.attempted = Some(now);
        if let Err(error) = self.log.record(now) {
            // The write is retried **separately** — see [`RECORD_RETRY_AFTER`].
            self.unsaved = Some(now);
            self.last_retry = Some(now);
            tracing::warn!(error = %error, "the record of the update check could not be written; the attempt is remembered in memory and the write is tried again");
        } else {
            self.unsaved = None;
        }
        self.running = Some(worker);
        true
    }

    /// Writes the attempt the record does not hold, when the record can take
    /// it again.
    ///
    /// This is the persistence half of the rule, on its own clock: the window's
    /// tick calls it every frame and it does nothing until
    /// [`RECORD_RETRY_AFTER`] has passed since the last try. `true` when this
    /// call wrote the record.
    pub fn retry_record(&mut self, now: u64) -> bool {
        let Some(moment) = self.unsaved else {
            return false;
        };
        if self
            .last_retry
            .is_some_and(|then| now.saturating_sub(then) < RECORD_RETRY_AFTER)
        {
            return false;
        }
        self.last_retry = Some(now);
        match self.log.record(moment) {
            Ok(()) => {
                self.unsaved = None;
                tracing::info!(
                    moment,
                    "the record of the update check was written after all"
                );
                true
            }
            Err(error) => {
                tracing::debug!(
                    error = %error,
                    "the record of the update check is still not writable"
                );
                false
            }
        }
    }

    /// What the worker said, when it has said something.
    ///
    /// It is read with a **non-blocking** `try_recv` and it is the only place
    /// the channel is read, so the window's frame never waits for a server. The
    /// answer is logged — a check nobody saw fail is a check that failed
    /// silently — and kept for the update page.
    pub fn drain(&mut self) -> Option<LastCheck> {
        let worker = self.running.as_ref()?;
        let answer = match worker.try_recv() {
            Ok(Ok(outcome)) => match outcome.version {
                Some(version) => LastCheck::Available(version),
                None => LastCheck::UpToDate,
            },
            Ok(Err(reason)) => LastCheck::Failed(reason.to_string()),
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                // The worker died without an answer. It is a failure like any
                // other, and it is retried at the next interval.
                LastCheck::Failed(DISCONNECTED.to_string())
            }
        };
        self.running = None;
        match &answer {
            LastCheck::Available(version) => {
                tracing::info!(version = %version, "the scheduled check found a newer version");
            }
            LastCheck::UpToDate => tracing::debug!("the scheduled check found nothing newer"),
            LastCheck::Failed(why) => {
                tracing::warn!(
                    error = %why,
                    "the scheduled update check failed; it is tried again at the next interval"
                );
            }
        }
        self.last = Some(answer.clone());
        Some(answer)
    }
}
