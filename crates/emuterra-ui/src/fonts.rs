//! The font resolver: four roles, one bundled face per role, and a sentence for every
//! fallback.
//!
//! ## Why this file exists
//!
//! Two reasons, and the second is the one that cost a milestone.
//!
//! **The window's only font was read at run time from the build machine's source
//! tree.** `main.rs` did `std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),
//! "/../../assets/fonts/mono-test.ttf"))`: a binary carried to another machine,
//! or run from an installed prefix, started with **no font at all**, and the
//! failure was "the bundled font could not be read". The faces are embedded here
//! with `include_bytes!`, so the bytes travel inside the executable.
//! `tests/fonts.rs` pins that.
//!
//! **A fallback nobody is told about is a setting nobody reads.** `terminal.font_family`
//! existed through the whole of M1 and no test could see it being used, because a
//! name that is not installed quietly became "the default". Every fallback below
//! therefore carries a `note` into the opening Details history, and there is a test
//! (`an_unknown_family_falls_back_and_says_so`) that fails if the note disappears.
//!
//! ## The terminal face choices changed, and why
//!
//! .** The terminal's default was **Cascadia Mono**, because it is on Windows by default,
//! so the Linux build looked like the one the owner ran.
//!
//! .** The settings schema now requests **Consolas** first, matching the usual
//! `Consolas, Cascadia Mono, monospace` stack on Windows. Its terminal size is 9.75 pt
//! (13 px at 96 dpi); systems without Consolas use the embedded JetBrains Mono fallback
//! and retain its real 700 bold face.
//!
//! **The earlier family names remain supported.** Cascadia Mono and DejaVu Sans Mono
//! resolve through the system-font lookup when installed; their repository assets are
//! retained, and JetBrains Mono remains the embedded fallback. The preference moves
//! without removing those named choices.
//!
//! The family preference moved without removing the embedded faces, and
//! `tests/fonts.rs` asks the face's own `name` table rather than this file's
//! word for it.
//!
//! ## The four roles
//!
//! | Role | Bundled face | Weight wanted |
//! |------|--------------|---------------|
//! | [`FontRole::Terminal`] | `JetBrainsMono-Regular.ttf` | 400 |
//! | [`FontRole::TerminalBold`] | `JetBrainsMono-Bold.ttf` | 700 |
//! | [`FontRole::Ui`] | `Inter-Regular.ttf` | 400 |
//! | [`FontRole::UiStrong`] | `Inter-SemiBold.ttf` | 600 |
//!
//! `terminal.bold_offset_px` (synthetic bold) stays the answer for a **system**
//! family with no bold face, which is the one case [`resolve`] returns `None` for.
//!
//! ## The one rule about `fontdb`
//!
//! It is behind the [`SystemFonts`] trait, and the tests never touch it. A test that
//! asks "what happens when the requested family is not installed" and gets an
//! answer from whatever this machine happens to have installed is a test that
//! passes on the author's laptop and means nothing on a build agent. `Fake` in
//! the test file is the whole story: a table of (family, bold, bytes).
//!
//! ## When the system database is read
//!
//! `fontdb::Database::load_system_fonts()` opens and reads **every font file** on
//! the machine to learn its family, weight and path. So the database is behind
//! [`LazyFontDb`], which reads nothing until a face is asked for: an empty family selects
//! its bundled fallback without a scan, while named system families — including the
//! terminal's Consolas default — read it once at start-up.
//!
//! A character the terminal face lacks (Docker's tick U+2714, the braille spinner) is
//! drawn from a **per-glyph fallback chain**: the bundled JetBrains Mono, then the
//! families of `terminal.font_fallback`. [`terminal_fallback`] only builds a loader; the
//! machine's fonts are scanned the first time a character is missing, never at start-up.
//! A character no face has is still the face's `.notdef`.
//!
//! [`FontDb`] loads eagerly and is what the **machine-dependent tests** use.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use emuterra_session::tr;

/// Which of the four faces a call is asking for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRole {
    /// Terminal text at the regular weight.
    Terminal,
    /// Terminal text at the bold weight.
    TerminalBold,
    /// Chrome labels at the regular weight.
    Ui,
    /// Chrome labels at the strong weight (`ui.font_weights`).
    UiStrong,
}

impl FontRole {
    /// The settings key that names this role's family.
    ///
    /// It is in the message a fallback carries, because the user has to be able to
    /// go and fix the key the note is about — a note naming a file would not help.
    pub fn settings_key(self) -> &'static str {
        match self {
            FontRole::Terminal | FontRole::TerminalBold => "terminal.font_family",
            FontRole::Ui | FontRole::UiStrong => "ui.font_family",
        }
    }

    /// The face's family name, as a person would write it.
    fn bundled_family_name(self) -> &'static str {
        match self {
            FontRole::Terminal | FontRole::TerminalBold => "JetBrains Mono",
            FontRole::Ui | FontRole::UiStrong => "Inter",
        }
    }

    /// Whether this role wants a bold face.
    fn wants_bold(self) -> bool {
        matches!(self, FontRole::TerminalBold | FontRole::UiStrong)
    }

    /// Whether this role's face has to be monospaced.
    ///
    /// The chrome does not care — a proportional face is the point there.
    fn needs_monospace(self) -> bool {
        matches!(self, FontRole::Terminal | FontRole::TerminalBold)
    }

    /// The embedded face for this role: its file name and its bytes.
    fn bundled(self) -> (&'static str, &'static [u8]) {
        match self {
            FontRole::Terminal => TERMINAL,
            FontRole::TerminalBold => TERMINAL_BOLD,
            FontRole::Ui => UI,
            FontRole::UiStrong => UI_STRONG,
        }
    }
}

/// The bundled terminal fallback — **JetBrains Mono**.
const TERMINAL: (&str, &[u8]) = (
    "JetBrainsMono-Regular.ttf",
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
);
/// The terminal's bold face — a **real** bold, not the synthetic one.
const TERMINAL_BOLD: (&str, &[u8]) = (
    "JetBrainsMono-Bold.ttf",
    include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf"),
);
/// The chrome's default face.
const UI: (&str, &[u8]) = (
    "Inter-Regular.ttf",
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
);
/// The chrome's 600 weight.
const UI_STRONG: (&str, &[u8]) = (
    "Inter-SemiBold.ttf",
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
);

/// Where the bytes that were chosen came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontSource {
    /// One of the four files in `assets/fonts/`, embedded in the binary.
    Bundled(&'static str),
    /// A face found on this machine, by the path it was read from.
    System { family: String, path: PathBuf },
}

/// One resolved role: the bytes, where they came from, and what to tell the user.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub bytes: Cow<'static, [u8]>,
    pub source: FontSource,
    /// A sentence for the opening Details history when the request could not be honoured.
    ///
    /// `None` means the request was honoured exactly, which is the only case where
    /// nothing is said.
    pub note: Option<String>,
}

/// What the machine has installed.
///
/// A trait so the tests never depend on this machine: `resolve` is a pure function
/// of (role, family, what this trait answers), and the interesting answers are
/// "nothing" and "this proportional face".
pub trait SystemFonts {
    /// The bytes of `family` in the requested weight, or `None`.
    fn find(&self, family: &str, bold: bool) -> Option<(Vec<u8>, PathBuf)>;
}

/// A machine with nothing installed: the terminal tester's ideal.
///
/// Also what the window uses when it is asked not to touch the system at all.
pub struct NoSystemFonts;

impl SystemFonts for NoSystemFonts {
    fn find(&self, _family: &str, _bold: bool) -> Option<(Vec<u8>, PathBuf)> {
        None
    }
}

/// The machine's own fonts, by way of `fontdb`, **read once and eagerly**.
///
/// Construction is **not** free — `load_system_fonts` walks every font directory
/// and reads every file — so this is not what the window builds any more
/// ([`LazyFontDb`] is). It is kept for the tests that ask *this* machine a
/// direct question, where a background load would only make the test wait.
pub struct FontDb(fontdb::Database);

impl FontDb {
    /// Scan this machine's font directories, now.
    pub fn load_system() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        FontDb(db)
    }
}

impl SystemFonts for FontDb {
    fn find(&self, family: &str, bold: bool) -> Option<(Vec<u8>, PathBuf)> {
        find_in(&self.0, family, bold)
    }
}

/// One lookup in a `fontdb` database, shared by the eager and the lazy door.
///
/// ## Why the weight is checked and not trusted
///
/// `fontdb` answers with the **nearest** weight, not with the one that was
/// asked for. A family that has only Regular would answer a Bold query with
/// Regular, and the renderer would draw it as bold without anything in the
/// file being bold — the window's own `terminal.bold_offset_px` would then
/// be applied on top, or not, and neither path is honest. So the answer is
/// checked against the request and rejected when it is more than one step
/// away.
fn find_in(db: &fontdb::Database, family: &str, bold: bool) -> Option<(Vec<u8>, PathBuf)> {
    const MAX_WEIGHT_DISTANCE: u16 = 100;

    let want = if bold {
        fontdb::Weight::BOLD
    } else {
        fontdb::Weight::NORMAL
    };
    let id = db.query(&fontdb::Query {
        families: &[fontdb::Family::Name(family)],
        weight: want,
        ..Default::default()
    })?;
    let info = db.face(id)?;
    let distance = info.weight.0.abs_diff(want.0);
    if distance > MAX_WEIGHT_DISTANCE {
        return None;
    }
    let path = path_of(info)?;
    let bytes = db.with_face_data(id, |data, _index| data.to_vec())?;
    Some((bytes, path))
}

/// This machine's font database, **not read until a face is asked for**.
///
/// The load is the expensive part of `fontdb` (see the module comment): every
/// file on the machine is opened to learn its family. Deferring it is only
/// correct if something can still ask for it later — [`resolve`] is that
/// thing, when a role names a system family.
///
/// `OnceLock` and not `&mut self` because the asker is a `&dyn SystemFonts` by
/// the time it needs an answer ([`resolve`] takes one), and a role may ask
/// for the first time long after the value was built.
pub struct LazyFontDb {
    db: OnceLock<fontdb::Database>,
    /// How many times the system was actually scanned. One, unless a caller
    /// asks a question on two threads at once — `get_or_init` guarantees the
    /// initialiser runs once and the other caller waits.
    loads: AtomicUsize,
}

impl LazyFontDb {
    /// A database that has not read anything yet.
    pub const fn new() -> Self {
        Self {
            db: OnceLock::new(),
            loads: AtomicUsize::new(0),
        }
    }

    /// Whether the machine's fonts have been read.
    pub fn loaded(&self) -> bool {
        self.db.get().is_some()
    }

    /// How many times the system was scanned (normally `0` or `1`).
    pub fn loads(&self) -> usize {
        self.loads.load(Ordering::Relaxed)
    }

    fn database(&self) -> &fontdb::Database {
        self.db.get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            self.loads.fetch_add(1, Ordering::Relaxed);
            db
        })
    }
}

impl Default for LazyFontDb {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemFonts for LazyFontDb {
    fn find(&self, family: &str, bold: bool) -> Option<(Vec<u8>, PathBuf)> {
        find_in(self.database(), family, bold)
    }
}

/// The file a face was read from.
///
/// `FaceInfo` has no `path` field in fontdb 0.24 — it holds a `Source`, which can
/// also be raw bytes with nowhere on disk behind it. A face with no path is not
/// something this window can name in a status note, so it counts as not found.
fn path_of(info: &fontdb::FaceInfo) -> Option<PathBuf> {
    match &info.source {
        fontdb::Source::File(p) => Some(p.clone()),
        fontdb::Source::Binary(_) => None,
    }
}

/// Resolve a role. `family` is `terminal.font_family` or `ui.font_family`.
///
/// Returns `None` only for [`FontRole::TerminalBold`] when a **system** family has
/// no bold face — the caller then keeps synthetic bold
/// (`terminal.bold_offset_px`). Everything else answers with a face: a bundled one
/// at worst, and with a `note` when that is what happened.
pub fn resolve(role: FontRole, family: &str, system: &dyn SystemFonts) -> Option<Resolved> {
    let family = family.trim();

    // An empty family is not "no font"; it explicitly selects the bundled
    // fallback. The schema's named Consolas default is a separate system-font request.
    if family.is_empty() {
        return bundled(role, None);
    }

    let (bytes, path) = match system.find(family, role.wants_bold()) {
        Some(found) => found,
        None => {
            // A third-party family with no bold face keeps the synthetic bold, which
            // is the behaviour of M1 — so the renderer is told "no bold face"
            // rather than being handed a Regular and told to draw it bold.
            if role == FontRole::TerminalBold {
                return None;
            }
            return bundled(
                role,
                Some(tr!(
                    "fonts.not-installed",
                    "key" => role.settings_key(),
                    "family" => family,
                    "fallback" => role.bundled_family_name()
                )),
            );
        }
    };

    match emuterra_termgpu::atlas::load_font(&bytes) {
        Err(e) => bundled(
            role,
            Some(tr!(
                "fonts.not-readable",
                "key" => role.settings_key(),
                "family" => family,
                "why" => &e.to_string(),
                "fallback" => role.bundled_family_name()
            )),
        ),
        Ok(face) if role.needs_monospace() && !is_monospace(&face) => bundled(
            role,
            Some(tr!(
                "fonts.not-monospaced",
                "key" => role.settings_key(),
                "family" => family,
                "fallback" => role.bundled_family_name()
            )),
        ),
        Ok(_) => Some(Resolved {
            bytes: Cow::Owned(bytes),
            source: FontSource::System {
                family: family.to_string(),
                path,
            },
            note: None,
        }),
    }
}

/// Resolve the terminal's regular and bold faces as one family pair.
///
/// A system family with a regular face but no bold keeps synthetic bold. When
/// the regular request falls back to a bundled face, use that bundled family's
/// real bold face too; mixing a JetBrains fallback regular with synthetic bold
/// would silently lose its designed 700 weight.
pub fn resolve_terminal_faces(
    family: &str,
    system: &dyn SystemFonts,
) -> (Resolved, Option<Resolved>) {
    let regular = resolve(FontRole::Terminal, family, system)
        .expect("the bundled terminal regular face is always available");
    let bold = if matches!(&regular.source, FontSource::Bundled(_)) {
        bundled(FontRole::TerminalBold, None)
    } else {
        resolve(FontRole::TerminalBold, family, system)
    };
    (regular, bold)
}

/// The embedded face for `role`, with `note` for the opening Details history.
fn bundled(role: FontRole, note: Option<String>) -> Option<Resolved> {
    let (name, bytes) = role.bundled();
    Some(Resolved {
        bytes: Cow::Borrowed(bytes),
        source: FontSource::Bundled(name),
        note,
    })
}

/// Whether a face is monospaced: the advances of `i` and `M` agree within 1 %.
///
/// `i` and `M` rather than two arbitrary letters because those are the two that
/// separate a monospaced face from a proportional one most sharply, and because a
/// bug in the measurement shows up on them before it shows up anywhere else.
///
/// The size is 32.0 because a hinting table can make the two advances agree by
/// rounding at a small size, and this asks about the face, not about one size.
pub fn is_monospace(face: &fontdue::Font) -> bool {
    const SIZE: f32 = 32.0;
    /// How far apart two advances may be and still call the face monospaced.
    const TOLERANCE: f32 = 0.01;

    let narrow = face.metrics('i', SIZE).advance_width;
    let wide = face.metrics('M', SIZE).advance_width;
    if narrow <= 0.0 || wide <= 0.0 {
        return false;
    }
    ((narrow - wide) / wide).abs() <= TOLERANCE
}

/// The face role each chrome slot (regular, strong) is built from, given the two
/// weights of `ui.font_weights` (already snapped to 400 or 600).
///
/// `["400", "400"]` makes the strong slot the regular face, which turns bold chrome
/// text off; `["600", "600"]` makes every chrome label SemiBold.
pub fn ui_roles_for(weights: [u16; 2]) -> (FontRole, FontRole) {
    let role = |w: u16| {
        if w >= 600 {
            FontRole::UiStrong
        } else {
            FontRole::Ui
        }
    };
    (role(weights[0]), role(weights[1]))
}

/// Resolve the four faces from the settings, and collect what to tell the user.
///
/// Every note explains an unavailable choice or a normalized setting — an uninstalled
/// family, a proportional face in a terminal grid, a font that would not load, or an
/// unsupported weight. They are returned rather than printed here because they belong
/// in the opening Details history: `eprintln!` on start-up is a line that scrolls away
/// before anybody reads it, and a silent fallback is how `terminal.font_family` stayed
/// unread through M1. The quiet status strip does not repeat an opening notice.
///
/// **In the library, not in `main.rs`**, because `examples/shell.rs` is the binary the
/// gallery's `--show-dialog` captures are taken from, and it drew the whole window with
/// one test font: the pictures were of a window the product never draws. One function,
/// called by both, is the only way the two cannot disagree.
///
/// The machine's fonts are read only when a role names a system family; the terminal's
/// Consolas default is the system-family request, and JetBrains Mono is its fallback.
pub fn resolve_faces(
    settings: &emuterra_session::Settings,
) -> (emuterra_termgpu::Faces, Vec<String>) {
    use emuterra_termgpu::pipeline::Faces;

    let terminal_family = settings.get_str("terminal.font_family").unwrap_or_default();
    let ui_family = settings.get_str("ui.font_family").unwrap_or_default();

    // Not read until a role names a system family (see the module comment).
    let lazy = LazyFontDb::new();
    let sys = &lazy;
    let mut notes = Vec::new();
    // `ui.font_weights`: only Regular (400) and SemiBold (600) are bundled, so the
    // two chrome slots each take whichever of the two faces their weight names.
    let (weights, weights_note) = emuterra_session::design::font_weights_from(settings);
    if let Some(note) = weights_note {
        notes.push(note);
    }
    let (ui_role, strong_role) = ui_roles_for(weights);
    let (terminal, terminal_bold) = resolve_terminal_faces(terminal_family, sys);
    if let Some(note) = terminal.note.clone() {
        notes.push(note);
    }
    // A system family with no bold still returns `None`, preserving the renderer's
    // synthetic weight. Bundled fallbacks instead pair their regular and real bold faces.
    let mut take = |role: FontRole, family: &str| {
        let resolved = resolve(role, family, sys)
            .unwrap_or_else(|| panic!("the bundled face for {role:?} is always available"));
        if let Some(note) = resolved.note.clone() {
            notes.push(note);
        }
        resolved
    };
    let ui = take(ui_role, ui_family);
    let ui_strong = take(strong_role, ui_family);

    let load = |r: Resolved, role: FontRole| {
        emuterra_termgpu::atlas::load_font(&r.bytes).unwrap_or_else(|e| {
            // Unreachable in practice: `resolve` only hands back bytes it has
            // either compiled in or loaded through `fontdb`. A panic here means
            // one of the four embedded files is corrupt, which is a build-time
            // fact and not a runtime condition to recover from.
            panic!("the bundled face for {role:?} is not a loadable font: {e}")
        })
    };
    let terminal_bytes = terminal.bytes.to_vec();
    let terminal_bold_bytes = terminal_bold.as_ref().map(|r| r.bytes.to_vec());
    let faces = Faces {
        terminal: load(terminal, FontRole::Terminal),
        terminal_bold: terminal_bold.map(|r| load(r, FontRole::TerminalBold)),
        ui: load(ui, FontRole::Ui),
        ui_strong: load(ui_strong, FontRole::UiStrong),
        terminal_bytes,
        terminal_bold_bytes,
        fallback: terminal_fallback(settings),
    };
    (faces, notes)
}

/// The per-glyph fallback chain of the terminal (`terminal.font_fallback`).
///
/// Nothing is read here: the returned chain holds a loader that runs the first
/// time a character is missing from the terminal face. It then returns the
/// bundled JetBrains Mono and the listed system families (the machine's fonts
/// are scanned at that moment, never at start-up).
pub fn terminal_fallback(settings: &emuterra_session::Settings) -> emuterra_termgpu::Fallback {
    let configured = settings
        .get_str("terminal.font_fallback")
        .unwrap_or_default()
        .to_string();
    // Empty selects the platform list, so the default is the same on every OS.
    let list = if configured.trim().is_empty() {
        emuterra_session::defaults::FONT_FALLBACK_DEFAULT.to_string()
    } else {
        configured
    };
    let families: Vec<String> = list
        .split(',')
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty())
        .collect();
    emuterra_termgpu::Fallback::lazy(move || {
        let mut out = vec![TERMINAL.1.to_vec()];
        let db = LazyFontDb::new();
        for family in &families {
            if let Some((bytes, _)) = db.find(family, false) {
                out.push(bytes);
            }
        }
        out
    })
}

/// The chrome's two faces (regular, strong) as `settings` now name them —
/// what a live change of `ui.font_weights` hands to the renderer.
pub fn resolve_ui_faces(
    settings: &emuterra_session::Settings,
) -> (fontdue::Font, fontdue::Font, Vec<String>) {
    let (faces, notes) = resolve_faces(settings);
    (faces.ui, faces.ui_strong, notes)
}

// ── The installed families, for the Settings font selects ───────

/// The families a machine has installed, sorted and de-duplicated: the options
/// of the Settings page's font selects.
///
/// The terminal select lists [`FontFamilies::monospace`] only (its description
/// says a proportional face is refused); the UI select lists
/// [`FontFamilies::all`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontFamilies {
    /// Every installed family.
    pub all: Vec<String>,
    /// The families with at least one monospaced face.
    pub monospace: Vec<String>,
}

impl FontFamilies {
    /// Builds the two lists from `(family, monospaced)` pairs, in any order and
    /// with repeats (a family has one face per weight and style).
    pub fn from_faces<I, S>(faces: I) -> Self
    where
        I: IntoIterator<Item = (S, bool)>,
        S: Into<String>,
    {
        let mut all = std::collections::BTreeSet::new();
        let mut monospace = std::collections::BTreeSet::new();
        for (family, mono) in faces {
            let family: String = family.into();
            if family.trim().is_empty() {
                continue;
            }
            // A colour-emoji family reports a fixed advance, but it has no
            // letters: listing it as a terminal face would be a face that draws
            // every character as a fallback.
            if mono && !family.to_ascii_lowercase().contains("emoji") {
                monospace.insert(family.clone());
            }
            all.insert(family);
        }
        Self {
            all: all.into_iter().collect(),
            monospace: monospace.into_iter().collect(),
        }
    }

    /// The families a select for `key` lists.
    pub fn for_key(&self, key: &str) -> &[String] {
        if key == "terminal.font_family" {
            &self.monospace
        } else {
            &self.all
        }
    }
}

/// Reads this machine's families: **scans every font file** (see the module
/// comment), so it is only ever called from [`LazyFamilies`]' worker thread.
pub fn read_installed_families() -> FontFamilies {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    FontFamilies::from_faces(db.faces().filter_map(|face| {
        face.families
            .first()
            .map(|(name, _)| (name.clone(), face.monospaced))
    }))
}

enum FamiliesState {
    NotAsked,
    Loading,
    Ready(Arc<FontFamilies>),
}

/// The installed families, **not read until a select asks**. The read runs on a
/// worker thread; the answer is cached for the life of the window.
///
/// The reader is a function pointer so a test injects a fake list and never
/// touches this machine's fonts.
pub struct LazyFamilies {
    reader: fn() -> FontFamilies,
    state: Arc<(Mutex<FamiliesState>, Condvar)>,
}

impl LazyFamilies {
    /// A list nobody has asked for, read by [`read_installed_families`].
    pub fn new() -> Self {
        Self::with_reader(read_installed_families)
    }

    /// A list read by `reader` instead of the system database.
    pub fn with_reader(reader: fn() -> FontFamilies) -> Self {
        Self {
            reader,
            state: Arc::new((Mutex::new(FamiliesState::NotAsked), Condvar::new())),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FamiliesState> {
        self.state.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts the read when nobody has; `true` when this call started it.
    pub fn request(&self) -> bool {
        {
            let mut state = self.lock();
            if !matches!(*state, FamiliesState::NotAsked) {
                return false;
            }
            *state = FamiliesState::Loading;
        }
        let reader = self.reader;
        let shared = Arc::clone(&self.state);
        let spawned = std::thread::Builder::new()
            .name("emuterra-font-families".to_string())
            .spawn(move || {
                let families = Arc::new(reader());
                let (lock, done) = &*shared;
                *lock.lock().unwrap_or_else(|e| e.into_inner()) = FamiliesState::Ready(families);
                done.notify_all();
            })
            .is_ok();
        if !spawned {
            *self.lock() = FamiliesState::NotAsked;
        }
        spawned
    }

    /// Whether a read has been asked for and not finished.
    pub fn is_loading(&self) -> bool {
        matches!(*self.lock(), FamiliesState::Loading)
    }

    /// Whether the system database was ever asked to be read.
    pub fn was_asked(&self) -> bool {
        !matches!(*self.lock(), FamiliesState::NotAsked)
    }

    /// The families, once the read has finished.
    pub fn ready(&self) -> Option<Arc<FontFamilies>> {
        match &*self.lock() {
            FamiliesState::Ready(families) => Some(Arc::clone(families)),
            _ => None,
        }
    }

    /// Waits up to `timeout` for a requested read (tests; the window never waits).
    pub fn wait(&self, timeout: Duration) -> bool {
        let (lock, done) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = std::time::Instant::now() + timeout;
        while matches!(*state, FamiliesState::Loading) {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            state = done
                .wait_timeout(state, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        matches!(*state, FamiliesState::Ready(_))
    }
}

impl Default for LazyFamilies {
    fn default() -> Self {
        Self::new()
    }
}
