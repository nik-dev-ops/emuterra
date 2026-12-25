//! The design's password flow: the store is asked **first**, the person is asked only on a miss,
//! and what is remembered is a decision of the **policy**.
//!
//! ## Why this is in `emuterra-core` and not in the window
//!
//! Because the flow is **one rule** and the window and the command line have to obey it: the window asks a
//! person, the CLI will not, and a rule that lives in the window is a rule the CLI does not have.
//! `emuterra-core` is the GUI-free layer, it already holds the host-key decision, and the password
//! decision is its twin: both are "may this connection proceed, and what may be written down".
//!
//! | — | What | Where |
//! |---|---|---|
//! | 1 | authentication requires a password | `emuterra-sshcore`'s auth plan (`connect.rs` builds it from the resolution) |
//! | 2 | the store is asked first; a **hit** uses it without a prompt | [`KeyringPasswordSource::decide`] |
//! | 3 | a **miss** opens the dialogue | [`KeyringPasswordSource::ask`] → the [`PasswordAsker`] |
//! | 4 | the default state of the checkbox is *remember*, with a visible explanation | [`PasswordQuestion::remember_default`] and the dialog |
//! | 5 | declining keeps it for the session only | [`SessionCache`] |
//! | 6 | success → `secrets::set` | [`PasswordOutcome::connected`] |
//! | 7 | failure → "wrong password", the field remains, 3 attempts | the second [`PasswordAsker::ask`] and `last_error` |
//!
//! ## The three rules that are **not** transcriptions
//!
//! * **A second request means the previous password was wrong.** The source never
//!   re-provides a stored or a cached password after a failure: a server can refuse a
//!   correct password for other reasons (a full disk, a PAM delay), and re-sending the
//!   same wrong password three times helps nobody. The stored value is **not**
//!   deleted — the store is not the place that decides why the server refused — but it
//!   is dropped from the **session cache**, and the next question says "wrong
//!   password" and how many attempts are left.
//! * "We are not sure who the host is". The verifier knows that
//!   (`KnownHostsVerifier::accepted_new_key`) and the source is told through `key_just_accepted`.
//! * **A failure to save is a warning, not a failed connect.** The password was
//!   accepted by the server; the store being unavailable afterwards is a fact the
//!   person should hear about, and it is logged with the **key** and never with the
//!   value.
//!
//! ## The secret never leaves as anything but a `Secret`
//!
//! [`PasswordAnswer::Given`] carries a `emuterra_secrets::Secret`, whose `Debug` and
//! `Display` are `«redacted»`. This module's own `Debug` for the enum is written by
//! hand for the same reason [`crate::prompt::PromptReply`] writes its own: a derived
//! one would print the password into a test failure or a `tracing` record.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use emuterra_secrets::{
    Backend, BackendChoice, Portable, Secret, SecretKey, SecretStore, VaultUnlocker,
};
use emuterra_sshcore::{BoxFuture, Password, PasswordRequest, PasswordResponse, PasswordSource};

/// What the design's `ssh.password_policy` says, and what `ssh.save_passwords =
/// false` means.
///
/// `Never` is **not** a policy of its own in the settings: it is what the main switch
/// turns everything into, and it is spelled out here so that every caller has one
/// value to pass rather than two that have to be combined in the right order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordPolicy {
    /// Store it, and offer the choice **on** by default.
    Always,
    /// Offer the choice, **off** by default.
    Ask,
    /// Never offer it and never store it.
    Never,
}

impl PasswordPolicy {
    /// Whether the choice may be offered at all.
    pub fn offers_remember(self) -> bool {
        !matches!(self, Self::Never)
    }

    /// Whether the choice starts **on**.
    pub fn remembers_by_default(self) -> bool {
        matches!(self, Self::Always)
    }

    /// The policy a **mode string** names — `always`, `ask` or `never`.
    ///
    /// ## Why `None` and not a default
    ///
    /// Because two callers want two different answers from the same string: the
    /// **settings** reader wants a policy for a value that may be anything, and
    /// the **Connect dialog** wants to *refuse* a name this build does not
    /// have. A function that answered `Always` for an unknown name could not be
    /// used by the second, and the first would have to say "and if it is
    /// nonsense, `Always`" — a rule in a caller's head.
    ///
    /// The three names are the schema's `ssh.password_policy` list, and
    /// `crates/emuterra-ui/tests/connect_dialog.rs` is what checks that the two
    /// agree.
    pub fn from_mode(mode: &str) -> Option<Self> {
        match mode {
            "always" => Some(Self::Always),
            "ask" => Some(Self::Ask),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

/// The question the person is asked.
///
/// Every fact here comes from the **request** and from the **policy**; nothing is
/// recomputed, so a dialog cannot disagree with the rule that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordQuestion {
    /// The **resolved** host name — the one the password is sent to, not the alias.
    pub host: String,
    pub port: u16,
    pub user: String,
    /// How many attempts the server still allows, so the dialog can say "2 attempts
    /// left" instead of failing on the third try with no warning.
    pub attempts_left: u8,
    /// Whether "remember the password" may be offered at all.
    pub remember_offered: bool,
    /// Whether it starts **on**.
    pub remember_default: bool,
    /// Where the password would be stored — the store's own name, **never** a path to
    /// a secret.
    pub stored_where: String,
    /// Why the previous attempt failed, when there was one.
    pub last_error: Option<String>,
    /// Whether the host's key was accepted **in this very connect**.
    ///
    /// The asker that has no panel — the command line's — says the same sentence on
    /// standard error.
    pub host_key_just_accepted: bool,
}

/// The answer to a [`PasswordQuestion`].
#[derive(Clone, PartialEq, Eq)]
pub enum PasswordAnswer {
    /// The person typed a password, and said whether it should be remembered.
    Given { password: Secret, remember: bool },
    /// Nobody answered: `Esc`, the window closing, or the panel dismissed.
    Cancelled,
}

/// `Debug` is written by hand and prints `«redacted»` for the password.
///
/// A derived one would print it into a test failure, a `tracing` record or a panic
/// message — the same reason `emuterra_secrets::Secret` writes its own and
/// `crate::prompt::PromptReply` writes its own.
impl std::fmt::Debug for PasswordAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PasswordAnswer::Given { remember, .. } => f
                .debug_struct("Given")
                .field("password", &"«redacted»")
                .field("remember", remember)
                .finish(),
            PasswordAnswer::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// Who is asked for a password, and how the answer comes back.
///
/// A plain `&self` method returning a plain answer, for the same reason
/// [`crate::host_key::HostKeyDecider`] is one: the question is asked **from the
/// connect thread**, and the answer has to arrive before the authentication can
/// finish. A `Future` here would have forced every implementor to answer "can this
/// be answered while the event loop is busy?" — and the answer would be "no" every
/// time.
pub trait PasswordAsker: Send + Sync {
    fn ask(&self, question: &PasswordQuestion) -> PasswordAnswer;
}

/// The passwords this process has already been given, in memory only.
///
/// ## Why it exists
///
/// "If the user refuses storing → **do not ask again in the same session**". That
/// is a promise about the *process*, not about the store, and the store cannot
/// keep it: the person said no.
///
/// ## What it is not
///
/// It is not a second store. Nothing is written to disk, nothing survives the
/// process, and the entries expire after `ssh.password_cache_idle_s` of not being
/// used. A `Duration::ZERO` means "never expire within the process".
#[derive(Debug, Default)]
pub struct SessionCache {
    entries: Mutex<HashMap<SecretKey, (Secret, Instant)>>,
    /// How long an entry may sit unused. `None` = for ever (within the process).
    idle: Option<Duration>,
    /// The entries a **tab** holds: label -> keys. A pinned
    /// entry does not expire by idleness while its tab lives, and it is
    /// zeroized when the tab releases it. Lock order: `entries`, then `pins`.
    pins: Mutex<HashMap<String, Vec<SecretKey>>>,
    /// Passwords typed into a form, waiting for the connect they were typed for.
    given: Mutex<Vec<GivenPassword>>,
}

/// A password a person typed **before** the connect, in the New session form.
///
/// It names the host as the form did, so that it reaches that host and no
/// other: a jump host is asked for its own password, even on the same address.
#[derive(Debug)]
struct GivenPassword {
    alias: String,
    port: u16,
    /// Empty when the form left the user to the config.
    user: String,
    secret: Secret,
    at: Instant,
}

impl GivenPassword {
    fn is_for(&self, alias: &str, port: u16, user: &str) -> bool {
        self.alias == alias && self.port == port && (self.user.is_empty() || self.user == user)
    }
}

impl SessionCache {
    /// Leaves `secret` for the next connect to this host. It replaces one that
    /// was left for the same host and never used.
    pub fn give(&self, alias: &str, port: u16, user: &str, secret: Secret) {
        let mut given = self.lock_given();
        self.expire_given(&mut given);
        given.retain(|g| !(g.alias == alias && g.port == port && g.user == user));
        given.push(GivenPassword {
            alias: alias.to_string(),
            port,
            user: user.to_string(),
            secret,
            at: Instant::now(),
        });
    }

    /// A password nobody used, because a key signed in first or the connect
    /// failed, is forgotten like every other one here.
    fn expire_given(&self, given: &mut Vec<GivenPassword>) {
        if let Some(idle) = self.idle {
            given.retain(|g| g.at.elapsed() <= idle);
        }
    }

    /// Takes the password that was left for this host: it is answered **once**,
    /// so a password the server refused is never sent again.
    pub fn take_given(&self, alias: &str, port: u16, user: &str) -> Option<Secret> {
        let mut given = self.lock_given();
        self.expire_given(&mut given);
        let at = given.iter().position(|g| g.is_for(alias, port, user))?;
        Some(given.remove(at).secret)
    }

    fn lock_given(&self) -> MutexGuard<'_, Vec<GivenPassword>> {
        self.given
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A cache whose entries expire after `idle` of not being used.
    ///
    /// A **zero** `idle` means "never expire", and not "expire immediately": the
    /// setting's own description says `0 = never expire within the process`, and a
    /// cache that threw its entries away the moment they were put in would be a
    /// cache that never remembered anything.
    pub fn new(idle: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            idle: if idle.is_zero() { None } else { Some(idle) },
            pins: Mutex::new(HashMap::new()),
            given: Mutex::new(Vec::new()),
        }
    }

    /// Pins to the tab `label` every entry put **since** `since`: the password
    /// the tab's session authenticated with stays in memory for the life of
    /// the tab, so a Reconnect or Retry does not ask again - and never leaves
    /// memory (nothing here is written anywhere). Returns how many were pinned.
    pub fn pin_since(&self, label: &str, since: Instant) -> usize {
        let entries = self.lock();
        let keys: Vec<SecretKey> = entries
            .iter()
            .filter(|(_, (_, at))| *at >= since)
            .map(|(key, _)| key.clone())
            .collect();
        let count = keys.len();
        if count > 0 {
            let mut pins = self.lock_pins();
            let held = pins.entry(label.to_string()).or_default();
            for key in keys {
                if !held.contains(&key) {
                    held.push(key);
                }
            }
        }
        count
    }

    /// The tab `label` is gone: what it held is **forgotten** (and zeroized, by
    /// the secret's own `Drop`), unless another tab pins the same entry.
    pub fn release(&self, label: &str) {
        let mut entries = self.lock();
        let mut pins = self.lock_pins();
        let Some(keys) = pins.remove(label) else {
            return;
        };
        for key in keys {
            let still_pinned = pins.values().any(|held| held.contains(&key));
            if !still_pinned {
                entries.remove(&key);
            }
        }
    }

    /// Whether `key` is held by a live tab.
    fn is_pinned(&self, key: &SecretKey) -> bool {
        self.lock_pins().values().any(|held| held.contains(key))
    }

    fn lock_pins(&self) -> MutexGuard<'_, HashMap<String, Vec<SecretKey>>> {
        self.pins
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The password for `key`, if there is one that has not expired.
    ///
    /// A **hit** refreshes the entry's timestamp: "idle" is the time since the
    /// password was last *used*, and a password that is being used every minute is
    /// not idle.
    pub fn get(&self, key: &SecretKey) -> Option<Secret> {
        let mut entries = self.lock();
        self.expire(&mut entries);
        let (secret, at) = entries.get_mut(key)?;
        if let Some(idle) = self.idle {
            if at.elapsed() > idle && !self.is_pinned(key) {
                entries.remove(key);
                return None;
            }
        }
        *at = Instant::now();
        Some(secret.clone())
    }

    /// Remembers `secret` for `key`.
    pub fn put(&self, key: &SecretKey, secret: &Secret) {
        let mut entries = self.lock();
        self.expire(&mut entries);
        entries.insert(key.clone(), (secret.clone(), Instant::now()));
    }

    /// Forgets `key` — and **only** the session cache, never the store.
    ///
    /// The two are different things: a server can refuse a correct password for
    /// other reasons, and deleting the stored record on a refusal would lose a
    /// password that is probably still right.
    pub fn remove(&self, key: &SecretKey) {
        self.lock().remove(key);
    }

    /// How many entries the cache holds, expired ones included.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every entry that has been idle for longer than the policy allows.
    fn expire(&self, entries: &mut HashMap<SecretKey, (Secret, Instant)>) {
        let Some(idle) = self.idle else {
            return;
        };
        let pins = self.lock_pins();
        entries.retain(|key, (_, at)| {
            at.elapsed() <= idle || pins.values().any(|held| held.contains(key))
        });
    }

    /// The lock, whatever a panicking holder left as.
    fn lock(&self) -> MutexGuard<'_, HashMap<SecretKey, (Secret, Instant)>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The answer that is waiting to be written down, and the rules about writing it.
#[derive(Debug)]
struct PendingSave {
    key: SecretKey,
    secret: Secret,
    remember: bool,
    /// Typed into the New session form, before the host key was seen.
    given: bool,
}

/// What was done with the answer when the hop connected.
///
/// ## Why this is a **type** and not a log line
///
/// Because the person who ticked *Remember the password* is the only reader who
/// matters, and a log line is not an answer to them. The first two say
/// themselves in the panel now; the third reached only `tracing`, which a
/// windowed program's person never opens, so a write that failed looked exactly
/// like a write that succeeded.
///
/// ## What it carries, and what it must never carry
///
/// The **target** — `v1/root@192.0.2.10:22` with the format prefix taken off,
/// because the prefix is a machine boundary and not a sentence — and the
/// **store's own name** (`SecretStore::display_name`, a name and never a path),
/// and for a fault the store's message.
///
/// ## Why the five cases are separate variants
///
/// Because they are five different **answers to the person**, and `SessionOnly`
/// is the one nobody has to read: the person did not ask for a store. A single
/// `NotStored(why)` would make the front ends guess at the difference between
/// "you did not tick it" and "the store said no", and the second one is the
/// report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasswordSaveReport {
    /// Nothing was waiting: this connect never asked for a secret, or the answer
    /// was thrown away by a failed hop. **Nothing is said** for this case.
    Nothing,
    /// Written down: the answer is in the store and the next connect offers it
    /// back without asking.
    Stored {
        /// The credential's target, `user@host:port`.
        target: String,
        /// The store's own name, never a path.
        store: String,
    },
    /// Kept in memory for this session only, because the person left the box
    /// **unticked**.
    SessionOnly {
        /// The credential's target, `user@host:port`.
        target: String,
    },
    /// The box was ticked and the profile's policy is `never`, so nothing is
    /// written.
    PolicyNever {
        /// The credential's target, `user@host:port`.
        target: String,
    },
    /// The box was ticked, and the design's last rule refused the write: the
    /// host's key was confirmed in **this** connection.
    RefusedHostKey {
        /// The credential's target, `user@host:port`.
        target: String,
    },
    /// The box was ticked, the policy allowed it and the rule allowed it, and the
    /// **store refused**: the write did not happen. The answer stays in memory for
    /// this session, and the person has to be told that the next connect asks again.
    StoreFailed {
        /// The credential's target, `user@host:port`.
        target: String,
        /// The store's own name, never a path.
        store: String,
        /// The store's own reason (`SecretError`'s `Display`: operation, place, cause).
        reason: String,
    },
}

impl PasswordSaveReport {
    /// The report for one answer, as the design's commit decided it.
    ///
    /// `store_fault` is `Some` only when `store.set` returned an error, and its text
    /// is the store's own message — which names the operation and the place, never a
    /// secret value. It is **private** because the parked answer it reads is the
    /// handle's own business: a front end that built its own report would be a front
    /// end that could say the store took the answer when it did not.
    fn of(
        pending: &PendingSave,
        policy: PasswordPolicy,
        key_just_accepted: bool,
        store_fault: Option<String>,
        store: &str,
    ) -> Self {
        let target = credential_target(&pending.key);
        if !pending.remember {
            return Self::SessionOnly { target };
        }
        if policy == PasswordPolicy::Never {
            return Self::PolicyNever { target };
        }
        if key_just_accepted {
            return Self::RefusedHostKey { target };
        }
        match store_fault {
            Some(reason) => Self::StoreFailed {
                target,
                store: store.to_string(),
                reason,
            },
            None => Self::Stored {
                target,
                store: store.to_string(),
            },
        }
    }

    /// Whether this report is news to the person: something they **asked for** did
    /// not happen, or did happen and is worth confirming.
    ///
    /// `Nothing` and `SessionOnly` are the two that are not: nobody asked for a
    /// store, so a status line about a store would be the program talking about a
    /// choice the person already made.
    pub fn worth_saying(&self) -> bool {
        !matches!(self, Self::Nothing | Self::SessionOnly { .. })
    }
}

/// The target of one credential, as a **sentence names it**: `root@192.0.2.10:22`.
///
/// The `v1/` prefix of [`SecretKey::ssh`] is the format boundary of the store's
/// own file and nothing else; printed to a person it is noise, and noise in a
/// status line is how a message gets ignored.
fn credential_target(key: &SecretKey) -> String {
    key.user
        .strip_prefix("v1/")
        .unwrap_or(&key.user)
        .to_string()
}

impl std::fmt::Display for PasswordSaveReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // `Nothing` is never printed (`worth_saying` says so); the wording is
            // here because a report that reaches a `Display` by accident must still
            // not be able to say something false about a password.
            Self::Nothing => write!(f, "this connect asked for no password"),
            Self::Stored { target, store } => {
                write!(f, "the password for {target} is stored in {store}")
            }
            Self::SessionOnly { target } => write!(
                f,
                "the password for {target} is kept for this session only and is not stored"
            ),
            Self::PolicyNever { target } => write!(
                f,
                "the password for {target} was not stored: this profile's policy is \
                 never to store passwords. It is kept for this session only."
            ),
            Self::RefusedHostKey { target } => write!(
                f,
                "the password for {target} was not stored: this host's key was \
                 confirmed in this session, so the host is not known yet. It is kept \
                 for this session only."
            ),
            Self::StoreFailed {
                target,
                store,
                reason,
            } => write!(
                f,
                "the password for {target} was not stored — {store} refused the write: \
                 {reason}. It is kept for this session only, and the next connect asks \
                 again."
            ),
        }
    }
}

/// The handle the caller keeps while the connect runs.
///
/// ## Why the outcome is a **separate handle**
///
/// The source is **moved into** the connect — `emuterra_core::connect` takes a
/// `Box<dyn PasswordSource>` — so it cannot be asked anything once the connect
/// returns. The rule "a password is stored only after the connection **succeeded**"
/// therefore needs something that outlives the source, and that is this handle: the
/// caller calls [`PasswordOutcome::connected`] or [`PasswordOutcome::failed`] and the
/// answer is written down, or thrown away, accordingly.
#[derive(Clone)]
pub struct PasswordOutcome {
    pending: Arc<Mutex<Option<PendingSave>>>,
    /// What the last [`PasswordOutcome::connected`] did with the answer, kept **on the
    /// handle** so that the front end can say it out loud even when the core called
    /// `connected` on its behalf (a hop of a chain, an SFTP session, a tunnel).
    ///
    /// It is a `Vec` and not one `Option` because one connect can park an answer at
    /// every hop of a chain, and each hop's store is its own news.
    saved: Arc<Mutex<Vec<PasswordSaveReport>>>,
    store: Arc<dyn SecretStore>,
    cache: Arc<SessionCache>,
    policy: PasswordPolicy,
    key_just_accepted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Whether the person confirmed that key and it is in the known-hosts file.
    key_confirmed: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Why the source had no password to give, in a sentence (never a value).
    why: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for PasswordOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordOutcome")
            .field("pending", &self.pending.lock().ok().map(|p| p.is_some()))
            .field(
                "saved",
                &self.saved.lock().ok().map(|v| v.len()).unwrap_or_default(),
            )
            .field("policy", &self.policy)
            .finish()
    }
}

impl PasswordOutcome {
    /// Tells the outcome how to know that the person confirmed a new host key
    /// ([`crate::host_key::KnownHostsVerifier::confirmed_new_key`]). Without it a
    /// first connect saves no password.
    pub fn with_key_confirmed(mut self, confirmed: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.key_confirmed = confirmed;
        self
    }

    /// The connect **succeeded**: the password is remembered for the session, and
    /// written to the store if the policy allows it and the host was known before.
    ///
    /// ## The three conditions of the write, and why each one is there
    ///
    /// * `policy != Never` — the policy of the profile, whatever the answer said. A
    ///   panel that offered the choice under `never` (a bug in a dialog) must not be
    ///   able to make the program write the password.
    ///
    /// ## The return value is the report, and the handle keeps it too
    ///
    /// A caller that asks for the connect asks for the answer: The same report is left
    /// on the handle ([`PasswordOutcome:: save_reports`]) because for a **chain**, an
    /// **SFTP** session and a **tunnel** the core calls this method where the front
    /// end cannot reach the return value — and a store that refused the write has no
    /// business being silent just because the hop was the second of three.
    pub fn connected(&self) -> PasswordSaveReport {
        let Some(pending) = self.take() else {
            return PasswordSaveReport::Nothing;
        };
        // A person whose vault is locked still finishes the session they are in.
        self.cache.put(&pending.key, &pending.secret);
        let report = self.commit(&pending);
        self.record(report.clone());
        report
    }

    /// The three conditions of the write, applied to one parked answer.
    ///
    /// It is a method of its own so that the **report** and the **decision** are the
    /// same computation: a second copy of the `if` ladder, in a function that only
    /// builds a message, is how a report comes to say something the store did not do.
    fn commit(&self, pending: &PendingSave) -> PasswordSaveReport {
        if !pending.remember || self.policy == PasswordPolicy::Never {
            return PasswordSaveReport::of(pending, self.policy, false, None, "");
        }
        // A password from the form is saved on the first connect too, when the
        // person confirmed the host key themselves and it was written down: every
        // later use of the password is checked against that key.
        let confirmed = pending.given && (self.key_confirmed)();
        if (self.key_just_accepted)() && !confirmed {
            // The log line stays because the report is shown to the person, and a
            // person reading a status strip is not reading this; the two say the
            // same rule.
            tracing::warn!(
                key = %pending.key.user,
                "the password was not stored: the host key of this host was accepted \
                 in this session, so the host is not yet known"
            );
            return PasswordSaveReport::of(pending, self.policy, true, None, "");
        }
        match self.store.set(&pending.key, &pending.secret) {
            Ok(()) => {
                PasswordSaveReport::of(pending, self.policy, false, None, self.store.display_name())
            }
            Err(source) => {
                tracing::warn!(
                    key = %pending.key.user,
                    error = %source,
                    "the password was not stored"
                );
                PasswordSaveReport::of(
                    pending,
                    self.policy,
                    false,
                    Some(source.to_string()),
                    self.store.display_name(),
                )
            }
        }
    }

    /// What the connects of this handle did with their answers, taken once.
    ///
    /// Empty after the first read, and empty for a connect that never asked for a
    /// secret: this is the channel the status strip and the terminal read, and a
    /// second read of one connect must not repeat one sentence.
    pub fn save_reports(&self) -> Vec<PasswordSaveReport> {
        self.saved
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain(..)
            .collect()
    }

    /// Leaves one report on the handle for [`PasswordOutcome::save_reports`].
    fn record(&self, report: PasswordSaveReport) {
        if report == PasswordSaveReport::Nothing {
            return;
        }
        self.saved
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(report);
    }

    /// The connect **failed**: the answer is thrown away.
    ///
    /// Nothing is written and nothing is cached: a password that did not get the
    /// session open is not a password the program may hand to the next attempt.
    pub fn failed(&self) {
        self.take();
    }

    /// Why the source had **no password** to hand over, as a sentence — the
    /// saved one could not be read, none is saved, or the server refused it.
    /// `None` when a password was found or nothing was asked yet. Never a value.
    pub fn why_unavailable(&self) -> Option<String> {
        self.why
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// `detail` — the sentence of a failed authentication — with the reason
    /// appended when the failure was "no password was provided".
    pub fn explain_auth(&self, detail: &str) -> String {
        if detail != emuterra_sshcore::SshError::PasswordUnavailable.to_string() {
            return detail.to_string();
        }
        match self.why_unavailable() {
            Some(why) => format!("{detail} ({why})"),
            None => detail.to_string(),
        }
    }

    /// Whether this connect is the one in which the host's key was accepted.
    ///
    /// It is a method because a second holder of the fact would be a second answer
    /// to "is the host known yet", and the two could disagree exactly when the
    /// keyboard-interactive panel warns about a key the password panel said nothing
    /// about.
    pub fn host_key_just_accepted(&self) -> bool {
        (self.key_just_accepted)()
    }

    /// Parks an answer that came from somewhere **else** than the password panel.
    ///
    /// ## Why the handle does the parking
    ///
    /// Because the rules are the handle's and not the asker's: the key is the
    /// resolved triple, the write happens only on [`PasswordOutcome::connected`], the
    /// session cache gets the answer in every case, and a host whose key was just
    /// accepted stores nothing.
    pub fn park(&self, key: &SecretKey, secret: &Secret, remember: bool) {
        self.wait_to_save(key, secret, remember, false);
    }

    /// Takes the password the form left for this host, and parks it: it is saved
    /// after the sign-in when the policy is to save without asking.
    pub(crate) fn take_given(
        &self,
        alias: &str,
        key: &SecretKey,
        port: u16,
        user: &str,
    ) -> Option<Secret> {
        let secret = self.cache.take_given(alias, port, user)?;
        self.wait_to_save(key, &secret, self.policy.remembers_by_default(), true);
        Some(secret)
    }

    fn wait_to_save(&self, key: &SecretKey, secret: &Secret, remember: bool, given: bool) {
        *self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(PendingSave {
            key: key.clone(),
            secret: secret.clone(),
            remember,
            given,
        });
    }

    /// The policy in force — the same one the source was built with, and the answer
    /// to "may this answer be remembered at all" for a holder that is not the source.
    pub fn policy(&self) -> PasswordPolicy {
        self.policy
    }

    /// Takes the waiting answer, if there is one.
    fn take(&self) -> Option<PendingSave> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

/// The password source: the design's flow, over a [`SecretStore`].
pub struct KeyringPasswordSource {
    store: Arc<dyn SecretStore>,
    policy: PasswordPolicy,
    cache: Arc<SessionCache>,
    asker: Arc<dyn PasswordAsker>,
    /// The design's "the key was confirmed only just now in that session", as the
    /// verifier knows it. The **outcome** refuses the write on it.
    key_just_accepted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The answer that is waiting to be written down, shared with the
    /// [`PasswordOutcome`] the caller keeps.
    pending: Arc<Mutex<Option<PendingSave>>>,
    /// Shared with the [`PasswordOutcome`]: why no password was found.
    why: Arc<Mutex<Option<String>>>,
    /// Whether this connect has already provided a password. A **second** request
    /// means the first one was refused.
    provided: bool,
    /// The host's name as the person wrote it, and the handle that parks the
    /// password they typed for it. `None` when no form can have left one.
    given_for: Option<(String, PasswordOutcome)>,
    /// The secret the returned future borrows.
    ///
    /// It cannot live in the future: `PasswordResponse::Provided` carries a
    /// `Password<'_>` that borrows for as long as the borrow of the source lasts, so
    /// the value has to be **in** the source while the future exists.
    held: Option<Secret>,
}

impl std::fmt::Debug for KeyringPasswordSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyringPasswordSource")
            .field("policy", &self.policy)
            .field("provided", &self.provided)
            .finish()
    }
}

impl KeyringPasswordSource {
    /// Builds the source for one connect, and the handle the caller keeps.
    ///
    /// The two are made **together** and are useless apart: the handle answers "what
    /// happened to the password", and only the source can answer it.
    ///
    /// `key_just_accepted` is a closure and not a flag because the fact is only known
    /// **after** the host key was checked — which happens during the connect, after
    /// this constructor has run. The verifier answers it when the password is written
    /// down.
    pub fn new(
        store: Arc<dyn SecretStore>,
        policy: PasswordPolicy,
        cache: Arc<SessionCache>,
        asker: Arc<dyn PasswordAsker>,
        key_just_accepted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> (Self, PasswordOutcome) {
        let pending = Arc::new(Mutex::new(None));
        let why = Arc::new(Mutex::new(None));
        let outcome = PasswordOutcome {
            why: Arc::clone(&why),
            pending: Arc::clone(&pending),
            saved: Arc::new(Mutex::new(Vec::new())),
            store: Arc::clone(&store),
            cache: Arc::clone(&cache),
            policy,
            key_just_accepted: Arc::clone(&key_just_accepted),
            key_confirmed: Arc::new(|| false),
        };
        let source = Self {
            store,
            policy,
            cache,
            asker,
            key_just_accepted,
            pending,
            why,
            provided: false,
            given_for: None,
            held: None,
        };
        (source, outcome)
    }

    /// Lets the source use a password typed into the New session form for the
    /// host `alias` ([`SessionCache::give`]).
    pub fn with_given_for(mut self, alias: &str, outcome: &PasswordOutcome) -> Self {
        self.given_for = Some((alias.to_string(), outcome.clone()));
        self
    }

    /// Whether this connect is the one in which the host's key was accepted, which
    /// is the design's rule that the password is not stored.
    ///
    /// It is asked **at the moment the person is asked**, and the answer is put in
    /// the question: the host key is checked before any authentication method runs,
    /// so by the time a password is wanted the verifier knows what it did.
    fn host_key_just_accepted(&self) -> bool {
        (self.key_just_accepted)()
    }

    /// The policy in force.
    pub fn policy(&self) -> PasswordPolicy {
        self.policy
    }

    /// The design's decision for one request.
    ///
    /// The order is the order of the section: the **session cache** first, then
    /// the **store**, and only then the person.
    fn decide(&mut self, key: &SecretKey, request: &PasswordRequest<'_>) -> Option<Secret> {
        if self.provided {
            // The previous password was **refused**. Never send it again: a server
            // can refuse a correct password for other reasons, and three identical
            // wrong answers help nobody. The store keeps its value and the session
            // cache lets it go.
            self.cache.remove(key);
            let answer = self.ask(key, request, Some(WRONG_PASSWORD));
            if answer.is_none() {
                self.say_why(
                    "the server refused the password that was tried, and no other could be \
                     asked for"
                        .to_string(),
                );
            }
            return answer;
        }
        self.provided = true;

        // What the person just typed wins over what was saved before it.
        if let Some((alias, outcome)) = &self.given_for {
            if let Some(secret) = outcome.take_given(alias, key, request.port, request.user) {
                return Some(secret);
            }
        }
        if let Some(secret) = self.cache.get(key) {
            return Some(secret);
        }
        if self.policy != PasswordPolicy::Never {
            match self.store.get(key) {
                Ok(Some(secret)) => return Some(secret),
                Ok(None) => self.say_why(format!(
                    "no password is saved for {}",
                    key.user.strip_prefix("v1/").unwrap_or(&key.user)
                )),
                Err(source) => {
                    self.say_why(format!(
                        "the saved password could not be read from {}: {source}",
                        self.store.display_name()
                    ));
                    // A store that cannot be read is not a reason to refuse the
                    // connect: the person can still type the password. The key goes
                    // into the log, never the value — there is no value yet.
                    tracing::warn!(
                        key = %key.user,
                        error = %source,
                        "the password store could not be read"
                    );
                }
            }
        }
        self.ask(key, request, None)
    }

    /// Records why there is no password, for [`PasswordOutcome::why_unavailable`].
    fn say_why(&self, reason: String) {
        *self
            .why
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(reason);
    }

    /// Asks the person, and keeps the answer for the [`PasswordOutcome`].
    fn ask(
        &mut self,
        key: &SecretKey,
        request: &PasswordRequest<'_>,
        last_error: Option<&str>,
    ) -> Option<Secret> {
        let question = PasswordQuestion {
            host: request.host.to_string(),
            port: request.port,
            user: request.user.to_string(),
            attempts_left: request.attempts_left,
            remember_offered: self.policy.offers_remember(),
            remember_default: self.policy.remembers_by_default(),
            stored_where: self.store.display_name().to_string(),
            last_error: last_error.map(str::to_string),
            host_key_just_accepted: self.host_key_just_accepted(),
        };
        match self.asker.ask(&question) {
            PasswordAnswer::Given { password, remember } => {
                *self
                    .pending
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(PendingSave {
                    key: key.clone(),
                    secret: password.clone(),
                    remember,
                    given: false,
                });
                Some(password)
            }
            PasswordAnswer::Cancelled => None,
        }
    }
}

impl PasswordSource for KeyringPasswordSource {
    /// Asks for the password, and answers with it — or with a refusal.
    ///
    /// The whole decision is taken **here**, synchronously, and the future only
    /// carries the answer. The store is a synchronous API and the person is asked
    /// through a blocking call, so there is nothing in this method that is async.
    fn request(&mut self, request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        let key = SecretKey::ssh(request.host, request.port, request.user);
        let answer = self.decide(&key, &request);
        match answer {
            Some(secret) => {
                // The value has to **stay in the source** while the future exists:
                // `PasswordResponse::Provided` carries a `Password<'_>` that borrows
                // for as long as the borrow of the source lasts.
                self.held = Some(secret);
                let held = self
                    .held
                    .as_ref()
                    .expect("the secret was just put into the source");
                Box::pin(async move { PasswordResponse::Provided(Password::new(held.expose())) })
            }
            None => Box::pin(async { PasswordResponse::Cancelled }),
        }
    }
}

/// A store that **opens itself** the first time something is read or written.
///
/// ## Why it exists
///
/// A vault answers nothing until it is unlocked, and the store never asks by
/// itself (`SecretStore::prepare`). The window wraps its store so that the
/// first use unlocks it; the command line did not, so `exec`, `sftp` and the
/// other connects read an **unopened** vault, got "the vault is locked", logged
/// it at `warn` and went on to ask for a password that a script cannot give: a
/// password saved with `secret set` was never found. The wrapper is the one
/// place that does what the window's does, for every caller of the CLI.
///
/// A **failed** preparation is remembered and answered again without asking
/// twice: a refused master password prompt must not come back for every key.
pub struct PreparingStore {
    inner: Arc<dyn SecretStore>,
    failed: Mutex<Option<String>>,
}

impl PreparingStore {
    /// Wraps `inner`.
    pub fn new(inner: Arc<dyn SecretStore>) -> Self {
        Self {
            inner,
            failed: Mutex::new(None),
        }
    }

    fn open(&self, write: bool) -> Result<(), emuterra_secrets::SecretError> {
        let mut failed = self
            .failed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(reason) = failed.as_ref() {
            return Err(emuterra_secrets::SecretError::Backend(reason.clone()));
        }
        let opened = if write {
            self.inner.prepare()
        } else {
            self.inner.prepare_existing()
        };
        if let Err(error) = &opened {
            *failed = Some(error.to_string());
        }
        opened
    }
}

impl std::fmt::Debug for PreparingStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparingStore")
            .field("store", &self.inner.display_name())
            .finish()
    }
}

impl SecretStore for PreparingStore {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, emuterra_secrets::SecretError> {
        self.open(false)?;
        self.inner.get(key)
    }
    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), emuterra_secrets::SecretError> {
        self.open(true)?;
        self.inner.set(key, secret)
    }
    fn delete(&self, key: &SecretKey) -> Result<(), emuterra_secrets::SecretError> {
        self.open(false)?;
        self.inner.delete(key)
    }
    fn list(&self) -> Result<Vec<SecretKey>, emuterra_secrets::SecretError> {
        self.open(false)?;
        self.inner.list()
    }
    fn service(&self) -> &str {
        self.inner.service()
    }
    fn display_name(&self) -> &str {
        self.inner.display_name()
    }
    fn prepare(&self) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare()
    }
    fn prepare_existing(&self) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare_existing()
    }
    fn prepare_for(&self, reason: &str) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare_for(reason)
    }
    fn prepare_existing_for(&self, reason: &str) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare_existing_for(reason)
    }
    fn lock(&self) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.lock()
    }
    fn vault_status(&self) -> Option<(bool, bool)> {
        self.inner.vault_status()
    }
    fn change_master_password(
        &self,
        old: &str,
        new: &str,
    ) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.change_master_password(old, new)
    }
    fn set_remember(&self, on: bool) {
        self.inner.set_remember(on)
    }
    fn remembered(&self) -> Option<bool> {
        self.inner.remembered()
    }
}

/// The store the **product** uses: the one `secrets.backend` names.
///
/// It is a **function** and not a constant because a store is a thing with a
/// backend, an index file and a lock policy.
///
/// ## Why the store is **chosen** and not fixed
///
/// A store that was always the keyring would leave such a machine unable to
/// remember a password at all.
///
/// So the choice is `secrets.backend` (`auto` · `keyring` · `vault`), and the
/// **note** says what happened when it was made: the window puts it on the
/// status strip, the CLI prints it on standard error.
///
/// ## Why the **unlocker** is an argument
///
/// The vault is encrypted with a master password, and asking for it needs a
/// **person**: the window asks through its prompt bridge, the CLI asks on the
/// terminal. The store does not know which, so the caller says.
pub struct SelectedStore {
    /// The store itself.
    pub store: Arc<dyn SecretStore>,
    /// Which backend was chosen.
    pub backend: Backend,
    /// What the person has to be told about the choice, when there is something.
    pub note: Option<String>,
}

impl std::fmt::Debug for SelectedStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectedStore")
            .field("backend", &self.backend)
            .field("store", &self.store.display_name())
            .finish()
    }
}

/// The choice `secrets.backend` names, and the store that choice means.
///
/// `settings` is read **once**, here, and the choice is passed on as a value:
/// the schema is `emuterra-session`'s, and this crate reads it through it
/// rather than reading the file.
///
/// ## Why a **portable copy** never gets the keyring
///
/// A `portable.flag` beside the executable makes the program a copy that lives
/// on a stick, and such a copy must not write into the machine it happens to
/// be running on — the operating system's credential store is exactly that.
/// The flag is asked of the **one** function that answers it
/// (`emuterra_session::paths::portable_base`), so the window and the command
/// line cannot disagree about whether the program is a copy.
pub fn selected_store(
    settings: &emuterra_session::Settings,
    vault_path: &std::path::Path,
    unlocker: Arc<dyn VaultUnlocker>,
) -> SelectedStore {
    let choice = BackendChoice::parse_or_default(settings.str_or_default("secrets.backend"));
    let portable = if emuterra_session::paths::portable_base().is_some() {
        Portable::Yes
    } else {
        Portable::No
    };
    let selection = emuterra_secrets::backend::select(
        choice,
        vault_path,
        &emuterra_secrets::backend::probe_keyring,
        portable,
    );
    // `secrets.vault.remember`: the remembered master password opens the
    // vault on the first unlock of the process, for the window and the CLI
    // alike — so a script needs no prompt once the person opted in.
    let store = emuterra_secrets::backend::open_store_remembering(
        &selection,
        emuterra_secrets::SERVICE_SSH,
        vault_path,
        unlocker,
        settings.bool_or_default("secrets.vault.remember"),
    );
    SelectedStore {
        store,
        backend: selection.backend,
        note: selection.note,
    }
}

/// The policy the **settings** say.
///
/// ## Why it is here and not in a front-end
///
/// A caller that combined them itself would have to get that order right every
/// time.
///
/// So the combination is **one function**, and the window and the command line call it.
pub fn policy_from_settings(settings: &emuterra_session::Settings) -> PasswordPolicy {
    if !settings.bool_or_default("ssh.save_passwords") {
        return PasswordPolicy::Never;
    }
    // The schema's own default is `always`, so an unknown name is the default
    // and not a fault: `Settings::load` has already recorded the disagreement
    // as a warning, and a broken preferences file must not change what the
    // program does with a password.
    PasswordPolicy::from_mode(settings.str_or_default("ssh.password_policy"))
        .unwrap_or(PasswordPolicy::Always)
}

/// The message of a refused password.
///
/// The server's own words would be better, but `sshcore`'s password seam does not
/// carry them — the prompt it sends is a fixed `Password:` — so this is the sentence
/// the program knows to be true: the previous password was refused.
const WRONG_PASSWORD: &str = "wrong password";

/// A source of passwords for **one more** connection.
///
/// ## Why a factory and not a source
///
/// A [`PasswordSource`] is **moved** into the connect it serves, and it answers
/// **once** per connect: a second request means the first password was refused.
/// So a pool that opens several connections.
///
/// A factory that built a source with a **fresh** cache would ask the person
/// again for every transport, and a person asked three times for one host is a
/// person who will type the password wrong.
pub trait PasswordSourceFactory: Send + Sync {
    /// A source for one more connection, and the handle that says what happened
    /// to the password.
    ///
    /// The handle is part of the answer because the password is written down
    /// only **after** the connection succeeded, and the caller of the connect
    /// is the one that knows that.
    fn password_source(&self) -> (Box<dyn PasswordSource>, PasswordOutcome);
}

/// The factory of [`KeyringPasswordSource`]s that share **one** session cache.
///
/// It is the factory the product uses: the store, the policy, the cache, the
/// person and the "the key was just accepted" flag are all the ones the first
/// connection used, and every later transport gets a source that shares them.
pub struct KeyringPasswordSourceFactory {
    store: Arc<dyn SecretStore>,
    policy: PasswordPolicy,
    cache: Arc<SessionCache>,
    asker: Arc<dyn PasswordAsker>,
    key_just_accepted: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl std::fmt::Debug for KeyringPasswordSourceFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyringPasswordSourceFactory")
            .field("policy", &self.policy)
            .field("store", &self.store.display_name())
            .finish()
    }
}

impl KeyringPasswordSourceFactory {
    /// The factory over the pieces the first connection used.
    pub fn new(
        store: Arc<dyn SecretStore>,
        policy: PasswordPolicy,
        cache: Arc<SessionCache>,
        asker: Arc<dyn PasswordAsker>,
        key_just_accepted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Self {
        Self {
            store,
            policy,
            cache,
            asker,
            key_just_accepted,
        }
    }
}

impl PasswordSourceFactory for KeyringPasswordSourceFactory {
    fn password_source(&self) -> (Box<dyn PasswordSource>, PasswordOutcome) {
        // The **same** cache: this is the whole point of the factory, and a
        // fresh cache here would ask the person again for every transport.
        let (source, outcome) = KeyringPasswordSource::new(
            Arc::clone(&self.store),
            self.policy,
            Arc::clone(&self.cache),
            Arc::clone(&self.asker),
            Arc::clone(&self.key_just_accepted),
        );
        (Box::new(source), outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_secrets::SecretError;

    fn key() -> SecretKey {
        SecretKey::ssh("192.0.2.82", 22, "root")
    }

    #[test]
    fn the_cache_keeps_a_password_and_gives_it_back() {
        let cache = SessionCache::new(Duration::from_secs(900));
        assert!(cache.is_empty());
        cache.put(&key(), &Secret::new("hunter2"));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get(&key()).expect("the password").expose(), "hunter2");
    }

    #[test]
    fn a_pinned_entry_outlives_the_idle_limit_until_its_tab_releases_it() {
        let cache = SessionCache::new(Duration::from_millis(20));
        let before = Instant::now();
        cache.put(&key(), &Secret::new("hunter2"));
        assert_eq!(cache.pin_since("web-1|22|root", before), 1);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(
            cache.get(&key()).expect("pinned: still there").expose(),
            "hunter2",
            "an idle limit does not drop a password the live tab authenticated with"
        );
        cache.release("web-1|22|root");
        assert!(cache.get(&key()).is_none(), "the tab closed: forgotten");
        assert!(cache.is_empty());
    }

    #[test]
    fn a_second_tab_keeps_a_shared_entry_alive() {
        let cache = SessionCache::new(Duration::ZERO);
        let before = Instant::now();
        cache.put(&key(), &Secret::new("hunter2"));
        cache.pin_since("tab-a", before);
        cache.pin_since("tab-b", before);
        cache.release("tab-a");
        assert!(cache.get(&key()).is_some(), "tab-b still holds it");
        cache.release("tab-b");
        assert!(cache.get(&key()).is_none());
    }

    #[test]
    fn only_entries_put_since_the_connect_started_are_pinned() {
        let cache = SessionCache::new(Duration::ZERO);
        cache.put(&SecretKey::ssh("other", 22, "x"), &Secret::new("old"));
        std::thread::sleep(Duration::from_millis(5));
        let before = Instant::now();
        cache.put(&key(), &Secret::new("new"));
        assert_eq!(cache.pin_since("tab", before), 1);
    }

    #[test]
    fn a_zero_idle_never_expires() {
        let cache = SessionCache::new(Duration::ZERO);
        cache.put(&key(), &Secret::new("hunter2"));
        // There is no sleeping in a test: the point is that the **policy** is
        // "never", and a policy of "never" must not read as "expires at once".
        assert!(cache.get(&key()).is_some());
    }

    #[test]
    fn an_expired_entry_is_not_given_back() {
        let cache = SessionCache::new(Duration::from_nanos(1));
        cache.put(&key(), &Secret::new("hunter2"));
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            cache.get(&key()).is_none(),
            "an entry that has been idle for longer than the policy allows is gone"
        );
    }

    #[test]
    fn the_cache_does_not_touch_the_store() {
        // The two are different things: `remove` is about **this session**, and the
        // store is the person's own record. The test is that the two are not the
        // same object — the cache has no store at all.
        let cache = SessionCache::new(Duration::from_secs(900));
        cache.put(&key(), &Secret::new("hunter2"));
        cache.remove(&key());
        assert!(cache.get(&key()).is_none());
        assert!(cache.is_empty());
    }

    #[test]
    fn a_given_password_reaches_only_the_host_it_was_typed_for_and_only_once() {
        let cache = SessionCache::new(Duration::from_secs(900));
        let give = || cache.give("192.0.2.82", 2222, "deploy", Secret::new("hunter2"));
        give();
        // A jump host on the **same address**, and another account on the host.
        assert!(cache.take_given("192.0.2.82", 22, "deploy").is_none());
        assert!(cache.take_given("192.0.2.82", 2222, "root").is_none());
        assert!(cache.take_given("bastion", 2222, "deploy").is_none());
        let taken = cache.take_given("192.0.2.82", 2222, "deploy");
        assert_eq!(taken.expect("its own host").expose(), "hunter2");
        assert!(cache.take_given("192.0.2.82", 2222, "deploy").is_none());

        give();
        assert!(!format!("{cache:?}").contains("hunter2"));
        let short = SessionCache::new(Duration::from_millis(10));
        short.give("web-1", 22, "", Secret::new("hunter2"));
        std::thread::sleep(Duration::from_millis(40));
        assert!(short.take_given("web-1", 22, "root").is_none(), "expired");
    }

    /// The report for a password from the form, on a host seen for the first time.
    fn sign_in_with_a_given_password(
        policy: PasswordPolicy,
        confirmed: bool,
    ) -> PasswordSaveReport {
        let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
        cache.give("web-1", 22, "", Secret::new("hunter2"));
        let (source, outcome) = KeyringPasswordSource::new(
            Arc::new(emuterra_secrets::MemoryStore::new()),
            policy,
            cache,
            Arc::new(AskerThatCancels),
            Arc::new(|| true),
        );
        let outcome = outcome.with_key_confirmed(Arc::new(move || confirmed));
        let mut source = source.with_given_for("web-1", &outcome);
        let request = PasswordRequest {
            host: "192.0.2.82",
            port: 22,
            user: "root",
            attempts_left: 3,
            prompt: "Password:",
        };
        let first = source.decide(&key(), &request);
        assert_eq!(first.expect("nobody is asked").expose(), "hunter2");
        let report = outcome.connected();
        assert!(
            source.decide(&key(), &request).is_none(),
            "a refused password is not sent a second time"
        );
        report
    }

    #[test]
    fn a_given_password_is_saved_on_the_first_connect_only_when_that_was_chosen() {
        assert!(matches!(
            sign_in_with_a_given_password(PasswordPolicy::Always, true),
            PasswordSaveReport::Stored { .. }
        ));
        assert!(
            !matches!(
                sign_in_with_a_given_password(PasswordPolicy::Always, false),
                PasswordSaveReport::Stored { .. }
            ),
            "nobody confirmed the host key"
        );
        for policy in [PasswordPolicy::Ask, PasswordPolicy::Never] {
            assert!(matches!(
                sign_in_with_a_given_password(policy, true),
                PasswordSaveReport::SessionOnly { .. }
            ));
        }
    }

    #[test]
    fn the_answer_never_prints_the_password() {
        let answer = PasswordAnswer::Given {
            password: Secret::new("MARKER-SECRET-123"),
            remember: true,
        };
        let text = format!("{answer:?}");
        assert!(!text.contains("MARKER-SECRET-123"), "{text}");
        assert!(text.contains("«redacted»"), "{text}");
    }

    #[test]
    fn the_policy_says_what_it_offers() {
        assert!(PasswordPolicy::Always.offers_remember());
        assert!(PasswordPolicy::Always.remembers_by_default());
        assert!(PasswordPolicy::Ask.offers_remember());
        assert!(!PasswordPolicy::Ask.remembers_by_default());
        assert!(!PasswordPolicy::Never.offers_remember());
        assert!(!PasswordPolicy::Never.remembers_by_default());
    }

    // So a refused write was indistinguishable from a successful one. These tests are
    // the report the front ends say; `crates/emuterra-ui/tests/bookmark_connect.rs` and
    // `crates/emuterra-cli/tests/password.rs` are the strip and the terminal.

    /// A store that **refuses the write** — the shape of a locked vault, a keychain
    /// the OS will not let this program reach, or an index file on a read-only home.
    struct RefusingStore {
        reason: SecretError,
    }

    impl SecretStore for RefusingStore {
        fn get(&self, _key: &SecretKey) -> Result<Option<Secret>, SecretError> {
            Ok(None)
        }
        fn set(&self, _key: &SecretKey, _secret: &Secret) -> Result<(), SecretError> {
            Err(self.reason.clone())
        }
        fn delete(&self, _key: &SecretKey) -> Result<(), SecretError> {
            Ok(())
        }
        fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
            Ok(Vec::new())
        }
        fn service(&self) -> &str {
            emuterra_secrets::SERVICE_SSH
        }
        fn display_name(&self) -> &str {
            "the encrypted vault file"
        }
    }

    /// The outcome of one parked answer, committed against `store`.
    fn commit(
        store: Arc<dyn SecretStore>,
        policy: PasswordPolicy,
        remember: bool,
        key_just_accepted: bool,
    ) -> (PasswordSaveReport, Arc<SessionCache>) {
        let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
        let (source, outcome) = KeyringPasswordSource::new(
            store,
            policy,
            Arc::clone(&cache),
            Arc::new(AskerThatCancels),
            Arc::new(move || key_just_accepted),
        );
        let _ = source;
        outcome.park(&key(), &Secret::new("hunter2"), remember);
        (outcome.connected(), cache)
    }

    struct AskerThatCancels;

    impl PasswordAsker for AskerThatCancels {
        fn ask(&self, _question: &PasswordQuestion) -> PasswordAnswer {
            PasswordAnswer::Cancelled
        }
    }

    #[test]
    fn a_store_that_refuses_the_write_reports_the_fault_and_keeps_the_session() {
        // **The report is the fix.** The write failed, and the one thing that must
        // not happen is that nobody is told: the answer stays usable for this session
        // and the person learns the next connect asks again.
        let store = Arc::new(RefusingStore {
            reason: SecretError::Unavailable("the vault is locked".into()),
        }) as Arc<dyn SecretStore>;
        let (report, cache) = commit(Arc::clone(&store), PasswordPolicy::Ask, true, false);
        assert!(
            matches!(
                &report,
                PasswordSaveReport::StoreFailed { target, store: name, reason }
                    if target == "root@192.0.2.82:22"
                        && name == "the encrypted vault file"
                        && reason.contains("the vault is locked")
            ),
            "the fault of the store answered as {report:?}"
        );
        assert!(report.worth_saying(), "a refused write is news");
        assert!(
            cache.get(&key()).is_some(),
            "the session forgot the answer that got it open"
        );
        // **And the sentence a person reads**, in the terminal's own words: target,
        // store, cause, consequence — no secret.
        let said = report.to_string();
        assert!(said.contains("not stored"), "{said}");
        assert!(said.contains("root@192.0.2.82:22"), "{said}");
        assert!(said.contains("the encrypted vault file"), "{said}");
        assert!(
            !said.contains("hunter2"),
            "the sentence carries the password"
        );
    }

    #[test]
    fn the_report_of_a_write_that_succeeded_says_where_the_answer_went() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new()) as Arc<dyn SecretStore>;
        let (report, _cache) = commit(Arc::clone(&store), PasswordPolicy::Ask, true, false);
        assert!(
            matches!(&report, PasswordSaveReport::Stored { target, store: name }
                if target == "root@192.0.2.82:22" && name == store.display_name()),
            "a write that happened answered as {report:?}"
        );
        assert!(report.worth_saying());
        assert!(
            store.get(&key()).expect("the store reads").is_some(),
            "the report says stored and the store holds nothing"
        );
    }

    #[test]
    fn the_three_refusals_answer_themselves_apart() {
        // The policy, the host key and the store are three different **decisions** and
        // a person who is told "not stored" has to know which one it was: the way out
        // of a `never` profile is a setting, the way out of a first host key is to
        // connect once more, and the way out of a locked vault is the master password.
        let store = Arc::new(RefusingStore {
            reason: SecretError::Locked("the vault is locked".into()),
        }) as Arc<dyn SecretStore>;
        let (policy, _) = commit(Arc::clone(&store), PasswordPolicy::Never, true, false);
        let (host_key, _) = commit(Arc::clone(&store), PasswordPolicy::Always, true, true);
        let (fault, _) = commit(Arc::clone(&store), PasswordPolicy::Always, true, false);
        assert!(
            matches!(policy, PasswordSaveReport::PolicyNever { .. }),
            "{policy:?}"
        );
        assert!(
            matches!(host_key, PasswordSaveReport::RefusedHostKey { .. }),
            "{host_key:?}"
        );
        assert!(
            matches!(fault, PasswordSaveReport::StoreFailed { .. }),
            "{fault:?}"
        );
        assert!(store.list().expect("the store reads").is_empty());
        // And every one of them is worth saying — the person ticked the box.
        for report in [&policy, &host_key, &fault] {
            assert!(
                report.worth_saying(),
                "{report:?} is a refusal the person asked about"
            );
            assert!(
                report.to_string().contains("kept for this session only"),
                "{report} does not say what the answer still is good for"
            );
        }
    }

    #[test]
    fn an_unticked_box_and_a_connect_that_asked_for_nothing_are_not_news() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new()) as Arc<dyn SecretStore>;
        let (declined, cache) = commit(Arc::clone(&store), PasswordPolicy::Always, false, false);
        assert!(
            matches!(declined, PasswordSaveReport::SessionOnly { .. }),
            "{declined:?}"
        );
        assert!(
            !declined.worth_saying(),
            "the person did not ask for a store"
        );
        assert!(
            cache.get(&key()).is_some(),
            "declining keeps the answer for this session"
        );

        // Nothing parked: the connect never asked for a secret (an agent or key hop),
        // so the strip stays out of it.
        let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
        let (_source, outcome) = KeyringPasswordSource::new(
            Arc::clone(&store),
            PasswordPolicy::Always,
            Arc::clone(&cache),
            Arc::new(AskerThatCancels),
            Arc::new(|| false),
        );
        assert_eq!(outcome.connected(), PasswordSaveReport::Nothing);
        assert!(
            outcome.save_reports().is_empty(),
            "a connect that parked nothing leaves a sentence behind"
        );
    }

    #[test]
    fn the_reports_are_read_once_and_a_clone_of_the_handle_reads_them() {
        // The front end holds a **clone** of the handle (the source is moved into the
        // connect), and for a chain the core calls `connected` where the caller cannot
        // reach the return value — so the report travels on the handle and is drained
        // once, the way the status strip needs it.
        let store = Arc::new(RefusingStore {
            reason: SecretError::Denied,
        }) as Arc<dyn SecretStore>;
        let (_source, outcome) = KeyringPasswordSource::new(
            Arc::clone(&store),
            PasswordPolicy::Always,
            Arc::new(SessionCache::new(Duration::from_secs(900))),
            Arc::new(AskerThatCancels),
            Arc::new(|| false),
        );
        let reader = outcome.clone();
        outcome.park(&key(), &Secret::new("hunter2"), true);
        outcome.connected();
        let read = reader.save_reports();
        assert_eq!(
            read.len(),
            1,
            "the clone of the handle did not see the commit"
        );
        assert!(matches!(
            &read[0],
            PasswordSaveReport::StoreFailed { reason, .. } if !reason.is_empty()
        ));
        assert!(
            reader.save_reports().is_empty(),
            "a second read repeats the sentence"
        );
    }

    #[test]
    fn the_report_never_carries_the_password() {
        // The parked answer is the thing that must not be in any of them, and the
        // store's own message is the thing the person needs — which is why
        // `SecretError`'s `Display` names the operation, the place and the cause, and
        // never a value.
        let store = Arc::new(RefusingStore {
            reason: SecretError::Backend(
                "vault.dat could not be written: permission denied (os error 13)".into(),
            ),
        }) as Arc<dyn SecretStore>;
        let (report, _cache) = commit(store, PasswordPolicy::Always, true, false);
        let said = report.to_string();
        assert!(said.contains("permission denied"), "{said}");
        for text in [said, format!("{report:?}")] {
            assert!(
                !text.contains("hunter2"),
                "the answer reached the report: {text}"
            );
        }
    }
}
