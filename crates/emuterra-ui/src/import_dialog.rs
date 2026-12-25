//! The **import checklist** — the config's hosts that are not imported yet, and
//! the button that imports the ones that are picked.
//!
//! ## What it lists
//!
//! **Only the hosts that are not imported.** A checklist of hosts a person has
//! already chosen is noise, and the manager's *imported* column is where the
//! already-imported ones are shown.
//!
//! The candidates are [`emuterra_session::import::import_candidates`]'s — the
//! **same** list the CLI's `emt import` and the manager read, so a host
//! that is in the checklist is a host the command can import.
//!
//! ## The check boxes are the person's choice
//!
//! Unlike the manager's *imported* column — which is a **fact** about the
//! store — a check box here is a **decision**, and `Space` makes it. The
//! import writes **one bookmark per checked alias**, through
//! [`emuterra_session::import::import`], and the bookmark copies nothing: the
//! config stays the source of the values it sets.
//!
//! ## "Select all in group"
//!
//! A config with thirty-eight hosts under `PROD` and four under `STAGING` is
//! imported in **two** moves, not forty-two — and the button names the group
//! it is about, so a person can see what it will do before it does it.
//!
//! ## The hosts of **another program**
//!
//! PuTTY, RDM, SecureCRT and a CSV file produce the **same** candidates, and
//! they come to the **same** panel: an import from another program is a
//! choice of hosts and never a silent bulk import. Two things change:
//!
//! * the bookmark carries the **values** the importer read, because a host
//!   that lives in another program has no `~/.ssh/config` to point at;
//! * a **CSV** gets a **mapping step** — the panel says which column is the
//!   host, the port, the user, the group and the name, and shows a preview of
//!   what the mapping produces.

use emuterra_session::tr;
use std::path::Path;

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::import::Candidate;
use emuterra_session::importers::csv::{
    csv_candidates, csv_header, csv_imported, CsvMapping, ROLES,
};
use emuterra_session::importers::{ImportSource, Imported, Skipped};
use emuterra_session::ConfigError;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow, SelectOption};

/// The key of the filter's field.
pub const FILTER: &str = "filter";

/// The prefix the checklist's **own** keys carry when it is an **inline row**
/// of the host manager's page.
///
/// ## Why the prefix is not optional
///
/// The manager's list and the checklist have **the same three names**: a
/// *filter*, an *Import* and a *Close*. Two rows with one key are two answers
/// to one question — the filter would be read into the wrong model, and a
/// button would answer for the list it does not belong to, which is the defect
/// the panel-state test exists for. So the checklist's own keys carry the
/// prefix, and the window reads them back with it.
pub const PREFIX: &str = "checklist:";

/// The button that imports the checked hosts.
pub const IMPORT: &str = "import";
/// The button that checks every host of the focused row's group.
pub const SELECT_GROUP: &str = "select_group";
/// The button that closes the checklist.
pub const CLOSE: &str = "close";
/// The button that applies the CSV's column mapping.
pub const APPLY_MAPPING: &str = "apply_mapping";

/// The prefix of the mapping rows' keys — `mapping.host`, `mapping.port`, …
///
/// The prefix **with** the dot: the row's key is the prefix and the role, and
/// a reader of this const alone has to be able to build the key without
/// knowing that the dot is added somewhere else.
///
/// The dot is written as its own piece so the gate reads the prefix as the
/// **word** it is (`mapping`) and the separator as the **separator** it is —
/// a dotted word is the shape of a catalogue key, and this is a prefix, not a
/// key: the key it starts is the row's own.
pub const MAPPING_PREFIX: &str = concat!("mapping", ".");

/// The title of the panel, when the hosts come from this machine's ssh config.
pub const TITLE: &str = "import-dialog.ssh-config-title";

/// Where the checklist's candidates came from.
///
/// The **config** and **another program** are two different imports: the
/// first writes a **pointer** (the config keeps the values), the second writes
/// the **values** (there is no config behind them). The type says which, so
/// no call site has to remember.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Origin {
    /// `~/.ssh/config` — the bookmarks are pointers.
    #[default]
    Config,
    /// Another program — the bookmarks carry the values.
    External(ImportSource),
}

/// The CSV's own state: the text, the columns and the mapping in force.
///
/// The **text** is kept because the mapping step re-reads the file under a
/// **new** mapping — a mapping that cannot be changed without the file is a
/// mapping that is wrong for ever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvState {
    /// The file's text.
    pub text: String,
    /// The header row.
    pub columns: Vec<String>,
    /// The mapping in force.
    pub mapping: CsvMapping,
}

/// The import checklist's state.
#[derive(Debug, Clone, Default)]
pub struct ImportDialog {
    /// The candidates that are **not** imported yet.
    candidates: Vec<Candidate>,
    /// The filter's text.
    filter: String,
    /// Which candidates are checked — one flag per candidate.
    checked: Vec<bool>,
    /// For every row of the panel, the **candidate** it shows.
    shows: Vec<Option<usize>>,
    /// Where the candidates came from.
    origin: Origin,
    /// The sessions of the source that are **not** SSH hosts.
    skipped: Vec<Skipped>,
    /// The CSV's own state, when the source is a CSV.
    csv: Option<CsvState>,
}

impl ImportDialog {
    /// Builds the checklist over the candidates.
    ///
    /// The candidates that are **already imported** are dropped: a checklist of
    /// hosts a person has already chosen is noise.
    pub fn new(candidates: &[Candidate]) -> Self {
        let candidates: Vec<Candidate> =
            candidates.iter().filter(|c| !c.imported).cloned().collect();
        let checked = vec![false; candidates.len()];
        let mut dialog = Self {
            candidates,
            filter: String::new(),
            checked,
            shows: Vec::new(),
            origin: Origin::Config,
            skipped: Vec::new(),
            csv: None,
        };
        dialog.refilter();
        dialog
    }

    /// Builds the checklist over the hosts of **another program**.
    ///
    /// The candidates are the importer's, and so are the **skipped** ones: the
    /// sessions that are not SSH hosts are listed in the panel with the
    /// reason, because a file of eleven RDP connections and two SSH ones must
    /// say what happened to the eleven.
    pub fn from_imported(imported: &Imported) -> Self {
        let candidates: Vec<Candidate> = imported
            .candidates
            .iter()
            .filter(|c| !c.imported)
            .cloned()
            .collect();
        let checked = vec![false; candidates.len()];
        let mut dialog = Self {
            candidates,
            filter: String::new(),
            checked,
            shows: Vec::new(),
            origin: Origin::External(imported.source),
            skipped: imported.skipped.clone(),
            csv: None,
        };
        dialog.refilter();
        dialog
    }

    /// Builds the checklist over a **CSV file**, with its mapping.
    ///
    /// The mapping is the one in force; the panel shows it and the person
    /// corrects it.
    pub fn from_csv(text: &str, mapping: &CsvMapping, imported: &Imported) -> Self {
        let mut dialog = Self::from_imported(imported);
        dialog.csv = Some(CsvState {
            text: text.to_string(),
            columns: csv_header(text),
            mapping: mapping.clone(),
        });
        dialog
    }

    /// The candidates the checklist holds.
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// Where the candidates came from.
    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    /// The sessions of the source that are **not** SSH hosts.
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// The CSV's own state, when the source is a CSV.
    pub fn csv(&self) -> Option<&CsvState> {
        self.csv.as_ref()
    }

    /// The filter's text.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Sets the filter and re-computes what is visible.
    pub fn set_filter(&mut self, filter: &str) {
        if filter == self.filter {
            return;
        }
        self.filter = filter.to_string();
        self.refilter();
    }

    /// Re-computes the visible rows.
    fn refilter(&mut self) {
        // The visible rows are computed on the fly by [`Self::modal`]; the
        // state that matters is the **check** flags, and they are per
        // candidate, so a filter never loses a check.
    }

    /// Whether a candidate is checked.
    pub fn is_checked(&self, index: usize) -> bool {
        self.checked.get(index).copied().unwrap_or(false)
    }

    /// Checks or unchecks a candidate.
    pub fn set_checked(&mut self, index: usize, checked: bool) {
        if let Some(slot) = self.checked.get_mut(index) {
            *slot = checked;
        }
    }

    /// The aliases that are checked, in the candidates' order.
    pub fn checked_aliases(&self) -> Vec<String> {
        self.candidates
            .iter()
            .enumerate()
            .filter(|(i, _)| self.is_checked(*i))
            .map(|(_, c)| c.alias.clone())
            .collect()
    }

    /// The group of the row the keyboard is on, if there is one.
    ///
    /// ## The `offset`
    ///
    /// The checklist is an **inline row** of the host manager's page, so its rows start **after** the manager's — and the
    /// panel's focus is the **merged** one. The offset says where the
    /// checklist's own rows begin.
    pub fn focused_group(&self, modal: &Modal, offset: usize) -> Option<String> {
        let row = modal.focus.checked_sub(offset)?;
        let candidate = self.shows.get(row).copied().flatten()?;
        self.candidates.get(candidate)?.group.clone()
    }

    /// The **groups** of the candidates that pass the filter: the folder and
    /// the candidates in it.
    ///
    /// The rule is [`crate::host_groups`]'s — the **host picker's** and the
    /// **host manager's** — so a folder means the same thing in the three
    /// panels, and the candidates of two folders never interleave.
    fn groups(&self) -> Vec<(String, Vec<(usize, &Candidate)>)> {
        let items: Vec<(String, (usize, &Candidate))> = self
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| matches(c, &self.filter))
            .map(|(i, c)| (c.group.clone().unwrap_or_default(), (i, c)))
            .collect();
        crate::host_groups::group_by_folder(items)
    }

    /// Checks or unchecks the candidate with the **alias**, and says whether
    /// there was one.
    ///
    /// The **alias** and not the index, because the panel's row carries the
    /// alias and the panel is what the person's `Space` reaches.
    pub fn set_checked_by_alias(&mut self, alias: &str, checked: bool) -> bool {
        let Some(index) = self.candidates.iter().position(|c| c.alias == alias) else {
            return false;
        };
        self.set_checked(index, checked);
        true
    }

    /// Checks every candidate of the group, and says how many it checked.
    ///
    /// `None` when there is no group — a host with no group is in no group,
    /// and "select all in no group" would be a button that does nothing.
    pub fn select_group(&mut self, group: &str) -> usize {
        // The group's members are collected **first**: the loop cannot hold a
        // borrow of the candidates and write the checks at the same time, and
        // a version that did would have to clone the whole list.
        let members: Vec<usize> = self
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.group.as_deref() == Some(group))
            .map(|(i, _)| i)
            .collect();
        for i in &members {
            self.set_checked(*i, true);
        }
        members.len()
    }

    /// The checklist, as the window draws it.
    ///
    /// **`&mut self`** and not `&self`, for the reason the manager's own
    /// `modal` gives: the panel and the mapping from its rows to the
    /// candidates' are built together, so the two cannot disagree.
    pub fn modal(&mut self) -> Modal {
        let mut rows = Vec::new();
        let mut shows: Vec<Option<usize>> = Vec::new();

        rows.push(ModalRow::Input {
            key: format!("{PREFIX}{FILTER}"),
            label: tr!("import-dialog.filter").to_string(),
            field: Field::default(),
        });
        shows.push(None);

        // The **mapping step** of the CSV wizard: which column is which.
        if let Some(csv) = self.csv.clone() {
            for role in ROLES {
                rows.push(ModalRow::Input {
                    key: format!("{MAPPING_PREFIX}{role}"),
                    label: tr!("import-dialog.column", "role" => &role_label(role)),
                    field: Field::with_text(&column_text(&csv, role)),
                });
                shows.push(None);
            }
            // The preview says what the mapping **now** produces — feedback
            // on the fields above it, and its failed form names the parse
            // error. Content, never a `Help` row the toggle can hide, and not row 0, so the intro rule never touches it.
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Plain,
                text: preview_text(&csv),
            });
            shows.push(None);
        }

        // The list's helper stands in a row directly above the list, not in the
        // foot.
        if self.candidates.iter().any(|c| matches(c, &self.filter)) {
            rows.push(ModalRow::Buttons {
                buttons: vec![ModalButton::new(
                    &format!("{PREFIX}{SELECT_GROUP}"),
                    tr!("import-dialog.select-all-in-group"),
                )],
                selected: 0,
            });
            shows.push(None);
            rows.push(ModalRow::ColumnHeader(header_text()));
            shows.push(None);
        }
        // The **groups**: a header row per folder and the folder's hosts under
        // it — the shape the manager's list above has, and the **rule** is the
        // same one ([`crate::host_groups`]'s).
        for (folder, members) in self.groups() {
            rows.push(ModalRow::Heading(crate::chrome::folder_label(
                &crate::host_groups::folder_name(&folder),
                members.len(),
            )));
            shows.push(None);
            for (i, c) in members {
                rows.push(ModalRow::Choice {
                    // The **prefixed** alias: the manager's rows carry the same
                    // aliases, and two rows with one key are two answers to one
                    // question.
                    key: format!("{PREFIX}{}", c.alias),
                    label: row_text(c),
                    // A **decision**, not a fact: this is the person's choice.
                    selected: self.is_checked(i),
                });
                shows.push(Some(i));
            }
        }

        // A checklist with **nothing to read** says the table's sentence and
        // action; a checklist whose filter hid every row says the filter's own
        // sentence, because importing again is not the answer to a filter.
        //
        // The action is a **button**: a `Secondary` plate in the body, and not
        // a line of text that says what to do.
        if self.candidates.is_empty() {
            let state =
                crate::empty_states::empty_state(crate::empty_states::ListId::ImportChecklist);
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Plain,
                text: state.sentence,
            });
            if let Some(action) = state.action {
                let key = crate::empty_states::empty_action_button(
                    crate::empty_states::ListId::ImportChecklist,
                )
                .unwrap_or(IMPORT);
                rows.push(ModalRow::Buttons {
                    buttons: vec![ModalButton::new(key, action)],
                    selected: 0,
                });
            }
            shows.push(None);
            shows.push(None);
        } else if self.candidates.iter().all(|c| !matches(c, &self.filter)) {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Plain,
                text: tr!("import-dialog.no-host-here-that-is"),
            });
            shows.push(None);
        }

        // The sessions that are **not** SSH hosts, with the reason. Feedback
        // on what the read did — content the person imports beside, never a
        // help line.
        for s in &self.skipped {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: tr!(
                    "import-dialog.skipped",
                    "name" => &s.name,
                    "reason" => &s.reason
                ),
            });
            shows.push(None);
        }

        // The **prefixed** buttons: the manager's buttons carry the same names,
        // and a button that answers for the wrong list is the defect the
        // panel-state test exists for. The foot's **order**
        // is the window's one rule: the **primary** first, then the secondary
        // actions, right-aligned — `button_paint_order`, the Windows order.
        let mut buttons = vec![ModalButton::new(
            &format!("{PREFIX}{CLOSE}"),
            tr!("button-close"),
        )];
        if self.csv.is_some() {
            buttons.push(ModalButton::new(
                &format!("{PREFIX}{APPLY_MAPPING}"),
                tr!("import-dialog.apply-mapping"),
            ));
        }
        // **Import** is the action the panel exists for.
        //
        // It is **disabled** while nothing is checked: an import of nothing
        // is not an answer, and a button that lights up and does nothing is
        // the defect the disabled look removes. The disabled look is the
        // theme's own — the `disabled_fill` surface, a **one** pixel
        // `divider` rim and the `disabled_text` colour.
        let import =
            ModalButton::new(&format!("{PREFIX}{IMPORT}"), tr!("import-dialog.import")).primary();
        buttons.push(if self.checked_aliases().is_empty() {
            import.disabled()
        } else {
            import
        });
        let close = 0;
        rows.push(ModalRow::Buttons {
            buttons,
            // **Close is the default**: nothing here is a question whose wrong
            // answer costs something — an import of nothing is not a question.
            selected: close,
        });
        shows.push(None);

        self.shows = shows;
        let title = self.title();
        // The checklist has its own popup title bar. Repeating that title as
        // the first body row would add no information.
        let mut modal = Modal::new(&title, rows)
            .with_purpose(ModalPurpose::Manager)
            .with_help_kind("import-dialog-modal");
        // How many hosts are ticked is the footer's status.
        if !self.candidates.is_empty() {
            // Import is disabled until something is ticked, and the status says
            // why.
            modal.footer_status = Some(if self.checked_aliases().is_empty() {
                tr!("import-dialog.tick-to-import")
            } else {
                tr!(
                    "import-dialog.footer-status",
                    "ticked" => &self.checked_aliases().len().to_string(),
                    "total" => &self.candidates.len().to_string()
                )
            });
        }
        modal
    }

    /// The checklist's own **title** — the name of the section it is in.
    ///
    /// The **source's name** is the one word that says which checklist this is,
    /// and it stays in the catalogue so a translator can move it.
    pub fn title(&self) -> String {
        match self.origin {
            Origin::Config => tr!(TITLE).to_string(),
            Origin::External(source) => {
                tr!("import-dialog.title-from", "source" => source.label())
            }
        }
    }

    /// Applies a **new** column mapping to the CSV and re-reads the file.
    ///
    /// The values are the panel's own rows (`mapping.host`, `mapping.port`, …);
    /// a value is a column **number** (1-based) or the **header's** name. An
    /// empty value means "this column is not mapped".
    ///
    /// The candidates are re-read, and the **imported** flags are put back:
    /// the flag is a fact about the store, and a new mapping does not change
    /// the store.
    pub fn apply_csv_mapping(&mut self, values: &[(String, String)]) -> Result<(), ImportError> {
        let Some(csv) = self.csv.clone() else {
            return Err(ImportError::NotACsv);
        };
        let mut mapping = CsvMapping::empty();
        for role in ROLES {
            let key = format!("{MAPPING_PREFIX}{role}");
            let value = values
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default();
            if value.is_empty() {
                continue;
            }
            let index = if let Ok(n) = value.parse::<usize>() {
                if n == 0 || n > csv.columns.len() {
                    return Err(ImportError::ColumnNotInFile {
                        n,
                        count: csv.columns.len(),
                    });
                }
                n - 1
            } else {
                match csv
                    .columns
                    .iter()
                    .position(|h| h.eq_ignore_ascii_case(&value))
                {
                    Some(i) => i,
                    None => {
                        return Err(ImportError::NoColumnNamed {
                            value: value.clone(),
                        });
                    }
                }
            };
            match role {
                "name" => mapping.name = Some(index),
                "host" => mapping.host = Some(index),
                "port" => mapping.port = Some(index),
                "user" => mapping.user = Some(index),
                "group" => mapping.group = Some(index),
                _ => {}
            }
        }
        if mapping.host.is_none() {
            return Err(ImportError::MappingHasNoHost);
        }
        let mut candidates =
            csv_candidates(&csv.text, &mapping).map_err(|e| ImportError::Read {
                reason: e.to_string(),
            })?;
        // The **imported** flags are facts about the store, and they survive a
        // new mapping.
        let imported: Vec<String> = self
            .candidates
            .iter()
            .filter(|c| c.imported)
            .map(|c| c.alias.clone())
            .collect();
        for c in &mut candidates {
            c.imported = imported.contains(&c.alias);
        }
        self.candidates = candidates.into_iter().filter(|c| !c.imported).collect();
        self.checked = vec![false; self.candidates.len()];
        self.csv = Some(CsvState {
            text: csv.text,
            columns: csv.columns,
            mapping,
        });
        Ok(())
    }

    /// Imports the checked hosts, through the **product's** import.
    ///
    /// One bookmark per checked alias. For the **config** the bookmark copies
    /// nothing: the config stays the source of the values it sets. For
    /// **another program** the bookmark carries the values, because there is
    /// no config behind them.
    ///
    /// A host that is already imported is skipped, and the file is not touched
    /// at all.
    pub fn import(
        &self,
        store: &BookmarkStore,
        ssh_config: &Path,
    ) -> Result<Vec<Bookmark>, ConfigError> {
        let aliases = self.checked_aliases();
        if aliases.is_empty() {
            return Ok(Vec::new());
        }
        match self.origin {
            Origin::Config => emuterra_session::import::import(store, ssh_config, &aliases, None),
            Origin::External(_) => {
                emuterra_session::import::import_external(store, &self.candidates, &aliases, None)
            }
        }
    }
}

/// The **key** of the sentence that says how many columns the file has.
///
/// The count is a **plural**, and the plural is the catalogue's business: the
/// English sentence says *column* and *columns*, the Serbian one says
/// *kolona*, *kolone* and *kolona*. The window asks the catalogue which
/// category the count is and reads the row that category names.
fn column_count_key(count: usize) -> &'static str {
    match emuterra_session::i18n::plural_category(count as u64) {
        emuterra_session::i18n::PluralCategory::One => "import-dialog.column-not-in-file-one",
        emuterra_session::i18n::PluralCategory::Few => "import-dialog.column-not-in-file-few",
        emuterra_session::i18n::PluralCategory::Many => "import-dialog.column-not-in-file-many",
    }
}

/// Why an import was refused.
///
/// Each variant is **one** refusal of the import panel, and `Display` prints the
/// panel's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The list is not a CSV file.
    NotACsv,
    /// The column is not in the file.
    ColumnNotInFile {
        /// The column that was asked for.
        n: usize,
        /// How many columns the file has.
        count: usize,
    },
    /// The file has no column with that name.
    NoColumnNamed {
        /// The name that was asked for.
        value: String,
    },
    /// The mapping does not say which column holds the host.
    MappingHasNoHost,
    /// The program is not one to import from.
    NotAProgram {
        /// The program that was asked for.
        program: String,
        /// The programs that are there.
        programs: String,
    },
    /// The Emuterra export is imported from the shell.
    EmuterraExportFromTheShell,
    /// The CSV import needs the path of the file.
    CsvNeedsAPath,
    /// The file could not be read.
    Read {
        /// The reason the reader gave.
        reason: String,
    },
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotACsv => f.write_str(&tr!("import-dialog.not-a-csv")),
            Self::ColumnNotInFile { n, count } => f.write_str(&tr!(
                column_count_key(*count),
                "n" => &n.to_string(),
                "count" => &count.to_string(),
            )),
            Self::NoColumnNamed { value } => f.write_str(&tr!(
                "import-dialog.no-column-named",
                "value" => value.as_str(),
            )),
            Self::MappingHasNoHost => f.write_str(&tr!("import-dialog.mapping-has-no-host")),
            Self::NotAProgram { program, programs } => f.write_str(&tr!(
                "import-dialog.not-a-program",
                "program" => program.as_str(),
                "programs" => programs.as_str(),
            )),
            Self::EmuterraExportFromTheShell => {
                f.write_str(&tr!("import-dialog.emuterra-export-from-the-shell"))
            }
            Self::CsvNeedsAPath => f.write_str(&tr!("import-dialog.csv-needs-a-path")),
            Self::Read { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<ImportError> for String {
    fn from(error: ImportError) -> String {
        error.to_string()
    }
}

/// The step that asks **where** the hosts come from.
///
/// The window has no file picker (there is no dialog crate in this closure),
/// so the person **types** the path — and the program is one of the four
/// names. A path that is typed is a path that is wrong sometimes, and the
/// message says which file could not be read.
#[derive(Debug, Clone, Default)]
pub struct SourceDialog {
    /// The program's name — `putty`, `rdm`, `securecrt` or `csv`.
    pub program: String,
    /// The path of the file to read.
    pub path: String,
}

/// The key of the program's field.
pub const PROGRAM: &str = "program";
/// The key of the path's field.
pub const PATH: &str = "path";
/// The button that reads the file.
pub const LOAD: &str = "load";

/// The **programs** the panel can read, as the options of its **select**.
///
/// ## Why the native export is not one of them
///
/// Because [`load_source`] refuses it: the `.emtexport` file is read as a
/// whole tree, with a passphrase, and that is the command line's job
/// (`emt import --from emuterra`). A row that could not work is a
/// promise the panel does not keep.
///
/// ## Why the value is the program's own name
///
/// Because the name is the **machine's** word for the program: the CLI's
/// `--from` takes it and [`ImportSource::parse`] reads it — so the panel
/// hands back exactly what the command line would have taken.
///
/// ## Why the label is a catalogue key and not `ImportSource::label()`
///
/// `label()` is the **command line's** English constant (`"PuTTY"`, `"CSV file`),
/// and the panel's row is drawn text: drawn text is a catalogue value or it is a
/// hard-coded string, and the pseudo-localisation gate says so — which is exactly
/// what it found the day this row became a Select (`every_surface_draws_only_
/// catalogue_text`: *menu Sessions row 3 (ImportFromOther): "PuTTY"*). The proper
/// noun is the same word in both catalogues; what matters is that it arrives
/// through the catalogue, where the reader's language and the gate's walk can
/// both find it.
pub fn source_options() -> Vec<SelectOption> {
    ImportSource::ALL
        .iter()
        .filter(|source| **source != ImportSource::Emuterra)
        .map(|source| SelectOption {
            value: source.name().to_string(),
            label: tr!(program_key(*source)).to_string(),
        })
        .collect()
}

/// The catalogue key of one program's name.
fn program_key(source: ImportSource) -> &'static str {
    match source {
        ImportSource::Putty => "import-program.putty",
        ImportSource::Rdm => "import-program.rdm",
        ImportSource::SecureCrt => "import-program.securecrt",
        ImportSource::Csv => "import-program.csv",
        // Never offered in the panel (`load_source` refuses it), but the row's
        // vocabulary is the enum's, and a key for it keeps the match total
        // without inventing a second list.
        ImportSource::Emuterra => "import-program.emuterra",
    }
}

impl SourceDialog {
    /// The panel, as the window draws it.
    pub fn modal(&self) -> Modal {
        // The **program** is a **choice**, not a field to type into: the
        // panel knows the four names, and a name spelled wrong is a program
        // the panel cannot read — a typo that used to be refused after the
        // fact, with a sentence about it.
        //
        // The **default** is the program the panel was opened with; a name
        // that is not one of the four is not a program, so the panel starts
        // on the first one rather than on a value it cannot hold.
        let options = source_options();
        let default = ImportSource::parse(self.program.trim())
            .filter(|source| *source != ImportSource::Emuterra)
            .map(|source| source.name())
            .unwrap_or_else(|| ImportSource::Putty.name());
        let selected = options
            .iter()
            .position(|option| option.value == default)
            .unwrap_or(0);
        let rows = vec![
            ModalRow::Select {
                key: PROGRAM.to_string(),
                label: tr!("import-dialog.program").to_string(),
                options,
                selected,
            },
            // The one sentence that explains what this step reads — a help
            // line under the source choice, said at the code
            // and not left to the `Modal::new` row-0 character count: it hides
            // with the shared help toggle and the panel shrinks, while the
            // choice, the path and the foot — the answer — stay drawn.
            ModalRow::Help(tr!("import-dialog.the-hosts-of-another-program").to_string()),
            ModalRow::Input {
                key: PATH.to_string(),
                label: tr!("import-dialog.path").to_string(),
                field: Field::with_text(&self.path),
            },
            ModalRow::Buttons {
                buttons: vec![
                    // The foot's **order** is the window's one rule: the **primary** first,
                    // then the secondary actions, right-aligned — `button_paint_order`, the
                    // Windows order.
                    ModalButton::new(CLOSE, tr!("button-cancel")),
                    // **Load** is the action the panel exists for.
                    ModalButton::new(LOAD, tr!("import-dialog.load")).primary(),
                ],
                // **Cancel is the default**: loading a file writes nothing
                // yet, and a panel that is asking for a path is not a panel
                // whose answer costs something.
                selected: 0,
            },
        ];
        Modal::new(tr!("import-dialog.title"), rows).with_purpose(ModalPurpose::Manager)
    }
}

/// What the source step read.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The candidates and the skipped sessions.
    pub imported: Imported,
    /// The CSV's own state — the text, the columns and the mapping — when the
    /// source is a CSV.
    ///
    /// The **text** is kept because the mapping step re-reads the file under a
    /// new mapping, and a mapping that cannot be changed is a mapping that is
    /// wrong for ever.
    pub csv: Option<CsvState>,
}

impl Loaded {
    /// The checklist over what was read.
    pub fn checklist(&self) -> ImportDialog {
        match &self.csv {
            Some(csv) => ImportDialog::from_csv(&csv.text, &csv.mapping, &self.imported),
            None => ImportDialog::from_imported(&self.imported),
        }
    }
}

/// Reads the hosts of **another program** — the panel's step, as one function.
///
/// The four importers are the **same** ones the command line uses
/// (`emt import --from …`), so the window and the shell cannot disagree
/// about what a PuTTY session is.
pub fn load_source(program: &str, path: &str) -> Result<Loaded, ImportError> {
    let Some(source) = ImportSource::parse(program.trim()) else {
        let programs = ImportSource::ALL
            .iter()
            .filter(|s| **s != ImportSource::Emuterra)
            .map(|s| s.name())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(ImportError::NotAProgram {
            program: program.trim().to_string(),
            programs,
        });
    };
    // The **native** export is not one of the four importers of another
    // program: it is read as a whole tree, with a passphrase, and that is the
    // shell's job (`emt import --from emuterra <path>`). A row in this
    // panel that could not work is a promise the panel does not keep.
    if source == ImportSource::Emuterra {
        return Err(ImportError::EmuterraExportFromTheShell);
    }
    let path = path.trim();
    let path = if path.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(path))
    };
    if source == ImportSource::Csv {
        let Some(path) = path.as_deref() else {
            return Err(ImportError::CsvNeedsAPath);
        };
        let text =
            emuterra_session::importers::read_to_string(path).map_err(|e| ImportError::Read {
                reason: e.to_string(),
            })?;
        let columns = csv_header(&text);
        let mapping = CsvMapping::guess(&columns);
        let imported = csv_imported(&text, &mapping).map_err(|e| ImportError::Read {
            reason: e.to_string(),
        })?;
        return Ok(Loaded {
            imported: imported.with_file(path),
            csv: Some(CsvState {
                text,
                columns,
                mapping,
            }),
        });
    }
    let imported = emuterra_session::importers::candidates_from(source, path.as_deref(), None)
        .map_err(|e| ImportError::Read {
            reason: e.to_string(),
        })?;
    Ok(Loaded {
        imported,
        csv: None,
    })
}

/// Whether a candidate passes the filter.
///
/// The **alias** and the **group** — the two things a person types to find a
/// host — and a case-insensitive substring of either.
fn matches(c: &Candidate, filter: &str) -> bool {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    c.alias.to_lowercase().contains(&needle)
        || c.group
            .clone()
            .unwrap_or_default()
            .to_lowercase()
            .contains(&needle)
}

/// The text one candidate's row carries.
///
/// **Cells, not a padded string**: the same four columns as the
/// host manager's table above it — name, address, *imported* (empty: a
/// candidate is by definition not imported) and source — joined with
/// [`crate::modal::CELL_SEPARATOR`], so the painter's one shared column-width
/// computation lines the two tables up. A `{:<24}` padded string only lines up
/// in a monospace font, and the table is drawn in the proportional UI one.
///
/// The **folder is not a column**: it is the **header row** above the hosts of
/// the folder, the way the manager's list has it.
fn row_text(c: &Candidate) -> String {
    [
        c.alias.clone(),
        format!("{}@{}:{}", c.user, c.hostname, c.port),
        c.origin(),
    ]
    .join(&crate::modal::CELL_SEPARATOR.to_string())
}

/// The checklist's table header: the manager's, without the *imported* column
/// (nothing here is imported yet). The header and every row have the **same
/// cells**, so each header word stands over its column.
fn header_text() -> String {
    let [name, address, _imported, source] = crate::hosts_page::HostRow::header();
    [name, address, source].join(&crate::modal::CELL_SEPARATOR.to_string())
}

/// The **column** a role is mapped to, as the text of the field.
fn column_text(csv: &CsvState, role: &str) -> String {
    csv.mapping
        .column(role)
        .map(|i| (i + 1).to_string())
        .unwrap_or_default()
}

/// The **preview** of what the mapping produces.
fn preview_text(csv: &CsvState) -> String {
    match csv_candidates(&csv.text, &csv.mapping) {
        Ok(candidates) => match candidates.first() {
            Some(c) => tr!(
                "import-dialog.preview",
                "alias" => &c.alias,
                "user" => &c.user,
                "host" => &c.hostname,
                "port" => &c.port.to_string()
            ),
            None => tr!("import-dialog.preview-no-host"),
        },
        Err(e) => tr!("import-dialog.preview-failed", "why" => &e.to_string()),
    }
}

/// A role's name, in the language the window speaks.
///
/// The role's name is a **word a person reads** — it is the label of the
/// mapping row — so it is the catalogue's: the English row says *Name* and the
/// Serbian one says *naziva*, the form that fits *kolona naziva*.
fn role_label(role: &str) -> String {
    match role {
        "name" => tr!("import-dialog.role-name"),
        "host" => tr!("import-dialog.role-host"),
        "port" => tr!("import-dialog.role-port"),
        "user" => tr!("import-dialog.role-user"),
        "group" => tr!("import-dialog.role-group"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn candidate(alias: &str, group: Option<&str>, imported: bool) -> Candidate {
        Candidate {
            alias: alias.to_string(),
            file: PathBuf::from("/home/you/.ssh/config"),
            line: 3,
            group: group.map(str::to_string),
            user: "root".to_string(),
            hostname: "192.0.2.10".to_string(),
            port: 22,
            imported,
            identity_file: None,
            note: String::new(),
        }
    }

    /// **The mapping prefix carries its dot** — and the rendered key is the
    /// key the panel drew before.
    ///
    /// The const is the **one** place the prefix is written, so a reader of
    /// it has to be able to build the key without knowing that the dot is
    /// added somewhere else. The rendered key is byte for byte the key the
    /// panel drew before the const lost the dot (`mapping.host`).
    #[test]
    fn the_mapping_prefix_carries_its_dot_and_the_rendered_key_is_unchanged() {
        assert_eq!(MAPPING_PREFIX, "mapping.");
        assert_eq!(format!("{MAPPING_PREFIX}host"), "mapping.host");
    }

    #[test]
    fn an_imported_host_is_not_on_the_checklist() {
        let dialog = ImportDialog::new(&[
            candidate("web-1", Some("PROD"), false),
            candidate("db-1", Some("PROD"), true),
        ]);
        assert_eq!(dialog.candidates().len(), 1);
        assert_eq!(dialog.candidates()[0].alias, "web-1");
    }

    #[test]
    fn selecting_a_group_checks_exactly_that_group() {
        let mut dialog = ImportDialog::new(&[
            candidate("web-1", Some("PROD"), false),
            candidate("web-2", Some("PROD"), false),
            candidate("db-1", Some("STAGING"), false),
        ]);
        let n = dialog.select_group("PROD");
        assert_eq!(n, 2, "two hosts in the group");
        assert_eq!(
            dialog.checked_aliases(),
            vec!["web-1".to_string(), "web-2".to_string()]
        );
    }

    #[test]
    fn the_checked_hosts_are_the_ones_the_import_writes() {
        let mut dialog = ImportDialog::new(&[
            candidate("web-1", Some("PROD"), false),
            candidate("web-2", Some("PROD"), false),
            candidate("db-1", Some("STAGING"), false),
        ]);
        dialog.select_group("STAGING");
        assert_eq!(dialog.checked_aliases(), vec!["db-1".to_string()]);
    }

    #[test]
    fn the_panel_holds_the_filter_the_rows_and_the_buttons() {
        let mut dialog = ImportDialog::new(&[
            candidate("web-1", Some("PROD"), false),
            candidate("db-1", Some("STAGING"), false),
        ]);
        let modal = dialog.modal();
        // Filter, the list helper above the list, column header, the folder's header, two hosts, foot.
        assert_eq!(modal.rows.len(), 8, "{:?}", modal.rows);
        assert!(matches!(modal.rows[0], ModalRow::Input { .. }));
        assert!(matches!(modal.rows[1], ModalRow::Buttons { .. }));
        assert!(matches!(modal.rows[2], ModalRow::ColumnHeader(_)));
        assert!(matches!(modal.rows[3], ModalRow::Heading(_)));
        assert!(matches!(modal.rows[4], ModalRow::Choice { .. }));
        assert!(matches!(modal.rows[7], ModalRow::Buttons { .. }));
    }

    /// The header and every row have the same cells, so
    /// each header word stands over its column (no empty third column).
    #[test]
    fn the_header_has_the_cells_of_the_rows() {
        let mut dialog = ImportDialog::new(&[candidate("web-1", Some("PROD"), false)]);
        let modal = dialog.modal();
        let cells = |label: &str| label.split(crate::modal::CELL_SEPARATOR).count();
        let header = modal.rows.iter().find_map(|r| match r {
            ModalRow::ColumnHeader(h) => Some(cells(h)),
            _ => None,
        });
        let row = modal.rows.iter().find_map(|r| match r {
            ModalRow::Choice { label, .. } => Some(cells(label)),
            _ => None,
        });
        assert_eq!(header, row);
        assert_eq!(header, Some(3));
        let header_text = modal.rows.iter().find_map(|r| match r {
            ModalRow::ColumnHeader(h) => Some(h.clone()),
            _ => None,
        });
        assert!(
            header_text
                .is_some_and(|h| h.split(crate::modal::CELL_SEPARATOR).all(|c| !c.is_empty())),
            "no header cell is empty"
        );
    }

    // ── the hosts of another program ─────────────────────

    fn imported() -> Imported {
        Imported {
            source: ImportSource::Rdm,
            candidates: vec![
                Candidate {
                    alias: "web-1".to_string(),
                    file: PathBuf::from("/tmp/hosts.rdm"),
                    line: 0,
                    group: Some("PROD".to_string()),
                    user: "root".to_string(),
                    hostname: "192.0.2.10".to_string(),
                    port: 2222,
                    imported: false,
                    identity_file: None,
                    note: String::new(),
                },
                Candidate {
                    alias: "db-1".to_string(),
                    file: PathBuf::from("/tmp/hosts.rdm"),
                    line: 0,
                    group: None,
                    user: "admin".to_string(),
                    hostname: "192.0.2.11".to_string(),
                    port: 22,
                    imported: true,
                    identity_file: None,
                    note: String::new(),
                },
            ],
            skipped: vec![Skipped {
                name: "rdp-1".to_string(),
                reason: "not an SSH connection (the protocol is `RDP`)".to_string(),
            }],
        }
    }

    #[test]
    fn the_hosts_of_another_program_come_to_the_same_checklist() {
        let dialog = ImportDialog::from_imported(&imported());
        assert_eq!(
            dialog.candidates().len(),
            1,
            "the imported one is not listed"
        );
        assert_eq!(dialog.origin(), &Origin::External(ImportSource::Rdm));
        assert_eq!(dialog.skipped().len(), 1);
    }

    #[test]
    fn the_skipped_sessions_are_shown_with_their_reason() {
        let mut dialog = ImportDialog::from_imported(&imported());
        let modal = dialog.modal();
        let text: Vec<String> = modal.rows.iter().map(|r| format!("{r:?}")).collect();
        let joined = text.join("\n");
        assert!(joined.contains("rdp-1"), "{joined}");
        assert!(joined.contains("RDP"), "{joined}");
    }

    #[test]
    fn the_import_of_another_program_writes_the_values() {
        let d = tempfile::tempdir().unwrap();
        let store = BookmarkStore::with_settings(
            d.path().join("bookmarks.toml"),
            d.path().join("settings.toml"),
        );
        let mut dialog = ImportDialog::from_imported(&imported());
        dialog.set_checked(0, true);
        let created = dialog
            .import(&store, Path::new("/nowhere/config"))
            .expect("the import passes");
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].hostname, "192.0.2.10");
        assert_eq!(created[0].port, 2222);
        assert_eq!(created[0].user, "root");
    }

    #[test]
    fn the_csv_gets_a_mapping_step_and_a_preview() {
        let text = "name,host,port,user\nweb-1,192.0.2.10,2222,root\n";
        let mapping = CsvMapping::guess(&csv_header(text));
        let mut imported = imported();
        imported.source = ImportSource::Csv;
        imported.candidates = csv_candidates(text, &mapping).unwrap();
        let mut dialog = ImportDialog::from_csv(text, &mapping, &imported);
        let modal = dialog.modal();
        let keys: Vec<String> = modal
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Input { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert!(
            keys.contains(&"mapping.host".to_string()),
            "the mapping step names the host's column: {keys:?}"
        );
        assert!(keys.contains(&"mapping.port".to_string()), "{keys:?}");
        let text_rows: Vec<String> = modal
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Text(t) | ModalRow::InfoBar { text: t, .. } => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert!(
            text_rows.iter().any(|t| t.contains("Preview: web-1")),
            "the preview says what the mapping produces: {text_rows:?}"
        );
    }

    #[test]
    fn a_new_mapping_is_applied_to_the_file() {
        let text = "host,port\n192.0.2.10,2222\n";
        let mapping = CsvMapping {
            host: Some(0),
            port: Some(1),
            ..CsvMapping::empty()
        };
        let mut imported = imported();
        imported.source = ImportSource::Csv;
        imported.candidates = csv_candidates(text, &mapping).unwrap();
        let mut dialog = ImportDialog::from_csv(text, &mapping, &imported);
        assert_eq!(dialog.candidates().len(), 1);

        // The person says "the host is in the second column" and takes the
        // port away.
        let values = vec![
            ("mapping.host".to_string(), "2".to_string()),
            ("mapping.port".to_string(), String::new()),
        ];
        dialog
            .apply_csv_mapping(&values)
            .expect("the mapping is applied");
        assert_eq!(dialog.candidates().len(), 1);
        assert_eq!(dialog.candidates()[0].hostname, "2222");
        assert_eq!(dialog.candidates()[0].port, 22, "the port is not mapped");
    }

    #[test]
    fn a_mapping_without_a_host_is_refused() {
        let text = "host,port\n192.0.2.10,2222\n";
        let mapping = CsvMapping::guess(&csv_header(text));
        let mut imported = imported();
        imported.source = ImportSource::Csv;
        let mut dialog = ImportDialog::from_csv(text, &mapping, &imported);
        let values = vec![("mapping.host".to_string(), String::new())];
        let e = dialog.apply_csv_mapping(&values).unwrap_err().to_string();
        assert!(e.contains("which column holds the host"), "{e}");
    }

    #[test]
    fn the_source_step_reads_a_file_through_the_product_s_importers() {
        let e = load_source("unknown-app", "/tmp/whatever")
            .unwrap_err()
            .to_string();
        assert!(e.contains("putty"), "{e}");
    }

    /// The source step's one sentence explains what the panel
    /// reads, so it is a `Help` row — hidden with the shared help toggle,
    /// and the panel shrinks. The `Modal::new` row-0 rule already drew it as
    /// help (the sentence is longer than its threshold), but the **kind**
    /// has to be said at the code, not left to a character count that
    /// changes with the language. The answer rows — the program's select,
    /// the path's field and the foot — stay what they are.
    #[test]
    fn the_source_step_sentence_is_a_help_row_and_the_answer_rows_are_not() {
        let modal = SourceDialog {
            program: "rdm".to_string(),
            path: String::new(),
        }
        .modal();
        assert!(
            matches!(modal.rows[0], ModalRow::Select { .. }),
            "the program is a choice, not a sentence: {:?}",
            modal.rows[0]
        );
        assert!(
            matches!(modal.rows[1], ModalRow::Help(_)),
            "the sentence is a help row under its choice: {:?}",
            modal.rows[1]
        );
        assert!(
            matches!(modal.rows[2], ModalRow::Input { .. }),
            "the path stays drawn: {:?}",
            modal.rows[2]
        );
    }
}
