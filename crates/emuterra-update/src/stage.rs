//! The **staging** — where a verified download waits for the next start.
//!
//! ## What "staged" means
//!
//! *"Install is staged: download beside, verify, swap on next start, keep the
//! previous version as `previous/`."* Four steps, and **the order is the
//! rule**:
//!
//! 1. the download is written to a **part file** — a file that is not a
//!    staged file, that nothing reads, and that a killed process may leave
//!    behind without anybody being able to mistake it for an install;
//! 2. the bytes are **verified** against the manifest (the size first, then
//!    the SHA-256) — a download that is not the artefact the manifest names
//!    never becomes a staged file, and the part file goes with it;
//! 3. the part file is **renamed** into the staged name, and a small record
//!    (`meta`) says which version is waiting;
//! 4. at the **next start** the swap puts the staged file where the program
//!    lives and keeps the version it replaced in `previous/`.
//!
//! ## The layout
//!
//! ```text
//! <root>/staged/<version>/<name>        the verified download
//! <root>/staged/<version>/<name>.part   the download in progress
//! <root>/staged/<version>/meta          the record: version, name, size, hash
//! <root>/previous/<name>                the version the swap replaced
//! ```
//!
//! The root is an **argument** and not a path the crate knows: the crate
//! depends on no crate of ours, so it does not know where the program's files
//! are, and the product hands the staging area over.
//!
//! The **program** is an argument too — the file the staging stages *for*.
//! The staging knows it so that the swap is the staging's own business: the
//! product says "the next start happened", and the staging puts the staged
//! build where the program is and keeps the one it replaced.
//!
//! ## Why the files are written the way they are
//!
//! The **atomic write** is the tree's own ([`emuterra_fsutil`]): a temporary
//! file in the same directory, `fsync`, then `rename`. The name of the
//! temporary file and the permission of the finished one are a **contract**
//! about how a file is written to disk, and two writers with two temporary
//! file names are two writers that overwrite each other. So the staging uses
//! the shared machinery and does not write a file of its own way.
//!
//! ## What the staging does **not** do
//!
//! - it does not **install** anything: the swap is the install, and the swap
//!   is what the next start performs;
//! - it does not **roll back**: the version the swap replaced is **kept** in
//!   `previous/`, and the rollback that uses it lives elsewhere;
//! - it does not **decide** whether an update is wanted: that is
//!   [`crate::decide`], and installing always asks.
//!
//! [`emuterra_fsutil`]: https://docs.rs/emuterra-fsutil

use crate::manifest::{Artefact, Version};
use crate::verify::{verify_artefact, UpdateError};
use emuterra_fsutil::{copy_atomic_detailed, restrict_to_owner, write_atomic_detailed, FsError};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Whether `name` is **one plain file name**: not empty, no separator, not
/// `.` or `..`, no drive prefix or stream colon.
///
/// The record's name is joined onto a directory, so a name that is a path
/// would name a file outside the staging directory (SEC-B-5).
pub(crate) fn is_plain_component(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.contains(['/', '\\', ':', '\0']) {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

/// Creates `dir` (and any missing parents) **owner-only**, and gives it the
/// owner-only permission again once it exists.
///
/// Unix creates with mode `0700` (the permission is a fact of creation);
/// Windows applies the protected owner-only DACL through
/// [`restrict_to_owner`], which marks a directory inheritable so the files
/// written inside it stay private (SEC-B-5).
pub(crate) fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    restrict_to_owner(dir).map_err(|e| std::io::Error::other(e.to_string()))
}

/// The staging area: where a verified download waits for the next start.
///
/// The area is a **directory the caller names** — the product's data
/// directory in the end (`<data>/updates`), and a temporary directory in the
/// tests. Nothing in this crate decides where it is, and the **program** the
/// staging is for is named beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staging {
    root: PathBuf,
    program: PathBuf,
}

impl Staging {
    /// A staging area under `root`, for the program at `program`.
    ///
    /// The two paths are the whole of what the staging knows about the
    /// machine: where the update waits, and what it will replace.
    pub fn new(root: impl Into<PathBuf>, program: impl Into<PathBuf>) -> Staging {
        Staging {
            root: root.into(),
            program: program.into(),
        }
    }

    /// The root of the staging area.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The file of the program this staging stages for.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The directory the staged versions live in.
    pub fn staged_root(&self) -> PathBuf {
        self.root.join("staged")
    }

    /// The directory one version is staged in.
    ///
    /// The **version is the directory's name**, so a person who looks at the
    /// directory sees which version is waiting without opening a file.
    pub fn staged_dir(&self, version: &Version) -> PathBuf {
        self.staged_root().join(version.to_string())
    }

    /// The file a download is written to **before** it is verified.
    pub fn part_path(&self, version: &Version, name: &str) -> PathBuf {
        self.staged_dir(version).join(format!("{name}.part"))
    }

    /// The file the staged artefact lives in.
    pub fn staged_path(&self, version: &Version, name: &str) -> PathBuf {
        self.staged_dir(version).join(name)
    }

    /// The file the record of a staged version lives in.
    pub fn meta_path(&self, version: &Version) -> PathBuf {
        self.staged_dir(version).join("meta")
    }

    /// The file the version the swap replaced is kept in.
    pub fn previous_path(&self, name: &str) -> PathBuf {
        self.root.join("previous").join(name)
    }

    /// Stages a downloaded artefact: writes it beside, verifies it, and leaves
    /// it waiting for the next start.
    ///
    /// The bytes are **verified** before they are staged, and a refusal
    /// removes the part file: a download that is not the artefact the
    /// manifest names leaves **nothing** behind that could be mistaken for an
    /// install.
    ///
    /// **One** update is ever pending. A second staging removes the first,
    /// because "the next start" must not have two answers — and the version
    /// that was staged is the version the person was offered.
    pub fn stage(
        &self,
        version: &Version,
        entry: &Artefact,
        bytes: &[u8],
    ) -> Result<Staged, StageError> {
        if !is_plain_component(&entry.name) {
            return Err(StageError::BadName(entry.name.clone()));
        }
        let dir = self.staged_dir(version);
        create_private_dir(&self.root)
            .map_err(|e| StageError::io("cannot create the update directory", &self.root, e))?;
        create_private_dir(&dir)
            .map_err(|e| StageError::io("cannot create the staging directory", &dir, e))?;
        self.remove_other_versions(version)?;

        let part = self.part_path(version, &entry.name);
        write_atomic_detailed(&part, bytes).map_err(StageError::Fs)?;

        // The verification is the **gate**: the part file becomes the staged
        // file only when the bytes are the ones the manifest names.
        if let Err(error) = verify_artefact(bytes, entry) {
            let _ = fs::remove_file(&part);
            return Err(StageError::Refused(error));
        }

        let staged = self.staged_path(version, &entry.name);
        fs::rename(&part, &staged)
            .map_err(|e| StageError::io("cannot publish the staged download", &staged, e))?;

        let record = Record {
            version: version.clone(),
            name: entry.name.clone(),
            size: entry.size,
            sha256: entry.sha256.clone(),
        };
        let meta = self.meta_path(version);
        write_atomic_detailed(&meta, record.to_text().as_bytes()).map_err(StageError::Fs)?;

        Ok(Staged {
            version: version.clone(),
            path: staged,
            size: entry.size,
            sha256: entry.sha256.clone(),
        })
    }

    /// The update waiting for the next start, if there is one.
    ///
    /// A staged version is one that has a **record** and the file the record
    /// names. A directory without a record, or with a record whose file is
    /// gone, is **not** a staged update: it is a leftover, and the program
    /// says nothing about it.
    ///
    /// When more than one version is staged — which [`Staging::stage`]
    /// prevents, and which a crash between two stagings could leave — the
    /// **newest** one is the one that waits: a person is offered the newest
    /// build, and the older one is not installed behind their back.
    pub fn pending(&self) -> Option<Pending> {
        let entries = fs::read_dir(self.staged_root()).ok()?;
        let mut best: Option<Pending> = None;
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let Some(record) = Record::read(&dir.join("meta")) else {
                continue;
            };
            let path = dir.join(&record.name);
            if !is_plain_component(&record.name) || !path.is_file() {
                continue;
            }
            let candidate = Pending {
                version: record.version.clone(),
                path,
                name: record.name.clone(),
                size: record.size,
                sha256: record.sha256.clone(),
            };
            best = match best {
                Some(current) if current.version >= candidate.version => Some(current),
                _ => Some(candidate),
            };
        }
        best
    }

    /// The swap the **next start** performs.
    ///
    /// The staged file takes the place of the program, and the version it
    /// replaced is kept in `previous/` — the file the rollback uses, and the
    /// reason the swap is not a plain overwrite.
    ///
    /// Nothing is swapped when nothing is staged: the answer is `None`, and
    /// the program starts as it always does.
    ///
    /// **The swap happens at the next start and not during the run** — the
    /// program is running, and on Windows its own file cannot be replaced
    /// while it runs. That is the whole reason the install is staged.
    pub fn swap(&self) -> Result<Option<Swapped>, StageError> {
        let Some(pending) = self.pending() else {
            return Ok(None);
        };
        let target = &self.program;

        let previous = self.previous_path(&pending.name);
        let had_target = target.is_file();
        if had_target {
            if let Some(parent) = previous.parent() {
                create_private_dir(parent).map_err(|e| {
                    StageError::io("cannot create the previous directory", parent, e)
                })?;
            }
        }

        // **Verified again, right before it is installed** (SEC-B-5): the
        // file was checked when it was staged, but it sat in a directory
        // until now. The bytes that are checked are the bytes that are
        // written — nothing is read a second time between the two.
        let bytes = fs::read(&pending.path)
            .map_err(|e| StageError::io("cannot read the staged file", &pending.path, e))?;
        let entry = Artefact {
            name: pending.name.clone(),
            url: String::new(),
            size: pending.size,
            sha256: pending.sha256.clone(),
        };
        if let Err(error) = verify_artefact(&bytes, &entry) {
            return Err(StageError::Changed {
                path: pending.path.clone(),
                error,
            });
        }

        if had_target {
            // The version that is being replaced is **kept**: the rollback
            // needs it, and a swap that threw the old build away would make
            // a bad new build permanent.
            copy_atomic_detailed(target, &previous).map_err(StageError::Fs)?;
        }

        write_atomic_detailed(target, &bytes).map_err(StageError::Fs)?;

        // The staged copy is gone: the swap happened, and there is nothing
        // left to swap on the next start.
        let _ = fs::remove_dir_all(self.staged_dir(&pending.version));

        Ok(Some(Swapped {
            version: pending.version.clone(),
            name: pending.name.clone(),
            previous: if had_target { Some(previous) } else { None },
        }))
    }

    /// Removes everything that is staged — the answer to "do not install
    /// this".
    ///
    /// The previous version is **kept**: it is not part of the staging, and
    /// the rollback needs it.
    pub fn clear(&self) -> Result<(), StageError> {
        let root = self.staged_root();
        if root.is_dir() {
            fs::remove_dir_all(&root)
                .map_err(|e| StageError::io("cannot remove the staged files", &root, e))?;
        }
        Ok(())
    }

    /// Removes every staged version but this one.
    fn remove_other_versions(&self, keep: &Version) -> Result<(), StageError> {
        let root = self.staged_root();
        let Ok(entries) = fs::read_dir(&root) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() || dir == self.staged_dir(keep) {
                continue;
            }
            fs::remove_dir_all(&dir)
                .map_err(|e| StageError::io("cannot remove the older staged version", &dir, e))?;
        }
        Ok(())
    }
}

/// A download that is waiting for the next start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    /// The version that was staged.
    pub version: Version,
    /// The file the verified download lives in.
    pub path: PathBuf,
    /// How many bytes it has.
    pub size: u64,
    /// The SHA-256 the manifest names, in hex.
    pub sha256: String,
}

/// The update waiting for the next start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The version that is waiting.
    pub version: Version,
    /// The file the verified download lives in.
    pub path: PathBuf,
    /// The name of the artefact — the file name it is published under.
    pub name: String,
    /// How many bytes it has.
    pub size: u64,
    /// The SHA-256 the manifest names, in hex.
    pub sha256: String,
}

/// What the swap did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swapped {
    /// The version that was put in place.
    pub version: Version,
    /// The name the artefact is published under — and the name the replaced
    /// version is kept under in `previous/`.
    ///
    /// The rollback needs it to find the build it puts back,
    /// and a caller that has to guess the name would guess it wrong.
    pub name: String,
    /// The file the replaced version was kept in — `None` when there was no
    /// file to replace.
    pub previous: Option<PathBuf>,
}

/// What the staging can refuse.
#[derive(Debug)]
pub enum StageError {
    /// A file could not be written, moved or removed.
    Fs(FsError),
    /// A directory could not be read or created.
    Io {
        /// The path in question.
        path: PathBuf,
        /// What the system said.
        message: String,
    },
    /// The download is **not** the artefact the manifest names.
    ///
    /// The updater's own refusal ([`UpdateError`]) is carried as it is, so
    /// that the reason — a size that differs, a hash that differs by one —
    /// is not lost on the way out.
    Refused(UpdateError),
    /// The artefact's name is not one plain file name (SEC-B-5).
    BadName(String),
    /// The staged file is **not** the bytes the record names: it changed
    /// after it was verified (SEC-B-5).
    Changed {
        /// The staged file.
        path: PathBuf,
        /// Which check it failed — the size or the hash.
        error: UpdateError,
    },
}

impl StageError {
    /// An I/O fault with the path it happened at.
    fn io(op: &'static str, path: &Path, source: std::io::Error) -> StageError {
        StageError::Io {
            path: path.to_path_buf(),
            message: format!("{op}: {source}"),
        }
    }
}

impl fmt::Display for StageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StageError::Fs(error) => write!(f, "{error}"),
            StageError::Io { path, message } => write!(f, "{message} (`{}`)", path.display()),
            StageError::Refused(error) => write!(f, "{error}"),
            StageError::BadName(name) => {
                write!(f, "the artefact name {name:?} is not one plain file name")
            }
            StageError::Changed { path, error } => write!(
                f,
                "the staged file `{}` changed after it was verified and was not installed: {error}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for StageError {}

/// The record of a staged version: what is waiting, and what it must be.
///
/// The record is a small **text** file (`key=value` per line) and not a
/// second format: a person who looks at the staging directory can read it
/// with `cat`, and a program that reads it does not need a parser for
/// anything but a line and an `=`.
struct Record {
    version: Version,
    name: String,
    size: u64,
    sha256: String,
}

impl Record {
    /// The record as text.
    fn to_text(&self) -> String {
        format!(
            "version={}\nname={}\nsize={}\nsha256={}\n",
            self.version, self.name, self.size, self.sha256
        )
    }

    /// The record of a staged version — or `None` when the file is not one.
    ///
    /// A record that cannot be read is **not** a staged update: the file is
    /// left where it is and the program says nothing about it, because a
    /// half-written record must not name an install that is not there.
    fn read(path: &Path) -> Option<Record> {
        let text = fs::read_to_string(path).ok()?;
        let mut version = None;
        let mut name = None;
        let mut size = None;
        let mut sha256 = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "version" => version = Version::parse(value.trim()).ok(),
                "name" => name = Some(value.to_string()).filter(|n| is_plain_component(n)),
                "size" => size = value.trim().parse::<u64>().ok(),
                "sha256" => sha256 = Some(value.trim().to_string()),
                _ => {}
            }
        }
        Some(Record {
            version: version?,
            name: name?,
            size: size?,
            sha256: sha256?,
        })
    }
}
