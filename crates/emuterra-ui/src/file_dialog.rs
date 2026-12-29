//! The **operating system's own file picker** — one seam, two platforms.
//!
//! ## What this is
//!
//! A download asks the **OS** where the file goes, and an upload asks the
//! **OS** which files come — on Windows and on Linux alike. There is **no
//! typed path** in the flow: the person picks a file the way they pick a file
//! in every other program.
//!
//! ## Why one seam
//!
//! Because "the picker" is **one fact** and not three. The order the helpers
//! are asked in, the way a **cancel** is read, the way an answer is parsed
//! and the way the call is kept off the window's thread are written down
//! **once** here. The two platform halves are the only things that differ, and
//! they are the only things that *have* to differ: Windows has the shell's
//! own `IFileOpenDialog`, and Linux has the desktop's helpers.
//!
//! ## The order
//!
//! 1. **The platform's own dialog** — Windows' `IFileOpenDialog` and
//!    `IFileSaveDialog`.
//! 2. **`zenity`** — the GNOME helper.
//! 3. **`kdialog`** — the KDE helper.
//! 4. **The app's own pane** — the caller draws it, so the seam answers
//!    [`PickerError::NoPicker`] and the caller opens the page's local pane
//!    instead.
//!
//! The order is a **function** ([`helper_chain`]), so a test can ask what the
//! module *would* do on a machine with and without `zenity` — and the order
//! is **one** answer, not three answers in three places.
//!
//! ## A cancel is not an error
//!
//! The person who changes their mind has done nothing wrong, and the program
//! **does not** show them an error. The helpers say "cancel" with their own
//! exit code and the shell says it with an `HRESULT`; both become
//! [`Pick::Cancelled`], which is a **different thing** from an error rather
//! than an error with a polite sentence.
//!
//! ## The call blocks, so it runs on a worker thread
//!
//! The OS's dialog is modal to itself: it does not return until the person
//! answers it. Run on the window's thread, that would **freeze the terminal**
//! behind it — so the call is made on a **worker** ([`on_worker`]) and the
//! answer comes back through a channel the window drains on its next tick
//! ([`PickHandle::answer`]).
//!
//! ## What the platform half needs
//!
//! The Windows half is COM: the shell's dialogs are COM objects, and a thread
//! that has not initialised COM cannot show one. Every `unsafe` there carries
//! a `SAFETY` note saying what the pointer is and why it is valid.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

// ---------------------------------------------------------------------------
// What is asked
// ---------------------------------------------------------------------------

/// What the picker is asked for.
///
/// The **kind** is not a field: an open and a save are two different
/// questions, and the two functions that ask them ([`pick_open`] and
/// [`pick_save`]) say which one is being asked. A request that could be both
/// would be a request whose answer nobody could read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickRequest {
    /// The **file types** the dialog offers, in order.
    ///
    /// Empty means the dialog shows every file. A filter is a name the person
    /// reads and the patterns it stands for (`*.pem`, `id_*`); the first is
    /// the one the dialog starts on. SSH keys often have **no** extension, so
    /// a key filter keeps an “all files” escape hatch beside its patterns.
    pub filters: Vec<FileFilter>,
    /// The folder the dialog opens in.
    ///
    /// `None` means the **platform's own default place** — the dialog's
    /// "last folder", or the person's home. It is not the working directory:
    /// the person is picking a file, not naming one.
    pub folder: Option<PathBuf>,
    /// The name a **save** dialog suggests.
    ///
    /// Empty means the dialog suggests its own (usually *New folder* or the
    /// folder's name).
    pub suggested_name: String,
    /// Whether **several** files may be chosen (an open).
    ///
    /// A save is always one file: a save that chose two files would have to
    /// say which one it meant.
    pub multiple: bool,
    /// Whether the person chooses a **folder** (an open of a directory).
    ///
    /// The three platform dialogs cannot mix files and folders in one
    /// dialog, so *Upload folder…* is its own question.
    pub directory: bool,
}

impl PickRequest {
    /// An **open**: the person chooses files that are there.
    pub fn open() -> Self {
        Self::default()
    }

    /// A **save**: the person chooses where one file goes.
    pub fn save(name: &str) -> Self {
        Self {
            suggested_name: name.to_string(),
            ..Self::default()
        }
    }

    /// The folder the dialog opens in.
    pub fn in_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }

    /// Whether several files may be chosen.
    pub fn multiple(mut self, yes: bool) -> Self {
        self.multiple = yes;
        self
    }

    /// Whether the dialog chooses a **folder** and not a file.
    pub fn directory(mut self, yes: bool) -> Self {
        self.directory = yes;
        self
    }

    /// Adds a **file type** the dialog offers.
    pub fn with_filter(mut self, name: impl Into<String>, patterns: &[&str]) -> Self {
        self.filters.push(FileFilter {
            name: name.into(),
            patterns: patterns.iter().map(|p| p.to_string()).collect(),
        });
        self
    }
}

/// One **file type** a picker offers: the name the person reads and the
/// patterns it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    /// The label in the dialog's type list — “Key files”.
    pub name: String,
    /// The patterns the label stands for — `*.pem`, `id_*`, `*`.
    pub patterns: Vec<String>,
}

/// The window the dialogs are made **transient** for: an X11 window id or a
/// Windows `HWND`, `0` for none (Wayland, or a window not yet made).
static PARENT_WINDOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Records the window's native handle, so the OS dialog opens on top of it.
pub fn set_parent_window(id: u64) {
    PARENT_WINDOW.store(id, std::sync::atomic::Ordering::Relaxed);
}

/// The recorded parent window, `None` when there is none.
pub fn parent_window() -> Option<u64> {
    match PARENT_WINDOW.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        id => Some(id),
    }
}

/// Reads the native id out of a winit window and records it (X11 window id,
/// Windows `HWND`; nothing on Wayland).
pub fn remember_parent_of(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = window.window_handle() else {
        return;
    };
    match handle.as_raw() {
        // `c_ulong` is 32 bits on Windows and 64 on Linux: the cast is the portable one.
        #[allow(clippy::unnecessary_cast)]
        RawWindowHandle::Xlib(h) => set_parent_window(h.window as u64),
        RawWindowHandle::Xcb(h) => set_parent_window(u64::from(h.window.get())),
        RawWindowHandle::Win32(h) => set_parent_window(h.hwnd.get() as u64),
        _ => {}
    }
}

/// The **download's** question — *where does this file go*.
pub const ASK_SAVE: usize = 0;
/// The **upload's** question — *which files to send*.
pub const ASK_OPEN: usize = 1;

/// The **picker's** two questions — the catalogue's keys.
///
/// The picker is the **operating system's** dialog and the window draws no
/// button for it, so the CLI's parity walk would never see it: this list is
/// the picker's **one** list of questions, the window's own sentences read
/// out of it, and the walk reads it too.
pub const PICKER_QUESTION_KEYS: [&str; 2] = ["sftp-picker.asking-save", "sftp-picker.asking-open"];

/// The word of the **download's** question — the window's own sentence.
pub fn ask_save() -> String {
    emuterra_session::tr!(PICKER_QUESTION_KEYS[ASK_SAVE])
}

/// The word of the **upload's** question — the window's own sentence.
pub fn ask_open() -> String {
    emuterra_session::tr!(PICKER_QUESTION_KEYS[ASK_OPEN])
}

/// Which of the two questions is being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    /// The person chooses files that are **there**.
    Open,
    /// The person chooses where one file **goes**.
    Save,
}

// ---------------------------------------------------------------------------
// What was answered
// ---------------------------------------------------------------------------

/// What the picker answered.
///
/// The two answers are **different things**, not one thing and an error: a
/// person who cancelled did nothing wrong, and a program
/// that shows an error for that teaches a person to distrust its errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// The person chose these paths, in the order the picker named them.
    Chosen(Vec<PathBuf>),
    /// The person **cancelled**.
    Cancelled,
}

impl Pick {
    /// The paths the person chose, if they chose any.
    pub fn paths(&self) -> &[PathBuf] {
        match self {
            Pick::Chosen(paths) => paths,
            Pick::Cancelled => &[],
        }
    }

    /// Whether the person cancelled.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Pick::Cancelled)
    }
}

/// Why the picker could not answer.
///
/// Every variant is a **failure of the machine**, never of the person: a
/// cancel is [`Pick::Cancelled`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerError {
    /// **No picker** on this machine.
    ///
    /// The caller draws the **app's own pane** instead — the fallback is not
    /// a failure.
    NoPicker,
    /// The picker ran and **failed**.
    Failed(String),
    /// The picker answered with something **not usable**.
    Unusable(String),
}

impl std::fmt::Display for PickerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PickerError::NoPicker => f.write_str(&emuterra_session::tr!("file-picker.missing")),
            PickerError::Failed(why) => write!(
                f,
                "{}",
                emuterra_session::tr!("file-picker.failed", "why" => why)
            ),
            PickerError::Unusable(why) => write!(
                f,
                "{}",
                emuterra_session::tr!("file-picker.unusable", "why" => why)
            ),
        }
    }
}

impl std::error::Error for PickerError {}

// ---------------------------------------------------------------------------
// The order
// ---------------------------------------------------------------------------

/// A way of asking the person for a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Helper {
    /// The **platform's own** dialog — Windows' `IFileOpenDialog` and
    /// `IFileSaveDialog`.
    Platform,
    /// **`zenity`**, the GNOME helper.
    Zenity,
    /// **`kdialog`**, the KDE helper.
    Kdialog,
    /// The **app's own pane** — the caller draws it.
    OwnPane,
}

impl Helper {
    /// The program this helper is, when it is a program.
    ///
    /// `None` for the two that are not commands: the platform's dialog is a
    /// COM call and the app's own pane is drawn by the caller.
    pub fn program(self) -> Option<&'static str> {
        match self {
            Helper::Zenity => Some("zenity"),
            Helper::Kdialog => Some("kdialog"),
            Helper::Platform | Helper::OwnPane => None,
        }
    }
}

/// The helpers the seam asks, **in order**.
///
/// The order is the rule: the platform's own dialog first,
/// then the desktop's helpers, and the app's own pane last.
///
/// The chain is the **same on every platform**: what differs is which of
/// them is **there**. Linux has no platform dialog in the closure — its own
/// file chooser is a GTK library this program does not carry — and the
/// desktop's helpers are the way it is reached there.
pub fn helper_chain() -> Vec<Helper> {
    vec![
        Helper::Platform,
        Helper::Zenity,
        Helper::Kdialog,
        Helper::OwnPane,
    ]
}

/// The helper the seam would use, given what the machine has.
///
/// The **first** one in [`helper_chain`] that is there wins. The app's own
/// pane is always there: it is the caller's own page.
pub fn helper_for(platform: bool, zenity: bool, kdialog: bool) -> Helper {
    let present = |helper: Helper| match helper {
        Helper::Platform => platform,
        Helper::Zenity => zenity,
        Helper::Kdialog => kdialog,
        Helper::OwnPane => true,
    };
    helper_chain()
        .into_iter()
        .find(|helper| present(*helper))
        .unwrap_or(Helper::OwnPane)
}

/// The program the helper is on this machine — its **full path**.
fn helper_program(helper: Helper, path: Option<&OsStr>) -> Option<PathBuf> {
    helper
        .program()
        .and_then(|program| program_path(program, path))
}

/// The program the helper is on this machine — its **full path**.
///
/// `None` when it is not there.
///
/// ## Why the **path** and not the name
///
/// Because the program that was **found** must be the program that is
/// **run**. A bare name is looked up **again** by the operating system, in
/// the **process's** `PATH` — and that is not the `PATH` the caller asked
/// about. A seam that found one program and ran another is a seam that
/// answers a question nobody asked.
///
/// ## Why the `PATH` is a parameter
///
/// So that the answer can be asked about a machine that is not this one, and
/// so that "there is no picker here" is a thing a test can ask for.
pub fn program_path(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    std::env::split_paths(path).find_map(|dir| {
        if dir.as_os_str().is_empty() {
            return None;
        }
        program_names(program).into_iter().find_map(|name| {
            let candidate = dir.join(&name);
            candidate.is_file().then_some(candidate)
        })
    })
}

/// Whether the program named is on the `PATH`.
pub fn program_on_path(program: &str, path: Option<&OsStr>) -> bool {
    program_path(program, path).is_some()
}

/// The names a program may have on this platform.
///
/// Windows' programs end in `.exe`, and a program that is installed there is
/// found by its bare name in a `PATH` lookup.
fn program_names(program: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        vec![program.to_string(), format!("{program}.exe")]
    }
    #[cfg(not(windows))]
    {
        vec![program.to_string()]
    }
}

// ---------------------------------------------------------------------------
// The command line
// ---------------------------------------------------------------------------

/// The command line a helper is asked with, when it is a command.
///
/// The line is a **function** of the request — the folder it opens in, the
/// name it suggests, whether several files may be chosen — and not a guess
/// written at the call site.
///
/// `None` for the two helpers that are not commands: the platform's own
/// dialog is a COM call, and the app's own pane is drawn by the caller.
pub fn helper_command(
    helper: Helper,
    kind: PickKind,
    request: &PickRequest,
) -> Option<Vec<String>> {
    helper_command_for(helper, kind, request, parent_window())
}

/// [`helper_command`] with the parent window **named** (an X11 window id), so
/// the command line can be proved without the process-wide record.
pub fn helper_command_for(
    helper: Helper,
    kind: PickKind,
    request: &PickRequest,
    parent: Option<u64>,
) -> Option<Vec<String>> {
    match helper {
        Helper::Platform | Helper::OwnPane => None,
        Helper::Zenity => Some(zenity_command(kind, request, parent)),
        Helper::Kdialog => Some(kdialog_command(kind, request, parent)),
    }
}

/// `zenity`'s command line.
///
/// `zenity --file-selection` opens the chooser; `--multiple` lets the person
/// choose several; `--save --confirm-overwrite` turns it into the **save**
/// dialog and asks before it overwrites a file that is there.
fn zenity_command(kind: PickKind, request: &PickRequest, parent: Option<u64>) -> Vec<String> {
    // The window id is an X11 one: no other platform passes it to a helper.
    #[cfg(not(unix))]
    let _ = parent;
    let mut args = vec!["--file-selection".to_string()];
    match kind {
        PickKind::Open => {
            if request.directory {
                args.push("--directory".to_string());
            }
            if request.multiple {
                args.push("--multiple".to_string());
            }
        }
        PickKind::Save => {
            args.push("--save".to_string());
            args.push("--confirm-overwrite".to_string());
        }
    }
    // On top of our window: modal, and attached to it where X11 lets it.
    args.push("--modal".to_string());
    #[cfg(unix)]
    if let Some(id) = parent {
        args.push(format!("--attach={id}"));
    }
    if let Some(start) = the_start_path(kind, request) {
        args.push(format!("--filename={}", start.display()));
    }
    // The file types the request offers: zenity reads
    // `--file-filter=Name | pat1 pat2`, one per type.
    for filter in &request.filters {
        args.push(format!(
            "--file-filter={} | {}",
            filter.name,
            filter.patterns.join(" ")
        ));
    }
    args
}

/// `kdialog`'s command line.
///
/// `kdialog --getopenfilename` opens the chooser and `--getsavefilename`
/// turns it into the save dialog; the folder is the **positional** argument
/// they take.
///
/// `kdialog` has no way to suggest a **name** for the save, so the request's
/// name is dropped there: the dialog suggests its own. That is a fact about
/// the helper, and it is written down here rather than discovered by a person
/// who wonders why the name is missing.
fn kdialog_command(kind: PickKind, request: &PickRequest, parent: Option<u64>) -> Vec<String> {
    // The window id is an X11 one: no other platform passes it to a helper.
    #[cfg(not(unix))]
    let _ = parent;
    let mut args = Vec::new();
    #[cfg(unix)]
    if let Some(id) = parent {
        args.push("--attach".to_string());
        args.push(id.to_string());
    }
    args.push(
        match kind {
            PickKind::Open if request.directory => "--getexistingdirectory",
            PickKind::Open => "--getopenfilename",
            PickKind::Save => "--getsavefilename",
        }
        .to_string(),
    );
    if kind == PickKind::Open && request.multiple && !request.directory {
        args.push("--multiple".to_string());
    }
    if let Some(folder) = &request.folder {
        args.push(folder.display().to_string());
    }
    // The file types the request offers: kdialog reads a
    // positional `Name (*.pem *.key)` filter after the starting folder.
    if !request.filters.is_empty() {
        let spec = request
            .filters
            .iter()
            .map(|f| format!("{} ({})", f.name, f.patterns.join(" ")))
            .collect::<Vec<_>>()
            .join("\n");
        args.push(spec);
    }
    args
}

/// The path a helper is asked to **start** at.
///
/// An open starts at the folder; a save starts at the folder **with** the
/// name the request suggests, because that is the file the person is about
/// to write.
fn the_start_path(kind: PickKind, request: &PickRequest) -> Option<PathBuf> {
    match (&request.folder, kind) {
        (Some(folder), PickKind::Save) if !request.suggested_name.is_empty() => {
            Some(folder.join(&request.suggested_name))
        }
        (Some(folder), _) => Some(folder.clone()),
        (None, PickKind::Save) if !request.suggested_name.is_empty() => {
            Some(PathBuf::from(&request.suggested_name))
        }
        (None, _) => None,
    }
}

// ---------------------------------------------------------------------------
// The answer
// ---------------------------------------------------------------------------

/// The exit code the helpers use for **"the person cancelled"**.
///
/// `zenity` and `kdialog` both answer a cancel with `1`; every other
/// non-zero code is a failure of the helper itself.
const CANCEL_EXIT: i32 = 1;

/// What a helper's **exit code** and **output** mean.
///
/// ## The cancel
///
/// The helper's cancel exit is [`Pick::Cancelled`] — **not** an error. The person changed their mind and the program has
/// nothing to say about that.
///
/// ## The paths
///
/// The output is read by the helper's own parser ([`parse_lines`] for
/// `zenity`, [`parse_quoted`] for `kdialog`) and the paths that are **not
/// there** are dropped: a picker that names a file that does not exist named
/// something nobody can open. A **save** is the exception — the file the
/// person is about to write is not there yet.
pub fn answer_from(
    helper: Helper,
    kind: PickKind,
    code: i32,
    output: &str,
) -> Result<Pick, PickerError> {
    if code == CANCEL_EXIT {
        return Ok(Pick::Cancelled);
    }
    if code != 0 {
        return Err(PickerError::Failed(emuterra_session::tr!(
            "file-picker.exit-code",
            "code" => &code.to_string()
        )));
    }
    let names = match helper {
        Helper::Kdialog => parse_quoted(output),
        _ => parse_lines(output),
    };
    if names.is_empty() {
        return Err(PickerError::Unusable(emuterra_session::tr!(
            "file-picker.named-no-file"
        )));
    }
    let paths: Vec<PathBuf> = names.into_iter().map(PathBuf::from).collect();
    let paths = if kind == PickKind::Save {
        paths
    } else {
        paths_that_exist(paths)
    };
    if paths.is_empty() {
        return Err(PickerError::Unusable(emuterra_session::tr!(
            "file-picker.named-no-file-there"
        )));
    }
    Ok(Pick::Chosen(paths))
}

/// The paths a helper's **newline-separated** output names.
///
/// The order is kept — the person chose them in that order — and the **empty**
/// lines are dropped: a helper that writes a trailing newline has not named
/// two files. The paths themselves are **not** trimmed: a path is a path, and
/// a program that rewrites one has changed it.
pub fn parse_lines(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// The paths a helper's **quoted** output names.
///
/// `kdialog` writes several chosen files as `"/one" "/two"` on one line. A
/// single file is written **plain**, so an output without a quote is one
/// path.
pub fn parse_quoted(output: &str) -> Vec<String> {
    let text = output.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if !text.contains('"') {
        return vec![text.to_string()];
    }
    let mut paths = Vec::new();
    let mut current = String::new();
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '"' => {
                if inside {
                    paths.push(std::mem::take(&mut current));
                    inside = false;
                } else {
                    inside = true;
                }
            }
            c if inside => current.push(c),
            _ => {}
        }
    }
    if !current.is_empty() {
        paths.push(current);
    }
    paths
}

/// The paths that are **there**.
///
/// A path that is not there is not an answer. The order is kept.
pub fn paths_that_exist(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().filter(|path| path.exists()).collect()
}

// ---------------------------------------------------------------------------
// The seam
// ---------------------------------------------------------------------------

/// The files the person chose.
///
/// The answer is [`Pick::Cancelled`] when the person cancelled and
/// [`PickerError`] when the machine could not answer; the two are different
/// things and the caller says so differently.
pub fn pick_open(request: &PickRequest) -> Result<Pick, PickerError> {
    pick_open_in(request, std::env::var_os("PATH").as_deref())
}

/// The file the person chose.
pub fn pick_save(request: &PickRequest) -> Result<Pick, PickerError> {
    pick_save_in(request, std::env::var_os("PATH").as_deref())
}

/// The files the person chose, with the `PATH` the helpers are looked for in.
///
/// The `PATH` is a **parameter** so that the answer can be asked about a
/// machine that is not this one — and so that "there is no picker here" is a
/// thing a test can ask for.
pub fn pick_open_in(request: &PickRequest, path: Option<&OsStr>) -> Result<Pick, PickerError> {
    pick(PickKind::Open, request, path)
}

/// The file the person chose, with the `PATH` the helpers are looked for in.
pub fn pick_save_in(request: &PickRequest, path: Option<&OsStr>) -> Result<Pick, PickerError> {
    pick(PickKind::Save, request, path)
}

/// The seam's one walk down the chain.
///
/// The **helper** is chosen by [`helper_for`] — the same rule the test asks
/// — and the answer comes from that one helper. A helper that **failed** is
/// not retried with another: a person who was shown two error dialogs would
/// not know which one to believe.
fn pick(kind: PickKind, request: &PickRequest, path: Option<&OsStr>) -> Result<Pick, PickerError> {
    // The helper, and **the program that is it** — the full path, so the
    // program that was found is the program that is run.
    let zenity = helper_program(Helper::Zenity, path);
    let kdialog = helper_program(Helper::Kdialog, path);
    let helper = helper_for(
        // The platform's own dialog is a **compile-time** fact: it is Windows'
        // shell, and Linux has no such dialog in the closure.
        cfg!(windows),
        zenity.is_some(),
        kdialog.is_some(),
    );
    match helper {
        Helper::Platform => {
            #[cfg(windows)]
            {
                platform::pick(kind, request)
            }
            #[cfg(not(windows))]
            {
                // `helper_for` only answers `Platform` when the platform has
                // one, so this is unreachable — and it says so rather than
                // pretending.
                Err(PickerError::NoPicker)
            }
        }
        Helper::Zenity => run_helper(helper, kind, request, zenity),
        Helper::Kdialog => run_helper(helper, kind, request, kdialog),
        // The chain's end is the app's own pane, which the **caller** draws.
        Helper::OwnPane => Err(PickerError::NoPicker),
    }
}

/// Runs a helper and reads its answer.
///
/// The helper is run by its **full path**: the program that was found in the
/// caller's `PATH` is the program that runs, and not another one that
/// happens to have the same name earlier in the **process's** `PATH`.
fn run_helper(
    helper: Helper,
    kind: PickKind,
    request: &PickRequest,
    program: Option<PathBuf>,
) -> Result<Pick, PickerError> {
    let Some(program) = program else {
        return Err(PickerError::NoPicker);
    };
    let Some(args) = helper_command(helper, kind, request) else {
        return Err(PickerError::NoPicker);
    };
    let mut command = std::process::Command::new(&program);
    command.args(&args);
    #[cfg(unix)]
    if let Some(id) = parent_window() {
        command.env("WINDOWID", id.to_string());
    }
    let output = command.output().map_err(|why| {
        PickerError::Failed(emuterra_session::tr!(
            "file-picker.could-not-run",
            "program" => &program.display().to_string(),
            "why" => &why.to_string()
        ))
    })?;
    let code = output.status.code().ok_or_else(|| {
        PickerError::Failed(emuterra_session::tr!(
            "file-picker.no-exit-code",
            "program" => &program.display().to_string()
        ))
    })?;
    let answer = answer_from(helper, kind, code, &String::from_utf8_lossy(&output.stdout));
    // What the helper **said** on its error output is part of the failure:
    // "the picker failed" without the helper's own words is a sentence that
    // tells nobody anything.
    match answer {
        Err(PickerError::Failed(why)) => {
            let said = String::from_utf8_lossy(&output.stderr);
            let said = said.trim();
            if said.is_empty() {
                Err(PickerError::Failed(why))
            } else {
                // The **frame** is the catalogue's and the helper's own words
                // are the **value**: what the helper said is not the window's
                // to translate, but the sentence around it is.
                Err(PickerError::Failed(emuterra_session::tr!(
                    "file-picker.said",
                    "why" => &why,
                    "said" => said
                )))
            }
        }
        other => other,
    }
}

// ---------------------------------------------------------------------------
// The worker thread
// ---------------------------------------------------------------------------

/// A picker's answer, on its way back to the window.
///
/// The window **drains** it on its next tick ([`PickHandle::answer`]): the
/// OS's dialog is up on the worker's thread and the window keeps drawing.
#[derive(Debug)]
pub struct PickHandle {
    receiver: Receiver<Result<Pick, PickerError>>,
}

impl PickHandle {
    /// The answer, if it has arrived.
    ///
    /// `None` while the dialog is still up — which is the **normal** state
    /// for as long as the person is looking at it.
    pub fn answer(&self) -> Option<Result<Pick, PickerError>> {
        self.receiver.try_recv().ok()
    }

    /// The answer, **waiting** for it.
    ///
    /// For the tests and for a caller that has nothing else to do while the
    /// person decides.
    pub fn wait(self) -> Result<Pick, PickerError> {
        self.receiver.recv().unwrap_or_else(|_| {
            Err(PickerError::Failed(emuterra_session::tr!(
                "file-picker.thread-ended"
            )))
        })
    }
}

/// Runs the pick on a **worker thread** and hands the answer back.
///
/// The OS's dialog is modal to itself: it does not return until the person
/// answers it. On the window's thread that would **freeze the terminal**
/// behind it, so the call is made here.
///
/// The `work` is a **closure** and not a request, so the rule can be tested
/// without a dialog: a test hands in a closure that sleeps, and sees that the
/// caller was not made to wait and that the work ran on another thread.
pub fn on_worker<F>(work: F) -> PickHandle
where
    F: FnOnce() -> Result<Pick, PickerError> + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        // The answer is sent even when the work failed: the caller is waiting
        // for an answer, and a channel that closed with nothing in it would
        // be a silent no-op.
        let _ = sender.send(work());
    });
    PickHandle { receiver }
}

/// The files the person chose, asked on a **worker thread**.
pub fn pick_open_async(request: PickRequest) -> PickHandle {
    on_worker(move || pick_open(&request))
}

/// The file the person chose, asked on a **worker thread**.
pub fn pick_save_async(request: PickRequest) -> PickHandle {
    on_worker(move || pick_save(&request))
}

// ---------------------------------------------------------------------------
// How the window asks
// ---------------------------------------------------------------------------

/// How the window asks for a file.
///
/// The **OS's own** dialog is the real one ([`OsPicker`]); a **test's** one
/// answers without asking anybody. The trait is here so that the **flows**
/// can be proved without a display server and without a person — and so that
/// "the picker" is still **one** fact: the trait's two methods are the
/// seam's two doors, and nothing else asks.
pub trait FilePicker: Send + Sync {
    /// The file the person chose for a **save**.
    fn pick_save(&self, request: PickRequest) -> PickHandle;

    /// The files the person chose for an **open**.
    fn pick_open(&self, request: PickRequest) -> PickHandle;

    /// Whether asking puts the operating system's dialog on the screen.
    fn opens_system_dialog(&self) -> bool {
        false
    }
}

/// A picker that shows nothing, and says why.
///
/// The **default** in the window: only the program installs [`OsPicker`], so a
/// window nobody wired up cannot put a dialog on the screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPicker;

impl FilePicker for NoPicker {
    fn pick_save(&self, _request: PickRequest) -> PickHandle {
        on_worker(|| Err(PickerError::NoPicker))
    }

    fn pick_open(&self, _request: PickRequest) -> PickHandle {
        on_worker(|| Err(PickerError::NoPicker))
    }
}

/// The **OS's own** picker: the shell's dialog, asked on a worker thread.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsPicker;

impl FilePicker for OsPicker {
    fn pick_save(&self, request: PickRequest) -> PickHandle {
        pick_save_async(request)
    }

    fn pick_open(&self, request: PickRequest) -> PickHandle {
        pick_open_async(request)
    }

    fn opens_system_dialog(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// The platform's own dialog (Windows)
// ---------------------------------------------------------------------------

/// Windows' own file dialogs: the shell's `IFileOpenDialog` and
/// `IFileSaveDialog`.
///
/// ## Why COM
///
/// The shell's dialogs **are** COM objects, and a thread that has not
/// initialised COM cannot show one. The worker thread initialises COM for
/// itself ([`Com`]) and undoes it when it is done.
///
/// ## Why the `windows` crate and not `windows-sys`
///
/// The COM **vtable** of `IFileOpenDialog` is in the `windows` crate; `windows-sys` carries the CLSID but not the interface,
/// so a `windows-sys`-only implementation would hand-roll the vtable.
#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};

    use emuterra_session::tr;
    use windows::core::{IUnknown, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx,
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
        SHCreateItemFromParsingName, FILEOPENDIALOGOPTIONS, FOS_ALLOWMULTISELECT,
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
        FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    use super::{Pick, PickKind, PickRequest, PickerError};

    /// The `HRESULT` the shell's dialogs answer a **cancel** with:
    /// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`.
    const CANCELLED: u32 = 0x8007_04C7;

    /// `RPC_E_CHANGED_MODE`: COM was already initialised on this thread in
    /// another mode. The dialogs work in it too, so the pick carries on.
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

    /// COM on **this** thread.
    ///
    /// The dialogs are COM objects, and a thread that has not initialised COM
    /// cannot show one.
    struct Com {
        /// Whether this thread owns a `CoInitializeEx` it must undo.
        owned: bool,
    }

    impl Com {
        /// Initialises COM on the calling thread.
        fn init() -> Result<Self, PickerError> {
            // SAFETY: `CoInitializeEx` takes a null reserved pointer and a
            // mode; it initialises COM on the calling thread and answers with
            // an HRESULT. There is no pointer to be invalid here.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            match hr.0 {
                // `S_OK` (0) and `S_FALSE` (1): COM is initialised here.
                0 | 1 => Ok(Com { owned: true }),
                code if code == RPC_E_CHANGED_MODE => Ok(Com { owned: false }),
                _ => Err(PickerError::Failed(tr!(
                    "file-picker.com-not-started",
                    "code" => &format!("{hr:?}")
                ))),
            }
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.owned {
                // SAFETY: `CoUninitialize` must be called once for every
                // successful `CoInitializeEx` on the same thread; this is
                // that thread, and this is that call.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// Asks the shell's own dialog.
    pub fn pick(kind: PickKind, request: &PickRequest) -> Result<Pick, PickerError> {
        // COM is undone when `com` goes out of scope, whatever the answer was.
        let _com = Com::init()?;
        match kind {
            PickKind::Open => open(request),
            PickKind::Save => save(request),
        }
    }

    /// The shell's **open** dialog.
    fn open(request: &PickRequest) -> Result<Pick, PickerError> {
        // SAFETY: `CoCreateInstance` asks the shell for its common open
        // dialog. The crate's `IFileOpenDialog` owns the reference the shell
        // hands back and releases it when it is dropped.
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None::<&IUnknown>, CLSCTX_INPROC_SERVER) }
                .map_err(|why| {
                PickerError::Failed(tr!(
                    "file-picker.not-opened",
                    "why" => &why.to_string()
                ))
            })?;
        // SAFETY: `GetOptions` reads the flags the dialog holds and writes
        // through no pointer.
        let mut options = unsafe { dialog.GetOptions() }.unwrap_or(FILEOPENDIALOGOPTIONS(0));
        options |= FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST;
        if request.directory {
            options |= FOS_PICKFOLDERS;
        } else if request.multiple {
            options |= FOS_ALLOWMULTISELECT;
        }
        // SAFETY: `SetOptions` takes the flags by value and writes through no
        // pointer.
        unsafe { dialog.SetOptions(options) }.map_err(|why| {
            PickerError::Failed(tr!(
                "file-picker.not-set-up",
                "why" => &why.to_string()
            ))
        })?;
        if let Some(folder) = &request.folder {
            set_folder(&dialog, folder)?;
        }
        set_filters(&dialog, &request.filters)?;
        // SAFETY: `Show` takes the owner window (our window's `HWND`, or none)
        // and returns an HRESULT. The dialog is over when it returns.
        match unsafe { dialog.Show(owner()) } {
            Ok(()) => {}
            Err(why) if why.code().0 as u32 == CANCELLED => return Ok(Pick::Cancelled),
            Err(why) => {
                return Err(PickerError::Failed(tr!(
                    "file-picker.failed",
                    "why" => &why.to_string()
                )))
            }
        }
        if request.multiple {
            // SAFETY: `GetResults` returns the shell's own array of the
            // chosen items; the crate's `IShellItemArray` owns the reference.
            let items = unsafe { dialog.GetResults() }.map_err(|why| {
                PickerError::Unusable(tr!(
                    "file-picker.named-no-file-with-why",
                    "why" => &why.to_string()
                ))
            })?;
            // SAFETY: `GetCount` reads the array's own length.
            let count = unsafe { items.GetCount() }.unwrap_or(0);
            let mut paths = Vec::new();
            for index in 0..count {
                // SAFETY: `GetItemAt` returns the array's own item at
                // `index`, and `index` is below the count the array itself
                // reported.
                let item = match unsafe { items.GetItemAt(index) } {
                    Ok(item) => item,
                    Err(_) => continue,
                };
                if let Some(path) = path_of(&item) {
                    paths.push(path);
                }
            }
            if paths.is_empty() {
                return Err(PickerError::Unusable(tr!(
                    "file-picker.named-no-file-plain"
                )));
            }
            Ok(Pick::Chosen(paths))
        } else {
            // SAFETY: `GetResult` returns the shell's own chosen item.
            let item = unsafe { dialog.GetResult() }.map_err(|why| {
                PickerError::Unusable(tr!(
                    "file-picker.named-no-file-with-why",
                    "why" => &why.to_string()
                ))
            })?;
            let path = path_of(&item)
                .ok_or_else(|| PickerError::Unusable(tr!("file-picker.named-no-file-plain")))?;
            Ok(Pick::Chosen(vec![path]))
        }
    }

    /// The shell's **save** dialog.
    fn save(request: &PickRequest) -> Result<Pick, PickerError> {
        // SAFETY: `CoCreateInstance` asks the shell for its common save
        // dialog; the crate's `IFileSaveDialog` owns the reference the shell
        // hands back and releases it when it is dropped.
        let dialog: IFileSaveDialog =
            unsafe { CoCreateInstance(&FileSaveDialog, None::<&IUnknown>, CLSCTX_INPROC_SERVER) }
                .map_err(|why| {
                PickerError::Failed(tr!(
                    "file-picker.not-opened",
                    "why" => &why.to_string()
                ))
            })?;
        // SAFETY: `GetOptions` reads the flags the dialog holds and writes
        // through no pointer.
        let mut options = unsafe { dialog.GetOptions() }.unwrap_or(FILEOPENDIALOGOPTIONS(0));
        // **Not** `FOS_FILEMUSTEXIST`: the file the person is about to write
        // is not there yet, and `FOS_OVERWRITEPROMPT` is the shell's own
        // "this one is there — replace it?".
        options |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT;
        // SAFETY: `SetOptions` takes the flags by value and writes through no
        // pointer.
        unsafe { dialog.SetOptions(options) }.map_err(|why| {
            PickerError::Failed(tr!(
                "file-picker.not-set-up",
                "why" => &why.to_string()
            ))
        })?;
        if let Some(folder) = &request.folder {
            set_folder(&dialog, folder)?;
        }
        if !request.suggested_name.is_empty() {
            let name = HSTRING::from(request.suggested_name.as_str());
            // SAFETY: `SetFileName` takes the name as a NUL-terminated UTF-16
            // string; the `HSTRING` holds it for the length of the call and
            // the dialog copies what it is given.
            unsafe { dialog.SetFileName(&name) }.map_err(|why| {
                PickerError::Failed(tr!(
                    "file-picker.not-set-up",
                    "why" => &why.to_string()
                ))
            })?;
        }
        // SAFETY: `Show` takes the owner window (our window's `HWND`, or none)
        // and returns an HRESULT. The dialog is over when it returns.
        match unsafe { dialog.Show(owner()) } {
            Ok(()) => {}
            Err(why) if why.code().0 as u32 == CANCELLED => return Ok(Pick::Cancelled),
            Err(why) => {
                return Err(PickerError::Failed(tr!(
                    "file-picker.failed",
                    "why" => &why.to_string()
                )))
            }
        }
        // SAFETY: `GetResult` returns the shell's own chosen item.
        let item = unsafe { dialog.GetResult() }.map_err(|why| {
            PickerError::Unusable(tr!(
                "file-picker.named-no-file-with-why",
                "why" => &why.to_string()
            ))
        })?;
        let path = path_of(&item)
            .ok_or_else(|| PickerError::Unusable(tr!("file-picker.named-no-file-plain")))?;
        Ok(Pick::Chosen(vec![path]))
    }

    /// Our window as the dialog's owner, so it opens on top of it.
    fn owner() -> Option<windows::Win32::Foundation::HWND> {
        super::parent_window()
            .map(|id| windows::Win32::Foundation::HWND(id as usize as *mut c_void))
    }

    /// The dialog offers the request's **file types**.
    ///
    /// The names and the patterns are joined into the shell's own filter
    /// specs; the `HSTRING`s own the strings for the length of the call.
    fn set_filters(dialog: &IFileDialog, filters: &[super::FileFilter]) -> Result<(), PickerError> {
        if filters.is_empty() {
            return Ok(());
        }
        let names: Vec<HSTRING> = filters
            .iter()
            .map(|f| HSTRING::from(f.name.as_str()))
            .collect();
        let specs: Vec<HSTRING> = filters
            .iter()
            .map(|f| HSTRING::from(f.patterns.join(";").as_str()))
            .collect();
        let raw: Vec<COMDLG_FILTERSPEC> = names
            .iter()
            .zip(specs.iter())
            .map(|(name, spec)| COMDLG_FILTERSPEC {
                pszName: windows::core::PCWSTR(name.as_ptr()),
                pszSpec: windows::core::PCWSTR(spec.as_ptr()),
            })
            .collect();
        // SAFETY: `SetFileTypes` reads the array for the length of the call;
        // the `HSTRING`s above own every string it points at, and `raw` is
        // the array of specs the shell reads.
        unsafe { dialog.SetFileTypes(&raw) }.map_err(|why| {
            PickerError::Failed(tr!(
                "file-picker.not-set-up",
                "why" => &why.to_string()
            ))
        })?;
        // The first filter is the one the dialog starts on.
        // SAFETY: `SetFileTypeIndex` takes a 1-based index; 1 is the first.
        unsafe { dialog.SetFileTypeIndex(1) }.map_err(|why| {
            PickerError::Failed(tr!(
                "file-picker.not-set-up",
                "why" => &why.to_string()
            ))
        })?;
        Ok(())
    }

    /// The dialog opens in the folder the request names.
    fn set_folder(dialog: &IFileDialog, folder: &Path) -> Result<(), PickerError> {
        let text = folder.as_os_str().to_string_lossy().to_string();
        let name = HSTRING::from(text.as_str());
        // SAFETY: `SHCreateItemFromParsingName` takes the path as a
        // NUL-terminated UTF-16 string and a null binding context, and
        // returns the shell's own item for it. The `HSTRING` holds the string
        // for the length of the call.
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&name, None::<&IBindCtx>) }
                .map_err(|why| {
                    PickerError::Unusable(tr!(
                        "file-picker.folder-not-opened",
                        "folder" => &folder.display().to_string(),
                        "why" => &why.to_string()
                    ))
                })?;
        // SAFETY: `SetFolder` takes the item by reference and keeps no
        // pointer to it beyond the call.
        unsafe { dialog.SetFolder(&item) }.map_err(|why| {
            PickerError::Unusable(tr!(
                "file-picker.folder-not-usable",
                "folder" => &folder.display().to_string(),
                "why" => &why.to_string()
            ))
        })?;
        Ok(())
    }

    /// The file system path of a shell item.
    fn path_of(item: &IShellItem) -> Option<PathBuf> {
        // SAFETY: `GetDisplayName` returns a NUL-terminated UTF-16 string
        // that the shell allocated; it is read here and freed below.
        let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
        // SAFETY: the pointer is the shell's own NUL-terminated string, and
        // the length is read from it.
        let text = unsafe { name.to_string() }.ok();
        // SAFETY: the string was allocated by the shell with
        // `CoTaskMemAlloc`, and `CoTaskMemFree` is the matching free. It is
        // freed on **every** path out of here, including the one where the
        // text could not be read.
        unsafe { CoTaskMemFree(Some(name.0.cast_const().cast::<c_void>())) };
        text.map(PathBuf::from)
    }
}
