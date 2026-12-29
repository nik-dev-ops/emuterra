//! The **server keys** dialog of the window: the keys one server account
//! accepts, add and remove, and the same operation across a folder's hosts.
//!
//! ## The shape is the rotation's
//!
//! The connection and every edit run on a **worker thread**
//! ([`HostWorker`], [`FolderWorker`]); the only way anything reaches the window
//! is a channel the event loop drains, exactly as for the rotation
//! ([`crate::rotate_dialog::RotationWorker`]). The window never waits for a
//! server.
//!
//! ## What is here and what is not
//!
//! Every rule (the badges, the selection, the confirmation, the add form's
//! checks, the folder table) is `emuterra_viewmodel::remote_keys`; every
//! operation is `emuterra_core::remote_keys`. This module draws that model as
//! [`Modal`] rows and turns presses into worker commands. Text from the
//! server is already sanitised by the core.
//!
//! ## Views
//!
//! One panel that changes view: the key table, the *Add key* form, and the
//! removal confirmation (default focus **Cancel**, the destructive button in
//! the danger role). The folder dialog has its own setup / preview / run
//! view.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use emuterra_core::host_key::KnownHostsVerifier;
use emuterra_core::key_scope;
use emuterra_core::password::KeyringPasswordSource;
use emuterra_core::remote_keys::edit::PublicKeyLine;
use emuterra_core::remote_keys::group::{self, GroupAccount, GroupOp, GroupPlan, HostEntry};
use emuterra_core::remote_keys::host::{ConnectInput, VerifierFactory};
use emuterra_core::remote_keys::remote::Operation;
use emuterra_core::remote_keys::service::{
    connect_failure, folder_hosts, local_keys_of, EditCall, EditResult, FactoryConnector,
    InputFactory, Limits, LocalKeyInfo, Remote, Snapshot,
};
use emuterra_core::remote_keys::{ErrorKind, RemoteKeysError, ServerFileState, Step};
use emuterra_session::{tr, tr_counted};
use emuterra_sshconf::ResolvedHost;
use emuterra_viewmodel::remote_keys::{
    error_sentences, result_sentences, short_fingerprint, valid_fingerprint, AddCheck, AddForm,
    AddSource, BadgeKind, Confirmation, FolderAccount, FolderModel, FolderPhase, Model, Sentence,
    State, Tone as BadgeTone,
};

use crate::connect::{BridgeAsker, BridgePassphrase};
use crate::field::Field;
use crate::modal::{ListItem, Modal, ModalButton, ModalPurpose, ModalRow, SelectOption, Tone};
use crate::prompt::PromptBridge;
use crate::rotate_dialog::RotationSource;

/// The account select (root only).
pub const ACCOUNT: &str = "account";
/// The prefix of a key row's check box; the rest is the row's index.
pub const ROW_PREFIX: &str = "row:";
/// The key table's *Add key…* button.
pub const ADD: &str = "add";
/// The key table's *Remove selected* button.
pub const REMOVE: &str = "remove";
/// Closes the dialog.
pub const CLOSE: &str = "close";
/// Asks the server again.
pub const RETRY: &str = "retry";
/// The add form's source select.
pub const ADD_SOURCE: &str = "add-source";
/// The add form's own account select (root only).
pub const ADD_ACCOUNT: &str = "add-account";
/// The add form's pasted key.
pub const ADD_PASTE: &str = "add-paste";
/// The add form's options.
pub const ADD_OPTIONS: &str = "add-options";
/// The error panel's *Copy details* button.
pub const COPY_DETAILS: &str = "copy-details";
/// The add form's *Browse…* button: the native file picker for a public key.
pub const ADD_BROWSE: &str = "add-browse";
/// The add form's *Paste key* button: the public key on the clipboard.
pub const ADD_CLIPBOARD: &str = "add-clipboard";
/// The add form's *Advanced: restrict this key* switch.
pub const ADD_ADVANCED: &str = "add-advanced";
/// The advanced view's *Done* button.
pub const ADD_DONE: &str = "add-done";
/// The add form's `from=` addresses.
pub const ADD_FROM: &str = "add-from";
/// The add form's *No terminal* box.
pub const ADD_NO_PTY: &str = "add-no-pty";
/// The add form's *No port forwarding* box.
pub const ADD_NO_FORWARDING: &str = "add-no-forwarding";
/// The add form's *No agent / X11 forwarding* box.
pub const ADD_NO_AGENT: &str = "add-no-agent";
/// The add form's `command=` field.
pub const ADD_COMMAND: &str = "add-command";
/// The add form's `expiry-time=` field.
pub const ADD_EXPIRES: &str = "add-expires";
/// The add form's *Restrict everything* box.
pub const ADD_RESTRICT: &str = "add-restrict";
/// The add form's *Add* button.
pub const ADD_OK: &str = "add-ok";
/// The add form's *Cancel* button.
pub const ADD_CANCEL: &str = "add-cancel";
/// The confirmation's *Remove* button.
pub const CONFIRM_OK: &str = "confirm-ok";
/// The confirmation's *Cancel* button.
pub const CONFIRM_CANCEL: &str = "confirm-cancel";
/// The confirmation's *I have another way in* box.
pub const OTHER_WAY: &str = "other-way";
/// The folder dialog's operation select.
pub const FOLDER_OP: &str = "folder-op";
/// The folder dialog's account select.
pub const FOLDER_ACCOUNT: &str = "folder-account";
/// The folder dialog's account name field (when another account is chosen).
pub const FOLDER_ACCOUNT_NAME: &str = "folder-account-name";
/// The folder dialog's fingerprint field (remove).
pub const FOLDER_FINGERPRINT: &str = "folder-fingerprint";
/// The folder dialog's *Preview* button.
pub const PREVIEW: &str = "preview";
/// The folder dialog's *Run* button.
pub const RUN: &str = "run";
/// The folder flow's **Back** button: from the review step to the key step.
pub const BACK: &str = "back";
/// The folder dialog's table.
pub const FOLDER_TABLE: &str = "folder-table";

const PASTE: &str = "paste";
const LOCAL_PREFIX: &str = "local:";
const FOLDER_CONNECTED: &str = "connected";
const FOLDER_ANOTHER: &str = "another";

/// The catalogue key of the sentence that explains a badge.
fn legend_key(kind: BadgeKind) -> Option<&'static str> {
    Some(match kind {
        BadgeKind::Weak => "remote-keys.legend-weak",
        BadgeKind::EcdsaP256 => "remote-keys.legend-ecdsa",
        BadgeKind::Expired => "remote-keys.legend-expired",
        BadgeKind::CertAuthority => "remote-keys.legend-ca",
        BadgeKind::Session => "remote-keys.legend-session",
        BadgeKind::InVault => "remote-keys.legend-in-vault",
        BadgeKind::Unknown => "remote-keys.legend-unknown",
    })
}

fn say(sentence: &Sentence) -> String {
    sentence.render(emuterra_session::i18n::translate_with)
}

// ---------------------------------------------------------------------------
// The connection factory
// ---------------------------------------------------------------------------

/// The inputs of one connection: the host's normal resolution, the window's
/// own verifier and credential questions (through the prompt bridge).
pub fn input_factory(source: RotationSource, bridge: PromptBridge) -> Arc<InputFactory> {
    Arc::new(
        move |alias: &str| -> Result<ConnectInput, RemoteKeysError> {
            let resolved =
                emuterra_core::resolve_host(alias, &source.ssh_config, Some(&source.bookmarks));
            let verifier: Arc<VerifierFactory> = {
                let bridge = bridge.clone();
                let store_known_hosts = source.store_known_hosts;
                let policy = source.changed_key_policy;
                Arc::new(move |resolved: &ResolvedHost| {
                    Arc::new(KnownHostsVerifier::new(
                        resolved,
                        store_known_hosts,
                        Arc::new(crate::prompt::UiHostKeyDecider::with_policy(
                            bridge.clone(),
                            policy,
                        )),
                    )) as Arc<dyn emuterra_core::rotate::HostKeyVerifier>
                })
            };
            let (passwords, outcome) = KeyringPasswordSource::new(
                source.passwords.store.clone(),
                source.passwords.policy,
                source.passwords.cache.clone(),
                Arc::new(BridgeAsker(bridge.clone())),
                Arc::new(|| false),
            );
            // A password nobody confirmed is not stored.
            outcome.failed();
            let passphrases = emuterra_core::passphrase::KeyringPassphraseSource::new(
                source.passwords.store.clone(),
                source.passwords.policy,
                Arc::new(BridgePassphrase(bridge.clone())),
            );
            Ok(ConnectInput {
                resolved,
                passwords: Box::new(passwords),
                passphrases: Some(Box::new(passphrases)),
                verifier,
                key_dir: key_scope::key_dir_of(&source.ssh_config),
                legacy_algorithms: source.offers_legacy(alias),
            })
        },
    )
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

/// What the host worker is asked.
#[derive(Debug)]
enum HostCommand {
    Load(Option<String>),
    Edit(EditCall),
}

/// What the host worker says.
#[derive(Debug)]
pub enum HostEvent {
    /// The connection is open: the keys of this machine.
    Local(Vec<LocalKeyInfo>),
    /// A read finished.
    Loaded(Box<Result<Snapshot, RemoteKeysError>>),
    /// An edit finished (a read follows).
    Edited(Box<Result<EditResult, RemoteKeysError>>),
}

/// The worker of one host's dialog: it owns the connection.
pub struct HostWorker {
    tx: Sender<HostCommand>,
    rx: Receiver<HostEvent>,
}

impl HostWorker {
    /// A worker nobody listens to: a dialog built from a fixture (a capture)
    /// asks nothing and is told nothing.
    fn idle() -> Self {
        let (tx, _unused) = channel::<HostCommand>();
        let (_silent, rx) = channel::<HostEvent>();
        Self { tx, rx }
    }

    /// Connects to `alias` on a thread and reads the first account.
    pub fn start(alias: &str, factory: Arc<InputFactory>, limits: Limits) -> Self {
        let (cmd_tx, cmd_rx) = channel::<HostCommand>();
        let (event_tx, event_rx) = channel::<HostEvent>();
        let alias = alias.to_string();
        let _ = cmd_tx.send(HostCommand::Load(None));
        std::thread::spawn(move || {
            let mut remote: Option<Remote> = None;
            while let Ok(command) = cmd_rx.recv() {
                if remote.is_none() {
                    match Remote::open(&*factory, &alias, limits) {
                        Ok(open) => {
                            let _ = event_tx.send(HostEvent::Local(open.local_keys()));
                            remote = Some(open);
                        }
                        Err(error) => {
                            let _ = event_tx.send(HostEvent::Loaded(Box::new(Err(error))));
                            continue;
                        }
                    }
                }
                let Some(open) = remote.as_mut() else {
                    continue;
                };
                let event = match command {
                    HostCommand::Load(account) => {
                        HostEvent::Loaded(Box::new(open.snapshot(account.as_deref())))
                    }
                    HostCommand::Edit(call) => HostEvent::Edited(Box::new(open.edit(call))),
                };
                if event_tx.send(event).is_err() {
                    break;
                }
            }
        });
        Self {
            tx: cmd_tx,
            rx: event_rx,
        }
    }

    fn ask(&self, command: HostCommand) {
        let _ = self.tx.send(command);
    }

    fn drain(&self) -> Vec<HostEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            out.push(event);
        }
        out
    }
}

/// What the folder worker is asked.
enum FolderCommand {
    Preview(GroupOp, GroupAccount),
    Run(GroupPlan, GroupOp, GroupAccount),
}

/// What the folder worker says.
pub enum FolderEvent {
    /// The preview is ready.
    Previewed(GroupPlan),
    /// One host of the run finished.
    HostDone(HostEntry),
    /// The run ended.
    Ran(GroupPlan),
}

/// The worker of a folder's dialog.
pub struct FolderWorker {
    tx: Sender<FolderCommand>,
    rx: Receiver<FolderEvent>,
}

impl FolderWorker {
    /// Starts the worker over `hosts`.
    pub fn start(hosts: Vec<String>, factory: Arc<InputFactory>, limits: Limits) -> Self {
        let (cmd_tx, cmd_rx) = channel::<FolderCommand>();
        let (event_tx, event_rx) = channel::<FolderEvent>();
        std::thread::spawn(move || {
            let connector = FactoryConnector::new(factory);
            while let Ok(command) = cmd_rx.recv() {
                match command {
                    FolderCommand::Preview(op, target) => {
                        let plan =
                            group::preview(&connector, &hosts, &op, &target, limits.parallel);
                        if event_tx.send(FolderEvent::Previewed(plan)).is_err() {
                            break;
                        }
                    }
                    FolderCommand::Run(plan, op, target) => {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        let sender = event_tx.clone();
                        let mut sink = move |entry: &HostEntry| {
                            let _ = sender.send(FolderEvent::HostDone(entry.clone()));
                        };
                        let done = group::run(
                            &connector,
                            &plan,
                            &op,
                            &target,
                            limits.backups,
                            now,
                            &mut sink,
                        );
                        if event_tx.send(FolderEvent::Ran(done)).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Self {
            tx: cmd_tx,
            rx: event_rx,
        }
    }

    fn drain(&self) -> Vec<FolderEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            out.push(event);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// The dialogs
// ---------------------------------------------------------------------------

/// Which view of the host dialog is on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostView {
    /// The key table.
    List,
    /// The add form.
    Add,
    /// The add form's *Advanced: restrict this key* view.
    Advanced,
    /// The removal confirmation.
    Confirm,
}

/// The single-host dialog.
pub struct HostDialog {
    model: Model,
    worker: HostWorker,
    view: HostView,
    local: Vec<LocalKeyInfo>,
    add: Option<AddForm>,
    add_state: Option<AddCheck>,
    confirm: Option<Confirmation>,
    other_way: bool,
    notice: Option<(Vec<Sentence>, Tone)>,
    busy: bool,
    /// The account the edit in flight was asked for, so the result sentence
    /// names it.
    pending_edit_account: Option<String>,
    /// The account the newest read was asked for (the select shows it while
    /// the read runs, so nothing jumps back on a click).
    pending: Option<String>,
    /// Commands sent to the worker and answers taken: every command gets
    /// exactly one `Loaded` or `Edited`, so an answer taken while
    /// `answered < asked` is for a read the person has already left.
    asked: u64,
    answered: u64,
}

impl HostDialog {
    /// Opens the dialog for `alias` (the connect alias) shown as `shown`.
    pub fn open(shown: &str, alias: &str, factory: Arc<InputFactory>, limits: Limits) -> Self {
        Self {
            model: Model::loading(shown),
            worker: HostWorker::start(alias, factory, limits),
            view: HostView::List,
            local: Vec::new(),
            add: None,
            add_state: None,
            confirm: None,
            other_way: false,
            notice: None,
            busy: true,
            pending_edit_account: None,
            pending: None,
            // `HostWorker::start` already asked for the first read.
            asked: 1,
            answered: 0,
        }
    }

    fn ask(&mut self, command: HostCommand) {
        self.asked += 1;
        self.worker.ask(command);
    }

    /// The model, for a test.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The account a read was asked for and has not been answered yet.
    pub fn pending_account(&self) -> Option<&str> {
        self.pending.as_deref()
    }

    /// The view on the screen.
    pub fn view(&self) -> &HostView {
        &self.view
    }

    /// Takes what the worker said; whether anything changed.
    pub fn tick(&mut self) -> bool {
        let events = self.worker.drain();
        let any = !events.is_empty();
        for event in events {
            self.record(event);
        }
        any
    }

    /// Records one worker event (also the entry point of the tests).
    pub fn record(&mut self, event: HostEvent) {
        match event {
            HostEvent::Local(keys) => self.local = keys,
            HostEvent::Loaded(result) => {
                self.answered += 1;
                if self.answered < self.asked {
                    // A newer read is on its way: this answer is for an
                    // account the person has already left.
                    return;
                }
                self.busy = false;
                self.pending = None;
                match *result {
                    Ok(snapshot) => self.model.set_snapshot(snapshot),
                    Err(error) => self.model.set_failed(error_sentences(&error).remove(0)),
                }
                if matches!(self.model.state(), State::Failed(_)) {
                    self.view = HostView::List;
                }
            }
            HostEvent::Edited(result) => {
                self.answered += 1;
                let snapshot = self.model.snapshot().cloned();
                let (current_account, host) = snapshot
                    .map(|s| (s.current.name, s.host))
                    .unwrap_or_default();
                let account = self
                    .pending_edit_account
                    .take()
                    .filter(|a| !a.is_empty())
                    .unwrap_or(current_account);
                match *result {
                    Ok(done) => {
                        self.notice =
                            Some((result_sentences(&done, &account, &host), Tone::Success));
                    }
                    Err(error) => {
                        self.notice = Some((error_sentences(&error), Tone::Error));
                    }
                }
                self.view = HostView::List;
                self.add = None;
                self.confirm = None;
                self.other_way = false;
                // Always read again: after a refusal because the file changed
                // the list must show the file as it is now.
                self.model.set_loading();
                self.busy = true;
                let account = self.model.account().to_string();
                self.ask(HostCommand::Load((!account.is_empty()).then_some(account)));
            }
        }
    }

    /// Reads values of the open panel into the model (check boxes, the add
    /// form's fields, the confirmation's box).
    pub fn sync(&mut self, values: &[(String, String)]) {
        let get = |key: &str| {
            values
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        match self.view {
            HostView::List => {
                let checked: Vec<usize> = values
                    .iter()
                    .filter_map(|(k, v)| {
                        (v == "true")
                            .then(|| k.strip_prefix(ROW_PREFIX).and_then(|n| n.parse().ok()))
                            .flatten()
                    })
                    .collect();
                if !self.busy && *self.model.state() == State::Ready {
                    self.model.select_rows(&checked);
                }
            }
            HostView::Add | HostView::Advanced => {
                let shows_accounts = self.model.shows_account_select();
                if let Some(form) = self.add.as_mut() {
                    if shows_accounts {
                        if let Some(account) = get(ADD_ACCOUNT) {
                            form.account = account.to_string();
                        }
                    }
                    if let Some(source) = get(ADD_SOURCE) {
                        form.source = if source == PASTE {
                            AddSource::Paste
                        } else {
                            source
                                .strip_prefix(LOCAL_PREFIX)
                                .and_then(|n| n.parse().ok())
                                .map_or(AddSource::Paste, AddSource::Local)
                        };
                    }
                    if let Some(text) = get(ADD_PASTE) {
                        form.set_pasted(text);
                    }
                    if let Some(text) = get(ADD_OPTIONS) {
                        form.options = text.to_string();
                    }
                    if let Some(on) = get(ADD_ADVANCED) {
                        form.advanced = on == "true";
                    }
                    if let Some(text) = get(ADD_FROM) {
                        form.from = text.to_string();
                    }
                    if let Some(on) = get(ADD_NO_PTY) {
                        form.no_pty = on == "true";
                    }
                    if let Some(on) = get(ADD_NO_FORWARDING) {
                        form.no_forwarding = on == "true";
                    }
                    if let Some(on) = get(ADD_NO_AGENT) {
                        form.no_agent_x11 = on == "true";
                    }
                    if let Some(on) = get(ADD_RESTRICT) {
                        form.restrict = on == "true";
                    }
                    if let Some(text) = get(ADD_COMMAND) {
                        form.command = text.to_string();
                    }
                    if let Some(text) = get(ADD_EXPIRES) {
                        form.expires = text.to_string();
                    }
                }
            }
            HostView::Confirm => {
                self.other_way = get(OTHER_WAY) == Some("true");
            }
        }
    }

    /// Whether the panel must be rebuilt after a key (live validation, the
    /// paste field following the source, the confirmation's button).
    pub fn needs_rebuild(&mut self, values: &[(String, String)]) -> bool {
        let before = (
            self.add_state.clone(),
            self.other_way,
            self.add.as_ref().map(|f| {
                (
                    f.source.clone(),
                    f.advanced,
                    f.restrict,
                    f.options_string(),
                    f.account.clone(),
                )
            }),
            self.model.selected_fingerprints(),
        );
        self.sync(values);
        match self.view {
            HostView::Add | HostView::Advanced => {
                let mut load = None;
                if let Some(form) = self.add.as_ref() {
                    let account_changed = before
                        .2
                        .as_ref()
                        .is_some_and(|previous| previous.4 != form.account);
                    if account_changed
                        && self.model.shows_account_select()
                        && !form.account.is_empty()
                        && form.account != self.model.account()
                    {
                        load = Some(form.account.clone());
                    }
                }
                let present = self.model.present_fingerprints();
                let now = self.add.as_ref().map(|f| f.check(&present));
                let changed_shape =
                    now != before.0
                        || self.add.as_ref().map(|f| {
                            (f.source.clone(), f.advanced, f.restrict, f.options_string())
                        }) != before
                            .2
                            .as_ref()
                            .map(|p| (p.0.clone(), p.1, p.2, p.3.clone()));
                self.add_state = now;
                if let Some(account) = load {
                    self.load_account(&account);
                    return true;
                }
                changed_shape
            }
            HostView::Confirm => self.other_way != before.1,
            // The table's check boxes decide *Remove selected*: a toggle must
            // rebuild the panel, or the button keeps the face it had when the
            // row was unticked.
            HostView::List => self.model.selected_fingerprints() != before.3,
        }
    }

    /// The account the select names, when it changed.
    pub fn account_change(&self, values: &[(String, String)]) -> Option<String> {
        let wanted = values.iter().find(|(k, _)| k == ACCOUNT).map(|(_, v)| v)?;
        let shown = self.pending.as_deref().unwrap_or(self.model.account());
        (wanted != shown).then(|| wanted.clone())
    }

    /// Asks for another account's keys. A choice made while a read runs is
    /// asked at once; the older answer is dropped when it arrives.
    pub fn load_account(&mut self, account: &str) {
        self.model.set_loading();
        self.busy = true;
        self.notice = None;
        self.pending = Some(account.to_string());
        self.ask(HostCommand::Load(Some(account.to_string())));
    }

    /// Asks for the keys again.
    pub fn reload(&mut self) {
        self.model.set_loading();
        self.busy = true;
        self.notice = None;
        let account = self
            .pending
            .clone()
            .unwrap_or_else(|| self.model.account().to_string());
        self.ask(HostCommand::Load((!account.is_empty()).then_some(account)));
    }

    /// Opens the add form.
    pub fn open_add(&mut self) {
        if !self.model.editable() {
            return;
        }
        let account = self.model.account().to_string();
        self.add = Some(AddForm::new(self.local.clone()).with_account(&account));
        self.add_state = None;
        self.view = HostView::Add;
        self.notice = None;
    }

    /// A public key file the person chose: its text becomes the pasted key, so
    /// the add form's own check validates it (a **private** key is refused with
    /// the form's sentence). The file is read by the window; this only takes
    /// the text.
    pub fn use_key_text(&mut self, text: &str) {
        if let Some(form) = self.add.as_mut() {
            form.take_key_text(text, "remote-keys.add-not-a-key");
            self.add_state = None;
        }
    }

    /// The clipboard's text, for the *Paste key* button.
    pub fn use_clipboard_text(&mut self, text: &str) {
        if let Some(form) = self.add.as_mut() {
            form.take_key_text(text, "remote-keys.add-clipboard-no-key");
            self.add_state = None;
        }
    }

    /// Opens the *Advanced: restrict this key* view of the add form.
    pub fn open_advanced(&mut self) {
        if let Some(form) = self.add.as_mut() {
            form.advanced = true;
            self.view = HostView::Advanced;
        }
    }

    /// Opens the confirmation for what is checked (or the row under the
    /// cursor).
    pub fn open_confirm(&mut self) -> bool {
        match self.model.confirm_removal() {
            Some(confirmation) => {
                self.confirm = Some(confirmation);
                self.other_way = false;
                self.view = HostView::Confirm;
                self.notice = None;
                true
            }
            None => false,
        }
    }

    /// Back to the key table.
    pub fn back(&mut self) {
        if self.view == HostView::Advanced {
            self.view = HostView::Add;
            return;
        }
        self.view = HostView::List;
        self.add = None;
        self.confirm = None;
        self.other_way = false;
    }

    /// Whether the confirmation may be answered *Remove*.
    pub fn confirm_ready(&self) -> bool {
        self.confirm
            .as_ref()
            .is_some_and(|c| !c.needs_other_way_in || self.other_way)
    }

    /// Sends the confirmed removal.
    pub fn confirm_remove(&mut self) {
        let Some(confirmation) = self.confirm.clone() else {
            return;
        };
        if !self.confirm_ready() {
            return;
        }
        self.busy = true;
        let account = self.model.account().to_string();
        self.pending_edit_account = Some(account.clone());
        self.ask(HostCommand::Edit(EditCall {
            account,
            expected_sha256: self.model.expected_sha256(),
            operation: Operation::Remove(confirmation.fingerprints),
            allow_empty: self.other_way,
            dry_run: false,
        }));
    }

    /// Sends the add form's key.
    pub fn confirm_add(&mut self) -> bool {
        let Some(form) = self.add.as_ref() else {
            return false;
        };
        if self.busy || self.pending.is_some() || !self.model.editable() {
            return false;
        }
        let account = if self.model.shows_account_select() {
            form.account.clone()
        } else {
            self.model.account().to_string()
        };
        if account.is_empty() || account != self.model.account() {
            return false;
        }
        let present = self.model.present_fingerprints();
        if !form.can_add(&present) {
            return false;
        }
        let text = match &form.source {
            AddSource::Local(i) => form.local.get(*i).map(|k| k.public_line.clone()),
            AddSource::Paste => Some(form.pasted.clone()),
        };
        let Some(text) = text else { return false };
        let Ok(key) =
            emuterra_core::remote_keys::service::parse_public_key(&text, &form.options_string())
        else {
            return false;
        };
        self.busy = true;
        self.pending_edit_account = Some(account.clone());
        self.ask(HostCommand::Edit(EditCall {
            account,
            expected_sha256: self.model.expected_sha256(),
            operation: Operation::Add(key),
            allow_empty: false,
            dry_run: false,
        }));
        true
    }

    /// The whole text of the error the dialog shows, for *Copy details*.
    pub fn error_text(&self) -> Option<String> {
        match self.model.state() {
            State::Failed(sentence) => Some(say(sentence)),
            State::Ready if self.model.file_error().is_some() => {
                self.model.file_error().map(|e| say(&e))
            }
            _ => self
                .notice
                .as_ref()
                .filter(|(_, tone)| *tone == Tone::Error)
                .map(|(sentences, _)| {
                    sentences.iter().map(say).collect::<Vec<_>>().join(
                        "
",
                    )
                }),
        }
    }

    /// The text Ctrl+C copies.
    pub fn copy_text(&self) -> Option<String> {
        (self.view == HostView::List)
            .then(|| self.model.copy_text())
            .flatten()
    }

    /// Moves the model's cursor to the row the panel's focus is on.
    pub fn focus_row(&mut self, focus_row_index: Option<usize>) {
        if let Some(i) = focus_row_index {
            self.model.set_cursor(i);
        }
    }

    // ---- drawing ---------------------------------------------------------

    /// The panel of the current view.
    pub fn modal(&self) -> Modal {
        match self.view {
            HostView::List => self.list_modal(),
            HostView::Add => self.add_modal(),
            HostView::Advanced => self.advanced_modal(),
            HostView::Confirm => self.confirm_modal(),
        }
    }

    fn title(&self) -> String {
        tr!("remote-keys.title", "host" => self.model.host())
    }

    fn list_modal(&self) -> Modal {
        let mut rows: Vec<ModalRow> = Vec::new();
        match self.model.state() {
            State::Loading => {
                self.account_select_row(&mut rows);
                rows.push(ModalRow::Text(tr!(
                    "remote-keys.loading",
                    "host" => self.model.host()
                )));
                rows.push(ModalRow::Buttons {
                    buttons: vec![ModalButton::new(CLOSE, tr!("remote-keys.close")).in_foot()],
                    selected: 0,
                });
            }
            State::Failed(sentence) => {
                rows.push(ModalRow::InfoBar {
                    tone: Tone::Error,
                    text: say(sentence),
                });
                rows.push(ModalRow::Buttons {
                    buttons: vec![
                        ModalButton::new(COPY_DETAILS, tr!("error.copy-details")).in_foot(),
                        ModalButton::new(CLOSE, tr!("remote-keys.close")).in_foot(),
                        ModalButton::new(RETRY, tr!("remote-keys.retry"))
                            .primary()
                            .in_foot(),
                    ],
                    selected: 2,
                });
            }
            State::Ready => self.ready_rows(&mut rows),
        }
        let mut modal = Modal::new(self.title(), rows)
            .with_purpose(ModalPurpose::RemoteKeys)
            .with_table_columns(vec![
                crate::modal::ColumnSqueeze::Fixed,
                crate::modal::ColumnSqueeze::Middle,
                crate::modal::ColumnSqueeze::Fixed,
                crate::modal::ColumnSqueeze::End,
            ]);
        // The window opens while the keys are read; the table comes after.
        modal.keeps_resizable = matches!(self.model.state(), State::Loading);
        // The count of keys and of flagged ones is the footer's status, not a
        // line of the table. A disabled Add/Remove says why in the same line:
        // a read-only account names its reason, and nothing checked says
        // how to make Remove available.
        if matches!(self.model.state(), State::Ready) {
            let selected = self.model.rows().iter().filter(|row| row.selected).count();
            modal.footer_status = Some(if !self.model.editable() {
                self.model
                    .notices()
                    .first()
                    .map(say)
                    .unwrap_or_else(|| tr!("remote-keys.read-only-account"))
            } else if selected == 0 {
                tr!("remote-keys.select-to-remove")
            } else {
                tr_counted!(SELECTED_KEYS, selected, "count" => &selected.to_string())
            });
        }
        modal
    }

    /// The account select, naming the account being read while a read runs.
    fn account_select_row(&self, rows: &mut Vec<ModalRow>) {
        let model = &self.model;
        if model.shows_account_select() {
            if let Some(snapshot) = model.snapshot() {
                let options: Vec<SelectOption> = model
                    .account_options()
                    .into_iter()
                    .map(|(name, words)| {
                        let shown = words.map_or_else(|| name.clone(), |w| say(&w));
                        SelectOption::new(&name, shown)
                    })
                    .collect();
                let chosen = self.pending.as_deref().unwrap_or(&snapshot.current.name);
                if let Ok(row) =
                    ModalRow::select(ACCOUNT, &tr!("remote-keys.account"), options, chosen)
                {
                    rows.push(row);
                }
            }
        }
    }

    fn ready_rows(&self, rows: &mut Vec<ModalRow>) {
        let model = &self.model;
        self.account_select_row(rows);
        if let Some(line) = model.connection_line() {
            rows.push(ModalRow::Help(say(&line)));
        }
        // The actions on the table stand in one row directly under it, at its left
        // edge: Add key (accent), a wider gap, Remove selected (danger look).
        // Nothing destructive stands in the foot.
        let editable = model.editable();
        let mut add = ModalButton::new(ADD, tr!("remote-keys.add")).primary();
        if !editable {
            add = add.disabled();
        }
        let mut remove = ModalButton::new(REMOVE, tr!("remote-keys.remove-selected"))
            .danger()
            .separated();
        if !model.can_remove() {
            remove = remove.disabled();
        }
        let actions = ModalRow::Buttons {
            buttons: vec![add, remove],
            selected: 0,
        };
        if let Some(empty) = model.empty_state() {
            rows.push(ModalRow::Text(say(&empty)));
            rows.push(actions.clone());
        } else {
            let sep = crate::modal::CELL_SEPARATOR.to_string();
            rows.push(ModalRow::ColumnHeader(
                [
                    tr!("remote-keys.col-type"),
                    tr!("remote-keys.col-fingerprint"),
                    tr!("remote-keys.col-status"),
                    // Last: the comment is the column that gives way.
                    tr!("remote-keys.col-comment"),
                ]
                .join(&sep),
            ));
            let plain_sep = crate::modal::tone_run(" · ", Tone::Plain);
            let mut legend: Vec<BadgeKind> = Vec::new();
            for (i, row) in model.rows().iter().enumerate() {
                let comment = if row.comment.is_empty() {
                    tr!("remote-keys.no-comment")
                } else {
                    row.comment.clone()
                };
                // The badges stand in the row's own **Status** cell, each in its
                // colour and always in words; the full fingerprint is shown (an
                // error or a key is never cut with an ellipsis).
                let status = row
                    .badges
                    .iter()
                    .map(|b| crate::modal::tone_run(&say(&b.text), badge_tone(b.tone)))
                    .collect::<Vec<_>>()
                    .join(&plain_sep);
                for badge in &row.badges {
                    if !legend.contains(&badge.kind) {
                        legend.push(badge.kind);
                    }
                }
                rows.push(ModalRow::Choice {
                    key: format!("{ROW_PREFIX}{i}"),
                    label: [
                        row.type_label.clone(),
                        row.fingerprint.clone(),
                        status,
                        comment,
                    ]
                    .join(&sep),
                    selected: row.selected,
                });
                // Options are a fact about the key worth reading and too long
                // for a cell: they stay on a detail line, only when there are any.
                if !row.options.is_empty() {
                    rows.push(ModalRow::Detail(crate::modal::tone_run(
                        &tr!("remote-keys.options-line", "options" => &row.options),
                        Tone::Plain,
                    )));
                }
            }
            rows.push(actions);
            // What each badge on the screen means: one help line per kind.
            for kind in legend {
                if let Some(key) = legend_key(kind) {
                    rows.push(ModalRow::Help(tr!(key)));
                }
            }
        }
        for notice in model.notices() {
            // A file that could not be read is an error, not a warning.
            let tone = if notice.key == "remote-keys.file-error" {
                Tone::Error
            } else {
                Tone::Warning
            };
            rows.push(ModalRow::InfoBar {
                tone,
                text: say(&notice),
            });
        }
        if let Some((sentences, tone)) = &self.notice {
            for sentence in sentences {
                rows.push(ModalRow::InfoBar {
                    tone: *tone,
                    text: say(sentence),
                });
            }
        }
        let mut buttons = vec![ModalButton::new(CLOSE, tr!("remote-keys.close")).in_foot()];
        if self.error_text().is_some() {
            buttons.insert(
                0,
                ModalButton::new(COPY_DETAILS, tr!("error.copy-details")).in_foot(),
            );
        }
        rows.push(ModalRow::Buttons {
            buttons,
            selected: 0,
        });
    }

    fn add_modal(&self) -> Modal {
        let snapshot = self.model.snapshot();
        let (current_account, host) = snapshot
            .map(|s| (s.current.name.clone(), s.host.clone()))
            .unwrap_or_default();
        let mut rows: Vec<ModalRow> = Vec::new();
        let mut shown_account = current_account;
        if let Some(form) = &self.add {
            if !form.account.is_empty() {
                shown_account = form.account.clone();
            }
            if self.model.shows_account_select() {
                let account_options: Vec<SelectOption> = self
                    .model
                    .account_options()
                    .into_iter()
                    .map(|(name, words)| {
                        let shown = words.map_or_else(|| name.clone(), |w| say(&w));
                        SelectOption::new(&name, shown)
                    })
                    .collect();
                if let Ok(row) = ModalRow::select(
                    ADD_ACCOUNT,
                    &tr!("remote-keys.account"),
                    account_options,
                    &shown_account,
                ) {
                    rows.push(row);
                }
            }
            let mut options: Vec<SelectOption> = form
                .local
                .iter()
                .enumerate()
                .map(|(i, k)| SelectOption::new(&format!("{LOCAL_PREFIX}{i}"), k.name.clone()))
                .collect();
            options.push(SelectOption::new(
                PASTE,
                tr!("remote-keys.add-source-paste"),
            ));
            let current = match &form.source {
                AddSource::Local(i) => format!("{LOCAL_PREFIX}{i}"),
                AddSource::Paste => PASTE.to_string(),
            };
            if let Ok(row) = ModalRow::select(
                ADD_SOURCE,
                &tr!("remote-keys.add-source"),
                options,
                &current,
            ) {
                rows.push(row);
            }
            if form.source == AddSource::Paste {
                rows.push(ModalRow::Input {
                    key: ADD_PASTE.to_string(),
                    label: tr!("remote-keys.add-paste"),
                    field: Field::with_text(&form.pasted),
                });
                rows.push(ModalRow::Help(tr!("remote-keys.add-paste-help")));
            }
            rows.push(key_source_buttons());
            rows.push(ModalRow::Buttons {
                buttons: vec![ModalButton::new(
                    ADD_ADVANCED,
                    tr!("remote-keys.add-advanced"),
                )],
                selected: 0,
            });
            // The restrictions are **behind** a button: an ordinary key needs
            // none, and the line says what is set when something is.
            let built = form.options_string();
            if !built.is_empty() {
                rows.push(ModalRow::Help(
                    tr!("remote-keys.add-preview", "options" => &built),
                ));
            }
            let present = self.model.present_fingerprints();
            let loading =
                self.busy || self.pending.is_some() || self.model.account() != shown_account;
            if loading {
                rows.push(ModalRow::Help(
                    tr!("remote-keys.add-loading", "account" => &shown_account),
                ));
            }
            let check = if loading {
                AddCheck::Empty
            } else {
                form.check(&present)
            };
            if !loading {
                match &check {
                    AddCheck::Empty => {}
                    AddCheck::Ready { fingerprint } => rows.push(ModalRow::Status {
                        text: tr!("remote-keys.add-ready", "fingerprint" => &short_fingerprint(fingerprint)),
                        tone: Tone::Success,
                    }),
                    AddCheck::AlreadyAccepted { fingerprint } => rows.push(ModalRow::Status {
                        text: tr!("remote-keys.add-already", "fingerprint" => &short_fingerprint(fingerprint)),
                        tone: Tone::Warning,
                    }),
                    AddCheck::Refused(sentence) => rows.push(ModalRow::Status {
                        text: say(sentence),
                        tone: Tone::Error,
                    }),
                }
            }
            let mut add = ModalButton::new(ADD_OK, tr!("remote-keys.add-button"))
                .primary()
                .in_foot();
            if loading || !self.model.editable() || !matches!(check, AddCheck::Ready { .. }) {
                add = add.disabled();
            }
            rows.push(ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(ADD_CANCEL, tr!("button-cancel")).in_foot(),
                    add,
                ],
                selected: 1,
            });
        }
        let mut modal = Modal::new(
            tr!("remote-keys.add-title", "account" => &shown_account, "host" => &host),
            rows,
        )
        .with_purpose(ModalPurpose::RemoteKeys);
        if let Some(form) = &self.add {
            let present = self.model.present_fingerprints();
            modal.footer_status = match form.check(&present) {
                AddCheck::Ready { .. } => None,
                AddCheck::Empty => Some(tr!("remote-keys.add-needs-key")),
                AddCheck::AlreadyAccepted { fingerprint } => Some(tr!(
                    "remote-keys.add-already",
                    "fingerprint" => &short_fingerprint(&fingerprint)
                )),
                AddCheck::Refused(sentence) => Some(say(&sentence)),
            };
        }
        modal
    }

    fn advanced_modal(&self) -> Modal {
        let mut rows: Vec<ModalRow> = Vec::new();
        if let Some(form) = &self.add {
            rows.push(ModalRow::Choice {
                key: ADD_RESTRICT.to_string(),
                label: tr!("remote-keys.add-restrict"),
                selected: form.restrict,
            });
            rows.push(ModalRow::Input {
                key: ADD_FROM.to_string(),
                label: tr!("remote-keys.add-from"),
                field: Field::with_text(&form.from),
            });
            rows.push(ModalRow::Input {
                key: ADD_COMMAND.to_string(),
                label: tr!("remote-keys.add-command"),
                field: Field::with_text(&form.command),
            });
            rows.push(ModalRow::Input {
                key: ADD_EXPIRES.to_string(),
                label: tr!("remote-keys.add-expires"),
                field: Field::with_text(&form.expires),
            });
            if form.restrict {
                // `restrict` already turns these off: they are not offered
                // while it is on (a box that changes nothing is a lie).
                rows.push(ModalRow::Help(tr!("remote-keys.add-restrict-implied")));
            } else {
                rows.push(ModalRow::Choice {
                    key: ADD_NO_PTY.to_string(),
                    label: tr!("remote-keys.add-no-pty"),
                    selected: form.no_pty,
                });
                rows.push(ModalRow::Choice {
                    key: ADD_NO_FORWARDING.to_string(),
                    label: tr!("remote-keys.add-no-forwarding"),
                    selected: form.no_forwarding,
                });
                rows.push(ModalRow::Choice {
                    key: ADD_NO_AGENT.to_string(),
                    label: tr!("remote-keys.add-no-agent"),
                    selected: form.no_agent_x11,
                });
            }
            rows.push(ModalRow::Input {
                key: ADD_OPTIONS.to_string(),
                label: tr!("remote-keys.add-options"),
                field: Field::with_text(&form.options),
            });
            // What each control does, with an example: one collapsed block (the
            // window has no per-row tooltips, and a line under every control
            // would not fit the popup rule's 1169 x 635).
            rows.push(ModalRow::Disclosure {
                key: "add-advanced-examples".to_string(),
                label: tr!("remote-keys.add-examples"),
                content: vec![
                    tr!("remote-keys.add-advanced-help"),
                    tr!("remote-keys.add-restrict-help"),
                    tr!("remote-keys.add-from-help"),
                    tr!("remote-keys.add-command-help"),
                    tr!("remote-keys.add-expires-help"),
                    tr!("remote-keys.add-no-pty-help"),
                    tr!("remote-keys.add-no-forwarding-help"),
                    tr!("remote-keys.add-no-agent-help"),
                    tr!("remote-keys.add-options-help"),
                ],
                expanded: false,
            });
            // The live, read-only result: exactly what is written before the key.
            let built = form.options_string();
            rows.push(ModalRow::Help(if built.is_empty() {
                tr!("remote-keys.add-preview-none")
            } else {
                tr!("remote-keys.add-preview", "options" => &built)
            }));
            if let Some(problem) = form.options_problem() {
                rows.push(ModalRow::Status {
                    text: tr!(problem),
                    tone: Tone::Error,
                });
            }
            rows.push(ModalRow::Buttons {
                buttons: vec![ModalButton::new(ADD_DONE, tr!("remote-keys.add-done"))
                    .primary()
                    .in_foot()],
                selected: 0,
            });
        }
        Modal::new(tr!("remote-keys.add-advanced-title"), rows)
            .with_purpose(ModalPurpose::RemoteKeys)
    }

    fn confirm_modal(&self) -> Modal {
        let mut rows: Vec<ModalRow> = Vec::new();
        let mut title = String::new();
        if let Some(c) = &self.confirm {
            title = say(&c.title);
            for line in &c.lines {
                rows.push(ModalRow::Text(say(line)));
            }
            for warning in &c.warnings {
                rows.push(ModalRow::InfoBar {
                    tone: Tone::Warning,
                    text: say(warning),
                });
            }
            if c.needs_other_way_in {
                rows.push(ModalRow::Choice {
                    key: OTHER_WAY.to_string(),
                    label: tr!("remote-keys.confirm-other-way"),
                    selected: self.other_way,
                });
            }
            let mut remove = ModalButton::new(CONFIRM_OK, tr!("remote-keys.confirm-remove"))
                .destructive_primary()
                .in_foot();
            if !self.confirm_ready() {
                remove = remove.disabled();
            }
            // Cancel first and the default: Enter never confirms a removal.
            rows.push(ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(CONFIRM_CANCEL, tr!("button-cancel")).in_foot(),
                    remove,
                ],
                selected: 0,
            });
        }
        Modal::new_with_first_row(title, rows, crate::modal::FirstRowKind::Question)
            .with_purpose(ModalPurpose::RemoteKeys)
            .with_help_kind("remote-keys-remove-confirm")
    }
}

/// The folder dialog.
pub struct FolderDialog {
    model: FolderModel,
    worker: FolderWorker,
    hosts: Vec<String>,
    local: Vec<LocalKeyInfo>,
    form: AddForm,
    remove: bool,
    fingerprint: String,
    account_another: bool,
    account_name: String,
    plan: Option<GroupPlan>,
    op: Option<GroupOp>,
    preview_target: Option<GroupAccount>,
}

impl FolderDialog {
    /// Opens the dialog for the folder `path`.
    pub fn open(
        path: &str,
        source: &RotationSource,
        bridge: PromptBridge,
        limits: Limits,
    ) -> Result<Self, String> {
        let bookmarks = source.store().load().map_err(|e| e.to_string())?;
        let hosts = folder_hosts(&bookmarks, path);
        if hosts.is_empty() {
            return Err(tr!("remote-keys.folder-no-hosts"));
        }
        let local = local_keys_of(&key_scope::key_dir_of(&source.ssh_config), &[]);
        Ok(Self {
            model: FolderModel::new(path),
            worker: FolderWorker::start(
                hosts.clone(),
                input_factory(source.clone(), bridge),
                limits,
            ),
            hosts,
            form: AddForm::new(local.clone()),
            local,
            remove: false,
            fingerprint: String::new(),
            account_another: false,
            account_name: String::new(),
            plan: None,
            op: None,
            preview_target: None,
        })
    }

    /// The model, for a test.
    pub fn model(&self) -> &FolderModel {
        &self.model
    }

    /// The hosts of the folder.
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }

    /// Takes what the worker said; whether anything changed.
    pub fn tick(&mut self) -> bool {
        let events = self.worker.drain();
        let any = !events.is_empty();
        for event in events {
            match event {
                FolderEvent::Previewed(plan) => {
                    self.model.set_preview(&plan);
                    self.plan = Some(plan);
                }
                FolderEvent::HostDone(entry) => self.model.host_done(&entry),
                FolderEvent::Ran(plan) => {
                    for entry in &plan.entries {
                        self.model.host_done(entry);
                    }
                    self.model.finish();
                }
            }
        }
        any
    }

    /// Reads the panel's values.
    pub fn sync(&mut self, values: &[(String, String)]) {
        let get = |key: &str| {
            values
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        if matches!(
            self.model.phase(),
            FolderPhase::Setup | FolderPhase::Previewed
        ) {
            if let Some(op) = get(FOLDER_OP) {
                self.remove = op == "remove";
            }
            if let Some(source) = get(ADD_SOURCE) {
                self.form.source = if source == PASTE {
                    AddSource::Paste
                } else {
                    source
                        .strip_prefix(LOCAL_PREFIX)
                        .and_then(|n| n.parse().ok())
                        .map_or(AddSource::Paste, AddSource::Local)
                };
            }
            if let Some(text) = get(ADD_PASTE) {
                self.form.set_pasted(text);
            }
            if let Some(text) = get(FOLDER_FINGERPRINT) {
                self.fingerprint = text.trim().to_string();
            }
            if let Some(choice) = get(FOLDER_ACCOUNT) {
                self.account_another = choice == FOLDER_ANOTHER;
            }
            if let Some(text) = get(FOLDER_ACCOUNT_NAME) {
                self.account_name = text.to_string();
            }
        }
    }

    /// A public key file the person chose: its text becomes the pasted key,
    /// checked like a pasted one (a private key is refused). A preview made
    /// for another key no longer holds.
    pub fn use_key_text(&mut self, text: &str) {
        self.take_key_text(text, "remote-keys.add-not-a-key");
    }

    /// The clipboard's text, for the *Paste key* button.
    pub fn use_clipboard_text(&mut self, text: &str) {
        self.take_key_text(text, "remote-keys.add-clipboard-no-key");
    }

    fn take_key_text(&mut self, text: &str, no_key: &'static str) {
        if self.remove
            || !matches!(
                self.model.phase(),
                FolderPhase::Setup | FolderPhase::Previewed
            )
        {
            return;
        }
        self.form.take_key_text(text, no_key);
    }

    /// Whether the panel changed shape after a key (the operation select, the
    /// account choice or its name, what the check says about the key).
    pub fn needs_rebuild(&mut self, values: &[(String, String)]) -> bool {
        let before = (
            self.remove,
            self.form.source.clone(),
            self.account_another,
            self.account_name.clone(),
            self.check(),
        );
        self.sync(values);
        (
            self.remove,
            self.form.source.clone(),
            self.account_another,
            self.account_name.clone(),
            self.check(),
        ) != before
    }

    fn account(&self) -> FolderAccount {
        if self.account_another {
            FolderAccount::Another(self.account_name.trim().to_string())
        } else {
            FolderAccount::Connected
        }
    }

    fn group_account(&self) -> GroupAccount {
        match self.account() {
            FolderAccount::Connected => GroupAccount::Connected,
            FolderAccount::Another(name) => GroupAccount::Named(name),
        }
    }

    fn operation(&self) -> Option<GroupOp> {
        if self.account().error().is_some() {
            return None;
        }
        if self.remove {
            return valid_fingerprint(&self.fingerprint)
                .then(|| GroupOp::Remove(self.fingerprint.clone()));
        }
        let text = match &self.form.source {
            AddSource::Local(i) => self.form.local.get(*i).map(|k| k.public_line.clone())?,
            AddSource::Paste => self.form.pasted.clone(),
        };
        PublicKeyLine::parse(&text).ok().map(GroupOp::Add)
    }

    /// The sentence under the operation fields.
    fn check(&self) -> Option<(Sentence, Tone)> {
        if let Some(error) = self.account().error() {
            return Some((error, Tone::Error));
        }
        if self.remove {
            if self.fingerprint.is_empty() {
                return None;
            }
            return (!valid_fingerprint(&self.fingerprint)).then(|| {
                (
                    Sentence::plain("remote-keys.folder-fingerprint-help"),
                    Tone::Error,
                )
            });
        }
        match self.form.check(&[]) {
            AddCheck::Empty => None,
            AddCheck::Refused(sentence) => Some((sentence, Tone::Error)),
            AddCheck::Ready { fingerprint } | AddCheck::AlreadyAccepted { fingerprint } => Some((
                Sentence::with(
                    "remote-keys.add-ready",
                    vec![("fingerprint", short_fingerprint(&fingerprint))],
                ),
                Tone::Success,
            )),
        }
    }

    /// Reads every host (nothing is written).
    pub fn preview(&mut self) -> bool {
        if self.account().error().is_some() {
            return false;
        }
        let Some(op) = self.operation() else {
            return false;
        };
        let target = self.group_account();
        self.model.start_preview();
        self.op = Some(op.clone());
        self.preview_target = Some(target.clone());
        let _ = self.worker.tx.send(FolderCommand::Preview(op, target));
        true
    }

    /// What was previewed is dropped: a plan made for one key does not hold for
    /// another, and nothing is written by going back. A read in flight is not
    /// undone, so Back is refused while hosts are being read or changed.
    pub fn back(&mut self) -> bool {
        if matches!(
            self.model.phase(),
            FolderPhase::Setup | FolderPhase::Previewing | FolderPhase::Running
        ) {
            return false;
        }
        let folder = self.model.folder().to_string();
        self.model = FolderModel::new(&folder);
        self.plan = None;
        self.op = None;
        self.preview_target = None;
        true
    }

    /// Runs the previewed plan and nothing else.
    pub fn run(&mut self) -> bool {
        if !self.model.can_run() {
            return false;
        }
        let (Some(plan), Some(op), Some(target)) = (
            self.plan.clone(),
            self.op.clone(),
            self.preview_target.clone(),
        ) else {
            return false;
        };
        self.model.start_run();
        let _ = self.worker.tx.send(FolderCommand::Run(plan, op, target));
        true
    }

    /// The panel (board 2): a Steps row (key, review, result), the step's body,
    /// and a footer of *primary / Back / Close*.
    pub fn modal(&self) -> Modal {
        let phase = self.model.phase();
        let editing = phase == FolderPhase::Setup;
        let step = match phase {
            FolderPhase::Setup => 0,
            FolderPhase::Previewing | FolderPhase::Previewed => 1,
            FolderPhase::Running | FolderPhase::Done => 2,
        };
        let mut rows: Vec<ModalRow> = vec![ModalRow::Steps {
            labels: vec![
                tr!("remote-keys.folder-step-key"),
                tr!("remote-keys.folder-step-review"),
                tr!("remote-keys.folder-step-result"),
            ],
            current: step,
        }];
        if editing {
            rows.push(ModalRow::InfoBar {
                tone: Tone::Plain,
                text: tr!("remote-keys.folder-hint"),
            });
            rows.push(ModalRow::Heading(tr!("remote-keys.folder-section-key")));
            if let Ok(row) = ModalRow::select(
                FOLDER_OP,
                &tr!("remote-keys.folder-operation"),
                vec![
                    SelectOption::new("add", tr!("remote-keys.folder-op-add")),
                    SelectOption::new("remove", tr!("remote-keys.folder-op-remove")),
                ],
                if self.remove { "remove" } else { "add" },
            ) {
                rows.push(row);
            }
            if self.remove {
                rows.push(ModalRow::Input {
                    key: FOLDER_FINGERPRINT.to_string(),
                    label: tr!("remote-keys.folder-fingerprint"),
                    field: Field::with_text(&self.fingerprint),
                });
            } else {
                let mut options: Vec<SelectOption> = self
                    .local
                    .iter()
                    .enumerate()
                    .map(|(i, k)| SelectOption::new(&format!("{LOCAL_PREFIX}{i}"), k.name.clone()))
                    .collect();
                options.push(SelectOption::new(
                    PASTE,
                    tr!("remote-keys.add-source-paste"),
                ));
                let current = match &self.form.source {
                    AddSource::Local(i) => format!("{LOCAL_PREFIX}{i}"),
                    AddSource::Paste => PASTE.to_string(),
                };
                if let Ok(row) = ModalRow::select(
                    ADD_SOURCE,
                    &tr!("remote-keys.folder-key"),
                    options,
                    &current,
                ) {
                    rows.push(row);
                }
                if self.form.source == AddSource::Paste {
                    rows.push(ModalRow::Input {
                        key: ADD_PASTE.to_string(),
                        label: tr!("remote-keys.add-paste"),
                        field: Field::with_text(&self.form.pasted),
                    });
                }
                rows.push(key_source_buttons());
            }
            if let Ok(row) = ModalRow::select(
                FOLDER_ACCOUNT,
                &tr!("remote-keys.folder-account"),
                vec![
                    SelectOption::new(
                        FOLDER_CONNECTED,
                        tr!("remote-keys.folder-account-connected"),
                    ),
                    SelectOption::new(FOLDER_ANOTHER, tr!("remote-keys.folder-account-another")),
                ],
                if self.account_another {
                    FOLDER_ANOTHER
                } else {
                    FOLDER_CONNECTED
                },
            ) {
                rows.push(row);
            }
            if self.account_another {
                rows.push(ModalRow::Input {
                    key: FOLDER_ACCOUNT_NAME.to_string(),
                    label: tr!("remote-keys.folder-account-name"),
                    field: Field::with_text(&self.account_name),
                });
            }
            // Validation stays inline under the field.
            if let Some((sentence, tone)) = self.check() {
                rows.push(ModalRow::Status {
                    text: say(&sentence),
                    tone,
                });
            }
        }
        match phase {
            FolderPhase::Previewing => rows.push(ModalRow::InfoBar {
                tone: Tone::Plain,
                text: tr!("remote-keys.folder-previewing"),
            }),
            FolderPhase::Running => rows.push(ModalRow::InfoBar {
                tone: Tone::Plain,
                text: tr!("remote-keys.folder-running"),
            }),
            _ => {}
        }
        if !self.model.rows().is_empty() {
            // The host table: the host, then its account and the result in
            // words (the colour of a result stays on the summary bar).
            let items: Vec<ListItem> = self
                .model
                .rows()
                .iter()
                .map(|r| {
                    let account = if r.account.is_empty() {
                        String::new()
                    } else {
                        format!("{} · ", r.account)
                    };
                    let warning = r
                        .warning
                        .as_ref()
                        .map(|w| format!(" · {}", say(w)))
                        .unwrap_or_default();
                    ListItem::new(
                        r.host.clone(),
                        format!("{account}{}{warning}", say(&r.text)),
                    )
                })
                .collect();
            rows.push(ModalRow::Heading(format!(
                "{}  ·  {}  ·  {}",
                tr!("remote-keys.folder-col-host"),
                tr!("remote-keys.folder-col-account"),
                tr!("remote-keys.folder-col-result")
            )));
            rows.push(ModalRow::list_with_empty(FOLDER_TABLE, items, ""));
            let worst = self
                .model
                .rows()
                .iter()
                .any(|r| r.tone == BadgeTone::Warning);
            if phase == FolderPhase::Done {
                rows.push(ModalRow::InfoBar {
                    tone: if worst { Tone::Warning } else { Tone::Success },
                    text: say(&self.model.summary()),
                });
            } else if phase == FolderPhase::Previewed && worst {
                rows.push(ModalRow::InfoBar {
                    tone: Tone::Warning,
                    text: tr!("remote-keys.folder-findings"),
                });
            }
        }
        let actionable = self.model.actionable();
        let buttons = match phase {
            FolderPhase::Setup => {
                let mut next =
                    ModalButton::new(PREVIEW, tr!("remote-keys.folder-preview")).primary();
                if self.operation().is_none() {
                    next = next.disabled();
                }
                vec![next, ModalButton::new(CLOSE, tr!("button-cancel"))]
            }
            FolderPhase::Previewing | FolderPhase::Running => vec![
                ModalButton::new(RUN, self.run_label(actionable))
                    .primary()
                    .disabled(),
                ModalButton::new(CLOSE, tr!("button-cancel")),
            ],
            FolderPhase::Previewed => {
                let mut run = ModalButton::new(RUN, self.run_label(actionable)).primary();
                if !self.model.can_run() {
                    run = run.disabled();
                }
                vec![
                    run,
                    ModalButton::new(BACK, tr!("remote-keys.folder-back")),
                    ModalButton::new(CLOSE, tr!("button-cancel")),
                ]
            }
            FolderPhase::Done => vec![
                // *Back* first and *Close* at the far right: the
                // answer that ends the flow stands last. *Close* is not the
                // primary — a primary is painted first — and it stays the
                // `Enter` default.
                ModalButton::new(BACK, tr!("remote-keys.folder-back")),
                ModalButton::new(CLOSE, tr!("remote-keys.close")),
            ],
        };
        rows.push(ModalRow::Buttons {
            buttons,
            // The `Enter` default: *Close* on the result page, the first button
            // of every other step's foot.
            selected: match phase {
                FolderPhase::Done => 1,
                _ => 0,
            },
        });
        let mut modal = Modal::new(tr!("remote-keys.title-folder-goal"), rows)
            .with_purpose(ModalPurpose::RemoteKeys)
            .with_help_kind("remote-keys-folder-flow");
        if phase == FolderPhase::Setup && self.operation().is_none() {
            // Preview is disabled: the footer names what is missing.
            modal.footer_status = Some(match self.check() {
                Some((sentence, _)) => say(&sentence),
                None => tr!("remote-keys.folder-needs-operation"),
            });
        } else if matches!(phase, FolderPhase::Previewing | FolderPhase::Running) {
            modal.footer_status = Some(if phase == FolderPhase::Previewing {
                tr!("remote-keys.folder-previewing")
            } else {
                tr!("remote-keys.folder-running")
            });
        } else if phase == FolderPhase::Previewed && !self.model.can_run() {
            modal.footer_status = Some(tr!("remote-keys.folder-nothing-to-run"));
        } else if phase == FolderPhase::Done {
            // The result page's footer describes the **result** — the same
            // sentence the bar above the foot says — and never what the next
            // run would change.
            modal.footer_status = Some(say(&self.model.summary()));
        } else if !self.model.rows().is_empty() {
            let mut status = tr_counted!(
                FOLDER_STATUS_KEYS,
                self.model.rows().len(),
                "hosts" => &self.model.rows().len().to_string(),
                "changes" => &actionable.to_string(),
                "folder" => self.model.folder()
            );
            let warnings = self.model.warning_hosts();
            if warnings > 0 {
                status.push_str(&tr_counted!(
                    FOLDER_WARNING_KEYS,
                    warnings,
                    "count" => &warnings.to_string()
                ));
            }
            modal.footer_status = Some(status);
        }
        modal
    }

    /// The primary button of the review step: it names how many hosts it changes.
    fn run_label(&self, actionable: usize) -> String {
        let keys = if self.remove {
            REMOVE_FROM_HOSTS_KEYS
        } else {
            ADD_TO_HOSTS_KEYS
        };
        tr_counted!(keys, actionable, "count" => &actionable.to_string())
    }
}

/// *Add to N hosts*, in the language's own counting.
const ADD_TO_HOSTS_KEYS: [&str; 3] = [
    "remote-keys.folder-run-add-one",
    "remote-keys.folder-run-add-few",
    "remote-keys.folder-run-add-many",
];
/// *Remove from N hosts*.
const REMOVE_FROM_HOSTS_KEYS: [&str; 3] = [
    "remote-keys.folder-run-remove-one",
    "remote-keys.folder-run-remove-few",
    "remote-keys.folder-run-remove-many",
];
/// The footer status: *N hosts · M will change*.
const SELECTED_KEYS: [&str; 3] = [
    "remote-keys.selected-one",
    "remote-keys.selected-few",
    "remote-keys.selected-many",
];

const FOLDER_STATUS_KEYS: [&str; 3] = [
    "remote-keys.folder-status-one",
    "remote-keys.folder-status-few",
    "remote-keys.folder-status-many",
];
/// The footer's count of hosts whose edit leaves an account with no key.
const FOLDER_WARNING_KEYS: [&str; 3] = [
    "remote-keys.folder-status-warning-one",
    "remote-keys.folder-status-warning-few",
    "remote-keys.folder-status-warning-many",
];

/// Either dialog.
pub enum Dialog {
    /// One host.
    Host(Box<HostDialog>),
    /// A folder.
    Folder(Box<FolderDialog>),
}

/// The colour a badge is drawn in: a risk is `warning`, what changes how you
/// can get in and what is worth a look are `accent`, the rest is plain. The
/// badge's own words are always there, so colour is never the only signal.
/// The two ways to bring a key that is not in the list: a file, through the
/// native picker, or the clipboard. Both add forms show the same row.
fn key_source_buttons() -> ModalRow {
    ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(ADD_BROWSE, tr!("remote-keys.add-browse")),
            ModalButton::new(ADD_CLIPBOARD, tr!("remote-keys.add-clipboard")),
        ],
        selected: 0,
    }
}

fn badge_tone(tone: BadgeTone) -> Tone {
    match tone {
        BadgeTone::Neutral => Tone::Plain,
        BadgeTone::Info | BadgeTone::Lock => Tone::Accent,
        BadgeTone::Warning => Tone::Warning,
    }
}

/// A connection that could not be built is a connect failure the dialog shows.
pub fn factory_error(detail: &str) -> RemoteKeysError {
    connect_failure(detail)
}

// ---------------------------------------------------------------------------
// Capture fixtures (`--show-dialog remote-keys…`)
// ---------------------------------------------------------------------------

/// A fictional account for the gallery and the visual sweep: fictional host,
/// user and RFC 5737 addresses only. The panel is opened through its own code
/// and nothing connects.
fn fixture_snapshot() -> (Snapshot, Vec<LocalKeyInfo>) {
    use emuterra_core::remote_keys::parse::KeyFlag;
    use emuterra_core::remote_keys::service::{
        AccountEntry, AccountSnapshot, FileSnapshot, KeyRow,
    };

    let row = |fp: &str, ty: &str, bits: Option<u32>, comment: &str, options: &str| KeyRow {
        fingerprint: fp.into(),
        key_type: ty.into(),
        bits,
        comment: comment.into(),
        options: options.into(),
        line: format!("{options} {ty} AAAA {comment}").trim().to_string(),
        cert_authority: false,
        flags: Vec::new(),
        local_name: None,
        session_key: false,
    };
    let mut laptop = row(
        "SHA256:3fQ1v8kZp0mWc2aYtR9uLxEoH7bNd4sJ6gKiT5yUe9a",
        "ssh-ed25519",
        None,
        "laptop@example",
        "from=\"192.0.2.0/24\"",
    );
    laptop.session_key = true;
    laptop.local_name = Some("id_ed25519".into());
    let mut build = row(
        "SHA256:a1Zk0pQw8RtYb3NmXc5VdLhGf2JsUe7oIu9TrKq4Wy7",
        "ssh-rsa",
        Some(2048),
        "old-build-box",
        "",
    );
    build.flags = vec![KeyFlag::RsaShort(2048)];
    let backup = row(
        "SHA256:77Hc2LwXn4QeRb8TyUi0PoAs6DfGj3KzVm9NtCq1Ex5",
        "ssh-ed25519",
        None,
        "",
        "",
    );
    let snapshot = Snapshot {
        host: "web-01".into(),
        connected_as: "root".into(),
        is_root: true,
        accounts: vec![
            AccountEntry {
                name: "backup".into(),
                editable: true,
                keys: Some(1),
            },
            AccountEntry {
                name: "deploy".into(),
                editable: true,
                keys: Some(3),
            },
            AccountEntry {
                name: "root".into(),
                editable: true,
                keys: None,
            },
        ],
        hidden: 0,
        session_key_exact: true,
        current: AccountSnapshot {
            name: "deploy".into(),
            editable: true,
            managed_by: None,
            target: Some(FileSnapshot {
                path: "/home/deploy/.ssh/authorized_keys".into(),
                sha256: Some("0".repeat(64)),
                keys: vec![laptop, build, backup],
                unparsed: Vec::new(),
                permission_paths: Vec::new(),
                error: None,
            }),
            other_keys: 0,
        },
    };
    let local = vec![LocalKeyInfo {
        name: "id_ed25519".into(),
        fingerprint: "SHA256:3fQ1v8kZp0mWc2aYtR9uLxEoH7bNd4sJ6gKiT5yUe9a".into(),
        public_line: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFictionalFixtureKey laptop@example"
            .into(),
    }];
    (snapshot, local)
}

/// The fictional account with the four key types the table report names
/// (`ssh-ed25519`, `ssh-rsa` 4096, `ecdsa-sha2-nistp256`,
/// `sk-ssh-ed25519@openssh.com`) and long comments: the shape a table dialog's
/// natural width must hold without cutting the type. Nothing connects.
fn fixture_snapshot_types() -> (Snapshot, Vec<LocalKeyInfo>) {
    use emuterra_core::remote_keys::service::KeyRow;
    let (mut snapshot, local) = fixture_snapshot();
    let row = |fp: &str, ty: &str, bits: Option<u32>, comment: &str| KeyRow {
        fingerprint: fp.into(),
        key_type: ty.into(),
        bits,
        comment: comment.into(),
        options: String::new(),
        line: format!("{ty} AAAA {comment}"),
        cert_authority: false,
        flags: Vec::new(),
        local_name: None,
        session_key: false,
    };
    let keys = vec![
        row(
            "SHA256:9kLm2PqR4sTuVwXyZ3aBcDeFgHiJkOmNpQrStUvWxYz1",
            "ssh-ed25519",
            None,
            "ana@example laptop — the key carried between the office and home",
        ),
        row(
            "SHA256:7aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789+/abcde",
            "ssh-rsa",
            Some(4096),
            "old-build-box — deployment key kept for the legacy build machine",
        ),
        row(
            "SHA256:QwErTyUiOpAsDfGhJkLzXcVbNm1234567890abcdefg",
            "ecdsa-sha2-nistp256",
            None,
            "ci-runner — continuous integration key on the shared build host",
        ),
        row(
            "SHA256:zZ9yY8xX7wW6vV5uU4tT3sS2rR1qQ0pPoOnNmMlKjIh",
            "sk-ssh-ed25519@openssh.com",
            None,
            "hardware key — security key kept in the drawer at home",
        ),
    ];
    if let Some(target) = snapshot.current.target.as_mut() {
        target.keys = keys;
    }
    (snapshot, local)
}

impl HostDialog {
    /// The dialog of the fictional account, in the view `which` names (`list`,
    /// `types`, `add` or `confirm`), for a capture. Nothing connects.
    pub fn for_capture(which: &str) -> Self {
        let (snapshot, local) = if which == "types" {
            fixture_snapshot_types()
        } else {
            fixture_snapshot()
        };
        let mut dialog = Self {
            model: Model::loading("web-01"),
            worker: HostWorker::idle(),
            view: HostView::List,
            local,
            add: None,
            add_state: None,
            confirm: None,
            other_way: false,
            notice: None,
            busy: false,
            pending_edit_account: None,
            pending: None,
            asked: 0,
            answered: 0,
        };
        let mut snapshot = snapshot;
        if which == "empty" {
            if let Some(target) = snapshot.current.target.as_mut() {
                target.keys.clear();
            }
        }
        dialog.model.set_snapshot(snapshot);
        match which {
            "error" => dialog.record(HostEvent::Loaded(Box::new(Err(RemoteKeysError::new(
                Step::Connect,
                ErrorKind::Connect,
                "Connection failed: No such host is known. (os error 11001) while resolving the address of the host web-01",
                ServerFileState::Unchanged,
            ))))),
            "add" => dialog.open_add(),
            "add-advanced" => {
                dialog.open_add();
                dialog.open_advanced();
                if let Some(form) = dialog.add.as_mut() {
                    form.from = "192.0.2.10, 198.51.100.0/24".to_string();
                    form.no_pty = true;
                    form.expires = "20270131".to_string();
                }
            }
            "confirm" => {
                dialog.model.select_rows(&[1]);
                dialog.open_confirm();
            }
            _ => {}
        }
        dialog
    }
}

impl FolderDialog {
    /// The folder dialog at the capture's phase (`setup`, `preview`, `done`):
    /// fictional hosts only and nothing connects.
    pub fn for_capture_which(which: &str) -> Self {
        let mut dialog = Self::for_capture();
        match which {
            "setup" => {
                let local = dialog.local.clone();
                dialog.model = FolderModel::new("production");
                dialog.plan = None;
                dialog.op = None;
                dialog.preview_target = None;
                dialog.remove = false;
                dialog.form = AddForm::new(local);
            }
            "done" => {
                if let Some(plan) = dialog.plan.clone() {
                    dialog.model.start_run();
                    for entry in &plan.entries {
                        dialog.model.host_done(entry);
                    }
                    dialog.model.finish();
                }
            }
            _ => {}
        }
        dialog
    }

    /// The folder dialog with a previewed plan over fictional hosts, for a
    /// capture. Nothing connects.
    pub fn for_capture() -> Self {
        use emuterra_core::remote_keys::group::Outcome;
        let entry = |host: &str, account: &str, outcome: Outcome| HostEntry {
            host: host.into(),
            account: account.into(),
            connected_as: "root".into(),
            account_uid: Some(1000),
            file: Some(format!("/home/{account}/.ssh/authorized_keys")),
            expected_sha256: None,
            outcome,
            warning: None,
        };
        let plan = GroupPlan {
            entries: vec![
                entry("web-01", "deploy", Outcome::WillAdd),
                entry("web-02", "deploy", Outcome::AlreadyPresent),
                entry("db-01", "deploy", Outcome::WouldLockOut("last key".into())),
                entry(
                    "db-02",
                    "",
                    Outcome::Unreachable("connection timed out".into()),
                ),
            ],
        };
        let local = vec![LocalKeyInfo {
            name: "id_ed25519".into(),
            fingerprint: "SHA256:3fQ1v8kZp0mWc2aYtR9uLxEoH7bNd4sJ6gKiT5yUe9a".into(),
            public_line: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFictionalFixtureKey laptop@example"
                .into(),
        }];
        let mut model = FolderModel::new("production");
        model.set_preview(&plan);
        let (command_tx, _unused) = channel::<FolderCommand>();
        let (_silent, event_rx) = channel::<FolderEvent>();
        Self {
            model,
            worker: FolderWorker {
                tx: command_tx,
                rx: event_rx,
            },
            hosts: plan.entries.iter().map(|e| e.host.clone()).collect(),
            form: AddForm::new(local.clone()),
            local,
            remove: false,
            fingerprint: String::new(),
            account_another: false,
            account_name: String::new(),
            plan: Some(plan),
            op: None,
            preview_target: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_core::remote_keys::group::{GroupWarning, Outcome};

    #[test]
    fn the_preview_row_and_the_footer_show_and_count_the_last_key_warning() {
        let mut dialog = FolderDialog::for_capture();
        let entry = HostEntry {
            host: "web-01".into(),
            account: "deploy".into(),
            connected_as: "root".into(),
            account_uid: Some(1000),
            file: Some("/home/deploy/.ssh/authorized_keys".into()),
            expected_sha256: None,
            outcome: Outcome::WillRemove,
            warning: Some(GroupWarning::LastKeyOfAccount),
        };
        dialog.model = FolderModel::new("production");
        dialog.model.set_preview(&GroupPlan {
            entries: vec![entry],
        });
        let modal = dialog.modal();
        let list: String = modal
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::List { items, .. } => Some(
                    items
                        .iter()
                        .map(|i| i.detail.clone())
                        .collect::<Vec<_>>()
                        .join("|"),
                ),
                _ => None,
            })
            .collect();
        assert!(
            list.contains("will remove") && list.contains("last key of this account"),
            "the host's preview row carries the warning: {list}"
        );
        let footer = modal.footer_status.unwrap_or_default();
        assert!(
            footer.contains("host left with no key"),
            "the footer counts the hosts: {footer}"
        );
    }
}
