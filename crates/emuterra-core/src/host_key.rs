//! The design's decision, cell by cell: [`KnownHostsVerifier`]. [`KnownHostsVerifier`].
//!
//! This file is the part above it: **what to do with that answer**, and `StrictHostKeyChecking` is
//! what turns an answer into a decision.
//!
//! ## The whole table, and where each row is decided
//!
//! `StrictHostKeyChecking` (from `ssh/config`, resolved by `sshconf`) against what
//! the store said:
//!
//! | Store | `yes` | `ask` | `accept-new` | `no` |
//! |---|---|---|---|---|
//! | **Match** | pass | pass | pass | pass |
//! | **Unknown** | refuse, no dialog | the decider | accept + store | accept + store, with a warning |
//! | **Changed** | decider; **Replace** or refuse | decider; **Replace** or refuse | decider; **Replace** or refuse | decider; **Replace**, **Connect anyway**, or refuse |
//! | **Revoked** | refuse | refuse | refuse | refuse |
//!
//! * So `yes` + `Unknown` refuses **without consulting the decider**, which is also the only
//!   reading under which `yes` means anything at all: a dialog the program may skip by policy is a
//!   dialog that is not a policy.
//! * Both halves are here: [`ChangedRequest::can_connect_anyway`] is what the dialog reads to
//!   decide whether to draw the button, and a scripted decider that answers `ConnectAnyway` anyway
//!   is **refused** — a UI that shows a button the policy forbids must not be able to use it by
//!   showing it.
//! * **A changed key is refused outright under `yes` and `accept-new`**, with no dialog and no
//!   decider call: OpenSSH does the same, and a profile that says `StrictHostKeyChecking yes` must
//!   not be defeated by an inattentive "yes". `Replace` is honoured only under `ask` and `no` (the
//!   old line stays as a dated comment); to change the key under a strict policy the person edits
//!   `known_hosts`.
//! * **A `@revoked` key is refused in every policy, with no override.**
//!
//! ## A certificate is a **match**, or it is a refusal
//!
//! A server may present an OpenSSH **certificate** instead of a plain key, and
//! a `known_hosts` `@cert-authority` line is the file's promise about it: "a
//! certificate this authority signed for this host is trusted". The certificate
//! is decided **before** the plain-key lookup, because the file has an opinion
//! about this host and a certificate that does not satisfy that opinion must
//! not fall through to "unknown" — which would offer to trust the key **inside**
//! the certificate.
//!
//! Three rules, and the first is the one that matters:
//!
//! * **The key in the file and the key that signed the certificate must be the
//!   same key.** A certificate carries its own CA key, so checking its
//!   signature against *that* key proves nothing at all — a certificate signed
//!   by anybody would pass. The comparison is on the key data
//!   (`known_hosts::Entry::same_key_as_signature_key`), and only after it
//!   holds is the signature looked at, against the CA **in the file**.
//! * **A valid certificate is a match**: no dialog, and **nothing is written**.
//!   Writing the key inside the certificate would leave a plain-key line
//!   behind, and a plain key presented later would match that line — a
//!   downgrade from "signed by this authority" to "any key at all".
//! * **A refused certificate is [`HostKeyRejection::Policy`]**, like a revoked
//!   key: no policy has an override for it, and the reason is in
//!   [`RefusalReason::Certificate`].
//!
//! A certificate with **no** covering `@cert-authority` line is not the file's
//! business: the plain-key lookup answers it as it always did.
//!
//! ## `/dev/null` is a profile, not a path
//!
//! `UserKnownHostsFile /dev/null` means known_hosts "is not used for that profile" and the UI shows
//! "host identification disabled". Nothing in this file writes such a path, and nothing reads one
//! either. What it does is change the **reason** a refusal carries: with the store off, `yes` +
//! unknown host is not "you did not confirm it" but "this profile does not identify hosts at all",
//! and the second is the one a person can act on. That is what
//! [`HostKeyRejection::HostIdentificationDisabled`] is for, and it is the only place in the crate
//! that produces it.
//!
//! ## A store that cannot be read refuses the connection
//!
//! `KnownHosts::load` skips a file that is not there and **fails** on one it cannot read. Failing
//! open here would be `AcceptAnyHostKey` with extra steps: a `known_hosts` on a mount that is not
//! there yet, or a file this user may not read, would silently turn "do I know this host" into
//! "no". So the connect is refused, with the file named in the message
//! ([`RefusalReason::StoreUnreadable`]). A missing file is still `Unknown`, which is what an empty
//! trust store is.
//!
//! ## The decider is asked synchronously and the store is read per connect
//!
//! [`HostKeyDecider`] is a plain `&self` method returning a plain answer, because the question is
//! asked **from the connect thread** and the answer has to arrive before the key exchange can
//! finish.
//!
//! The store is loaded **inside `verify`** rather than in `new`, once per connect,
//! for two reasons: `KnownHosts::load` skips missing files, so a store that is
//! created by this very connect is readable on the next one; and another program
//! (an `ssh` in a terminal, a `ssh-keyscan`) may have written to the file since —
//! holding a snapshot from `new` would make the trust decision depend on when the
//! object was built.
//!
//! ## Who calls this, and what it hands back
//!
//! As **both** front-ends build it, and neither one passes
//! [`AcceptAnyHostKey`](emuterra_sshcore::AcceptAnyHostKey) any more:
//!
//! * `emuterra-ui`'s `connect::open_with_known_hosts` — the **product**. Its decider
//!   is [`crate`]'s caller `BridgeDecider`, which parks the connect thread on the
//!   window's prompt bridge and answers with `UnknownDecision::TrustAndSave` /
//!   `ConnectOnce` / `Cancel` and `ChangedDecision::Replace` / `ConnectAnyway` /
//!   `Cancel`.
//! * `examples/ssh.rs` — the **example**, whose decider is [`NoDecider`]: it connects
//!   on the main thread before the event loop exists, so it has nobody to ask and an
//!   unknown or changed key is refused with the reason printed.
//!
//! What is left for a caller is therefore **nothing about the host key** — the policy, the store
//! and the question are all here.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use emuterra_sshconf::{ResolvedHost, StrictMode};
use emuterra_sshcore::{
    BoxFuture, HostKeyContext, HostKeyEntry, HostKeyRejection, HostKeyVerifier,
};

use crate::known_hosts::{
    expand_home, fingerprint_hex, fingerprint_md5, key_bits, CertificateRefusal,
    CertificateVerdict, KnownHosts, KnownHostsError, Lookup,
};

/// What the person is asked about a host that **no file knows**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownRequest {
    pub host: String,
    pub port: u16,
    /// The key type as the server named it — `ssh-ed25519`, `rsa-sha2-512`, …
    pub algorithm: String,
    /// The design's `SHA256:…`, the form `ssh-keygen -l` prints.
    pub fingerprint_sha256: String,
    /// The design's second spelling, for a note written years ago. Displayed,
    /// never compared.
    pub fingerprint_md5: String,
    /// The design's third form: the key's own bytes in hex, in groups of eight
    /// hex digits. Displayed, never compared — and **not** a third digest: the
    /// two lines above are two spellings of one fingerprint, and this is the
    /// key the fingerprint is computed over.
    pub fingerprint_hex: String,
    /// The design's "length": the key's length in bits, or `None` for a key
    /// of a kind this build cannot measure.
    pub bits: Option<u32>,
    /// The policy in force, so a dialog can say why it is being asked at all.
    pub strict: StrictMode,
    /// Whether "Trust and connect" can **write** anywhere: `ssh.store_known_hosts`,
    /// and a `UserKnownHostsFile /dev/null` or a list with no writable file in it.
    ///
    /// A button that cannot do what it says is worse than a sentence saying it
    /// cannot be done, so the request carries the answer rather than leaving the
    /// dialog to guess.
    pub can_store: bool,
}

/// The three answers the design gives for a host nobody has recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownDecision {
    /// "Trust and remember": write it to the user's file, then connect.
    TrustAndSave,
    /// "Trust only for this session": connect, write nothing.
    ConnectOnce,
    /// Refuse. The default a dialog opens on.
    Cancel,
}

/// What the person is asked about a host that is recorded with a **different** key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedRequest {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    /// The key the server offered.
    pub fingerprint_sha256: String,
    pub fingerprint_md5: String,
    /// The design's third form: the offered key's own bytes in hex.
    pub fingerprint_hex: String,
    /// The design's "length": the offered key's length in bits.
    pub bits: Option<u32>,
    /// The recorded key, and **where** it is: a person comparing fingerprints needs
    /// to know which file to open, and a profile that has eight included configs
    /// has only one answer to "which one says this".
    pub recorded_file: PathBuf,
    pub recorded_line: usize,
    pub recorded_fingerprint_sha256: String,
    pub recorded_fingerprint_md5: String,
    /// The recorded key's own bytes in hex.
    pub recorded_fingerprint_hex: String,
    /// The recorded key's length in bits.
    pub recorded_bits: Option<u32>,
    pub strict: StrictMode,
    /// Whether "Connect anyway" may be offered at all: **only** under `no`.
    /// See the module docs; the verifier refuses the answer as well as withholding
    /// the button.
    pub can_connect_anyway: bool,
}

/// The three answers for a changed key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangedDecision {
    /// Replace the recorded key — the old line stays as a **dated comment**
    /// and the new key follows it — and connect.
    Replace,
    /// `accept-and-log`: connect **without** trusting the key. Nothing
    /// is written to `known_hosts`, and password / keyboard-interactive
    /// authentication is withheld for this connect
    /// ([`KnownHostsVerifier::unconfirmed_key_change`]), as OpenSSH does under
    /// `StrictHostKeyChecking no`. Refused under `yes` and `accept-new`.
    AcceptAndLog,
    /// Connect without changing the file. Accepted **only** under
    /// [`StrictMode::No`].
    ConnectAnyway,
    /// Refuse — the design's "by default: refused".
    Cancel,
}

/// The two questions this file asks somebody.
///
/// `Send + Sync` because the decider lives inside an `Arc<dyn HostKeyDecider>`
/// in a type that a connect worker shares between a thread and the window.
pub trait HostKeyDecider: Send + Sync {
    fn unknown(&self, request: &UnknownRequest) -> UnknownDecision;

    fn changed(&self, request: &ChangedRequest) -> ChangedDecision;
}

/// A decider for a caller with nobody to ask — the CLI, a test, a batch connect.
///
/// It answers `Cancel` to both questions, and that is the **only** safe default: a
/// decider that was not told what to answer must not answer the one that connects.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDecider;

impl HostKeyDecider for NoDecider {
    fn unknown(&self, _request: &UnknownRequest) -> UnknownDecision {
        UnknownDecision::Cancel
    }

    fn changed(&self, _request: &ChangedRequest) -> ChangedDecision {
        ChangedDecision::Cancel
    }
}

/// Why the last verification refused, for the caller that has to show it.
///
/// [`HostKeyRejection`] is four words wide on purpose: `sshcore` must not know what
/// a `known_hosts` file is, and it does not depend on `sshconf` either. The two
/// fingerprints and the `file:line` therefore have nowhere to live **there**, and
/// this is where they come back to the person being refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub reason: RefusalReason,
    /// One sentence, already phrased for a status bar.
    pub detail: String,
}

/// The reason behind a refusal, as data — so a test can ask "was it the revocation
/// or the policy?" without matching on an English sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusalReason {
    /// No file has this host and nobody confirmed it.
    Unknown { host: String, port: u16 },
    /// The same, **and** this profile's `UserKnownHostsFile` is `/dev/null`: there
    /// is nothing to confirm against and nothing to remember it in. This is the one
    /// answer [`HostKeyRejection::HostIdentificationDisabled`] is for.
    IdentificationDisabled { host: String, port: u16 },
    /// A recorded key that the server did not offer.
    Changed {
        host: String,
        port: u16,
        fingerprint_sha256: String,
        recorded_fingerprint_sha256: String,
        file: PathBuf,
        line: usize,
    },
    /// The key offered is on an `@revoked` line. No policy overrides this one.
    Revoked {
        host: String,
        port: u16,
        fingerprint_sha256: String,
        file: PathBuf,
        line: usize,
    },
    /// A `known_hosts` file exists and cannot be read, so no trust decision can be
    /// made from it. `file` is `None` only for [`KnownHostsError::NoEntropy`], which
    /// happens before a path is chosen.
    StoreUnreadable {
        file: Option<PathBuf>,
        detail: String,
    },
    /// A **certificate** was offered and refused: the file has a
    /// `@cert-authority` line for this host, and the certificate did not
    /// satisfy it.
    ///
    /// The reason is carried as data because "the certificate was refused" and
    /// "the certificate was signed by somebody else" are two different news,
    /// and a person reading one of them has to be able to tell which happened.
    Certificate {
        host: String,
        port: u16,
        /// The `@cert-authority` line the decision was taken against.
        file: PathBuf,
        line: usize,
        reason: CertificateRefusal,
    },
}

impl Refusal {
    /// The `sshcore` rejection this maps to.
    ///
    /// `Revoked` and `StoreUnreadable` are [`HostKeyRejection::Policy`] — the
    /// variant whose doc says "the verifier refused **without a reason that may be
    /// shown**", which is exactly the situation: the reason is in
    /// [`Refusal::reason`], where the caller can do something with it. Reporting a
    /// revoked key as `Changed` would put "the host key has changed since it was
    /// last accepted" into a status bar for a key that was **withdrawn on purpose**.
    ///
    /// A refused **certificate** is `Policy` for the same reason: it is not a
    /// changed key and it is not an unknown key, and no policy has an override
    /// for it — the file has an opinion about this host and the certificate did
    /// not satisfy it.
    pub fn rejection(&self) -> HostKeyRejection {
        match self.reason {
            RefusalReason::Changed { .. } => HostKeyRejection::Changed,
            RefusalReason::Unknown { .. } => HostKeyRejection::Untrusted,
            RefusalReason::IdentificationDisabled { .. } => {
                HostKeyRejection::HostIdentificationDisabled
            }
            RefusalReason::Revoked { .. }
            | RefusalReason::StoreUnreadable { .. }
            | RefusalReason::Certificate { .. } => HostKeyRejection::Policy,
        }
    }
}

/// The verifier: the design's table, one `verify` per connect.
pub struct KnownHostsVerifier {
    policy: StrictMode,
    /// `ssh.store_known_hosts`, passed in by the caller: the design keeps the
    /// value in `emuterra-session`'s schema, and this crate must not depend on
    /// it.
    store_known_hosts: bool,
    /// `HashKnownHosts`, from the same config.
    hashed: bool,
    /// Every file to read, in the design's order: the profile's
    /// `UserKnownHostsFile` first, then `GlobalKnownHostsFile`. `~/` expanded
    /// here and nowhere else, because [`ResolvedHost::known_hosts_files`] keeps
    /// it as written.
    read_files: Vec<PathBuf>,
    /// The file a new key is **written** to: the first user file that is not
    /// `/dev/null`. `None` means nothing can be stored for this profile, and
    /// [`UnknownRequest::can_store`] says so rather than letting a dialog offer a
    /// button that does nothing.
    write_file: Option<PathBuf>,
    /// Whether the profile turned the store off entirely.
    store_disabled: bool,
    decider: Arc<dyn HostKeyDecider>,
    refusal: Mutex<Option<Refusal>>,
    /// The design: "**Never** is a password stored when `StrictHostKeyChecking` was
    /// confirmed only just now in that session". "**Never** is a password stored
    /// when `StrictHostKeyChecking` was confirmed only just now in that session".
    /// Set whenever this verifier accepted a key it did **not** find recorded and
    /// matching — the Unknown branch and the Changed branch, not the Match one,
    /// where the person confirmed nothing.
    accepted_new_key: AtomicBool,
    /// Whether a person confirmed that key and it was written down.
    confirmed_new_key: AtomicBool,
    /// A changed key was accepted without a confirmation (`accept-and-log`).
    unconfirmed_key_change: AtomicBool,
}

impl KnownHostsVerifier {
    /// Builds the verifier for one connect.
    ///
    /// `resolved` is the host's own resolution, so the policy, the file list and
    /// `HashKnownHosts` are per host — which is the whole point of reading them out
    /// of `ssh/config` rather than out of a settings key.
    ///
    /// It does not read the files: see the module docs for why `verify` does, and
    /// why a store that cannot be read refuses the connect instead of being
    /// reported here.
    pub fn new(
        resolved: &ResolvedHost,
        store_known_hosts: bool,
        decider: Arc<dyn HostKeyDecider>,
    ) -> Self {
        let read_files: Vec<PathBuf> = resolved
            .known_hosts_files
            .iter()
            .chain(resolved.global_known_hosts_files.iter())
            .map(|raw| expand_home(raw))
            .collect();

        // The **user's** file is the first one that can hold a key.
        let write_file = resolved
            .known_hosts_files
            .iter()
            .map(|raw| expand_home(raw))
            .find(|path| !is_null_device(path));

        Self {
            policy: resolved.strict_host_key_checking,
            store_known_hosts,
            hashed: resolved.hash_known_hosts,
            read_files,
            write_file: write_file.clone().filter(|_| store_known_hosts),
            store_disabled: resolved
                .known_hosts_files
                .iter()
                .all(|raw| is_null_device(&expand_home(raw))),
            decider,
            refusal: Mutex::new(None),
            accepted_new_key: AtomicBool::new(false),
            confirmed_new_key: AtomicBool::new(false),
            unconfirmed_key_change: AtomicBool::new(false),
        }
    }

    /// Whether this connect accepted a host key nobody had recorded before.
    ///
    /// It is deliberately sticky: the flag answers "may a password be stored for
    /// this session", and the session is not over because one key matched.
    pub fn accepted_new_key(&self) -> bool {
        self.accepted_new_key.load(Ordering::SeqCst)
    }

    /// Whether a **person** confirmed the new key and it is now in the
    /// known-hosts file, so the next connect is checked against it. A key that a
    /// policy accepted, or that could not be written, is not confirmed.
    pub fn confirmed_new_key(&self) -> bool {
        self.confirmed_new_key.load(Ordering::SeqCst)
    }

    /// Whether this connect continued past a changed key that nobody confirmed
    /// (`accept-and-log`): the authentication must not send a secret.
    pub fn unconfirmed_key_change(&self) -> bool {
        self.unconfirmed_key_change.load(Ordering::SeqCst)
    }

    /// Whether this profile turns host identification off (`UserKnownHostsFile
    /// /dev/null`). the design's last row: the UI shows "host identification
    /// disabled" ⚠.
    pub fn store_disabled(&self) -> bool {
        self.store_disabled
    }

    /// The files that are read, in order. For a message about what was consulted.
    pub fn read_files(&self) -> &[PathBuf] {
        &self.read_files
    }

    /// The file a new key would be written to, if there is one.
    pub fn write_file(&self) -> Option<&Path> {
        self.write_file.as_deref()
    }

    /// The last refusal, with the sentence to show for it. `None` when the last
    /// verification passed, and after a new one starts.
    pub fn last_refusal(&self) -> Option<Refusal> {
        self.refusal
            .lock()
            .expect("the refusal lock is poisoned only by a panic inside this file")
            .clone()
    }

    /// The whole table, for one key.
    fn decide(
        &self,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
    ) -> Result<(), HostKeyRejection> {
        // Read per connect, not per object: the file may have been created by the
        // previous connect, or written by an `ssh` running in another terminal.
        // A file that is *not there* is skipped by `load` — that is an empty store,
        // not a failure. A file that *cannot be read* is a refusal (module docs).
        let mut store = match KnownHosts::load(&self.read_files) {
            Ok(store) => store,
            Err(source) => return Err(self.refuse_unreadable(source)),
        };
        // A verification that has begun has not refused anything yet; the previous
        // refusal of this verifier (a reused object in a test, a retried connect in
        // a window) must not be reported for this key.
        *self
            .refusal
            .lock()
            .expect("the refusal lock is poisoned only by a panic inside this file") = None;

        // A **certificate** is decided before the plain-key lookup, and the
        // order matters: a `@cert-authority` line that covers this host is the
        // file's opinion about this host, so a certificate that does not
        // satisfy that opinion is refused — it does not fall through to
        // "unknown", which would offer to trust the key **inside** the
        // certificate.
        //
        // A certificate with **no** covering CA line is not this file's
        // business, and the plain-key lookup below answers it as it always
        // did.
        if let Some(certificate) = key.certificate.as_ref() {
            if let Some(verdict) = store.lookup_certificate(context.host, context.port, certificate)
            {
                return match verdict {
                    // A valid certificate is a **match**: no dialog, and
                    // **nothing is written**. Writing the key inside the
                    // certificate would leave a plain-key line behind, and a
                    // plain key presented later would match that line — a
                    // downgrade from "signed by this CA" to "any key at all".
                    CertificateVerdict::Trusted { .. } => Ok(()),
                    CertificateVerdict::Refused { file, line, reason } => {
                        Err(self.refuse_certificate(context, file, line, reason))
                    }
                };
            }
        }

        match store.lookup(context.host, context.port, key) {
            Lookup::Match { .. } => Ok(()),
            Lookup::Revoked { file, line } => Err(self.refuse_revoked(context, key, file, line)),
            Lookup::Changed {
                file,
                line,
                old_fingerprint,
                old_fingerprint_md5,
                old_fingerprint_hex,
                old_bits,
            } => self.decide_changed(
                &mut store,
                context,
                key,
                file,
                line,
                old_fingerprint,
                old_fingerprint_md5,
                old_fingerprint_hex,
                old_bits,
            ),
            Lookup::Unknown => self.decide_unknown(&mut store, context, key),
        }
    }

    /// The design's rows three to five: no file has this host.
    fn decide_unknown(
        &self,
        store: &mut KnownHosts,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
    ) -> Result<(), HostKeyRejection> {
        let request = self.unknown_request(context, key);
        match self.policy {
            // The dialog does not appear (module docs), so the decider is not
            // consulted at all.
            StrictMode::Yes => Err(if self.store_disabled {
                self.refuse_disabled(context, key)
            } else {
                self.refuse_unknown(context, key, "no one confirmed it")
            }),
            // "Trust and remember / Trust only for this session", with the dialog
            // opening on Cancel.
            StrictMode::Ask => match self.decider.unknown(&request) {
                UnknownDecision::TrustAndSave => {
                    let stored = self.store_key(store, context, key);
                    self.confirmed_new_key.store(stored, Ordering::SeqCst);
                    self.mark_new_key();
                    Ok(())
                }
                UnknownDecision::ConnectOnce => {
                    self.mark_new_key();
                    Ok(())
                }
                UnknownDecision::Cancel => {
                    Err(self.refuse_unknown(context, key, "it was declined"))
                }
            },
            // `accept-new`: the name says what it does — a key nobody has is new, and
            // it is stored without asking. A key that **changed** is not new, and
            // this policy says nothing about it, so it goes to the decider below.
            StrictMode::AcceptNew => {
                self.store_key(store, context, key);
                self.mark_new_key();
                Ok(())
            }
            // TOFU, "with a warning in the log".
            StrictMode::No => {
                tracing::warn!(
                    host = %context.host,
                    port = context.port,
                    fingerprint = %key.fingerprint_sha256,
                    "the host key was accepted without confirmation (StrictHostKeyChecking no)"
                );
                self.store_key(store, context, key);
                self.mark_new_key();
                Ok(())
            }
        }
    }

    /// The design's second row: the host is recorded with a different key.
    #[allow(
        clippy::too_many_arguments,
        reason = "the values are the fields `Lookup::Changed` carries, and a struct here would be a copy of `ChangedRequest` with most of them filled in"
    )]
    fn decide_changed(
        &self,
        store: &mut KnownHosts,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
        file: PathBuf,
        line: usize,
        old_fingerprint: String,
        old_fingerprint_md5: String,
        old_fingerprint_hex: String,
        old_bits: Option<u32>,
    ) -> Result<(), HostKeyRejection> {
        let request = ChangedRequest {
            host: context.host.to_string(),
            port: context.port,
            algorithm: key.algorithm.clone(),
            fingerprint_sha256: key.fingerprint_sha256.clone(),
            fingerprint_md5: fingerprint_md5(key),
            fingerprint_hex: fingerprint_hex(key),
            bits: key_bits(key),
            recorded_file: file.clone(),
            recorded_line: line,
            recorded_fingerprint_sha256: old_fingerprint.clone(),
            recorded_fingerprint_md5: old_fingerprint_md5,
            recorded_fingerprint_hex: old_fingerprint_hex,
            recorded_bits: old_bits,
            strict: self.policy,
            can_connect_anyway: self.policy == StrictMode::No,
        };
        // OpenSSH parity: `yes` and `accept-new` refuse a changed key
        // without asking, so neither the dialog nor `accept-and-log` can
        // turn a MITM key into a trusted one under a strict policy.
        if matches!(self.policy, StrictMode::Yes | StrictMode::AcceptNew) {
            return Err(self.refuse_changed(
                context,
                key,
                &file,
                line,
                &old_fingerprint,
                "StrictHostKeyChecking refuses a changed key; edit the known_hosts line yourself if the change is expected",
            ));
        }
        match self.decider.changed(&request) {
            ChangedDecision::Replace => {
                // The one answer honoured under every policy (module docs). If the
                // file cannot be rewritten the key did **not** get replaced, and
                // connecting would claim a trust decision nobody made.
                match store.replace(&file, line, key) {
                    Ok(_) => {
                        self.confirmed_new_key.store(true, Ordering::SeqCst);
                        self.mark_new_key();
                        Ok(())
                    }
                    Err(source) => Err(self.refuse_changed(
                        context,
                        key,
                        &file,
                        line,
                        &old_fingerprint,
                        &format!("the recorded line could not be rewritten: {source}"),
                    )),
                }
            }
            ChangedDecision::AcceptAndLog => {
                tracing::warn!(
                    host = %context.host,
                    port = context.port,
                    recorded_fingerprint = %old_fingerprint,
                    fingerprint = %key.fingerprint_sha256,
                    "a changed host key was accepted by the accept-and-log opt-in; \
                     the key is not trusted and no password is sent"
                );
                self.mark_new_key();
                self.unconfirmed_key_change.store(true, Ordering::SeqCst);
                Ok(())
            }
            ChangedDecision::ConnectAnyway if request.can_connect_anyway => {
                tracing::warn!(
                    host = %context.host,
                    port = context.port,
                    recorded_fingerprint = %old_fingerprint,
                    fingerprint = %key.fingerprint_sha256,
                    "a changed host key was accepted without confirmation \
                     (StrictHostKeyChecking no)"
                );
                // Appended, **not** written over the old line: the old key is the
                // evidence of what changed, and a file holding both still answers
                // "Match" on the next connect (`lookup` searches every line, so a
                // later match wins over an earlier mismatch).
                self.store_key(store, context, key);
                self.mark_new_key();
                Ok(())
            }
            ChangedDecision::ConnectAnyway => Err(self.refuse_changed(
                context,
                key,
                &file,
                line,
                &old_fingerprint,
                "the policy does not allow connecting anyway",
            )),
            ChangedDecision::Cancel => Err(self.refuse_changed(
                context,
                key,
                &file,
                line,
                &old_fingerprint,
                "it was declined",
            )),
        }
    }

    fn unknown_request(&self, context: HostKeyContext<'_>, key: &HostKeyEntry) -> UnknownRequest {
        UnknownRequest {
            host: context.host.to_string(),
            port: context.port,
            algorithm: key.algorithm.clone(),
            fingerprint_sha256: key.fingerprint_sha256.clone(),
            fingerprint_md5: fingerprint_md5(key),
            fingerprint_hex: fingerprint_hex(key),
            bits: key_bits(key),
            strict: self.policy,
            can_store: self.write_file.is_some(),
        }
    }

    /// The design's "Trust and remember": one line appended to the user's file.
    ///
    /// **Not being able to store is a warning, not a refusal.** The person said
    /// connect; a read-only file, `ssh.store_known_hosts false` or `/dev/null` is a
    /// reason the key will be asked about again next week, not a reason to stop
    /// them now. The warning says which of the three it was, because "the key was
    /// not remembered" with no reason is the sentence that teaches people to ignore
    /// warnings.
    fn store_key(
        &self,
        store: &mut KnownHosts,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
    ) -> bool {
        let Some(file) = &self.write_file else {
            tracing::warn!(
                host = %context.host,
                port = context.port,
                store_known_hosts = self.store_known_hosts,
                store_disabled = self.store_disabled,
                "the host key was accepted but not stored: this profile has nowhere to store it"
            );
            return false;
        };
        if let Err(source) = store.append(file, context.host, context.port, key, self.hashed) {
            tracing::warn!(
                host = %context.host,
                port = context.port,
                file = %file.display(),
                "the host key was accepted but could not be written: {source}"
            );
            return false;
        }
        true
    }

    fn mark_new_key(&self) {
        self.accepted_new_key.store(true, Ordering::SeqCst);
    }

    /// Records a refusal and hands back the `sshcore` rejection for it.
    fn refuse(&self, refusal: Refusal) -> HostKeyRejection {
        let rejection = refusal.rejection();
        *self
            .refusal
            .lock()
            .expect("the refusal lock is poisoned only by a panic inside this file") =
            Some(refusal);
        rejection
    }

    fn refuse_unknown(
        &self,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
        why: &str,
    ) -> HostKeyRejection {
        self.refuse(Refusal {
            reason: RefusalReason::Unknown {
                host: context.host.to_string(),
                port: context.port,
            },
            detail: format!(
                "no known_hosts file has {host}:{port}; the key offered is {key_type} \
                 {fingerprint} and {why}",
                host = context.host,
                port = context.port,
                key_type = key.algorithm,
                fingerprint = key.fingerprint_sha256,
            ),
        })
    }

    fn refuse_disabled(&self, context: HostKeyContext<'_>, key: &HostKeyEntry) -> HostKeyRejection {
        self.refuse(Refusal {
            reason: RefusalReason::IdentificationDisabled {
                host: context.host.to_string(),
                port: context.port,
            },
            detail: format!(
                "this profile sets UserKnownHostsFile to /dev/null, so {host}:{port} is not \
                 identified at all; the key offered is {key_type} {fingerprint}",
                host = context.host,
                port = context.port,
                key_type = key.algorithm,
                fingerprint = key.fingerprint_sha256,
            ),
        })
    }

    fn refuse_changed(
        &self,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
        file: &Path,
        line: usize,
        recorded_fingerprint: &str,
        why: &str,
    ) -> HostKeyRejection {
        self.refuse(Refusal {
            reason: RefusalReason::Changed {
                host: context.host.to_string(),
                port: context.port,
                fingerprint_sha256: key.fingerprint_sha256.clone(),
                recorded_fingerprint_sha256: recorded_fingerprint.to_string(),
                file: file.to_path_buf(),
                line,
            },
            detail: format!(
                "HOST KEY CHANGED for {host} ({host}:{port}) — this can be an attack. \
                 Stored key {recorded} ({file}:{line}); the server offered {offered}; {why}",
                host = context.host,
                port = context.port,
                file = file.display(),
                recorded = recorded_fingerprint,
                offered = key.fingerprint_sha256,
            ),
        })
    }

    fn refuse_revoked(
        &self,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
        file: PathBuf,
        line: usize,
    ) -> HostKeyRejection {
        self.refuse(Refusal {
            reason: RefusalReason::Revoked {
                host: context.host.to_string(),
                port: context.port,
                fingerprint_sha256: key.fingerprint_sha256.clone(),
                file: file.clone(),
                line,
            },
            detail: format!(
                "the key offered by {host}:{port} ({offered}) is marked @revoked in \
                 {file}:{line}; a revoked key is refused under every \
                 StrictHostKeyChecking",
                host = context.host,
                port = context.port,
                offered = key.fingerprint_sha256,
                file = file.display(),
            ),
        })
    }

    fn refuse_unreadable(&self, source: KnownHostsError) -> HostKeyRejection {
        self.refuse(Refusal {
            reason: RefusalReason::StoreUnreadable {
                file: source.file().map(Path::to_path_buf),
                detail: source.to_string(),
            },
            detail: format!(
                "{source}; a known_hosts that cannot be read cannot say whether this host \
                 is known"
            ),
        })
    }

    /// A certificate the file's `@cert-authority` line does not cover.
    ///
    /// The sentence says **which** line and **why**, because "the certificate
    /// was refused" on its own tells a person nothing they can act on: the
    /// two common causes are a certificate signed by somebody else and a
    /// certificate that has expired, and they are fixed in different ways.
    fn refuse_certificate(
        &self,
        context: HostKeyContext<'_>,
        file: PathBuf,
        line: usize,
        reason: CertificateRefusal,
    ) -> HostKeyRejection {
        let detail = match &reason {
            CertificateRefusal::ForeignAuthority { expected, offered } => format!(
                "the certificate offered by {host}:{port} was signed by {offered}, and the \
                 @cert-authority line at {file}:{line} trusts {expected}; a certificate is \
                 trusted only when the key that signed it is the key in the file",
                host = context.host,
                port = context.port,
                offered = offered,
                file = file.display(),
                line = line,
                expected = expected,
            ),
            CertificateRefusal::Invalid { detail } => format!(
                "the certificate offered by {host}:{port} did not validate ({detail}); the \
                 @cert-authority line at {file}:{line} trusts it only while it is valid",
                host = context.host,
                port = context.port,
                detail = detail,
                file = file.display(),
                line = line,
            ),
            CertificateRefusal::NotAHost => format!(
                "the certificate offered by {host}:{port} is not a host certificate; the \
                 @cert-authority line at {file}:{line} trusts host certificates",
                host = context.host,
                port = context.port,
                file = file.display(),
                line = line,
            ),
            CertificateRefusal::HostNotAPrincipal { host: offered_host } => format!(
                "the certificate offered by {host}:{port} is not valid for {offered_host}; \
                 the @cert-authority line at {file}:{line} trusts it only for the \
                 principals it names",
                host = context.host,
                port = context.port,
                offered_host = offered_host,
                file = file.display(),
                line = line,
            ),
            CertificateRefusal::UnknownCriticalOptions => format!(
                "the certificate offered by {host}:{port} carries critical options that are \
                 not understood; the @cert-authority line at {file}:{line} trusts it only \
                 while every critical option is understood",
                host = context.host,
                port = context.port,
                file = file.display(),
                line = line,
            ),
            CertificateRefusal::Revoked => format!(
                "the certificate offered by {host}:{port} was signed by a key that is \
                 revoked at {file}:{line}; a revoked key is refused whatever else the \
                 file says",
                host = context.host,
                port = context.port,
                file = file.display(),
                line = line,
            ),
        };
        self.refuse(Refusal {
            reason: RefusalReason::Certificate {
                host: context.host.to_string(),
                port: context.port,
                file,
                line,
                reason,
            },
            detail,
        })
    }
}

impl HostKeyVerifier for KnownHostsVerifier {
    /// The decision is taken **here**, synchronously, and the future only carries
    /// the answer.
    ///
    /// Two reasons, and the first is the one that matters: [`HostKeyDecider`] is a
    /// blocking `&self` call, so there is nothing in this verifier that is async,
    /// and a future that deferred the work would have said otherwise for no reason.
    /// The second is the signature: `verify` borrows the `HostKeyContext` (which
    /// borrows the caller's `&str`) for as long as `&self` is borrowed, so a future
    /// holding either one cannot be built at all. Owning the answer sidesteps both.
    fn verify(
        &self,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
    ) -> BoxFuture<'_, Result<(), HostKeyRejection>> {
        let decided = self.decide(context, key);
        Box::pin(async move { decided })
    }

    fn refusal_detail(&self) -> Option<String> {
        self.last_refusal().map(|refusal| refusal.detail)
    }

    fn unconfirmed_key_change(&self) -> bool {
        KnownHostsVerifier::unconfirmed_key_change(self)
    }
}

/// The design's "UserKnownHostsFile /dev/null" — a profile that identifies
/// nobody.
///
/// The test is on the **name**, exactly as OpenSSH's own is (it compares the
/// configured string against `_PATH_DEV_NULL`), and not on `is_char_device`: that
/// call needs the file to exist, and a `known_hosts` that does not exist yet is
/// the normal case for the very first connect. `nul` is the Windows spelling of
/// the same device and is compared case-insensitively.
///
/// The consequence on a Unix box: a config that says `UserKnownHostsFile nul`
/// (a plausible typo for `null`, and no such file) is read as "identification
/// disabled". That is the wrong answer to a typo, and it is the answer that
/// cannot damage anything: nothing is written, nothing is trusted, and the
/// connect is refused under `yes` — which is where a typo should end anyway.
fn is_null_device(path: &Path) -> bool {
    path == Path::new("/dev/null")
        || path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("nul"))
}
