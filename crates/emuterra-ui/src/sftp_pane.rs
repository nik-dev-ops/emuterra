//! The SFTP **side tab**'s pane — what the browser shows and what it says.
//!
//! ## What this is
//!
//! The **window's** half of the browser: the pane's model
//! ([`crate::file_pane::FilePane`]), the worker that fetches the listings
//! ([`crate::sftp_worker`]), the folder the pane is in, and the **sentences**
//! the pane owes the person.
//!
//! ## The three sentences, and why they are here
//!
//! 1. a listing that was **cut** at `transfer.file_list_limit` says it was
//!    cut — [`SftpPane::note`];
//! 2. a server that **stopped answering** says *"the server stopped
//!    answering"* and not *"listing…"* for ever — the fault is **named**
//!    ([`SftpFault`](emuterra_core::sftp::SftpFault)) and the sentence is
//!    derived from the name;
//! 3. a **symbolic link** is drawn as `->` with its target — the target is
//!    read for the links and for nothing else.
//!
//! ## What is remembered, and where
//!
//! The last remote folder **per alias**, and the column widths and the sort
//! **per pane kind**. Both live in [`emuterra_session::sftp_state`] — a file
//! of its own, and **not** `bookmarks.toml`: a `cd` is not an edit of a
//! bookmark.

use std::collections::BTreeMap;
use std::path::PathBuf;

use emuterra_core::sftp::{RemoteEntry, SftpFault, TimeoutKind};
use emuterra_session::sftp_state::SftpState;

use crate::file_pane::{
    Entry, EntryKind, FilePane, ListingState, RemoteSide, SortColumn, ViewMode,
};
use crate::sftp_worker::{SftpEvent, SftpWorker};

/// The settings the SFTP pane reads.
///
/// The keys are read through the schema, and this is their **first product
/// reader**: `sftp.remote_start_dir` and `sftp.follow_terminal_cwd` had none
/// before.
#[derive(Debug, Clone)]
pub struct SftpSettings {
    /// The client's own configuration (the request size, the windows and the
    /// listing's limit) — read from the schema by the core's own reader.
    pub client: emuterra_core::sftp::SftpClientConfig,
    /// `ssh.sftp_subsystem` — `false` means the `sftp-server` program through
    /// `exec` instead of the subsystem.
    pub subsystem: bool,
    /// `sftp.remote_start_dir` — `cwd`, `home` or `/`.
    pub remote_start_dir: String,
    /// `sftp.follow_terminal_cwd` — whether the pane follows the working
    /// directory the terminal reports.
    pub follow_terminal_cwd: bool,
    /// `sftp.parent_key` — the sequence that goes up.
    pub parent_key: String,
    /// `sftp.refresh_key` — the sequence that lists again.
    pub refresh_key: String,
    /// `sftp.hidden_files` — whether the hidden entries are shown.
    pub hidden_files: bool,
    /// `sftp.default_sort` — the column the listing is sorted by.
    pub default_sort: String,
    /// `sftp.show_owner` — whether the owner column is shown.
    pub show_owner: bool,
    /// `sftp.view_mode` — how the listing is drawn.
    pub view_mode: String,
    /// Where the remembered state lives — `None` means "remember nothing".
    pub state_path: Option<PathBuf>,
}

impl Default for SftpSettings {
    /// The **schema's** defaults — read out of the schema and not written out
    /// here.
    fn default() -> SftpSettings {
        SftpSettings::from_settings(&emuterra_session::Settings::default())
    }
}

impl SftpSettings {
    /// The settings, read out of the schema.
    pub fn from_settings(settings: &emuterra_session::Settings) -> SftpSettings {
        SftpSettings {
            client: emuterra_core::sftp::SftpClientConfig::from_settings(settings),
            subsystem: settings.bool_or_default("ssh.sftp_subsystem"),
            remote_start_dir: settings
                .str_or_default("sftp.remote_start_dir")
                .trim()
                .to_string(),
            follow_terminal_cwd: settings.bool_or_default("sftp.follow_terminal_cwd"),
            parent_key: settings
                .str_or_default("sftp.parent_key")
                .trim()
                .to_string(),
            refresh_key: settings
                .str_or_default("sftp.refresh_key")
                .trim()
                .to_string(),
            hidden_files: settings.bool_or_default("sftp.hidden_files"),
            default_sort: settings
                .str_or_default("sftp.default_sort")
                .trim()
                .to_string(),
            show_owner: settings.bool_or_default("sftp.show_owner"),
            view_mode: settings.str_or_default("sftp.view_mode").trim().to_string(),
            state_path: None,
        }
    }

    /// The same settings, with the state file named.
    pub fn with_state_path(mut self, path: Option<PathBuf>) -> SftpSettings {
        self.state_path = path;
        self
    }

    /// The directory the pane starts in, for a session whose working directory
    /// is **not** known.
    ///
    /// `sftp.remote_start_dir` names the rule: `cwd` is the terminal's own
    /// working directory (and the server's home directory when the terminal has
    /// not said), `home` is the server's home directory and `/` is the root.
    ///
    /// ## Why the fallback is `.` and not `~`
    ///
    /// SFTP servers do **not** expand `~`: OpenSSH's `sftp-server` treats it as
    /// a relative name, and an `OPENDIR ~` comes back `STATUS`. `.` is the
    /// protocol's own word for the home directory a session starts in (every
    /// SFTP path is relative to it), and it is what OpenSSH's own `sftp` asks
    /// for first. The shell's `OSC 7` path, when it has reported one, is still
    /// preferred: it is where the person actually is.
    pub fn start_dir(&self, cwd: Option<&str>) -> String {
        match self.remote_start_dir.as_str() {
            "home" => ".".to_string(),
            "/" => "/".to_string(),
            _ => cwd.unwrap_or(".").to_string(),
        }
    }
}

/// How many rows the pane hands to the painter.
///
/// The pane is a **virtualised** list, and the painter draws the rows that fit
/// under the two lines of the sidebar — the number here is the number the
/// model hands out, and the painter's own layout clips it to what fits.
pub const SFTP_VIEW_ROWS: usize = 1000;

/// One row of the pane, as the painter wants it.
///
/// ## Why the painter gets a **row** and not the model
///
/// The painter must not walk the model and decide for itself, because the row
/// that is drawn and the row that is clicked have to be the same row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneRow {
    /// The name, as the server wrote it.
    pub name: String,
    /// What it is.
    pub kind: EntryKind,
    /// Its size in bytes.
    pub size: u64,
    /// Its modification time, in seconds since the epoch.
    pub modified: Option<i64>,
    /// The owner column — `uid:gid (name)` — when the pane shows it.
    pub owner: Option<String>,
    /// The permission bits, when the server sent them.
    pub permissions: Option<u32>,
    /// The **target** of a symbolic link.
    pub target: Option<String>,
    /// Whether the entry is one of the **faded** ones (the hidden ones).
    pub faded: bool,
    /// Whether the entry is selected.
    pub selected: bool,
}

/// The SFTP pane: the model, the worker and the sentences.
pub struct SftpPane {
    /// The pane's model — the pure half.
    pane: FilePane,
    /// The settings the pane reads.
    settings: SftpSettings,
    /// The directory the pane is in.
    path: String,
    /// The **alias** of the session this pane belongs to — the session's
    /// identity, and the key the remembered folder is stored under.
    alias: Option<String>,
    /// The worker, when the session has a remote side.
    worker: Option<SftpWorker>,
    /// The state of the session's **remote side**: local, still connecting, or
    /// a remote one that is not connected (a failed or ended connect).
    ///
    /// The pane then says so and not "this session is local" —
    /// and a pane opened from a host is never local.
    remote_side: RemoteSide,
    /// Whether the remote side is reached over SCP (`sftp.mode`): the header
    /// shows the badge and the actions SCP cannot do say so.
    scp: bool,
    /// Whether the channel runs through `sudo`: the header shows the `sudo`
    /// badge in the warning colour.
    sudo: bool,
    /// Whether a listing is being waited for.
    listing: bool,
    /// When the listing being waited for was asked: the clock of the load bar
    /// and of *Still waiting for host*.
    listing_since: Option<std::time::Instant>,
    /// The paths whose answers the person **cancelled** and that have not
    /// arrived yet: each is dropped once, when it does.
    cancelled: Vec<String>,
    /// The fault of the last listing, when it failed.
    fault: Option<SftpFault>,
    /// Whether the last listing was cut, and how many entries it shows.
    truncated: bool,
    /// Whether the folder the pane holds is **out of date**.
    ///
    /// A transfer that finished on this pane's host wrote into a folder the
    /// pane may be holding a cached listing of — and when the person is
    /// looking at **another** host, the answer is not to list a folder nobody
    /// can see but to remember that it must be listed when they come back.
    stale: bool,
    /// How many entries the cut listing showed.
    shown: usize,
    /// The path of the listing that is **on the screen**.
    ///
    /// The pane's own `path` is the folder it is *asking about*, and it
    /// changes the moment a request goes out — so it cannot say whether the
    /// listing that arrives is a **new folder** (the rows of another place,
    /// and the selection of this one means nothing there) or the **same folder
    /// read again** (a transfer landed a file in it, and the rows that are
    /// still in it are still the ones the person chose).
    ///
    /// This is the path the **displayed** listing belongs to, and it is what
    /// tells the two apart.
    shown_path: Option<String>,
    /// The **target** of every symbolic link in the last listing, by name.
    ///
    /// The pane's model has no field for it — the model is a list of entries
    /// and a link's target is a fact about the **link**, not about the row —
    /// so the pane keeps it beside the model and hands it to the painter with
    /// the row.
    targets: BTreeMap<String, String>,
    /// The folder the pane was in before a **typed** path was opened, while
    /// that path's answer is awaited (Files second pass, part 1).
    ///
    /// A typed path that the server refuses puts this folder back and says why
    /// ([`SftpPane::path_error`]); a path the pane walked to by a click is not
    /// a typo and keeps the failure block.
    typed_from: Option<String>,
    /// Why the last **typed** path was refused, in the catalogue's words.
    path_error: Option<String>,
}

impl std::fmt::Debug for SftpPane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SftpPane")
            .field("path", &self.path)
            .field("alias", &self.alias)
            .field("listing", &self.listing)
            .field("remote", &self.worker.is_some())
            .finish()
    }
}

impl SftpPane {
    /// A pane with **no** remote side.
    ///
    /// The sentence it shows is the honest one — *"there is no remote side"* —
    /// and not an empty list, because an empty list says "there is nothing
    /// here" about a directory that was never read.
    pub fn new(settings: SftpSettings) -> SftpPane {
        let mut pane = FilePane::new();
        // The four keys the pane's model reads are read **here**, from the
        // settings the caller handed over — the caller's settings are the
        // ones the person wrote, and the model's own reader reads the
        // schema's defaults.
        pane.set_show_hidden(settings.hidden_files);
        pane.set_sort_column(SortColumn::parse(&settings.default_sort));
        pane.set_show_owner(settings.show_owner);
        pane.set_view_mode(ViewMode::parse(&settings.view_mode));
        SftpPane {
            pane,
            settings,
            path: String::new(),
            alias: None,
            worker: None,
            remote_side: RemoteSide::Local,
            scp: false,
            sudo: false,
            listing: false,
            listing_since: None,
            cancelled: Vec::new(),
            fault: None,
            truncated: false,
            stale: false,
            shown: 0,
            shown_path: None,
            targets: BTreeMap::new(),
            typed_from: None,
            path_error: None,
        }
    }

    /// The pane of a session that **has** a remote side.
    pub fn with_worker(
        settings: SftpSettings,
        worker: SftpWorker,
        alias: Option<String>,
    ) -> SftpPane {
        let mut pane = SftpPane::new(settings);
        pane.worker = Some(worker);
        pane.alias = alias;
        pane
    }

    /// Marks the pane's remote side as SCP.
    pub fn set_scp(&mut self, scp: bool) {
        self.scp = scp;
    }

    /// Marks the pane's channel as running through `sudo`.
    pub fn set_sudo(&mut self, sudo: bool) {
        self.sudo = sudo;
    }

    /// Whether the channel runs through `sudo`.
    pub fn is_sudo(&self) -> bool {
        self.sudo
    }

    /// Whether the remote side is reached over SCP.
    pub fn is_scp(&self) -> bool {
        self.scp
    }

    /// The directory the pane is in.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The alias of the session the pane belongs to.
    pub fn alias(&self) -> Option<&str> {
        self.alias.as_deref()
    }

    /// Records the state of the session's **remote side**: local, still
    /// connecting, or a remote one that is not connected.
    pub fn set_remote_side(&mut self, side: RemoteSide) {
        self.remote_side = side;
    }

    /// The state of the session's **remote side** this pane stands for.
    pub fn remote_side(&self) -> RemoteSide {
        self.remote_side
    }

    /// Whether this pane has a remote side at all.
    pub fn has_remote(&self) -> bool {
        self.worker.is_some()
    }

    /// The pane's model — for the tests and for the keys.
    pub fn model(&mut self) -> &mut FilePane {
        &mut self.pane
    }

    /// The **worker**, for the window's drain.
    pub fn worker_mut(&mut self) -> Option<&mut SftpWorker> {
        self.worker.as_mut()
    }

    /// Moves the browser's first row by `delta` (positive = down).
    pub fn scroll_by(&mut self, delta: i64) -> bool {
        let before = self.pane.scroll();
        self.pane.scroll_by(delta);
        self.pane.scroll() != before
    }

    /// The index of the **first shown row** — the pane's scroll.
    ///
    /// The scrollbar's thumb needs it: the pane scrolls (the wheel and the keys
    /// do), and without this number nothing on the screen says **where in the
    /// listing** the person is.
    pub fn scroll(&self) -> usize {
        self.pane.scroll()
    }

    /// How many rows the listing holds — the rows it shows, filtered and sorted.
    ///
    /// The thumb's **length** needs this: it is the share of the listing that is
    /// on the screen, and a share of what? The listing.
    pub fn total(&self) -> usize {
        self.pane.rows().len()
    }

    /// The rows the pane shows — the **visible slice** of the model.
    pub fn rows(&self, rows: usize) -> Vec<PaneRow> {
        self.pane
            .visible(rows)
            .iter()
            .map(|row| PaneRow {
                name: row.entry.name.clone(),
                kind: row.entry.kind,
                size: row.entry.size,
                modified: row.entry.modified,
                owner: self.pane.owner_label(&row.entry),
                permissions: row.entry.permissions,
                target: self.targets.get(&row.entry.name).cloned(),
                faded: self.pane.is_faded(&row.entry),
                selected: self.pane.is_selected(row.id),
            })
            .collect()
    }

    /// The **sentence** the pane shows.
    ///
    /// ## The order of the rules
    ///
    /// * **no remote side** — the session is local, and there is nothing to
    ///   list;
    /// * **still connecting** — a connect is running, and the files appear
    ///   when it is connected;
    /// * **not connected** — the session is a remote one whose connect failed
    ///   or whose channel ended;
    /// * **listing…** — a listing is on its way, and the pane must say so
    ///   rather than show the last listing as if it were the new one;
    /// * **the fault** — the server stopped answering, and the sentence is the
    ///   fault's own;
    /// * **the listing was cut** — the pane shows part of a directory and
    ///   says so;
    /// * **this directory is empty** — a directory with nothing in it.
    ///
    /// ## Every state but the cut is the table's
    ///
    /// The empty, loading and error sentences come from
    /// [`crate::empty_states`]: the SFTP side tab and the Files tab's remote
    /// pane are two views over **one** listing, and they read **one** row.
    /// The cut is not one of the three states — the listing is there and only
    /// part of it is — so it keeps its own sentence beside the table.
    pub fn note(&self) -> String {
        self.note_at(std::time::Instant::now())
    }

    /// [`SftpPane::note`] at `now`: the clock is a parameter so a test can say
    /// how long the listing has been waited for.
    pub fn note_at(&self, now: std::time::Instant) -> String {
        if self.worker.is_none() {
            return match self.remote_side {
                RemoteSide::Connecting => emuterra_session::tr!("empty-states.sftp-connecting"),
                RemoteSide::NotConnected => {
                    emuterra_session::tr!("empty-states.sftp-not-connected")
                }
                RemoteSide::Local => state_note(crate::empty_states::empty_state(
                    crate::empty_states::ListId::SftpTab,
                )),
            };
        }
        if self.listing {
            if self.load_phase(now).is_slow() {
                return crate::file_state::still_waiting(self.alias.as_deref());
            }
            // A listing in flight says nothing in words: the old rows dim, the
            // bar runs, and skeleton rows follow after a second.
            return String::new();
        }
        // A failed listing is drawn as a **state block** (title, reason, remedy,
        // Retry, Details), and the status line has nothing to add to it.
        if self.fault.is_some() {
            return String::new();
        }
        if self.truncated {
            let shown = self.shown.to_string();
            return emuterra_session::tr!("sftp-pane.listing-cut", "count" => &shown);
        }
        crate::file_pane::empty_state(&self.pane, crate::empty_states::ListId::RemoteListing)
            .map(state_note)
            .unwrap_or_default()
    }

    /// How far the wait for the listing has got, at `now`.
    pub fn load_phase(&self, now: std::time::Instant) -> crate::file_state::LoadPhase {
        if self.listing {
            crate::file_state::LoadPhase::of(self.listing_since.or(Some(now)), now)
        } else {
            crate::file_state::LoadPhase::Idle
        }
    }

    /// Whether skeleton rows are drawn at `now`: a listing is waited for, the
    /// pane has no old rows to keep, and a second has passed.
    pub fn skeleton_at(&self, now: std::time::Instant) -> bool {
        self.listing
            && self.pane.rows().is_empty()
            && crate::file_state::LoadPhase::skeleton_visible(self.listing_since, now)
    }

    /// When the listing being waited for was asked.
    pub fn listing_since(&self) -> Option<std::time::Instant> {
        self.listing_since
    }

    /// The fault of the last listing, when it failed.
    pub fn fault(&self) -> Option<&SftpFault> {
        self.fault.as_ref()
    }

    /// The failed listing as a block a person can act on, or `None`.
    pub fn state_block(&self) -> Option<crate::file_state::StateBlock> {
        self.fault.as_ref().map(|fault| {
            crate::file_state::StateBlock::from_fault(fault, &self.path, self.alias.as_deref())
        })
    }

    /// Stops waiting for the listing: the pane says so, and offers Retry. An
    /// answer that arrives later is **dropped**.
    pub fn cancel_listing(&mut self) -> bool {
        if !self.listing {
            return false;
        }
        self.listing = false;
        self.listing_since = None;
        // The request is still out: its answer is dropped when it arrives.
        self.cancelled.push(self.path.clone());
        self.fault = Some(SftpFault::Other(emuterra_session::tr!(
            "sftp-pane.cancelled"
        )));
        true
    }

    /// What the listing is doing — the fact the Files tab's remote pane shows
    /// beside this one.
    pub fn listing_state(&self) -> ListingState {
        if self.listing {
            ListingState::Loading
        } else if self.fault.is_some() {
            ListingState::Failed
        } else {
            ListingState::Ready
        }
    }

    /// Whether the pane is waiting for a listing.
    pub fn is_listing(&self) -> bool {
        self.listing
    }

    /// Opens a directory.
    ///
    /// The pane says *"listing…"* **before** the worker is asked, so the very
    /// next frame says so: a pane that says nothing until the answer arrives
    /// is a pane that looks broken.
    pub fn open(&mut self, path: &str) {
        // The folder the pane is about to read **is** the answer: whatever
        // made the old one stale is settled by asking again.
        self.stale = false;
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.path = path.to_string();
        self.listing = true;
        self.listing_since = Some(std::time::Instant::now());
        self.fault = None;
        self.truncated = false;
        self.typed_from = None;
        self.path_error = None;
        if let Some(worker) = &self.worker {
            if !worker.list(path) {
                // The worker is gone: the pane cannot list anything, and
                // saying *"listing…"* for ever would be a lie.
                self.listing = false;
                self.listing_since = None;
                self.fault = Some(SftpFault::Other(emuterra_session::tr!(
                    "sftp-pane.worker-gone"
                )));
            }
        }
    }

    /// Opens a path a person **typed** in the path box.
    ///
    /// The same as [`SftpPane::open`], except that a refusal does not leave the
    /// pane in a folder that is not there: the folder before it is put back and
    /// the reason is kept for the box ([`SftpPane::path_error`]), so the typed
    /// text can stay where it is and be corrected.
    pub fn open_typed(&mut self, path: &str) {
        let before = self.path.clone();
        self.open(path);
        if self.path != before {
            self.typed_from = Some(before);
        }
    }

    /// Why the last typed path was refused, when it was.
    pub fn path_error(&self) -> Option<&str> {
        self.path_error.as_deref()
    }

    /// Forgets the refusal (the person is typing again).
    pub fn clear_path_error(&mut self) {
        self.path_error = None;
    }

    /// Lists the current directory again.
    pub fn refresh(&mut self) {
        let path = self.path.clone();
        if !path.is_empty() {
            self.open(&path);
        }
    }

    /// Says that the folder the pane holds is no longer what the server has.
    ///
    /// Nothing is asked of the server now: the pane may not even be showing,
    /// and a listing that waits for a network nobody is looking at is the
    /// work, not the fact.
    pub fn mark_stale(&mut self) {
        self.stale = true;
    }

    /// Whether the pane's folder is out of date — and the mark is spent.
    ///
    /// One question, one answer: the caller that restores the pane from the
    /// stash asks this, and a pane that was refreshed by hand in the meantime
    /// is not refreshed twice.
    pub fn take_stale(&mut self) -> bool {
        std::mem::take(&mut self.stale)
    }

    /// Goes **up** — to the parent of the current directory.
    ///
    /// The root is the root: there is no parent of `/`, and a pane that went
    /// up from `/` would show a path that does not exist.
    pub fn up(&mut self) {
        let parent = parent_of(&self.path);
        if parent != self.path {
            self.open(&parent);
        }
    }

    /// Applies what the worker answered.
    ///
    /// The answer names the path it belongs to, and an answer for a path the
    /// pane is **not** in is dropped: a person who clicked twice asked for two
    /// directories, and the first answer must not land in the second.
    pub fn apply(&mut self, event: SftpEvent) -> bool {
        // An answer the person cancelled is dropped, once.
        if let SftpEvent::Listing { path, .. } | SftpEvent::Failed { path, .. } = &event {
            if let Some(at) = self.cancelled.iter().position(|p| p == path) {
                self.cancelled.remove(at);
                return false;
            }
        }
        match event {
            SftpEvent::Listing {
                path,
                entries,
                truncated,
            } => {
                if path != self.path {
                    return false;
                }
                self.listing = false;
                self.listing_since = None;
                self.fault = None;
                self.typed_from = None;
                self.path_error = None;
                self.truncated = truncated;
                self.shown = entries.len();
                self.targets = entries
                    .iter()
                    .filter_map(|entry| {
                        entry
                            .target
                            .clone()
                            .map(|target| (entry.name.clone(), target))
                    })
                    .collect();
                // The **same folder read again** keeps the rows that are still
                // in it chosen; a **new folder** is a new listing, and the
                // selection of another place says nothing here.
                if self.shown_path.as_deref() == Some(path.as_str()) {
                    self.pane
                        .relist(entries.into_iter().map(entry_of).collect());
                } else {
                    self.pane
                        .set_entries(entries.into_iter().map(entry_of).collect());
                }
                self.shown_path = Some(path);
                true
            }
            SftpEvent::Failed { path, fault } => {
                if path != self.path {
                    return false;
                }
                self.listing = false;
                self.listing_since = None;
                self.truncated = false;
                // A **typed** path that is refused is a typo, not a place: the
                // folder before it comes back and the box says why.
                if let Some(before) = self.typed_from.take() {
                    self.path = before;
                    self.fault = None;
                    self.path_error = Some(fault_sentence(&fault));
                    return true;
                }
                self.fault = Some(fault);
                true
            }
            // The **operations** are the window's business and not the pane's:
            // the pane draws a listing, and the answer to "the rename did not
            // work" belongs to the panel that asked. The pane says nothing
            // about them.
            SftpEvent::Done { .. }
            | SftpEvent::Copied { .. }
            | SftpEvent::Refused { .. }
            | SftpEvent::RemoveIncomplete { .. }
            | SftpEvent::Stat { .. }
            | SftpEvent::Completed { .. }
            | SftpEvent::StatFailed { .. } => false,
        }
    }

    /// Follows the working directory the **terminal** reported.
    ///
    /// The rule is `sftp.follow_terminal_cwd`, and the path is the terminal's
    /// own (`OSC 7`). A directory that names **another** host is not this
    /// session's directory and is refused — the same rule the terminal's own
    /// `cwd.rs` gives.
    pub fn follow_cwd(&mut self, cwd: Option<&str>) -> bool {
        if !self.settings.follow_terminal_cwd {
            return false;
        }
        let Some(cwd) = cwd else {
            return false;
        };
        if cwd == self.path {
            return false;
        }
        self.open(cwd);
        true
    }

    /// The model, read only.
    pub fn model_ref(&self) -> &FilePane {
        &self.pane
    }

    /// Whether the hidden entries are shown.
    pub fn shows_hidden(&self) -> bool {
        self.pane.show_hidden()
    }

    /// Whether the pane follows the terminal's folder.
    pub fn follows_terminal(&self) -> bool {
        self.settings.follow_terminal_cwd
    }

    /// Turns following the terminal's folder on or off.
    pub fn set_follow_terminal(&mut self, follow: bool) {
        self.settings.follow_terminal_cwd = follow;
    }

    /// The **full path** of the entry under the cursor — what the middle
    /// click copies.
    pub fn cursor_path(&self) -> Option<String> {
        let row = self.pane.cursor()?;
        Some(self.full_path(&row.entry.name))
    }

    /// The full paths of the selected entries.
    pub fn selected_paths(&self) -> Vec<String> {
        self.pane
            .rows()
            .iter()
            .filter(|row| self.pane.is_selected(row.id))
            .map(|row| self.full_path(&row.entry.name))
            .collect()
    }

    /// The **rows** of the selection, in the pane's order.
    ///
    /// The path getter above is enough for a copy; a download or an upload
    /// also needs to know whether the entry is a **folder**, and that fact is
    /// on the row.
    pub fn selected_rows(&self) -> Vec<crate::file_pane::Row> {
        self.pane
            .rows()
            .iter()
            .filter(|row| self.pane.is_selected(row.id))
            .cloned()
            .collect()
    }

    /// The selection, or the row under the cursor when nothing is selected —
    /// the rule the Files tab's delete and the menu's operations use.
    pub fn target_rows(&self) -> Vec<crate::file_pane::Row> {
        let selected = self.selected_rows();
        if !selected.is_empty() {
            return selected;
        }
        self.pane.cursor().cloned().into_iter().collect()
    }

    /// The row at a **visible** index — the row a click named.
    pub fn row_at(&self, index: usize) -> Option<crate::file_pane::Row> {
        self.pane.row_at_visible(index).cloned()
    }

    /// The visible index of the cursor.
    pub fn cursor_index(&self) -> Option<usize> {
        self.pane.cursor_index()
    }

    /// A **click** on the row at visible index `index`.
    pub fn select_at(&mut self, index: usize, mode: crate::file_pane::SelectMode) -> bool {
        self.pane.select_visible(index, mode)
    }

    /// `Ctrl+A`: every visible row selected, and how many that is.
    pub fn select_all(&mut self) -> usize {
        self.pane.select_all();
        self.pane.selection_len()
    }

    /// Every name in the current listing — the "already exists" test a rename
    /// or a new folder needs.
    pub fn names(&self) -> Vec<String> {
        self.pane
            .rows()
            .iter()
            .map(|row| row.entry.name.clone())
            .collect()
    }

    /// The full path of a name in the pane's directory.
    pub fn full_path(&self, name: &str) -> String {
        let directory = &self.path;
        if directory.ends_with('/') {
            format!("{directory}{name}")
        } else {
            format!("{directory}/{name}")
        }
    }

    /// Remembers the folder of this pane's alias, in the state the caller
    /// holds.
    ///
    /// ## A folder that **failed** is not remembered
    ///
    /// Only a listing that **arrived** is a place a person was in.
    pub fn remember(&self, state: &mut SftpState) {
        if self.fault.is_some() {
            return;
        }
        if let Some(alias) = &self.alias {
            if !self.path.is_empty() {
                state.set_folder(alias, &self.path);
            }
        }
    }

    /// The folder this pane should start in: the **remembered** one, and the
    /// start directory when there is none.
    pub fn start_path(&self, state: &SftpState, cwd: Option<&str>) -> String {
        if let Some(alias) = &self.alias {
            if let Some(folder) = state.folder(alias) {
                return folder.to_string();
            }
        }
        self.settings.start_dir(cwd)
    }
}

/// A table state as the pane's **one line**: the sentence and, when the state
/// carries one, its action.
///
/// The sidebar's note band is a single line (the path is the line above it),
/// so the two halves are joined rather than laid out: the action is the key
/// the person presses, and a second line here would be a line the layout does
/// not have.
fn state_note(state: crate::chrome::EmptyState) -> String {
    match state.action {
        Some(action) => format!("{} — {action}", state.sentence),
        None => state.sentence,
    }
}

/// The fault's sentence, in the language the window speaks.
///
/// The fault's **kind** is its identity and the **words** are the catalogue's:
/// the core's own [`SftpFault::sentence`] is the English the command line
/// prints, and the window draws the catalogue's row.
///
/// It is **one function** and not two, because the pane's note and the file
/// operations' note are the same fact said in two places: a pane that said
/// *"the connection timed out"* and a file operation that said *"the
/// directory could not be made"* would be two spellings of one fault.
pub(crate) fn fault_sentence(fault: &SftpFault) -> String {
    match fault {
        SftpFault::Timeout(TimeoutKind::Connect) => {
            emuterra_session::tr!("sftp-pane.timeout-connect")
        }
        SftpFault::Timeout(_) => emuterra_session::tr!("sftp-pane.timeout"),
        SftpFault::Refused(detail) => {
            emuterra_session::tr!("sftp-pane.refused", "detail" => detail)
        }
        SftpFault::NotSftp { sample } => {
            emuterra_session::tr!("sftp-fault.not-sftp", "sample" => sample)
        }
        SftpFault::Other(detail) => detail.clone(),
    }
}

/// The sentence for a fault of an operation that is **not** a listing
/// (remove, rename, new folder, permissions): a refusal of those is never
/// "the server refused the listing".
pub(crate) fn operation_fault_sentence(fault: &SftpFault) -> String {
    match fault {
        SftpFault::Refused(detail) => {
            emuterra_session::tr!("file-ops.refused-by-server", "detail" => detail)
        }
        other => fault_sentence(other),
    }
}

/// What a double click (or `Enter`) on a remote **file** does.
///
/// The `sftp.double_click_action` setting still decides when it names
/// `download` or `ask`. Its third value — `preview` — was once a "not
/// built" name, and a browser whose default double click said *"the preview is
/// not built"* was a browser whose main gesture did nothing. The default now
/// **edits a text file and downloads anything else**: the type is the honest
/// answer to "what can an editor do with this", and the person can always
/// choose *Download…* from the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenChoice {
    /// Open it in the editor (through the edit worker).
    Edit,
    /// Download it into the local pane's folder.
    Download,
    /// Ask the person.
    Ask,
}

/// The extensions an editor can sensibly open.
///
/// A short allowlist and not a "binary" detection: reading the file would need
/// the bytes, and the browser decides **before** it fetches anything. A file
/// whose type is not here is downloaded, which is always safe, and the menu's
/// *Open* can still edit it when the person says so.
const TEXT_EXTENSIONS: &[&str] = &[
    "txt",
    "md",
    "rst",
    "log",
    "conf",
    "cfg",
    "ini",
    "toml",
    "yaml",
    "yml",
    "json",
    "xml",
    "csv",
    "tsv",
    "sh",
    "bash",
    "zsh",
    "fish",
    "py",
    "rb",
    "pl",
    "lua",
    "js",
    "ts",
    "jsx",
    "tsx",
    "c",
    "h",
    "cc",
    "cpp",
    "hpp",
    "rs",
    "go",
    "java",
    "kt",
    "swift",
    "php",
    "sql",
    "css",
    "html",
    "htm",
    "diff",
    "patch",
    "service",
    "desktop",
    "env",
    "mk",
    "properties",
];

/// Whether a name looks like text an editor can open.
pub fn is_editable(name: &str) -> bool {
    let Some((_, extension)) = name.rsplit_once('.') else {
        // `Makefile`, `README`, `Dockerfile` — a name with no dot is usually a
        // text file, and the download is one menu row away if it is not.
        return true;
    };
    let extension = extension.to_ascii_lowercase();
    TEXT_EXTENSIONS.contains(&extension.as_str())
}

/// What a double click does, given the setting's value and the file's name.
pub fn open_choice(action: emuterra_core::edit::DoubleClickAction, name: &str) -> OpenChoice {
    use emuterra_core::edit::DoubleClickAction;
    match action {
        DoubleClickAction::Download => OpenChoice::Download,
        DoubleClickAction::Ask => OpenChoice::Ask,
        DoubleClickAction::Preview => {
            if is_editable(name) {
                OpenChoice::Edit
            } else {
                OpenChoice::Download
            }
        }
    }
}

/// The **location** of a remote side — `demo:/incoming`.
///
/// ## The alias, and not the tab's title
///
/// The **alias** is the session's **identity**: the name the host was opened
/// for. A title is a thing a person may change, and a remote location that
/// followed a rename would name a host that is not there.
///
/// ## Never a bare `.`
///
/// The folder is never the protocol's `.`: see [`remote_folder`].
pub fn remote_location(alias: Option<&str>, path: &str, cwd: Option<&str>) -> String {
    let folder = remote_folder(path, cwd);
    if folder.is_empty() {
        return String::new();
    }
    match alias.map(str::trim).filter(|alias| !alias.is_empty()) {
        Some(alias) => format!("{alias}:{folder}"),
        None => folder,
    }
}

/// The **folder** a remote path stands for.
///
/// ## Never a bare `.`
///
/// `.` is the **protocol's** word for the server's home, and a person cannot
/// read it as a place. The working directory the **terminal** reported is
/// used instead when it is known, and the server's home is named `~` when it
/// is not — a folder is always a place a person can go to.
pub fn remote_folder(path: &str, cwd: Option<&str>) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    if path != "." {
        return path.to_string();
    }
    match cwd
        .map(str::trim)
        .filter(|cwd| !cwd.is_empty() && *cwd != ".")
    {
        Some(cwd) => cwd.to_string(),
        None => "~".to_string(),
    }
}

/// The path the **server** is asked for — the folder a person reads.
///
/// `~` is the server's home, and the server's own word for it is `.`: the
/// protocol does not expand `~`, and a request for it is refused.
pub fn remote_path_of(folder: &str) -> String {
    let folder = folder.trim();
    if folder == "~" {
        return ".".to_string();
    }
    folder.to_string()
}

/// The parent of a remote path.
///
/// The root is its own parent, and a path with no `/` in it has no parent
/// above the root — so the parent of `srv` is `/`.
///
/// `.` — the **server's home**, the initial path — has no parent this client
/// can name: the server does not expand `~`, and `..` is only meaningful
/// relative to the home the client cannot see. Going "up" from it therefore
/// answers `/`, the one directory that is above everything and that a person
/// can still browse; leaving it as `.` would make *Up* a control with no
/// effect at the first screen of the pane.
pub fn parent_of(path: &str) -> String {
    emuterra_viewmodel::paths::remote_parent(path)
}

/// The remote entry as the pane's model wants it: the one shared conversion.
fn entry_of(entry: RemoteEntry) -> Entry {
    emuterra_viewmodel::file_pane::entry_from_remote(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane_in(path: &str) -> SftpPane {
        let mut pane = SftpPane::new(SftpSettings::default());
        pane.open(path);
        pane
    }

    #[test]
    fn a_refused_typed_path_puts_the_folder_back_and_keeps_the_reason() {
        let mut pane = pane_in("/srv");
        pane.open_typed("/srv/nope");
        assert_eq!(pane.path(), "/srv/nope");
        let changed = pane.apply(SftpEvent::Failed {
            path: "/srv/nope".to_string(),
            fault: SftpFault::Refused("no such file".to_string()),
        });
        assert!(changed);
        assert_eq!(pane.path(), "/srv", "the folder before the typo is back");
        assert!(pane.fault().is_none(), "a typo is not a failure block");
        assert!(pane.path_error().unwrap().contains("no such file"));
        assert!(!pane.is_listing());
    }

    #[test]
    fn a_refused_clicked_path_keeps_the_failure_block() {
        let mut pane = pane_in("/srv");
        pane.open("/srv/secret");
        pane.apply(SftpEvent::Failed {
            path: "/srv/secret".to_string(),
            fault: SftpFault::Refused("permission denied".to_string()),
        });
        assert_eq!(pane.path(), "/srv/secret");
        assert!(pane.fault().is_some());
        assert!(pane.path_error().is_none());
    }

    #[test]
    fn the_reason_goes_when_the_next_listing_starts_or_arrives() {
        let mut pane = pane_in("/srv");
        pane.open_typed("/x");
        pane.apply(SftpEvent::Failed {
            path: "/x".to_string(),
            fault: SftpFault::Refused("no such file".to_string()),
        });
        assert!(pane.path_error().is_some());
        pane.open_typed("/srv/log");
        assert!(pane.path_error().is_none());
        pane.apply(SftpEvent::Listing {
            path: "/srv/log".to_string(),
            entries: Vec::new(),
            truncated: false,
        });
        assert_eq!(pane.path(), "/srv/log");
        // The arrival spent the memory of the folder before.
        pane.open_typed("/y");
        pane.apply(SftpEvent::Failed {
            path: "/y".to_string(),
            fault: SftpFault::Refused("no such file".to_string()),
        });
        assert_eq!(pane.path(), "/srv/log");
    }
}
