//! The edit of a **remote file**.
//!
//! ## What this is
//!
//! *Edit* takes a file on a server, puts a **private copy** of it on this
//! machine, opens that copy in an **external editor**, and uploads every save
//! back to the server.
//!
//! ## The rules the edit keeps
//!
//! * **The copy is private.** It lives in a directory of **mode `0700`** under
//!   the cache directory, and it is **removed** when the edit ends. A copy of
//!   a server's file — which may hold a secret — is not left on this machine
//!   by accident.
//! * **The editor is external.** There is **no embedded editor** in this
//!   phase: the editor is a program, and `sftp.editor` names it. An empty
//!   setting means the **operating system's** own opener — the same door
//!   `crates/emuterra-ui/src/urls.rs` uses.
//! * **A remote change is never overwritten silently.** When the server's file
//!   changed since the download, the save is **not** uploaded and the person
//!   is asked: *overwrite*, *save as …* or *discard*.
//! * **The double click follows `sftp.double_click_action`** and *Edit* is a
//!   **row of its own** — the setting has no "edit" value.
//!
//! ## Why this module knows no network and no window
//!
//! Because the **remote side** and the **editor** are two **traits** here, and
//! the window and the command line implement them over their own doors. The
//! rules above — the private copy, the conflict check, the double click — are
//! then **one** implementation, and the window and the command line cannot disagree about
//! them.
//!
//! The traits are the seam a test walks through: the tests of
//! `crates/emuterra-core/tests/edit.rs` use a **fake remote** (a directory of
//! this machine) and a **fake editor** (a process that appends a line), so no
//! host and no real editor are ever touched.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use emuterra_session::Settings;

/// The **stamp** of a file — its size and its time.
///
/// ## Why a stamp and not the bytes
///
/// A **save** is a change of the file, and a change is a change of the size or
/// of the time. Comparing the **bytes** on every poll would read the whole
/// file every `sftp.edit_poll_ms`, and a file of a hundred megabytes would
/// cost a hundred megabytes of reading every second. The stamp is what the
/// server itself sends (`stat`), and it is what the **conflict check**
/// compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    /// The size in bytes.
    pub size: u64,
    /// The modification time, in seconds since the epoch — `None` when the
    /// server did not send one.
    pub modified: Option<i64>,
}

impl FileStamp {
    /// The stamp of a file **on this machine**.
    pub fn of(path: &Path) -> Result<FileStamp, EditFault> {
        let metadata = std::fs::metadata(path).map_err(|error| EditFault::ReadMetadata {
            path: path.to_path_buf(),
            error: error.to_string(),
        })?;
        Ok(FileStamp {
            size: metadata.len(),
            modified: mtime_seconds(&metadata),
        })
    }

    /// Whether the file **changed** since the other stamp.
    ///
    /// The **size** or the **time** is enough: a save that keeps the size and
    /// the time is not a save.
    pub fn changed_since(&self, earlier: &FileStamp) -> bool {
        self.size != earlier.size || self.modified != earlier.modified
    }
}

/// The modification time of a file, in seconds since the epoch.
fn mtime_seconds(metadata: &std::fs::Metadata) -> Option<i64> {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i64::try_from(since.as_secs()).ok())
}

/// Why an edit could not go on.
///
/// ## Why a structure and not a sentence
///
/// The fault says **what** happened and carries the **data** the reader needs
/// — the path, the system's own words, the number of failures — and it never
/// carries an English sentence. The sentence belongs to the **front end**:
/// the window reads it out of the catalogue, in the person's language, and the
/// command line prints it in English, because the command line is English by
/// design.
///
/// The window and the command line cannot disagree about the *fact* — one implementation of
/// the edit, one kind of fault — and each of them says it in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditFault {
    /// The **cache directory** could not be made.
    CacheDirectory {
        /// The directory that could not be made.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// The private directory's **parent** could not be made.
    PrivateDirParent {
        /// The parent directory that could not be made.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// The **private directory** could not be made.
    PrivateDir {
        /// The directory that could not be made.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// The private directory could not be made **owner-only**.
    PrivateDirNotOwnerOnly {
        /// The directory whose mode could not be set.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// A file's **metadata** could not be read.
    ReadMetadata {
        /// The file whose metadata could not be read.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// The private directory could not be **removed**.
    RemoveDir {
        /// The directory that could not be removed.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// The **copy** could not be read.
    CopyUnreadable {
        /// The copy that could not be read.
        path: PathBuf,
        /// The system's own words.
        error: String,
    },
    /// The file was **not fetched** — the transfer failed.
    NotFetched {
        /// How many transfers failed.
        failures: usize,
    },
    /// The file was **not uploaded** — the transfer failed.
    NotUploaded {
        /// How many transfers failed.
        failures: usize,
    },
    /// The **server** failed — the server's own words.
    Remote {
        /// What the server said.
        detail: String,
    },
    /// The file is of a type the system would **run** (an executable, a script,
    /// a shortcut, a launcher), and no editor is configured: the system opener
    /// is refused for it. Configure `sftp.editor` to edit it.
    LauncherRefused {
        /// The remote file's name.
        name: String,
    },
    /// The **editor** could not be started.
    Editor {
        /// The editor's program — **empty** when it is the system's own opener.
        program: String,
        /// The system's own words.
        error: String,
    },
    /// The **front end's** own fault — a sentence it already has.
    ///
    /// The window's own door (the operating system's opener) says what
    /// happened in the catalogue's words already, and the fault carries that
    /// sentence **as it is**: the core does not translate it and does not
    /// rebuild it.
    FrontEnd {
        /// The front end's sentence.
        reason: String,
    },
}

impl EditFault {
    /// The **catalogue row** that says this fault, and the arguments it takes.
    ///
    /// The fault's **kind** decides the row and the front end fills the
    /// placeholders, so the window and the command line say the same fault in
    /// the same words — in the person's language.
    ///
    /// `None` for the **front end's** own fault: that one carries a sentence
    /// the front end has already said, in the catalogue's words.
    ///
    /// The crate does **not** read the catalogue itself: it names the row and
    /// the data, and the front end that speaks the language reads the row.
    pub fn sentence(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        let shown = |path: &std::path::PathBuf| path.display().to_string();
        Some(match self {
            EditFault::CacheDirectory { path, error } => (
                "edit.cache-directory-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::PrivateDirParent { path, error } => (
                "edit.private-dir-parent-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::PrivateDir { path, error } => (
                "edit.private-dir-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::PrivateDirNotOwnerOnly { path, error } => (
                "edit.private-dir-owner-only-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::ReadMetadata { path, error } => (
                "edit.read-metadata-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::RemoveDir { path, error } => (
                "edit.remove-dir-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::CopyUnreadable { path, error } => (
                "edit.copy-unreadable-failed",
                vec![("path", shown(path)), ("error", error.clone())],
            ),
            EditFault::NotFetched { failures } => {
                ("edit.not-fetched", vec![("failures", failures.to_string())])
            }
            EditFault::NotUploaded { failures } => (
                "edit.not-uploaded",
                vec![("failures", failures.to_string())],
            ),
            EditFault::Remote { detail } => {
                ("edit.remote-failed", vec![("detail", detail.clone())])
            }
            EditFault::LauncherRefused { name } => {
                ("edit.launcher-refused", vec![("name", name.clone())])
            }
            EditFault::Editor { program, error } => (
                "edit.editor-could-not-start",
                vec![("program", program.clone()), ("error", error.clone())],
            ),
            EditFault::FrontEnd { .. } => return None,
        })
    }
}

impl std::fmt::Display for EditFault {
    /// The fault's **English** sentence — the one a tool reads.
    ///
    /// ## Who draws this and who does not
    ///
    /// A **front end** does not draw this: it names the catalogue row
    /// ([`EditFault::sentence`]) and says it in the person's language. The
    /// window does it in the window's words and the command line in the
    /// command line's — and the two cannot disagree about the *fact*: one
    /// implementation of the edit, one kind of fault.
    ///
    /// ## Why the English is here and not in the catalogue
    ///
    /// This crate has **no catalogue of its own**: the sentences of the
    /// program live in `emuterra-session`'s catalogue, and this crate names
    /// the rows. What is left here is the **English** text — the sentence a
    /// tool reads, and the sentence a person reads when there is no catalogue
    /// (a log, a test, a crash report).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditFault::CacheDirectory { path, error } => write!(
                f,
                "the cache directory {} could not be made: {error}",
                path.display()
            ),
            EditFault::PrivateDirParent { path, error } => write!(
                f,
                "the private directory's parent {} could not be made: {error}",
                path.display()
            ),
            EditFault::PrivateDir { path, error } => write!(
                f,
                "the private directory {} could not be made: {error}",
                path.display()
            ),
            EditFault::PrivateDirNotOwnerOnly { path, error } => write!(
                f,
                "the private directory {} could not be made owner-only: {error}",
                path.display()
            ),
            EditFault::ReadMetadata { path, error } => {
                write!(f, "{} could not be read: {error}", path.display())
            }
            EditFault::RemoveDir { path, error } => write!(
                f,
                "the private directory {} could not be removed: {error}",
                path.display()
            ),
            EditFault::CopyUnreadable { path, error } => {
                write!(f, "the copy {} could not be read: {error}", path.display())
            }
            EditFault::NotFetched { failures } => {
                write!(f, "the file was not fetched: {failures}")
            }
            EditFault::NotUploaded { failures } => {
                write!(f, "the file was not uploaded: {failures}")
            }
            EditFault::Remote { detail } => write!(f, "the server failed: {detail}"),
            EditFault::LauncherRefused { name } => write!(
                f,
                "{name} is a type the system would run, not open; set `sftp.editor` to edit it"
            ),
            EditFault::Editor { program, error } => {
                if program.is_empty() {
                    write!(f, "the editor of the system could not be started: {error}")
                } else {
                    write!(f, "the editor {program} could not be started: {error}")
                }
            }
            EditFault::FrontEnd { reason } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for EditFault {}

/// The **remote side** of an edit.
///
/// ## Why a trait and not the SFTP client
///
/// Because the window and the command line have different remote sides — the
/// window's **worker** holds a client, and the command line holds a
/// **runner**. The rules of the edit — the conflict check, the private copy —
/// are above this trait, and the window and the command line answer it with their own side.
pub trait EditRemote {
    /// The stamp of a file on the server.
    fn stat(&mut self, path: &str) -> Result<FileStamp, EditFault>;

    /// Puts the server's file on this machine, at `local`.
    fn download(&mut self, path: &str, local: &Path) -> Result<(), EditFault>;

    /// Puts the local file on the server, at `path`.
    ///
    /// The implementation **replaces** the target atomically: a destination
    /// is replaced only by a complete file.
    fn upload(&mut self, local: &Path, path: &str) -> Result<(), EditFault>;
}

/// The **editor** — a process that holds the file open.
pub trait EditProcess {
    /// Whether the editor has **ended**.
    fn finished(&mut self) -> bool;
}

/// The **door** the editor is opened through.
///
/// ## Why the program is an argument and not a field
///
/// Because the **empty** program is a meaning of its own: the operating
/// system's own opener. An implementation therefore has to answer for the
/// empty program too, and a test can record which door was used without
/// launching anything.
pub trait EditOpener {
    /// Opens `file` with `program` — or with the operating system's own
    /// opener when `program` is empty.
    fn open(&mut self, program: &str, file: &Path) -> Result<Box<dyn EditProcess>, EditFault>;
}

/// The **private copy** of the file being edited.
///
/// ## The `0700`
///
/// The copy is a copy of a file **on a server**, and it may hold a secret. The
/// directory that holds it is therefore **owner only**, and it is removed when
/// the edit ends — not "later", not "when the program exits": when the edit
/// ends.
#[derive(Debug)]
pub struct PrivateCopy {
    /// The private directory — mode `0700`.
    dir: PathBuf,
    /// The file inside it.
    file: PathBuf,
    /// Held locked while the copy is being edited; a process that ends
    /// releases it.
    lock: std::fs::File,
}

/// The name of the lock beside a private copy. A remote file cannot take it:
/// leading dots are cut from its name.
pub const COPY_LOCK: &str = ".in-use";

/// Whether a running program is editing the copy in `directory`.
pub fn copy_is_in_use(directory: &Path) -> bool {
    std::fs::File::open(directory.join(COPY_LOCK))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

impl PrivateCopy {
    /// Makes a private directory under `root` and names the copy after the
    /// remote file.
    ///
    /// The directory's name carries the process id and a counter, so two
    /// edits of the same file — in two windows, or one after the other — do
    /// not share a directory.
    pub fn create(root: &Path, name: &str) -> Result<PrivateCopy, EditFault> {
        let dir = root.join(private_directory_name());
        // The parents may be made as they are; the **private** directory itself is
        // created owner-only in the same call, so there is no moment at which a
        // second user could enter it (`set_owner_only` after it is the belt to this
        // pair of braces). On Windows the belt is the whole suit: it puts the
        // explicit owner-only DACL on the directory.
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(|error| EditFault::PrivateDirParent {
                path: parent.to_path_buf(),
                error: error.to_string(),
            })?;
        }
        make_private_directory(&dir).map_err(|error| EditFault::PrivateDir {
            path: dir.to_path_buf(),
            error: error.to_string(),
        })?;
        set_owner_only(&dir)?;
        let file = dir.join(safe_name(name));
        let lock = std::fs::File::create(dir.join(COPY_LOCK))
            .and_then(|lock| lock.lock().map(|()| lock))
            .map_err(|error| EditFault::PrivateDir {
                path: dir.clone(),
                error: error.to_string(),
            })?;
        Ok(PrivateCopy { dir, file, lock })
    }

    /// The path of the copy.
    pub fn path(&self) -> &Path {
        &self.file
    }

    /// The path of the private directory.
    pub fn directory(&self) -> &Path {
        &self.dir
    }

    /// The stamp of the copy.
    pub fn stamp(&self) -> Result<FileStamp, EditFault> {
        FileStamp::of(&self.file)
    }

    /// Removes the copy and its directory.
    ///
    /// The file is removed first and the directory after it, so a directory
    /// that cannot be removed does not leave the copy behind.
    pub fn remove(self) -> Result<(), EditFault> {
        let _ = std::fs::remove_file(&self.file);
        drop(self.lock);
        std::fs::remove_dir_all(&self.dir).map_err(|error| EditFault::RemoveDir {
            path: self.dir.clone(),
            error: error.to_string(),
        })
    }
}

/// The name of a private directory — unique per process and per edit.
fn private_directory_name() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("edit-{}-{counter}", std::process::id())
}

/// The file types the system opener would **run** or follow rather than show. A
/// remote side chooses the name, so these are never handed to the system's own
/// opener; an explicitly configured editor may still open them.
pub const LAUNCHER_EXTENSIONS: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "ps1xml",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "wsc",
    "msi",
    "msp",
    "msc",
    "scr",
    "lnk",
    "url",
    "hta",
    "cpl",
    "jar",
    "reg",
    "pif",
    "gadget",
    "application",
    "appref-ms",
    "scf",
    "desktop",
    "app",
    "command",
    "workflow",
    "sh",
    "bash",
    "py",
    "pyw",
    "pl",
    "rb",
    "run",
    "bin",
    "appimage",
    "dll",
    "inf",
    "settingcontent-ms",
];

/// Whether a file name has a type in [`LAUNCHER_EXTENSIONS`] (case-insensitive,
/// last extension only; a name without an extension is not one).
pub fn is_launcher_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches(['.', ' ']);
    match trimmed.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() || !ext.is_empty() => {
            let ext = ext.to_ascii_lowercase();
            LAUNCHER_EXTENSIONS.contains(&ext.as_str())
        }
        _ => false,
    }
}

/// The guard every "open with the system" path calls with the **local copy**
/// before it hands the file to the system opener (empty editor program).
///
/// # Errors
///
/// [`EditFault::LauncherRefused`] when the type is one the system would run.
pub fn refuse_launcher_for_system_opener(file: &Path) -> Result<(), EditFault> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if is_launcher_name(&name) {
        return Err(EditFault::LauncherRefused { name });
    }
    Ok(())
}

/// A file name that is safe on this machine.
///
/// A remote name may hold a separator, a `..` or a byte that is not valid on
/// this file system — and the copy's name is **not** the remote's name: it is
/// a name on this machine, and it must not escape the private directory.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            // The characters a Windows command line gives a meaning to (`cmd` runs
            // `a&calc.exe` as two commands) and the shells' own: the copy's name is
            // handed to a program, and a name a **server** chose must not be able
            // to carry a second command. The remote path is kept as it is — only
            // the local copy's name is changed.
            '&' | '^' | '%' | '!' | '(' | ')' | ';' | ',' | '=' | '\'' | '`' | '$' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        "file".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Creates the directory with mode `0700` from the start on the unices.
#[cfg(unix)]
fn make_private_directory(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(dir)
}

/// Creates the directory; the platform has no mode to give it at creation.
#[cfg(not(unix))]
fn make_private_directory(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir(dir)
}

/// Makes a path **owner only** — mode `0700` on the unices.
///
/// On Windows a directory would otherwise inherit the permissions of its parent,
/// and inheritance is not a guarantee: a group may inherit **read**. SYSTEM and this
/// user, protected against the parent, and the pair marked inheritable so a
/// copy written into the directory by any route — even plain `std` — carries
/// it too.
#[cfg(unix)]
fn set_owner_only(path: &Path) -> Result<(), EditFault> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .map_err(|error| EditFault::ReadMetadata {
            path: path.to_path_buf(),
            error: error.to_string(),
        })?
        .permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(path, permissions).map_err(|error| EditFault::PrivateDirNotOwnerOnly {
        path: path.to_path_buf(),
        error: error.to_string(),
    })
}

/// The Windows answer: `emuterra-fsutil` puts the protected owner-only DACL
/// on the directory itself. A `chmod` that does nothing would be a
/// lie; this is a call that **does** something, and
/// `the_private_copy_is_owner_only_and_removed_after` reads the descriptor
/// back from the object store on Windows.
#[cfg(not(unix))]
fn set_owner_only(path: &Path) -> Result<(), EditFault> {
    emuterra_fsutil::restrict_to_owner(path).map_err(|error| EditFault::PrivateDirNotOwnerOnly {
        path: path.to_path_buf(),
        error: error.to_string(),
    })
}

/// What a **save** did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The save was **uploaded**.
    Uploaded,
    /// There was **nothing to upload** — the copy did not change.
    Nothing,
    /// The server's file **changed** since the download, and nothing was
    /// written.
    Conflict {
        /// The stamp the server's file has now.
        remote: FileStamp,
    },
    /// The save was written to **another** path.
    SavedAs {
        /// Where it was written.
        path: String,
    },
    /// The save was **discarded**.
    Discarded,
}

/// What the person answers when the server's file changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictChoice {
    /// Replace the server's file with the copy.
    Overwrite,
    /// Write the copy somewhere else.
    SaveAs(String),
    /// Write nothing.
    Discard,
}

/// The **edit** — a remote file that is being edited here.
///
/// ## The rule that matters
///
/// A save is uploaded **only** when the server's file has not changed since
/// the download. When it has, the save is **not** uploaded and the person is
/// asked.
#[derive(Debug)]
pub struct EditSession {
    /// The path on the server.
    remote: String,
    /// The private copy.
    copy: PrivateCopy,
    /// The stamp the server's file had **at the download**.
    base: FileStamp,
    /// The stamp the copy had **at the last upload**.
    last: FileStamp,
    /// How many times the copy was uploaded.
    uploads: u64,
}

impl EditSession {
    /// **Begins** the edit: the server's stamp is taken, the copy is made and
    /// the file is downloaded.
    ///
    /// The order matters: the stamp is taken **before** the download, so a
    /// file that changes while it is being fetched is a file the conflict
    /// check will see.
    pub fn begin(
        remote: &mut dyn EditRemote,
        path: &str,
        root: &Path,
    ) -> Result<EditSession, EditFault> {
        let base = remote.stat(path)?;
        let copy = PrivateCopy::create(root, &name_of(path))?;
        remote.download(path, copy.path())?;
        let last = copy.stamp()?;
        Ok(EditSession {
            remote: path.to_string(),
            copy,
            base,
            last,
            uploads: 0,
        })
    }

    /// Takes the server's present content into the **same** copy, for a file
    /// that is opened again. The caller has seen that the copy holds no
    /// unsaved change. A failed fetch leaves the copy as it was.
    pub fn fetch_again(&mut self, remote: &mut dyn EditRemote) -> Result<(), EditFault> {
        let base = remote.stat(&self.remote)?;
        let fetched = self.copy.directory().join(".fetch");
        remote.download(&self.remote, &fetched)?;
        std::fs::rename(&fetched, self.copy.path()).map_err(|error| EditFault::CopyUnreadable {
            path: self.copy.path().to_path_buf(),
            error: error.to_string(),
        })?;
        self.base = base;
        self.last = self.stamp()?;
        Ok(())
    }

    /// The path on the server.
    pub fn remote_path(&self) -> &str {
        &self.remote
    }

    /// The path of the private copy.
    pub fn path(&self) -> &Path {
        self.copy.path()
    }

    /// The private copy.
    pub fn copy(&self) -> &PrivateCopy {
        &self.copy
    }

    /// How many times the copy was uploaded.
    pub fn uploads(&self) -> u64 {
        self.uploads
    }

    /// The stamp of the copy right now.
    pub fn stamp(&self) -> Result<FileStamp, EditFault> {
        self.copy.stamp()
    }

    /// Whether the copy holds a **save** — a change since the last upload.
    pub fn has_save(&self) -> Result<bool, EditFault> {
        Ok(self.stamp()?.changed_since(&self.last))
    }

    /// **Uploads** the save — when the server's file has not changed.
    ///
    /// The **stat before the upload** is the whole point: a save that would
    /// overwrite a change the person never saw is refused here, and the
    /// outcome is [`SaveOutcome::Conflict`].
    pub fn save(&mut self, remote: &mut dyn EditRemote) -> Result<SaveOutcome, EditFault> {
        let now = self.stamp()?;
        if !now.changed_since(&self.last) {
            return Ok(SaveOutcome::Nothing);
        }
        let current = remote.stat(&self.remote)?;
        if current.changed_since(&self.base) {
            return Ok(SaveOutcome::Conflict { remote: current });
        }
        remote.upload(self.copy.path(), &self.remote)?;
        self.last = now;
        // The upload changed the server's file itself: the next save compares
        // against **this** stat, not against the download's.
        self.base = remote.stat(&self.remote)?;
        self.uploads += 1;
        Ok(SaveOutcome::Uploaded)
    }

    /// **Answers** the conflict — the person's choice.
    pub fn resolve(
        &mut self,
        remote: &mut dyn EditRemote,
        choice: &ConflictChoice,
    ) -> Result<SaveOutcome, EditFault> {
        match choice {
            ConflictChoice::Overwrite => {
                remote.upload(self.copy.path(), &self.remote)?;
                self.last = self.stamp()?;
                self.base = remote.stat(&self.remote)?;
                self.uploads += 1;
                Ok(SaveOutcome::Uploaded)
            }
            ConflictChoice::SaveAs(name) => {
                let path = sibling_of(&self.remote, name);
                remote.upload(self.copy.path(), &path)?;
                self.last = self.stamp()?;
                self.uploads += 1;
                Ok(SaveOutcome::SavedAs { path })
            }
            ConflictChoice::Discard => {
                // The copy is **not** uploaded and the stamp of the last
                // upload is the copy's stamp again — so the save is not
                // offered a second time.
                self.last = self.stamp()?;
                Ok(SaveOutcome::Discarded)
            }
        }
    }

    /// **Ends** the edit: the private copy and its directory are removed.
    pub fn finish(self) -> Result<(), EditFault> {
        self.copy.remove()
    }
}

/// The name of a path's **last** component.
fn name_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "file".to_string();
    }
    match trimmed.rfind('/') {
        Some(index) => trimmed[index + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// The path a *save as* writes to — beside the file that is being edited.
fn sibling_of(remote: &str, name: &str) -> String {
    let trimmed = remote.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(index) => format!("{}/{name}", &trimmed[..index]),
        None => name.to_string(),
    }
}

/// The **double click**'s action — `sftp.double_click_action`.///
/// ## The three values
///
/// * `download` — the file is downloaded;
/// * `ask` — the person is asked (*open in the editor* / *download*);
/// * `preview` — the **preview is not built**, and the window says so.
///
/// There is **no** "edit" value: *Edit* is a row of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubleClickAction {
    /// The default: a text file is edited, anything else is downloaded.
    Preview,
    /// Download the file.
    Download,
    /// Ask the person.
    Ask,
}

impl DoubleClickAction {
    /// The action of a setting's **value**.
    ///
    /// A value the schema does not know is the **default** — the schema
    /// normalises it, and a second answer here would be a second rule.
    pub fn parse(value: &str) -> DoubleClickAction {
        match value.trim() {
            "download" => DoubleClickAction::Download,
            "ask" => DoubleClickAction::Ask,
            _ => DoubleClickAction::Preview,
        }
    }

    /// The action the settings name.
    pub fn from_settings(settings: &Settings) -> DoubleClickAction {
        DoubleClickAction::parse(settings.str_or_default("sftp.double_click_action"))
    }
}

/// The **edit's** settings — `sftp.editor` and `sftp.edit_poll_ms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditSettings {
    /// The editor's program — **empty** means the operating system's own
    /// opener.
    pub editor: String,
    /// How often the copy's time is looked at, in milliseconds.
    pub poll_ms: u64,
}

impl EditSettings {
    /// The settings the schema names.
    ///
    /// `sftp.editor` and `sftp.edit_poll_ms` are their **first readers**.
    pub fn from_settings(settings: &Settings) -> EditSettings {
        let editor = settings.str_or_default("sftp.editor").trim().to_string();
        let poll_ms = u64::try_from(settings.int_or_default("sftp.edit_poll_ms")).unwrap_or(1);
        EditSettings {
            editor,
            poll_ms: poll_ms.max(1),
        }
    }
}

// ── The remote side over the transfer runner ───────────────────────────────

/// The **remote** side of an edit, over the **transfer runner**.
///
/// ## Why the runner and not the client
///
/// The window's worker and the command line both ride this one, so the two
/// cannot disagree about what an upload does.
pub struct RunnerRemote {
    /// The runner.
    runner: crate::transfer::TransferRunner<crate::transfer::SftpStream>,
    /// The alias of the host — the journal's name.
    session: String,
    /// The store key — the journal's key.
    target: String,
}

impl std::fmt::Debug for RunnerRemote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunnerRemote")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl RunnerRemote {
    /// The remote side over a runner that is already open.
    pub fn new(
        runner: crate::transfer::TransferRunner<crate::transfer::SftpStream>,
        session: &str,
        target: &str,
    ) -> RunnerRemote {
        RunnerRemote {
            runner,
            session: session.to_string(),
            target: target.to_string(),
        }
    }
}

impl EditRemote for RunnerRemote {
    fn stat(&mut self, path: &str) -> Result<FileStamp, EditFault> {
        let attributes = self
            .runner
            .stat_remote_result(&emuterra_sshfs::RemotePath::from_text(path))
            .map_err(|error| EditFault::Remote {
                detail: error.to_string(),
            })?;
        Ok(FileStamp {
            size: attributes.size.unwrap_or(0),
            modified: attributes.mtime.map(i64::from),
        })
    }

    fn download(&mut self, path: &str, local: &Path) -> Result<(), EditFault> {
        let remote = emuterra_sshfs::RemotePath::from_text(path);
        let attributes =
            self.runner
                .stat_remote_result(&remote)
                .map_err(|error| EditFault::Remote {
                    detail: error.to_string(),
                })?;
        let request = crate::transfer::TransferRequest {
            session: self.session.clone(),
            target: self.target.clone(),
            direction: crate::transfer::Direction::Download,
            files: vec![crate::transfer::TransferFile {
                local: local.to_path_buf(),
                remote,
                size: attributes.size.unwrap_or(0),
                mtime: u64::from(attributes.mtime.unwrap_or(0)),
            }],
            trees: Vec::new(),
            verify: self.runner.level(),
        };
        let report = self.runner.run(&request);
        if !report.all_done() {
            return Err(EditFault::NotFetched {
                failures: report.failures().len(),
            });
        }
        Ok(())
    }

    fn upload(&mut self, local: &Path, path: &str) -> Result<(), EditFault> {
        let metadata = std::fs::metadata(local).map_err(|error| EditFault::CopyUnreadable {
            path: local.to_path_buf(),
            error: error.to_string(),
        })?;
        let request = crate::transfer::TransferRequest {
            session: self.session.clone(),
            target: self.target.clone(),
            direction: crate::transfer::Direction::Upload,
            files: vec![crate::transfer::TransferFile {
                local: local.to_path_buf(),
                remote: emuterra_sshfs::RemotePath::from_text(path),
                size: metadata.len(),
                mtime: crate::transfer::mtime_of(local),
            }],
            trees: Vec::new(),
            verify: self.runner.level(),
        };
        let report = self.runner.run(&request);
        if !report.all_done() {
            return Err(EditFault::NotUploaded {
                failures: report.failures().len(),
            });
        }
        Ok(())
    }
}
