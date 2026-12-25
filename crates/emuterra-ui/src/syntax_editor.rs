//! The **editor** for a user's own syntax definition.
//!
//! ## What this module is
//!
//! The **panel** a person edits a definition in, and the functions that turn
//! it back into a definition and back into a file. It is a module of **pure
//! functions** over the existing [`crate::modal::Modal`] rows, because a
//! dialog is a drawing and a drawing is not a place where a rule can be
//! tested.
//!
//! ## The sections, and why they exist
//!
//! The fourteen controls are therefore split across three sections, shown one at a time,
//! and the split is:
//!
//! | Section | Key | Rows |
//!|---|---|---|
//! | **General** | `general` | Definition, Name, File |
//! | **Rules** | `rules` | Matchers, Regular expressions, Case sensitive |
//! | **Colours** | `colours` | the eight word lists |
//!
//! One section is shown at a time, chosen by a [`ModalRow::Select`] row —
//! the window's own selector, the same one the tunnel form and the session
//! sheet use. The heaviest section, Colours, is the selector line plus its
//! eight fields: nine body lines, exactly what the pop-up holds at 1169×635
//! in both catalogues (`tests/syntax_editor.rs` and the Serbian half in
//! `tests/panel_text_fits_sr.rs` measure it). The **broken-file reason** rides the
//! General section, where the *Definition* and the *File* it names stand —
//! the fields the person changes to fix it — so even that section holds its
//! worst realistic line count inside nine.
//!
//! **Nothing is hidden**: every field stays reachable through the selector,
//! and the [`Draft`] holds what the person typed in the other sections while
//! they are not shown, so a switch carries the work across.
//!
//! ## The rows, and where each one comes from
//!
//! | Row | Key | What it is |
//! |---|---|---|
//! | Section | `section` | which of the three the panel shows |
//! | (text) | — | the **reason** the file cannot be used, in General, when there is one |
//! | Definition | `slot` | which of the eight slots this definition fills |
//! | Name | `name` | the definition's own name (`Name=` in the file) |
//! | Matchers | `matchers` | the built-in matchers the definition wants |
//! | Regular expressions | `regex` | the mode switch |
//! | Case sensitive | `case` | the case switch |
//! | File | `file` | the `.msyn` **Import** reads and **Export** writes |
//! | Underline … Blinking | `underline`, `red`, … | the eight word lists |
//! | buttons | `cancel`, `samples`, `import`, `export`, `save` | what the panel does |
//!
//! The buttons are in the **foot's** order: the primary first and then the secondary
//! actions , so the picture reads **Save · Cancel · Fill with samples · Import ·
//! Export** from the left.
//!
//! ## Why the **Modal's** rows and not new ones
//!
//! Because the panel is a **form**: a name, some text, two switches and a
//! button bar. The `Modal` already has a row for each of those — including
//! the [`ModalRow::Select`] the sections switch on — and a dialog with a row
//! kind of its own would be a second widget system beside the one the window
//! already lays out.

use std::path::{Path, PathBuf};

use emuterra_session::tr;
use emuterra_termcore::syntax::{custom, presets, Slot, SyntaxDef};

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow, SelectOption};

/// The eight slots, in order — the rows the panel draws and the
/// order the file writes them in.
pub const SLOTS: [Slot; 8] = Slot::ALL;

/// The row key of the **section** selector.
pub const SECTION_KEY: &str = "section";

/// Which of the three sections the panel shows.
///
/// The **identifier** of a section is stable (`general`, `rules`, `colours`)
/// and its label is the catalogue's: the value is what [`Modal::submit`]
/// reports and what a switch compares, and a label is text that may be
/// reworded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Definition, Name, File.
    General,
    /// Matchers and the two switches.
    Rules,
    /// The eight word lists.
    Colours,
}

impl Section {
    /// The sections, in the order the selector steps them.
    pub const ALL: [Section; 3] = [Section::General, Section::Rules, Section::Colours];

    /// The submitted **value** of this section.
    pub fn value(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Rules => "rules",
            Section::Colours => "colours",
        }
    }

    /// What the selector shows for this section — the catalogue's.
    pub fn label(self) -> String {
        match self {
            Section::General => tr!("syntax-editor.tab-general"),
            Section::Rules => tr!("syntax-editor.tab-rules"),
            Section::Colours => tr!("syntax-editor.tab-colours"),
        }
    }

    /// The index of this section in [`Self::ALL`] — the order the selector
    /// steps them, which the window's tests and the reveal both walk.
    pub fn index(self) -> usize {
        match self {
            Section::General => 0,
            Section::Rules => 1,
            Section::Colours => 2,
        }
    }

    /// The section a submitted value names, or `None` for a value that names
    /// no section (a panel that is not the editor answers nothing).
    fn from_value(value: &str) -> Option<Section> {
        Section::ALL.iter().copied().find(|s| s.value() == value)
    }

    /// The section the submitted values choose, if one of them is the
    /// selector's answer.
    pub fn of(values: &[(String, String)]) -> Option<Section> {
        values
            .iter()
            .find(|(k, _)| k == SECTION_KEY)
            .and_then(|(_, v)| Section::from_value(v))
    }
}

/// The key each slot's row carries.
///
/// The **identifier** of the row and not its label: the label is the
/// catalogue's ([`slot_label`]).
fn slot_key(slot: Slot) -> &'static str {
    match slot {
        Slot::Underline => "underline",
        Slot::Red => "red",
        Slot::Green => "green",
        Slot::Yellow => "yellow",
        Slot::Blue => "blue",
        Slot::Magenta => "magenta",
        Slot::Cyan => "cyan",
        Slot::Blinking => "blinking",
    }
}

/// The **word** a slot's row carries — the catalogue's.
///
/// The terminal's own table gives the **English** name of a slot
/// ([`Slot::name`]), and the sentence a person reads is the catalogue's. The
/// two are pinned **together** by `tests/syntax_editor.rs`, which reads the
/// catalogue's English row of every slot and holds it equal to the terminal's
/// own name — so a slot renamed in the terminal and not in the catalogue fails
/// the build.
fn slot_label(slot: Slot) -> String {
    match slot {
        Slot::Underline => tr!("syntax-editor.slot-underline"),
        Slot::Red => tr!("syntax-editor.slot-red"),
        Slot::Green => tr!("syntax-editor.slot-green"),
        Slot::Yellow => tr!("syntax-editor.slot-yellow"),
        Slot::Blue => tr!("syntax-editor.slot-blue"),
        Slot::Magenta => tr!("syntax-editor.slot-magenta"),
        Slot::Cyan => tr!("syntax-editor.slot-cyan"),
        Slot::Blinking => tr!("syntax-editor.slot-blinking"),
    }
}

/// The **example URL** the samples put in the file — RFC 5737's own.
///
/// A name and not a sentence: the URL is an example address and it is the
/// same in every language.
const EXAMPLE_URL: &str = "http://example.com";

/// The **example address** the samples put in the file — RFC 5737's own.
///
/// A name and not a sentence: the address is an example address and it is the
/// same in every language.
const EXAMPLE_ADDRESS: &str = "192.0.2.1";

/// The sample entries **Fill with samples** puts in the empty slots.
///
/// A sample and not a blank: a definition with nothing in it colours nothing,
/// and a person who has never written one cannot tell what a slot is for.
/// The samples are **example names and RFC 5737 addresses**, so a file that
/// carries them says nothing about anybody's network.
const SAMPLES: [(Slot, &str); 7] = [
    (Slot::Underline, EXAMPLE_URL),
    (Slot::Red, "error,failed"),
    (Slot::Green, "ok,success"),
    (Slot::Yellow, "warning,cannot"),
    (Slot::Blue, "/dev/null"),
    (Slot::Magenta, EXAMPLE_ADDRESS),
    (Slot::Cyan, "-v"),
];

/// The definition the panel starts with: the one in `slot`, or an empty one.
///
/// A slot with **no file** is an empty definition and **not** a fault: the
/// panel is how a person writes one.
///
/// A file that **is** there and does **not** parse is a different thing: the
/// panel shows the empty definition **and** the reason, because a panel that
/// showed an empty form for a broken file would look like a person who had
/// written an empty definition — and the file on disk would still be broken.
pub fn initial(dir: &Path, slot: &str) -> (SyntaxDef, Option<String>) {
    match custom::load(dir, slot) {
        Ok(def) => (def, None),
        Err(custom::CustomError::Missing(_)) => {
            let mut def = SyntaxDef::new(slot);
            def.name = slot.to_string();
            (def, None)
        }
        Err(e) => {
            let mut def = SyntaxDef::new(slot);
            def.name = slot.to_string();
            let why = match &e {
                custom::CustomError::NotCustom(name) => tr!(
                    "status.slot-not-user-definition",
                    "slot" => name,
                    "names" => &custom::CUSTOM_NAMES.join("  ")
                ),
                _ => e.to_string(),
            };
            (def, Some(why))
        }
    }
}

/// The **whole draft** of the definition, across all three sections.
///
/// ## Why the window holds it
///
/// Because one section is shown at a time and [`Modal::submit`] can only read
/// the rows that **exist**. A person who fills the *Red* list, switches to
/// *General* and presses *Save* must not lose the *Red* list — so the values
/// of the rows the panel does not show live here, and every rebuild draws
/// from here. The draft holds no half-typed state of its own beyond the
/// values: the **panel** is still what the person sees, and the window merges
/// the submitted values into the draft whenever the section moves or a button
/// is answered ([`Draft::merge`]).
///
/// [`Modal::submit`]: crate::modal::Modal::submit
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Where the slot files live.
    dir: PathBuf,
    /// Which section the panel shows.
    section: Section,
    /// The values of **every** field, by key, in the canonical order.
    values: Vec<(String, String)>,
    /// The **reason** the slot's file cannot be used, when it cannot.
    problem: Option<String>,
}

impl Draft {
    /// The draft for `slot`, read from **that slot's own file**.
    pub fn open(dir: &Path, slot: &str) -> Draft {
        let (def, problem) = initial(dir, slot);
        let mut values = Vec::new();
        values.push(("slot".to_string(), slot.to_string()));
        values.push(("name".to_string(), def.name.clone()));
        for slot_kind in SLOTS {
            values.push((
                slot_key(slot_kind).to_string(),
                def.slots[slot_kind.index()].join(", "),
            ));
        }
        values.push((
            "matchers".to_string(),
            presets::write_matchers_list(&def.matchers),
        ));
        values.push(("regex".to_string(), def.regex.to_string()));
        values.push(("case".to_string(), def.case_sensitive.to_string()));
        values.push((
            "file".to_string(),
            default_file(dir, slot).display().to_string(),
        ));
        Draft {
            dir: dir.to_path_buf(),
            section: Section::General,
            values,
            problem,
        }
    }

    /// The section the panel shows.
    pub fn section(&self) -> Section {
        self.section
    }

    /// Show another section — the draft **does not change**, which is the
    /// whole point: a switch draws the new section's rows from the same
    /// values.
    pub fn set_section(&mut self, section: Section) {
        self.section = section;
    }

    /// The **reason** the slot's file cannot be used, when there is one.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Every value, by key — the same list [`definition_from`] reads, with the
    /// keys of the sections that are not shown in it too.
    ///
    /// [`definition_from`]: definition_from
    pub fn values(&self) -> &[(String, String)] {
        &self.values
    }

    /// The value of one key.
    pub fn value(&self, key: &str) -> &str {
        self.values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or_default()
    }

    /// Set the value of one key.
    pub fn set_value(&mut self, key: &str, value: &str) {
        if let Some(slot) = self.values.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value.to_string();
            return;
        }
        self.values.push((key.to_string(), value.to_string()));
    }

    /// The **slot** being edited, as the *Definition* row names it.
    pub fn slot(&self) -> String {
        self.value("slot").to_string()
    }

    /// The **file** the *File* row names.
    pub fn file(&self) -> PathBuf {
        file_from(&self.values)
    }

    /// The syntax directory the draft reads and writes.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Copy submitted values into the draft — the keys the panel **showed**,
    /// and the selector's answer, and nothing else. A key the section does
    /// not draw keeps the value the draft holds: that is what carries the
    /// other sections' work across a switch.
    pub fn merge(&mut self, submitted: &[(String, String)]) {
        for (key, value) in submitted {
            if key == SECTION_KEY {
                if let Some(section) = Section::from_value(value) {
                    self.section = section;
                }
                continue;
            }
            self.set_value(key, value);
        }
    }

    /// Write a whole definition back into the draft's values — what *Fill
    /// with samples* and *Import* answer with.
    pub fn apply(&mut self, def: &SyntaxDef) {
        self.set_value("name", &def.name);
        for slot_kind in SLOTS {
            let list = def.slots[slot_kind.index()].join(", ");
            self.set_value(slot_key(slot_kind), &list);
        }
        self.set_value("matchers", &presets::write_matchers_list(&def.matchers));
        self.set_value("regex", &def.regex.to_string());
        self.set_value("case", &def.case_sensitive.to_string());
    }

    /// The draft's values as a definition — the answer *Save* and *Export*
    /// write.
    pub fn definition(&self) -> Result<SyntaxDef, SyntaxEditorError> {
        definition_from(&self.values)
    }

    /// The panel for the **shown** section.
    ///
    /// The selector stands first: it is the row that says which section the
    /// person is looking at, and the row the keyboard's `Tab` reaches before
    /// the fields. The broken-file reason rides the General section, under
    /// the selector and above the *Definition* it speaks of.
    pub fn panel(&self) -> Modal {
        let slot = self.slot();
        let title = tr!("syntax-editor.title-for", "slot" => &slot);
        let mut rows: Vec<ModalRow> = Vec::new();

        rows.push(ModalRow::Select {
            key: SECTION_KEY.to_string(),
            label: tr!("syntax-editor.section"),
            options: Section::ALL
                .iter()
                .map(|s| SelectOption::new(s.value(), s.label()))
                .collect(),
            selected: self.section.index(),
        });

        if self.section == Section::General {
            if let Some(why) = &self.problem {
                // The **reason** the file cannot be used, as a row of its
                // own: a definition that does nothing is the one symptom a
                // person cannot diagnose, and the editor is where they will
                // look for it.
                rows.push(ModalRow::InfoBar {
                    tone: crate::modal::Tone::Error,
                    text: why.clone(),
                });
            }
            rows.push(ModalRow::Input {
                key: "slot".to_string(),
                label: tr!("syntax-editor.definition"),
                field: Field::with_text(self.value("slot")),
            });
            rows.push(ModalRow::Input {
                key: "name".to_string(),
                label: tr!("syntax-editor.name"),
                field: Field::with_text(self.value("name")),
            });
            rows.push(ModalRow::Input {
                key: "file".to_string(),
                label: tr!("syntax-editor.file"),
                field: Field::with_text(self.value("file")),
            });
        } else if self.section == Section::Rules {
            rows.push(ModalRow::Input {
                key: "matchers".to_string(),
                label: tr!("syntax-editor.matchers"),
                field: Field::with_text(self.value("matchers")),
            });
            rows.push(ModalRow::Choice {
                key: "regex".to_string(),
                label: tr!("syntax-editor.regular-expressions"),
                selected: self.value("regex") == "true",
            });
            rows.push(ModalRow::Choice {
                key: "case".to_string(),
                label: tr!("syntax-editor.case-sensitive"),
                selected: self.value("case") == "true",
            });
        } else {
            for slot_kind in SLOTS {
                rows.push(ModalRow::Input {
                    key: slot_key(slot_kind).to_string(),
                    label: slot_label(slot_kind),
                    field: Field::with_text(self.value(slot_key(slot_kind))),
                });
            }
        }

        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new("cancel", tr!("button-cancel")),
                ModalButton::new("samples", tr!("syntax-editor.fill-with-samples")).in_foot_left(),
                ModalButton::new("import", tr!("button-import")).in_foot_left(),
                ModalButton::new("export", tr!("button-export")).in_foot_left(),
                // **Save** is the action the panel exists for: the editor's
                // answer is the definition that is written.
                ModalButton::new("save", tr!("button-save")).primary(),
            ],
            // **Cancel** is the default: a dialog that is mostly "do not change
            // anything" should not have "write a file" under the caret.
            selected: 0,
        });

        Modal::new(title, rows).with_help_kind("syntax-editor-panel")
    }
}

/// The panel, for the definition in `slot`, opened on the **General**
/// section.
///
/// The **file** row starts at the slot's own file — `<dir>/<slot>.msyn` — so
/// the common case (Import and Export the same file) needs no typing.
pub fn editor(dir: &Path, slot: &str) -> Modal {
    Draft::open(dir, slot).panel()
}

/// The panel a set of submitted values draws, for the section those values
/// name.
///
/// The draft is re-read from the slot's **file** and the values are merged
/// over it — so a key the shown section does not draw keeps the file's value
/// unless the submission carries it, which is what it always did: a rebuild
/// is called with the panel's own **submitted** values, and the rows of the
/// other sections carry their values through the [`Draft`] the window keeps,
/// not through this function.
pub fn rebuild(dir: &Path, values: &[(String, String)]) -> Modal {
    let slot = slot_from(values);
    let mut draft = Draft::open(dir, if slot.is_empty() { "custom-1" } else { &slot });
    draft.merge(values);
    draft.panel()
}

/// The panel for `slot`, **loaded from that slot's own file**.
///
/// The slot and the file are the person's; everything else comes from the
/// file. A reload that kept the old fields would show the person the
/// **previous** definition beside the new slot's name — and a *Save* would
/// then write those fields into the slot they just named, which is how a
/// definition is lost.
///
/// The file that is broken is shown with **the reason it is broken**, because
/// the editor is where a person looks when the highlighting does nothing.
pub fn loaded(dir: &Path, slot: &str, file: &Path) -> Modal {
    let mut draft = Draft::open(dir, slot);
    draft.set_value("file", &file.display().to_string());
    draft.panel()
}

/// The file a slot's definition lives in.
///
/// A slot that is **not** one of the eight has no file: the name is checked
/// before anything is written, so a file that could never be used is never
/// written.
pub fn default_file(dir: &Path, slot: &str) -> PathBuf {
    match custom::path_of(dir, slot) {
        Some(p) => p,
        None => dir.join(format!("{slot}.msyn")),
    }
}

/// The values of the panel, as a definition.
///
/// The **slot** is not part of the definition — it is where it is saved — and
/// the **file** is not either. Both are asked for separately.
pub fn definition_from(values: &[(String, String)]) -> Result<SyntaxDef, SyntaxEditorError> {
    let get = |key: &str| {
        values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    };
    let flag = |key: &str| get(key) == "true";

    let mut def = SyntaxDef::new(&get("name"));
    if def.name.is_empty() {
        return Err(SyntaxEditorError::NoName);
    }
    def.regex = flag("regex");
    def.case_sensitive = flag("case");
    // The **matchers** are read with the **file's own parser**, so the row and
    // the `EmuterraMatchers=` key cannot mean two different things — and a
    // matcher name that is not one of the nineteen is refused here rather than
    // at the moment the definition is used.
    let matchers = get("matchers");
    if !matchers.is_empty() {
        def.matchers = presets::parse_matchers_list(&matchers)
            .map_err(|e| SyntaxEditorError::MatchersUnknown { why: e.to_string() })?;
    }
    for slot in SLOTS {
        let list = get(slot_key(slot));
        for entry in list.split(',') {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            def.add(slot, entry);
        }
    }
    Ok(def)
}

/// The **slot** the panel is editing.
pub fn slot_from(values: &[(String, String)]) -> String {
    values
        .iter()
        .find(|(k, _)| k == "slot")
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_default()
}

/// The **file** the panel names.
pub fn file_from(values: &[(String, String)]) -> PathBuf {
    values
        .iter()
        .find(|(k, _)| k == "file")
        .map(|(_, v)| PathBuf::from(v.trim()))
        .unwrap_or_default()
}

/// Fill the **empty** slots with the samples.
///
/// The empty ones only: a button that overwrote what a person had written
/// would be a button nobody presses twice, and "Fill with samples" that
/// **fills** is the promise; one that **empties** is a different button.
pub fn fill_with_samples(def: &mut SyntaxDef) -> usize {
    let mut filled = 0;
    for (slot, sample) in SAMPLES {
        if def.slots[slot.index()].is_empty() {
            for entry in sample.split(',') {
                def.add(slot, entry);
            }
            filled += 1;
        }
    }
    filled
}

/// The definition as a `.msyn` file, or the reason it cannot be one.
pub fn to_file(values: &[(String, String)]) -> Result<String, SyntaxEditorError> {
    let def = definition_from(values)?;
    presets::write_msyn(&def).map_err(|e| SyntaxEditorError::File {
        reason: e.to_string(),
    })
}

/// A definition read from a file, as the panel's values.
///
/// The values are the panel's own rows, so a file that is imported lands in
/// the fields and the person sees what they got.
pub fn from_file(text: &str) -> Result<Vec<(String, String)>, SyntaxEditorError> {
    let def = presets::parse_msyn(text).map_err(|e| SyntaxEditorError::File {
        reason: e.to_string(),
    })?;
    let mut values: Vec<(String, String)> = Vec::new();
    values.push(("name".to_string(), def.name.clone()));
    for slot in SLOTS {
        values.push((
            slot_key(slot).to_string(),
            def.slots[slot.index()].join(", "),
        ));
    }
    // The **matchers** come back too: a file that named them would otherwise
    // lose them on the next save, and a definition that lost its matchers is
    // a definition that stopped colouring the addresses it coloured.
    values.push((
        "matchers".to_string(),
        presets::write_matchers_list(&def.matchers),
    ));
    values.push(("regex".to_string(), def.regex.to_string()));
    values.push(("case".to_string(), def.case_sensitive.to_string()));
    Ok(values)
}

/// Write a `.msyn` file, **atomically**.
///
/// `emuterra-fsutil` owns "how a file reaches disk": a temporary file and a
/// rename, so a window that is closed in the middle of a write does not leave
/// half a definition behind. The **directory** is created here, because the
/// `syntax/` directory is the one directory this feature makes.
pub fn write_file(path: &Path, text: &str) -> Result<(), SyntaxEditorError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| SyntaxEditorError::CannotCreate {
                path: parent.display().to_string(),
                why: e.to_string(),
            })?;
        }
    }
    emuterra_fsutil::write_atomic_detailed(path, text.as_bytes()).map_err(|e| {
        SyntaxEditorError::CannotWrite {
            path: path.display().to_string(),
            why: e.to_string(),
        }
    })
}

/// Why the syntax editor could not do what it was asked.
///
/// Each variant is **one** refusal of the editor, and `Display` prints the
/// editor's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxEditorError {
    /// The definition has no name.
    NoName,
    /// The matchers are not a list this build knows.
    MatchersUnknown {
        /// The reason the parser gave.
        why: String,
    },
    /// The file could not be read or written as a definition.
    File {
        /// The reason the parser or the writer gave.
        reason: String,
    },
    /// The directory of the file could not be created.
    CannotCreate {
        /// The directory.
        path: String,
        /// The reason the file system gave.
        why: String,
    },
    /// The file could not be written.
    CannotWrite {
        /// The file.
        path: String,
        /// The reason the file system gave.
        why: String,
    },
}

impl std::fmt::Display for SyntaxEditorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoName => f.write_str(&tr!("syntax-editor.no-name")),
            Self::MatchersUnknown { why } => f.write_str(&tr!(
                "syntax-editor.matchers-unknown",
                "e" => why.as_str(),
            )),
            Self::File { reason } => f.write_str(reason),
            Self::CannotCreate { path, why } => f.write_str(&tr!(
                "syntax-editor.cannot-create",
                "path" => path.as_str(),
                "e" => why.as_str(),
            )),
            Self::CannotWrite { path, why } => f.write_str(&tr!(
                "syntax-editor.cannot-write",
                "path" => path.as_str(),
                "e" => why.as_str(),
            )),
        }
    }
}

impl std::error::Error for SyntaxEditorError {}

impl From<SyntaxEditorError> for String {
    fn from(error: SyntaxEditorError) -> String {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(def: &SyntaxDef) -> Vec<(String, String)> {
        let mut v = vec![
            ("slot".to_string(), "custom-3".to_string()),
            ("name".to_string(), def.name.clone()),
        ];
        for slot in SLOTS {
            v.push((
                slot_key(slot).to_string(),
                def.slots[slot.index()].join(", "),
            ));
        }
        v.push((
            "matchers".to_string(),
            presets::write_matchers_list(&def.matchers),
        ));
        v.push(("regex".to_string(), def.regex.to_string()));
        v.push(("case".to_string(), def.case_sensitive.to_string()));
        v
    }

    /// The field rows of every section, by key — the panel draws one section
    /// at a time, so a single `editor()` no longer names all fourteen.
    fn all_section_keys(dir: &Path, slot: &str) -> Vec<String> {
        let mut keys = Vec::new();
        for section in Section::ALL {
            let mut draft = Draft::open(dir, slot);
            draft.set_section(section);
            for row in draft.panel().rows {
                match row {
                    ModalRow::Input { key, .. } => keys.push(key),
                    ModalRow::Choice { key, .. } => keys.push(key),
                    _ => {}
                }
            }
        }
        keys
    }

    #[test]
    fn every_section_has_a_row_for_every_field_and_the_three_cover_the_form() {
        let dir = std::path::Path::new(".");
        let keys = all_section_keys(dir, "custom-1");
        for slot in SLOTS {
            assert!(
                keys.contains(&slot_key(slot).to_string()),
                "no section has a row for the {} slot",
                slot.name()
            );
        }
        for key in ["regex", "case", "slot", "name", "file", "matchers"] {
            assert!(keys.contains(&key.to_string()), "no row for `{key}`");
        }
    }

    #[test]
    fn the_general_section_carries_the_identity_and_the_rules_the_switches() {
        let dir = std::path::Path::new(".");
        let mut general = Draft::open(dir, "custom-1");
        general.set_section(Section::General);
        let keys: Vec<String> = general
            .panel()
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Input { key, .. } | ModalRow::Choice { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(keys, vec!["slot", "name", "file"]);
        general.set_section(Section::Rules);
        let keys: Vec<String> = general
            .panel()
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Input { key, .. } | ModalRow::Choice { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(keys, vec!["matchers", "regex", "case"]);
    }

    #[test]
    fn the_colours_section_carries_the_eight_lists_and_the_selector_first() {
        let panel = {
            let mut draft = Draft::open(std::path::Path::new("."), "custom-1");
            draft.set_section(Section::Colours);
            draft.panel()
        };
        assert!(
            matches!(&panel.rows[0], ModalRow::Select { key, .. } if key == SECTION_KEY),
            "the selector stands first: {panel:?}"
        );
        let keys: Vec<String> = panel
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Input { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            SLOTS
                .iter()
                .map(|s| slot_key(*s).to_string())
                .collect::<Vec<_>>(),
            "the Colours section draws the eight word lists in order"
        );
    }

    #[test]
    fn a_draft_keeps_what_the_other_sections_hold_across_a_switch() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut draft = Draft::open(dir.path(), "custom-1");
        // What the person typed on the Colours section…
        draft.merge(&[("red".to_string(), "error,failed".to_string())]);
        // …a switch to General…
        draft.set_section(Section::General);
        assert!(
            !draft
                .panel()
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::Input { key, .. } if key == "red")),
            "General does not draw the colour rows"
        );
        // …and back: the value is still there, drawn again.
        draft.set_section(Section::Colours);
        let red = draft.panel().rows.iter().find_map(|r| match r {
            ModalRow::Input { key, field, .. } if key == "red" => Some(field.value().to_string()),
            _ => None,
        });
        assert_eq!(red.as_deref(), Some("error,failed"));
        assert_eq!(draft.value("red"), "error,failed");
    }

    #[test]
    fn there_are_exactly_five_buttons() {
        let panel = editor(Path::new("."), "custom-1");
        let buttons = panel.rows.iter().find_map(|r| match r {
            ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
            _ => None,
        });
        let buttons = buttons.expect("the panel has a button row");
        let keys: Vec<&str> = buttons.iter().map(|b| b.key.as_str()).collect();
        assert_eq!(
            keys,
            vec!["cancel", "samples", "import", "export", "save"],
            "the five buttons, in the foot's order — the secondary \
             actions first (the caller's order; the painter puts the primary first)"
        );
        assert_eq!(
            buttons
                .iter()
                .find(|b| b.key == "cancel")
                .map(|b| b.label.clone()),
            Some("Cancel".to_string())
        );
    }

    #[test]
    fn the_values_come_back_as_a_definition() {
        let mut def = SyntaxDef::new("My logs");
        def.add(Slot::Red, "error");
        def.add(Slot::Green, "ok");
        def.regex = true;
        def.case_sensitive = true;
        let back = definition_from(&values(&def)).expect("the values are a definition");
        assert_eq!(back.name, "My logs");
        assert_eq!(back.slots[Slot::Red.index()], vec!["error".to_string()]);
        assert_eq!(back.slots[Slot::Green.index()], vec!["ok".to_string()]);
        assert!(back.regex);
        assert!(back.case_sensitive);
    }

    #[test]
    fn a_definition_with_no_name_is_refused() {
        let v = vec![("name".to_string(), "  ".to_string())];
        let err = definition_from(&v)
            .expect_err("a definition has no name")
            .to_string();
        assert!(err.contains("name"), "{err}");
    }

    #[test]
    fn the_samples_fill_the_empty_slots_and_only_those() {
        let mut def = SyntaxDef::new("Mine");
        def.add(Slot::Red, "mine");
        let filled = fill_with_samples(&mut def);
        assert_eq!(
            filled, 6,
            "every slot with a sample but the one that was filled — there are seven samples and \
             one of them was already there"
        );
        assert_eq!(def.slots[Slot::Red.index()], vec!["mine".to_string()]);
        assert_eq!(
            def.slots[Slot::Green.index()],
            vec!["ok".to_string(), "success".to_string()]
        );
        assert!(
            def.slots[Slot::Blinking.index()].is_empty(),
            "the blinking slot has no sample — there is nothing to blink"
        );
    }

    #[test]
    fn a_file_comes_back_as_the_panels_values() {
        let mut def = SyntaxDef::new("From a file");
        def.add(Slot::Yellow, "warning");
        let text = presets::write_msyn(&def).expect("it writes");
        let values = from_file(&text).expect("it reads");
        let back = definition_from(&values).expect("the values are a definition");
        assert_eq!(back.name, "From a file");
        assert_eq!(
            back.slots[Slot::Yellow.index()],
            vec!["warning".to_string()]
        );
    }
}
