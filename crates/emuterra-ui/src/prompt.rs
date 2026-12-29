//! The bridge between a **connect worker that is asking** and a window that is
//! **answering**.
//!
//! ## Why the worker has to block and the window must not
//!
//! [`emuterra_core::host_key::HostKeyDecider`] is a plain `&self` method returning
//! a plain answer, and that is not an accident: the question is asked **from the
//! connect thread** and the answer has to arrive before the key exchange can
//! finish. So the connect worker parks on [`PromptBridge::ask`] and the window
//! keeps drawing — which is the whole reason the connect runs on a worker at all.
//! A decider that returned a `Future` would have forced "can this be answered
//! while the event loop is busy?" into every implementor, and the answer would be
//! "no" every time.
//!
//! ## Three questions, three answers, and a fourth answer for all of them
//!
//! [`PromptRequest`] is what a worker asks: the host key nobody has recorded, the
//! host key that **changed**, the password. [`PromptReply`] is what comes back,
//! and [`PromptReply::Cancelled`] is the answer every path ends with — the person
//! pressed `Esc`, the window is closing, or the inbox is gone. A question with no
//! answer is the failure mode that leaks threads, so it is a **value**, not a
//! hang, and `cancel_all` exists to make it reachable.
//!
//! ## Two ends of one channel, and why the ids exist
//!
//! [`prompt_channel`] hands out a [`PromptBridge`] (the worker side) and a
//! [`PromptInbox`] (the window side). Every question carries a [`PromptId`], and
//! the reason is that the window answers panels **out of a queue**
//! ([`crate::modal::ModalPurpose::Prompt`]): a result that arrived without saying
//! which question it was answering could be delivered to the wrong worker, and
//! "wrong" there means one connect answers for another's host key.
//!
//! The id comes from one counter **shared by every clone of the bridge**
//! (`Arc<AtomicU64>`), so two workers asking at the same moment get two different
//! ids rather than two answers for one request.
//!
//! ## A password never leaves as anything but a [`Secret`]
//!
//! [`PromptReply::Password`] carries `emuterra_secrets::Secret`, whose `Debug`
//! and `Display` are `«redacted»`, and this module's own `Debug` for the enum is
//! written by hand for the same reason: a derived one would print the password
//! into a test failure or a `tracing` record. Nothing here logs, formats or
//! converts a reply; the value travels from the field, through
//! [`crate::modal::Modal::submit`] (which reads the **value**, not the mask), into
//! the [`Secret`] that the connect will hand to `sshcore`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use emuterra_core::host_key::{ChangedDecision, ChangedRequest, UnknownDecision, UnknownRequest};

use crate::modal::{Modal, ModalResult};

/// Which question a [`PromptReply`] is answering, as far as the window is
/// concerned.
pub type PromptId = u64;

/// The first id handed out. **`0` is never an id**: a panel opened with a default-
/// constructed id, or a `ModalPurpose::Prompt(0)` built by mistake, must not be
/// answerable, and a counter that started at zero would make it indistinguishable
/// from the first real question.
const FIRST_PROMPT_ID: u64 = 1;

/// The button key "trust and remember".
pub const TRUST_AND_SAVE: &str = "trust_and_save";
/// The button key "trust for this session only".
pub const CONNECT_ONCE: &str = "connect_once";
/// The button key "rewrite the recorded line".
pub const REPLACE: &str = "replace";
/// The button key "connect without changing the file", offered **only** under
/// `StrictHostKeyChecking no`.
pub const CONNECT_ANYWAY: &str = "connect_anyway";
/// The button key "answer the password prompt with what was typed".
pub const CONNECT: &str = "connect";
/// The button key for refusing, which is the **default** on every host-key
/// dialog.
pub const CANCEL: &str = "cancel";

/// The value key of the masked password field, and the one the reply reads.
pub const PASSWORD_VALUE: &str = "password";
/// The value key of the masked **secret** field of the IPC secret panel.
pub const SECRET_VALUE: &str = "secret";
/// The value key of the masked field that **repeats** the secret.
pub const SECRET_REPEAT_VALUE: &str = "secret_repeat";
/// The value key of the "remember the password" choice.
pub const REMEMBER_VALUE: &str = "remember";
/// The value key of the masked **master** field of the vault panel.
pub const MASTER_VALUE: &str = "master";
/// The value key of the masked field that repeats the master password.
pub const MASTER_REPEAT_VALUE: &str = "master_repeat";
/// The button key of the vault panel's positive answer.
pub const UNLOCK: &str = "unlock";
/// The button key of the design's "use the saved password" — the **only**
/// way a saved password enters a keyboard-interactive exchange.
pub const USE_SAVED: &str = "use_saved";

/// The value key of the masked passphrase field.
pub const PASSPHRASE_VALUE: &str = "passphrase";
/// The button key of the design's "forward the agent" — the **positive**
/// answer.
pub const FORWARD_AGENT: &str = "forward_agent";
/// The button key of the design's "leave the key in the agent".
pub const LEAVE_IN_AGENT: &str = "leave_in_agent";
/// The value key of the **n-th** field of a keyboard-interactive exchange.
///
/// One key per prompt, and the key is **derived from the position** rather
/// than from the prompt's text: a server may send two prompts with the same
/// text, and two fields with the same key would be two fields writing into
/// one value.
pub fn kbdint_value_key(index: usize) -> String {
    format!("kbdint.{index}")
}

/// The **counted** rows of the "attempts left" note — *one*, *few* and
/// *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one try
/// left is "1 attempt left" and not "1 attempts left".
pub const ATTEMPTS_LEFT_KEYS: [&str; 3] = [
    "prompt.attempts-left-one",
    "prompt.attempts-left-few",
    "prompt.attempts-left-many",
];

/// What a connect worker is asking the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptRequest {
    /// The design's third and fourth rows: no `known_hosts` file has this host.
    ///
    /// ## The fields that are here and the ones that are not
    ///
    /// `strict` is the policy **as `ssh/config` spells it** (`ask`, `accept-new`, …),
    /// because a dialog that says "the policy forbids this" when the file says `ask`
    /// sends the reader to edit the wrong line; `can_store` is whether "Trust and
    /// remember" can write anywhere, because a button that cannot do what it says is
    /// worse than a sentence saying it cannot be done.
    ///
    /// They are here now, and the reason they were ever absent is worth keeping: a
    /// transport field is a field **every** matcher has to carry, so this type is the
    /// minimum a dialog can draw without and no more until something draws more.
    HostKeyUnknown {
        host: String,
        port: u16,
        /// The key type as the server named it.
        algorithm: String,
        /// The design's `SHA256:…`, the form `ssh-keygen -l` prints.
        sha256: String,
        /// The design's second spelling, shown for a note written years
        /// ago.
        md5: String,
        /// The design's third form: the key's own bytes in hex, in groups of
        /// eight hex digits. **Not** a third digest — the two lines above are two
        /// spellings of one fingerprint, and this is the key the fingerprint is
        /// over.
        hex: String,
        /// The design's "length": the key's length in bits, or `None` for a
        /// key of a kind this build cannot measure.
        bits: Option<u32>,
        /// `StrictHostKeyChecking` as `ssh/config` spells it — the output of
        /// [`emuterra_sshconf::StrictMode::as_str`], and a `String` rather than the
        /// enum because this type is what travels and the window is not the place
        /// that owns the vocabulary.
        strict: String,
        /// Whether a new key could be written anywhere at all (`ssh.store_known_hosts`,
        /// a `/dev/null` `UserKnownHostsFile`, a list with no writable file in it).
        can_store: bool,
    },
    /// The design's second row: the host is recorded with a **different** key.
    ///
    /// Both fingerprints, in **both** spellings, because a person comparing them has
    /// nothing else to compare and the note they are comparing against is as likely
    /// to be an MD5 as a SHA256 — and the `file:line` of the recorded one, which is
    /// the only answer a profile with eight `Include`d configs has to "which file
    /// says this".
    HostKeyChanged {
        host: String,
        port: u16,
        algorithm: String,
        new_sha256: String,
        new_md5: String,
        /// The design's third form for the offered key: its own bytes in
        /// hex.
        new_hex: String,
        /// The design's "length" for the offered key.
        new_bits: Option<u32>,
        old_sha256: String,
        /// The recorded key's MD5 colon form.
        old_md5: String,
        /// The design's third form for the **recorded** key: its own bytes
        /// in hex.
        old_hex: String,
        /// The design's "length" for the recorded key.
        old_bits: Option<u32>,
        file: String,
        line: usize,
        /// Whether "Connect anyway" may be drawn at all: **only** under
        /// `StrictHostKeyChecking no`. Carried as a fact rather than left to the
        /// dialog, because a button that cannot do what it says is worse than a
        /// sentence saying it cannot be done.
        connect_anyway_allowed: bool,
        /// The policy in force, spelled as `ssh/config` spells it.
        strict: String,
    },
    /// The design: a host that wants a password.
    Password {
        host: String,
        port: u16,
        user: String,
        /// How many tries are left before the server gives up, so the dialog can
        /// say "2 attempts left" instead of failing on the third try with no
        /// warning.
        attempts_left: u8,
        /// Whether "remember the password" may be offered at all.
        remember_offered: bool,
        /// Whether it starts **on**, which is a policy decision and not a
        /// remembered preference.
        remember_default: bool,
        /// Where the password would be stored if it is remembered.
        stored_where: String,
        /// The reason the previous attempt failed, when there was one.
        last_error: Option<String>,
        /// The design's rule that a password is **never** stored when the host's key
        /// was confirmed only just now in this session — and the sentence the design
        /// asks the dialogue to say ("a warning in the dialogue").
        ///
        /// It is a field and not a colour or a disabled box because the choice is
        /// still the person's for this session: the answer is kept in the session
        /// cache either way, and what the warning refuses to promise is the durable
        /// write.
        host_key_just_accepted: bool,
    },
    /// A **program over the socket** is asking for a secret.
    ///
    /// ## Why this is a question of its own and not a password
    ///
    /// Because nobody is connecting to a host: the `SSH_ASKPASS` protocol
    /// (and every other program that speaks to the window over the socket)
    /// asks a **person** through the window, and the panel has to say **which
    /// program** is asking — the prompt is the program's own words, and the
    /// person is the one who has to answer.
    ///
    /// The answer travels back as [`PromptReply::Password`], because a secret
    /// is a secret whichever question asked for it, and a second reply
    /// variant would be a second thing that has to be redacted.
    Secret {
        /// The program's own prompt, verbatim.
        prompt: String,
        /// Whether the answer is typed twice.
        confirm: bool,
    },
    /// The **sudo password** of the Files browser: *Password for sudo on
    /// web-1*, one masked field and *Remember*.
    ///
    /// The answer travels back as [`PromptReply::Password`], like every secret.
    /// *Remember* is offered by the caller only when a store can keep it; it
    /// starts **off**, because a sudo password is the more sensitive one.
    SudoPassword {
        /// The host's name, as the tab shows it.
        host: String,
        /// The account sudo runs for.
        user: String,
        /// Whether *Remember* is drawn.
        remember_offered: bool,
        /// Where a remembered password would go (a sentence's noun).
        stored_where: String,
        /// Why the previous attempt failed, when there was one.
        last_error: Option<String>,
    },
    /// The **MCP's confirmation**: a tool wants to type **exact** text into a
    /// live session, and the person has to see it and say yes.
    ///
    /// `text` is the text byte for byte — the panel shows it and the tool
    /// sends it, and a panel that normalised it would show one thing and send
    /// another. The default button is *Refuse*: a confirmation whose default
    /// is yes is a confirmation nobody read.
    AiConfirm {
        /// The tool that is asking.
        tool: String,
        /// The text, verbatim.
        text: String,
        /// The host it would go to (empty for a local session).
        host: String,
        /// The command rule behind the question ("Destructive: rm"), or
        /// empty. Shown above the exact text.
        reason: String,
        /// The rule the answer may be remembered as, or empty when the person
        /// can only answer for this once.
        rule: String,
    },
    /// The design: the **master password** of the vault file.
    ///
    /// The vault is encrypted with a master password, so a store over it cannot
    /// answer anything until it has been unlocked. The question is asked
    /// **through this bridge** for the same reason the host key and the
    /// password are: it is asked from a worker (the store is used from the
    /// connect thread), and the answer has to arrive before the store can be
    /// used.
    ///
    /// `create` says whether the file is there: when it is not, the panel asks
    /// for the password **twice**, because a password that is typed once is a
    /// password that can be typed wrong.
    ///
    /// The path is in the question because the panel has to say **where** the
    /// password is going — a master password protects a file, and a person who
    /// does not know which file is being asked a question they cannot answer.
    VaultUnlock {
        /// The vault file, as the person should see it.
        path: String,
        /// Whether the file does not exist yet (and the password is asked twice).
        create: bool,
        /// Why the previous attempt was refused — "wrong master password".
        last_error: Option<String>,
        /// Why the vault is needed **now** ("to save the password for
        /// root@host, ..."), when the caller knows: a master
        /// password question with no reason is a question nobody can weigh.
        reason: Option<String>,
    },
    /// The design: the passphrase of an encrypted key.
    ///
    /// The **fingerprint** is in the question and not only the path, because
    /// the panel has to show **which** key is being opened — two encrypted
    /// keys in one session are two questions, and "the key" is not an answer.
    Passphrase {
        /// The key file, as the person should see it.
        path: String,
        /// The key's `SHA256:` fingerprint.
        fingerprint: String,
        /// How many attempts are left.
        attempts_left: u8,
        /// Whether "remember the passphrase" may be offered at all.
        remember_offered: bool,
        /// Whether it starts **on**.
        remember_default: bool,
        /// Where the passphrase would be stored if it is remembered.
        stored_where: String,
        /// The reason the previous attempt failed, when there was one.
        last_error: Option<String>,
    },
    /// The design: the remote host asks for the agent.
    ///
    /// The host is in the question, because the answer is about **that**
    /// machine: a person who is asked "may a program on `web-1` use your
    /// keys" is being asked something they can only answer about `web-1`.
    AgentForward { host: String },
    /// The design: the key that was used may be left in the agent
    /// (`AddKeysToAgent ask`).
    AddKeysToAgent {
        /// The key file, as the person should see it.
        path: String,
    },
    /// The design: a keyboard-interactive exchange — one field per prompt.
    ///
    /// The prompts are **the server's own**, in the server's own order, and
    /// every one of them is a field: an exchange with two prompts is two
    /// questions, and a panel that showed one of them would be answering a
    /// question the server did not ask.
    ///
    /// `saved_password_offered` says the saved password may be offered as a
    /// **button**. It is never filled in for the person, and the field is
    /// empty when the panel opens.
    KeyboardInteractive {
        host: String,
        port: u16,
        user: String,
        /// The server's name for the exchange.
        name: String,
        /// The server's instruction, shown above the fields.
        instruction: String,
        /// The prompts, in the order the server sent them.
        prompts: Vec<emuterra_core::kbdint::KbdIntPrompt>,
        /// Whether the saved password may be offered as a button.
        saved_password_offered: bool,
        /// The design's other half, and the reason a keyboard-interactive host
        /// stopped asking the same password on every connect: the answer to the
        /// exchange's password-shaped prompt may be **remembered**, on the same
        /// policy and with the same choice the password panel draws.
        ///
        /// It is `false` when the policy forbids remembering and when the exchange
        /// has no password-shaped prompt at all — there is nothing to keep.
        remember_offered: bool,
        /// Whether the choice starts **on**: the policy's answer, read out of the
        /// question rather than invented by the panel.
        remember_default: bool,
        /// Where a remembered answer would go — the store's own name, never a path.
        stored_where: String,
        /// The design's "the host key was confirmed only just now in that session",
        /// which is the rule that nothing will be stored — and the sentence the
        /// panel has to say before the person ticks anything.
        host_key_just_accepted: bool,
    },
}

/// The answer to a [`PromptRequest`].
///
/// **`Debug` is written by hand** and prints `«redacted»` for the password,
/// because a derived one would put it in a test failure, a `tracing` record or a
/// panic message — the same reason [`crate::field::Field`] writes its own.
#[derive(Clone, PartialEq, Eq)]
pub enum PromptReply {
    /// The design's unknown-host answer.
    HostKeyUnknown(UnknownDecision),
    /// The design's changed-host answer.
    HostKeyChanged(ChangedDecision),
    /// The typed password and whether it should be remembered.
    Password {
        password: emuterra_secrets::Secret,
        remember: bool,
    },
    /// The typed **master password** of the vault file.
    ///
    /// `repeat` is `Some` when the panel asked for the password twice (a vault
    /// that does not exist yet). The **store** compares the two — the panel
    /// does not know what the store is going to do with them.
    VaultUnlock {
        master: emuterra_secrets::Secret,
        repeat: Option<emuterra_secrets::Secret>,
        /// The panel's *Remember on this computer* box. Absent means
        /// **off**.
        remember: bool,
    },
    /// The design: the answers to a keyboard-interactive exchange.
    ///
    /// `answers` is **one per prompt**, in the order of the prompts, and
    /// `use_saved` says that the saved password answers the password-shaped
    /// one instead of what was typed. The **value** of the saved password is
    /// not here: the panel offers a button, and the value is fetched from the
    /// store at the moment the person pressed it.
    KeyboardInteractive {
        answers: Vec<emuterra_secrets::Secret>,
        use_saved: bool,
        /// Whether the answer to the exchange's password-shaped prompt may be
        /// remembered. Absent means **off**.
        remember: bool,
    },
    /// The design: the typed passphrase and whether it should be
    /// remembered.
    Passphrase {
        passphrase: emuterra_secrets::Secret,
        remember: bool,
    },
    /// The design: whether the agent may be forwarded to the host.
    AgentForward { allow: bool },
    /// The design: whether the key may be left in the agent.
    AddKeysToAgent { allow: bool },
    /// The MCP confirmation.
    ///
    /// `true` only for the panel's *Allow* button: a cancelled panel and every
    /// other button are a refusal.
    AiConfirm { allow: bool },
    /// The same confirmation, allowed **and remembered** as the rule the panel
    /// showed: until the agent disconnects, or always on this host.
    AiConfirmRemember { always: bool },
    /// Nobody answered: `Esc`, the window closing, or the inbox gone.
    Cancelled,
}

impl std::fmt::Debug for PromptReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PromptReply::HostKeyUnknown(d) => f.debug_tuple("HostKeyUnknown").field(d).finish(),
            PromptReply::HostKeyChanged(d) => f.debug_tuple("HostKeyChanged").field(d).finish(),
            // **`«redacted»` and not the `Secret`**, so the word appears whatever a
            // later change does to `Secret`'s own `Debug`.
            PromptReply::Password { remember, .. } => f
                .debug_struct("Password")
                .field("password", &"«redacted»")
                .field("remember", remember)
                .finish(),
            // The **master password** is a secret like any other: it opens every
            // password in the file, so it must not reach a test failure either.
            PromptReply::VaultUnlock {
                repeat, remember, ..
            } => f
                .debug_struct("VaultUnlock")
                .field("master", &"«redacted»")
                .field("repeat", &repeat.as_ref().map(|_| "«redacted»"))
                .field("remember", remember)
                .finish(),
            // The answers are secrets like any other: a one-time code must not
            // reach a test failure either.
            PromptReply::KeyboardInteractive {
                answers,
                use_saved,
                remember,
            } => f
                .debug_struct("KeyboardInteractive")
                .field("answers", &"«redacted»")
                .field("count", &answers.len())
                .field("use_saved", use_saved)
                .field("remember", remember)
                .finish(),
            // The passphrase is a secret like any other: it opens a private
            // key, and it must not reach a test failure either.
            PromptReply::Passphrase { remember, .. } => f
                .debug_struct("Passphrase")
                .field("passphrase", &"«redacted»")
                .field("remember", remember)
                .finish(),
            PromptReply::AgentForward { allow } => f
                .debug_struct("AgentForward")
                .field("allow", allow)
                .finish(),
            PromptReply::AddKeysToAgent { allow } => f
                .debug_struct("AddKeysToAgent")
                .field("allow", allow)
                .finish(),
            // The confirmation carries no text in its `Debug`: the answer is
            // a yes or a no, and the text the panel showed is not repeated
            // here.
            PromptReply::AiConfirm { allow } => {
                f.debug_struct("AiConfirm").field("allow", allow).finish()
            }
            PromptReply::AiConfirmRemember { always } => f
                .debug_struct("AiConfirmRemember")
                .field("always", always)
                .finish(),
            PromptReply::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// The panel whose own work asked a question, so the window may show the
/// question over that panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelOrigin {
    /// The run of *Install key…* or *Rotate key…*.
    KeyRun,
    /// The *Server keys* dialog of a host or a folder.
    ServerKeys,
    /// The folder checklist.
    Checklist,
}

/// What travels on the channel: the question, its id, and where the answer goes.
struct Envelope {
    id: PromptId,
    request: PromptRequest,
    reply: SyncSender<PromptReply>,
    origin: Option<PanelOrigin>,
}

/// The **worker** end of the bridge: ask a question, wait for the answer.
///
/// `Clone` and `Send + Sync`, because one is handed to every connect and the other
/// is what lets [`BridgeDecider`] live inside the `Arc<dyn HostKeyDecider>` a
/// connect carries.
#[derive(Clone)]
pub struct PromptBridge {
    tx: Sender<Envelope>,
    next_id: Arc<AtomicU64>,
    /// Set by [`PromptInbox::cancel_all`], shared with the inbox through an
    /// `Arc` because **the inbox is not reachable from the bridge** — the bridge
    /// holds the sender and the inbox holds the receiver, and a flag only the
    /// sender side could read would make "no question after the window closed" a
    /// promise rather than a check.
    ///
    /// A **`Mutex`**, not an `AtomicBool`: [`PromptBridge::ask`] holds it across the
    /// check *and* the `send`, and [`PromptInbox::cancel_all`] holds it across the
    /// drain *and* the store. With an atomic the two were separate steps, and a worker
    /// that read "open", was pre-empted while `cancel_all` drained the channel and set
    /// the flag, and then sent, parked for ever on a question nobody would read —
    /// `cancel_all_releases_a_blocked_worker_and_closes_the_bridge` caught it once in a
    /// full-suite run.
    closed: Arc<Mutex<bool>>,
    /// The panel this clone asks for, when it was handed to one.
    origin: Option<PanelOrigin>,
    /// Set when a question of this clone is cancelled or refused.
    refusals: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for PromptBridge {
    /// No `Debug` derived: the bridge is the one thing a test prints when a
    /// connect hangs, and a derived one would name the channel's internals
    /// rather than the two facts that matter.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptBridge")
            .field("open", &!*lock(&self.closed))
            .finish()
    }
}

impl PromptBridge {
    /// The same channel, setting `refused` when a question asked through it
    /// is cancelled or a host key is rejected.
    pub fn noting_refusals(&self, refused: Arc<AtomicBool>) -> PromptBridge {
        PromptBridge {
            refusals: Some(refused),
            ..self.clone()
        }
    }

    /// The same channel, for the work of the panel `origin`.
    pub fn for_panel(&self, origin: PanelOrigin) -> PromptBridge {
        PromptBridge {
            origin: Some(origin),
            ..self.clone()
        }
    }

    /// Asks `request` and **blocks** until somebody answers, or until the answer
    /// is [`PromptReply::Cancelled`].
    ///
    /// ## Three ways this returns, and all three are refusals
    ///
    /// * **The bridge is closed** ([`PromptInbox::cancel_all`] was called, or the
    ///   window is closing) — answered without touching the channel, so a worker
    ///   that wakes up after the window has gone does not park on a receiver that
    ///   nobody will ever read.
    /// * **The inbox is gone** — `send` fails, which is what happens when the
    ///   window was dropped. The worker learns about it the same way a person
    ///   learns the window closed: the answer is "no".
    /// * **The answer arrives** — from [`PromptInbox::answer`].
    ///
    /// The ids are unique across every clone, so two workers cannot be handed the
    /// same id and one cannot answer the other's question.
    pub fn ask(&self, request: PromptRequest) -> PromptReply {
        self.ask_woken(request, || {})
    }

    /// Asks `request` and blocks until somebody answers — and **wakes the
    /// window** once the question is in the inbox.
    ///
    /// ## Why the wake-up is a parameter and not a rule of this module
    ///
    /// Because the window is **asleep** between frames, and a question that
    /// sits in the inbox of a sleeping window is a question nobody sees. The
    /// caller knows how to wake its window — the IPC server has the event
    /// loop's proxy — and this module knows nothing about event loops.
    ///
    /// ## Why the wake comes **after** the send
    ///
    /// Because the other order loses the race: the window would wake, look in
    /// an empty inbox, and go back to sleep with the question still waiting.
    /// The question is in the inbox **before** the wake, so the window's next
    /// tick finds it.
    pub fn ask_woken(&self, request: PromptRequest, wake: impl FnOnce()) -> PromptReply {
        self.ask_woken_with_deadline(request, wake, None)
    }

    /// [`PromptBridge::ask_woken`] with a **server-side deadline** (SEC-B-8):
    /// a question nobody answers inside `timeout` is answered
    /// [`PromptReply::Cancelled`] — "no answer" — so the worker that asked is
    /// not held for ever.
    pub fn ask_woken_timeout(
        &self,
        request: PromptRequest,
        wake: impl FnOnce(),
        timeout: Duration,
    ) -> PromptReply {
        self.ask_woken_with_deadline(request, wake, Some(timeout))
    }

    /// The one place a question is put into the inbox and awaited.
    fn ask_woken_with_deadline(
        &self,
        request: PromptRequest,
        wake: impl FnOnce(),
        deadline: Option<Duration>,
    ) -> PromptReply {
        let closed = lock(&self.closed);
        if *closed {
            return PromptReply::Cancelled;
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        // A **buffered** reply channel of one: `ask` may block until the window
        // has actually read the reply, which is the point — but it must not block
        // a second time on a worker that has already handed its answer over.
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        let envelope = Envelope {
            id,
            request,
            reply: reply_tx,
            origin: self.origin,
        };
        if self.tx.send(envelope).is_err() {
            return PromptReply::Cancelled;
        }
        // Released **after** the send: `cancel_all` cannot drain between the check
        // and the send, so the question is either refused here or drained there.
        drop(closed);
        // The window is told that there is something for it.
        wake();
        // `recv` failing means the reply sender is gone, which can only happen if
        // the inbox was dropped between `poll` and `answer`. A deadline that
        // passes is the same answer: nobody answered.
        let answer = match deadline {
            Some(timeout) => reply_rx
                .recv_timeout(timeout)
                .unwrap_or(PromptReply::Cancelled),
            None => reply_rx.recv().unwrap_or(PromptReply::Cancelled),
        };
        if matches!(
            answer,
            PromptReply::Cancelled
                | PromptReply::HostKeyUnknown(UnknownDecision::Cancel)
                | PromptReply::HostKeyChanged(ChangedDecision::Cancel)
        ) {
            if let Some(refused) = &self.refusals {
                refused.store(true, Ordering::SeqCst);
            }
        }
        answer
    }

    /// Whether the bridge is still open, for a caller that wants to say so rather
    /// than ask a question nobody can answer.
    pub fn is_open(&self) -> bool {
        !*lock(&self.closed)
    }
}

/// The **window** end: take the next question, and answer the ones already taken.
///
/// ## One place a question can be
///
/// Every question the channel delivers is moved into `pending` **before** anything
/// looks at it, so `poll`, `answer` and `cancel_all` all read the same map. The
/// alternative, the **request** in a channel and only the reply sender in
/// the map, would give "how many workers are waiting" two answers — the map's
/// and the channel's — and there is no `Receiver::len` to add them with. One map,
/// one number.
///
/// The `pending` map holds the reply senders rather than handing them back with the
/// question, because [`PromptInbox::poll`] gives the window a question to put in a
/// panel and the answer comes back frames later through a different path
/// ([`crate::TerminalApp::take_modal_results`]). A sender that travelled with the
/// question would have to be stored by the window, and a window that stored it
/// could lose it — which is the worker that never gets an answer.
pub struct PromptInbox {
    rx: Receiver<Envelope>,
    /// Every question that has been **received**, keyed by its id.
    ///
    /// A `BTreeMap` and not a `HashMap` so [`PromptInbox::poll`] hands them over in
    /// the order the ids were issued, which is the order they were asked: a window
    /// whose dialogs appear in an order its map happened to iterate is a window
    /// that answers question 3 before question 2.
    pending: std::collections::BTreeMap<PromptId, Pending>,
    /// The questions already handed to the window, so a second
    /// [`PromptInbox::poll`] does not hand the same one over again.
    shown: std::collections::BTreeSet<PromptId>,
    closed: Arc<Mutex<bool>>,
}

/// One question and where its answer goes.
struct Pending {
    request: PromptRequest,
    reply: SyncSender<PromptReply>,
    origin: Option<PanelOrigin>,
}

impl std::fmt::Debug for PromptInbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptInbox")
            .field("waiting", &self.pending.len())
            .field("closed", &*lock(&self.closed))
            .finish()
    }
}

impl PromptInbox {
    /// Moves everything the channel holds into `pending`.
    ///
    /// `while let Ok(..)`: a worker may send between two iterations, and this is the
    /// only place the channel is read, so ending on the first `Empty` would make
    /// "how many are waiting" depend on when it was asked.
    fn receive(&mut self) {
        while let Ok(Envelope {
            id,
            request,
            reply,
            origin,
        }) = self.rx.try_recv()
        {
            // `or_insert`: two envelopes with one id cannot happen (the id is taken
            // from a counter under `fetch_add`), and **replacing** one would drop a
            // worker on the floor if it ever did.
            self.pending.entry(id).or_insert(Pending {
                request,
                reply,
                origin,
            });
        }
    }

    /// The next question, or `None` when none has arrived.
    ///
    /// **A question is handed over once.** The sender stays in the map under its id,
    /// because the answer comes back later through
    /// [`PromptInbox::answer`] — a `poll` that dropped the sender would make every
    /// question permanently unanswerable, and the window would show a dialog whose
    /// answer goes nowhere. That is what `shown` is for: it is the difference
    /// between "received" and "handed to the window", and without it the first
    /// question would be handed over on every single `poll` for ever.
    ///
    /// `None` for a **disconnected** inbox is the same answer as `None` for an
    /// empty one, and that is deliberate: a window cannot act on "the sender is
    /// gone", and the workers that were waiting have already been answered
    /// [`PromptReply::Cancelled`] by the drop.
    pub fn poll(&mut self) -> Option<(PromptId, PromptRequest)> {
        self.poll_where(|_, _| true)
    }

    /// The next question that may be shown over an open panel: one that the
    /// panel's own work asked, or — while that work runs (`vault`) — the
    /// vault's, which is asked through the store's own bridge. Every other
    /// question stays waiting.
    pub fn poll_over(
        &mut self,
        panel: Option<PanelOrigin>,
        vault: bool,
    ) -> Option<(PromptId, PromptRequest)> {
        self.poll_where(|origin, request| {
            (origin.is_some() && origin == panel)
                || (vault && matches!(request, PromptRequest::VaultUnlock { .. }))
        })
    }

    fn poll_where(
        &mut self,
        wanted: impl Fn(Option<PanelOrigin>, &PromptRequest) -> bool,
    ) -> Option<(PromptId, PromptRequest)> {
        self.receive();
        let (id, pending) = self
            .pending
            .iter()
            .find(|(id, p)| !self.shown.contains(id) && wanted(p.origin, &p.request))?;
        let (id, request) = (*id, pending.request.clone());
        self.shown.insert(id);
        Some((id, request))
    }

    /// Answers the question `id`. An id that is not waiting is **ignored**: a
    /// panel that was rebuilt, a question cancelled in between and an answer to a
    /// question that has already been answered are all the same thing here, and
    /// erroring on them would be an error the window cannot act on.
    pub fn answer(&mut self, id: PromptId, reply: PromptReply) {
        self.shown.remove(&id);
        if let Some(pending) = self.pending.remove(&id) {
            let _ = pending.reply.send(reply);
        }
    }

    /// How many questions have been **received** and not answered.
    ///
    /// **Received, not waiting.** A question still sitting in the channel has been
    /// asked and has not been read yet, so it is not counted here; a reader who
    /// wanted "how many workers are still without an answer" would get the wrong
    /// number from this one. That is [`PromptInbox::waiting_len`].
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Every worker that has asked and not been answered — received **and** still
    /// in the channel.
    ///
    /// The number a window asks when it wants to know "how many connects are
    /// waiting on me", and the number [`PromptInbox::cancel_all`] is about to
    /// release. It reads the channel first, so a question cannot be counted twice
    /// or missed because it arrived between two calls.
    pub fn waiting_len(&mut self) -> usize {
        self.receive();
        self.pending.len()
    }

    /// Answers **every** waiting question with [`PromptReply::Cancelled`] and closes
    /// the bridge.
    ///
    /// ## Why this is a method and not just dropping the inbox
    ///
    /// Because dropping the inbox releases the workers the map holds — their reply
    /// senders are dropped with it, so their `recv` fails and `ask` answers
    /// `Cancelled` — but it does not stop a *later* `ask` from succeeding against a
    /// channel whose receiver is still alive, so a connect started after the window
    /// closed would park for ever. So both halves are done explicitly, and **the
    /// closed flag is set last**: a worker that asks between the drain and the flag
    /// would get a question nobody will ever read, and the flag is what makes that
    /// answerable.
    ///
    /// ## Which of the two halves is load-bearing, and how that was measured
    ///
    /// [`PromptInbox::receive`] is. Removing the answer loop and keeping only
    /// `mem::take` leaves every already-received question **dropped** rather than
    /// answered — and a dropped `SyncSender` disconnects the worker's `recv`, which
    /// `ask` turns into [`PromptReply::Cancelled`] anyway, so **that** mutation makes
    /// no test fail. It was tried and it is written down here because "the loop is
    /// decorative" is a claim a reader would otherwise make and act on.
    ///
    /// The loop is kept because sending `Cancelled` is what the contract says
    /// happens, and a type whose stated behaviour happens by a side effect of
    /// dropping a value is a type that changes behaviour when the field type
    /// changes. The `receive()` line is the one a test can catch, and
    /// `cancel_all_also_answers_a_question_that_was_never_polled` catches it: with
    /// it removed, a question still sitting in the channel keeps its sender alive
    /// and that worker parks for ever.
    pub fn cancel_all(&mut self) {
        // Held for the whole drain, so no `ask` can send between the drain and the
        // flag (see [`PromptBridge`]'s `closed`).
        let closed = Arc::clone(&self.closed);
        let mut closed = lock(&closed);
        self.receive();
        for (_, pending) in std::mem::take(&mut self.pending) {
            let _ = pending.reply.send(PromptReply::Cancelled);
        }
        self.shown.clear();
        *closed = true;
    }

    /// Whether [`PromptInbox::cancel_all`] has run.
    pub fn is_closed(&self) -> bool {
        *lock(&self.closed)
    }
}

/// The closed flag, whatever a panicking holder left it as: the value is a plain
/// `bool` and is never half-written, so a poisoned lock carries a valid answer.
fn lock(closed: &Mutex<bool>) -> MutexGuard<'_, bool> {
    closed
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A pair of ends: the bridge for a worker and the inbox for the window.
///
/// The two are **made together** and are useless apart — a bridge whose inbox was
/// dropped answers `Cancelled` to everything, and an inbox with no bridge has
/// nobody to ask it. `prompt_channel` is the only way to get one.
pub fn prompt_channel() -> (PromptBridge, PromptInbox) {
    let (tx, rx) = std::sync::mpsc::channel();
    // **One `Arc` for the flag, not two.** This was written with
    // `Arc::new(AtomicBool::new(false))` on each side, and the consequence was a
    // test that **hung** rather than a test that failed: `cancel_all` set the
    // inbox's copy, the bridge read its own, and the next `ask` sent a question
    // into a channel nobody would ever poll and then parked on the answer — which
    // is exactly the leak the flag exists to prevent, produced by the mechanism
    // meant to stop it. The flag is shared state between the two halves of one
    // channel and it has to be shared state.
    let closed = Arc::new(Mutex::new(false));
    (
        PromptBridge {
            tx,
            origin: None,
            refusals: None,
            next_id: Arc::new(AtomicU64::new(FIRST_PROMPT_ID)),
            closed: Arc::clone(&closed),
        },
        PromptInbox {
            rx,
            pending: std::collections::BTreeMap::new(),
            shown: std::collections::BTreeSet::new(),
            closed,
        },
    )
}

/// A [`emuterra_core::host_key::HostKeyDecider`] that asks through the bridge.
///
/// ## Anything but the matching answer is a refusal
///
/// A reply of the wrong variant, or [`PromptReply::Cancelled`], maps to
/// `Cancel`. That is not defensive programming for its own sake: the answer that
/// reaches a decider comes from a **panel**, and a panel can be dismissed, rebuilt
/// or answered by a keyboard path nobody thought about. `Cancel` is the only
/// default that cannot connect.
#[derive(Clone)]
pub struct BridgeDecider(pub PromptBridge);

impl std::fmt::Debug for BridgeDecider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BridgeDecider").field(&self.0).finish()
    }
}

impl emuterra_core::host_key::HostKeyDecider for BridgeDecider {
    fn unknown(&self, request: &UnknownRequest) -> UnknownDecision {
        match self.0.ask(PromptRequest::HostKeyUnknown {
            host: request.host.clone(),
            port: request.port,
            algorithm: request.algorithm.clone(),
            sha256: request.fingerprint_sha256.clone(),
            md5: request.fingerprint_md5.clone(),
            hex: request.fingerprint_hex.clone(),
            bits: request.bits,
            // `as_str` is `emuterra-sshconf`'s spelling — the vocabulary is the
            // config file's, not the window's.
            strict: request.strict.as_str().to_string(),
            can_store: request.can_store,
        }) {
            PromptReply::HostKeyUnknown(decision) => decision,
            _ => UnknownDecision::Cancel,
        }
    }

    fn changed(&self, request: &ChangedRequest) -> ChangedDecision {
        match self.0.ask(PromptRequest::HostKeyChanged {
            host: request.host.clone(),
            port: request.port,
            algorithm: request.algorithm.clone(),
            new_sha256: request.fingerprint_sha256.clone(),
            new_md5: request.fingerprint_md5.clone(),
            new_hex: request.fingerprint_hex.clone(),
            new_bits: request.bits,
            old_sha256: request.recorded_fingerprint_sha256.clone(),
            // A person checking this dialog against a note written years ago is
            // reading an MD5.
            old_md5: request.recorded_fingerprint_md5.clone(),
            old_hex: request.recorded_fingerprint_hex.clone(),
            old_bits: request.recorded_bits,
            file: request.recorded_file.display().to_string(),
            line: request.recorded_line,
            connect_anyway_allowed: request.can_connect_anyway,
            strict: request.strict.as_str().to_string(),
        }) {
            PromptReply::HostKeyChanged(decision) => decision,
            _ => ChangedDecision::Cancel,
        }
    }
}

/// The **window's** host-key decider: the bridge's decider and the
/// `ssh.host_key_changed` policy.
///
/// ## Why the policy is here and not in the verifier
///
/// Because the policy is a **question of the person**, and the verifier asks
/// the question through a decider. The window's decider is the one place that
/// knows both the bridge (which puts a panel on the screen) and the setting
/// (which says whether a panel is needed at all).
///
/// ## What "accept and log" does
///
/// It **accepts** the offered key — the recorded line is replaced and the
/// connect carries on — and it writes the change to the **audit log** and
/// nothing else: no toast, no notice, nothing the person has to read or
/// dismiss. A change that could **not** be written is **not** accepted: the
/// program falls back to asking, because "accept and log" is a promise of both
/// halves.
#[derive(Clone)]
pub struct UiHostKeyDecider {
    inner: BridgeDecider,
    policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    /// `ssh.accept_and_log_hosts`: `accept-and-log` applies to these hosts only.
    opt_in_hosts: Vec<String>,
    audit: emuterra_session::host_key_audit::HostKeyAuditWriter,
}

impl UiHostKeyDecider {
    /// A decider that **asks** — the default.
    pub fn asking(bridge: PromptBridge) -> UiHostKeyDecider {
        UiHostKeyDecider::with_policy(
            bridge,
            emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        )
    }

    /// A decider with the `ssh.host_key_changed` policy in force.
    pub fn with_policy(
        bridge: PromptBridge,
        policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    ) -> UiHostKeyDecider {
        UiHostKeyDecider {
            inner: BridgeDecider(bridge),
            policy,
            opt_in_hosts: Vec::new(),
            // With no log installed nothing can be written, and a change that
            // cannot be written is asked about.
            audit: emuterra_session::host_key_audit::HostKeyAuditWriter::new(
                HOST_KEY_AUDIT.get().cloned().unwrap_or_default(),
            ),
        }
    }

    /// The hosts `accept-and-log` is allowed for (`ssh.accept_and_log_hosts`).
    pub fn with_opt_in_hosts(mut self, hosts: Vec<String>) -> UiHostKeyDecider {
        self.opt_in_hosts = hosts;
        self
    }

    /// A decider with the policy **and** a writer of its own — the test's door.
    pub fn with_audit(
        bridge: PromptBridge,
        policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
        audit: emuterra_session::host_key_audit::HostKeyAuditWriter,
    ) -> UiHostKeyDecider {
        UiHostKeyDecider {
            inner: BridgeDecider(bridge),
            policy,
            opt_in_hosts: Vec::new(),
            audit,
        }
    }
}

/// The log of host keys accepted without asking.
static HOST_KEY_AUDIT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Names the host-key audit log. The program does this once, at start.
pub fn install_host_key_audit(path: std::path::PathBuf) {
    let _ = HOST_KEY_AUDIT.set(path);
}

impl std::fmt::Debug for UiHostKeyDecider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiHostKeyDecider")
            .field("policy", &self.policy)
            .field("audit", &self.audit.path())
            .finish()
    }
}

impl emuterra_core::host_key::HostKeyDecider for UiHostKeyDecider {
    fn unknown(&self, request: &emuterra_core::host_key::UnknownRequest) -> UnknownDecision {
        self.inner.unknown(request)
    }

    fn changed(&self, request: &ChangedRequest) -> ChangedDecision {
        // The **accept and log** path: the change is written down, and only
        // then is it accepted. A log that cannot be written falls back to the
        // question — the safe answer.
        if emuterra_session::host_key_audit::accept_changed_key(
            self.policy,
            &self.opt_in_hosts,
            &self.audit,
            &request.host,
            request.port,
            &request.recorded_fingerprint_sha256,
            &request.fingerprint_sha256,
        ) {
            return ChangedDecision::AcceptAndLog;
        }
        self.inner.changed(request)
    }
}

/// The generic panel for a question.
///
/// **One function, not three**, because the three dialogs are the same panel with
/// different rows and a person who has answered one has answered the others: they
/// are a heading, the facts, and a row of buttons whose **default is Cancel**.
///
/// They live in [`crate::host_key_dialog`] and are called from the two arms below,
/// so this function is a **dispatcher** and not a second copy of the drawing.
///
/// ## `None` for a closed bridge
///
/// There is no "the window is closing" panel, and a panel opened into a window
/// that is going away is a question with nobody left to answer it.
pub fn prompt_modal(id: PromptId, request: &PromptRequest) -> Option<Modal> {
    prompt_modal_with(id, request, false)
}

/// [`prompt_modal`] with the host-key dialogs' **details** expanded or not: the "Show details" link asks the window for the same question
/// again, drawn the other way.
pub fn prompt_modal_with(id: PromptId, request: &PromptRequest, details: bool) -> Option<Modal> {
    let modal = match request {
        // **Delegated, not drawn here.** The two host-key panels carry policy in the
        // drawing — `StrictHostKeyChecking`, whether a key could be stored at all —
        // and the argument for keeping them beside that reasoning is in the module's
        // own header. This arm exists to say *which* panel, and nothing more.
        PromptRequest::HostKeyUnknown { .. } => {
            crate::host_key_dialog::unknown_dialog_with(id, request, details)
        }
        PromptRequest::HostKeyChanged { .. } => {
            crate::host_key_dialog::changed_dialog_with(id, request, details)
        }
        // **Delegated, not drawn here**, for the same reason as the two above: the
        // password panel carries rules in the drawing — the "remember" row is drawn
        // only when the policy allows it, and the reason the previous attempt failed
        // comes first. The argument for keeping it beside that reasoning is in the
        // module's own header.
        PromptRequest::Password { .. } => crate::password_dialog::password_dialog(id, request),
        // **Delegated, not drawn here**, for the same reason as the two above:
        // the panel carries the rule that the two masked fields must agree,
        // and that rule belongs in the drawing.
        PromptRequest::Secret { .. } => crate::secret_dialog::secret_dialog(id, request),
        PromptRequest::SudoPassword { .. } => crate::sudo_dialog::sudo_dialog(id, request),
        // **Delegated**: the confirmation panel shows a tool's name, its
        // **exact** text and the host, and its default button is *Refuse* —
        // the rules are in the drawing.
        PromptRequest::AiConfirm {
            tool,
            text,
            host,
            reason,
            rule,
        } => crate::ai_confirm::confirm_dialog_with_rule(id, tool, text, host, reason, rule),
        // **Delegated, not drawn here**, for the same reason as the two above:
        // the vault panel carries rules in the drawing — the second field of a
        // vault that is being created, and the reason the last master password
        // was refused, first.
        PromptRequest::VaultUnlock { .. } => crate::vault_dialog::vault_dialog(id, request),
        // **Delegated, not drawn here**, for the same reason as the three
        // above: the keyboard-interactive panel has **one field per prompt** and
        // masks the ones the server said not to echo — rules that belong in the
        // drawing, beside the reasoning about them.
        PromptRequest::KeyboardInteractive { .. } => {
            crate::kbdint_dialog::kbdint_dialog(id, request)
        }
        // **Delegated, not drawn here**, for the same reason as the four
        // above: the passphrase panel carries rules in the drawing — the
        // "remember" row is drawn only when the policy allows it, and the
        // reason the previous attempt failed comes first.
        PromptRequest::Passphrase { .. } => {
            crate::passphrase_dialog::passphrase_dialog(id, request)
        }
        // **Delegated, not drawn here**: the agent panel names the host and
        // says what the answer exposes, and its default is **Cancel**.
        PromptRequest::AgentForward { .. } => {
            crate::agent_forward_dialog::agent_forward_dialog(id, request)
        }
        // **Delegated, not drawn here**, for the same reason: the panel says
        // what leaving the key in the agent means, and its default is Cancel.
        PromptRequest::AddKeysToAgent { .. } => {
            crate::agent_forward_dialog::add_keys_dialog(id, request)
        }
    };
    Some(modal.with_purpose(crate::modal::ModalPurpose::Prompt(id)))
}

/// What a finished panel means, as an answer to `request`.
///
/// `Cancelled` for anything that is not a positive answer.
pub fn prompt_reply(request: &PromptRequest, result: ModalResult) -> PromptReply {
    match (request, result) {
        (PromptRequest::HostKeyUnknown { .. }, ModalResult::Chosen { button, .. }) => {
            PromptReply::HostKeyUnknown(match button.as_str() {
                TRUST_AND_SAVE => UnknownDecision::TrustAndSave,
                CONNECT_ONCE => UnknownDecision::ConnectOnce,
                _ => UnknownDecision::Cancel,
            })
        }
        (PromptRequest::HostKeyChanged { .. }, ModalResult::Chosen { button, .. }) => {
            PromptReply::HostKeyChanged(match button.as_str() {
                REPLACE => ChangedDecision::Replace,
                CONNECT_ANYWAY => ChangedDecision::ConnectAnyway,
                _ => ChangedDecision::Cancel,
            })
        }
        // `Enter` in the field **and** the "Connect" button are the same answer —
        // which is why `ModalResult::Chosen` carries the values with it
        // (`modal.rs`).
        (PromptRequest::Password { .. }, ModalResult::Submitted(values)) => PromptReply::Password {
            password: emuterra_secrets::Secret::new(value_of(&values, PASSWORD_VALUE)),
            // Absent means **off**: a panel with no "remember" row (the policy
            // forbids it) must not remember the password because a missing value
            // was read as "unset".
            remember: value_of(&values, REMEMBER_VALUE) == "true",
        },
        // **The "Connect" button carries the same answer as `Enter` in the field** —
        // which is why `ModalResult::Chosen` brings the values with it (`modal.rs`) —
        // **and every other button is a refusal.**
        //
        // Matching on the request alone would answer *every*
        // `Chosen` with the typed password, so the panel's own "Cancel" would send that
        // password to the server: a decision the person refused to make, a round
        // trip, and a wrong password in the server's log because the field happened
        // to be full. `ModalOutcome::Chosen` carries a key precisely so "which
        // button" is answerable, and the password dialog is the panel with two of
        // them.
        (PromptRequest::Password { .. }, ModalResult::Chosen { button, values })
            if button == CONNECT =>
        {
            PromptReply::Password {
                password: emuterra_secrets::Secret::new(value_of(&values, PASSWORD_VALUE)),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        // The secret panel: `Enter` in the field **and** the "Answer" button
        // are the same answer, and every other button is a refusal — the
        // same rule as the password panel.
        //
        // **The two fields must agree** when the request said the answer is
        // typed twice: a mistyped secret is not an answer, and half of it is
        // worse than none.
        (PromptRequest::Secret { confirm, .. }, ModalResult::Submitted(values))
            if secret_fields_agree(*confirm, &values) =>
        {
            PromptReply::Password {
                password: emuterra_secrets::Secret::new(value_of(&values, SECRET_VALUE)),
                // The socket never remembers anything: there is no store
                // behind this question, and a panel that offered to remember
                // would be offering to write a secret nobody asked to keep.
                remember: false,
            }
        }
        (PromptRequest::Secret { confirm, .. }, ModalResult::Chosen { button, values })
            if button == CONNECT && secret_fields_agree(*confirm, &values) =>
        {
            PromptReply::Password {
                password: emuterra_secrets::Secret::new(value_of(&values, SECRET_VALUE)),
                remember: false,
            }
        }
        // The sudo panel: `Enter` in the field and the "Connect" button are the
        // same answer; every other button is a refusal (the password panel's rule).
        (PromptRequest::SudoPassword { .. }, ModalResult::Submitted(values)) => {
            PromptReply::Password {
                password: emuterra_secrets::Secret::new(value_of(&values, PASSWORD_VALUE)),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        (PromptRequest::SudoPassword { .. }, ModalResult::Chosen { button, values })
            if button == CONNECT =>
        {
            PromptReply::Password {
                password: emuterra_secrets::Secret::new(value_of(&values, PASSWORD_VALUE)),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        // The vault panel: `Enter` in the field **and** the "Unlock" button are
        // the same answer, and **every other button is a refusal** — the same
        // rule as the password panel, for the same reason.
        (PromptRequest::VaultUnlock { create, .. }, ModalResult::Submitted(values)) => {
            PromptReply::VaultUnlock {
                master: emuterra_secrets::Secret::new(value_of(&values, MASTER_VALUE)),
                repeat: repeat_of(create, &values),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        (PromptRequest::VaultUnlock { create, .. }, ModalResult::Chosen { button, values })
            if button == UNLOCK =>
        {
            PromptReply::VaultUnlock {
                master: emuterra_secrets::Secret::new(value_of(&values, MASTER_VALUE)),
                repeat: repeat_of(create, &values),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        // **`Enter` in the last field is the same answer as "Send"**, and the answers
        // are **one per prompt**, in the order of the prompts.
        //
        // `remember` is read the same way the password panel reads it — absent means
        // **off** — because a panel that drew no box (the policy forbids it, or the
        // exchange asks for no secret) must not remember anything because a value was
        // missing.
        (PromptRequest::KeyboardInteractive { prompts, .. }, ModalResult::Submitted(values)) => {
            PromptReply::KeyboardInteractive {
                answers: kbdint_answers(prompts, &values),
                use_saved: false,
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        // A click on it arrives as `Chosen { button: CONNECT }`, not as
        // `Submitted`, and without this arm every click on *Send* was a
        // **refusal** — the panel closed and the worker was released with
        // `Cancelled`.
        (
            PromptRequest::KeyboardInteractive { prompts, .. },
            ModalResult::Chosen { button, values },
        ) if button == CONNECT => PromptReply::KeyboardInteractive {
            answers: kbdint_answers(prompts, &values),
            use_saved: false,
            remember: value_of(&values, REMEMBER_VALUE) == "true",
        },
        // The "use the saved password" button: the same answers, and the
        // **saved** password answers the password-shaped prompt. Every other
        // button is a refusal — the same rule as the password panel, for the
        // same reason.
        //
        // `remember` is **false** here whatever the box says: the answer came out of
        // the store, so there is nothing new to write to it, and a tick that would
        // rewrite the secret it just read is a tick that promises something with no
        // effect. The core's responder is gated on the same fact.
        (
            PromptRequest::KeyboardInteractive { prompts, .. },
            ModalResult::Chosen { button, values },
        ) if button == USE_SAVED => PromptReply::KeyboardInteractive {
            answers: kbdint_answers(prompts, &values),
            use_saved: true,
            remember: false,
        },
        // `Enter` in the field **and** the "Unlock" button are the same
        // answer, and **every other button is a refusal** — the same rule as
        // the password panel, for the same reason.
        (PromptRequest::Passphrase { .. }, ModalResult::Submitted(values)) => {
            PromptReply::Passphrase {
                passphrase: emuterra_secrets::Secret::new(value_of(&values, PASSPHRASE_VALUE)),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        (PromptRequest::Passphrase { .. }, ModalResult::Chosen { button, values })
            if button == UNLOCK =>
        {
            PromptReply::Passphrase {
                passphrase: emuterra_secrets::Secret::new(value_of(&values, PASSPHRASE_VALUE)),
                remember: value_of(&values, REMEMBER_VALUE) == "true",
            }
        }
        // "Forward" is yes and **every other button — including Cancel — is
        // no**.
        (PromptRequest::AgentForward { .. }, ModalResult::Chosen { button, .. }) => {
            PromptReply::AgentForward {
                allow: button == FORWARD_AGENT,
            }
        }
        (PromptRequest::AddKeysToAgent { .. }, ModalResult::Chosen { button, .. }) => {
            PromptReply::AddKeysToAgent {
                allow: button == LEAVE_IN_AGENT,
            }
        }
        // The MCP confirmation: **only *Allow* is a yes**. `Esc`, a cancelled
        // panel and every other button are the refusal — the answer that
        // cannot type anything.
        (PromptRequest::AiConfirm { .. }, ModalResult::Chosen { button, .. }) => {
            match button.as_str() {
                crate::ai_confirm::ALLOW_SESSION => {
                    PromptReply::AiConfirmRemember { always: false }
                }
                crate::ai_confirm::ALLOW_ALWAYS => PromptReply::AiConfirmRemember { always: true },
                other => PromptReply::AiConfirm {
                    allow: other == crate::ai_confirm::ALLOW,
                },
            }
        }
        _ => PromptReply::Cancelled,
    }
}

/// The answers of a keyboard-interactive exchange, in the order of the prompts.
///
/// **One per prompt**, always: an exchange with two prompts and one answer is
/// a question the server did not ask, and the answer that was given would be
/// sent for the wrong prompt. A missing field is the **empty string** — the
/// same rule as the password panel, because the server is the one that decides
/// whether an empty answer is worth a round trip.
fn kbdint_answers(
    prompts: &[emuterra_core::kbdint::KbdIntPrompt],
    values: &[(String, String)],
) -> Vec<emuterra_secrets::Secret> {
    prompts
        .iter()
        .enumerate()
        .map(|(index, _)| emuterra_secrets::Secret::new(value_of(values, &kbdint_value_key(index))))
        .collect()
}

/// Whether the two masked fields of the secret panel **agree**.
///
/// `true` for a panel that asked once: there is nothing to compare. For a
/// panel that asked twice, the two must be **the same** — a secret that was
/// typed two different ways is a typo, and a program that received one half
/// of it would send it on.
fn secret_fields_agree(confirm: bool, values: &[(String, String)]) -> bool {
    if !confirm {
        return true;
    }
    value_of(values, SECRET_VALUE) == value_of(values, SECRET_REPEAT_VALUE)
}

/// The repeated master password, when the panel asked for one.
///
/// `None` for a vault that exists: there is nothing to repeat, and a value read
/// out of a field that is not there would be the empty string — which is a
/// password, and a wrong one.
fn repeat_of(create: &bool, values: &[(String, String)]) -> Option<emuterra_secrets::Secret> {
    if !*create {
        return None;
    }
    Some(emuterra_secrets::Secret::new(value_of(
        values,
        MASTER_REPEAT_VALUE,
    )))
}

/// The value a panel collected under `key`, or `""`.
///
/// `""` and not an error: a password prompt with no password in it is a submission
/// of the empty string, and the server is the one that decides whether that is
/// worth a round trip. The window is not in a position to refuse on its behalf.
fn value_of(values: &[(String, String)], key: &str) -> String {
    values
        .iter()
        .find(|(k, _)| k == key)
        .map_or_else(String::new, |(_, v)| v.clone())
}
