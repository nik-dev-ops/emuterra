//! The **Diagnostics page** — the SSH config's findings.
//!
//! ## What this is
//!
//! `emt validate` has always printed every problem the parser found;
//! this page is the **same list in a window**, and it is the same list
//! because both read the same collection
//! ([`emuterra_session::config_report`]) — two collectors would be two
//! answers to "what is wrong with my config", and the two would drift the
//! moment a diagnostic grew a field.
//!
//! ## What the page does
//!
//! * a **list** of the problems, one row each: `file:line` and the sentence;
//! * **activating** a row **opens the file** — the file, and not the line,
//!   because the platform's opener takes a path (`xdg-open`, `open`,
//!   `ShellExecuteW`) and an editor-specific `+42` argument is **not**
//!   guessed;
//! * *Copy location* puts `file:line` on the clipboard, so the place can be
//!   pasted into an editor that does take a line;
//! * and the **start-up note** on the status strip when the config has
//!   problems: the person finds out without opening a menu.
//!
//! ## What this module is not
//!
//! It does not open the file and it does not touch the clipboard: it decides
//! **what** should happen ([`DiagnosticsOutcome`]) and the window does it. A
//! module that launched an editor itself would be a module a test could not
//! exercise without a desktop.
//!
//! The **panel** is a **page** now. The panel's `Modal` and the rows it
//! drew are gone: the page draws the findings themselves, over the terminal
//! band, in the strip — and the terminal behind it keeps running.

use std::path::{Path, PathBuf};

use emuterra_session::config_report::{self, Finding};

use crate::clipboard::{ClipError, Clipboard};
use crate::urls::FileOpener;

/// Why the diagnostics page could not open a finding.
///
/// Each variant is **one** refusal of the page, and `Display` prints the
/// page's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticsError {
    /// There is no such finding.
    NoSuchFinding,
    /// There is no finding to open.
    NothingToOpen,
    /// The opener refused the file.
    Open {
        /// The reason the opener gave.
        reason: String,
    },
}

impl std::fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchFinding => {
                f.write_str(&emuterra_session::tr!("diagnostics-page.no-such-finding"))
            }
            Self::NothingToOpen => {
                f.write_str(&emuterra_session::tr!("diagnostics-page.nothing-to-open"))
            }
            Self::Open { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for DiagnosticsError {}

impl From<DiagnosticsError> for String {
    fn from(error: DiagnosticsError) -> String {
        error.to_string()
    }
}

/// The key of the page's **list**.
///
/// The list's own key, and the answer a list activation carries: a page with
/// two lists says which one was activated.
pub const LIST_KEY: &str = "diagnostics";

/// The key of the *Open* button.
pub const OPEN_KEY: &str = "open";

/// The key of the *Copy location* button.
pub const COPY_KEY: &str = "copy-location";

/// The key of the *Close* button.
pub const CLOSE_KEY: &str = "close";

/// What a clean config says.
///
/// **One sentence, in one place**, for the reason the panel's own empty
/// sentence is one place: a sentence that is written twice is a sentence that
/// drifts.
pub const CLEAN_SENTENCE: &str = "diagnostics-dialog.clean";

/// The title of the page.
pub const TITLE: &str = "diagnostics-dialog.title";

/// What a page answer means for this page.
///
/// The answer is **an action** and not a side effect, so that the rule "what
/// does activating a row do" is a value a test can ask about and the window is
/// the only thing that launches anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticsOutcome {
    /// Open the file of the finding with this index.
    Open(usize),
    /// Put the finding's `file:line` on the clipboard.
    CopyLocation(usize),
}

/// One row of the page: a finding's two facts.
///
/// A **projection** and not a copy: the row is built from the finding itself,
/// and the page holds no second version of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsRow {
    /// Where the problem is — `file:line`.
    pub location: String,
    /// What is wrong, in words.
    pub message: String,
}

/// The page's findings and the page's own state.
///
/// The findings are held **here** and not in a panel's rows: the rows a
/// panel drew were a **second** copy of the findings, and a copy drifts. The
/// page draws the findings themselves.
#[derive(Debug, Clone)]
pub struct DiagnosticsPage {
    findings: Vec<Finding>,
    /// The host aliases each finding belongs to, parallel to `findings`; empty when the page was built without them.
    hosts: Vec<Vec<String>>,
    /// The **chosen** finding — the index into the findings.
    selected: Option<usize>,
    /// The first visible row.
    scroll: usize,
    /// The region the keyboard is in.
    region: DiagnosticsRegion,
    /// The **renderer's** own sentence, when the window's GPU surface could not
    /// present and the CPU drew the window instead.
    ///
    /// ## Why the page carries it
    ///
    /// A fallback is a fact worth saying **once**, and the sentence stayed on
    /// the status strip for the whole session. So the window says it as a
    /// **notice** and keeps the full sentence — with the driver's own detail —
    /// here, where a person goes when they want to know what the window is
    /// doing.
    ///
    /// It is a **fact about the window** and not a problem in the config, so
    /// it is **not** a [`Finding`]: it has no file and no line, and it does not
    /// shift the findings' indices.
    renderer: Option<String>,
}

impl DiagnosticsPage {
    /// The page for these findings.
    pub fn new(findings: Vec<Finding>) -> Self {
        Self {
            findings,
            hosts: Vec::new(),
            selected: None,
            scroll: 0,
            region: DiagnosticsRegion::Rows,
            renderer: None,
        }
    }

    /// The hosts each finding belongs to (parallel to the findings): the
    /// row's sentence then names them.
    pub fn with_hosts(mut self, hosts: Vec<Vec<String>>) -> Self {
        self.hosts = hosts;
        self
    }

    /// The page for these findings, with the **renderer's** own sentence.
    ///
    /// The sentence is the window's (`software.surface-refused`), so the page,
    /// the log and the notice say the same thing.
    pub fn with_renderer(mut self, sentence: Option<String>) -> Self {
        self.renderer = sentence;
        self
    }

    /// The **renderer's** own sentence, if the window has one.
    pub fn renderer(&self) -> Option<&str> {
        self.renderer.as_deref()
    }

    /// The region the keyboard is in.
    pub fn region(&self) -> DiagnosticsRegion {
        self.region
    }

    /// Moves the keyboard to `region`.
    pub fn set_region(&mut self, region: DiagnosticsRegion) {
        self.region = region;
    }

    /// The page for the config at `path`.
    ///
    /// The collection is the shared one, so the window's page and
    /// `emt validate` cannot disagree about what is wrong.
    pub fn from_path(path: &Path) -> Self {
        let report = config_report::collect(path);
        let hosts = report.finding_hosts.clone();
        Self::new(report.findings).with_hosts(hosts)
    }

    /// The findings the page lists.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    /// The rows the page draws — the findings, projected.
    ///
    /// The **renderer's** own sentence is the **last** row, and it is not a
    /// finding: it has no file and no line, and putting it first would shift
    /// every finding's index — the indices are what *Open* and *Copy location*
    /// answer with.
    pub fn rows(&self) -> Vec<DiagnosticsRow> {
        let mut rows: Vec<DiagnosticsRow> = self
            .findings
            .iter()
            .enumerate()
            .map(|(i, finding)| DiagnosticsRow {
                location: finding.location(),
                message: match self.hosts.get(i).filter(|h| !h.is_empty()) {
                    Some(hosts) => emuterra_session::tr!(
                        "diagnostics-page.row-host",
                        "message" => &finding.message,
                        "hosts" => &hosts.join(", ")
                    ),
                    None => finding.message.clone(),
                },
            })
            .collect();
        if let Some(sentence) = self.renderer.as_deref() {
            rows.push(DiagnosticsRow {
                location: emuterra_session::tr!("diagnostics-page.renderer-row").to_string(),
                message: sentence.to_string(),
            });
        }
        rows
    }

    /// Whether the row at `index` is a **finding** — a row of the config's own
    /// problems, and not the renderer's row.
    ///
    /// The renderer's row has no file, so *Open* and *Copy location* have
    /// nothing to answer with; the window asks this before it acts on a row.
    pub fn is_finding_row(&self, index: usize) -> bool {
        index < self.findings.len()
    }

    /// The summary line: how many problems, and in which file.
    ///
    /// The **catalogue's** sentence: the page draws words, and a word written
    /// here is a word no translator can reach.
    ///
    /// The **count** is counted the catalogue's way (`plural.rule`), so one
    /// problem is "1 problem" and not "1 problems".
    pub fn summary(&self) -> String {
        if self.findings.is_empty() {
            return emuterra_session::tr!("diagnostics-page.summary-empty").to_string();
        }
        let file = self
            .findings
            .first()
            .map(|f| emuterra_session::display_path(&f.file))
            .unwrap_or_default();
        let count = self.findings.len();
        let text = count.to_string();
        emuterra_session::tr_counted!(SUMMARY_KEYS, count, "count" => &text, "file" => &file)
    }

    /// The index of the **chosen** finding, if there is one.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// The chosen finding, if there is one.
    pub fn selected(&self) -> Option<&Finding> {
        self.selected_index().and_then(|i| self.findings.get(i))
    }

    /// The **chosen** finding's index — the first one when nothing is chosen
    /// yet.
    ///
    /// The first one: a list that nobody has chosen in yet still has a
    /// **first** row, and `Enter` on it opens that row — the answer the panel
    /// gave before the page did.
    pub fn chosen_index(&self) -> Option<usize> {
        self.selected_index()
            .or_else(|| self.findings.first().map(|_| 0))
    }

    /// The **chosen** finding's `file:line` — what *Copy location* copies.
    pub fn chosen_location(&self) -> Option<String> {
        self.chosen_index()
            .and_then(|i| self.findings.get(i))
            .map(|f| f.location())
    }

    /// Chooses the finding at `index`, and says whether the choice moved.
    pub fn select(&mut self, index: usize) -> bool {
        if self.selected == Some(index) {
            return false;
        }
        self.selected = Some(index);
        true
    }

    /// Moves the choice by `step` rows, and says whether it moved.
    ///
    /// The clamp is the list's own: `Down` at the last row stays on it.
    pub fn move_selection(&mut self, step: isize) -> bool {
        if self.findings.is_empty() {
            return false;
        }
        let last = self.findings.len() - 1;
        let next = match self.selected {
            None => 0,
            Some(current) if step < 0 => current.saturating_sub(step.unsigned_abs()),
            Some(current) => (current + step as usize).min(last),
        };
        let changed = self.selected != Some(next);
        self.selected = Some(next);
        changed
    }

    /// Keeps the scroll from passing the last full page of `visible` rows, so
    /// that one step back moves at once.
    pub fn clamp_scroll(&mut self, visible: usize) {
        self.scroll = self.scroll.min(self.rows().len().saturating_sub(visible));
    }

    /// The first visible row — the page's scroll.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Moves the page's **scroll** by `delta` rows, and says whether it
    /// moved.
    pub fn scroll_by(&mut self, delta: isize) -> bool {
        let last = self.findings.len().saturating_sub(1);
        let next = if delta >= 0 {
            self.scroll.saturating_add(delta as usize).min(last)
        } else {
            self.scroll.saturating_sub(delta.unsigned_abs()).min(last)
        };
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    /// Brings the **chosen** finding on screen, and says whether the scroll
    /// moved.
    pub fn reveal(&mut self, visible: usize) -> bool {
        if visible == 0 {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let last = self.findings.len().saturating_sub(visible);
        let next = if index < self.scroll {
            index
        } else if index >= self.scroll + visible {
            index + 1 - visible
        } else {
            self.scroll
        };
        let next = next.min(last);
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    /// Opens the file of the finding at `index` through the opener.
    ///
    /// The **file**, and not the line: the platform's opener takes a path, and
    /// an editor-specific `+line` argument is not guessed.
    pub fn open_at(&self, index: usize, opener: &dyn FileOpener) -> Result<(), DiagnosticsError> {
        let finding = self
            .findings
            .get(index)
            .ok_or(DiagnosticsError::NoSuchFinding)?;
        opener
            .open_file(&finding.file)
            .map_err(|reason| DiagnosticsError::Open { reason })
    }

    /// Opens the chosen finding's file.
    pub fn open_selected(&self, opener: &dyn FileOpener) -> Result<(), DiagnosticsError> {
        match self.selected_index() {
            Some(index) => self.open_at(index, opener),
            None => Err(DiagnosticsError::NothingToOpen),
        }
    }

    /// Puts the chosen finding's `file:line` on the clipboard.
    ///
    /// The **location** and not the sentence: the sentence is for a person and
    /// the location is for an editor, and a person who copies the location
    /// wants to paste it into one.
    pub fn copy_location(&self, clipboard: &mut dyn Clipboard) -> Result<String, ClipError> {
        let finding = self.selected().ok_or(ClipError::Empty)?;
        let location = finding.location();
        clipboard.set_text(&location)?;
        Ok(location)
    }

    /// What **activating** the row at `index` means.
    ///
    /// `None` for a row that is not there: an activation of nothing is an
    /// answer nobody could act on.
    pub fn activation(&self, index: usize) -> Option<DiagnosticsOutcome> {
        (index < self.findings.len()).then_some(DiagnosticsOutcome::Open(index))
    }

    /// What the *Open* button means — the **chosen** finding's file.
    pub fn open_outcome(&self) -> Option<DiagnosticsOutcome> {
        self.selected_index()
            .filter(|index| *index < self.findings.len())
            .map(DiagnosticsOutcome::Open)
    }

    /// What the *Copy location* button means — the **chosen** finding's
    /// `file:line`.
    pub fn copy_outcome(&self) -> Option<DiagnosticsOutcome> {
        self.selected_index()
            .filter(|index| *index < self.findings.len())
            .map(DiagnosticsOutcome::CopyLocation)
    }
}

/// Which part of the Diagnostics page the **keyboard** is in.
///
/// Two kinds of place, and the page's own: the **rows** (the findings) and
/// the **foot's** buttons (*Open* and *Copy location*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagnosticsRegion {
    /// The **rows** — the findings themselves.
    #[default]
    Rows,
    /// The **foot's** *Open* button.
    Open,
    /// The **foot's** *Copy location* button.
    Copy,
}

impl DiagnosticsRegion {
    /// The region after `self` — the other way round the page's own order.
    ///
    /// The order is the page's: the **rows** first (the findings are what a
    /// person came for) and the **foot's** buttons after them.
    pub fn next(self) -> DiagnosticsRegion {
        match self {
            DiagnosticsRegion::Rows => DiagnosticsRegion::Open,
            DiagnosticsRegion::Open => DiagnosticsRegion::Copy,
            DiagnosticsRegion::Copy => DiagnosticsRegion::Rows,
        }
    }

    /// The region before `self` — the other way round the same order.
    pub fn previous(self) -> DiagnosticsRegion {
        match self {
            DiagnosticsRegion::Rows => DiagnosticsRegion::Copy,
            DiagnosticsRegion::Open => DiagnosticsRegion::Rows,
            DiagnosticsRegion::Copy => DiagnosticsRegion::Open,
        }
    }
}

/// What a key did to the Diagnostics page.
///
/// The same shape the Help page's [`crate::help_page::PageKey`] has, and for
/// the same reason: **the page decides what a key means**, and the window
/// acts on the answer. A key the page does not want is `Pass`, and it
/// reaches the shell behind the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticsKey {
    /// The key is **not** the page's — it reaches the shell behind it.
    Pass,
    /// The selection moves **up**.
    Up,
    /// The selection moves **down**.
    Down,
    /// The page scrolls **up**.
    PageUp,
    /// The page scrolls **down**.
    PageDown,
    /// The **next** place — `Tab`.
    Next,
    /// The **previous** place — `Shift`+`Tab`.
    Previous,
    /// The focused thing is **activated** — `Enter`.
    Activate,
    /// The focused thing is **left** — `Esc`.
    Leave,
}

/// What the key means to the page, given the region the keyboard is in.
///
/// The **focused region** takes the keys it needs, and **every other key
/// reaches the terminal behind the page**: a page is not a keyboard trap,
/// and the terminal behind it is still running.
///
/// A modified key is never the page's: `Ctrl`+`Tab`, `Ctrl`+`Q` and
/// `Ctrl`+`C` are the **window's** and the **program's**, in every region.
pub fn page_key(region: DiagnosticsRegion, key: &emuterra_termcore::Key) -> DiagnosticsKey {
    use emuterra_termcore::KeyCode;
    if key.ctrl || key.alt {
        return DiagnosticsKey::Pass;
    }
    match region {
        DiagnosticsRegion::Rows => match key.code {
            KeyCode::Up => DiagnosticsKey::Up,
            KeyCode::Down => DiagnosticsKey::Down,
            KeyCode::PageUp => DiagnosticsKey::PageUp,
            KeyCode::PageDown => DiagnosticsKey::PageDown,
            KeyCode::Enter => DiagnosticsKey::Activate,
            KeyCode::Escape => DiagnosticsKey::Leave,
            KeyCode::Tab => DiagnosticsKey::Next,
            KeyCode::BackTab => DiagnosticsKey::Previous,
            _ => DiagnosticsKey::Pass,
        },
        DiagnosticsRegion::Open | DiagnosticsRegion::Copy => match key.code {
            // The **space bar** is a character and not a key of its own: the
            // terminal core resolves it into `Char(' ')`.
            KeyCode::Enter | KeyCode::Char(' ') => DiagnosticsKey::Activate,
            KeyCode::Escape => DiagnosticsKey::Leave,
            KeyCode::Tab => DiagnosticsKey::Next,
            KeyCode::BackTab => DiagnosticsKey::Previous,
            _ => DiagnosticsKey::Pass,
        },
    }
}

/// The **counted** rows of the page's summary — *one*, *few* and *many*.
///
/// The count is the number of findings and the row it takes is the
/// **catalogue's** rule (`plural.rule`): a page that says "1 problems" says
/// it because the sentence counted nothing.
pub const SUMMARY_KEYS: [&str; 3] = [
    "diagnostics-page.summary-one",
    "diagnostics-page.summary-few",
    "diagnostics-page.summary-many",
];

/// The **counted** rows of the status strip's start-up note — *one*, *few*
/// and *many*.
pub const START_UP_NOTE_KEYS: [&str; 3] = [
    "diagnostics-page.start-up-note-one",
    "diagnostics-page.start-up-note-few",
    "diagnostics-page.start-up-note-many",
];

/// The note the status strip carries at start-up.
///
/// `None` when there is nothing to say — a clean config is not news, and a
/// note that appears every time it is right is a note nobody reads.
///
/// The **count** is the catalogue's own rule (`plural.rule`): one problem is
/// "1 problem" and not "1 problems".
pub fn start_up_note(count: usize) -> Option<String> {
    if count == 0 {
        return None;
    }
    let text = count.to_string();
    Some(emuterra_session::tr_counted!(
        START_UP_NOTE_KEYS,
        count,
        "count" => &text
    ))
}

/// The sentence the status strip carries after an outcome.
pub fn outcome_sentence(outcome: &DiagnosticsOutcome, findings: &[Finding]) -> String {
    match outcome {
        DiagnosticsOutcome::Open(index) => match findings.get(*index) {
            Some(f) => {
                let location = f.location();
                emuterra_session::tr!("diagnostics-page.opened", "location" => &location)
            }
            None => emuterra_session::tr!("diagnostics-page.no-such-finding"),
        },
        DiagnosticsOutcome::CopyLocation(index) => match findings.get(*index) {
            Some(f) => {
                let location = f.location();
                emuterra_session::tr!("diagnostics-page.copied", "location" => &location)
            }
            None => emuterra_session::tr!("diagnostics-page.no-such-finding"),
        },
    }
}

/// The file of the finding at `index` — what the opener is handed.
pub fn file_of(findings: &[Finding], index: usize) -> Option<PathBuf> {
    findings.get(index).map(|f| f.file.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(file: &str, line: Option<usize>, message: &str) -> Finding {
        Finding {
            file: PathBuf::from(file),
            line,
            kind: "unknown-directive",
            message: message.to_string(),
        }
    }

    #[test]
    fn the_start_up_note_counts_the_problems() {
        let note = start_up_note(3).expect("a note when there are problems");
        assert!(note.contains('3'), "{note}");
        assert!(note.contains("SSH config diagnostics"), "{note}");
        assert!(start_up_note(0).is_none());
    }

    #[test]
    fn every_finding_is_a_row_of_the_page() {
        let page = DiagnosticsPage::new(vec![
            finding("/tmp/c", Some(3), "unknown directive"),
            finding("/tmp/c", None, "include cycle"),
        ]);
        let rows = page.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].location, "/tmp/c:3");
        assert_eq!(rows[0].message, "unknown directive");
        assert_eq!(rows[1].location, "/tmp/c");
    }

    #[test]
    fn an_activation_opens_the_finding_of_that_row() {
        let page = DiagnosticsPage::new(vec![
            finding("/tmp/c", Some(3), "a"),
            finding("/tmp/c", Some(9), "b"),
        ]);
        assert_eq!(
            page.activation(1),
            Some(DiagnosticsOutcome::Open(1)),
            "the row that was activated is the row that opens"
        );
        assert_eq!(
            page.activation(9),
            None,
            "and a row that is not there opens nothing"
        );
    }

    #[test]
    fn the_copy_button_copies_the_chosen_finding() {
        let mut page = DiagnosticsPage::new(vec![finding("/tmp/c", Some(3), "a")]);
        page.select(0);
        assert_eq!(
            page.copy_outcome(),
            Some(DiagnosticsOutcome::CopyLocation(0))
        );
    }

    #[test]
    fn the_selection_moves_and_the_scroll_follows_it() {
        let mut page = DiagnosticsPage::new(
            (0..30)
                .map(|i| finding("/tmp/c", Some(i), "a problem"))
                .collect(),
        );
        assert!(page.move_selection(1), "the first row is chosen");
        assert_eq!(page.selected_index(), Some(0));
        assert!(page.move_selection(1), "and the second");
        assert_eq!(page.selected_index(), Some(1));
        assert!(
            !page.reveal(5),
            "the second row is already on screen, so the scroll did not move"
        );
        assert_eq!(page.scroll(), 0);
        page.select(29);
        assert!(page.reveal(5), "the last row is not");
        assert_eq!(page.scroll(), 25, "so the page scrolled to it");
    }
}
