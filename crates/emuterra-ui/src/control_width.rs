//! **How wide a value's field is**, and where the one value column sits.
//!
//! ## Why this is its own module
//!
//! Because "how wide is this field" is answered by **three** places — the panel's
//! painter ([`crate::chrome::paint_modal_input`]), the `Select`'s geometry
//! ([`crate::chrome::select_layout`]) and the window that puts a caret where the pointer
//! clicked ([`crate::app::TerminalApp::modal_input_origin`]) — and three answers to one
//! question is how a field ends up drawn in one place and clicked in another. The
//! arithmetic is therefore written **once**, here,
//! and every caller asks this module.
//!
//! ## The rule
//!
//! | Value kind | Control | Width |
//! |---|---|---|
//! | Integer / float | a field | ~8 characters |
//! | Free text, a name | a field | ~24 characters |
//! | A path | a field | the whole value column |
//! | An enum (`allowed`) | the existing `Select` | its longest option plus the arrows |
//! | Boolean | the existing checkbox | no field plate at all |
//!
//! Every field ends on the **row's right edge**, so the values line up down one straight
//! edge whatever they hold. A path takes the whole column; a number takes a fraction of
//! it, right-aligned against that edge. The column is never more than the right half of
//! the row, so a name always keeps a text column to be read in — a description that ran
//! under the value column would be the same defect as a value running under the name.
//!
//! ## Where the **kind** comes from
//!
//! From the schema's own [`Spec`] — the same `Spec` that built the row
//! (`crate::settings_page::row_for`, which is the one builder of a setting row) — and never from the value in the field. A numeric
//! field showing `auto`, or an empty one showing nothing, is still a number's field; a
//! painter that guessed from the text would draw one key two widths on two days. For a
//! row whose key is not in the schema — every hand-built dialog's `port`, `path`,
//! `password`, `host`, … — the answer is [`kind_for_dialog_key`]'s explicit table, and
//! [`ControlKind::Text`] when that table has nothing to say: a field wide enough to
//! type into, which is what those dialogs had before and no width rule of their own.
//!
//! ## Units
//!
//! [`Spec`] still carries no unit metadata. The **Settings page** draws a unit after a
//! number field (`settings_page::unit_label`), from the schema's own key-suffix
//! convention (`…_ms`, `…_px`, `…_lines`) — a table that names the suffixes, not a guess
//! from the prose — and a number whose key has no such suffix (a count, a ratio) has no
//! unit. A **popup** draws the same unit text after its 96 px numeric field
//! and a hand-built dialog's key carries no schema suffix to read, so
//! the unit is named key by key by [`unit_for_dialog_key`] below — the same table shape
//! as [`kind_for_dialog_key`], and the **same** catalogue rows the Settings page reads.
//! A number with no unit there (a concurrency, an octal mode) paints no unit: the table
//! lists only numbers that are counted in something.

use emuterra_session::defaults::{spec_for, Kind, Spec};

use crate::chrome::{Band, ChromeConfig, Measurer};

/// What a value **is**, as far as its field's width is concerned.
///
/// Three kinds and not the schema's five: `Bool` and `StrList` never reach a typed field
/// on the Settings page (a bool is a checkbox, a list has no editor), and a field cares
/// only about how much room its value needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlKind {
    /// An integer or a float: about eight characters — `3`, `0.6`, `1048576`.
    Number,
    /// Free text, a name, a message: about twenty-four characters.
    Text,
    /// A path: the whole value column, because a path is the one value that is routinely
    /// longer than twenty-four characters and whose **ends** are what a person reads.
    Path,
}

/// The number of characters a number's field is about.
///
/// A constant and not a setting, for the reason [`crate::chrome`]'s `MODAL_VALUE_GAP`
/// gives: it is part of how one row is composed, not a distance a person chooses.
const NUMBER_CHARS: f32 = 8.0;

/// The number of characters a text field is about.
const TEXT_CHARS: f32 = 24.0;

/// The most characters a path's field is drawn for in a form's own column: enough for
/// the ends a person reads, never the whole width of a wide page.
const PATH_CHARS: f32 = 60.0;

/// The most of a row the value column may take.
///
/// One half: the name on the left is the text a person scans for, and a path that grew
/// to the whole row would leave it nothing to be read in. It is also the old rule the
/// label was cut to (`band.w * 0.5`), kept as the column's **ceiling** rather than as
/// the label's arbitrary cut.
const COLUMN_SHARE: f32 = 0.5;

/// Which width kind `spec` names.
///
/// ## The path list is **conservative**
///
/// A path is recognised from the schema's own words, in this order:
///
/// 1. a string that the schema constrains — an enum's `allowed`, or a key sequence's
///    `grammar` — is never a path, whatever its name says. `sftp.path_key` is a **key
///    sequence** and `sftp.remote_start_dir` is an **enum** (`cwd`, `home`, `/`); both
///    would be misread by a rule that looked only at the key's spelling.
/// 2. the key's **last segment** names a path: it ends in `_path`, `_dir`, `_file`,
///    `_folder` or `_directory`, or it is one of those words
///    (`macro.directory`).
/// 3. otherwise the description says the value is a **directory** or a **folder**. The
///    word `path` is deliberately not consulted there: `ui.status_path_bg`'s description
///    says "status strip: the path segment", and that setting is a **colour**.
///
/// Everything else is [`ControlKind::Text`]. The list may grow a key at a time, and a
/// wrong entry costs a wider field, never a wrong value.
pub fn control_kind_of(spec: &Spec) -> ControlKind {
    match spec.kind {
        Kind::Int | Kind::Float => ControlKind::Number,
        // A bool is a checkbox or a `Select`, and a list has no typed field; neither is
        // ever laid out by this module's width rule, and text is the honest answer if one
        // is.
        Kind::Bool | Kind::StrList => ControlKind::Text,
        Kind::Str => {
            if spec.allowed.is_some() || spec.grammar.is_some() {
                return ControlKind::Text;
            }
            if names_a_path(spec.key, spec.doc) {
                ControlKind::Path
            } else {
                ControlKind::Text
            }
        }
    }
}

/// The kind of a value behind a **hand-built dialog's** key, or `None` when the table
/// has nothing to say.
///
/// ## Why a hand-built table is not a second schema
///
/// The schema cannot classify them, so a field would stay a text field while the
/// value in it is a port — the "proportionate control" half of F4, undone for every
/// dialog outside the Settings page.
///
/// The table is **explicit and small** rather than inferred from the key's spelling:
/// a key is listed here because the dialog that owns it holds that kind of value.
/// Nothing is added to the schema (no `port` key exists there and none is invented),
/// and a key this table does not know is still [`ControlKind::Text`] — the answer the
/// hand-built dialogs had before, and never a panic.
///
/// The three groups:
///
/// * **numbers** — a port, a timeout, a delay, a concurrency and a file mode.
///   `mode` is the chmod editor's **octal** field: it is typed as digits and read
///   as a number.
/// * **paths** — a file, a folder, a download folder and the two ends of a sync.
///   They take the value column because their **ends** are what a person reads.
/// * everything else — a host, a name, a command, a filter, a passphrase — is text.
pub fn kind_for_dialog_key(key: &str) -> Option<ControlKind> {
    match key {
        "port"
        | "tunnel-port"
        | "tunnel-target-port"
        | "parallel-concurrency"
        | "parallel-timeout"
        | "step-ms"
        | "mode" => Some(ControlKind::Number),
        "path"
        | "folder"
        | "file"
        | "sftp-download-folder"
        | "source"
        | "destination"
        | "key"
        // The *New session* key file: a path, measured as one.
        | "identity-file"
        | "identity_file"
        | "move-path" => Some(ControlKind::Path),
        _ => None,
    }
}

/// The catalogue row of the unit a **hand-built dialog's** number is counted in,
/// or `None` when the number counts nothing.
///
/// The Settings page reads its unit from the schema's key-suffix convention
/// ([`crate::settings_page::unit_label`]); a dialog's key is not in the schema and
/// carries no suffix to read, so the unit is named here, key by key, in the same
/// explicit table shape as [`kind_for_dialog_key`] — the dialog that owns the key
/// says what its number is counted in. The rows are the **same** catalogue rows
/// the Settings page reads (`settings-page.unit-*`): one convention, one word per
/// unit, and no second copy of a "(ms)" written into a label. The key and the
/// value behind it do not move: `parallel-timeout` stays `parallel-timeout` and
/// the panel still reads its field in milliseconds.
pub fn unit_for_dialog_key(key: &str) -> Option<&'static str> {
    match key {
        // The parallel panel's timeout: a wait in **milliseconds** — the panel
        // parses the field as milliseconds and stores `parallel.default_timeout_ms`.
        "parallel-timeout" => Some("settings-page.unit-ms"),
        // The step editor's delay or timeout: a wait in **milliseconds** too —
        // `StepEditor::apply_fields` parses the field as a whole number of them.
        "step-ms" => Some("settings-page.unit-ms"),
        // A concurrency counts hosts and an octal chmod mode is not measured in
        // anything: neither paints a unit.
        _ => None,
    }
}

/// The unit a popup paints **after** a number field, in the window's language,
/// or `None` for a number that counts nothing.
pub fn dialog_unit_label(key: &str) -> Option<String> {
    unit_for_dialog_key(key).map(emuterra_session::i18n::translate)
}

/// The kind of the value **behind a row's key** — the schema's answer, the
/// hand-built dialogs' own table, or text for a key neither knows.
///
/// This is the pass-through the Settings page does not have to carry separately: a
/// row keeps its schema `key` ([`crate::modal::ModalRow::Input`]), and the key is the
/// `Spec` the row was built from. The painter, [`select_layout`](crate::chrome::select_layout)
/// and the caret all ask **this** function, so there is no second kind table.
pub fn kind_for_key(key: &str) -> ControlKind {
    spec_for(key)
        .map(control_kind_of)
        .or_else(|| kind_for_dialog_key(key))
        .unwrap_or(ControlKind::Text)
}

/// Whether the schema's own name and words for a free string say it is a **path**.
///
/// See [`control_kind_of`] for the three steps and why the prose is consulted only for
/// the words *directory* and *folder*.
fn names_a_path(key: &str, doc: &str) -> bool {
    let last = key.rsplit('.').next().unwrap_or(key);
    const SUFFIXES: [&str; 5] = ["_path", "_dir", "_file", "_folder", "_directory"];
    const WORDS: [&str; 4] = ["path", "dir", "file", "directory"];
    if SUFFIXES.iter().any(|s| last.ends_with(s)) || WORDS.contains(&last) {
        return true;
    }
    let lower = doc.to_ascii_lowercase();
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "directory" || word == "folder")
}

/// How wide a field of `kind` wants to be, in pixels.
///
/// [`ControlKind::Path`] answers **`f32::INFINITY`**: a path asks for "the column", and
/// only the **row** knows how wide that is, so the honest preference is "as wide as there
/// is room" and [`field_band`] clamps it to the column. It is a value and not an
/// `Option`, because every caller wants exactly one thing — a width — and the clamp is the
/// row's job either way.
pub fn field_width(m: &Measurer, kind: ControlKind, cfg: &ChromeConfig) -> f32 {
    let chars = match kind {
        ControlKind::Number => NUMBER_CHARS,
        ControlKind::Text => TEXT_CHARS,
        ControlKind::Path => return f32::INFINITY,
    };
    let wanted = m.width("0") * chars + 2.0 * cfg.density.pad_px(cfg.spacing_unit);
    // A text field is never narrower than the token set's 280 px minimum
    // A number stays as narrow as its digits.
    match kind {
        ControlKind::Text => wanted.max(crate::look::FormTokens::from(cfg).field_min_w),
        _ => wanted,
    }
}

/// The **one** value column of a row: the right part of `band`, at most
/// [`COLUMN_SHARE`] of it, ending on the row's right edge.
///
/// `pub` in spirit but not in name: a caller that wants a field asks [`field_band`],
/// which is this column clipped to the control's own width. A select asks this column's
/// **right edge** and keeps its own width (its longest option plus its arrows), because an
/// enum is not a typed field.
pub(crate) fn column_band(band: &Band) -> Band {
    let w = (band.w * COLUMN_SHARE).max(0.0);
    Band {
        x: band.x + band.w - w,
        y: band.y,
        w,
        h: band.h,
    }
}

/// The rectangle of a `kind` field that starts `left` px **after the row's left edge**:
/// the form's label column is `left` wide and the field follows it, so label and field
/// are two **adjacent** columns and not the two ends of a wide row.
///
/// A number is about eight characters, a text value about twenty-four and a path up to
/// sixty — **never** the whole of a wide row: a field no wider than its content needs is
/// what a form looks like, and a field stretched across a 1200 px page is what the form
/// pages used to look like. A narrow row clamps the field to the room that is left.
pub fn field_band_after(
    m: &Measurer,
    band: &Band,
    kind: ControlKind,
    cfg: &ChromeConfig,
    left: f32,
) -> Band {
    let x = (band.x + left.max(0.0)).min(band.x + band.w);
    let room = (band.x + band.w - x).max(0.0);
    let wanted = match kind {
        ControlKind::Path => m.width("0") * PATH_CHARS + 2.0 * cfg.density.pad_px(cfg.spacing_unit),
        other => field_width(m, other, cfg),
    };
    Band {
        x,
        y: band.y,
        w: wanted.min(room).max(0.0),
        h: band.h,
    }
}

/// The rectangle of a `kind` field on the row `band`: in the shared right-hand column, on
/// the row's own line, right-aligned against the column's straight edge.
///
/// ## Why the painter **and** the hit map call this
///
/// Because a field drawn at one place and clicked at another is the risk,
/// and two pieces of arithmetic is how that happens. The painter draws the plate here; the
/// window measures a click against the same call; the test
/// `a_field_is_clicked_where_it_is_drawn` builds the real hit map and asks both.
///
/// A narrow row **clamps** the field to the column (`field_width` includes the plate's
/// padding, so a row with no room gets no field rather than one that runs past the panel).
/// A path's infinite preference is clamped here for the same reason.
pub fn field_band(m: &Measurer, band: &Band, kind: ControlKind, cfg: &ChromeConfig) -> Band {
    let column = column_band(band);
    let w = field_width(m, kind, cfg).min(column.w).max(0.0);
    Band {
        x: column.x + column.w - w,
        y: band.y,
        w,
        h: band.h,
    }
}
