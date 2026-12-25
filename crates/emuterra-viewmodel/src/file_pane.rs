//! The file pane's model — the half of the browser that is **pure**.
//!
//! ## What this is
//!
//! "The browser is two views over one pane model". This module is that model — **one
//! virtualised list**: entries, columns, sort, filter, selection, the hidden toggle
//! and the scroll.
//!
//! It has **no I/O and no drawing**. That is the whole point of it being a module of
//! pure functions: every rule a person would state about a file list is a test with
//! **no display server** and no network, and the window is left with nothing but the
//! drawing.
//!
//! ## The identities
//!
//! Every entry gets an **id** when the listing arrives, and the id is what
//! the cursor and the selection hold. It is **not** the row's position: a
//! sort, a filter and the hidden toggle all move the rows about, and a
//! selection that meant "row 7" would then mean a different file. The id is
//! the pane's own name for one entry of one listing, and it is stable for as
//! long as that listing is.
//!
//! ## The rules, and each of them a decision
//!
//! * **Directories come first**, whatever the column is. A file manager that
//!   sorts by size and buries the directories under ten thousand files is
//!   not a file manager anybody uses.
//! * **The sort is stable.** Two files with the same name and the same size
//!   keep the order the server sent them in, and the order a person sees
//!   twice is the order they saw the first time.
//! * **A hidden entry is faded, not coloured.**
//! * **A plain move selects the entry under the cursor.** The cursor and the
//!   selection are the same thing until `Shift` or `Ctrl` says otherwise, so
//!   a person who moves the cursor and presses "copy" copies what they are
//!   looking at.
//! * **`Shift` extends from the anchor** — the place the cursor was when the
//!   last plain move put it — and **`Ctrl` toggles one entry** and leaves
//!   the rest of the selection alone.
//! * **The filter keeps the cursor on a visible entry.** A cursor on a row
//!   that is not on the screen is a cursor nobody can see.
//!
//! ## The four settings it reads
//!
//! `sftp.hidden_files`, `sftp.default_sort`, `sftp.show_owner` and `sftp.view_mode` —
//! the four keys this pane is about. They are read **here**, in
//! [`FilePane::from_settings`], and this is their **first reader**: a key in the
//! schema that nothing reads is a promise the program does not keep.
//!
//! `sftp.view_mode` names three views and only **one** of them is drawn in
//! the view; the other two say so through [`FilePane::view_mode_note`]
//! rather than pretending to be there.
//!
//! ## The **copy**
//!
//! [`FilePane::copy_paths`] gives the **paths** of the selection — the folder
//! the pane is in with the row's own name — and the names that may not
//! become a path component are **refused with a reason**.
//!
//! [`emuterra_core::copy`]'s rule, shared by the window and the command line's
//! `cp`, and because a name that came from a server is **data**: it is never a
//! command and never a fragment of one.

use emuterra_core::sftp::{RemoteEntry, RemoteEntryKind};
use emuterra_session::Settings;
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// What an entry **is** — the kind column and the "directories first" rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A directory.
    Directory,
    /// An ordinary file.
    File,
    /// A symbolic link.
    Symlink,
    /// Something else (a socket, a device).
    Other,
}

impl EntryKind {
    /// Whether this is a directory — the rule that puts them first.
    pub fn is_dir(self) -> bool {
        matches!(self, EntryKind::Directory)
    }

    /// The word the *type* column shows for this kind.
    pub fn as_str(self) -> &'static str {
        match self {
            EntryKind::Directory => "folder",
            EntryKind::File => "file",
            EntryKind::Symlink => "link",
            EntryKind::Other => "other",
        }
    }
}

/// Who owns an entry — `uid:gid`, and the names when the server sent them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// The owner's numeric id.
    pub uid: u32,
    /// The group's numeric id.
    pub gid: u32,
    /// The name, when the server resolved it.
    pub user: Option<String>,
    /// The group's name, when the server resolved it.
    pub group: Option<String>,
}

/// One entry of a listing.
///
/// The attributes are **optional** on purpose: a listing arrives with the
/// names first and the attributes later, so an entry that has only a name is
/// a real state and not a half-filled one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name, as the server wrote it.
    pub name: String,
    /// What it is.
    pub kind: EntryKind,
    /// Its size in bytes; `0` until the attributes arrive.
    pub size: u64,
    /// Its modification time, in seconds since the epoch.
    pub modified: Option<i64>,
    /// Its owner, when the server sent one.
    pub owner: Option<Owner>,
    /// Whether the server said the entry is hidden.
    ///
    /// A name that begins with a dot is hidden as well, and the two are
    /// different facts: the flag is the server's word and the dot is the
    /// name's.
    pub hidden: bool,
    /// Its permissions — the whole mode, the type bits included — when the
    /// server sent them (the *Permissions* column).
    pub permissions: Option<u32>,
}

impl Entry {
    /// A file with the given name.
    pub fn file(name: impl Into<String>) -> Entry {
        Entry {
            name: name.into(),
            kind: EntryKind::File,
            size: 0,
            modified: None,
            owner: None,
            hidden: false,
            permissions: None,
        }
    }

    /// A directory with the given name.
    pub fn dir(name: impl Into<String>) -> Entry {
        Entry {
            kind: EntryKind::Directory,
            ..Entry::file(name)
        }
    }

    /// A symbolic link with the given name.
    pub fn symlink(name: impl Into<String>) -> Entry {
        Entry {
            kind: EntryKind::Symlink,
            ..Entry::file(name)
        }
    }

    /// The same entry with a size.
    pub fn with_size(mut self, size: u64) -> Entry {
        self.size = size;
        self
    }

    /// The same entry with a modification time.
    pub fn with_modified(mut self, seconds: i64) -> Entry {
        self.modified = Some(seconds);
        self
    }

    /// The same entry with an owner.
    pub fn with_owner(mut self, owner: Owner) -> Entry {
        self.owner = Some(owner);
        self
    }

    /// The same entry, marked hidden by the server.
    pub fn marked_hidden(mut self) -> Entry {
        self.hidden = true;
        self
    }

    /// Whether the entry is hidden — the flag **or** a name that begins with
    /// a dot.
    pub fn is_hidden(&self) -> bool {
        self.hidden || self.name.starts_with('.')
    }

    /// The word the *type* column shows: the extension for a file, and the
    /// kind for everything else.
    pub fn type_name(&self) -> String {
        match self.kind {
            EntryKind::File => self
                .name
                .rsplit_once('.')
                .map(|(_, ext)| ext.to_lowercase())
                .filter(|ext| !ext.is_empty() && !ext.contains('/'))
                .unwrap_or_default(),
            other => other.as_str().to_string(),
        }
    }
}

/// One row of the pane: the entry, and the pane's own **id** for it.
///
/// The id is what the cursor and the selection hold, and it does not move
/// when the rows are sorted, filtered or hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The pane's id of this entry.
    pub id: usize,
    /// The entry itself.
    pub entry: Entry,
}

/// The column a listing is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    /// By the name.
    Name,
    /// By the size.
    Size,
    /// By the modification time.
    Date,
    /// By the type.
    Type,
}

impl SortColumn {
    /// The name the setting and the CLI print.
    pub fn as_str(self) -> &'static str {
        match self {
            SortColumn::Name => "name",
            SortColumn::Size => "size",
            SortColumn::Date => "date",
            SortColumn::Type => "type",
        }
    }

    /// The column a setting names.
    ///
    /// An unknown word is **the default**, and not a fault: the schema
    /// refuses a value outside its list before this is ever asked, and a
    /// model that answered with a panic would be a model that panics on a
    /// value the schema already refused.
    pub fn parse(name: &str) -> SortColumn {
        match name {
            "size" => SortColumn::Size,
            "date" => SortColumn::Date,
            "type" => SortColumn::Type,
            _ => SortColumn::Name,
        }
    }
}

/// How the listing is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// The details view — the one that is drawn.
    Details,
    /// One name per row.
    List,
    /// Large icons.
    LargeIcons,
}

impl ViewMode {
    /// The name the setting and the CLI print.
    pub fn as_str(self) -> &'static str {
        match self {
            ViewMode::Details => "details",
            ViewMode::List => "list",
            ViewMode::LargeIcons => "large-icons",
        }
    }

    /// The mode a setting names; an unknown word is the details view.
    pub fn parse(name: &str) -> ViewMode {
        match name {
            "list" => ViewMode::List,
            "large-icons" => ViewMode::LargeIcons,
            _ => ViewMode::Details,
        }
    }
}

/// What a listing is **doing** — the question the pane's empty, loading and
/// error states answer.
///
/// The pane's model holds rows and not a reading: this is the caller's fact,
/// and the two browsers keep it beside the model so that the empty-state
/// sentence of the listing is chosen in one place by the front end. The rule
/// itself — when a listing **has** nothing to show — is here:
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListingState {
    /// The listing arrived (or nothing has been asked for yet).
    #[default]
    Ready,
    /// A listing is in flight.
    Loading,
    /// The last listing failed.
    Failed,
}

/// The **remote side** a browser is looking at — the question the SFTP side
/// tab's and the Files page's remote pane answer.
///
/// Three states, and the pane says the right one:
///
/// * **Local** — the session is a local shell: it has no remote side at all;
/// * **Connecting** — a connect is **running**: the files appear when it is
///   connected;
/// * **Not connected** — the session is a remote one whose connect failed, or
///   whose channel ended.
///
/// ## Why the state is here and not in the window
///
/// Because it is a **fact about the session**, and the session is not known
/// before its connect finishes: a panel can be opened while the connect runs,
/// and the state is what tells the two apart. The window answers it (it knows
/// which connects are running) and the pane carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteSide {
    /// The session is **local**: it has no remote side.
    #[default]
    Local,
    /// The session is a remote one whose connect is **still running**.
    Connecting,
    /// The session is a remote one that is **not connected** — the connect
    /// failed, or the channel ended.
    NotConnected,
}

/// How a click changes the selection.
///
/// The same three gestures the model's keyboard has: a plain click replaces
/// the selection, `Ctrl` toggles one row and `Shift` extends from the anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    /// Replace the selection with the row that was clicked.
    Plain,
    /// Add or remove the row that was clicked, leaving the rest alone.
    Toggle,
    /// Select the run from the anchor to the row that was clicked.
    Extend,
}

/// The pane: one virtualised list and everything a person can do to it.
///
/// ## What is **not** here
///
/// No I/O, no drawing and no clock. The listing arrives from a worker and
/// the painter asks for the visible slice; this module never goes near the
/// network and never touches a pixel.
#[derive(Debug, Clone)]
pub struct FilePane {
    /// The listing, in the order the server sent it.
    entries: Vec<Row>,
    /// The rows as they are shown: filtered, sorted.
    view: Vec<Row>,
    /// The column the listing is sorted by.
    sort: SortColumn,
    /// Whether the **person** chose the sort — and not the pane's own
    /// default. The first click on the column that is already sorted does
    /// not reverse it; a click on the column the setting named does.
    sorted: bool,
    /// Whether the listing is in descending order.
    descending: bool,
    /// The name the filter holds — empty means "everything".
    filter: String,
    /// The selected entries, by id.
    selection: BTreeSet<usize>,
    /// The entry the cursor is on, by id.
    cursor: Option<usize>,
    /// Where a `Shift` selection starts — the cursor's place at the last
    /// plain move.
    anchor: Option<usize>,
    /// The first visible row.
    scroll: usize,
    /// Whether the hidden entries are shown.
    show_hidden: bool,
    /// Whether the owner column is shown.
    show_owner: bool,
    /// How the listing is drawn.
    view_mode: ViewMode,
}

impl Default for FilePane {
    fn default() -> Self {
        FilePane::new()
    }
}

impl FilePane {
    /// An empty pane.
    ///
    /// The hidden entries are **off** here, and the pane is built from the
    /// settings by [`FilePane::from_settings`] — where `sftp.hidden_files`
    /// decides. A pane built without the settings has no hidden files in it,
    /// because a listing of a hundred thousand entries that are mostly hidden
    /// is not the first thing a pane should show.
    pub fn new() -> FilePane {
        FilePane {
            entries: Vec::new(),
            view: Vec::new(),
            sort: SortColumn::Name,
            sorted: false,
            descending: false,
            filter: String::new(),
            selection: BTreeSet::new(),
            cursor: None,
            anchor: None,
            scroll: 0,
            show_hidden: false,
            show_owner: true,
            view_mode: ViewMode::Details,
        }
    }

    /// A pane configured from the settings.
    ///
    /// The four keys this pane is about — `sftp.hidden_files`,
    /// `sftp.default_sort`, `sftp.show_owner` and `sftp.view_mode` — are
    /// read here, and this is their **first reader**.
    pub fn from_settings(settings: &Settings) -> FilePane {
        let mut pane = FilePane::new();
        pane.show_hidden = settings.bool_or_default("sftp.hidden_files");
        pane.sort = SortColumn::parse(settings.str_or_default("sftp.default_sort"));
        // The setting **chose** the column, so a click on it reverses the
        // order — the same as a click on a column header.
        pane.sorted = true;
        pane.show_owner = settings.bool_or_default("sftp.show_owner");
        pane.view_mode = ViewMode::parse(settings.str_or_default("sftp.view_mode"));
        pane
    }

    /// A new listing.
    ///
    /// The selection, the cursor and the scroll are **gone**: they were about
    /// the entries of the listing that was there before, and this is a
    /// different directory.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.entries = entries
            .into_iter()
            .enumerate()
            .map(|(id, entry)| Row { id, entry })
            .collect();
        self.selection.clear();
        self.cursor = None;
        self.anchor = None;
        self.scroll = 0;
        self.rebuild();
    }

    /// A **re-listing** of the folder that is already on the screen.
    ///
    /// The difference from [`Self::set_entries`] is the **folder**: a new
    /// folder's rows say nothing about the old one's, so a new listing clears
    /// the selection. A folder that is **read again** — a transfer landed a
    /// file in it, a refresh was pressed — is the same folder, and the rows
    /// that are still in it are still the ones the person chose.
    ///
    /// The rows are matched by **name**, not by the pane's own id: the id is
    /// the entry's position in the listing, and a listing that gained a file
    /// moved every id after it.
    ///
    /// The cursor follows the same rule, and a row that is **gone** leaves the
    /// selection — it is not there to be chosen.
    pub fn relist(&mut self, entries: Vec<Entry>) {
        // The names the person chose, and the name the cursor was on, **before**
        // the listing is replaced.
        let chosen: Vec<String> = self
            .selection
            .iter()
            .filter_map(|id| self.entry_name(*id))
            .collect();
        let cursor_name = self.cursor.and_then(|id| self.entry_name(id));

        self.entries = entries
            .into_iter()
            .enumerate()
            .map(|(id, entry)| Row { id, entry })
            .collect();
        self.selection.clear();
        self.cursor = None;
        self.anchor = None;
        self.scroll = 0;
        self.rebuild();

        // The names that are **still there** are chosen again.
        for row in &self.entries {
            if chosen.iter().any(|name| name == &row.entry.name) {
                self.selection.insert(row.id);
            }
        }
        // And the cursor goes back to the row it was on, when that row is
        // still there.
        if let Some(name) = cursor_name {
            self.cursor = self
                .entries
                .iter()
                .find(|row| row.entry.name == name)
                .map(|row| row.id);
        }
        self.rebuild();
    }

    /// The name of the entry with this id, when the pane holds it.
    fn entry_name(&self, id: usize) -> Option<String> {
        self.entries
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.entry.name.clone())
    }

    /// Every row the pane shows — filtered and sorted.
    pub fn rows(&self) -> &[Row] {
        &self.view
    }

    /// The names of **every** entry the listing holds — filtered or not.
    ///
    /// ## Why the whole listing and not the pane's rows
    ///
    /// Because a question about a file that is **already there** has to see
    /// it: the pane's rows are the **shown** ones, and a hidden file is not
    /// shown. A question that asked about the pane's rows would not ask about
    /// a hidden file — and the file would be replaced without anybody being
    /// asked.
    pub fn entry_names(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|row| row.entry.name.clone())
            .collect()
    }

    /// **Whether this listing has nothing to show**.
    ///
    /// One rule for both browsers: the SFTP side tab and the Files tab's
    /// remote pane are two views over one listing, and an emptiness test
    /// written in either of them would be a second answer to "is this list
    /// empty". A filter that hides every row is a listing with nothing to
    /// show, which is what the pane's `rows` already means. What the empty
    /// listing **says** — the sentence and the remedy — is the front end's
    /// empty-state table, which asks this and nothing else.
    pub fn listing_is_empty(&self) -> bool {
        self.view.is_empty()
    }

    /// The **visible slice**: the `rows` rows from the scroll onwards.
    ///
    /// This is the whole of the virtualisation: a listing of a hundred
    /// thousand entries hands out a screenful at a time and the painter
    /// never holds the rest.
    pub fn visible(&self, rows: usize) -> &[Row] {
        if rows == 0 || self.view.is_empty() {
            return &[];
        }
        let start = self.scroll.min(self.view.len());
        let end = (start + rows).min(self.view.len());
        &self.view[start..end]
    }

    /// The column the listing is sorted by.
    pub fn sort_column(&self) -> SortColumn {
        self.sort
    }

    /// Sort by another column.
    ///
    /// The **same** column again reverses the order, which is what a click on
    /// a column header does; the sort is stable in both directions. The
    /// first click on the column the pane starts with does **not** reverse
    /// it — the pane has not been sorted by anybody yet, and a listing that
    /// comes out backwards the first time it is touched is a listing nobody
    /// trusts.
    pub fn sort_by(&mut self, column: SortColumn) {
        if self.sorted && self.sort == column {
            self.descending = !self.descending;
        } else {
            self.sort = column;
            self.descending = false;
            self.sorted = true;
        }
        self.rebuild();
    }

    /// Whether the listing is in descending order.
    pub fn is_descending(&self) -> bool {
        self.descending
    }

    /// Whether the hidden entries are shown.
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    /// Show or hide the hidden entries — the **setter** of
    /// [`FilePane::show_hidden`].
    ///
    /// It is here because the pane is built from the settings the **caller**
    /// handed over, and the model's own reader ([`FilePane::from_settings`])
    /// reads the schema's defaults. A pane that could only be configured from
    /// the schema could not be configured from the settings a caller was
    /// given.
    pub fn set_show_hidden(&mut self, show: bool) {
        self.show_hidden = show;
        self.rebuild();
    }

    /// The sort as a **state**: the column and the direction.
    ///
    /// The setter of the sort a person chose — the **remembered** one: the
    /// state file holds the column and the direction, and this is the one
    /// place that reads both back into the model.
    ///
    /// The direction is taken as it is and not turned around: the state says
    /// *"descending"*, and a state that said the opposite of what it means
    /// would be a state nobody can trust.
    pub fn set_sort_state(&mut self, column: SortColumn, descending: bool) {
        self.sort = column;
        self.descending = descending;
        self.sorted = true;
        self.rebuild();
    }

    /// Whether **anybody** chose the sort — the pane's own default does not
    /// count.
    ///
    /// It is the difference the state file keeps: `None` means *"the pane has
    /// not been sorted by anybody"*, which is not the same as *"sorted by the
    /// name"*.
    pub fn is_sorted(&self) -> bool {
        self.sorted
    }

    /// Sort by a column **without** the "the same column again reverses it"
    /// rule.
    ///
    /// The setting named the column, so it is the starting order and not a
    /// person's choice: a pane that started in the descending order because
    /// the file said so would be a listing nobody trusts.
    pub fn set_sort_column(&mut self, column: SortColumn) {
        self.sort = column;
        self.descending = false;
        self.sorted = true;
        self.rebuild();
    }

    /// Whether the owner column is shown — the **setter** of
    /// [`FilePane::show_owner`].
    pub fn set_show_owner(&mut self, show: bool) {
        self.show_owner = show;
    }

    /// Show or hide the hidden entries.
    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.rebuild();
    }

    /// The name the filter holds.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Filter by name — a case-insensitive substring, empty for "everything".
    ///
    /// The cursor is moved onto a row that is still there, because a cursor
    /// on a row that is not on the screen is a cursor nobody can see.
    pub fn set_filter(&mut self, needle: &str) {
        self.filter = needle.to_string();
        self.rebuild();
    }

    /// Move the cursor, and select the entry it lands on.
    pub fn move_cursor(&mut self, delta: i64) {
        if self.view.is_empty() {
            self.cursor = None;
            self.anchor = None;
            self.selection.clear();
            return;
        }
        let pos = self.cursor_pos().unwrap_or(0);
        let next = clamp(pos as i64 + delta, 0, self.view.len() as i64 - 1) as usize;
        self.set_cursor_pos(next);
        // A plain move selects what the cursor is on, and drops what was
        // selected before.
        self.selection.clear();
        if let Some(id) = self.cursor {
            self.selection.insert(id);
        }
        self.anchor = self.cursor;
    }

    /// Move the cursor and **extend** the selection from the anchor.
    pub fn extend_selection(&mut self, delta: i64) {
        if self.view.is_empty() {
            return;
        }
        let anchor = self.anchor.or(self.cursor).unwrap_or(0);
        let anchor_pos = self.view.iter().position(|r| r.id == anchor).unwrap_or(0);
        let from = self.cursor_pos().unwrap_or(anchor_pos);
        let next = clamp(from as i64 + delta, 0, self.view.len() as i64 - 1) as usize;
        self.set_cursor_pos(next);

        let (low, high) = if anchor_pos <= next {
            (anchor_pos, next)
        } else {
            (next, anchor_pos)
        };
        self.selection = self.view[low..=high].iter().map(|r| r.id).collect();
    }

    /// Toggle the entry under the cursor — the `Ctrl` gesture.
    pub fn toggle_selection(&mut self) {
        let Some(id) = self.cursor else {
            return;
        };
        if !self.selection.remove(&id) {
            self.selection.insert(id);
        }
        self.anchor = Some(id);
    }

    /// The **Insert** key of the Commander scheme: toggles the entry under the
    /// cursor and moves the cursor down, keeping the rest of the selection.
    pub fn toggle_selection_and_advance(&mut self) {
        self.toggle_selection();
        if let Some(pos) = self.cursor_pos() {
            if pos + 1 < self.view.len() {
                self.set_cursor_pos(pos + 1);
            }
        }
    }

    /// **Type to jump**: moves the cursor (and the selection) to the first
    /// entry whose name starts with `prefix`, ignoring case. `false` when
    /// nothing matches, and nothing moves.
    pub fn jump_to_prefix(&mut self, prefix: &str) -> bool {
        if prefix.is_empty() {
            return false;
        }
        let wanted: String = prefix.chars().flat_map(char::to_lowercase).collect();
        let found = self.view.iter().position(|row| {
            row.entry
                .name
                .chars()
                .flat_map(char::to_lowercase)
                .collect::<String>()
                .starts_with(&wanted)
        });
        let Some(pos) = found else {
            return false;
        };
        self.set_cursor_pos(pos);
        self.selection.clear();
        if let Some(id) = self.cursor {
            self.selection.insert(id);
        }
        self.anchor = self.cursor;
        true
    }

    /// Select every row that is on the screen.
    pub fn select_all(&mut self) {
        self.selection = self.view.iter().map(|r| r.id).collect();
    }

    /// A **click** on the row at visible index `index`.
    ///
    /// `index` is the row as the painter draws it — `scroll + index` in the
    /// view — and not an id: the row that is clicked and the row that is drawn
    /// have to be the same one. A click past the last row selects nothing and
    /// changes nothing.
    pub fn select_visible(&mut self, index: usize, mode: SelectMode) -> bool {
        self.select_at(self.scroll + index, mode)
    }

    /// A click on the row at **absolute** position `pos` of [`FilePane::rows`].
    ///
    /// The Files page draws and hit-tests the **whole** list (its `FilesRow`
    /// index is a position in `rows()`, and the page scrolls its own band), so
    /// it must not add the scroll again: `select_visible` is for the sidebar
    /// browser, whose rows are the window starting at the scroll.
    pub fn select_at(&mut self, pos: usize, mode: SelectMode) -> bool {
        let Some(id) = self.view.get(pos).map(|row| row.id) else {
            return false;
        };
        match mode {
            SelectMode::Plain => {
                self.cursor = Some(id);
                self.selection.clear();
                self.selection.insert(id);
                self.anchor = Some(id);
            }
            SelectMode::Toggle => {
                self.cursor = Some(id);
                if !self.selection.remove(&id) {
                    self.selection.insert(id);
                }
                self.anchor = Some(id);
            }
            SelectMode::Extend => {
                let anchor = self.anchor.or(self.cursor).unwrap_or(id);
                let anchor_pos = self
                    .view
                    .iter()
                    .position(|row| row.id == anchor)
                    .unwrap_or(pos);
                self.cursor = Some(id);
                let (low, high) = if anchor_pos <= pos {
                    (anchor_pos, pos)
                } else {
                    (pos, anchor_pos)
                };
                self.selection = self.view[low..=high].iter().map(|row| row.id).collect();
                self.anchor = Some(anchor);
            }
        }
        true
    }

    /// The **visible index** of the cursor, or `None` when it is off the view.
    ///
    /// The `Enter` key opens the row under the cursor and the browser's rows
    /// are visible-indexed, so this is the one conversion between the two.
    pub fn cursor_index(&self) -> Option<usize> {
        let pos = self.cursor_pos()?;
        Some(pos.saturating_sub(self.scroll))
    }

    /// The **entry** at visible index `index`, with the model's id.
    pub fn row_at_visible(&self, index: usize) -> Option<&Row> {
        self.view.get(self.scroll + index)
    }

    /// Select everything that is **not** selected.
    pub fn invert(&mut self) {
        for row in &self.view {
            if !self.selection.remove(&row.id) {
                self.selection.insert(row.id);
            }
        }
    }

    /// The entry the cursor is on.
    pub fn cursor(&self) -> Option<&Row> {
        let id = self.cursor?;
        self.view.iter().find(|r| r.id == id)
    }

    /// Whether the entry with this id is selected.
    pub fn is_selected(&self, id: usize) -> bool {
        self.selection.contains(&id)
    }

    /// How many of the **visible** rows are selected.
    ///
    /// The count is of the rows on the screen: a selection that names an
    /// entry the filter has hidden is not a selection a person can see.
    pub fn selection_len(&self) -> usize {
        self.view
            .iter()
            .filter(|r| self.selection.contains(&r.id))
            .count()
    }

    /// How many entries of the listing are hidden (whether they are shown or
    /// not): the status line says `5 hidden`.
    pub fn hidden_count(&self) -> usize {
        self.entries.iter().filter(|r| r.entry.is_hidden()).count()
    }

    /// The total size, in bytes, of the selected **files** (a folder has no
    /// size of its own).
    pub fn selected_bytes(&self) -> u64 {
        self.view
            .iter()
            .filter(|r| self.selection.contains(&r.id) && !r.entry.kind.is_dir())
            .map(|r| r.entry.size)
            .sum()
    }

    /// The first visible row.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Scroll so that the first visible row is `top`.
    pub fn scroll_to(&mut self, top: usize) {
        self.scroll = top.min(self.view.len());
    }

    /// Scroll by `delta` rows.
    pub fn scroll_by(&mut self, delta: i64) {
        let next = self.scroll as i64 + delta;
        self.scroll = clamp(next, 0, self.view.len() as i64) as usize;
    }

    /// Scroll so that the cursor is on the screen.
    pub fn ensure_cursor_visible(&mut self, rows: usize) {
        if rows == 0 {
            return;
        }
        let Some(pos) = self.cursor_pos() else {
            return;
        };
        if pos < self.scroll {
            self.scroll = pos;
        } else if pos >= self.scroll + rows {
            self.scroll = pos + 1 - rows;
        }
    }

    /// How the listing is drawn.
    pub fn view_mode(&self) -> ViewMode {
        self.view_mode
    }

    /// Choose how the listing is drawn.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
    }

    /// What to say about a view mode that is **not drawn yet**.
    ///
    /// `None` for the details view, which is drawn; a
    /// sentence for the other two, so that a person who asks for the list
    /// view is told that it is not there instead of being shown the details
    /// view and left to guess.
    ///
    /// The sentences are **the catalogue's**: they are a person's words even
    /// though these views are not drawn yet.
    pub fn view_mode_note(&self) -> Option<String> {
        match self.view_mode {
            ViewMode::Details => None,
            ViewMode::List => Some(emuterra_session::tr!("files.list-view-not-drawn")),
            ViewMode::LargeIcons => Some(emuterra_session::tr!("files.large-icons-view-not-drawn")),
        }
    }

    /// Whether the owner column is shown.
    pub fn show_owner(&self) -> bool {
        self.show_owner
    }

    /// The owner's column: `uid:gid`, and the name when there is one.
    ///
    /// `None` when the setting is off or the server sent no owner — the
    /// column is a **column**, and a column with nothing in it is not drawn.
    pub fn owner_label(&self, entry: &Entry) -> Option<String> {
        if !self.show_owner {
            return None;
        }
        let owner = entry.owner.as_ref()?;
        let name = owner.user.as_ref().or(owner.group.as_ref());
        Some(match name {
            Some(name) => format!("{}:{} ({})", owner.uid, owner.gid, name),
            None => format!("{}:{}", owner.uid, owner.gid),
        })
    }

    /// Whether this entry is one of the **faded** ones.
    ///
    /// The hidden entries are the faded ones — the colour itself belongs to
    /// the painter, and this is the whole of the decision.
    pub fn is_faded(&self, entry: &Entry) -> bool {
        entry.is_hidden()
    }

    /// The **paths** of the selection — the copy.
    ///
    /// The names are the pane's own and they came from a **server**, so the
    /// ones that may not become a path component are **refused with a
    /// reason** and the rest are carried — a name is data, never a command
    /// and never a fragment of one.
    ///
    /// The rule is [`emuterra_core::copy`]'s, because the command line's
    /// `cp` must answer the same question the same way.
    pub fn copy_paths(&self, directory: &str) -> emuterra_core::copy::CopyPlan {
        let names: Vec<String> = self
            .rows()
            .iter()
            .filter(|row| self.is_selected(row.id))
            .map(|row| row.entry.name.clone())
            .collect();
        emuterra_core::copy::selection_paths(&names, directory)
    }

    // ── the internals ───────────────────────────────────────────────────────

    /// Rebuild the view: filter, then sort.
    fn rebuild(&mut self) {
        let filter = self.filter.to_lowercase();
        let show_hidden = self.show_hidden;
        let mut view: Vec<Row> = self
            .entries
            .iter()
            .filter(|r| show_hidden || !r.entry.is_hidden())
            .filter(|r| filter.is_empty() || r.entry.name.to_lowercase().contains(&filter))
            .cloned()
            .collect();

        let column = self.sort;
        let descending = self.descending;
        view.sort_by(|a, b| {
            // The directories first, whatever the column is.
            let dirs = b.entry.kind.is_dir().cmp(&a.entry.kind.is_dir());
            if dirs != Ordering::Equal {
                return dirs;
            }
            let by = match column {
                SortColumn::Name => cmp_names(&a.entry.name, &b.entry.name),
                SortColumn::Size => a.entry.size.cmp(&b.entry.size),
                SortColumn::Date => cmp_dates(a.entry.modified, b.entry.modified),
                SortColumn::Type => a.entry.type_name().cmp(&b.entry.type_name()),
            };
            if descending {
                by.reverse()
            } else {
                by
            }
        });

        self.view = view;
        if self.scroll > self.view.len() {
            self.scroll = self.view.len();
        }
        // The cursor has to be on a row that is there.
        if let Some(id) = self.cursor {
            if !self.view.iter().any(|r| r.id == id) {
                self.cursor = self.view.first().map(|r| r.id);
            }
        }
    }

    /// The cursor's position in the view, if the cursor is on a row.
    /// The **absolute** position of the cursor in [`FilePane::rows`] (the
    /// Files page's own index space), or `None` when it is off the view.
    pub fn cursor_pos(&self) -> Option<usize> {
        let id = self.cursor?;
        self.view.iter().position(|r| r.id == id)
    }

    /// Put the cursor on the row at `pos`.
    fn set_cursor_pos(&mut self, pos: usize) {
        self.cursor = self.view.get(pos).map(|r| r.id);
    }
}

/// Compare two names **naturally** and without case: a run of digits is
/// compared as a number, so `file2` comes before `file11`.
///
/// Equal numbers with different spellings (`01` and `1`) fall back to the
/// shorter run first, so the order stays total and stable.
pub fn cmp_names(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().flat_map(char::to_lowercase).peekable();
    let mut right = b.chars().flat_map(char::to_lowercase).peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut run_a = String::new();
                while let Some(c) = left.next_if(char::is_ascii_digit) {
                    run_a.push(c);
                }
                let mut run_b = String::new();
                while let Some(c) = right.next_if(char::is_ascii_digit) {
                    run_b.push(c);
                }
                let trimmed_a = run_a.trim_start_matches('0');
                let trimmed_b = run_b.trim_start_matches('0');
                let by = trimmed_a
                    .len()
                    .cmp(&trimmed_b.len())
                    .then_with(|| trimmed_a.cmp(trimmed_b))
                    .then_with(|| run_a.len().cmp(&run_b.len()));
                if by != Ordering::Equal {
                    return by;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                left.next();
                right.next();
            }
        }
    }
}

/// Compare two modification times, with the ones that have none **last**.
fn cmp_dates(a: Option<i64>, b: Option<i64>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.cmp(&y),
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
    }
}

/// A number inside a range, without the `usize` underflow.
fn clamp(value: i64, low: i64, high: i64) -> i64 {
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

/// The server's entry as the pane's model wants it — the **one** conversion
/// everything uses.
///
/// The owner is set only when the server sent **both** ids: a uid alone
/// would pair with an invented group `0` (root's), and the owner column
/// would name a group the server never said.
pub fn entry_from_remote(entry: RemoteEntry) -> Entry {
    let kind = match entry.kind {
        RemoteEntryKind::Directory => EntryKind::Directory,
        RemoteEntryKind::File => EntryKind::File,
        RemoteEntryKind::Symlink => EntryKind::Symlink,
        RemoteEntryKind::Other => EntryKind::Other,
    };
    let owner = match (entry.uid, entry.gid) {
        (Some(uid), Some(gid)) => Some(Owner {
            uid,
            gid,
            user: None,
            group: None,
        }),
        _ => None,
    };
    Entry {
        name: entry.name,
        kind,
        size: entry.size,
        modified: entry.modified,
        owner,
        hidden: false,
        permissions: entry.permissions,
    }
}

#[cfg(test)]
mod remote_entry_tests {
    use super::*;

    fn remote(uid: Option<u32>, gid: Option<u32>) -> RemoteEntry {
        RemoteEntry {
            name: "a".to_string(),
            kind: RemoteEntryKind::File,
            size: 3,
            modified: Some(7),
            uid,
            gid,
            permissions: None,
            target: None,
        }
    }

    #[test]
    fn a_uid_without_a_gid_gives_no_owner() {
        assert_eq!(entry_from_remote(remote(Some(1000), None)).owner, None);
        assert_eq!(entry_from_remote(remote(None, Some(100))).owner, None);
    }

    #[test]
    fn both_ids_give_the_owner_and_the_rest_is_carried() {
        let entry = entry_from_remote(remote(Some(1000), Some(100)));
        assert_eq!(
            entry.owner,
            Some(Owner {
                uid: 1000,
                gid: 100,
                user: None,
                group: None
            })
        );
        assert_eq!(
            (entry.size, entry.modified, entry.kind),
            (3, Some(7), EntryKind::File)
        );
    }
}

#[cfg(test)]
mod second_pass_tests {
    use super::*;

    #[test]
    fn names_sort_naturally_and_without_case() {
        let mut names = vec!["file11", "File2", "file1", "file02", "a", "B"];
        names.sort_by(|a, b| cmp_names(a, b));
        assert_eq!(names, ["a", "B", "file1", "File2", "file02", "file11"]);
        // 01 and 1 are the same number: the order stays total.
        assert_ne!(cmp_names("x01", "x1"), Ordering::Equal);
        assert_eq!(cmp_names("x1", "x1"), Ordering::Equal);
        assert_eq!(cmp_names("x2", "x11"), Ordering::Less);
    }

    #[test]
    fn the_pane_lists_a_two_before_an_eleven_with_the_folders_first() {
        let mut pane = FilePane::new();
        pane.set_entries(vec![
            Entry::file("log11"),
            Entry::dir("zeta"),
            Entry::file("log2"),
        ]);
        let names: Vec<&str> = pane.rows().iter().map(|r| r.entry.name.as_str()).collect();
        assert_eq!(names, ["zeta", "log2", "log11"]);
    }

    #[test]
    fn the_permissions_of_a_listing_are_carried_to_the_entry() {
        let entry = entry_from_remote(RemoteEntry {
            name: "a".to_string(),
            kind: RemoteEntryKind::File,
            size: 1,
            modified: None,
            uid: None,
            gid: None,
            permissions: Some(0o100644),
            target: None,
        });
        assert_eq!(entry.permissions, Some(0o100644));
    }

    #[test]
    fn the_status_counts_are_the_listings_own() {
        let mut pane = FilePane::new();
        let mut a = Entry::file("a");
        a.size = 100;
        let mut b = Entry::file(".b");
        b.size = 50;
        pane.set_entries(vec![a, b, Entry::dir("d")]);
        assert_eq!(pane.hidden_count(), 1);
        pane.select_all();
        // The hidden file is not shown, so it is not selected or counted.
        assert_eq!(pane.selection_len(), 2);
        assert_eq!(pane.selected_bytes(), 100);
        pane.set_show_hidden(true);
        pane.select_all();
        assert_eq!(pane.selected_bytes(), 150);
    }
}
