//! The **rotation dialog** — the five steps, one by one, as they happen.
//!
//! ## The worker never touches the window
//!
//! The rotation makes **two connections** and rewrites a file on the server,
//! and it must not run on the thread that draws. So it runs on a **worker
//! thread**, and the only way anything reaches the window is a **channel** the
//! event loop drains — the same shape as the prompt bridge
//! ([`crate::prompt`]), and for the same reason: a worker that touched the
//! window would be a data race with the frame that is being drawn.
//!
//! ## What the panel shows
//!
//! A person who is told "the rotation failed" and nothing else does not know
//! whether they are locked out.
//!
//! ## Install and rotate, one panel
//!
//! Which of the two is a **fact** about the host ([`host_facts`]: does it have
//! a private key?), so the button reads *Install key…* or *Rotate key…* and
//! never both. Before the run starts, a small form ([`setup_modal`]) shows the
//! key the host will get by default — the folder's, or its own — and its *Key*
//! row takes an explicit choice: `group`, `host`, or a key file.
//!
//! ## The rule the panel exists to make visible
//!
//! **Nothing is removed before the new key has been proved.** The panel shows
//! the steps in order for exactly that reason: a person watching it can see
//! that the old key is still on the server while the verification is running.

use emuterra_session::tr;
use std::sync::mpsc::{Receiver, RecvError, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;

use emuterra_core::host_key::KnownHostsVerifier;
pub use emuterra_core::key_scope::Operation;
use emuterra_core::key_scope::{self, KeyChoice, KeyHold, KeyScope, KeyTarget};
use emuterra_core::password::KeyringPasswordSource;
use emuterra_core::rotate::{
    install, rotate, BookmarkTarget, HostKeyVerifier, RotationContext, RotationError, RotationPlan,
    RotationReport, ServerState, Step, StepNote, StepResult,
};
use emuterra_core::rotate::{FilesState, KeyOrigin};
use emuterra_sshconf::ResolvedHost;

use crate::connect::{BridgeAsker, BridgePassphrase, PasswordSetup};
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::PromptBridge;
use crate::session_sheet::SETTINGS_FILE;

/// The button that closes the panel.
pub const CLOSE: &str = "close";

/// The title of the panel.
pub const TITLE: &str = "rotate-dialog.title";

/// The title of the panel when it **installs** a key.
pub const INSTALL_TITLE: &str = "rotate-dialog.install-title";

/// The setup form's button that starts the run.
pub const START: &str = "start";

/// The setup form's button that leaves without running anything.
pub const CANCEL: &str = "cancel";
/// The failure panel's *Copy details* button: the whole error text goes to
/// the clipboard.
pub const COPY_DETAILS: &str = "copy-details";

/// The setup form's *Key* row.
pub const KEY_FIELD: &str = "key";
/// The optional private-key path used only when the file option is selected.
pub const KEY_PATH_FIELD: &str = "key-path";

/// The setup form's **Browse…** button: the OS's *Open* dialog, in the keys
/// directory, fills the *Key* row.
pub const BROWSE: &str = "browse";

/// The translated label for the Browse action, shared with the app's conditional row.
pub fn browse_label() -> String {
    tr!("rotate-dialog.browse")
}

/// The folder the *Browse…* dialog opens in: **the keys directory** — the
/// ssh config's own directory (`~/.ssh` in the product), the same folder new
/// keys are written to ([`key_scope::key_dir_of`]), not a second copy of it.
pub fn keys_dir(source: &RotationSource) -> std::path::PathBuf {
    key_scope::key_dir_of(&source.ssh_config)
}

/// The *Open* request *Browse…* asks: a single file, in [`keys_dir`].
pub fn browse_request(source: &RotationSource) -> crate::file_dialog::PickRequest {
    crate::file_dialog::PickRequest::open().in_folder(keys_dir(source))
}

/// What a picked file means for the *Key* row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedKey {
    /// The private key the row is filled with.
    pub path: std::path::PathBuf,
    /// A sentence to say when the choice was **changed** (a `.pub` file
    /// became the private key next to it).
    pub note: Option<String>,
}

/// Why a picked file is not a key choice.
///
/// Each variant is **one** refusal of the *Open* row, and `Display` prints the
/// dialog's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickKeyError {
    /// A `.pub` file was picked and the private key next to it is not there.
    PubWithoutPrivate {
        /// The file that was picked.
        path: String,
    },
    /// The file is not a private key.
    NotAKey {
        /// The file that was picked.
        path: String,
    },
}

impl std::fmt::Display for PickKeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PubWithoutPrivate { path } => f.write_str(&tr!(
                "rotate-dialog.pub-without-private",
                "path" => path.as_str(),
            )),
            Self::NotAKey { path } => {
                f.write_str(&tr!("rotate-dialog.not-a-key", "path" => path.as_str()))
            }
        }
    }
}

impl std::error::Error for PickKeyError {}

impl From<PickKeyError> for String {
    fn from(error: PickKeyError) -> String {
        error.to_string()
    }
}

/// Reads a picked file as a key choice: a private key file as it is, a `.pub`
/// file as the private key next to it when that exists. Anything else is
/// refused with the dialog's own sentence.
pub fn key_from_pick(picked: &std::path::Path) -> Result<PickedKey, PickKeyError> {
    let shown = picked.display().to_string();
    if picked.extension().is_some_and(|e| e == "pub") {
        let private = picked.with_extension("");
        if private.is_file() && looks_like_private_key(&private) {
            return Ok(PickedKey {
                note: Some(
                    tr!("rotate-dialog.picked-private", "path" => private.display().to_string().as_str()),
                ),
                path: private,
            });
        }
        return Err(PickKeyError::PubWithoutPrivate { path: shown });
    }
    if looks_like_private_key(picked) {
        Ok(PickedKey {
            path: picked.to_path_buf(),
            note: None,
        })
    } else {
        Err(PickKeyError::NotAKey { path: shown })
    }
}

/// Whether the file begins like a PEM / OpenSSH private key.
fn looks_like_private_key(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 256];
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let n = file.read(&mut head).unwrap_or(0);
    let text = String::from_utf8_lossy(&head[..n]);
    text.trim_start().starts_with("-----BEGIN") && text.contains("PRIVATE KEY")
}

/// What the worker tells the window.
///
/// The **events** and not the finished report alone: the panel shows each step
/// as it happens, and a report that arrived all at once could only be shown
/// all at once.
#[derive(Debug, Clone)]
pub enum RotationEvent {
    /// One step finished.
    Step {
        /// Which step.
        step: Step,
        /// What it did.
        result: StepResult,
    },
    /// The rotation is over — with a report or with a failure.
    Finished(Box<Result<RotationReport, RotationError>>),
}

/// The rotation's state, as the window sees it.
#[derive(Debug, Clone)]
pub struct RotationState {
    /// The host the rotation is for.
    alias: String,
    /// An install or a rotation.
    operation: Operation,
    /// What has happened so far.
    events: Vec<RotationEvent>,
    /// Whether the rotation is over.
    finished: bool,
}

impl RotationState {
    /// A rotation that has not started yet.
    pub fn new(alias: &str) -> Self {
        Self::for_operation(alias, Operation::Rotate)
    }

    /// A run of `operation` that has not started yet.
    pub fn for_operation(alias: &str, operation: Operation) -> Self {
        Self {
            alias: alias.to_string(),
            operation,
            events: Vec::new(),
            finished: false,
        }
    }

    /// An install or a rotation.
    pub fn operation(&self) -> Operation {
        self.operation
    }

    /// The host the rotation is for.
    pub fn alias(&self) -> &str {
        &self.alias
    }

    /// Whether the rotation is over.
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// The result, when there is one.
    pub fn report(&self) -> Option<&RotationReport> {
        self.events.iter().find_map(|e| match e {
            RotationEvent::Finished(finished) => finished.as_ref().as_ref().ok(),
            _ => None,
        })
    }

    /// The whole text of the failure, for *Copy details*: the step, the reason
    /// and both states, one per line.
    pub fn failure_text(&self) -> Option<String> {
        let failure = self.failure()?;
        Some(
            [
                tr!(
                    "rotate-dialog.the-run-stopped-at-step",
                    "number" => &failure.step.number().to_string(),
                    "step" => &step_name(failure.step),
                    "detail" => &note_sentence(&failure.detail)
                ),
                server_sentence(failure.server_state),
                tr!("rotate-dialog.the-files", "files" => &files_state(failure.files_state)),
            ]
            .join(
                "
",
            ),
        )
    }

    /// The failure, when there is one.
    pub fn failure(&self) -> Option<&RotationError> {
        self.events.iter().find_map(|e| match e {
            RotationEvent::Finished(finished) => finished.as_ref().as_ref().err(),
            _ => None,
        })
    }

    /// Records one event.
    pub fn record(&mut self, event: RotationEvent) {
        if let RotationEvent::Finished(_) = event {
            self.finished = true;
        }
        self.events.push(event);
    }

    /// The panel, as the window draws it.
    pub fn modal(&self) -> Modal {
        let mut rows = Vec::new();
        rows.push(ModalRow::Labelled {
            label: tr!("host-key.host-label"),
            value: self.alias.clone(),
        });
        rows.push(ModalRow::Text(match self.operation {
            Operation::Rotate => tr!("rotate-dialog.the-old-key-is-removed-only-after"),
            Operation::Install => tr!("rotate-dialog.the-host-is-pointed-at-the-new-key"),
        }));

        // They stand in the **same disclosure row** the form before the run
        // uses: the constructor's step grouping used to
        // turn them into a raw `>What happens, step by step` line with the
        // steps hidden. The expander is **open**, because the steps are what
        // the panel is for — and it collapses only when the run **failed**,
        // where the failure block is the long thing the person reads and the
        // panel has to stay inside the window.
        let steps = [
            Step::Generate,
            Step::Append,
            Step::Verify,
            Step::RemoveOld,
            Step::PointAt,
        ];
        let done = steps
            .iter()
            .filter(|step| {
                self.events
                    .iter()
                    .any(|e| matches!(e, RotationEvent::Step { step: s, .. } if s == *step))
            })
            .count();
        rows.push(ModalRow::Expander {
            key: "rotate-progress-steps".to_string(),
            title: tr!("rotate-dialog.steps-title"),
            summary: tr!(
                "rotate-dialog.steps-progress",
                "done" => &done.to_string(),
                "total" => &steps.len().to_string()
            ),
            open: self.failure().is_none(),
            rows: steps
                .iter()
                .map(|step| ModalRow::Text(self.step_line(*step)))
                .collect(),
        });

        if let Some(report) = self.report() {
            rows.push(ModalRow::Heading(tr!("rotate-dialog.done")));
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Success,
                text: tr!(
                    "rotate-dialog.the-new-key-is",
                    "identity" => &report.new_identity.display().to_string(),
                    "origin" => &key_origin(report.key_origin)
                ),
            });
            rows.push(ModalRow::Text(server_sentence(report.server_state)));
            if let Some(retired) = &report.retired_identity {
                rows.push(ModalRow::Text(tr!(
                    "rotate-dialog.the-old-key-was-retired-to",
                    "retired" => &retired.display().to_string()
                )));
            }
            if !report.old_key_still_used_by.is_empty() {
                rows.push(ModalRow::Text(tr!(
                    "rotate-dialog.the-old-key-was-kept",
                    "users" => &report.old_key_still_used_by.join(", ")
                )));
            }
            if let Some(hold) = &report.old_key_kept_for {
                rows.push(ModalRow::Text(kept_sentence(hold)));
            }
        }

        if let Some(failure) = self.failure() {
            rows.push(ModalRow::Heading(tr!("rotate-dialog.failed")));
            // The **step**, and **both** states: a person who is told "the
            // rotation failed" and nothing else does not know whether they are
            // locked out.
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Error,
                text: tr!(
                    "rotate-dialog.the-run-stopped-at-step",
                    "number" => &failure.step.number().to_string(),
                    "step" => &step_name(failure.step),
                    "detail" => &note_sentence(&failure.detail)
                ),
            });
            rows.push(ModalRow::Text(server_sentence(failure.server_state)));
            rows.push(ModalRow::Text(tr!(
                "rotate-dialog.the-files",
                "files" => &files_state(failure.files_state)
            )));
        }

        let mut buttons = vec![ModalButton::new(CLOSE, tr!("button-close"))];
        if self.failure().is_some() {
            buttons.insert(0, ModalButton::new(COPY_DETAILS, tr!("error.copy-details")));
        }
        rows.push(ModalRow::Buttons {
            buttons,
            selected: 0,
        });

        Modal::new(title_of(self.operation), rows).with_purpose(ModalPurpose::Rotate)
    }

    /// The line one step makes.
    ///
    /// A step that has not happened says **"waiting"** — not nothing. A panel
    /// with four rows and no fifth would read as a rotation with four steps.
    fn step_line(&self, step: Step) -> String {
        let outcome = self.events.iter().find_map(|e| match e {
            RotationEvent::Step { step: s, result } if *s == step => Some(result.clone()),
            _ => None,
        });
        let what = match outcome {
            None => tr!("rotate-dialog.waiting"),
            Some(StepResult::Done { detail }) => note_sentence(&detail),
            Some(StepResult::Skipped { reason }) => {
                tr!("rotate-dialog.skipped", "reason" => &note_sentence(&reason))
            }
            Some(StepResult::Failed { detail }) => {
                tr!("rotate-dialog.step-failed", "detail" => &note_sentence(&detail))
            }
        };
        format!("  {}. {} — {what}", step.number(), step_name(step))
    }
}

/// The name of a step, in the window's language.
pub(crate) fn step_name(step: Step) -> String {
    match step {
        Step::Generate => tr!("rotate-dialog.step-name-generate"),
        Step::Append => tr!("rotate-dialog.step-name-append"),
        Step::Verify => tr!("rotate-dialog.step-name-verify"),
        Step::RemoveOld => tr!("rotate-dialog.step-name-remove-old"),
        Step::PointAt => tr!("rotate-dialog.step-name-point-at"),
    }
}

/// What the server's `authorized_keys` holds, as a sentence.
pub(crate) fn server_sentence(state: ServerState) -> String {
    let holds = match state {
        ServerState::Unknown => return tr!("rotate-dialog.server-unknown"),
        ServerState::Neither => return tr!("rotate-dialog.server-neither"),
        ServerState::OldKeyOnly => tr!("rotate-dialog.server-old-only"),
        ServerState::BothKeys => tr!("rotate-dialog.server-both"),
        ServerState::NewKeyOnly => tr!("rotate-dialog.server-new-only"),
        ServerState::NewKeyBesidePassword => tr!("rotate-dialog.server-new-and-password"),
    };
    tr!("rotate-dialog.the-server", "server" => &holds)
}

/// What the local files hold.
pub(crate) fn files_state(state: FilesState) -> String {
    match state {
        FilesState::Untouched => tr!("rotate-dialog.files-untouched"),
        FilesState::NewKeyWritten => tr!("rotate-dialog.files-new-written"),
        FilesState::OldKeyRetired => tr!("rotate-dialog.files-old-retired"),
    }
}

/// Where the new key came from.
fn key_origin(origin: KeyOrigin) -> String {
    match origin {
        KeyOrigin::Generated => tr!("rotate-dialog.origin-generated"),
        KeyOrigin::Reused => tr!("rotate-dialog.origin-reused"),
        KeyOrigin::Chosen => tr!("rotate-dialog.origin-chosen"),
    }
}

/// What a step did, or why it did not run or stopped, in the window's language.
/// A library's or the system's own words are passed on inside it.
pub(crate) fn note_sentence(note: &StepNote) -> String {
    let path_of = |path: &std::path::Path| path.display().to_string();
    match note {
        StepNote::KeyReady {
            origin,
            whose,
            path,
            fingerprint,
        } => {
            let whose = match whose {
                KeyTarget::Folder(folder) => {
                    tr!("rotate-dialog.note-whose-folder", "folder" => folder.as_str())
                }
                KeyTarget::File(_) => tr!("rotate-dialog.note-whose-chosen"),
                KeyTarget::Own => tr!("rotate-dialog.note-whose-own"),
            };
            tr!(
                "rotate-dialog.note-key-ready",
                "whose" => &whose,
                "origin" => &key_origin(*origin),
                "path" => &path_of(path),
                "fingerprint" => fingerprint.as_str()
            )
        }
        StepNote::KeyAlreadyOnServer => tr!("rotate-dialog.note-key-already-there"),
        StepNote::KeyAdded => tr!("rotate-dialog.note-key-added"),
        StepNote::KeyAuthenticated => tr!("rotate-dialog.note-key-authenticated"),
        StepNote::KeptWithoutBookmark => tr!("rotate-dialog.note-kept-without-bookmark"),
        StepNote::OldKeyNotOnServer => tr!("rotate-dialog.note-old-not-on-server"),
        StepNote::OldKeyRemoved => tr!("rotate-dialog.note-old-removed"),
        StepNote::OldKeyToBeKept => tr!("rotate-dialog.note-old-to-be-kept"),
        StepNote::NoOldKeyToRemove => tr!("rotate-dialog.note-no-old-key"),
        StepNote::NoBookmarkNamed => tr!("rotate-dialog.note-no-bookmark-named"),
        StepNote::HostUses(path) => tr!("rotate-dialog.note-host-uses", "path" => &path_of(path)),
        StepNote::NoKeyToReplace { alias } => {
            tr!("rotate-dialog.note-no-key-to-replace", "host" => alias.as_str())
        }
        StepNote::OldKeyUnreadable(problem) => {
            tr!("rotate-dialog.note-old-unreadable", "problem" => problem.as_str())
        }
        StepNote::HostHasKey { current, alias } => tr!(
            "rotate-dialog.note-host-has-key",
            "path" => &path_of(current),
            "host" => alias.as_str()
        ),
        StepNote::ChosenKeyInUse(path) => {
            tr!("rotate-dialog.note-chosen-in-use", "path" => &path_of(path))
        }
        StepNote::ChosenKeyMissing(path) => {
            tr!("rotate-dialog.note-chosen-missing", "path" => &path_of(path))
        }
        StepNote::PublicKeyUnreadable { path, problem } => tr!(
            "rotate-dialog.note-public-unreadable",
            "path" => &path_of(path),
            "problem" => problem.as_str()
        ),
        StepNote::NoPublicLine(path) => {
            tr!("rotate-dialog.note-no-public-line", "path" => &path_of(path))
        }
        StepNote::Unreachable(problem) => {
            tr!("rotate-dialog.note-unreachable", "problem" => problem.as_str())
        }
        StepNote::NotAuthenticated(problem) => {
            tr!("rotate-dialog.note-not-authenticated", "problem" => problem.as_str())
        }
        StepNote::ReadFailed(problem) => {
            tr!("rotate-dialog.note-read-failed", "problem" => problem.as_str())
        }
        StepNote::ReadExit { status, stderr } => tr!(
            "rotate-dialog.note-read-exit",
            "status" => &status.to_string(),
            "stderr" => stderr.as_str()
        ),
        StepNote::WriteFailed(problem) => {
            tr!("rotate-dialog.note-write-failed", "problem" => problem.as_str())
        }
        StepNote::WriteExit { status, stderr } => tr!(
            "rotate-dialog.note-write-exit",
            "status" => &status.to_string(),
            "stderr" => stderr.as_str()
        ),
        StepNote::Other(text) => text.clone(),
    }
}

/// The file an install creates for a host of its own.
pub(crate) fn new_key_file(host: &str, key_type: emuterra_core::rotate::KeyType) -> String {
    tr!(
        "rotate-dialog.install-new-file",
        "host" => host,
        "type" => key_type.as_str(),
        "date" => &emuterra_sshcore::keygen::date_stamp()
    )
}

/// Why the old key file kept its name, as a sentence.
fn kept_sentence(hold: &KeyHold) -> String {
    match hold {
        KeyHold::ConfigNames(places) => tr!(
            "rotate-dialog.the-old-key-was-kept-config",
            "places" => &places.join(", ")
        ),
        KeyHold::FolderKey(folders) => tr!(
            "rotate-dialog.the-old-key-was-kept-folder",
            "folders" => &folders.join(", ")
        ),
        KeyHold::DefaultName => tr!("rotate-dialog.the-old-key-was-kept-default"),
        KeyHold::Unreadable(problem) => tr!(
            "rotate-dialog.the-old-key-was-kept-unread",
            "problem" => problem
        ),
    }
}

/// Everything the rotation needs from its caller.
///
/// ## Why the window is handed this and not the files
///
/// The window owns no file and no store of its own, so the caller —
/// `main.rs` — reads the settings and the paths and hands them over. Every
/// value here is a **setting** or a **path**, and none of them has a default
/// in the code.
#[derive(Clone, Debug)]
pub struct RotationSource {
    /// The ssh config.
    pub ssh_config: std::path::PathBuf,
    /// The bookmarks file.
    pub bookmarks: std::path::PathBuf,
    /// The settings file — the bookmark store reads its backup policy from it.
    pub settings_path: Option<std::path::PathBuf>,
    /// The kind of key to generate (`ssh.keygen_type`).
    pub key_type: String,
    /// Which key a host in a folder gets by default (`ssh.key_scope`).
    pub key_scope: String,
    /// Whether a new host key may be written (`ssh.store_known_hosts`).
    pub store_known_hosts: bool,
    /// What to do when a host's key **changed** (`ssh.host_key_changed`).
    ///
    /// The default asks; `accept-and-log` accepts the new key and writes the
    /// change to the audit log — the same rule the session's connect follows.
    pub changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    /// The store the passwords go in and come from.
    pub passwords: PasswordSetup,
}

impl RotationSource {
    /// Whether the host `name` is offered the legacy algorithms.
    pub(crate) fn offers_legacy(&self, name: &str) -> bool {
        let settings = self
            .settings_path
            .as_deref()
            .and_then(|path| emuterra_session::Settings::load(path).ok())
            .unwrap_or_default();
        emuterra_core::connect::LegacyRule::from_settings(&settings, Some(self.bookmarks.clone()))
            .allows(name)
    }

    /// The kind of key the source asks for.
    ///
    /// A name the schema does not have falls back to the **default** rather
    /// than to nothing: a rotation with a key type nobody recognises is a
    /// rotation that cannot start, and the default is the one the settings
    /// themselves would use.
    pub fn key_kind(&self) -> emuterra_core::rotate::KeyType {
        emuterra_core::rotate::KeyType::parse(&self.key_type).unwrap_or_default()
    }

    /// The scope the source asks for — the schema's default for a value it
    /// does not know.
    pub fn scope(&self) -> KeyScope {
        KeyScope::parse(&self.key_scope).unwrap_or_default()
    }

    /// The bookmark store this source names.
    pub fn store(&self) -> emuterra_session::bookmarks::BookmarkStore {
        emuterra_session::bookmarks::BookmarkStore::with_settings(
            self.bookmarks.clone(),
            self.settings_path
                .clone()
                .unwrap_or_else(|| key_scope::key_dir_of(&self.ssh_config).join(SETTINGS_FILE)),
        )
    }
}

/// The title of the panel for `operation`.
pub fn title_of(operation: Operation) -> String {
    match operation {
        Operation::Rotate => tr!(TITLE),
        Operation::Install => tr!(INSTALL_TITLE),
    }
}

/// What the window needs to know about a host before a run: whether it is an
/// install or a rotation, its folder, and the key it gets by default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKeyFacts {
    /// The bookmark's name.
    pub name: String,
    /// The alias the host connects to.
    pub alias: String,
    /// The private key the host uses today.
    pub identity: Option<std::path::PathBuf>,
    /// An install (no private key) or a rotation.
    pub operation: Operation,
    /// The folder the host is directly in.
    pub folder: Option<String>,
    /// The key a run with no explicit choice gives the host.
    pub default_target: KeyTarget,
    /// The kind of key a new one is (`ssh.keygen_type`).
    pub key_type: emuterra_core::rotate::KeyType,
}

/// The facts of the host `alias` — `None` when no bookmark stands for it, so
/// there is nowhere to record a key.
///
/// The **same** functions the CLI uses (`key_scope::current_identity`,
/// `key_scope::effective_key`), so the button's label and the command's
/// refusal cannot disagree.
pub fn host_facts(alias: &str, source: &RotationSource) -> Option<HostKeyFacts> {
    let store = source.store();
    let all = store.load().ok()?;
    let bookmark = emuterra_session::import::covering_bookmarks(&all, alias)
        .first()
        .map(|b| (*b).clone())?;
    let connect_to = key_scope::alias_of(&bookmark);
    let resolved = emuterra_core::resolve_bookmark(&bookmark, &source.ssh_config);
    let identity = key_scope::current_identity(Some(&bookmark), &resolved);
    let folder = key_scope::folder_of(&bookmark);
    let chosen = folder
        .as_deref()
        .and_then(|f| store.folder_key(f).ok().flatten());
    Some(HostKeyFacts {
        name: bookmark.name.clone(),
        alias: connect_to,
        operation: if identity.is_some() {
            Operation::Rotate
        } else {
            Operation::Install
        },
        identity,
        default_target: key_scope::effective_key(
            None,
            folder.as_deref(),
            chosen.as_ref(),
            source.scope(),
        ),
        folder,
        key_type: source.key_kind(),
    })
}

/// The form shown **before** a run: what will happen, the key the host gets
/// by default, and the *Key* row that overrides it.
///
/// The form is a **column**: a description line, the host's facts, the *Key*
/// row, and the four steps collapsed into one disclosure; the foot is two
/// framed, right-aligned buttons: *Cancel* and the primary action. `Enter`
/// in the *Key* row starts the run — that is the person saying "this key".
pub fn setup_modal(facts: &HostKeyFacts) -> Modal {
    // Facts are label/value rows in the body role, never muted help text:
    // the title already names the host, so the host appears only when its
    // alias differs from the name.
    let mut rows: Vec<ModalRow> = Vec::new();
    match facts.operation {
        Operation::Install => rows.push(ModalRow::Help(
            tr!("rotate-dialog.install-description", "host" => facts.name.as_str()),
        )),
        Operation::Rotate => {
            if let Some(identity) = facts.identity.as_ref() {
                rows.push(ModalRow::Labelled {
                    label: tr!("rotate-dialog.current-key"),
                    value: identity.display().to_string(),
                });
            }
            if facts.name != facts.alias {
                rows.push(ModalRow::Labelled {
                    label: tr!("rotate-dialog.host-label"),
                    value: tr!("rotate-dialog.host-line", "name" => facts.name.as_str(), "alias" => facts.alias.as_str()),
                });
            }
            if let Some(folder) = facts.folder.as_deref() {
                rows.push(ModalRow::Labelled {
                    label: tr!("rotate-dialog.folder-label"),
                    value: folder.to_string(),
                });
            }
        }
    }

    if facts.operation == Operation::Install {
        let mut choices = vec![crate::modal::SelectOption::new(
            "host",
            tr!("rotate-dialog.install-new-key", "host" => facts.name.as_str()),
        )];
        if let Some(folder) = facts.folder.as_deref() {
            choices.push(crate::modal::SelectOption::new(
                "group",
                tr!("rotate-dialog.install-folder-key", "folder" => folder),
            ));
        }
        choices.push(crate::modal::SelectOption::new(
            "existing",
            tr!("rotate-dialog.install-existing-key"),
        ));
        rows.push(
            ModalRow::select(KEY_FIELD, &tr!("rotate-dialog.key"), choices, "host")
                .expect("install-key choices include their default"),
        );
        let file = new_key_file(&facts.name, facts.key_type);
        rows.push(ModalRow::Help(
            tr!("rotate-dialog.install-key-help", "file" => file.as_str()),
        ));
    } else {
        rows.push(ModalRow::Input {
            key: KEY_FIELD.to_string(),
            label: tr!("rotate-dialog.key").to_string(),
            field: crate::field::Field::default(),
        });
        // *Browse…* is the field's own action: it ends the field's row
        // (trailing), and the help stands under both.
        rows.push(ModalRow::Buttons {
            buttons: vec![ModalButton::new(BROWSE, tr!("rotate-dialog.browse")).trailing()],
            selected: 0,
        });
        rows.push(ModalRow::Help(tr!("rotate-dialog.key-help")));
        rows.push(ModalRow::Help(tr!(
            "rotate-dialog.by-default-the-host-gets",
            "target" => default_target_label(&facts.default_target, &facts.name, facts.key_type).as_str()
        )));
    }
    let default = default_target_label(&facts.default_target, &facts.name, facts.key_type);
    if facts.operation == Operation::Install {
        rows.push(ModalRow::Help(tr!(
            "rotate-dialog.by-default-the-host-gets",
            "target" => default.as_str()
        )));
    }
    // The Browse… answer ("using the private key next to it", "not a key")
    // lands here; empty until there is something to say.
    //
    // The row is **empty** until then — and an **empty** status row takes **no
    // line** on the screen.
    rows.push(ModalRow::Status {
        text: String::new(),
        tone: crate::modal::Tone::Plain,
    });

    // The steps are an expander whose summary says how many there are;
    // the Install and the Rotate form are one kind of popup answering for two
    // operations, so both carry it.
    let (key, second) = if facts.operation == Operation::Install {
        ("install-steps", tr!("rotate-dialog.step-2-install"))
    } else {
        ("rotate-steps", tr!("rotate-dialog.step-2"))
    };
    let fourth = if facts.operation == Operation::Install {
        tr!("rotate-dialog.step-4-install")
    } else {
        tr!("rotate-dialog.step-4")
    };
    rows.push(ModalRow::Expander {
        key: key.to_string(),
        title: tr!("rotate-dialog.steps-title"),
        summary: tr!("rotate-dialog.steps-summary"),
        open: false,
        rows: vec![
            ModalRow::Text(tr!("rotate-dialog.step-1")),
            ModalRow::Text(second),
            ModalRow::Text(tr!("rotate-dialog.step-3")),
            ModalRow::Text(fourth),
        ],
    });

    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(CANCEL, tr!("button-cancel")).in_foot(),
            // **Rotate** and **Install** are the panel's primary action:
            // the accent fill says which button the panel exists for.
            ModalButton::new(
                START,
                match facts.operation {
                    Operation::Install => tr!("rotate-dialog.install"),
                    Operation::Rotate => tr!("rotate-dialog.rotate"),
                },
            )
            .primary()
            .in_foot(),
        ],
        selected: 1,
    });
    let title = match facts.operation {
        Operation::Install => tr!("rotate-dialog.install-title-for", "host" => facts.name.as_str()),
        Operation::Rotate => tr!("rotate-dialog.title-for", "host" => facts.name.as_str()),
    };
    // A debug build says so here, the suite says it in `modal_content.rs` —
    // a future row shuffle that leaves the row unreachable is caught at the
    // builder, not silently at the reader.
    debug_assert!(
        facts.operation != Operation::Install || install_key_help_index(&rows).is_some(),
        "the install form's file-help row must stand where its own identity finds it"
    );
    Modal::new(title, rows).with_purpose(ModalPurpose::Rotate)
}

/// The default key target in the window's current language. The core's
/// `describe` wording serves language-neutral callers such as the CLI; the
/// window renders these three structured choices through its catalogues.
fn default_target_label(
    target: &KeyTarget,
    host: &str,
    key_type: emuterra_core::rotate::KeyType,
) -> String {
    match target {
        KeyTarget::Own => tr!(
            "rotate-dialog.default-own",
            "host" => host,
            "type" => key_type.as_str(),
            "date" => &emuterra_sshcore::keygen::date_stamp()
        ),
        KeyTarget::Folder(folder) => {
            tr!("rotate-dialog.default-folder", "folder" => folder.as_str())
        }
        KeyTarget::File(path) => tr!(
            "rotate-dialog.default-file",
            "file" => path.display().to_string().as_str()
        ),
    }
}

/// The **index** of the install form's help row that names the file the key
/// will be created in or used — the row the window re-words when the *Key*
/// choice changes.
///
/// The identity is **structural and builder-owned**: the row is the first
/// [`ModalRow::Help`] **after** the *Key* `Select` row ([`KEY_FIELD`]).
/// [`setup_modal`] pushes it there, directly under the choice, and the only
/// rows that ever join between the two are the *existing* branch's path
/// field and its *Browse…* button — a `Help` row can never be inserted
/// before it, so the identity follows the row across those insertions.
///
/// It is found by this **place** and never by its sentence: the sentence is
/// a catalogue value in two languages, and the reader used to match it by
/// hand. The shipped Serbian renders "Fajl koji će biti napravljen…" with a
/// **capital** and the old matcher asked the **lowercase** twin, so in
/// Serbian the row already silently stopped following the choice — exactly
/// the class a catalogue edit produces in either language. `None` when the
/// panel has no such row: the rotation branch has no `Select` keyed by
/// [`KEY_FIELD`], and its own help rows stand above the row, never under it.
pub fn install_key_help_index(rows: &[ModalRow]) -> Option<usize> {
    let key = rows.iter().position(|row| {
        matches!(
            row,
            ModalRow::Select { key, .. } if key == KEY_FIELD
        )
    })?;
    (key + 1..rows.len()).find(|&i| matches!(&rows[i], ModalRow::Help(_)))
}

/// Re-words the install form's file-help row for the file `file` names,
/// **in place**: the row keeps its index, the panel its row count, the
/// focus walk its stops. The text is the catalogue's own rendering of
/// `rotate-dialog.install-key-help` — whichever language the window
/// speaks — and not a sentence any caller writes.
///
/// Returns the index written, or `None` when the panel carries no such row
/// and nothing moved ([`install_key_help_index`] says which panels do).
pub fn set_install_key_help(rows: &mut [ModalRow], file: &str) -> Option<usize> {
    let index = install_key_help_index(rows)?;
    rows[index] = ModalRow::Help(tr!(
        "rotate-dialog.install-key-help",
        "file" => file
    ));
    Some(index)
}

/// The *Key* row's value as a choice — `None` for an empty row.
pub fn key_choice(values: &[(String, String)]) -> Option<KeyChoice> {
    let selected = values.iter().find(|(k, _)| k == KEY_FIELD)?.1.as_str();
    match selected {
        "host" => Some(KeyChoice::Host),
        "group" => Some(KeyChoice::Group),
        "existing" => values
            .iter()
            .find(|(k, _)| k == KEY_PATH_FIELD)
            .and_then(|(_, path)| KeyChoice::parse(path)),
        _ => None,
    }
}

/// Starts the rotation on a **worker thread** and hands back the worker.
///
/// ## The worker never touches the window
///
/// It reports through the channel and nothing else: the window drains it and
/// rebuilds the panel. A worker that reached into the window would be a data
/// race with the frame that is being drawn — and the rotation takes seconds,
/// so there are a great many frames in between.
///
/// ## The two connections may ask the window something
///
/// The host key may not be known, and the host may want a password, so the
/// worker is given the **prompt bridge**: the same channel the connects use.
/// The window answers it exactly as it answers a connect's questions.
pub fn start(
    alias: &str,
    operation: Operation,
    explicit: Option<KeyChoice>,
    source: RotationSource,
    bridge: PromptBridge,
) -> RotationWorker {
    let (tx, rx) = std::sync::mpsc::channel();

    let alias = alias.to_string();
    let handle = std::thread::spawn(move || {
        let finish = |result: Result<RotationReport, RotationError>| {
            let _ = tx.send(RotationEvent::Finished(Box::new(result)));
        };
        // The **facts** of the host — the bookmark, the key in use, the folder
        // — read on the worker, because they are files.
        let Some(facts) = host_facts(&alias, &source) else {
            finish(Err(RotationError {
                step: Step::PointAt,
                kind: emuterra_core::rotate::RotationErrorKind::Bookmark,
                detail: tr!("rotate-dialog.no-such-bookmark", "alias" => &alias).into(),
                server_state: emuterra_core::rotate::ServerState::Unknown,
                files_state: emuterra_core::rotate::FilesState::Untouched,
            }));
            return;
        };
        let resolved =
            emuterra_core::resolve_host(&facts.name, &source.ssh_config, Some(&source.bookmarks));

        // The **verifier** is built from the resolution, and it asks through
        // the bridge: the CLI refuses every question, and the window asks.
        let verifier = {
            let bridge = bridge.clone();
            move |resolved: &ResolvedHost| -> Arc<dyn HostKeyVerifier> {
                Arc::new(KnownHostsVerifier::new(
                    resolved,
                    source.store_known_hosts,
                    Arc::new(crate::prompt::UiHostKeyDecider::with_policy(
                        bridge.clone(),
                        source.changed_key_policy,
                    )),
                ))
            }
        };

        let (passwords, outcome) = KeyringPasswordSource::new(
            source.passwords.store.clone(),
            source.passwords.policy,
            source.passwords.cache.clone(),
            Arc::new(BridgeAsker(bridge.clone())),
            // The host key is never **accepted** by a rotation — the policy is
            // the caller's and the window's — so a password is never written
            // down because of it.
            Arc::new(|| false),
        );
        // The outcome is thrown away: the run does not say whether the
        // connection succeeded, and a password that nobody confirmed is a
        // password that is not stored.
        outcome.failed();

        let passphrases = emuterra_core::passphrase::KeyringPassphraseSource::new(
            source.passwords.store.clone(),
            source.passwords.policy,
            Arc::new(BridgePassphrase(bridge.clone())),
        );

        // **Which key** — the one precedence rule the CLI uses too.
        let store = source.store();
        let chosen = facts
            .folder
            .as_deref()
            .and_then(|f| store.folder_key(f).ok().flatten());
        let target_key = key_scope::effective_key(
            explicit.as_ref(),
            facts.folder.as_deref(),
            chosen.as_ref(),
            source.scope(),
        );
        let plan = RotationPlan {
            key_type: source.key_kind(),
            passphrase: None,
            // The old key is removed by default.
            remove_old: true,
            key: target_key,
        };

        let target = BookmarkTarget::new(store, &facts.name, &source.ssh_config);
        let context = RotationContext {
            legacy_algorithms: source.offers_legacy(&facts.name),
            resolved: &resolved,
            passwords: Box::new(passwords),
            passphrases: Some(Box::new(passphrases)),
            verifier: &verifier,
            key_dir: key_scope::key_dir_of(&source.ssh_config),
            old_identity: facts.identity.clone(),
            target: Some(Box::new(target)),
        };

        let sender = tx.clone();
        let observer = move |step, result| {
            let _ = sender.send(RotationEvent::Step { step, result });
        };
        let result = match operation {
            Operation::Rotate => rotate(&facts.alias, &plan, context, &observer),
            Operation::Install => install(&facts.alias, &plan, context, &observer),
        };
        finish(result);
    });

    RotationWorker::new(rx, handle)
}

/// The worker: the thread that runs the rotation and the channel it reports
/// through.
///
/// The window **drains** it — [`RotationWorker::drain`] — and the worker
/// never reaches into the window.
pub struct RotationWorker {
    rx: Receiver<RotationEvent>,
    /// The thread, kept so that it is **joined** when the worker is dropped.
    ///
    /// A rotation that is still running when the window closes is a thread that
    /// parks on a channel nobody reads; the handle is what makes the window's
    /// closing the end of it.
    handle: Option<JoinHandle<()>>,
}

impl RotationWorker {
    /// Builds the worker around a channel and a thread.
    pub fn new(rx: Receiver<RotationEvent>, handle: JoinHandle<()>) -> Self {
        Self {
            rx,
            handle: Some(handle),
        }
    }

    /// Takes everything the worker has said so far and records it.
    ///
    /// Returns whether anything arrived, so the window knows to redraw.
    pub fn drain(&mut self, state: &mut RotationState) -> bool {
        let mut any = false;
        loop {
            match self.rx.try_recv() {
                Ok(event) => {
                    state.record(event);
                    any = true;
                }
                Err(TryRecvError::Empty) => break,
                // The worker is gone: nothing more will arrive.
                Err(TryRecvError::Disconnected) => break,
            }
        }
        any
    }

    /// Waits for the rotation to finish, for a caller that has nothing else to
    /// do — a **test**, mostly.
    ///
    /// Bounded by the caller's own patience: the channel is closed when the
    /// worker ends, and a worker that hangs would leave this waiting for ever,
    /// so the wait is on the channel and not on the thread.
    pub fn wait(&mut self, state: &mut RotationState) -> Result<(), RecvError> {
        loop {
            let event = self.rx.recv()?;
            let finished = matches!(event, RotationEvent::Finished(_));
            state.record(event);
            if finished {
                return Ok(());
            }
        }
    }
}

impl Drop for RotationWorker {
    fn drop(&mut self) {
        // The thread is **detached** rather than joined: joining it here would
        // block the window's closing on a network connection that may take
        // seconds, and the channel is dropped with the worker, so the worker's
        // next send fails and it ends.
        self.handle.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(step: Step, detail: &str) -> RotationEvent {
        RotationEvent::Step {
            step,
            result: StepResult::Done {
                detail: detail.into(),
            },
        }
    }

    fn modal_text(modal: &Modal) -> Vec<String> {
        fn lines_of(rows: &[ModalRow], out: &mut Vec<String>) {
            for row in rows {
                match row {
                    ModalRow::Disclosure { content, .. } => out.extend(content.iter().cloned()),
                    ModalRow::Expander { rows: inner, .. } => lines_of(inner, out),
                    other => out.push(other.text()),
                }
            }
        }
        let mut out = Vec::new();
        lines_of(&modal.rows, &mut out);
        out
    }

    #[test]
    fn a_step_that_has_not_happened_says_waiting() {
        let state = RotationState::new("gw5");
        let modal = state.modal();
        let lines = modal_text(&modal);
        assert!(
            lines.iter().any(|l| l.contains("generate — waiting")),
            "the first step is waiting: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("verify — waiting")),
            "and so is the third: {lines:?}"
        );
    }

    #[test]
    fn a_step_that_happened_says_what_it_did() {
        let mut state = RotationState::new("gw5");
        state.record(event(
            Step::Generate,
            "/home/you/.ssh/gw5_ed25519_2026-10-20",
        ));
        let modal = state.modal();
        let lines = modal_text(&modal);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("generate — /home/you/.ssh/gw5_ed25519")),
            "the step says what it did: {lines:?}"
        );
    }

    #[test]
    fn a_failure_names_the_step_and_both_states() {
        let mut state = RotationState::new("gw5");
        state.record(RotationEvent::Finished(Box::new(Err(RotationError {
            step: Step::Verify,
            kind: emuterra_core::rotate::RotationErrorKind::Authentication,
            detail: "the new key did not authenticate".into(),
            server_state: ServerState::BothKeys,
            files_state: FilesState::NewKeyWritten,
        }))));
        let modal = state.modal();
        let lines = modal_text(&modal);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("stopped at step 3 (verify)")),
            "the step is named: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("holds both the old and the new key")),
            "the state of the server is named: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("the new private key was written")),
            "the state of the files is named: {lines:?}"
        );
        assert!(state.finished());
    }

    #[test]
    fn the_worker_is_drained_and_the_state_keeps_it() {
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            tx.send(event(Step::Generate, "the new key"))
                .expect("the send");
        });
        let mut worker = RotationWorker::new(rx, handle);
        let mut state = RotationState::new("gw5");
        // The worker may not have sent anything **yet**, so the drain is asked
        // again — the channel is the synchronisation, not a sleep.
        let mut any = worker.drain(&mut state);
        while !any {
            std::thread::sleep(std::time::Duration::from_millis(5));
            any = worker.drain(&mut state);
        }
        assert!(any, "the drain saw the step");
        let modal = state.modal();
        let lines = modal_text(&modal);
        assert!(
            lines.iter().any(|l| l.contains("generate — the new key")),
            "and the state has it: {lines:?}"
        );
    }

    /// The progress panel's steps are the **same disclosure
    /// row** the form before the run uses (an `Expander`), and not the raw
    /// `>What happens, step by step` line the constructor's step grouping made
    /// of them.
    #[test]
    fn the_progress_steps_are_an_expander_and_not_a_raw_disclosure() {
        let mut state = RotationState::new("gw5");
        state.record(event(Step::Generate, "the new key"));
        let modal = state.modal();
        assert!(
            modal
                .rows
                .iter()
                .any(|row| matches!(row, ModalRow::Expander { .. })),
            "the steps are not an expander: {:?}",
            modal.rows
        );
        assert!(
            !modal
                .rows
                .iter()
                .any(|row| matches!(row, ModalRow::Disclosure { .. })),
            "the steps are still a raw disclosure: {:?}",
            modal.rows
        );
    }
}
