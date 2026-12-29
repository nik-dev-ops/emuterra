//! The **macro model** and the **macro files**.
//!
//! ## What a macro is
//!
//! A macro is a **file of steps**: the bytes a terminal would have received, a
//! mouse gesture at a cell, a pause, a wait for a text, a call to another
//! macro, a named folder of steps and a marker that says the recording paused
//! there. The **model** in this module is the record of what a macro may do —
//! every step a recorder can produce and a playback can perform is a variant
//! of [`Step`], and there is no other way to write one.
//!
//! ## The steps are **bytes**, and the file says so
//!
//! A step's keys are [`Vec<u8>`], not a `String`: a terminal sends bytes, and
//! a macro that stored them as text would lose every byte that is not UTF-8
//! (and every byte that *is* valid UTF-8 but is a control character, if the
//! file were written "lossily"). The file writes them as an **escaped string**
//! — `'\x1b'`, `'\r'`, `'\\'` — so the bytes are readable in a text editor and
//! are exactly the bytes that come back.
//!
//! The escape is **ours** and not TOML's: a TOML basic string has no `\x`
//! escape, and a TOML literal string has no escapes at all. The file
//! therefore carries the bytes in a **literal** string (`'…'`), and this
//! module reads the text back out of it and unescapes it. The round trip is
//! proved on the bytes, not on the text.
//!
//! ## Where the files live
//!
//! `macro.directory` — and `<config>/macros` when that setting is empty. The
//! path is a **setting** and it is read in
//! [`crate::paths::Paths::macros_dir`], so the window and the command line
//! cannot disagree about where a macro is.
//!
//! One **file per macro**, named `<name>.toml`.
//!
//! ## The rules of the file
//!
//! * **The write is atomic and `0600`**, through `emuterra-fsutil`'s own
//!   writer — the same contract every other file of the program has.
//! * **A file that does not parse is set aside, never deleted**: it is
//!   renamed `<name>.toml.bad-<moment>` and the error names the new name. The
//!   bytes may be the only copy of a macro nobody wrote down anywhere else.
//! * **A name that is not a file name is refused**: `/`, `\`, `..` and NUL.
//!   The relative path is joined under the directory the person named, and a
//!   name that is not a name takes the file out of it — the same rule the
//!   repository applies to a **remote** name
//!   (`emuterra_core::sync::is_safe_component`).
//! * **A missing file is not a fault**: there is no macro of that name, and
//!   that is what [`MacroError::NotFound`] says.
//! * **A macro remembers its pane**: the file carries the pane the macro was
//!   recorded in, so a playback goes to the pane it was made in and not to
//!   whatever pane happens to be active. A file without a pane is a macro that
//!   names none, and it plays into the active pane.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use emuterra_fsutil::write_atomic_detailed;

/// The extension of a macro file — `macros/<name>.toml`.
pub const FILE_SUFFIX: &str = ".toml";

/// The schema this build reads and writes.
///
/// A **protocol constant of the file**, not a setting: the file is written by
/// one build and read by another, so the number of the shape it carries is
/// part of the file. A file of another number is **refused with its number**
/// rather than guessed at — the same rule `layout.toml` follows.
pub const SCHEMA: u32 = 1;

/// The name of the directory a **portable** copy keeps its files in — not
/// this module's business; it is here only so the two names of the program's
/// file layout are in one place.
pub const MACROS_DIR_NAME: &str = "macros";

// ── the model ───────────────────────────────────────────────────────────────

/// A **gesture** — a mouse action at a **cell**.
///
/// A cell and not a pixel, so a window that is resized does not change what the
/// gesture means. The `row` and the `col` are the **zero-based** row and column
/// of the cell in the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gesture {
    /// What the mouse did.
    pub kind: GestureKind,
    /// The button — `0` for the wheel, `1` for the left button, `2` for the
    /// middle one, `3` for the right one (the X11 numbering, which is what a
    /// terminal program is told).
    pub button: u8,
    /// The row of the cell.
    pub row: u32,
    /// The column of the cell.
    pub col: u32,
    /// Where a [`GestureKind::Drag`] ends: the row of the release cell
    /// (the start cell for every other kind).
    pub end_row: u32,
    /// Where a drag ends: the column of the release cell.
    pub end_col: u32,
    /// A [`GestureKind::Wheel`]'s notches, signed: positive is **up** (towards
    /// older output), negative is down. `1` is what an old macro means.
    pub notches: i32,
    /// The modifiers held ([`MOD_SHIFT`] | [`MOD_CTRL`] | [`MOD_ALT`]).
    pub mods: u8,
}

/// The `Shift` bit of [`Gesture::mods`].
pub const MOD_SHIFT: u8 = 1;
/// The `Ctrl` bit of [`Gesture::mods`].
pub const MOD_CTRL: u8 = 2;
/// The `Alt` bit of [`Gesture::mods`].
pub const MOD_ALT: u8 = 4;

impl Gesture {
    /// A gesture of that kind at that cell: no modifiers, a drag that ends
    /// where it starts, a wheel of one notch up.
    pub fn new(kind: GestureKind, button: u8, row: u32, col: u32) -> Gesture {
        Gesture {
            kind,
            button,
            row,
            col,
            end_row: row,
            end_col: col,
            notches: 1,
            mods: 0,
        }
    }

    /// The same gesture with those modifiers held.
    pub fn with_mods(mut self, mods: u8) -> Gesture {
        self.mods = mods;
        self
    }

    /// The same gesture ending at that cell (a drag).
    pub fn ending_at(mut self, row: u32, col: u32) -> Gesture {
        self.end_row = row;
        self.end_col = col;
        self
    }

    /// The same gesture with that signed wheel count.
    pub fn with_notches(mut self, notches: i32) -> Gesture {
        self.notches = notches;
        self
    }
}

/// What a mouse gesture **is**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureKind {
    /// A press and a release.
    Click,
    /// Two clicks in quick succession.
    DoubleClick,
    /// A press, a movement and a release.
    Drag,
    /// A turn of the wheel.
    Wheel,
}

impl GestureKind {
    /// The name the file carries.
    pub fn as_str(&self) -> &'static str {
        match self {
            GestureKind::Click => "click",
            GestureKind::DoubleClick => "double_click",
            GestureKind::Drag => "drag",
            GestureKind::Wheel => "wheel",
        }
    }

    /// The kind of that name, or `None` when the name is not one of ours.
    pub fn from_str_name(name: &str) -> Option<GestureKind> {
        match name {
            "click" => Some(GestureKind::Click),
            "double_click" => Some(GestureKind::DoubleClick),
            "drag" => Some(GestureKind::Drag),
            "wheel" => Some(GestureKind::Wheel),
            _ => None,
        }
    }
}

/// One step of a macro.
///
/// The seven variants are the **whole** vocabulary: a recorder produces these
/// and a playback performs these, and the model is the record of what a macro
/// may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// **Bytes** — what the terminal would have received.
    Keys(Vec<u8>),
    /// A **gesture** at a cell.
    Mouse(Gesture),
    /// A **pause**, in milliseconds.
    Sleep(u64),
    /// **Wait for a text** to appear on the screen, with an optional timeout
    /// of its own.
    WaitFor {
        /// The text to wait for.
        text: String,
        /// The timeout in milliseconds — `None` means the playback's own
        /// default, which is a setting of the `macro` section and is read by
        /// the playback engine, not here.
        timeout_ms: Option<u64>,
    },
    /// **Call** another macro by its name.
    Call(String),
    /// A **named group** of steps.
    Folder {
        /// The name of the folder.
        name: String,
        /// The steps in it.
        steps: Vec<Step>,
    },
    /// A **marker**: the recording paused here, and this is why.
    Paused(String),
}

impl Step {
    /// The `kind` the file carries for this step.
    pub fn kind(&self) -> &'static str {
        match self {
            Step::Keys(_) => "keys",
            Step::Mouse(_) => "mouse",
            Step::Sleep(_) => "sleep",
            Step::WaitFor { .. } => "wait_for",
            Step::Call(_) => "call",
            Step::Folder { .. } => "folder",
            Step::Paused(_) => "paused",
        }
    }
}

/// A **macro** — a name, its steps and the pane it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Macro {
    /// The name — the file's stem, and the name a `call` step names.
    pub name: String,
    /// The steps, in order.
    pub steps: Vec<Step>,
    /// The **pane** the macro was recorded in — the pane's *identity* as a
    /// number, so this crate does not depend on the window's pane tree.
    ///
    /// ## Why the macro remembers a pane
    ///
    /// Because a macro is recorded in **one** pane and played into another
    /// otherwise: a person who records a macro in the SSH pane and then looks
    /// at the local pane would have the macro type into the local shell.
    ///
    /// ## Why a number and not an index
    ///
    /// Because the window's own numbering is its **bookkeeping**: a pane that
    /// is closed makes every pane after it move one place down. The pane's
    /// identity is never reused while the window lives. Another run numbers
    /// its panes from the start again, so only the window that recorded the
    /// macro goes to this pane; any other, and a window whose pane is gone,
    /// plays into the **active** pane.
    pub pane: Option<u64>,
}

impl Macro {
    /// A macro with that name and no steps.
    pub fn new(name: impl Into<String>) -> Macro {
        Macro {
            name: name.into(),
            steps: Vec::new(),
            pane: None,
        }
    }

    /// A macro with that name and those steps.
    pub fn with_steps(name: impl Into<String>, steps: Vec<Step>) -> Macro {
        Macro {
            name: name.into(),
            steps,
            pane: None,
        }
    }

    /// The same macro, **in that pane**.
    pub fn in_pane(mut self, pane: u64) -> Macro {
        self.pane = Some(pane);
        self
    }
}

// ── the errors ──────────────────────────────────────────────────────────────

/// What went wrong with a macro.
#[derive(Debug)]
pub enum MacroError {
    /// There is **no** macro of that name.
    NotFound {
        /// The name that was asked for.
        name: String,
        /// The file it would have been in.
        path: PathBuf,
    },
    /// The name is **not a file name** and is refused before anything is
    /// touched on the disk.
    BadName {
        /// The name that was refused.
        name: String,
        /// Why it was refused.
        reason: String,
    },
    /// The file could not be read or written.
    Io {
        /// What was being done.
        op: &'static str,
        /// The file it was being done to.
        path: PathBuf,
        /// What the system answered.
        source: io::Error,
    },
    /// The file **does not parse** — and it has been set aside.
    ///
    /// The `path` is the **new** name of the file: the bytes are in it, and
    /// the error names it so the person can find them.
    Parse {
        /// Where the file is now (the set-aside name).
        path: PathBuf,
        /// What the parser said.
        detail: String,
    },
    /// A step of a **kind this build does not know**.
    ///
    /// A file of a newer build may carry a step this build cannot perform,
    /// and guessing at it would be a macro that types the wrong thing.
    UnknownStep {
        /// The kind the file named.
        kind: String,
    },
    /// The macro could not be written.
    Write {
        /// The file it was to be written to.
        path: PathBuf,
        /// What the writer said.
        detail: String,
    },
}

impl fmt::Display for MacroError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MacroError::NotFound { name, path } => {
                write!(f, "there is no macro named {name} ({})", path.display())
            }
            MacroError::BadName { name, reason } => {
                write!(f, "the name {name} is not a name of a file: {reason}")
            }
            MacroError::Io { op, path, source } => {
                write!(f, "{op} {}: {source}", path.display())
            }
            MacroError::Parse { path, detail } => {
                write!(
                    f,
                    "the macro file {} does not parse: {detail}",
                    path.display()
                )
            }
            MacroError::UnknownStep { kind } => {
                write!(f, "the step kind {kind} is not one this build knows")
            }
            MacroError::Write { path, detail } => {
                write!(
                    f,
                    "the macro file {} cannot be written: {detail}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for MacroError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            MacroError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

// ── the name rule ───────────────────────────────────────────────────────────

/// Whether `name` may be used as a **file name**.
///
/// ## The rule
///
/// A macro's file is `<directory>/<name>.toml`, and the directory is the one
/// the person named. So the name must not be able to **leave** that
/// directory: no `/`, no `\`, no `..`, no NUL, and not empty.
///
/// This is the **same** rule the repository applies to a remote name
/// (`emuterra_core::sync::is_safe_component`), and it is a *pure function* so
/// it can be checked on every platform — including the platforms where a
/// separator is legal in a file name and the rule still holds.
pub fn is_safe_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("the name is empty".to_string());
    }
    if name == "." || name == ".." {
        return Err("the name is a directory's own name".to_string());
    }
    if name.contains('/') {
        return Err("the name holds a path separator".to_string());
    }
    if name.contains('\\') {
        return Err("the name holds a path separator".to_string());
    }
    if name.contains('\0') {
        return Err("the name holds a NUL".to_string());
    }
    Ok(())
}

// ── the escaping ────────────────────────────────────────────────────────────

/// The bytes as an **escaped text**.
///
/// The text holds **printable ASCII only**, so it can be written in a TOML
/// **literal** string (`'…'`) without a quote of its own and without a
/// newline:
///
/// * `\` is `\\`;
/// * `'` is `\x27` (a literal string cannot hold a quote);
/// * `\r`, `\n` and `\t` are their own names;
/// * every other byte that is not printable ASCII — every control character
///   and every byte above `0x7e` — is `\xNN`.
pub fn escape_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'\'' => out.push_str("\\x27"),
            b'\r' => out.push_str("\\r"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            other => out.push_str(&format!("\\x{other:02x}")),
        }
    }
    out
}

/// The bytes of an escaped text.
///
/// The inverse of [`escape_bytes`], and a **fallible** one: an unknown escape
/// is refused rather than guessed at, because a macro that types the wrong
/// bytes is worse than a macro that refuses to be read.
pub fn unescape_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            if c == '{' {
                let mut lookahead = chars.clone();
                let mut token = String::new();
                let mut closed = false;
                for next in lookahead.by_ref() {
                    if next == '}' {
                        closed = true;
                        break;
                    }
                    token.push(next);
                }
                let bytes = if closed {
                    match token.as_str() {
                        "Enter" => Some(&b"\r"[..]),
                        "Tab" => Some(&b"\t"[..]),
                        "Esc" | "Escape" => Some(&b"\x1b"[..]),
                        "Backspace" => Some(&b"\x7f"[..]),
                        "Up" => Some(&b"\x1b[A"[..]),
                        "Down" => Some(&b"\x1b[B"[..]),
                        "Right" => Some(&b"\x1b[C"[..]),
                        "Left" => Some(&b"\x1b[D"[..]),
                        "Home" => Some(&b"\x1b[H"[..]),
                        "End" => Some(&b"\x1b[F"[..]),
                        "PgUp" => Some(&b"\x1b[5~"[..]),
                        "PgDn" => Some(&b"\x1b[6~"[..]),
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(bytes) = bytes {
                    for _ in 0..token.chars().count() + 1 {
                        chars.next();
                    }
                    out.extend_from_slice(bytes);
                    continue;
                }
                out.push(b'{');
                continue;
            }
            let mut buf = [0u8; 4];
            let encoded = c.encode_utf8(&mut buf);
            if encoded.len() != 1 {
                return Err(format!("the byte {c:?} is not one of the escaped form's"));
            }
            out.push(buf[0]);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push(b'\\'),
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('0') => out.push(0),
            Some('x') => {
                let hi = chars.next().and_then(|c| c.to_digit(16));
                let lo = chars.next().and_then(|c| c.to_digit(16));
                match (hi, lo) {
                    (Some(hi), Some(lo)) => out.push((hi * 16 + lo) as u8),
                    _ => return Err("the escape \\x does not have two hex digits".to_string()),
                }
            }
            Some(other) => {
                return Err(format!("the escape \\{other} is not one this build knows"));
            }
            None => return Err("the text ends with a backslash".to_string()),
        }
    }
    Ok(out)
}

// ── the file ────────────────────────────────────────────────────────────────

/// The file as it is on the disk — the **shape** of a step, with the bytes
/// still in their escaped form.
///
/// The fields are all optional because the **kind** decides which of them
/// means anything: a `sleep` has a `ms` and no `text`, and a file that
/// carries a `text` on a `sleep` is a file this build reads and ignores.
#[derive(Debug, Default, Deserialize)]
struct StepFile {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    bytes: Option<String>,
    #[serde(default)]
    ms: Option<u64>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    gesture: Option<String>,
    #[serde(default)]
    button: Option<u8>,
    #[serde(default)]
    row: Option<u32>,
    #[serde(default)]
    col: Option<u32>,
    #[serde(default)]
    end_row: Option<u32>,
    #[serde(default)]
    end_col: Option<u32>,
    #[serde(default)]
    notches: Option<i32>,
    #[serde(default)]
    mods: Option<u8>,
    #[serde(default)]
    steps: Vec<StepFile>,
}

/// The file as it is on the disk.
///
/// The file carries a `name` too — for the **person** who opens it — and it
/// is **not** read back: a macro's identity is the file it is in, so a file
/// whose `name` says something else is a file with a stale line in it, not a
/// macro with another name.
///
/// The `pane` **is** read back: it is the pane the macro was recorded in, and
/// a file without it is a macro that names no pane — such a macro plays into
/// the **active** pane.
#[derive(Debug, Default, Deserialize)]
struct MacroFile {
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default)]
    pane: Option<u64>,
    #[serde(default)]
    steps: Vec<StepFile>,
}

/// The macro file as **text**.
///
/// The writer is **hand-written** and not the TOML crate's serializer, for one
/// reason: the bytes are written as `'\x1b'`, and the TOML crate has no way
/// to say "this string is a literal one" — it would write `"\x1b"`, which is
/// **not** a valid TOML escape, or `"\\x1b"`, which is valid but reads as a
/// doubled backslash. The file is **parsed** by the TOML crate, so the round
/// trip is proved against a real TOML parser.
pub fn macro_text(m: &Macro) -> String {
    let mut out = String::new();
    out.push_str("# A emt macro — the steps of a recording.\n");
    out.push_str(&format!("schema = {SCHEMA}\n"));
    out.push_str(&format!("name = {}\n", basic_string(&m.name)));
    // The **pane** the macro was recorded in — and not at all when the macro
    // names no pane: a file that says nothing plays into the active pane.
    if let Some(pane) = m.pane {
        out.push_str(&format!("pane = {pane}\n"));
    }
    for step in &m.steps {
        write_step(&mut out, step, "steps");
    }
    out
}

/// Writes one step (and its folder's steps) into the file's text.
fn write_step(out: &mut String, step: &Step, path: &str) {
    match step {
        Step::Keys(bytes) => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"keys\"\n"));
            out.push_str(&format!("bytes = '{}'\n", escape_bytes(bytes)));
        }
        Step::Mouse(g) => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"mouse\"\n"));
            out.push_str(&format!("gesture = {}\n", basic_string(g.kind.as_str())));
            out.push_str(&format!("button = {}\n", g.button));
            out.push_str(&format!("row = {}\n", g.row));
            out.push_str(&format!("col = {}\n", g.col));
            if g.kind == GestureKind::Drag {
                out.push_str(&format!("end_row = {}\n", g.end_row));
                out.push_str(&format!("end_col = {}\n", g.end_col));
            }
            if g.kind == GestureKind::Wheel {
                out.push_str(&format!("notches = {}\n", g.notches));
            }
            if g.mods != 0 {
                out.push_str(&format!("mods = {}\n", g.mods));
            }
        }
        Step::Sleep(ms) => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"sleep\"\nms = {ms}\n"));
        }
        Step::WaitFor { text, timeout_ms } => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"wait_for\"\n"));
            out.push_str(&format!("text = {}\n", basic_string(text)));
            if let Some(timeout) = timeout_ms {
                out.push_str(&format!("timeout_ms = {timeout}\n"));
            }
        }
        Step::Call(name) => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"call\"\n"));
            out.push_str(&format!("name = {}\n", basic_string(name)));
        }
        Step::Folder { name, steps } => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"folder\"\n"));
            out.push_str(&format!("name = {}\n", basic_string(name)));
            let inner = format!("{path}.steps");
            for step in steps {
                write_step(out, step, &inner);
            }
        }
        Step::Paused(reason) => {
            out.push_str(&format!("\n[[{path}]]\nkind = \"paused\"\n"));
            out.push_str(&format!("reason = {}\n", basic_string(reason)));
        }
    }
}

/// A TOML **basic string** — `"…"`, with the escapes the format defines.
fn basic_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The macro in the file's text — or why the text is not a macro.
pub fn parse_macro(text: &str, name: &str) -> Result<Macro, MacroError> {
    let file: MacroFile = toml::from_str(text).map_err(|e| MacroError::Parse {
        path: PathBuf::new(),
        detail: e.to_string(),
    })?;
    if let Some(schema) = file.schema {
        if schema != SCHEMA {
            return Err(MacroError::Parse {
                path: PathBuf::new(),
                detail: format!("the file has schema {schema}, and this build reads {SCHEMA}"),
            });
        }
    }
    let mut steps = Vec::with_capacity(file.steps.len());
    for step in &file.steps {
        steps.push(step_of(step)?);
    }
    let mut m = Macro::with_steps(name, steps);
    m.pane = file.pane;
    Ok(m)
}

/// The step the file's shape describes.
fn step_of(step: &StepFile) -> Result<Step, MacroError> {
    match step.kind.as_str() {
        "keys" => {
            let text = step.bytes.as_deref().ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `keys` step has no `bytes`".to_string(),
            })?;
            let bytes = unescape_bytes(text).map_err(|detail| MacroError::Parse {
                path: PathBuf::new(),
                detail,
            })?;
            Ok(Step::Keys(bytes))
        }
        "mouse" => {
            let kind_name = step.gesture.as_deref().ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `mouse` step has no `gesture`".to_string(),
            })?;
            let kind =
                GestureKind::from_str_name(kind_name).ok_or_else(|| MacroError::UnknownStep {
                    kind: kind_name.to_string(),
                })?;
            let (row, col) = (step.row.unwrap_or(0), step.col.unwrap_or(0));
            // An old line has none of the new fields: a click, one notch up,
            // no modifiers, a drag that ends where it starts.
            Ok(Step::Mouse(Gesture {
                kind,
                button: step.button.unwrap_or(0),
                row,
                col,
                end_row: step.end_row.unwrap_or(row),
                end_col: step.end_col.unwrap_or(col),
                notches: step.notches.unwrap_or(1),
                mods: step.mods.unwrap_or(0),
            }))
        }
        "sleep" => {
            let ms = step.ms.ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `sleep` step has no `ms`".to_string(),
            })?;
            Ok(Step::Sleep(ms))
        }
        "wait_for" => {
            let text = step.text.clone().ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `wait_for` step has no `text`".to_string(),
            })?;
            Ok(Step::WaitFor {
                text,
                timeout_ms: step.timeout_ms,
            })
        }
        "call" => {
            let name = step.name.clone().ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `call` step has no `name`".to_string(),
            })?;
            Ok(Step::Call(name))
        }
        "folder" => {
            let name = step.name.clone().ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `folder` step has no `name`".to_string(),
            })?;
            let mut steps = Vec::with_capacity(step.steps.len());
            for inner in &step.steps {
                steps.push(step_of(inner)?);
            }
            Ok(Step::Folder { name, steps })
        }
        "paused" => {
            let reason = step.reason.clone().ok_or_else(|| MacroError::Parse {
                path: PathBuf::new(),
                detail: "a `paused` step has no `reason`".to_string(),
            })?;
            Ok(Step::Paused(reason))
        }
        other => Err(MacroError::UnknownStep {
            kind: other.to_string(),
        }),
    }
}

// ── the store ───────────────────────────────────────────────────────────────

/// The **macro store** — one file per macro, in a directory.
///
/// ## Why the store is here and not in a front end
///
/// One store in this crate is the only way the two can agree.
///
/// ## Why there is no lock
///
/// Every macro is **its own file**, and a file is written with an **atomic**
/// write: a temporary file, an `fsync`, a `rename` over the old one. Two
/// processes writing **different** macros cannot collide, and two writing the
/// **same** macro leave one of the two files whole — the last rename wins,
/// and a half-written file is never on the disk. The read-modify-write that a
/// lock protects does not exist here: there is no file that holds more than
/// one macro.
#[derive(Debug, Clone)]
pub struct MacroStore {
    /// The directory the files live in.
    pub dir: PathBuf,
}

impl MacroStore {
    /// A store over a directory.
    pub fn new(dir: impl Into<PathBuf>) -> MacroStore {
        MacroStore { dir: dir.into() }
    }

    /// The file a macro of that name is in — or why the name is refused.
    pub fn path_for(&self, name: &str) -> Result<PathBuf, MacroError> {
        is_safe_name(name).map_err(|reason| MacroError::BadName {
            name: name.to_string(),
            reason,
        })?;
        Ok(self.dir.join(format!("{name}{FILE_SUFFIX}")))
    }

    /// The names of the macros that are there, in alphabetical order.
    ///
    /// A **missing directory** is an empty list: the program has never
    /// recorded a macro, and that is not a fault.
    pub fn list(&self) -> Result<Vec<String>, MacroError> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(MacroError::Io {
                    op: "cannot read the macro directory",
                    path: self.dir.clone(),
                    source,
                })
            }
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| MacroError::Io {
                op: "cannot read the macro directory",
                path: self.dir.clone(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            names.push(stem.to_string());
        }
        names.sort();
        Ok(names)
    }

    /// The macro of that name.
    ///
    /// * a **missing** file is [`MacroError::NotFound`];
    /// * a file that **does not parse** is **set aside**
    ///   (`<name>.toml.bad-<moment>`) and the error names the new name — the
    ///   bytes are still there;
    /// * a step of a **kind this build does not know** is refused.
    pub fn load(&self, name: &str) -> Result<Macro, MacroError> {
        let path = self.path_for(name)?;
        if !path.exists() {
            return Err(MacroError::NotFound {
                name: name.to_string(),
                path,
            });
        }
        let text = std::fs::read_to_string(&path).map_err(|source| MacroError::Io {
            op: "cannot read the macro file",
            path: path.clone(),
            source,
        })?;
        match parse_macro(&text, name) {
            Ok(m) => Ok(m),
            Err(MacroError::Parse { detail, .. }) => {
                // The file is set aside **before** the error is made, so the
                // error can name where the bytes went. A rename that fails is
                // the more important fact and is reported instead.
                let set_aside = self.set_aside(&path)?;
                Err(MacroError::Parse {
                    path: set_aside,
                    detail,
                })
            }
            Err(other) => Err(other),
        }
    }

    /// Writes the macro — **atomically** and **`0600`**.
    ///
    /// The directory is created if it is not there: the first recording is
    /// the first thing that needs it.
    ///
    /// ## The write **replaces** the file of that name
    ///
    /// The store is the **model's** door and not a policy: a caller that must
    /// not destroy a macro refuses it itself. `emt macro import` asks for
    /// `--force`, the window's **rename** panel refuses a name that is taken
    /// and the window's **recorder** refuses one too — a recording that
    /// overwrote a macro nobody asked it to destroy would be a recording that
    /// loses work.
    pub fn save(&self, m: &Macro) -> Result<(), MacroError> {
        let path = self.path_for(&m.name)?;
        if !self.dir.as_os_str().is_empty() && !self.dir.exists() {
            std::fs::create_dir_all(&self.dir).map_err(|source| MacroError::Io {
                op: "cannot create the macro directory",
                path: self.dir.clone(),
                source,
            })?;
        }
        let text = macro_text(m);
        write_atomic_detailed(&path, text.as_bytes()).map_err(|source| MacroError::Io {
            op: "cannot write the macro file",
            path: path.clone(),
            source: source.into(),
        })
    }

    /// Removes the macro of that name.
    ///
    /// A macro that is **not there** is [`MacroError::NotFound`], and
    /// nothing is written: the file's absence is the fact.
    pub fn remove(&self, name: &str) -> Result<(), MacroError> {
        let path = self.path_for(name)?;
        if !path.exists() {
            return Err(MacroError::NotFound {
                name: name.to_string(),
                path,
            });
        }
        std::fs::remove_file(&path).map_err(|source| MacroError::Io {
            op: "cannot remove the macro file",
            path: path.clone(),
            source,
        })
    }

    /// Renames a macro file that cannot be used, and returns its **new** name.
    ///
    /// The name is `<name>.toml.bad-<YYYYMMDD-HHMMSS>` — the file's own name
    /// and the moment — and the file is **renamed**, never deleted: the bytes
    /// may be the only copy of a macro nobody wrote down anywhere else, and a
    /// program that destroys a file it cannot read is a program that loses
    /// work.
    ///
    /// A name that is already taken gets a counter (`…-1`), so two broken
    /// files in the same second do not collide.
    fn set_aside(&self, path: &Path) -> Result<PathBuf, MacroError> {
        let stamp = stamp_now();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("macro{FILE_SUFFIX}"));
        let mut candidate = parent.join(format!("{name}.bad-{stamp}"));
        let mut counter = 1;
        while candidate.exists() {
            candidate = parent.join(format!("{name}.bad-{stamp}-{counter}"));
            counter += 1;
        }
        std::fs::rename(path, &candidate).map_err(|source| MacroError::Io {
            op: "cannot set the broken macro file aside",
            path: path.to_path_buf(),
            source,
        })?;
        Ok(candidate)
    }
}

/// The moment, as `YYYYMMDD-HHMMSS` in **UTC**.
///
/// The calendar is **computed** and not tabulated: the same arithmetic the
/// layout file and the transfer journal use, written out here because this
/// module does not depend on those ones — and because a table of a thousand
/// days is a table that rots.
fn stamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The calendar date of a count of days since 1970-01-01.
///
/// Howard Hinnant's algorithm (`civil_from_days`), which is exact for every
/// day and needs no table.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bytes_come_back_as_the_bytes() {
        let bytes = vec![
            0x1b, b'[', b'3', b'1', b'm', b'\r', b'\n', 0x00, 0xff, b'\'', b'\\',
        ];
        let text = escape_bytes(&bytes);
        assert!(!text.contains('\''), "the text holds a quote: {text}");
        assert_eq!(unescape_bytes(&text).unwrap(), bytes);
    }

    #[test]
    fn an_unknown_escape_is_refused_and_not_guessed_at() {
        assert!(unescape_bytes("\\q").is_err());
        assert!(unescape_bytes("\\x").is_err());
        assert!(unescape_bytes("abc\\").is_err());
    }

    #[test]
    fn the_name_rule_refuses_a_name_that_is_not_a_name() {
        assert!(is_safe_name("deploy").is_ok());
        assert!(is_safe_name("").is_err());
        assert!(is_safe_name(".").is_err());
        assert!(is_safe_name("..").is_err());
        assert!(is_safe_name("a/b").is_err());
        assert!(is_safe_name("a\\b").is_err());
        assert!(is_safe_name("a\0b").is_err());
    }

    #[test]
    fn the_stamp_is_the_civil_date_of_the_day() {
        let days = 18_321i64;
        let (year, month, day) = civil_from_days(days);
        assert_eq!((year, month, day), (2020, 2, 29));
    }
}
