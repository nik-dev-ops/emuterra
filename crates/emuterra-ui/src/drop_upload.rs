//! The **drop of a file on a terminal pane**.
//!
//! ## What this module is
//!
//! The **rules** of a drop, with no I/O, no thread and no drawing:
//!
//! * a drop on a pane of an **SSH session** is an **upload** to the directory
//!   the program reported (`OSC 7`) — or the folder is **asked for**, when the
//!   program has not said where it is;
//! * a drop on a **local** pane is **ignored**, with a sentence;
//! * the name of the dropped file becomes a name **on the server**, and that
//!   name is **sanitised** first.
//!
//! ## The **security** rule
//!
//! A dropped name is a name **a server may have chosen**: a file called
//! `a&calc.exe` is a file a server could have put in a folder a person then
//! drags out of. Such a name is therefore
//!
//! * **never** given to a shell — the upload passes the path as **one
//!   argument** to the transfer engine, and nothing in this program builds a
//!   command line out of a remote name;
//! * **never** more than **one path component** — the name is sanitised into a
//!   conservative set of characters, and a name that cannot be sanitised is
//!   **refused** rather than repaired;
//! * **never** a path that walks out of the directory — the directory the
//!   program reported is checked as well, and one that carries a `..` is
//!   refused.
//!
//! The tests of this module use hostile names on purpose: `a&calc.exe`,
//! `../../x` and a name with spaces and quotes.

use std::path::{Path, PathBuf};

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow};

/// The key of the **folder** field of the panel that asks for it.
pub const FOLDER: &str = "folder";

/// Which shell a dropped path is quoted **for**.
///
/// The quoting is chosen by the shell that is asked to read the line, and not
/// by the machine this program runs on: a remote session and a WSL pane are
/// POSIX even when the window is on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    /// bash, zsh, fish, `sh`, a remote session, WSL.
    Posix,
    /// PowerShell 5.1 and PowerShell 7.
    PowerShell,
    /// `cmd.exe`.
    Cmd,
}

impl From<Quoting> for emuterra_session::Quoting {
    fn from(value: Quoting) -> Self {
        match value {
            Quoting::Posix => Self::Posix,
            Quoting::PowerShell => Self::PowerShell,
            Quoting::Cmd => Self::Cmd,
        }
    }
}

impl From<emuterra_session::Quoting> for Quoting {
    fn from(value: emuterra_session::Quoting) -> Self {
        match value {
            emuterra_session::Quoting::Posix => Self::Posix,
            emuterra_session::Quoting::PowerShell => Self::PowerShell,
            emuterra_session::Quoting::Cmd => Self::Cmd,
        }
    }
}

impl Quoting {
    /// Quote **one** path for this shell.
    ///
    /// * `Posix` — single quotes, and an embedded `'` is written `'\''`: the
    ///   single quote suppresses every expansion (`$`, backtick, backslash),
    ///   and `'\''` is the one spelling that leaves a literal apostrophe;
    /// * `PowerShell` — single quotes with the apostrophe **doubled**: a
    ///   single-quoted PowerShell string is literal, `$x` and `$(…)` do not
    ///   expand, and `''` is the language's own escape;
    /// * `Cmd` — double quotes. A Windows file name cannot hold `"`, so the
    ///   wrap is unambiguous; no Enter is sent, so a `%var%` or a
    ///   delayed-expansion `!var!` inside a name is never executed by this
    ///   program.
    pub fn quote(self, path: &str) -> String {
        emuterra_session::Quoting::from(self).quote(path)
    }

    /// The quoting of the shell a pane is running.
    ///
    /// A **remote** pane is POSIX (the requirement's own rule: the common
    /// remote is a POSIX shell, and the pane's own program is not visible
    /// here). Otherwise the program decides, through the **one** existing
    /// answer to "what shell is this program" —
    /// [`emuterra_session::shell_integration::Integration::of_program`] — with
    /// the `wsl`/`sh`-family names the integration does not cover added here,
    /// and a program nothing knows falls back to the host platform.
    pub fn for_pane(remote: bool, program: Option<&std::ffi::OsStr>) -> Self {
        emuterra_session::Quoting::for_pane(remote, program).into()
    }

    /// The host platform's own shell: `cmd.exe` on Windows, `sh` elsewhere.
    pub fn default_for_platform() -> Self {
        emuterra_session::Quoting::default_for_platform().into()
    }
}

/// The text a **terminal** drop writes: every dropped path quoted for the
/// shell, space-separated, with a **trailing** space and **no Enter**.
///
/// `None` when any path carries a **control character** — a newline, a tab, an
/// ESC. Such a name could inject a line into the shell and there is no safe
/// inline spelling of it, so the whole write is **refused** rather than
/// repaired. A space, a diacritic or a quote is ordinary and is quoted
/// instead.
pub fn paths_for_input(paths: &[PathBuf], quoting: Quoting) -> Option<String> {
    emuterra_session::paths_for_input(paths, quoting.into())
}

/// The region of the window a drop **landed on**, decided from the frame's own
/// hit map.
///
/// winit discards the drop's `POINTL` and sends no `CursorMoved` during an OLE
/// drag, so the caller reads the OS cursor at the moment of the drop and
/// hit-tests it. This is the answer to "what is at this pixel", and it is the
/// **same** map the painter drew from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropRegion {
    /// The terminal grid: the paths are written — or uploaded, when
    /// `terminal.drop_action` is `upload`.
    Terminal,
    /// The Files page's **remote** pane: upload into the folder under the
    /// pointer. `Some(index)` is the row the pointer is on, `None` is the
    /// pane's own space or its path field.
    FilesRemote(Option<usize>),
    /// The Files page's **local** pane: ignored with a sentence.
    FilesLocal,
    /// The session tree's **SFTP sidebar**: upload into the folder under the
    /// pointer, with the row's index when there is one.
    SftpSidebar(Option<usize>),
    /// Chrome the rules name nothing — the menu, a panel, the status strip, or
    /// no position at all.
    Other,
}

/// The folder a drop on a **remote list** means.
///
/// The **row** when the row is a folder — the pointer named a directory, and
/// that is where the file goes — and the list's **current folder** for a file
/// row, for the path field and for the empty space below the rows.
///
/// The row's name is sanitised by the caller's own rules before it reaches
/// here (`safe_component`), because a name the server chose is data and never
/// a path of its own.
pub fn folder_under(current: &str, row: Option<(&str, bool)>) -> String {
    match row {
        Some((name, true)) => remote_path(current, name),
        _ => {
            let trimmed = current.trim().trim_end_matches('/');
            if trimmed.is_empty() {
                "/".to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

/// The files of **one** drag.
///
/// winit sends a `HoveredFile` for every file when the drag enters and a
/// `DroppedFile` for every file when it leaves — twice the same list. Writing
/// once per `DroppedFile` would write the set once per file, so the window
/// keeps the entered list here and flushes it on the **first** drop.
#[derive(Debug, Default, Clone)]
pub struct DragFiles {
    /// The files the drag carried, from `HoveredFile`.
    hovered: Vec<PathBuf>,
    /// Whether this drag has already been flushed.
    flushed: bool,
    /// The **preview** of the drag — what it would do where the pointer is.
    ///
    /// The drag's own state, and not the window's: a drag that left takes
    /// its label with it, and the label is derived from the very plans the
    /// release carries out.
    preview: Option<DropPreview>,
    /// How often a dragged path's kind was read from the file system.
    reads: std::cell::Cell<u64>,
    /// The paths of [`Self::hovered`], to add each one once.
    named: std::collections::HashSet<PathBuf>,
    /// The kinds read during this drag.
    kinds: std::cell::RefCell<std::collections::HashMap<PathBuf, Dropped>>,
    /// The region and the number of paths the preview was made for.
    previewed: Option<(DropRegion, usize)>,
}

impl DragFiles {
    /// What `path` is on this machine.
    pub(crate) fn kind_of(&self, path: &std::path::Path) -> Dropped {
        if let Some(kind) = self.kinds.borrow().get(path) {
            return *kind;
        }
        self.reads.set(self.reads.get() + 1);
        let kind = match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => Dropped::Folder,
            Ok(_) => Dropped::File,
            Err(_) => Dropped::Missing,
        };
        if self.named.contains(path) {
            self.kinds.borrow_mut().insert(path.to_path_buf(), kind);
        }
        kind
    }

    /// Forgets what was read about the paths of a drag that is over.
    pub(crate) fn forget_kinds(&mut self) {
        self.named.clear();
        self.kinds.borrow_mut().clear();
        self.previewed = None;
    }

    /// Whether the preview has to be made again: the region or the set of
    /// paths differs from the one it was made for.
    pub(crate) fn preview_is_stale(&mut self, region: DropRegion) -> bool {
        let now = Some((region, self.hovered.len()));
        std::mem::replace(&mut self.previewed, now) != now
    }

    /// How often a dragged path's kind was read from the file system.
    pub fn kinds_read(&self) -> u64 {
        self.reads.get()
    }

    /// The drag is over a window: one more file of the set.
    ///
    /// A `HoveredFile` after a flush is a **new** drag — there is no end-of-drag
    /// event to say so, so the first hover of a drag that was already flushed
    /// starts the list again.
    pub fn hover(&mut self, path: PathBuf) {
        if self.flushed {
            self.hovered.clear();
            self.forget_kinds();
            self.flushed = false;
        }
        if self.named.insert(path.clone()) {
            self.hovered.push(path);
        }
    }

    /// The drag left: nothing is coming.
    pub fn cancel(&mut self) {
        self.hovered.clear();
        self.forget_kinds();
        self.flushed = false;
        // The label is the drag's own: a drag that left takes it with it.
        self.preview = None;
    }

    /// A file was dropped: the **whole set**, once.
    ///
    /// The set is the list the drag entered with when it carries this file —
    /// that is the multi-file drop a person made — and this one path when it
    /// does not (a drop that never told the window what it carried).
    /// `None` when the set was already flushed, which is the second and third
    /// `DroppedFile` of the same drag.
    pub fn drop(&mut self, path: PathBuf) -> Option<Vec<PathBuf>> {
        if self.flushed {
            return None;
        }
        self.flushed = true;
        if self.hovered.contains(&path) {
            let set = std::mem::take(&mut self.hovered);
            return Some(set);
        }
        Some(vec![path])
    }

    /// The files the drag has named so far.
    pub fn hovered(&self) -> &[PathBuf] {
        &self.hovered
    }

    /// The **preview** of the drag, when there is one.
    pub fn preview(&self) -> Option<&DropPreview> {
        self.preview.as_ref()
    }

    /// Puts the **preview** of the drag, or takes it away.
    pub fn set_preview(&mut self, preview: Option<DropPreview>) {
        self.preview = preview;
    }
}

/// The **counted** rows of the preview that says the dropped paths are
/// written into the shell's line.
///
/// The count is the number of **paths** of the drag — the same count the
/// release writes, and the same count the strip says when the paths are
/// written.
pub const DROP_PREVIEW_INSERT_KEYS: [&str; 3] = [
    "drop.preview.insert-one",
    "drop.preview.insert-few",
    "drop.preview.insert-many",
];

/// The **counted** rows of the preview that says the dropped files are
/// uploaded.
///
/// The count is the number of **files** of the drag — one drag is one plan,
/// and the plan carries every file of it.
pub const DROP_PREVIEW_UPLOAD_KEYS: [&str; 3] = [
    "drop.preview.upload-one",
    "drop.preview.upload-few",
    "drop.preview.upload-many",
];

/// What a **hover** says about the drop that is under the pointer.
///
/// The preview exists because the same drag means different things in
/// different places: the paths go into the shell's line on a terminal, they
/// are uploaded into the folder under the pointer on a remote list, and they
/// are refused over a local pane. A person could not see which before letting
/// go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropPreview {
    /// The sentence the label shows.
    pub text: String,
    /// The **row** the drop would land in — the destination folder row of a
    /// remote list, when the pointer is on one.
    ///
    /// `None` when the destination is not a row: the pane's own folder, the
    /// terminal, or nowhere at all.
    pub row: Option<usize>,
    /// The **region** the pointer is over — the list the row belongs to.
    ///
    /// The row is an index into **that** list, and the two lists are not the
    /// same one: the Files page's remote pane and the SFTP sidebar have rows
    /// of their own.
    pub region: DropRegion,
}

/// The preview of a drag — derived from **the plans the release carries out**.
///
/// The sentence and the target are read from the **same** plans the release
/// will carry out, and not from a second reading of the facts: a preview that
/// disagreed with the action would be worse than no preview at all.
///
/// `alias` is the **name** of the host the files would go to, when the window
/// knows it — the folder is the plan's own path, and the alias is the window's
/// own fact about the session.
pub fn preview_of(plans: &[DropPlan], alias: Option<&str>) -> Option<DropPreview> {
    // The paths written into the shell's line.
    if let Some(count) = plans.iter().find_map(|plan| match plan {
        DropPlan::WritePaths { count, .. } => Some(*count),
        _ => None,
    }) {
        return Some(DropPreview {
            text: tr!(
                crate::app::counted_key(DROP_PREVIEW_INSERT_KEYS, count),
                "count" => &count.to_string()
            ),
            row: None,
            region: DropRegion::Other,
        });
    }
    // The uploads: the folder is the **plan's own** path, so the preview and
    // the upload cannot name two different folders.
    let uploads: Vec<&DropPlan> = plans
        .iter()
        .filter(|plan| matches!(plan, DropPlan::Upload { .. }))
        .collect();
    if !uploads.is_empty() {
        let count = uploads.len();
        let directory = uploads
            .iter()
            .find_map(|plan| match plan {
                DropPlan::Upload { remote, .. } => Some(directory_of(remote)),
                _ => None,
            })
            .unwrap_or_default();
        let target = match alias {
            Some(alias) if !alias.trim().is_empty() => format!("{}:{}", alias.trim(), directory),
            _ => directory,
        };
        return Some(DropPreview {
            text: tr!(
                crate::app::counted_key(DROP_PREVIEW_UPLOAD_KEYS, count),
                "count" => &count.to_string(),
                "target" => &target
            ),
            row: None,
            region: DropRegion::Other,
        });
    }
    // The folder is **asked for** when the file is released: the pane does not
    // say where it is, and the question comes with the release.
    if plans
        .iter()
        .any(|plan| matches!(plan, DropPlan::AskForFolder { .. }))
    {
        return Some(DropPreview {
            text: tr!("drop.preview.ask-folder"),
            row: None,
            region: DropRegion::Other,
        });
    }
    // The **refusal**: the reason, and nothing else — the person is told why
    // the drop will not happen before they let go.
    plans
        .iter()
        .find_map(|plan| match plan {
            DropPlan::Ignored { reason } | DropPlan::Refused { reason } => Some(reason.clone()),
            _ => None,
        })
        .map(|reason| DropPreview {
            text: reason,
            row: None,
            region: DropRegion::Other,
        })
}

/// The **directory** of a remote path — everything before the last separator.
fn directory_of(remote: &str) -> String {
    match remote.rsplit_once('/') {
        Some(("", _)) => "/".to_string(),
        Some((directory, _)) => directory.to_string(),
        None => remote.to_string(),
    }
}

/// The question a drop asks when the pane does not say where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderQuestion {
    /// The file on this machine.
    pub local: PathBuf,
    /// The name the queue's row shows.
    pub name: String,
    /// Whether the drop was a **folder**.
    ///
    /// The flag travels with the question: a tree dropped on a pane that has
    /// not said where it is must still be queued as a **tree** when the
    /// folder is answered, and the panel had no way to know.
    pub is_folder: bool,
}

/// One file of a drop that already has a folder — the pair the queue's row is
/// made of.
///
/// The type exists so a **set** can be handed to the engine as one plan: the
/// window used to call its one-file door once per file, which queued one plan
/// per file and left the status strip with one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    /// The file on this machine.
    pub local: PathBuf,
    /// The path on the server — the directory and the **sanitised** name.
    pub remote: String,
    /// The name the queue's row shows.
    pub name: String,
    /// Whether the drop was a folder.
    pub is_folder: bool,
}

/// What was dropped on the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropped {
    /// A **file** — the bytes are uploaded.
    File,
    /// A **folder** — the tree is uploaded.
    Folder,
    /// **Nothing is there**: the drop names a file that is gone.
    Missing,
}

/// What the window does with a drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropPlan {
    /// The file is uploaded to this path on the server.
    Upload {
        /// The file on this machine.
        local: PathBuf,
        /// The path on the server — the directory and the **sanitised** name.
        remote: String,
        /// The name the queue's row shows.
        name: String,
        /// Whether the drop was a folder.
        is_folder: bool,
    },
    /// The pane does not say where it is: the folder is **asked for**.
    AskForFolder {
        /// The file on this machine.
        local: PathBuf,
        /// The name the queue's row shows.
        name: String,
        /// Whether the drop was a folder.
        is_folder: bool,
    },
    /// The pane has no remote side: the drop is **ignored**.
    Ignored {
        /// The sentence the status strip shows.
        reason: String,
    },
    /// The drop cannot be made, and this is why.
    Refused {
        /// The sentence the status strip shows.
        reason: String,
    },
    /// The paths are **written into the pane's input line**, already quoted for the
    /// shell that will read them.
    ///
    /// The text holds **no Enter** — the person decides when to run the line.
    WritePaths {
        /// The bytes to write: every path quoted, space-separated.
        text: String,
        /// How many paths it holds — the sentence names the number, and the
        /// text is quoted so counting the separators is not an answer.
        count: usize,
    },
}

/// The plan of a drop.
///
/// The arguments are **facts** and not questions: whether the pane is a remote
/// one, the directory the program reported (`None` when it has not said), the
/// path that was dropped and **what** was dropped.
pub fn plan_drop(remote: bool, cwd: Option<&str>, dropped: &Path, what: Dropped) -> DropPlan {
    // A **local** pane has no remote side, so there is nothing to upload to.
    // The drop is ignored and the person is told why — a drop that vanished
    // without a word would be a drop that failed.
    if !remote {
        return DropPlan::Ignored {
            reason: tr!("drop.local-pane"),
        };
    }
    if what == Dropped::Missing {
        return DropPlan::Refused {
            reason: tr!("drop.missing"),
        };
    }
    // The name is the **file's own** name: a drop of `/tmp/a/b` is a drop of
    // `b`, and the path it came from is this machine's business.
    let Some(name) = safe_component(&name_of(dropped)) else {
        return DropPlan::Refused {
            reason: tr!("drop.bad-name"),
        };
    };
    let is_folder = what == Dropped::Folder;
    let Some(directory) = cwd else {
        return DropPlan::AskForFolder {
            local: dropped.to_path_buf(),
            name,
            is_folder,
        };
    };
    // The directory the list or the pane reports is checked by the **same**
    // rule the folder question uses: absolute, or the home marker `.` — the
    // protocol's own word for the directory a session starts in, and what the
    // browser's path really is before the person moves anywhere. A relative
    // name that is not the marker, and anything with a `..`, are still refused.
    let Some(directory) = safe_destination(directory) else {
        return DropPlan::Refused {
            reason: tr!("drop.bad-directory"),
        };
    };
    DropPlan::Upload {
        local: dropped.to_path_buf(),
        remote: remote_path(&directory, &name),
        name,
        is_folder,
    }
}

/// The file's own name — the part after the last separator.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// What a **drag** from one pane to the other carries.
///
/// The drag is the **OS's**: the window's own drag of a row becomes a file
/// drop, and the rules that plan it are the ones a drop from the desktop is
/// planned with — the name is sanitised, the path is one component, and
/// nothing is ever built into a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneDrag {
    /// A **local** file dragged onto the **remote** pane: it is uploaded.
    Local {
        /// The file on this machine.
        local: PathBuf,
        /// The file's own name.
        name: String,
        /// Whether the file is a folder.
        is_folder: bool,
    },
    /// A **remote** file dragged onto the **local** pane: it is downloaded.
    Remote {
        /// The path on the server — the folder and the name.
        remote: String,
        /// The file's own name.
        name: String,
        /// Whether the file is a folder.
        is_folder: bool,
    },
}

/// The plan of a drag between the panes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragPlan {
    /// The file goes to the **other** pane's current folder.
    Transfer {
        /// Where the bytes are read from.
        source: String,
        /// Where the bytes are written to.
        destination: String,
        /// The name the queue's row shows.
        name: String,
        /// Whether the file is a folder.
        is_folder: bool,
    },
    /// The drag cannot be made, and this is why.
    Refused {
        /// The sentence the status strip shows.
        reason: String,
    },
}

/// The plan of a drag **between the panes**.
///
/// The **destination** is the other pane's **current folder**, and the name
/// is **sanitised**: the remote name is a name a server may have chosen, so
/// it becomes one path component and never a command.
///
/// The **local** folder is joined with [`Path::join`] and not with a string:
/// a separator in the name would make a path the person did not choose.
pub fn plan_drag(drag: &PaneDrag, destination: &str) -> DragPlan {
    match drag {
        PaneDrag::Local {
            local,
            name,
            is_folder,
        } => {
            let Some(safe) = safe_component(name) else {
                return DragPlan::Refused {
                    reason: tr!("drop.bad-name"),
                };
            };
            let Some(directory) = safe_directory(destination) else {
                return DragPlan::Refused {
                    reason: tr!("drop.bad-directory"),
                };
            };
            DragPlan::Transfer {
                source: local.to_string_lossy().into_owned(),
                destination: remote_path(&directory, &safe),
                name: safe,
                is_folder: *is_folder,
            }
        }
        PaneDrag::Remote {
            remote,
            name,
            is_folder,
        } => {
            let Some(safe) = safe_component(name) else {
                return DragPlan::Refused {
                    reason: tr!("drop.bad-name"),
                };
            };
            if destination.trim().is_empty() {
                return DragPlan::Refused {
                    reason: tr!("drop.bad-directory"),
                };
            }
            DragPlan::Transfer {
                source: remote.clone(),
                destination: Path::new(destination)
                    .join(&safe)
                    .to_string_lossy()
                    .into_owned(),
                name: safe,
                is_folder: *is_folder,
            }
        }
    }
}

/// A name that is **safe to be one path component** on the server.
///
/// ## The rule
///
/// The name is **one component** of a conservative set of characters:
///
/// * letters and digits — of any script, because a file of this machine may
///   have any name at all;
/// * `.`, `_`, `-`, a space, `+`, `=`, `@` and `,`.
///
/// Everything else — a separator, a quote, a `&`, a `;`, a backtick — becomes
/// an underscore, so the name **cannot** be a command, a second argument or a
/// path of its own. The name is never given to a shell either way; this is
/// the second of the two guards, not the only one.
///
/// ## The refusals
///
/// * an empty name, `.` and `..` are **not** names;
/// * a name of only dots is a folder, not a name;
/// * a name with a NUL in it cannot be a file name at all.
pub fn safe_component(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    if name.contains('\0') {
        return None;
    }
    let mut safe = String::with_capacity(name.len());
    for character in name.chars() {
        if character.is_alphanumeric()
            || matches!(character, '.' | '_' | '-' | ' ' | '+' | '=' | '@' | ',')
        {
            safe.push(character);
        } else {
            safe.push('_');
        }
    }
    // A name of only dots is a folder (`...`), and a file cannot be named
    // that: the server would read it as *the parent*.
    if safe.trim_matches('.').is_empty() {
        return None;
    }
    Some(safe)
}

/// A directory on the server that a drop may be written into.
///
/// The rules are the same as the name's, one step up: the path is
/// **absolute** — a relative path would be resolved against whatever the
/// server's own working directory is — and it carries **no `..`**, because a
/// path that walks out of itself is not the directory it names.
pub fn safe_directory(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() || !path.starts_with('/') || path.contains('\0') {
        return None;
    }
    if path.split('/').any(|part| part == "..") {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    Some(if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    })
}

/// The path on the server: the directory and the name.
///
/// The name is **one component** and the join is a `/` — the path is handed to
/// the transfer engine as **one argument**, and it is never built into a
/// command line.
pub fn remote_path(directory: &str, name: &str) -> String {
    let directory = directory.trim_end_matches('/');
    if directory.is_empty() {
        format!("/{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// The **counted** rows of the folder question when one drag carries a set.
///
/// The count is the number of files the drag carried — **the whole set** —
/// because one drag has one destination and one answer places every file of it.
/// The panel used to name one file of a two-file drop, and the file it did not
/// name was the file that went missing without a word.
pub const DROP_FOLDER_SET_KEYS: [&str; 3] = [
    "drop.folder.asked-set-one",
    "drop.folder.asked-set-few",
    "drop.folder.asked-set-many",
];

/// The panel that asks **where** the dropped files should go.
///
/// `count` is the number of files the drag carried. With **one** file the row
/// names it (the question is the only line that says which dragged file
/// the answer belongs to); with a **set** the row counts the set, because naming
/// one file of it is how the others went missing. The question is asked only
/// when the pane does not know: a program that says where it is (`OSC 7`) needs
/// no answer, and a panel that asked anyway would be a question nobody has to
/// answer.
///
/// ## The question row is never a help row
///
/// The catalogue's site here is the question itself, and the title — *Upload
/// to a folder* — names no file: this row is the **only** line that says
/// which dragged file the answer belongs to, and its first half says why
/// the question is on the screen at all. A row the help toggle can hide
/// would leave an input field about a file nobody can see — the vault
/// panel's rule for the path of the store (e045dfaa), applied to the
/// subject of a question. It stays `Text`.
///
/// ## The kind is **stated**
///
/// The builder's own heading repeats the title, `Modal::new` drops it, and the question then leads at row 0 — where the constructor
/// used to promote a `Text` past its character threshold to a help line. The
/// English question passed that threshold for every real file name and the
/// Serbian one mostly did not, so whether the toggle could hide the subject
/// of a drop was a character count. The panel now **states** that its first
/// line is a question ([`crate::modal::FirstRowKind::Question`]), and the
/// promotion does not touch it in either language.
pub fn folder_modal(name: &str, count: usize, default_folder: &str) -> Modal {
    // One file: the row **names** it. A set: the row says how many
    // files the one answer carries, which is the fact a person dropping two
    // files needs to see before pressing *OK*.
    let asked = if count <= 1 {
        tr!("drop.folder.asked", "name" => name)
    } else {
        tr!(
            crate::app::counted_key(DROP_FOLDER_SET_KEYS, count),
            "count" => &count.to_string()
        )
    };
    let rows = vec![
        ModalRow::Heading(tr!("drop.folder.title")),
        // The subject of the question and the reason it is asked — visible
        // with the help off.
        ModalRow::Text(asked),
        ModalRow::Input {
            key: FOLDER.to_string(),
            label: tr!("drop.folder.label"),
            // The **session's own** directory, and never the root: the field
            // used to hold a literal `"/"`, so confirming a drop without
            // looking at it wrote the file to the root instead of to where the
            // person was working.
            field: Field::with_text(default_folder),
        },
        ModalRow::Buttons {
            buttons: vec![
                // The verb is the action the panel exists for.
                ModalButton::new("ok", tr!("drop.folder.upload")).primary(),
                ModalButton::new("cancel", tr!("button-cancel")),
            ],
            selected: 0,
        },
    ];
    Modal::new_with_first_row(
        tr!("drop.folder.title"),
        rows,
        crate::modal::FirstRowKind::Question,
    )
    .with_help_kind("drop-upload-folder-modal")
}

/// The folder the person typed.
pub fn read_folder(values: &[(String, String)]) -> Option<String> {
    values
        .iter()
        .find(|(key, _)| key == FOLDER)
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The SFTP protocol's own word for **the session's home directory**.
///
/// Every SFTP path is relative to it, `sftp-server` does **not** expand `~`,
/// and the browser already asks for `.` first. It is therefore the honest
/// spelling of "the home of this session" in a field a person can read.
pub const HOME_MARKER: &str = ".";

/// The folder the question **offers**.
///
/// The session's **current** directory: the one the shell reported (`OSC 7`),
/// and otherwise the session's **home**. It is never the root: the field used
/// to hold a literal `"/"`, so a person who pressed *OK* without reading the
/// panel sent the file to `/` when they were working in `~/reports`.
pub fn folder_default(cwd: Option<&str>) -> String {
    match cwd {
        Some(cwd) if !cwd.trim().is_empty() => cwd.trim().to_string(),
        _ => HOME_MARKER.to_string(),
    }
}

/// The directory a **typed or offered** folder answer may be written into.
///
/// `safe_directory`'s rule, with one addition the question needs: the home
/// marker `.` is a legitimate answer and it is not absolute — it is the
/// protocol's word for the directory the session starts in, which is exactly
/// what `folder_default` offers when the shell has not said where it is.
/// A name that walks out of itself (`..`) is still refused, and so is
/// anything the rules do not recognise.
pub fn safe_destination(path: &str) -> Option<String> {
    let path = path.trim();
    if path == HOME_MARKER || path == "./" {
        return Some(HOME_MARKER.to_string());
    }
    safe_directory(path)
}

/// The plan of a drop whose folder the person **typed**.
///
/// The typed folder is checked by the **same** rule the program's own
/// directory is checked by: a folder that is not absolute, or that walks out
/// of itself, is refused — a drop must not become a write anywhere else on
/// the server. The one exception is the home marker `.`, which is what the
/// question **offers** when the shell has not reported a directory.
pub fn plan_into(question: &FolderQuestion, folder: &str) -> DropPlan {
    let Some(directory) = safe_destination(folder) else {
        return DropPlan::Refused {
            reason: tr!("drop.bad-directory"),
        };
    };
    DropPlan::Upload {
        local: question.local.clone(),
        remote: remote_path(&directory, &question.name),
        name: question.name.clone(),
        is_folder: question_is_folder(question),
    }
}

/// The plans of a **set** of questions answered with one folder.
///
/// The set shares the answer, so it is checked once and planned together — the
/// whole drag goes to the directory the person named, and no file of it is left
/// behind.
pub fn plan_set_into(questions: &[FolderQuestion], folder: &str) -> Vec<DropPlan> {
    let Some(directory) = safe_destination(folder) else {
        return vec![DropPlan::Refused {
            reason: tr!("drop.bad-directory"),
        }];
    };
    questions
        .iter()
        .map(|question| DropPlan::Upload {
            local: question.local.clone(),
            remote: remote_path(&directory, &question.name),
            name: question.name.clone(),
            is_folder: question_is_folder(question),
        })
        .collect()
}

/// Whether the question was asked for a **folder**.
///
/// The question carries the flag: a folder drop that lost it on the way
/// through the panel would upload a tree as one missing file.
fn question_is_folder(question: &FolderQuestion) -> bool {
    question.is_folder
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path on this machine, for the tests.
    fn local(name: &str) -> PathBuf {
        PathBuf::from("/tmp").join(name)
    }

    #[test]
    fn a_local_pane_ignores_the_drop() {
        let plan = plan_drop(false, Some("/srv"), &local("a.txt"), Dropped::File);
        assert!(matches!(plan, DropPlan::Ignored { .. }));
    }

    #[test]
    fn a_remote_pane_uploads_to_the_working_directory() {
        let plan = plan_drop(true, Some("/srv/log"), &local("a.txt"), Dropped::File);
        match plan {
            DropPlan::Upload { remote, name, .. } => {
                assert_eq!(remote, "/srv/log/a.txt");
                assert_eq!(name, "a.txt");
            }
            other => panic!("the drop is an upload: {other:?}"),
        }
    }

    #[test]
    fn without_a_directory_the_folder_is_asked_for() {
        let plan = plan_drop(true, None, &local("a.txt"), Dropped::File);
        assert!(matches!(plan, DropPlan::AskForFolder { .. }));
    }

    #[test]
    fn a_name_with_an_ampersand_is_not_a_command() {
        let safe = safe_component("a&calc.exe").expect("the name is usable");
        assert_eq!(safe, "a_calc.exe");
        assert!(!safe.contains('&'));
    }

    #[test]
    fn a_name_with_separators_stays_one_component() {
        let safe = safe_component("../../x").expect("the name is usable");
        assert_eq!(safe, ".._.._x");
        assert!(!safe.contains('/'));
    }

    #[test]
    fn a_name_with_spaces_and_quotes_is_usable() {
        let safe = safe_component("a file \"with\" quotes.txt").expect("the name is usable");
        assert_eq!(safe, "a file _with_ quotes.txt");
    }

    #[test]
    fn a_dot_dot_is_not_a_name() {
        assert!(safe_component("..").is_none());
        assert!(safe_component(".").is_none());
        assert!(safe_component("").is_none());
    }

    #[test]
    fn a_directory_that_walks_out_is_refused() {
        assert!(safe_directory("/srv/../etc").is_none());
        assert!(safe_directory("relative/path").is_none());
        assert_eq!(
            safe_directory("/srv/log/").expect("the path is usable"),
            "/srv/log"
        );
    }

    /// The **preview** is read from the plans the release carries out — the
    /// folder it names is the plan's own path.
    #[test]
    fn the_preview_names_the_folder_of_the_plan() {
        let plans = vec![
            DropPlan::Upload {
                local: local("a.txt"),
                remote: "/incoming/a.txt".to_string(),
                name: "a.txt".to_string(),
                is_folder: false,
            },
            DropPlan::Upload {
                local: local("b.txt"),
                remote: "/incoming/b.txt".to_string(),
                name: "b.txt".to_string(),
                is_folder: false,
            },
        ];
        let preview = preview_of(&plans, Some("demo")).expect("the drag has a preview");
        assert_eq!(preview.text, "Upload 2 files to demo:/incoming");
        // Without an alias the folder is still named.
        let plain = preview_of(&plans, None).expect("the drag has a preview");
        assert_eq!(plain.text, "Upload 2 files to /incoming");
    }

    /// The **paths** a terminal drop writes are counted in the preview.
    #[test]
    fn the_preview_counts_the_paths_a_terminal_drop_writes() {
        let plans = vec![DropPlan::WritePaths {
            text: "'/tmp/a.txt' ".to_string(),
            count: 2,
        }];
        let preview = preview_of(&plans, Some("demo")).expect("the drag has a preview");
        assert_eq!(preview.text, "Insert 2 file paths");
    }

    /// A **refusal** previews its reason, and nothing else.
    #[test]
    fn the_preview_of_a_refusal_is_its_reason() {
        let plans = vec![DropPlan::Ignored {
            reason: "This pane is a local shell — there is nothing to upload to.".to_string(),
        }];
        let preview = preview_of(&plans, None).expect("the drag has a preview");
        assert_eq!(
            preview.text,
            "This pane is a local shell — there is nothing to upload to."
        );
        assert_eq!(preview.row, None, "a refusal has no row to mark");
    }

    /// One drag, two files, **one** answer: the plan carries both.
    #[test]
    fn the_folder_answer_plans_the_whole_set() {
        let questions = vec![
            FolderQuestion {
                local: local("first one.txt"),
                name: "first one.txt".to_string(),
                is_folder: false,
            },
            FolderQuestion {
                local: local("tëst two.txt"),
                name: "tëst two.txt".to_string(),
                is_folder: true,
            },
        ];
        let plans = plan_set_into(&questions, "/srv/log");
        let uploads: Vec<(String, bool)> = plans
            .iter()
            .map(|plan| match plan {
                DropPlan::Upload {
                    remote, is_folder, ..
                } => (remote.clone(), *is_folder),
                other => panic!("the answer is an upload for every file: {other:?}"),
            })
            .collect();
        assert_eq!(
            uploads,
            vec![
                ("/srv/log/first one.txt".to_string(), false),
                ("/srv/log/tëst two.txt".to_string(), true),
            ],
            "the folder the person named carries both files, and each keeps its \n               own kind"
        );
        // A folder that is not safe refuses the set **once**, with one sentence.
        let refused = plan_set_into(&questions, "../etc");
        assert_eq!(refused.len(), 1, "one sentence for one refusal");
        assert!(matches!(refused[0], DropPlan::Refused { .. }));
    }
}
