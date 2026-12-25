//! The **Hosts page** — every configured host and every bookmark, as a page
//! in the tab strip.
//!
//! ## What the page is
//!
//! The host **manager** was a modal sheet: a floating panel over the terminal
//! that took the keyboard and was thrown away when it closed. The **page** is
//! a tab in the strip: it is drawn in the band over the terminal, the
//! terminal behind it keeps running, and the keys the page does not want go
//! on to the shell — the same rule the Settings, the Files, the Help, the
//! Diagnostics and the Commands pages keep.
//!
//! ## What the page shows
//!
//! * the page's **title** at the top-left;
//! * the **filter field** — the field component with a search icon, which
//!   narrows the list;
//! * the **foot**: *Import…*, *Details…* and *Keys in group…* at the left
//!   (the whole-window commands) and *New…* as the **primary** at the right.
//!
//! ## The rows are **grouped by folder**
//!
//! The hosts are **not** one flat alphabetical list: every folder is a
//! **header row** (`PROD (6)`) and its hosts are under it, the way the
//! **sidebar's** tree and the **host picker** group them. The rule is
//! [`crate::host_groups`]'s — the one the picker uses — so a folder means
//! the same thing in the two places.
//!
//! ## One host, one row
//!
//! A host that is in the config **and** in the bookmarks is **one row**, not
//! two, and the *imported* column is what says it is in both. The CLI's
//! `emt hosts --all` shows the two lists separately, and for the same
//! reason — the two rows carry different values — but a **list a person
//! reads** shows a host once: the config's values are the ones in force, and
//! the bookmark's own group is the config's group, because the import copies
//! it.
//!
//! ## The **imported** column is a **fact**, not a switch
//!
//! It is drawn as the row's mark, and pressing `Space` on it does nothing:
//! whether a host is imported is a fact about the bookmark store, and a page
//! that let a person tick it would be a page that lied.

use std::path::{Path, PathBuf};

use emuterra_session::bookmarks::Bookmark;
use emuterra_session::import::Candidate;
use emuterra_session::tr;

use crate::field::Field;

/// The key of the filter's field.
pub const FILTER: &str = "filter";

/// The button that opens the **import checklist**.
pub const IMPORT: &str = "import";
/// The button that opens the **host's panel**.
pub const DETAILS: &str = "details";
/// The button that opens the form for a **new** host.
///
/// The new-host form is where a **Preset** row lives: it is where a new
/// bookmark is created, and a preset changes **new** bookmarks only.
pub const NEW: &str = "new";
/// The button that opens the **folder checklist** of the focused host's
/// folder.
pub const KEYS: &str = "keys";
/// The button that closes the manager.
pub const CLOSE: &str = "close";
/// The **body's** button that opens the **import checklist** — the way out of
/// an empty manager.
///
/// The empty state's **action** used to be a plain line of text, and a line of
/// text that says what to do is a word, not a button: a person cannot tell it
/// apart from the sentence above it. The action is now a `Secondary` button
/// with this key, and the window opens the checklist when it is pressed.
pub const IMPORT_FROM_CONFIG: &str = "import-from-config";
/// The **body's** button that opens the step which asks **where** the hosts
/// come from.
///
/// The import checklist's own empty state offers it, and it is a **button** for
/// the same reason [`IMPORT_FROM_CONFIG`] is.
pub const IMPORT_FROM_OTHER: &str = "import-from-other";
/// The **body's** button that opens the **Diagnostics page** — the door to the
/// problems of the ssh config.
///
/// It is the door of the **error** state (a bookmarks file that could not be
/// read) and of the **diagnostics note** (the lines of the config the parser
/// could not read): both say what is wrong and both are answered by the same
/// place, and one panel with two doors to it is two answers to one question.
pub const DIAGNOSTICS: &str = "diagnostics";

/// The **counted** rows of the note that says how many lines of the ssh config
/// could not be read — *one*, *few* and *many*.
///
/// The count is the catalogue's own rule (`plural.rule`): one line is "1 line"
/// and not "1 lines".
pub const PROBLEMS_KEYS: [&str; 3] = [
    "host-manager.problems-one",
    "host-manager.problems-few",
    "host-manager.problems-many",
];

/// Where a row's host comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowSource {
    /// A host of the ssh config — with the file and the line it is on.
    Config { file: PathBuf, line: u32 },
    /// A bookmark — with the file the store is in.
    Bookmark { file: PathBuf },
}

/// One row of the manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRow {
    /// The name the host is known by — the config's alias or the bookmark's
    /// name.
    pub alias: String,
    /// Where it comes from.
    pub source: RowSource,
    /// The group it is shown under.
    pub group: Option<String>,
    /// The user the session would use.
    pub user: String,
    /// The host the session would reach.
    pub hostname: String,
    /// The port the session would use.
    pub port: u16,
    /// Whether a bookmark already stands for this host.
    pub imported: bool,
}

impl HostRow {
    /// The target, in the form a person would type it.
    pub fn target(&self) -> String {
        format!("{}@{}:{}", self.user, self.hostname, self.port)
    }

    /// Where the row comes from, in a sentence a person reads.
    pub fn origin(&self) -> String {
        match &self.source {
            RowSource::Config { file, line } => format!("{}:{line}", file.display()),
            RowSource::Bookmark { file } => file.display().to_string(),
        }
    }

    /// The row's text — the line the panel draws.
    ///
    /// The columns are **fixed width** and in a fixed order, because a column
    /// that moves when the text beside it changes is not a column.
    ///
    /// The **folder is not a column**: it is the **header row** above the
    /// hosts of the folder, so the row does not repeat it.
    pub fn text(&self) -> String {
        format!(
            "{:<24} {:<28} {:<10} {}",
            self.alias,
            self.target(),
            if self.imported {
                tr!("host-manager.imported")
            } else {
                String::new()
            },
            self.origin()
        )
    }

    /// The row's **cells**, in the order the columns are drawn: the alias,
    /// the target, whether it is imported, and where it comes from.
    ///
    /// The painter lays them out as columns; [`HostRow::text`] stays the one
    /// line a reader (the accessibility tree, a test) gets.
    pub fn cells(&self) -> [String; 4] {
        [
            self.alias.clone(),
            self.target(),
            if self.imported {
                tr!("host-manager.imported")
            } else {
                String::new()
            },
            self.origin(),
        ]
    }

    /// The header's cells, in the order of [`HostRow::cells`].
    pub fn header() -> [String; 4] {
        [
            tr!("hosts.column-name"),
            tr!("hosts.column-address"),
            tr!("hosts.column-imported"),
            tr!("hosts.column-source"),
        ]
    }

    /// Whether the row's text passes the filter.
    ///
    /// The filter looks at the **alias**, the **group** and the **target** —
    /// the three things a person would type to find a host — and it is a
    /// case-insensitive substring, so `web` finds `web-1` and `WEB` finds it
    /// too.
    pub fn matches(&self, filter: &str) -> bool {
        let needle = filter.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        let haystacks = [
            self.alias.to_lowercase(),
            self.group.clone().unwrap_or_default().to_lowercase(),
            self.target().to_lowercase(),
        ];
        haystacks.iter().any(|h| h.contains(&needle))
    }
}

/// Every row the manager shows.
///
/// The config's hosts **first**, in the config's order, and then the
/// bookmarks that **no** config host covers — so a host that is in both files
/// is one row, and the *imported* column is what says it is in both.
pub fn rows(
    candidates: &[Candidate],
    bookmarks: &[Bookmark],
    bookmarks_file: &Path,
) -> Vec<HostRow> {
    let mut out: Vec<HostRow> = Vec::with_capacity(candidates.len() + bookmarks.len());
    for c in candidates {
        // Whether the host is imported is asked of the **bookmarks** and not
        // taken from the candidate's own flag: the manager has the bookmarks in
        // front of it, and a flag that was computed elsewhere would be a
        // second answer to the same question.
        let imported =
            !emuterra_session::import::covering_bookmarks(bookmarks, &c.alias).is_empty();
        out.push(HostRow {
            alias: c.alias.clone(),
            source: RowSource::Config {
                file: c.file.clone(),
                line: c.line,
            },
            group: c.group.clone(),
            user: c.user.clone(),
            hostname: c.hostname.clone(),
            port: c.port,
            imported,
        });
    }
    for b in bookmarks {
        // A bookmark that stands for a config host is **that host's** row: the
        // config's values are the ones in force, and a second row would be the
        // same host twice.
        //
        // The rule is the import seam's own: a bookmark covers a host by its
        // **name or** by the alias it points at
        // (`emuterra_session::import::bookmark_covers`), because a bookmark
        // made by hand usually has only one of the two. Comparing the **name**
        // alone showed `prod-web`, whose alias is `web-1`, as a second row
        // beside the config's own `web-1` — against this module's *"one host,
        // one row"*.
        if candidates
            .iter()
            .any(|c| emuterra_session::import::bookmark_covers(b, &c.alias))
        {
            continue;
        }
        out.push(HostRow {
            alias: b.name.clone(),
            source: RowSource::Bookmark {
                file: bookmarks_file.to_path_buf(),
            },
            group: b.group.clone(),
            user: b.user.clone(),
            hostname: b.hostname.clone(),
            port: b.port,
            imported: true,
        });
    }
    out
}

/// The note that says how many lines of the ssh config could not be read.
///
/// The count is the **catalogue's** rule (`plural.rule`): one line is "1 line"
/// and not "1 lines".
pub fn problems_note(problems: usize) -> String {
    let count = problems.to_string();
    emuterra_session::tr_counted!(PROBLEMS_KEYS, problems, "count" => &count)
}

/// The title of the page.
pub const TITLE: &str = "hosts-page.title";

/// The page's **foot** buttons — the whole-window commands at the left and the
/// page's own action at the right.
///
/// The **Windows footer rule**: the whole-window commands stand at the foot's
/// left edge and the page's own answers at its right, and the primary is the
/// last of them.
///
/// The buttons are the window's own [`crate::modal::ModalButton`] — the one
/// button description the program has — so a page's foot and a panel's foot
/// cannot answer differently about what a button is.
pub fn foot_buttons() -> Vec<crate::modal::ModalButton> {
    use crate::modal::ModalButton;
    vec![
        ModalButton::new(IMPORT, tr!("host-manager.import")).in_foot_left(),
        ModalButton::new(DETAILS, tr!("host-manager.details")).in_foot_left(),
        ModalButton::new(KEYS, tr!("host-manager.keys-in-group")).in_foot_left(),
        ModalButton::new(NEW, tr!("host-manager.new")).primary(),
    ]
}

/// Which part of the page the **keyboard** is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HostsRegion {
    /// The **filter field** — the page's answer to "which host?".
    #[default]
    Filter,
    /// The **table** — the hosts themselves.
    Rows,
}

impl HostsRegion {
    /// The regions in the page's **reading order**, and the one after `self`.
    pub fn next(self) -> HostsRegion {
        match self {
            HostsRegion::Filter => HostsRegion::Rows,
            HostsRegion::Rows => HostsRegion::Filter,
        }
    }

    /// The region before `self` — the other way round the same order.
    pub fn previous(self) -> HostsRegion {
        self.next()
    }
}

/// What a key did to the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostsKey {
    /// The key is **not** the page's: it goes on to the shell behind it.
    Pass,
    /// The key was **taken** by the page and did nothing else.
    Take,
    /// A character for the **filter field**.
    Text(char),
    /// The character **before** the caret goes.
    Backspace,
    /// The character **at** the caret goes.
    Delete,
    /// The caret moves one to the left.
    MoveLeft,
    /// The caret moves one to the right.
    MoveRight,
    /// The caret goes to the **start** of the value.
    Home,
    /// The caret goes to the **end** of the value.
    End,
    /// The selection moves **up**.
    Up,
    /// The selection moves **down**.
    Down,
    /// The page scrolls **up**.
    PageUp,
    /// The page scrolls **down**.
    PageDown,
    /// The focused thing is **activated** — `Enter`.
    Activate,
    /// The page gives the keyboard **back**.
    Leave,
    /// The keyboard moves to the **next** region.
    Next,
    /// The keyboard moves to the **previous** region.
    Previous,
}

/// What a key means to the page, given the region the keyboard is in.
///
/// The **focused region** takes the keys it needs, and **every other key
/// reaches the terminal behind it**: a page is not a keyboard trap, and the
/// terminal behind a page is still running, so a person reading the hosts
/// can type a command.
///
/// A modified key is never the page's: `Ctrl`+`Tab`, `Ctrl`+`Q` and
/// `Ctrl`+`C` are the **window's** and the **program's**, in every region.
pub fn page_key(region: HostsRegion, key: &emuterra_termcore::Key) -> HostsKey {
    use emuterra_termcore::KeyCode;
    if key.ctrl || key.alt {
        return HostsKey::Pass;
    }
    match region {
        HostsRegion::Filter => match key.code {
            KeyCode::Up => HostsKey::Up,
            KeyCode::Down => HostsKey::Down,
            KeyCode::PageUp => HostsKey::PageUp,
            KeyCode::PageDown => HostsKey::PageDown,
            KeyCode::Enter => HostsKey::Activate,
            KeyCode::Escape => HostsKey::Leave,
            KeyCode::Backspace => HostsKey::Backspace,
            KeyCode::Delete => HostsKey::Delete,
            KeyCode::Left => HostsKey::MoveLeft,
            KeyCode::Right => HostsKey::MoveRight,
            KeyCode::Home => HostsKey::Home,
            KeyCode::End => HostsKey::End,
            KeyCode::Tab => HostsKey::Next,
            KeyCode::BackTab => HostsKey::Previous,
            KeyCode::Char(c) => HostsKey::Text(c),
            _ => HostsKey::Take,
        },
        HostsRegion::Rows => match key.code {
            KeyCode::Up => HostsKey::Up,
            KeyCode::Down => HostsKey::Down,
            KeyCode::PageUp => HostsKey::PageUp,
            KeyCode::PageDown => HostsKey::PageDown,
            KeyCode::Enter => HostsKey::Activate,
            KeyCode::Escape => HostsKey::Leave,
            KeyCode::Tab => HostsKey::Next,
            KeyCode::BackTab => HostsKey::Previous,
            _ => HostsKey::Pass,
        },
    }
}

/// The **Hosts page**'s own state: the rows, the filter, the selection and
/// the scroll.
///
/// The rows are held **here** and not in a panel's rows: the rows a panel
/// drew were a **second** copy of the hosts, and a copy drifts.
#[derive(Debug, Clone)]
pub struct HostsPage {
    /// Every row, in the order they are drawn.
    rows: Vec<HostRow>,
    /// The **filter field** — a field with a caret, like every other field
    /// in the window.
    filter: Field,
    /// The rows that pass the filter, as indices into `rows`.
    visible: Vec<usize>,
    /// The **chosen** row — an index into `visible`.
    selected: Option<usize>,
    /// The first visible row.
    scroll: usize,
    /// The region the keyboard is in.
    region: HostsRegion,
    /// The **error** state, when the bookmarks could not be read: a
    /// sentence naming the path and the action.
    ///
    /// It is not the **empty** state and it is not shown in its place: a
    /// bookmarks file that could not be read can still sit beside a config
    /// whose hosts are listed, and a person has to see both facts.
    error: Option<crate::chrome::EmptyState>,
    /// How many lines of the ssh config the parser could **not** read.
    ///
    /// The hosts those lines would have named are **not** in the list, and a
    /// list that says nothing about them is a list that lies about the config.
    problems: usize,
}

impl HostsPage {
    /// The page for these rows.
    pub fn new(rows: Vec<HostRow>) -> Self {
        let mut page = Self {
            rows,
            filter: Field::default(),
            visible: Vec::new(),
            selected: None,
            scroll: 0,
            region: HostsRegion::Filter,
            error: None,
            problems: 0,
        };
        page.refilter();
        // The **first** row is chosen, the way the panel's list chose its
        // first item: the choice is **one row**, and a list that names no row
        // has no row to name.
        page.selected = Some(0);
        page
    }

    /// Draws an **error** sentence above the list — the bookmarks file that
    /// could not be read, with its path and the way out.
    pub fn with_error(mut self, state: crate::chrome::EmptyState) -> Self {
        self.error = Some(state);
        self
    }

    /// Says how many lines of the ssh config could not be read.
    ///
    /// The note is drawn above the list, and the **Diagnostics page** is the
    /// door to the lines themselves.
    pub fn with_problems(mut self, problems: usize) -> Self {
        self.problems = problems;
        self
    }

    /// How many lines of the ssh config could not be read.
    pub fn problems(&self) -> usize {
        self.problems
    }

    /// The error state, when there is one.
    pub fn error(&self) -> Option<&crate::chrome::EmptyState> {
        self.error.as_ref()
    }

    /// The **empty** state of a list with no hosts — the sentence and the
    /// action that fills it.
    ///
    /// The page reads the **table**: the list's own sentence, and not a second
    /// one beside it.
    pub fn empty_state(&self) -> crate::chrome::EmptyState {
        crate::empty_states::empty_state(crate::empty_states::ListId::HostManager)
    }

    /// Every row, filtered or not.
    pub fn rows(&self) -> &[HostRow] {
        &self.rows
    }

    /// The rows that pass the filter.
    pub fn visible(&self) -> Vec<&HostRow> {
        self.visible
            .iter()
            .filter_map(|i| self.rows.get(*i))
            .collect()
    }

    /// The **filter field** — for the window's own key handling and for a
    /// test that has to aim a click at a character.
    pub fn filter_field(&self) -> &Field {
        &self.filter
    }

    /// The mutable half of [`Self::filter_field`].
    pub fn filter_field_mut(&mut self) -> &mut Field {
        &mut self.filter
    }

    /// What the person has typed into the filter.
    pub fn filter(&self) -> &str {
        self.filter.value()
    }

    /// Sets the filter and re-computes what is visible.
    pub fn set_filter(&mut self, filter: &str) {
        if filter == self.filter.value() {
            // **Nothing changed**, and the page is not rebuilt: a rebuild
            // scrolls the page back to the top, and a person who has scrolled
            // to a host and then types one more character would lose their
            // place.
            return;
        }
        self.filter.set_text(filter);
        self.refilter();
    }

    /// Re-computes the visible rows from the **filter field's** value.
    ///
    /// The keyboard edits the field (so the caret moves with it) and then
    /// asks for this: the list follows the field, and the field is the one
    /// the caret is in.
    pub fn refilter_now(&mut self) {
        self.refilter();
    }

    /// Re-computes the visible rows.
    fn refilter(&mut self) {
        let filter = self.filter.value().to_string();
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.matches(&filter))
            .map(|(i, _)| i)
            .collect();
        // A selection that the filter hid is **gone**: a chosen row nobody
        // can see is a chosen row nobody can act on.
        if let Some(selected) = self.selected {
            if selected >= self.visible.len() {
                self.selected = None;
            }
        }
    }

    /// The **groups** of the visible rows: the folder and the **visible
    /// rows** in it.
    ///
    /// The **visible** rows and not all of them: the filter is the person's
    /// question, and the answer is the folders that still have a host in
    /// them.
    ///
    /// The rule is [`crate::host_groups`]'s — the **host picker's** — so a
    /// folder means the same thing in the two places, and the hosts of two
    /// folders never interleave.
    pub fn groups(&self) -> Vec<(String, Vec<usize>)> {
        let items: Vec<(String, usize)> = self
            .visible
            .iter()
            .enumerate()
            .filter_map(|(visible, index)| {
                let row = self.rows.get(*index)?;
                Some((row.group.clone().unwrap_or_default(), visible))
            })
            .collect();
        crate::host_groups::group_by_folder(items)
    }

    /// The row at `visible` — the **visible** row's number.
    ///
    /// The number is the **visible** one and not the row's own: the table
    /// draws the visible rows in their order, and the number that reaches the
    /// painter is the place in that list.
    pub fn row_at(&self, visible: usize) -> Option<&HostRow> {
        let index = *self.visible.get(visible)?;
        self.rows.get(index)
    }

    /// The **chosen** row — the host the keyboard is on.
    pub fn selected_host(&self) -> Option<&HostRow> {
        let visible = self.selected?;
        let index = *self.visible.get(visible)?;
        self.rows.get(index)
    }

    /// The index of the **chosen** row, among the visible rows.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Chooses the row at `index`, and says whether the choice moved.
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
        if self.visible.is_empty() {
            return false;
        }
        let last = self.visible.len() - 1;
        let next = match self.selected {
            None => 0,
            Some(current) if step < 0 => current.saturating_sub(step.unsigned_abs()),
            Some(current) => (current + step as usize).min(last),
        };
        let changed = self.selected != Some(next);
        self.selected = Some(next);
        changed
    }

    /// The first visible row — the page's scroll.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Moves the page's **scroll** by `delta` rows, and says whether it
    /// moved.
    pub fn scroll_by(&mut self, delta: isize) -> bool {
        let last = self.visible.len().saturating_sub(1);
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

    /// Brings the **chosen** row on screen, and says whether the scroll
    /// moved.
    pub fn reveal(&mut self, visible: usize) -> bool {
        if visible == 0 {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let last = self.visible.len().saturating_sub(visible);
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

    /// The region the keyboard is in.
    pub fn region(&self) -> HostsRegion {
        self.region
    }

    /// Moves the keyboard to `region`.
    pub fn set_region(&mut self, region: HostsRegion) {
        self.region = region;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(alias: &str, group: Option<&str>) -> Candidate {
        Candidate {
            alias: alias.to_string(),
            file: PathBuf::from("/home/you/.ssh/config"),
            line: 3,
            group: group.map(str::to_string),
            user: "root".to_string(),
            hostname: "192.0.2.10".to_string(),
            port: 22,
            imported: false,
            identity_file: None,
            note: String::new(),
        }
    }

    fn bookmark(name: &str, group: Option<&str>) -> Bookmark {
        Bookmark {
            name: name.to_string(),
            group: group.map(str::to_string),
            ..Default::default()
        }
    }

    fn a_path() -> PathBuf {
        PathBuf::from("/home/you/.config/emuterra/bookmarks.toml")
    }

    #[test]
    fn a_host_in_both_files_is_one_row() {
        let rows = rows(
            &[candidate("web-1", Some("PROD"))],
            &[bookmark("web-1", Some("PROD"))],
            &a_path(),
        );
        assert_eq!(rows.len(), 1, "one host, one row: {rows:?}");
        assert!(
            rows[0].imported,
            "and the row says it is imported: {rows:?}"
        );
    }

    #[test]
    fn a_bookmark_with_no_config_host_is_a_row_of_its_own() {
        let rows = rows(
            &[candidate("web-1", Some("PROD"))],
            &[
                bookmark("web-1", Some("PROD")),
                bookmark("db-1", Some("PROD")),
            ],
            &a_path(),
        );
        assert_eq!(rows.len(), 2, "the config's host and the extra bookmark");
        assert_eq!(rows[1].alias, "db-1");
        assert!(matches!(rows[1].source, RowSource::Bookmark { .. }));
    }

    #[test]
    fn the_filter_looks_at_the_alias_the_group_and_the_target() {
        let row = HostRow {
            alias: "web-1".to_string(),
            source: RowSource::Config {
                file: PathBuf::from("/home/you/.ssh/config"),
                line: 3,
            },
            group: Some("PROD".to_string()),
            user: "root".to_string(),
            hostname: "192.0.2.10".to_string(),
            port: 22,
            imported: false,
        };
        assert!(row.matches(""), "an empty filter matches everything");
        assert!(row.matches("web"), "the alias");
        assert!(row.matches("WEB"), "the alias, case-insensitively");
        assert!(row.matches("prod"), "the group");
        assert!(row.matches("192.0.2"), "the target");
        assert!(!row.matches("staging"), "and nothing else does");
    }

    #[test]
    fn the_imported_column_is_in_the_row() {
        let mut row = HostRow {
            alias: "web-1".to_string(),
            source: RowSource::Config {
                file: PathBuf::from("/home/you/.ssh/config"),
                line: 3,
            },
            group: Some("PROD".to_string()),
            user: "root".to_string(),
            hostname: "192.0.2.10".to_string(),
            port: 22,
            imported: false,
        };
        let cells = row.cells();
        assert!(cells[2].is_empty(), "not imported: {cells:?}");
        row.imported = true;
        let cells = row.cells();
        assert!(!cells[2].is_empty(), "imported: {cells:?}");
    }

    #[test]
    fn the_page_holds_the_rows_the_filter_and_the_selection() {
        let mut page = HostsPage::new(rows(
            &[
                candidate("web-1", Some("PROD")),
                candidate("db-1", Some("PROD")),
            ],
            &[],
            &a_path(),
        ));
        assert_eq!(page.rows().len(), 2);
        assert_eq!(page.visible().len(), 2);

        page.set_filter("db");
        assert_eq!(page.visible().len(), 1, "the filter narrows the list");
        assert_eq!(page.visible()[0].alias, "db-1");

        page.set_filter("");
        assert_eq!(
            page.visible().len(),
            2,
            "and an empty filter shows them all"
        );
    }

    #[test]
    fn the_hosts_are_grouped_by_folder() {
        let page = HostsPage::new(rows(
            &[
                candidate("aaa", Some("PROD")),
                candidate("bbb", Some("STAGING")),
                candidate("ccc", Some("PROD")),
            ],
            &[],
            &a_path(),
        ));
        let groups = page.groups();
        assert_eq!(groups.len(), 2, "two folders: {groups:?}");
        assert_eq!(groups[0].0, "PROD");
        assert_eq!(groups[0].1.len(), 2, "and the folder's two hosts");
        assert_eq!(groups[1].0, "STAGING");
    }

    #[test]
    fn the_selection_follows_the_filter() {
        let mut page = HostsPage::new(rows(
            &[
                candidate("web-1", Some("PROD")),
                candidate("db-1", Some("PROD")),
            ],
            &[],
            &a_path(),
        ));
        // The page chooses its **first** row, the way the panel's list chose
        // its first item, and a move moves from there.
        assert_eq!(
            page.selected_host().map(|r| r.alias.as_str()),
            Some("web-1")
        );
        page.move_selection(1);
        assert_eq!(page.selected_host().map(|r| r.alias.as_str()), Some("db-1"));
        page.set_filter("web");
        assert!(
            page.selected_host().is_none(),
            "a row the filter hid is not chosen any more"
        );
    }

    #[test]
    fn the_filter_field_is_a_field_with_a_caret() {
        let mut page = HostsPage::new(rows(&[], &[], &a_path()));
        page.filter_field_mut().insert('w');
        page.filter_field_mut().insert('e');
        assert_eq!(page.filter(), "we");
        assert_eq!(page.filter_field().display_caret(), 2);
    }

    #[test]
    fn the_foot_puts_the_whole_window_commands_at_the_left() {
        let buttons = foot_buttons();
        assert_eq!(buttons.len(), 4, "four answers: {buttons:?}");
        assert!(
            buttons[..3].iter().all(|b| b.foot_left),
            "the three whole-window commands are at the left: {buttons:?}"
        );
        assert_eq!(
            buttons[3].role,
            crate::modal::ButtonRole::Primary,
            "and the page's own action is the primary"
        );
    }
}
