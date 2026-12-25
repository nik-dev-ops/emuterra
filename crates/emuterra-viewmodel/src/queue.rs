//! The **transfer queue's view model** — the queue half of `emuterra-ui`'s
//! `transfer_queue` that is logic and not drawing.
//!
//! Everything here is the window's own model **renamed into a crate**: the
//! queue's rows are a projection of the engine's tasks, the modes and the
//! conflict rule are the settings' decisions, the journal's resume offer is
//! the one answer the CLI shares, and the local listing is the pane's input.
//! What stays in the window is the Files **page**: its empty-state table,
//! the keyboard's region state, the paint-time rows and the pane identity a
//! queued question carries.
//!
//! The header re-exports below are the module's old `use` list: the window
//! re-exports this module **and** its re-exports, so
//! `emuterra_ui::transfer_queue::{TaskView, Journal, ConflictRule, …}` stays
//! a path that exists.

use std::path::Path;
use std::time::Duration;

use emuterra_session::{tr, Settings};

use crate::file_pane::{Entry, FilePane};

/// The **merge** rule of a folder copied onto a folder that is there
/// already — **re-exported** for the same reason.
pub use emuterra_core::transfer::ConflictRule;
/// The engine's own types, **re-exported**.
///
/// The queue's rows are a projection of the engine's tasks, and a caller (or
/// a test) that wants to make a task has to name its type — so the type is
/// handed over **here**, and the caller does not have to know that the
/// engine lives in another crate.
pub use emuterra_transfer::engine::{FileState, Priority, Side, TaskId, TaskView};
/// The journal's own types, **re-exported** for the same reason.
pub use emuterra_transfer::journal::{Journal, JournalState, JournalTask, TransferDirection};

/// The button that copies the selection to the other pane — `F5`.
pub const COPY: &str = "copy";
/// The button that moves the selection to the other pane — `F6`.
pub const MOVE: &str = "move";
/// The button that pauses the chosen transfer.
pub const PAUSE: &str = "pause";
/// The button that starts a paused transfer again.
pub const RESUME: &str = "resume";
/// The button that stops the chosen transfer.
pub const CANCEL: &str = "cancel";
/// The button that stops **every** transfer — and asks first.
pub const CANCEL_ALL: &str = "cancel-all";
/// The button that closes the panel.
pub const CLOSE: &str = "close";

/// The button that shows the **properties** of the entry under the cursor.
pub const PROPERTIES: &str = "properties";

/// The button that opens the **permission editor** of the entry under the
/// cursor.
pub const PERMISSIONS: &str = "permissions";

/// The button that opens the **sync panel**.
///
/// The panel had a **key** (`sftp.sync_key`, `F9`) and no button, so a person
/// with a mouse could not reach it at all.
pub const SYNC: &str = "sync";

/// The **edit** of the entry under the cursor.
///
/// A **row of its own** and not the double click: `sftp.double_click_action`
/// has no "edit" value.
pub const EDIT: &str = "edit";

/// The first identifier of a **planned** row.
///
/// A plan is not an engine's task: the engine names its tasks with a counter
/// that starts at **one**, and a planned row that carried the same number
/// would be **one row** with two meanings. The planned rows therefore live
/// in their **own** space, far above any counter the engine reaches.
pub const PLANNED_ID_BASE: u64 = 1 << 32;

/// The list of the **local** pane.
pub const LOCAL_LIST: &str = "local";
/// The list of the **remote** pane.
pub const REMOTE_LIST: &str = "remote";
/// The list of the **queue**.
pub const QUEUE_LIST: &str = "queue";

/// How the bytes are treated on the way.
///
/// SFTP v3 has **no** text mode, so `ascii` is a conversion this program
/// makes on the client side — `LF` ↔ `CRLF` between a Windows client and a
/// Unix server. Because the sizes then differ, an ASCII transfer is
/// single-stream and cannot be resumed at a chunk, and the queue's row says
/// **ASCII** so that the fact is visible and not only implied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferMode {
    /// The bytes are moved as they are.
    Binary,
    /// The line endings are converted on the client.
    Ascii,
}

impl TransferMode {
    /// The word the setting and the row use.
    pub fn as_str(self) -> &'static str {
        match self {
            TransferMode::Binary => "binary",
            TransferMode::Ascii => "ascii",
        }
    }

    /// The mode a setting names; an unknown word is **binary**.
    ///
    /// The schema refuses a value outside its own list before this is asked,
    /// so an unknown word is a **default** and not a fault.
    pub fn parse(name: &str) -> TransferMode {
        match name {
            "ascii" => TransferMode::Ascii,
            _ => TransferMode::Binary,
        }
    }

    /// The mode the person's settings chose — `sftp.transfer_mode`.
    ///
    /// This is the setting's **first product reader**.
    pub fn from_settings(settings: &Settings) -> TransferMode {
        TransferMode::parse(settings.str_or_default("sftp.transfer_mode"))
    }

    /// Whether the bytes are converted on the way.
    pub fn is_ascii(self) -> bool {
        matches!(self, TransferMode::Ascii)
    }

    /// What the conversion costs, in one sentence.
    ///
    /// The cost is not a feeling: the **sizes differ**, so the transfer is
    /// one stream and cannot be resumed at a chunk, and the verification
    /// compares the **converted** bytes only.
    ///
    /// The sentence is the **catalogue's**: the queue's row says it, and a
    /// sentence a person reads in a panel is a key.
    pub fn cost_note(self) -> Option<String> {
        match self {
            TransferMode::Binary => None,
            TransferMode::Ascii => Some(tr!("transfer-queue.ascii-cost")),
        }
    }
}

/// Converts `CRLF` into `LF` — the bytes a Unix server expects.
///
/// **Pure** and over whole bytes: the conversion is a client-side decision
/// and it must not depend on a file being open.
pub fn to_unix_line_endings(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
            out.push(b'\n');
            index += 2;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// Converts `LF` into `CRLF` — the bytes a Windows program expects.
///
/// A `CR` that is already there is **left alone**: a lone `CR` is a
/// carriage return a program asked for, and a conversion that added a
/// second one would change a file's bytes in a way nobody asked for.
pub fn to_dos_line_endings(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\n' && (index == 0 || bytes[index - 1] != b'\r') {
            out.push(b'\r');
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// What happens when the destination file is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMode {
    /// Ask, once per conflict, with an *"apply to all"*.
    Prompt,
    /// Overwrite the destination.
    Overwrite,
    /// Leave the destination as it is.
    Skip,
    /// Write beside the destination under another name.
    Rename,
}

impl CopyMode {
    /// The word the setting uses.
    pub fn as_str(self) -> &'static str {
        match self {
            CopyMode::Prompt => "prompt",
            CopyMode::Overwrite => "overwrite",
            CopyMode::Skip => "skip",
            CopyMode::Rename => "rename",
        }
    }

    /// The mode a setting names; an unknown word is **prompt**.
    pub fn parse(name: &str) -> CopyMode {
        match name {
            "overwrite" => CopyMode::Overwrite,
            "skip" => CopyMode::Skip,
            "rename" => CopyMode::Rename,
            _ => CopyMode::Prompt,
        }
    }

    /// The mode the person's settings chose — `sftp.copy_mode`.
    pub fn from_settings(settings: &Settings) -> CopyMode {
        match CopyMode::parse(settings.str_or_default("sftp.copy_mode")) {
            CopyMode::Prompt if !settings.bool_or_default("transfer.confirm_before_overwrite") => {
                CopyMode::Overwrite
            }
            mode => mode,
        }
    }

    /// The **decision** this mode takes when the destination is there
    /// already — and `None` for the **prompt** mode.
    ///
    /// A mode that is not **prompt** has **no** question to ask, so it
    /// answers itself: the decision is taken when the transfer is planned.
    /// The **prompt** mode has no decision of its own — the **row** asks, and the answer is that row's alone.
    pub fn decision(self, path: &str) -> Option<ConflictDecision> {
        self.decision_in(path, &occupied_on_local_disk(path))
    }

    /// The decision this mode takes, against the names `occupied` says are
    /// taken (CODE-B-3).
    ///
    /// The prompt mode still has no decision of its own.
    pub fn decision_in(
        self,
        path: &str,
        occupied: &dyn Fn(&str) -> bool,
    ) -> Option<ConflictDecision> {
        match self {
            CopyMode::Prompt => None,
            CopyMode::Overwrite => Some(ConflictDecision::Overwrite),
            CopyMode::Skip => Some(ConflictDecision::Skip),
            CopyMode::Rename => Some(ConflictDecision::Rename(renamed_path_in(path, occupied))),
        }
    }

    /// The answers the prompt offers under this mode.
    ///
    /// The three answers are **overwrite**, **skip** and **rename**. A mode
    /// that is not *prompt* has **no** question to ask, so it offers
    /// exactly the one answer it means.
    pub fn answers(self) -> Vec<ConflictAnswer> {
        match self {
            CopyMode::Prompt => vec![
                ConflictAnswer::Overwrite,
                ConflictAnswer::Skip,
                ConflictAnswer::Rename,
            ],
            CopyMode::Overwrite => vec![ConflictAnswer::Overwrite],
            CopyMode::Skip => vec![ConflictAnswer::Skip],
            CopyMode::Rename => vec![ConflictAnswer::Rename],
        }
    }
}

/// Where a transfer goes, and what is there already.
///
/// The **names** and not the listing: the question is "is this name there",
/// and the pane that holds the listing answers it with the names it has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Destination {
    /// The folder the transfer lands in.
    pub folder: String,
    /// The names the folder holds.
    pub names: Vec<String>,
}

impl Destination {
    /// A destination with a folder and nothing in it.
    pub fn new(folder: impl Into<String>) -> Destination {
        Destination {
            folder: folder.into(),
            names: Vec::new(),
        }
    }

    /// Whether the folder holds a name.
    pub fn holds(&self, name: &str) -> bool {
        self.names.iter().any(|held| held == name)
    }
}

/// What a person answered the overwrite prompt with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAnswer {
    /// Replace the destination.
    Overwrite,
    /// Leave the destination as it is.
    Skip,
    /// Write beside it under another name.
    Rename,
    /// Replace the destination only when the source is **newer**. Asked in
    /// the conflicts dialog.
    OverwriteIfNewer,
    /// Continue a **shorter** destination from where it ends. Asked in the
    /// conflicts dialog, and only for a file whose destination is shorter.
    Resume,
}

impl ConflictAnswer {
    /// The answer's **name** for the hit dump and a driving script.
    ///
    /// A name and not the word: the word is localised, and a script that
    /// matched *Overwrite* would be a script that stopped working in
    /// Serbian. The **word** the button carries is the catalogue's, and the
    /// window reads it out of
    /// [`emuterra_ui::chrome::conflict_answer_label`].
    pub fn name(self) -> &'static str {
        match self {
            ConflictAnswer::Overwrite => "overwrite",
            ConflictAnswer::Skip => "skip",
            ConflictAnswer::Rename => "rename",
            ConflictAnswer::OverwriteIfNewer => "overwrite-if-newer",
            ConflictAnswer::Resume => "resume",
        }
    }

    /// The answer a **name** speaks for — the other half of
    /// [`ConflictAnswer::name`].
    ///
    /// The name is how a front end that speaks strings (a
    /// script) says which answer it means; the answer itself is this
    /// crate's. A name that is not one of the three is **no answer**: the
    /// caller decides what to do about it.
    pub fn parse(name: &str) -> Option<ConflictAnswer> {
        match name {
            "overwrite" => Some(ConflictAnswer::Overwrite),
            "skip" => Some(ConflictAnswer::Skip),
            "rename" => Some(ConflictAnswer::Rename),
            "overwrite-if-newer" => Some(ConflictAnswer::OverwriteIfNewer),
            "resume" => Some(ConflictAnswer::Resume),
            _ => None,
        }
    }
}

/// What one transfer becomes when the **destination** is checked.
///
/// The rule is one answer: a name that is not there
/// goes, a mode that answers by itself is obeyed, and a name that is there
/// waits for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictOutcome {
    /// It goes now — with this rule and, after a rename, this destination.
    Ready {
        transfer: PlannedTransfer,
        rule: ConflictRule,
    },
    /// It waits for the person's answer.
    Asks,
    /// The answer was *skip*: nothing is sent for this file.
    Skipped,
}

/// The rule of one transfer against the names the destination holds.
///
/// `holds` says whether the destination already has the file's name; the
/// **mode** is the setting that decides without asking.
pub fn conflict_outcome(
    holds: bool,
    mode: CopyMode,
    transfer: &PlannedTransfer,
) -> ConflictOutcome {
    conflict_outcome_in(
        holds,
        mode,
        transfer,
        &occupied_on_local_disk(&transfer.destination),
    )
}

/// The outcome of one transfer against the names `occupied` says are taken.
///
/// The same rule as [`conflict_outcome`], with the question "is this name
/// free" answered by the caller — a **remote** destination answers it with the
/// listing it holds, which the local disk cannot (CODE-B-3).
pub fn conflict_outcome_in(
    holds: bool,
    mode: CopyMode,
    transfer: &PlannedTransfer,
    occupied: &dyn Fn(&str) -> bool,
) -> ConflictOutcome {
    if !holds {
        // Nothing is there: the copy is an ordinary one.
        return ConflictOutcome::Ready {
            transfer: transfer.clone(),
            rule: ConflictRule::Overwrite,
        };
    }
    match mode.decision_in(&transfer.destination, occupied) {
        // The **skip** of a **folder** is a **merge**: the files that
        // are on both sides are left as they are, and the files that are only
        // in the source are added.
        Some(ConflictDecision::Skip) if transfer.is_folder => ConflictOutcome::Ready {
            transfer: transfer.clone(),
            rule: ConflictRule::Skip,
        },
        // The mode answers by itself: the decision is taken now.
        Some(decision) => match apply_decision(transfer.clone(), decision) {
            Some(transfer) => ConflictOutcome::Ready {
                transfer,
                rule: ConflictRule::Overwrite,
            },
            None => ConflictOutcome::Skipped,
        },
        // The row asks: the transfer waits for the person.
        None => ConflictOutcome::Asks,
    }
}

/// The outcome of one transfer **in a destination** — the rule of
/// [`conflict_outcome_in`] with the destination's own names.
pub fn conflict_outcome_for(
    holds: bool,
    mode: CopyMode,
    transfer: &PlannedTransfer,
    destination: &Destination,
    local: bool,
) -> ConflictOutcome {
    let occupied = destination_occupied(&transfer.destination, destination, local);
    conflict_outcome_in(holds, mode, transfer, &occupied)
}

/// What *Replace if newer* means for one **file**, from the two modification
/// times in seconds.
///
/// A source that is newer replaces; one that is **not newer, or whose time
/// (or the destination's) is not known** leaves the destination as it is —
/// the answer that cannot lose a file the person did not decide to lose.
pub fn newer_decision(source: Option<u64>, destination: Option<u64>) -> ConflictDecision {
    match (source, destination) {
        (Some(source), Some(destination)) if source > destination => ConflictDecision::Overwrite,
        _ => ConflictDecision::Skip,
    }
}

/// Whether *Resume* can act: the destination holds some bytes and **fewer**
/// than the source (sizes in bytes).
pub fn can_resume(source: Option<u64>, destination: Option<u64>) -> bool {
    matches!((source, destination), (Some(source), Some(destination)) if destination > 0 && destination < source)
}

/// What the prompt's answer means for one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictDecision {
    /// The destination is replaced.
    Overwrite,
    /// The destination is left as it is.
    Skip,
    /// The bytes go to another name — the name is in the decision.
    Rename(String),
}

/// The decision the answer produces.
///
/// The **rename** is computed here and not in the panel: the name a file is
/// given under a conflict is a rule, and a rule that lives in a drawing is
/// a rule no test can reach.
pub fn decide_conflict(mode: CopyMode, answer: ConflictAnswer, path: &str) -> ConflictDecision {
    decide_conflict_in(mode, answer, path, &occupied_on_local_disk(path))
}

/// The decision the answer produces, against the names `occupied` says are
/// taken (CODE-B-3).
pub fn decide_conflict_in(
    mode: CopyMode,
    answer: ConflictAnswer,
    path: &str,
    occupied: &dyn Fn(&str) -> bool,
) -> ConflictDecision {
    match (mode, answer) {
        (_, ConflictAnswer::Overwrite) => ConflictDecision::Overwrite,
        // The two answers that need the two files' facts are refined by the
        // caller ([`newer_decision`], [`can_resume`]) before they get here;
        // what reaches this function replaces, as the answer says at most.
        (_, ConflictAnswer::OverwriteIfNewer | ConflictAnswer::Resume) => {
            ConflictDecision::Overwrite
        }
        (_, ConflictAnswer::Skip) => ConflictDecision::Skip,
        (_, ConflictAnswer::Rename) => ConflictDecision::Rename(renamed_path_in(path, occupied)),
    }
}

/// The decision the answer produces **in a destination**.
///
/// A remote destination is answered by the names its listing holds; a local
/// one by the listing **and** the disk.
pub fn decide_conflict_for(
    mode: CopyMode,
    answer: ConflictAnswer,
    path: &str,
    destination: &Destination,
    local: bool,
) -> ConflictDecision {
    let occupied = destination_occupied(path, destination, local);
    decide_conflict_in(mode, answer, path, &occupied)
}

/// The transfer a **decision** produces — and `None` for a **skip**.
///
/// The decision is a fact about **one** transfer: a skip sends nothing, an
/// overwrite sends it as it is, and a rename sends it under another name.
pub fn apply_decision(
    transfer: PlannedTransfer,
    decision: ConflictDecision,
) -> Option<PlannedTransfer> {
    match decision {
        ConflictDecision::Overwrite => Some(transfer),
        ConflictDecision::Skip => None,
        ConflictDecision::Rename(name) => Some(PlannedTransfer {
            destination: name,
            ..transfer
        }),
    }
}

/// The name a conflicting file is written under.
///
/// `report.txt` becomes `report (1).txt` — the number in front of the
/// extension, the way a file manager numbers a copy — and the number grows
/// until the name is free.
pub fn renamed_path(path: &str) -> String {
    renamed_path_in(path, &occupied_on_local_disk(path))
}

/// The name a conflicting file is written under, against the names `occupied`
/// says are taken.
///
/// `occupied` is asked about a **name** — the file's name inside its folder and
/// not the whole path — because that is what a destination's listing holds.
/// The name it is asked about is a candidate this function builds, never a
/// caller-supplied one.
pub fn renamed_path_in(path: &str, occupied: &dyn Fn(&str) -> bool) -> String {
    let (dir, name) = match path.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name),
        None => (String::new(), path),
    };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name, None),
    };
    for number in 1..1000u32 {
        let candidate = match extension {
            Some(extension) => format!("{stem} ({number}).{extension}"),
            None => format!("{stem} ({number})"),
        };
        if !occupied(&candidate) {
            return format!("{dir}{candidate}");
        }
    }
    format!("{dir}{stem} (999)")
}

/// The name a conflicting file is written under **in a destination**.
///
/// A **remote** destination answers with the names its listing holds; a
/// **local** one with the listing **and** the disk. Asking the local disk about
/// a remote path is what made a rename replace a file the remote folder already
/// held (CODE-B-3).
pub fn renamed_path_for(path: &str, destination: &Destination, local: bool) -> String {
    let occupied = destination_occupied(path, destination, local);
    renamed_path_in(path, &occupied)
}

/// The folder part of a path, with its separator — or nothing.
fn dir_of(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => String::new(),
    }
}

/// "Is this name taken?" — answered by the **local disk** alone.
///
/// The rule [`renamed_path`] has always used, kept for the callers that have no
/// listing to ask.
fn occupied_on_local_disk(path: &str) -> impl Fn(&str) -> bool {
    let dir = dir_of(path);
    move |candidate| Path::new(&format!("{dir}{candidate}")).exists()
}

/// "Is this name taken?" — answered by a destination's listing, and for a
/// local destination by the disk as well.
fn destination_occupied<'a>(
    path: &str,
    destination: &'a Destination,
    local: bool,
) -> impl Fn(&str) -> bool + 'a {
    let dir = dir_of(path);
    move |candidate| {
        destination.holds(candidate) || (local && Path::new(&format!("{dir}{candidate}")).exists())
    }
}

/// Which of the two panes a thing is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneSide {
    /// This machine.
    Local,
    /// The server.
    Remote,
}

impl PaneSide {
    /// The word the pane's title uses.
    pub fn as_str(self) -> &'static str {
        match self {
            PaneSide::Local => "local",
            PaneSide::Remote => "remote",
        }
    }

    /// The **other** pane — the one a copy goes to.
    pub fn other(self) -> PaneSide {
        match self {
            PaneSide::Local => PaneSide::Remote,
            PaneSide::Remote => PaneSide::Local,
        }
    }
}

/// Where a task is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueState {
    /// Waiting for a slot.
    Queued,
    /// Moving bytes.
    Running,
    /// Stopped, and can be started again.
    Paused,
    /// Finished.
    Done,
    /// Stopped for good.
    Failed,
    /// Stopped by the person.
    Cancelled,
}

impl QueueState {
    /// The **key** of the word the row shows.
    ///
    /// The key and not the word: the word is the catalogue's
    /// ([`QueueState::label`]), and the key is what the gate checks against
    /// **both** catalogues.
    pub fn key(self) -> &'static str {
        match self {
            QueueState::Queued => "transfer-queue.state.waiting",
            QueueState::Running => "transfer-queue.state.running",
            QueueState::Paused => "transfer-queue.state.paused",
            QueueState::Done => "transfer-queue.state.done",
            QueueState::Failed => "transfer-queue.state.failed",
            QueueState::Cancelled => "transfer-queue.state.cancelled",
        }
    }

    /// The **word** the row shows — the catalogue's.
    ///
    /// The state is a word a person reads in the queue's row, so it is the
    /// catalogue's: a Serbian queue says *pauziran* where the English one
    /// says *paused*.
    pub fn label(self) -> String {
        tr!(self.key())
    }

    /// Whether the task is still **moving** — running or about to.
    pub fn is_active(self) -> bool {
        matches!(self, QueueState::Running | QueueState::Queued)
    }

    /// Whether the task will not move again.
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            QueueState::Done | QueueState::Failed | QueueState::Cancelled
        )
    }
}

/// One row of the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRow {
    /// The engine's identifier of the task.
    pub id: u64,
    /// The name the row shows — the file's own name.
    pub name: String,
    /// How many bytes have moved.
    pub done: u64,
    /// How many bytes there are.
    pub total: u64,
    /// Where the task is.
    pub state: QueueState,
    /// Whether the bytes are converted on the way.
    pub ascii: bool,
    /// The note the engine carried — a downgraded verification, a reason.
    pub note: Option<String>,
    /// The host whose worker moves this row's bytes — the alias the pane
    /// carries. `None` is the row of a window with one host's engine, and
    /// of a planned row the engine has not taken.
    pub host: Option<String>,
    /// Per-row speed, ETA, and position in a multi-file transfer plan.
    pub details: Option<QueueDetails>,
}

/// Live display details for one row; the transfer engine remains the source
/// of its byte count and the queue derives only the rate from snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QueueDetails {
    /// One-based position in a multi-file plan, when the plan has several files.
    pub file_number: Option<usize>,
    /// Number of files in that plan, when it has several files.
    pub file_count: Option<usize>,
    /// Bytes per second, estimated from recent samples or from the transfer average.
    pub speed_bps: u64,
    /// Remaining seconds, absent until a speed can be estimated.
    pub eta_seconds: Option<u64>,
    /// How long the transfer ran, retained after it finishes.
    pub duration: Option<Duration>,
}

impl QueueRow {
    /// The row's own text: the name, the progress and the state.
    ///
    /// Every word of it is the **catalogue's**: the row is a sentence a person
    /// reads, and the pieces — the progress, the ASCII mark, the state — are
    /// keys of their own.
    pub fn text(&self) -> String {
        let mut text = format!("{} — {}", self.name, self.progress_text());
        if let Some(host) = &self.host {
            // The host rides with the name: in a one-host window the row
            // already said where it was going by being the only row; in a
            // two-host window the two `report.txt` rows are one sentence
            // apart only by this word.
            text.push_str(" · ");
            text.push_str(host);
        }
        if self.ascii {
            text.push_str(" · ");
            text.push_str(&tr!("transfer-queue.ascii-mark"));
        }
        text.push_str(" · ");
        text.push_str(&self.state.label());
        if let Some(details) = self.details {
            if let (Some(file_number), Some(file_count)) = (details.file_number, details.file_count)
            {
                text.push_str(" · ");
                text.push_str(&tr!(
                    "transfer-queue.file-of",
                    "index" => &file_number.to_string(),
                    "total" => &file_count.to_string()
                ));
            }
            if self.state == QueueState::Done {
                if let Some(duration) = details.duration {
                    text.push_str(" · ");
                    // The average speed is said only for a run long enough for
                    // it to mean something.
                    if duration >= MEANINGFUL_RUN && details.speed_bps > 0 {
                        text.push_str(&tr!(
                            "transfer-queue.finished-speed",
                            "duration" => &duration_label(duration),
                            "speed" => &rate_text(details.speed_bps)
                        ));
                    } else {
                        text.push_str(&tr!(
                            "transfer-queue.finished",
                            "duration" => &duration_label(duration)
                        ));
                    }
                }
            } else if matches!(self.state, QueueState::Cancelled | QueueState::Failed) {
                // Over, and not moving: no speed, no ETA.
            } else if details.speed_bps > 0 {
                text.push_str(" · ");
                text.push_str(&rate_text(details.speed_bps));
                if let Some(seconds) = details.eta_seconds {
                    text.push_str(" · ");
                    text.push_str(&eta_label(seconds));
                }
            } else if self.state == QueueState::Running {
                text.push_str(" · ");
                text.push_str(&tr!("transfer-queue.speed-pending"));
            }
        }
        text
    }

    /// The progress of the row: `12.4/45.0 MiB`.
    pub fn progress_text(&self) -> String {
        let (done, total, unit) = format_progress_pair(self.done, self.total);
        tr!(
            "transfer-queue.progress-unit",
            "done" => &done,
            "total" => &total,
            "unit" => unit
        )
    }
}

fn eta_label(seconds: u64) -> String {
    if seconds < 60 {
        tr!("transfer-queue.eta-seconds", "seconds" => &seconds.to_string())
    } else if seconds < 3600 {
        tr!(
            "transfer-queue.eta-minutes",
            "minutes" => &seconds.div_ceil(60).to_string()
        )
    } else {
        tr!(
            "transfer-queue.eta-hours",
            "hours" => &seconds.div_ceil(3600).to_string()
        )
    }
}

/// Bytes per second over a measured wall-clock duration.
pub fn average_speed(bytes: u64, duration: Duration) -> u64 {
    let seconds = duration.as_secs_f64();
    if seconds <= 0.0 {
        0
    } else {
        (bytes as f64 / seconds) as u64
    }
}

/// A short, localized duration; under a tenth of a second is said as such.
fn duration_label(duration: Duration) -> String {
    if duration < Duration::from_millis(100) {
        tr!("transfer-queue.under-tenth")
    } else if duration < Duration::from_secs(60) {
        format!("{:.1} s", duration.as_secs_f64())
    } else {
        eta_label(duration.as_secs())
    }
}

/// The binary unit a size is read in: the largest one the size reaches, so a
/// 300-byte file is `300 B` and never `0.0 MiB`.
fn unit_index(bytes: u64) -> usize {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < SIZE_UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    unit
}

/// The units a size or a rate is spelled in.
const SIZE_UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];

/// A number of bytes in one unit: whole bytes, or one decimal above.
fn in_unit(bytes: u64, unit: usize) -> String {
    if unit == 0 {
        bytes.to_string()
    } else {
        format!("{:.1}", bytes as f64 / 1024f64.powi(unit as i32))
    }
}

/// `done` and `total` in **one** adaptive unit, chosen by the larger of the
/// two: `("1.2", "3.4", "MiB")`, or `("300", "300", "B")` for a small file.
pub fn format_progress_pair(done: u64, total: u64) -> (String, String, &'static str) {
    let unit = unit_index(done.max(total));
    (in_unit(done, unit), in_unit(total, unit), SIZE_UNITS[unit])
}

/// A rate in an adaptive unit: `("512", "B")`, `("3.4", "KiB")`, `("1.2", "MiB")`.
pub fn format_rate(bytes_per_second: u64) -> (String, &'static str) {
    let unit = unit_index(bytes_per_second);
    (in_unit(bytes_per_second, unit), SIZE_UNITS[unit])
}

/// The row's speed sentence (`3.4 KiB/s`), from the catalogue.
pub fn rate_text(bytes_per_second: u64) -> String {
    let (speed, unit) = format_rate(bytes_per_second);
    tr!("transfer-queue.row-speed-unit", "speed" => &speed, "unit" => unit)
}

/// The shortest run whose average speed is **meaningful**: under a second the
/// number is the size of a buffer, not the speed of a link.
pub const MEANINGFUL_RUN: Duration = Duration::from_secs(1);

/// A number of bytes, in **MiB**, with one decimal.
///
/// The unit is in the text and not implied: a row that said `12.4/45.0` and
/// nothing else would be read as a number of gigabytes by half the people
/// who see it.
pub fn format_mib(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    format!("{:.1}", bytes as f64 / MIB)
}

/// The rows of the queue — a projection of the engine's tasks.
///
/// The engine is the **only** source: a row that the window kept for itself
/// would be a second answer to "how far along is this file".
pub fn rows_from_views(views: &[TaskView]) -> Vec<QueueRow> {
    views
        .iter()
        .map(|view| QueueRow {
            id: view.id.0,
            name: file_name_of(&view.destination),
            done: view.done,
            total: view.size,
            state: queue_state(&view.state),
            ascii: false,
            note: row_note(&view.state, view.note.as_deref()),
            host: None,
            details: Some(QueueDetails::default()),
        })
        .collect()
}

/// The row's sentence — the verification's note, or the **reason a task
/// stopped**.
///
/// A failed task's `last_error` is what a person can act on (the server's
/// refusal, the bytes that did not match), and a row that said *failed* and
/// nothing else would be a row that knows why and does not say. It is here
/// and not in a front end for the reason the whole projection is: the queue
/// and the drop worker's rows are one answer, and a second place that decided
/// what a failed row says would be a second answer.
pub fn row_note(state: &FileState, note: Option<&str>) -> Option<String> {
    match state {
        FileState::Failed { last_error, .. } => Some(last_error.to_string()),
        _ => note.map(str::to_string),
    }
}

/// The queue's state of an engine's state.
///
/// The engine's moments — hashing, verifying, replacing — are **running**
/// as far as the queue is concerned: the task was not finished when the row
/// was made.
pub fn queue_state(state: &FileState) -> QueueState {
    match state {
        FileState::Queued { .. } => QueueState::Queued,
        FileState::Paused { .. } => QueueState::Paused,
        FileState::Done { .. } => QueueState::Done,
        FileState::Failed { .. } => QueueState::Failed,
        FileState::Cancelled => QueueState::Cancelled,
        _ => QueueState::Running,
    }
}

/// The file's own name, out of the path the engine carries.
fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// The counts the queue's aggregate line is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aggregate {
    /// The tasks that are moving or about to.
    pub active: usize,
    /// The tasks that are waiting for a slot.
    pub waiting: usize,
    /// The tasks that are stopped and can be started again.
    pub paused: usize,
    /// The tasks that are finished.
    pub done: usize,
    /// The tasks that stopped for good.
    pub failed: usize,
    /// The tasks the person stopped.
    pub cancelled: usize,
    /// How many bytes have moved.
    pub bytes_done: u64,
    /// How many bytes there are.
    pub bytes_total: u64,
    /// The throughput, in bytes per second.
    pub throughput_bps: u64,
}

impl Aggregate {
    /// How many rows the queue holds.
    pub fn total(&self) -> usize {
        self.active + self.waiting + self.paused + self.done + self.failed + self.cancelled
    }
}

/// The counts of the rows.
///
/// The **elapsed** time is an argument and not a clock the module reads: the
/// window knows how long the queue has been running, and a function that
/// read a clock would answer a different number every time it was asked.
pub fn aggregate(rows: &[QueueRow], elapsed: Duration) -> Aggregate {
    let mut counts = Aggregate::default();
    for row in rows {
        match row.state {
            QueueState::Running => counts.active += 1,
            QueueState::Queued => counts.waiting += 1,
            QueueState::Paused => counts.paused += 1,
            QueueState::Done => counts.done += 1,
            QueueState::Failed => counts.failed += 1,
            QueueState::Cancelled => counts.cancelled += 1,
        }
        counts.bytes_done += row.done;
        counts.bytes_total += row.total;
    }
    let seconds = elapsed.as_secs_f64();
    if seconds > 0.0 {
        counts.throughput_bps = (counts.bytes_done as f64 / seconds) as u64;
    }
    counts
}

/// The aggregate line: `2 active · 1 waiting · 5 done · 0 failed`.
///
/// The **throughput** is added only when the setting asks for it
/// (`transfer.show_throughput`) — a line that always carries a speed is a
/// line that is always changing, and a person reading the states cannot
/// read them.
pub fn aggregate_line(counts: &Aggregate, show_throughput: bool) -> String {
    let mut parts = vec![
        tr!("transfer-queue.count-active", "count" => &counts.active.to_string()),
        tr!(
            "transfer-queue.count-waiting",
            "count" => &counts.waiting.to_string()
        ),
        tr!("transfer-queue.count-done", "count" => &counts.done.to_string()),
        tr!(
            "transfer-queue.count-failed",
            "count" => &counts.failed.to_string()
        ),
    ];
    if counts.paused > 0 {
        parts.push(tr!(
            "transfer-queue.count-paused",
            "count" => &counts.paused.to_string()
        ));
    }
    if counts.cancelled > 0 {
        parts.push(tr!(
            "transfer-queue.count-cancelled",
            "count" => &counts.cancelled.to_string()
        ));
    }
    if show_throughput {
        let (speed, unit) = format_rate(counts.throughput_bps);
        parts.push(tr!(
            "transfer-queue.throughput-unit",
            "speed" => &speed,
            "unit" => unit
        ));
    }
    parts.join(" · ")
}

/// The queue: the rows, and the two things the window asks of it.
#[derive(Debug, Clone, Default)]
pub struct TransferQueue {
    /// The rows, in the order the engine gave them.
    rows: Vec<QueueRow>,
    /// Whether the aggregate line carries the throughput.
    show_throughput: bool,
    /// Whether *"cancel all"* is **armed** — the confirmation.
    ///
    /// The arming is a **two-step**: the first press says what the second
    /// one will do, and the second one does it. A confirmation that is a
    /// panel of its own cannot be drawn while the panel that asked the
    /// question is open, and a "cancel all" that happens on the first press
    /// is the thing this arming exists to prevent.
    cancel_all_armed: bool,
    /// `(when, total bytes moved)` samples of the last few seconds: the speed
    /// is the bytes that **actually moved** in this window, and not the total
    /// over the time since the page opened.
    samples: std::collections::VecDeque<(std::time::Instant, u64)>,
    /// Progress samples per task for the row's speed and ETA.
    row_samples:
        std::collections::BTreeMap<u64, std::collections::VecDeque<(std::time::Instant, u64)>>,
    /// First observed time for each row, retained after the live-rate window ages.
    row_started: std::collections::BTreeMap<u64, (std::time::Instant, u64)>,
    /// Aggregate baseline for the current active run.
    aggregate_started: Option<(std::time::Instant, u64)>,
    aggregate_active: bool,
}

/// How far back the speed readout looks.
const SPEED_WINDOW: Duration = Duration::from_secs(5);

/// Bytes per second over the samples of the last [`SPEED_WINDOW`]; `0` when
/// nothing moved in it.
pub fn windowed_speed(
    samples: &std::collections::VecDeque<(std::time::Instant, u64)>,
    now: std::time::Instant,
) -> u64 {
    let Some(&(newest_at, newest)) = samples.back() else {
        return 0;
    };
    if now.saturating_duration_since(newest_at) > SPEED_WINDOW {
        return 0;
    }
    let measured = samples.iter().find(|(at, _)| {
        now.saturating_duration_since(*at) <= SPEED_WINDOW
            && newest_at.saturating_duration_since(*at) >= Duration::from_millis(250)
    });
    // Two samples at least 250 ms apart give a useful live rate. Before that,
    // the recent average remains available for short transfers.
    let (start_at, start_bytes) = measured.map_or((newest_at, newest), |sample| *sample);
    average_speed(
        newest.saturating_sub(start_bytes),
        newest_at.saturating_duration_since(start_at),
    )
}

impl TransferQueue {
    fn note_sample(&mut self) {
        let now = std::time::Instant::now();
        let bytes: u64 = self.rows.iter().map(|row| row.done).sum();
        let active = self.rows.iter().any(|row| row.state == QueueState::Running);
        if active && !self.aggregate_active {
            self.aggregate_started = Some((now, bytes));
        }
        self.aggregate_active = active;
        if self.samples.back().is_some_and(|&(_, last)| last == bytes) {
            // Unchanged bytes still age the window, but only the newest
            // timestamp matters; keep one sample per distinct value.
            if let Some(back) = self.samples.back_mut() {
                back.0 = now;
            }
        } else {
            self.samples.push_back((now, bytes));
        }
        while self
            .samples
            .front()
            .is_some_and(|&(at, _)| now.saturating_duration_since(at) > SPEED_WINDOW)
            && self.samples.len() > 2
        {
            self.samples.pop_front();
        }
    }

    /// An empty queue.
    pub fn new() -> TransferQueue {
        TransferQueue::default()
    }

    /// A queue that shows the throughput in its aggregate line.
    pub fn with_throughput(show: bool) -> TransferQueue {
        TransferQueue {
            show_throughput: show,
            ..TransferQueue::default()
        }
    }

    /// The rows.
    pub fn rows(&self) -> &[QueueRow] {
        &self.rows
    }

    /// The rows, to change them.
    pub fn rows_mut(&mut self) -> &mut [QueueRow] {
        &mut self.rows
    }

    /// Replaces the rows — the engine's own snapshot.
    pub fn set_rows(&mut self, rows: Vec<QueueRow>) {
        self.rows = rows;
        let now = std::time::Instant::now();
        let samples: Vec<(u64, u64)> = self.rows.iter().map(|row| (row.id, row.done)).collect();
        for (id, bytes) in samples {
            self.note_row_sample(id, bytes, now);
        }
        self.note_sample();
    }

    /// Adds a row — a transfer that was **planned** and not yet started.
    pub fn push(&mut self, row: QueueRow) {
        self.rows.push(row);
    }

    /// Puts the **engine's own rows** into the queue.
    ///
    /// A row whose identifier is already there is **replaced** — the engine is
    /// the only source of a row's progress, and a second copy would be a
    /// second answer to "how far along is this file" — and a row that is new
    /// is **added**.
    pub fn merge(&mut self, rows: Vec<QueueRow>) {
        let now = std::time::Instant::now();
        for mut row in rows {
            if let Some(existing) = self.rows.iter().find(|existing| existing.id == row.id) {
                row.done = row.done.max(existing.done);
                if row.details.is_none()
                    || (existing.state == QueueState::Done && row.state == QueueState::Done)
                {
                    row.details = existing.details;
                }
            }
            self.note_row_sample(row.id, row.done, now);
            if let Some(details) = row.details.as_mut() {
                if row.state == QueueState::Done {
                    if details.duration.is_none() {
                        let duration = self
                            .row_started
                            .get(&row.id)
                            .map(|(started, _)| now.saturating_duration_since(*started))
                            .unwrap_or_default();
                        details.duration = Some(duration);
                        details.speed_bps = average_speed(
                            self.row_started
                                .get(&row.id)
                                .map_or(row.done, |(_, started_bytes)| {
                                    row.done.saturating_sub(*started_bytes)
                                }),
                            duration,
                        );
                    }
                    details.eta_seconds = None;
                } else {
                    let measured = self
                        .row_samples
                        .get(&row.id)
                        .map_or(0, |samples| windowed_speed(samples, now));
                    details.speed_bps = if measured > 0 {
                        measured
                    } else {
                        self.row_started.get(&row.id).map_or(0, |(started, bytes)| {
                            average_speed(
                                row.done.saturating_sub(*bytes),
                                now.saturating_duration_since(*started),
                            )
                        })
                    };
                    details.duration = None;
                    details.eta_seconds = (details.speed_bps > 0)
                        .then(|| row.total.saturating_sub(row.done) / details.speed_bps);
                }
            }
            match self.rows.iter_mut().find(|existing| existing.id == row.id) {
                Some(existing) => *existing = row,
                None => self.rows.push(row),
            }
        }
        self.note_sample();
    }

    fn note_row_sample(&mut self, id: u64, bytes: u64, now: std::time::Instant) {
        self.row_started.entry(id).or_insert((now, bytes));
        let samples = self.row_samples.entry(id).or_default();
        if samples
            .back()
            .is_none_or(|&(_, previous)| previous != bytes)
        {
            samples.push_back((now, bytes));
        }
        while samples
            .front()
            .is_some_and(|&(at, _)| now.saturating_duration_since(at) > SPEED_WINDOW)
            && samples.len() > 2
        {
            samples.pop_front();
        }
    }

    /// Removes a row by the engine's identifier.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.rows.len();
        self.rows.retain(|row| row.id != id);
        self.rows.len() != before
    }

    /// The counts of the rows.
    pub fn counts(&self, elapsed: Duration) -> Aggregate {
        let mut counts = aggregate(&self.rows, elapsed);
        let now = std::time::Instant::now();
        let measured = windowed_speed(&self.samples, now);
        counts.throughput_bps = if measured > 0 {
            measured
        } else if counts.active > 0 {
            self.aggregate_started.map_or(0, |(started, bytes)| {
                average_speed(
                    counts.bytes_done.saturating_sub(bytes),
                    now.saturating_duration_since(started),
                )
            })
        } else {
            0
        };
        counts
    }

    /// The aggregate line.
    pub fn aggregate_line(&self, elapsed: Duration) -> String {
        let counts = self.counts(elapsed);
        // A live queue always reports its current total throughput; the
        // preference only controls the idle summary.
        aggregate_line(&counts, self.show_throughput || counts.active > 0)
    }

    /// Whether the throughput is shown.
    pub fn shows_throughput(&self) -> bool {
        self.show_throughput
    }

    /// Whether *"cancel all"* is armed.
    pub fn cancel_all_armed(&self) -> bool {
        self.cancel_all_armed
    }

    /// Arms *"cancel all"* — the first press.
    ///
    /// It answers the sentence the status strip shows, so the person knows
    /// what the second press will do. The sentence is the **catalogue's**.
    pub fn arm_cancel_all(&mut self) -> String {
        self.cancel_all_armed = true;
        tr!("transfer-queue.cancel-all-armed")
    }

    /// The *"cancel all"* is **disarmed** — the queue goes back to waiting.
    pub fn disarm_cancel_all(&mut self) {
        self.cancel_all_armed = false;
    }

    /// Takes the arming away, and says whether it was there.
    ///
    /// The caller asks **once**: the second press consumes the arming, and a
    /// third press has to arm it again — otherwise a person who pressed
    /// twice by accident would cancel everything.
    pub fn take_cancel_all(&mut self) -> bool {
        let armed = self.cancel_all_armed;
        self.cancel_all_armed = false;
        armed
    }
}

/// One transfer the Files tab has planned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTransfer {
    /// The path the bytes are read from.
    pub source: String,
    /// The path the bytes are written to.
    pub destination: String,
    /// Whether the source is a **folder** — and then the transfer is the
    /// whole tree.
    pub is_folder: bool,
    /// How many files the folder holds, when the pane knows.
    pub files: Option<u64>,
}

impl PlannedTransfer {
    /// The row's name — the file's own name.
    pub fn name(&self) -> String {
        file_name_of(&self.source)
    }

    /// The row's text: the name, and the **folder of N files** when the
    /// source is a folder.
    ///
    /// The two sentences are the **catalogue's**: a folder's row says what the
    /// folder is in the words a person reads.
    pub fn text(&self) -> String {
        match (self.is_folder, self.files) {
            (true, Some(files)) => tr!(
                "transfer-queue.folder-of-files",
                "name" => &self.name(),
                "files" => &files.to_string()
            ),
            (true, None) => tr!("transfer-queue.folder", "name" => &self.name()),
            (false, _) => self.name(),
        }
    }
}

/// The plan of a **paste**.
///
/// The two halves are the two answers a person needs: the transfers the
/// paste makes, and the paths that were **refused** — with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastePlan {
    /// The transfers the paste makes.
    pub transfers: Vec<PlannedTransfer>,
    /// The sentences that say why a path was refused.
    pub refusals: Vec<String>,
}

/// Which part of the **Files page** has the keyboard.
///
/// The page is a **tab** with several parts, and the keyboard moves between
/// them — the same way the panel's `Tab` moved between its lists and its
/// buttons, and for the same reason: a control that cannot be reached from
/// the keyboard is a control a person cannot use without a mouse.
///
/// ## The order, and why it is one list
///
/// The five regions in the order the keyboard walks them: the two panes, the
/// toolbar, the queue and the queue's own buttons. The **left** pane first,
/// because the person opened the page to look at **this** machine's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesRegion {
    /// The **local pane**'s rows.
    Local,
    /// The **remote pane**'s rows.
    Remote,
    /// The **toolbar**'s buttons.
    Toolbar,
    /// The **queue**'s rows.
    Queue,
    /// The **queue's own buttons**.
    QueueButtons,
}

impl FilesRegion {
    /// The regions, in the order the keyboard walks them.
    pub const ORDER: [FilesRegion; 5] = [
        FilesRegion::Local,
        FilesRegion::Remote,
        FilesRegion::Toolbar,
        FilesRegion::Queue,
        FilesRegion::QueueButtons,
    ];

    /// The region's own name — for the a11y tree and for the tests.
    pub fn as_str(self) -> &'static str {
        match self {
            FilesRegion::Local => "local",
            FilesRegion::Remote => "remote",
            FilesRegion::Toolbar => "toolbar",
            FilesRegion::Queue => "queue",
            FilesRegion::QueueButtons => "queue-buttons",
        }
    }

    /// The region's **next** one, and the one before it.
    ///
    /// The walk **wraps**: a person who walks past the last region and
    /// presses `Tab` again is back at the first, and a walk that stopped at
    /// the end would leave the regions after it unreachable without a mouse.
    pub fn step(self, back: bool) -> FilesRegion {
        let order = FilesRegion::ORDER;
        let index = order.iter().position(|region| *region == self).unwrap_or(0);
        let next = if back {
            (index + order.len() - 1) % order.len()
        } else {
            (index + 1) % order.len()
        };
        order[next]
    }
}

/// A path field that has the keyboard: its text, the caret and the selection,
/// the last two in characters.
pub type PathEdit = (String, usize, Option<(usize, usize)>);

/// One row of the **Files page**.
///
/// The three **columns** the pane's own model has: the name, the size and
/// when it changed.
///
/// The size and the date are **words** and not numbers, and the reason is the
/// painter's: a list view measures its cells, and a cell that was measured as
/// a number would be measured as a number's **width**. The words are made
/// **once**, where the zone is known, and not once per frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesPageRow {
    /// The entry's own name.
    pub name: String,
    /// Its size, in the shortest spelling that is still true.
    pub size: String,
    /// When it changed — the local date.
    pub modified: String,
    /// Whether the person **selected** this row.
    ///
    /// The selection is the pane's own, and the page draws it: a row that is
    /// selected and not drawn as selected is a row the person cannot see they
    /// picked.
    pub selected: bool,
    /// What the entry is — the icon that starts the row.
    pub kind: crate::file_pane::EntryKind,
}

/// The settings the **Files tab** reads.
///
/// The keys are read through the schema, and this is their **first product
/// reader**: among them `sftp.transfer_mode`.
///
/// ## The one key that is **not** here
///
/// `sftp.download_dir` — where a download lands — is **not** in this
/// struct, and it is not in the tab either. The key is read by the **one**
/// thing that decides where a download goes: the **window's own image** of
/// the settings, at the moment the OS's Save dialog is put up. A copy of the
/// key taken when the tab was built is a **snapshot**, and a snapshot answers
/// a question about the folder the person had *then*.
#[derive(Debug, Clone)]
pub struct FilesSettings {
    /// `sftp.transfer_mode` — `binary` or `ascii`.
    pub mode: TransferMode,
    /// `sftp.copy_mode` — what happens when the destination is there.
    pub copy_mode: CopyMode,
    /// `transfer.show_throughput` — whether the aggregate line carries the
    /// throughput.
    pub show_throughput: bool,
    /// `sftp.hidden_files` — whether the hidden entries are shown.
    pub hidden_files: bool,
    /// `sftp.default_sort` — the column the listing is sorted by.
    pub default_sort: String,
    /// `sftp.show_owner` — whether the owner column is shown.
    pub show_owner: bool,
    /// `sftp.view_mode` — how the listing is drawn.
    pub view_mode: String,
    /// `sftp.local_start_dir` — the folder the local pane starts in.
    pub local_start_dir: String,
    /// `sftp.remote_start_dir` — the folder the remote pane starts in when
    /// the session does not say.
    pub remote_start_dir: String,
}

impl Default for FilesSettings {
    /// The **schema's** defaults — read out of the schema and not written
    /// out here.
    fn default() -> FilesSettings {
        FilesSettings::from_settings(&emuterra_session::Settings::default())
    }
}

impl FilesSettings {
    /// The settings, read out of the schema.
    pub fn from_settings(settings: &Settings) -> FilesSettings {
        FilesSettings {
            mode: TransferMode::from_settings(settings),
            copy_mode: CopyMode::from_settings(settings),
            show_throughput: settings.bool_or_default("transfer.show_throughput"),
            hidden_files: settings.bool_or_default("sftp.hidden_files"),
            default_sort: settings
                .str_or_default("sftp.default_sort")
                .trim()
                .to_string(),
            show_owner: settings.bool_or_default("sftp.show_owner"),
            view_mode: settings.str_or_default("sftp.view_mode").trim().to_string(),
            local_start_dir: settings
                .str_or_default("sftp.local_start_dir")
                .trim()
                .to_string(),
            remote_start_dir: settings
                .str_or_default("sftp.remote_start_dir")
                .trim()
                .to_string(),
        }
    }

    /// The pane the settings describe — the **same** pane model the SFTP
    /// side tab uses.
    pub fn pane(&self) -> FilePane {
        let mut pane = FilePane::new();
        pane.set_show_hidden(self.hidden_files);
        pane.set_sort_column(crate::file_pane::SortColumn::parse(&self.default_sort));
        pane.set_show_owner(self.show_owner);
        pane.set_view_mode(crate::file_pane::ViewMode::parse(&self.view_mode));
        pane
    }
}

/// The **columns** of a Files pane, in the order they are drawn.
///
/// The names are the **state file's** names: a remembered width is written
/// under its column's name, and a name the file and the drawing disagreed
/// about would be a width remembered for the wrong column.
pub const FILES_COLUMNS: [&str; 3] = ["name", "size", "date"];

/// The sort column a **column index** names.
///
/// The pane's columns are Name · Size · Modified and the model's are
/// Name · Size · Date, and the two names are **one** answer here — a header
/// that sorted by a column the model does not have would be a header that
/// sorts nothing.
pub fn files_sort_column(index: usize) -> crate::file_pane::SortColumn {
    match index {
        1 => crate::file_pane::SortColumn::Size,
        2 => crate::file_pane::SortColumn::Date,
        _ => crate::file_pane::SortColumn::Name,
    }
}

/// The pane's sort — the column and the direction — as the header shows it.
///
/// `None` when **nobody** chose the sort: the pane's own default is not a
/// choice, and the state file keeps that difference.
pub fn sort_of(pane: &crate::file_pane::FilePane) -> Option<(crate::file_pane::SortColumn, bool)> {
    pane.is_sorted()
        .then(|| (pane.sort_column(), pane.is_descending()))
}

/// The size of a file, in the shortest spelling that is still true.
///
/// A size of zero is **not** shown: an empty file and a file whose size the
/// server did not send are two different facts, and the second one is not
/// "0 bytes".
pub fn page_size(size: u64) -> String {
    if size == 0 {
        return String::new();
    }
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// The tasks the **journal** offers at start-up.
///
/// The journal is the **one** answer: a task that was running when the
/// window was killed is offered here, and the CLI's `emt transfer ls`
/// says the same thing about the same task.
pub fn resume_offer(journal: &Journal) -> Vec<String> {
    resume_offer_tasks(journal)
        .iter()
        .map(|task| {
            let destination = match task.direction {
                emuterra_transfer::journal::TransferDirection::ToLocal => &task.local,
                emuterra_transfer::journal::TransferDirection::ToServer => &task.remote,
            };
            let name = file_name_of(destination);
            match task.state {
                JournalState::Paused => tr!("transfer-queue.resume-paused", "name" => &name),
                JournalState::Running => tr!("transfer-queue.resume-running", "name" => &name),
                _ => tr!("transfer-queue.resume-waiting", "name" => &name),
            }
        })
        .collect()
}

/// Unique resumable journal tasks, keyed by task id or host and paths.
pub fn resume_offer_tasks(journal: &Journal) -> Vec<emuterra_transfer::journal::JournalTask> {
    use std::collections::HashSet;

    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    journal
        .tasks()
        .iter()
        .filter(|task| task.state.is_resumable())
        .filter(|task| {
            let id = (task.target.clone(), task.id.clone());
            let path = (task.target.clone(), task.local.clone(), task.remote.clone());
            if ids.contains(&id) || paths.contains(&path) {
                return false;
            }
            ids.insert(id);
            paths.insert(path);
            true
        })
        .cloned()
        .collect()
}

/// The entries of a local folder, as the pane's model wants them.
///
/// The listing is **sorted by name** and the directories come first, because
/// that is what the pane does with any listing it is given.
///
/// A folder that cannot be read is the **empty** list here; the Files tab asks
/// [`local_listing`] instead so that it can say *why* the pane is empty. This
/// shape stays because the listing itself is the same list either way.
pub fn local_entries(path: &Path) -> Vec<Entry> {
    local_listing(path).unwrap_or_default()
}

/// The entries of a local folder, or the reason the folder could not be read.
///
/// The read is **synchronous** and there is no listing in flight: the caller
/// has the answer before it can draw a frame, and a `Loading` state for it
/// would be a state no frame ever shows.
pub fn local_listing(path: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = Vec::new();
    let reader = std::fs::read_dir(path)?;
    for entry in reader.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => crate::file_pane::EntryKind::Directory,
            Ok(file_type) if file_type.is_symlink() => crate::file_pane::EntryKind::Symlink,
            _ => crate::file_pane::EntryKind::File,
        };
        let mut item = Entry {
            name,
            kind,
            size: 0,
            modified: None,
            owner: None,
            hidden: false,
            permissions: None,
        };
        // The size is the **file's own**, and it is read through the
        // folder's path: a name on its own names a file in the working
        // directory, which is not the folder the person is looking at.
        if let Ok(metadata) = entry.path().symlink_metadata() {
            item = item.with_size(metadata.len());
            // The date is the file's own, in the same unit the remote pane's
            // entries carry: seconds since the epoch.
            if let Some(seconds) = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_secs() as i64)
            {
                item = item.with_modified(seconds);
            }
        }
        entries.push(item);
    }
    Ok(entries)
}

/// The plan a transfer's **request** carries — the view model's row.
pub fn planned_from_queued(transfer: &emuterra_core::transfer::QueuedTransfer) -> PlannedTransfer {
    PlannedTransfer {
        source: transfer.source.clone(),
        destination: transfer.destination.clone(),
        is_folder: transfer.is_folder,
        files: None,
    }
}

/// The request a plan becomes — the engine's own row.
pub fn queued_from_planned(
    transfer: PlannedTransfer,
    conflict: ConflictRule,
) -> emuterra_core::transfer::QueuedTransfer {
    emuterra_core::transfer::QueuedTransfer {
        source: transfer.source,
        destination: transfer.destination,
        is_folder: transfer.is_folder,
        conflict,
    }
}

/// The path the **Save** dialog's answer names — or why it may not.
///
/// The answer must name a **file**: an absolute path, with a name of its
/// own, and not a folder (a path that ends in a separator names a folder,
/// and a file cannot be written into a folder).
pub fn save_as_destination(path: &str) -> Result<String, String> {
    let destination = std::path::PathBuf::from(path);
    #[cfg(windows)]
    let ends_in_separator = path.ends_with(['\\', '/']);
    #[cfg(not(windows))]
    let ends_in_separator = path.ends_with('/');
    if !destination.is_absolute() || destination.file_name().is_none() || ends_in_separator {
        return Err("choose an absolute file path".to_string());
    }
    Ok(destination.display().to_string())
}

/// The **mode** of a local file — the permission bits on Unix, and `None`
/// where the platform has no mode of its own (Windows).
///
/// The mode is not invented where the platform has none: the file's
/// **read-only** flag is a flag and not a mode, so the answer is *no mode*.
pub fn local_mode(metadata: &std::fs::Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(metadata.permissions().mode() & 0o7777)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

#[cfg(test)]
mod conflict_tests {
    use super::*;

    fn plan(destination: &str, is_folder: bool) -> PlannedTransfer {
        PlannedTransfer {
            source: format!("/src/{destination}"),
            destination: destination.to_string(),
            is_folder,
            files: None,
        }
    }

    #[test]
    fn an_answer_name_speaks_for_the_answer() {
        for answer in [
            ConflictAnswer::Overwrite,
            ConflictAnswer::Skip,
            ConflictAnswer::Rename,
        ] {
            assert_eq!(ConflictAnswer::parse(answer.name()), Some(answer));
        }
        assert_eq!(ConflictAnswer::parse("nonsense"), None);
    }

    #[test]
    fn a_name_that_is_not_there_goes_without_a_question() {
        let outcome = conflict_outcome(false, CopyMode::Prompt, &plan("/a/b.txt", false));
        match outcome {
            ConflictOutcome::Ready { rule, transfer } => {
                assert_eq!(rule, ConflictRule::Overwrite);
                assert_eq!(transfer.destination, "/a/b.txt");
            }
            other => panic!("the transfer was not ready: {other:?}"),
        }
    }

    #[test]
    fn a_name_that_is_there_waits_for_the_person() {
        let outcome = conflict_outcome(true, CopyMode::Prompt, &plan("/a/b.txt", false));
        assert_eq!(outcome, ConflictOutcome::Asks);
    }

    #[test]
    fn the_skip_of_a_folder_is_a_merge_and_the_skip_of_a_file_sends_nothing() {
        let folder = conflict_outcome(true, CopyMode::Skip, &plan("/a/b", true));
        match folder {
            ConflictOutcome::Ready { rule, .. } => assert_eq!(rule, ConflictRule::Skip),
            other => panic!("the folder was not merged: {other:?}"),
        }
        let file = conflict_outcome(true, CopyMode::Skip, &plan("/a/b.txt", false));
        assert_eq!(file, ConflictOutcome::Skipped);
    }

    #[test]
    fn the_rename_writes_beside_the_destination() {
        let outcome = conflict_outcome(true, CopyMode::Rename, &plan("/a/b.txt", false));
        match outcome {
            ConflictOutcome::Ready { transfer, rule } => {
                assert_eq!(rule, ConflictRule::Overwrite);
                assert!(transfer.destination.starts_with("/a/b ("), "{transfer:?}");
            }
            other => panic!("the transfer was not renamed: {other:?}"),
        }
    }

    #[test]
    fn the_overwrite_mode_never_asks() {
        let outcome = conflict_outcome(true, CopyMode::Overwrite, &plan("/a/b.txt", false));
        assert!(matches!(outcome, ConflictOutcome::Ready { .. }));
    }

    #[test]
    fn a_plan_and_its_request_carry_the_same_facts() {
        let request = emuterra_core::transfer::QueuedTransfer {
            source: "/src/b.txt".to_string(),
            destination: "/dst/b.txt".to_string(),
            is_folder: false,
            conflict: ConflictRule::Overwrite,
        };
        let planned = planned_from_queued(&request);
        assert_eq!(planned.source, request.source);
        assert_eq!(planned.destination, request.destination);
        let back = queued_from_planned(planned, ConflictRule::Skip);
        assert_eq!(back.source, request.source);
        assert_eq!(back.conflict, ConflictRule::Skip);
    }

    #[test]
    fn the_save_answer_must_name_a_file() {
        assert!(save_as_destination("relative.txt").is_err());
        assert!(save_as_destination("/tmp/").is_err());
        let absolute = if cfg!(windows) {
            r"C:\tmp\a.txt"
        } else {
            "/tmp/a.txt"
        };
        assert_eq!(save_as_destination(absolute), Ok(absolute.to_string()));
    }
}
