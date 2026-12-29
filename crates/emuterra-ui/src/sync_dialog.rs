//! The **sync panel** and the **folder diff**.
//!
//! ## What these panels are
//!
//! The window's half of the folder comparison and of the sync — the panel
//! that shows the **plan** before anything is written, and the button that
//! carries it out.
//!
//! ## The rules that matter
//!
//! * **The plan is shown before anything is written.** The panel's *Run* is
//!   refused while no plan has been shown: a sync that ran before a person
//!   saw what it would do is not a sync a person approved.
//! * **The removals are asked for, every time.** *Delete extras* is
//!   **unticked** by default and there is **no setting** that turns it on.
//! * **The comparison is one comparison.** Every action goes through
//!   [`emuterra_core::sync`] — the module `emt sync` calls — so the
//!   plan a person approves in the window and the plan a script runs are the
//!   same plan.
//! * **A source that is not there is a fault, and not an empty folder.** The
//!   core's guard answers with it, and the panel says it and writes nothing.
//!
//! ## What this module does **not** do
//!
//! It does not open a connection and it does not draw. The window's Files
//! tab opens the panel; the panel's own rows are the question and the
//! answer.

use std::path::PathBuf;

use emuterra_core::sync::{Comparison, Folder, Sync, SyncError, SyncOptions, SyncReport};
use emuterra_session::tr;
use emuterra_transfer::compare::SyncPlan;
use emuterra_transfer::dircache::EntryKind;
use emuterra_transfer::verify::ChecksumAlgo;

use crate::field::Field;
use crate::modal::{ListItem, Modal, ModalButton, ModalRow};
use crate::sftp_worker::{SyncRequest, SyncWorker};

/// The key of the row that holds the **source** folder.
pub const SOURCE: &str = "source";

/// The key of the row that holds the **destination** folder.
pub const DESTINATION: &str = "destination";

/// The key of the row that holds the **plan**.
pub const PLAN: &str = "plan";

/// The key of the row that ticks the **removals**.
pub const DELETE_EXTRAS: &str = "delete-extras";

/// The button that **compares** the two folders.
pub const COMPARE: &str = "compare";

/// The button that **runs** the plan.
pub const RUN: &str = "run";

/// The button that **compares a pair as text**.
pub const COMPARE_TEXT: &str = "compare-text";

/// The button that closes the panel.
pub const CANCEL: &str = "cancel";

/// Which of the panel's two folders is **on the server**.
///
/// ## Why it is a flag and not a setting
///
/// Because the **browser** says which of its two panes is the server's: the
/// local pane and the server's pane are the two halves of the comparison, and
/// a person does not choose a side with a setting — the window opens the panel
/// over the panes it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteEnd {
    /// The **source** is on the server — the files come down.
    Source,
    /// The **destination** is on the server — the files go up.
    Destination,
}

/// The **pair** of files the text diff compares — the two folders and the name
/// of the file inside them.
///
/// The name is **bytes**: a remote name is bytes, and a pair whose name is not
/// text is still a pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPair {
    /// The left-hand side — a folder of this machine or of the server.
    pub left: Folder,
    /// The right-hand side.
    pub right: Folder,
    /// The name of the file **inside** both folders.
    pub name: Vec<u8>,
}

/// The **machine** that compares two folders and carries a plan out.
///
/// It is the core's [`Sync`] — the one `emt sync` calls — and the two
/// folders it is about. The comparison, the plan and the run are **one**
/// implementation, and the window is another caller of it.
pub struct SyncMachine {
    /// The core's sync — the comparison and the plan.
    sync: Sync,
    /// The **source** — the truth.
    source: Folder,
    /// The **destination** — what is made to match.
    destination: Folder,
}

impl SyncMachine {
    /// A machine over two folders.
    pub fn new(source: Folder, destination: Folder, algo: ChecksumAlgo) -> SyncMachine {
        SyncMachine {
            sync: Sync::new(algo),
            source,
            destination,
        }
    }

    /// The **source** — the truth.
    pub fn source(&self) -> &Folder {
        &self.source
    }

    /// The **destination** — what is made to match.
    pub fn destination(&self) -> &Folder {
        &self.destination
    }

    /// The **plan** — the comparison, and nothing written.
    ///
    /// `delete` says whether the plan removes what is only on the
    /// destination: it is the panel's **ticked box** and never a setting.
    pub fn plan(&self, checksum: bool, delete: bool) -> Result<SyncPlan, SyncError> {
        Ok(self
            .sync
            .compare(&self.source, &self.destination, checksum, delete)?
            .plan)
    }

    /// The **comparison** — the differences and the plan.
    pub fn compare(&self, checksum: bool, delete: bool) -> Result<Comparison, SyncError> {
        self.sync
            .compare(&self.source, &self.destination, checksum, delete)
    }

    /// Carries the plan out.
    pub fn run(&mut self, options: &SyncOptions) -> Result<SyncReport, SyncError> {
        self.sync.run(&self.source, &self.destination, options)
    }
}

/// Why the sync panel could not do what it was asked.
///
/// Each variant is **one** refusal of the panel, and `Display` prints the
/// panel's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncPanelError {
    /// The source folder is empty.
    NoSource,
    /// The destination folder is empty.
    NoDestination,
    /// The plan was not shown, and nothing is written without it.
    PlanNotShown,
    /// The comparison or the run was refused.
    Refused {
        /// The reason the core gave.
        reason: String,
    },
}

impl std::fmt::Display for SyncPanelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSource => f.write_str(&tr!("sync-panel.no-source")),
            Self::NoDestination => f.write_str(&tr!("sync-panel.no-destination")),
            Self::PlanNotShown => f.write_str(&tr!("sync-panel.plan-not-shown")),
            Self::Refused { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for SyncPanelError {}

impl From<SyncPanelError> for String {
    fn from(error: SyncPanelError) -> String {
        error.to_string()
    }
}

/// The **sync panel**: the two folders, the plan, the box and the buttons.
///
/// ## The one rule
///
/// The plan is **shown** before anything is written, and the panel knows
/// whether it was: [`SyncPanel::run`] is refused while no plan has been
/// shown, and the window shows the plan by opening the panel with it.
pub struct SyncPanel {
    /// The two folders, as the person typed them.
    source: String,
    /// The destination, as the person typed it.
    destination: String,
    /// Which of the two folders is **on the server** — `None` when both are
    /// folders of this machine.
    remote: Option<RemoteEnd>,
    /// The algorithm the checksums are taken with.
    algo: ChecksumAlgo,
    /// The host the server's folder is on, as the panel names it.
    host: Option<String>,
    /// Whether the content is compared and not only the size and the time.
    checksum: bool,
    /// The plan as it is shown — `None` before the first comparison.
    plan: Option<SyncPlan>,
    /// Whether the plan has been **shown**.
    shown: bool,
    /// Whether the removals are ticked.
    delete: bool,
    /// The panel's rows.
    modal: Modal,
}

impl SyncPanel {
    /// A panel over two folders — with **no plan** yet.
    ///
    /// The folders are the ones the person typed, and the plan comes from
    /// the **comparison** the panel asks for.
    pub fn new(
        source: impl Into<String>,
        destination: impl Into<String>,
        algo: ChecksumAlgo,
        checksum: bool,
    ) -> SyncPanel {
        let mut panel = SyncPanel {
            source: source.into(),
            destination: destination.into(),
            remote: None,
            algo,
            host: None,
            checksum,
            plan: None,
            shown: false,
            delete: false,
            modal: Modal::new(tr!("sync-panel.title"), Vec::new()).with_help_kind("sync-dialog"),
        };
        panel.rebuild();
        panel
    }

    /// A panel over **two panes of the browser** — the local one and the
    /// server's.
    ///
    /// The **server's** folder is the one the remote end names, and the
    /// comparison and the run happen on the **worker** — never on the event
    /// loop.
    pub fn with_remote(
        source: impl Into<String>,
        destination: impl Into<String>,
        remote: RemoteEnd,
        algo: ChecksumAlgo,
        checksum: bool,
    ) -> SyncPanel {
        let mut panel = SyncPanel {
            source: source.into(),
            destination: destination.into(),
            remote: Some(remote),
            algo,
            host: None,
            checksum,
            plan: None,
            shown: false,
            delete: false,
            modal: Modal::new(tr!("sync-panel.title"), Vec::new()).with_help_kind("sync-dialog"),
        };
        panel.rebuild();
        panel
    }

    /// Names the host of the server's folder.
    pub fn set_host(&mut self, host: String) {
        self.host = Some(host);
        self.rebuild();
    }

    /// Which of the two folders is **on the server** — `None` when both are
    /// folders of this machine.
    pub fn remote_end(&self) -> Option<RemoteEnd> {
        self.remote
    }

    /// The panel's rows.
    pub fn modal(&self) -> &Modal {
        &self.modal
    }

    /// The panel's rows, to change.
    pub fn modal_mut(&mut self) -> &mut Modal {
        &mut self.modal
    }

    /// The **source** folder, as the person typed it.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The **destination** folder, as the person typed it.
    pub fn destination(&self) -> &str {
        &self.destination
    }

    /// The **source** folder, as the person typed it.
    ///
    /// The field on the screen is the truth while the person is typing, and
    /// this is the value the comparison uses: the panel's rows are read when
    /// a button is pressed.
    pub fn set_source(&mut self, text: String) {
        self.source = text;
    }

    /// The **destination** folder, as the person typed it.
    pub fn set_destination(&mut self, text: String) {
        self.destination = text;
    }

    /// The plan as it is shown — `None` before the first comparison.
    pub fn plan(&self) -> Option<&SyncPlan> {
        self.plan.as_ref()
    }

    /// Whether the plan has been **shown**.
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Whether the removals are ticked.
    ///
    /// **Unticked by default** — the removals are the one destructive thing a
    /// sync does, and they are asked for every time.
    pub fn delete_extras(&self) -> bool {
        self.delete
    }

    /// The two folders as a machine compares them.
    ///
    /// A folder that is empty is a fault and not a folder: the panel says so
    /// rather than comparing nothing.
    fn machine(&self) -> Result<SyncMachine, SyncPanelError> {
        let source = self.source.trim();
        let destination = self.destination.trim();
        if source.is_empty() {
            return Err(SyncPanelError::NoSource);
        }
        if destination.is_empty() {
            return Err(SyncPanelError::NoDestination);
        }
        Ok(SyncMachine::new(
            Folder::Local(PathBuf::from(source)),
            Folder::Local(PathBuf::from(destination)),
            self.algo,
        ))
    }

    /// The **source** as the comparison sees it — this machine or the server.
    pub fn source_folder(&self) -> Folder {
        self.folder(self.source.trim(), RemoteEnd::Source)
    }

    /// The **destination** as the comparison sees it — this machine or the
    /// server.
    pub fn destination_folder(&self) -> Folder {
        self.folder(self.destination.trim(), RemoteEnd::Destination)
    }

    /// One of the two folders — and whether it is the **server's**.
    fn folder(&self, path: &str, end: RemoteEnd) -> Folder {
        if self.remote == Some(end) {
            Folder::remote(path)
        } else {
            Folder::Local(PathBuf::from(path))
        }
    }

    /// **Compares** the two folders and shows the plan.
    ///
    /// Nothing is written here: the plan is the answer, and the person
    /// decides what happens next.
    pub fn compare(&mut self) -> Result<(), SyncPanelError> {
        let machine = self.machine()?;
        let plan =
            machine
                .plan(self.checksum, self.delete)
                .map_err(|error| SyncPanelError::Refused {
                    reason: error.to_string(),
                })?;
        self.show_plan(plan);
        Ok(())
    }

    /// Shows **the plan** — the one the comparison found.
    ///
    /// The panel is the same whether the comparison happened here or on the
    /// **worker**: the plan arrives, and the panel shows it. A plan that was
    /// shown is a plan that may run.
    pub fn show_plan(&mut self, plan: SyncPlan) {
        self.plan = Some(plan);
        self.shown = true;
        self.rebuild();
    }

    /// Ticks or unticks the **removals** — and shows the plan that follows.
    ///
    /// The plan is **recomputed**, so the plan on the screen is the plan that
    /// will run: a person who ticks the box sees the files it will remove
    /// before they press *Run*.
    ///
    /// The recomputation is **local** here: when one of the two folders is on
    /// the server, the new plan is asked of the **worker** (the window asks
    /// for it), and this call only ticks the box.
    pub fn set_delete_extras(&mut self, on: bool) -> Result<(), SyncPanelError> {
        if self.delete == on {
            return Ok(());
        }
        self.delete = on;
        if self.shown && self.remote.is_none() {
            self.compare()?;
        } else {
            self.rebuild();
        }
        Ok(())
    }

    /// The options the panel's rows say.
    pub fn options(&self) -> SyncOptions {
        SyncOptions {
            delete: self.delete,
            checksum: self.checksum,
            dry_run: false,
        }
    }

    /// **Runs** the plan — through the core's sync, the one `emt sync`
    /// calls.
    ///
    /// The refusal is the rule of the panel: without a plan that was
    /// **shown**, nothing is written.
    pub fn run(&mut self) -> Result<SyncReport, SyncPanelError> {
        if !self.shown {
            return Err(SyncPanelError::PlanNotShown);
        }
        let mut machine = self.machine()?;
        machine
            .run(&self.options())
            .map_err(|error| SyncPanelError::Refused {
                reason: error.to_string(),
            })
    }

    /// The **pair** of files a row of the plan names — the file of the
    /// source and the file of the destination that has the same name.
    ///
    /// The row is the **chosen** one of the plan's list, and the pair is
    /// what the **text diff** compares: the two files of one name, one on
    /// each side. A row that is not a file has no pair, and `None` says so.
    ///
    /// This is the **local** pair: a pair whose one side is on the server has
    /// no local path, and [`SyncPanel::text_pair_of`] is the one that says
    /// which side is where.
    pub fn text_pair(&self, index: usize) -> Option<(PathBuf, PathBuf)> {
        let pair = self.text_pair_of(index)?;
        let (Folder::Local(left), Folder::Local(right)) = (&pair.left, &pair.right) else {
            return None;
        };
        let name = text_of(&pair.name);
        Some((left.join(&name), right.join(&name)))
    }

    /// The **pair** a row of the plan names — the two folders and the name of
    /// the file inside them.
    ///
    /// The pair is what the **text diff** compares, and one of its sides may
    /// be **on the server**: the name is bytes, and the folders say where
    /// each side is.
    pub fn text_pair_of(&self, index: usize) -> Option<TextPair> {
        let plan = self.plan.as_ref()?;
        let name = plan_name(plan, index)?;
        Some(TextPair {
            left: self.source_folder(),
            right: self.destination_folder(),
            name,
        })
    }

    /// Asks the **worker** to compare the two folders — and returns at once.
    ///
    /// The **answer** comes back as an event, and the panel shows it when it
    /// arrives: a frame must never wait for the network.
    pub fn request_compare(&self, worker: &SyncWorker) -> bool {
        worker.send(SyncRequest::Compare {
            source: self.source_folder(),
            destination: self.destination_folder(),
            checksum: self.checksum,
            delete: self.delete,
        })
    }

    /// Asks the **worker** to carry the plan out — and returns at once.
    ///
    /// The refusal is the rule of the panel: without a plan that was
    /// **shown**, nothing is written — and the rule is the same here.
    pub fn request_run(&self, worker: &SyncWorker) -> Result<bool, SyncPanelError> {
        if !self.shown {
            return Err(SyncPanelError::PlanNotShown);
        }
        Ok(worker.send(SyncRequest::Run {
            source: self.source_folder(),
            destination: self.destination_folder(),
            options: self.options(),
        }))
    }

    /// Asks the **worker** to compare one pair of files as text — and returns
    /// at once.
    ///
    /// A row that is not a file has no pair, and `None` says so.
    pub fn request_text(
        &self,
        worker: &SyncWorker,
        index: usize,
        settings: emuterra_transfer::textdiff::DiffSettings,
    ) -> Option<bool> {
        let pair = self.text_pair_of(index)?;
        Some(worker.send(SyncRequest::Text {
            left: pair.left,
            right: pair.right,
            name: pair.name,
            settings,
        }))
    }

    /// Rebuilds the panel's rows.
    fn rebuild(&mut self) {
        // The panel leads with the **source field**: a heading that says the title
        // is the body repeating the title bar, and it was never drawn here anyway —
        // `Modal::new` drops a leading heading that is the title's own string, so
        // the row below the bar was always the field.
        let mut rows = vec![
            ModalRow::Input {
                key: SOURCE.to_string(),
                label: tr!("sync-panel.source"),
                field: Field::with_text(&self.source),
            },
            ModalRow::Input {
                key: DESTINATION.to_string(),
                label: tr!("sync-panel.destination"),
                field: Field::with_text(&self.destination),
            },
        ];
        if let Some(host) = &self.host {
            rows.insert(
                0,
                ModalRow::Text(tr!("file-ops.on-host", "host" => host.as_str())),
            );
        }
        let items = match &self.plan {
            Some(plan) => plan_items(plan),
            None => Vec::new(),
        };
        rows.push(ModalRow::Heading(tr!("sync-panel.plan")));
        if self.plan.is_none() {
            // The state of the plan, not a help line: an empty list without
            // this sentence is a panel that looks broken, and the *Compare*
            // button beside it is the way out. "Not compared yet" is
            // progress — the folder key panel's rule for a state row
            // (0a5a89b5) — so it stays drawn with the help off; it is not
            // row 0 either, so the intro rule never takes it.
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Plain,
                text: tr!("sync-panel.no-plan"),
            });
        }
        rows.push(ModalRow::list(PLAN, items));
        rows.push(ModalRow::Choice {
            key: DELETE_EXTRAS.to_string(),
            label: tr!("sync-panel.delete-extras"),
            selected: self.delete,
        });
        // **Run** is the action the panel exists for: the sync itself. A plan
        // that removes files wears the danger look.
        let removes = self.delete
            && self
                .plan
                .as_ref()
                .is_some_and(|plan| !plan.removals.is_empty());
        let run = ModalButton::new(RUN, tr!("sync-panel.run"));
        let run = if removes {
            run.destructive_primary()
        } else {
            run.primary()
        };
        rows.push(ModalRow::Buttons {
            buttons: vec![
                ModalButton::new(COMPARE, tr!("sync-panel.compare")),
                run,
                ModalButton::new(COMPARE_TEXT, tr!("sync-panel.compare-text")),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            // **Compare** is the default: the plan is what the panel is for,
            // and a *Run* that nobody looked at first is not a plan anybody
            // approved.
            selected: 0,
        });
        self.modal = Modal::new(tr!("sync-panel.title"), rows).with_help_kind("sync-dialog");
        // The plan's counts are the footer's status.
        self.modal.footer_status = self.plan.as_ref().map(|plan| {
            tr!(
                "sync-panel.plan-summary",
                "copied" => &plan.copies.len().to_string(),
                "removed" => &plan.removals.len().to_string()
            )
        });
    }
}

/// The **rows** of a plan — the copies, the removals and the conflicts.
///
/// The three kinds are told apart by their first character, the way a shell
/// script's `diff` output tells them apart: `+` a copy, `-` a removal and
/// `!` a path whose kinds differ — which is **reported** and never acted
/// on.
pub fn plan_items(plan: &SyncPlan) -> Vec<ListItem> {
    let mut items = Vec::new();
    for copy in &plan.copies {
        items.push(ListItem::new(
            format!("+ {}", text_of(&copy.path)),
            kind_name(copy.kind),
        ));
    }
    for removal in &plan.removals {
        items.push(ListItem::new(
            format!("- {}", text_of(&removal.path)),
            kind_name(removal.kind),
        ));
    }
    for conflict in &plan.conflicts {
        items.push(ListItem::new(
            format!("! {}", text_of(conflict.path())),
            tr!("sync-panel.conflict"),
        ));
    }
    items
}

/// The path of a thing, as a person reads it.
fn text_of(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// The **name** of the file a row of the plan names — its bytes.
///
/// The rows are the **copies** first and the **removals** after them, and a
/// row that is not a file has no name: a directory is not compared as text.
fn plan_name(plan: &SyncPlan, index: usize) -> Option<Vec<u8>> {
    let copies = &plan.copies;
    if index < copies.len() {
        let action = &copies[index];
        if action.kind != EntryKind::File {
            return None;
        }
        return Some(action.path.clone());
    }
    let action = plan.removals.get(index - copies.len())?;
    if action.kind != EntryKind::File {
        return None;
    }
    Some(action.path.clone())
}

/// The name of a kind — the word a person reads.
fn kind_name(kind: EntryKind) -> String {
    match kind {
        EntryKind::File => tr!("file-ops.kind.file"),
        EntryKind::Directory => tr!("file-ops.kind.directory"),
        EntryKind::Symlink => tr!("file-ops.kind.symlink"),
        EntryKind::Other => tr!("file-ops.kind.other"),
    }
}
