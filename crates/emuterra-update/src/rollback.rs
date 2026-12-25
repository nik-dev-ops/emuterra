//! The **rollback** — what happens when the new build never draws.
//!
//! ## The rule
//!
//! *"Install is staged: download beside, verify, swap on next start, keep the
//! previous version as `previous/`; if the new version does not reach 'first frame
//! drawn' within one start (a marker file it writes), the launcher rolls back."*
//!
//! Three files and **one** question:
//!
//! ```text
//! <root>/previous/<name>        the version the swap replaced (the staging keeps it)
//! <root>/rollback.pending       the record: a swap happened, the new build must draw
//! <root>/first-frame            the marker the program writes when its window draws
//! ```
//!
//! The question is **"is the marker there?"** and it has exactly two answers:
//!
//! - the marker is **there** — the new build drew, it works, and the previous
//!   version is **kept** (once);
//! - the marker is **not** there — the new build never drew, it is put back to
//!   where it was, and the previous version is the program again.
//!
//! ## Why the marker is a file and not a flag
//!
//! Because the program that has to answer the question **cannot be trusted to
//! answer it**: the case the rollback exists for is a build that **crashes
//! before its first frame**, and a crashed process cannot write a file that
//! says "I am fine". So the file is written by the **window** when it draws,
//! and the thing that reads it is somebody **outside** the program — the
//! launcher, which starts the program and outlives it.
//!
//! ## Why the marker is cleared when a build is armed
//!
//! Because the marker must mean **"this run drew"** and not **"some run drew
//! once"**. A marker left over from a run that worked would keep a build that
//! crashes on its first frame from being rolled back — which is exactly the
//! case the rollback is for. So arming the rollback (the moment a swap puts a
//! new build in place) **removes** the marker, and the new build has to write
//! it again.
//!
//! ## What the module does **not** do
//!
//! - it does not **start** the program: a launcher does that, and a launcher
//!   is a program of its own (the crate is sans-IO: it starts no process, no
//!   thread, and reads no clock);
//! - it does not **swap**: the staging does that, and the rollback uses the
//!   `previous/` the staging keeps;
//! - it does not **decide** whether an update is wanted: that is
//!   [`crate::decide`], and a rollback of its own is a **named** thing —
//!   [`crate::decide_rollback`].
//!
//! ## The `keep_previous` setting
//!
//! `update.keep_previous` (default **true**) says whether the previous
//! version is kept at all. When it is **off** there is nothing to go back to,
//! and the rollback says so — it does not pretend to have rolled back.

use crate::manifest::Version;
use crate::stage::{create_private_dir, is_plain_component, Staging};
use crate::verify::sha256_hex;
use emuterra_fsutil::{write_atomic_detailed, FsError};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// The rollback: what happens when the new build never draws.
///
/// The **staging** is the thing it shares the layout with — the `previous/`
/// directory is the staging's, and the rollback asks it where the replaced
/// build is instead of writing the rule a second time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rollback {
    staging: Staging,
    keep_previous: bool,
}

impl Rollback {
    /// A rollback for the staging `staging`, keeping the previous version
    /// when `keep_previous` is true.
    pub fn new(staging: Staging, keep_previous: bool) -> Rollback {
        Rollback {
            staging,
            keep_previous,
        }
    }

    /// The root of the update area.
    pub fn root(&self) -> &Path {
        self.staging.root()
    }

    /// The file of the program this rollback is about.
    pub fn program(&self) -> &Path {
        self.staging.program()
    }

    /// Whether the previous version is kept at all.
    pub fn keeps_previous(&self) -> bool {
        self.keep_previous
    }

    /// The file the **marker** lives in — the file the program writes when
    /// its window draws.
    pub fn marker_path(&self) -> PathBuf {
        self.root().join("first-frame")
    }

    /// The file the **record** of a pending rollback lives in.
    pub fn pending_path(&self) -> PathBuf {
        self.root().join("rollback.pending")
    }

    /// The file the version the swap replaced is kept in.
    pub fn previous_path(&self, name: &str) -> PathBuf {
        self.staging.previous_path(name)
    }

    /// **Arms** the rollback: a swap put a new build in place, and it has to
    /// prove itself within this start.
    ///
    /// The record says which version is waiting and under which name the
    /// replaced build is kept, and the **marker is removed** — the new build
    /// has to write it again, because the marker of an earlier run says
    /// nothing about this one.
    ///
    /// When the person does not want the previous version kept
    /// (`update.keep_previous` is off), the kept build is **removed** here: a
    /// rollback that cannot happen is better than a rollback that pretends.
    pub fn arm(&self, version: &Version, name: &str) -> Result<(), RollbackError> {
        if !is_plain_component(name) {
            return Err(RollbackError::BadName(name.to_string()));
        }
        let root = self.root();
        create_private_dir(root)
            .map_err(|e| RollbackError::io("cannot create the update directory", root, e))?;

        // What the kept build must be when it is put back: its size and hash
        // **now**, while it is the build the swap kept (SEC-B-5).
        let kept = fs::read(self.staging.previous_path(name)).ok();

        if !self.keep_previous {
            let previous = self.staging.previous_path(name);
            if let Some(parent) = previous.parent() {
                if parent.is_dir() {
                    let _ = fs::remove_dir_all(parent);
                }
            }
        }

        let record = Record {
            version: version.clone(),
            name: name.to_string(),
            previous: kept
                .filter(|_| self.keep_previous)
                .map(|bytes| (bytes.len() as u64, sha256_hex(&bytes))),
        };
        write_atomic_detailed(&self.pending_path(), record.to_text().as_bytes())
            .map_err(RollbackError::Fs)?;

        // The marker of an **earlier** run says nothing about this one: a
        // build that crashes on its first frame must not be kept by a file
        // another build wrote.
        let _ = fs::remove_file(self.marker_path());

        Ok(())
    }

    /// The rollback that is waiting, if there is one.
    ///
    /// A record that cannot be read is **not** a pending rollback: the file is
    /// left where it is and the program says nothing about it, because a
    /// half-written record must not name a rollback that is not there.
    pub fn pending(&self) -> Option<PendingRollback> {
        let record = Record::read(&self.pending_path())?;
        Some(PendingRollback {
            version: record.version,
            name: record.name,
            previous: record.previous,
        })
    }

    /// **Writes the marker** — the program calls this when its window has
    /// drawn its first frame.
    ///
    /// It writes **only when a rollback is pending**: a program that was never
    /// swapped into place has nothing to prove, and a marker nobody asked for
    /// is a file nobody has to look at.
    ///
    /// The answer is whether the marker was written.
    pub fn mark_first_frame(&self) -> Result<bool, RollbackError> {
        if self.pending().is_none() {
            return Ok(false);
        }
        let marker = self.marker_path();
        if let Some(parent) = marker.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| RollbackError::io("cannot create the update directory", parent, e))?;
        }
        write_atomic_detailed(&marker, b"drawn\n").map_err(RollbackError::Fs)?;
        Ok(true)
    }

    /// Whether the marker is there — whether the new build drew.
    pub fn drew(&self) -> bool {
        self.marker_path().is_file()
    }

    /// The **answer**: what the rollback does about the build that is in
    /// place.
    ///
    /// - the marker is there → the build works: the previous version is
    ///   **kept** (once — the record is gone, so the next start does not
    ///   answer the same question again), and it is removed when the person
    ///   does not want it kept;
    /// - the marker is **not** there → the build never drew: the version the
    ///   swap replaced goes back over the program, and the answer says so;
    /// - there is **nothing to go back to** → the answer says that too, rather
    ///   than reporting a rollback that did not happen.
    pub fn resolve(&self) -> Result<Outcome, RollbackError> {
        let Some(pending) = self.pending() else {
            return Ok(Outcome::Nothing);
        };

        if self.drew() {
            let _ = fs::remove_file(self.pending_path());
            if !self.keep_previous {
                let previous = self.previous_path(&pending.name);
                if let Some(parent) = previous.parent() {
                    if parent.is_dir() {
                        let _ = fs::remove_dir_all(parent);
                    }
                }
            }
            return Ok(Outcome::Kept {
                version: pending.version,
            });
        }

        let previous = self.previous_path(&pending.name);
        if !previous.is_file() {
            return Ok(Outcome::NoPrevious {
                version: pending.version,
            });
        }

        // **Verified again, right before it is copied** (SEC-B-5): the kept
        // build sat in a directory since the swap. The bytes that are checked
        // are the bytes that are written.
        let bytes = fs::read(&previous)
            .map_err(|e| RollbackError::io("cannot read the kept build", &previous, e))?;
        let recorded = pending.previous.as_ref();
        if recorded
            .is_none_or(|(size, hash)| *size != bytes.len() as u64 || *hash != sha256_hex(&bytes))
        {
            return Err(RollbackError::Changed { path: previous });
        }
        write_atomic_detailed(self.program(), &bytes).map_err(RollbackError::Fs)?;
        let _ = fs::remove_file(self.pending_path());

        Ok(Outcome::RolledBack {
            version: pending.version,
            restored: previous,
        })
    }
}

/// A rollback that is waiting for the new build to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRollback {
    /// The version that is in place and has to prove itself.
    pub version: Version,
    /// The name the replaced build is kept under.
    pub name: String,
    /// The size and SHA-256 (hex) the kept build had when the rollback was
    /// armed — what it must still be when it is put back.
    pub previous: Option<(u64, String)>,
}

/// What the rollback did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing was pending: the program is the one it always was.
    Nothing,
    /// The new build drew: it works, and the previous version is kept.
    Kept {
        /// The version that drew.
        version: Version,
    },
    /// The new build never drew: the replaced version is the program again.
    RolledBack {
        /// The version that never drew.
        version: Version,
        /// The file the replaced build was restored from.
        restored: PathBuf,
    },
    /// The new build never drew, and there was **nothing to go back to**.
    ///
    /// The answer is honest about it: the program stays as it is, because
    /// there is no older build to put back.
    NoPrevious {
        /// The version that never drew.
        version: Version,
    },
}

impl Outcome {
    /// The sentence the launcher tells the person.
    pub fn reason(&self) -> String {
        match self {
            Outcome::Nothing => "there was no update to roll back".to_string(),
            Outcome::Kept { version } => {
                format!("version {version} started and the previous version is kept")
            }
            Outcome::RolledBack { version, .. } => {
                format!("version {version} never started and was rolled back")
            }
            Outcome::NoPrevious { version } => format!(
                "version {version} never started and there is no previous version to go back to"
            ),
        }
    }

    /// Whether the program was put back to the version it had.
    pub fn rolled_back(&self) -> bool {
        matches!(self, Outcome::RolledBack { .. })
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason())
    }
}

/// What the rollback can refuse.
#[derive(Debug)]
pub enum RollbackError {
    /// A file could not be written or moved.
    Fs(FsError),
    /// A directory could not be created.
    Io {
        /// The path in question.
        path: PathBuf,
        /// What the system said.
        message: String,
    },
    /// The name is not one plain file name (SEC-B-5).
    BadName(String),
    /// The kept build is not the one the rollback was armed with: it changed
    /// after it was kept (SEC-B-5).
    Changed {
        /// The kept build.
        path: PathBuf,
    },
}

impl RollbackError {
    /// An I/O fault with the path it happened at.
    fn io(op: &'static str, path: &Path, source: std::io::Error) -> RollbackError {
        RollbackError::Io {
            path: path.to_path_buf(),
            message: format!("{op}: {source}"),
        }
    }
}

impl fmt::Display for RollbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RollbackError::Fs(error) => write!(f, "{error}"),
            RollbackError::Io { path, message } => write!(f, "{message} (`{}`)", path.display()),
            RollbackError::BadName(name) => {
                write!(f, "the build name {name:?} is not one plain file name")
            }
            RollbackError::Changed { path } => write!(
                f,
                "the kept build `{}` changed after it was kept and was not restored",
                path.display()
            ),
        }
    }
}

impl std::error::Error for RollbackError {}

/// The record of a pending rollback: which version is in place, and under
/// which name the replaced build is kept.
///
/// A small **text** file (`key=value` per line) and not a second format: a
/// person who looks at the update directory can read it with `cat`.
struct Record {
    version: Version,
    name: String,
    /// The kept build's size and SHA-256, when there was one to keep.
    previous: Option<(u64, String)>,
}

impl Record {
    /// The record as text.
    fn to_text(&self) -> String {
        let mut text = format!("version={}\nname={}\n", self.version, self.name);
        if let Some((size, hash)) = &self.previous {
            text.push_str(&format!("previous_size={size}\nprevious_sha256={hash}\n"));
        }
        text
    }

    /// The record of a pending rollback — or `None` when the file is not one.
    fn read(path: &Path) -> Option<Record> {
        let text = fs::read_to_string(path).ok()?;
        let mut version = None;
        let mut name = None;
        let mut size = None;
        let mut hash = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "version" => version = Version::parse(value.trim()).ok(),
                "name" => name = Some(value.to_string()).filter(|n| is_plain_component(n)),
                "previous_size" => size = value.trim().parse::<u64>().ok(),
                "previous_sha256" => hash = Some(value.trim().to_string()),
                _ => {}
            }
        }
        Some(Record {
            version: version?,
            name: name?,
            previous: size.zip(hash),
        })
    }
}
