//! The **key-generation dialog**.
//!
//! ## What it is
//!
//! *Tools → Generate a key…*: the panel that makes a key pair — the kind of
//! key, the comment, the passphrase (typed **twice**) and the file the private
//! key is written to.
//!
//! ## The rules, and where each one is
//!
//! * **Three kinds of key, and no DSA.** The list is `ssh.keygen_type`'s own
//!   [`allowed` list](emuterra_session::defaults), read out of the schema — so
//!   a fourth kind in the schema is a kind this panel offers, and a kind this
//!   panel has and the schema does not is a kind nothing else agrees with. DSA
//!   is not offered: OpenSSH has refused DSA keys by default since 7.0 and
//!   removed them from its default build in 9.8, and a panel that offers a key
//!   the server's own tool refuses is a panel that wastes a person's
//!   afternoon.
//! * **The passphrase is typed twice**, in **masked** fields, and the two must
//!   be the same. One field would take a mistyped passphrase for a key that
//!   cannot be opened again.
//! * **An empty passphrase is no passphrase** — the key is written without
//!   one, the way `ssh-keygen` writes a key whose passphrase was left empty.
//! * **The file is never overwritten.** The refusal is in
//!   [`emuterra_core::keygen_file`], and it is checked before the first byte
//!   is written — for the private key *and* for the `.pub` beside it.
//! * **The private key is `0600`**, through `emuterra-fsutil`'s atomic write.
//!
//! ## The passphrase reaches no projection
//!
//! The two fields are [`Field::masked`](crate::field::Field::masked), so the
//! panel's own text (`ModalRow::text`, which is what the window's
//! `modal_lines` and the status strip are built from) shows bullets and not
//! the secret; the request holds a [`Secret`], whose `Debug` is `«redacted»`;
//! and no error of this module carries the passphrase — the refusal says
//! *that* the two do not match and not *what* they are.
//!
//! ## The CLI's half
//!
//! `emt key generate` writes the same pair, in the same place, with the
//! same refusals — the file half is [`emuterra_core::keygen_file`]'s, and
//! the window and the command line call it.

use emuterra_session::tr;
use std::path::PathBuf;

use emuterra_secrets::Secret;
use emuterra_sshcore::keygen::KeyType;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow, SelectOption};

/// The panel's title, and the heading it draws.
pub const TITLE: &str = "keygen-dialog.title";

/// The key of the **kind** row.
pub const KEY_TYPE: &str = "key-type";
/// The key of the **comment** row.
pub const COMMENT: &str = "comment";
/// The key of the **passphrase** row.
pub const PASSPHRASE: &str = "passphrase";
/// The key of the **passphrase confirmation** row.
pub const CONFIRM: &str = "passphrase-confirm";
/// The key of the **file** row.
pub const PATH: &str = "path";

/// The key of the **Generate** button.
pub const GENERATE: &str = "generate";
/// The key of the **Cancel** button.
pub const CANCEL: &str = "cancel";

/// The kinds of key this build offers — **the schema's** list.
///
/// `ssh.keygen_type`'s allowed values, read out of the schema rather than
/// written out here. The schema's list and `emuterra_sshcore`'s `KeyType`
/// agree — a test in `emuterra-sshcore` checks the two — and this panel
/// follows the schema, because the schema is what a person's `settings.toml`
/// may name.
pub fn key_types() -> &'static [&'static str] {
    emuterra_session::defaults::spec_for("ssh.keygen_type")
        .and_then(|s| s.allowed)
        .unwrap_or(&[])
}

/// The kinds of key, as the options of a [`ModalRow::Select`].
pub fn key_type_options() -> Vec<SelectOption> {
    key_types()
        .iter()
        .map(|kind| SelectOption::new(kind, *kind))
        .collect()
}

/// The values the panel starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    /// The kind of key the panel starts on — the schema's `ssh.keygen_type`.
    pub key_type: String,
    /// The comment the panel starts with — `user@host` of this machine.
    pub comment: String,
    /// The file the private key is written to — `~/.ssh/id_<type>`.
    pub path: String,
}

impl Default for Defaults {
    /// The **schema's** defaults, and not a second table of them.
    ///
    /// The kind is `ssh.keygen_type`'s own default, the comment is this
    /// machine's `user@host` and the path is `~/.ssh/id_<kind>` — the two the
    /// shell's `emt key generate` starts with as well, because the two
    /// answers live in one place
    /// ([`emuterra_core::keygen_file`]).
    fn default() -> Self {
        let key_type = emuterra_session::defaults::default_str("ssh.keygen_type").to_string();
        let path = emuterra_core::keygen_file::default_path(&key_type)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        Defaults {
            key_type,
            comment: emuterra_core::keygen_file::default_comment(),
            path,
        }
    }
}

/// What the panel collected.
///
/// ## Why the passphrase is a [`Secret`]
///
/// Because the panel's values are `Vec<(String, String)>` — a list of strings
/// — and a request that carried the passphrase as a `String` would print it
/// in every `Debug`. A `Secret` prints `«redacted»` and has exactly one way
/// out, which is the call that writes the key.
#[derive(Clone, PartialEq, Eq)]
pub struct KeygenRequest {
    /// The kind of key to make.
    pub key_type: KeyType,
    /// The comment written into the public key.
    pub comment: String,
    /// The passphrase, or `None` for a key written without one.
    pub passphrase: Option<Secret>,
    /// Where the private key is written.
    pub path: PathBuf,
}

impl std::fmt::Debug for KeygenRequest {
    /// **Hand-written**, because a derived one would print the passphrase.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeygenRequest")
            .field("key_type", &self.key_type)
            .field("comment", &self.comment)
            .field(
                "passphrase",
                &if self.passphrase.is_some() {
                    "«set»"
                } else {
                    "«none»"
                },
            )
            .field("path", &self.path)
            .finish()
    }
}

/// The panel.
///
/// The **first focusable row** is the kind of key: it is the one value every
/// key has, and a panel whose first keypress goes somewhere else is a panel a
/// person has to hunt in.
pub fn modal(defaults: &Defaults) -> Modal {
    let rows = vec![
        ModalRow::Heading(tr!(TITLE)),
        // The kind of key is a **choice**, not a field to type into: the schema
        // has three names, and a field a person can spell wrong is a field that
        // produces a kind nobody has.
        ModalRow::select(
            KEY_TYPE,
            &tr!("keygen-dialog.kind"),
            key_type_options(),
            &defaults.key_type,
        )
        .unwrap_or_else(|why| {
            // The only way this fails is a default that is not one of the
            // schema's own names — and a panel with no kind of key at all
            // is worse than one that starts on the first name the schema
            // has.
            ModalRow::Text(tr!(
                "keygen-dialog.kind-not-the-schema-s",
                "why" => &why.to_string()
            ))
        }),
        ModalRow::Input {
            key: COMMENT.to_string(),
            label: tr!("keygen-dialog.comment").to_string(),
            field: Field::with_text(&defaults.comment),
        },
        // The passphrase is **masked**: a secret on the screen is a secret in
        // the scrollback of the terminal, and this panel is drawn over one.
        ModalRow::Input {
            key: PASSPHRASE.to_string(),
            label: tr!("keygen-dialog.passphrase").to_string(),
            field: Field::with_text("").masked(true),
        },
        ModalRow::Input {
            key: CONFIRM.to_string(),
            label: tr!("keygen-dialog.confirm-passphrase").to_string(),
            field: Field::with_text("").masked(true),
        },
        ModalRow::Input {
            key: PATH.to_string(),
            label: tr!("keygen-dialog.file").to_string(),
            field: Field::with_text(&defaults.path),
        },
        ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                ModalButton::new(GENERATE, tr!("keygen-dialog.generate")).primary(),
            ],
            // **Generate** is the default: the panel's whole purpose is to
            // make a key, and a default of *Cancel* would put the wrong button
            // under the caret of the field the person is about to type into.
            selected: 1,
        },
    ];
    // **The default purpose**, and the reason is worth writing down: every
    // other [`ModalPurpose`] is claimed by another panel — `Editor` by the
    // syntax editor, `Connect` by the Connect dialog, `Host` by the host
    // panel — and a panel that answered to another panel's purpose would make
    // that panel's checks fire on it. The window tells this panel apart by
    // its **title**, and the title is this panel's own.
    //
    // The default purpose does not close the panel on a click outside it: the
    // outside-click rule asks whether the panel has something to type into,
    // and this one has three fields.
    Modal::new(tr!(TITLE), rows).with_help_kind("keygen-dialog-modal")
}

/// The sentence the strip carries when the **kind** of key is not one this
/// build has.
///
/// The sentence is the catalogue's, because a refusal is a sentence a person
/// reads — and it names the kinds there are, so a person can act on it.
pub fn bad_kind_note(kind: &str) -> String {
    tr!(
        "keygen-dialog.bad-kind",
        "kind" => &kind,
        "kinds" => &key_types().join(", ")
    )
}

/// The sentence the strip carries when the two passphrases differ.
///
/// **Not** what they are: the two are a secret, and a refusal that quotes them
/// would put them in the status strip.
pub fn passphrase_mismatch_note() -> String {
    tr!("keygen-dialog.passphrase-mismatch")
}

/// The sentence the strip carries when the **file** has no name.
///
/// A key with no name is a key nobody finds.
pub fn empty_file_name_note() -> String {
    tr!("keygen-dialog.empty-file-name")
}

/// Why the key panel's values were refused, or why the key was not written.
///
/// Each variant is **one** rule of the panel; `Display` prints the sentence the
/// rule has always printed, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeygenError {
    /// The kind of key is not one this build has.
    BadKind {
        /// What the field said.
        kind: String,
    },
    /// The two passphrases differ.
    PassphraseMismatch,
    /// The file name is empty.
    EmptyFileName,
    /// The key could not be written, and this is the reason.
    Write {
        /// The reason the writer gave.
        reason: String,
    },
}

impl std::fmt::Display for KeygenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadKind { kind } => f.write_str(&tr!(
                "keygen-dialog.bad-kind",
                "kind" => kind.as_str(),
                "kinds" => &key_types().join(", "),
            )),
            Self::PassphraseMismatch => f.write_str(&tr!("keygen-dialog.passphrase-mismatch")),
            Self::EmptyFileName => f.write_str(&tr!("keygen-dialog.empty-file-name")),
            Self::Write { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for KeygenError {}

impl From<KeygenError> for String {
    fn from(error: KeygenError) -> String {
        error.to_string()
    }
}

/// The values the panel collected, checked.
///
/// ## The rules, and each one is a **refusal** with a reason
///
/// * **A kind of key the schema does not have is refused**, and the reason
///   **names the kinds there are**.
/// * **Two different passphrases are refused** — and the reason says *that*
///   they differ and not *what* they are.
/// * **An empty file is refused**: a key with no name is a key nobody finds.
/// * **A `~` is expanded once**, at the front of the path.
pub fn read(values: &[(String, String)]) -> Result<KeygenRequest, KeygenError> {
    let kind = value_of(values, KEY_TYPE).trim().to_string();
    if !key_types().contains(&kind.as_str()) {
        return Err(KeygenError::BadKind { kind: kind.clone() });
    }
    let key_type = KeyType::parse(&kind).ok_or(KeygenError::BadKind { kind })?;

    let passphrase = value_of(values, PASSPHRASE);
    let confirm = value_of(values, CONFIRM);
    if passphrase != confirm {
        // **Not** what they are: the two are a secret, and a refusal that
        // quotes them would put them in the status strip.
        return Err(KeygenError::PassphraseMismatch);
    }
    let passphrase = if passphrase.is_empty() {
        None
    } else {
        Some(Secret::new(passphrase.to_string()))
    };

    let raw = value_of(values, PATH).trim();
    if raw.is_empty() {
        return Err(KeygenError::EmptyFileName);
    }
    let path = PathBuf::from(raw);
    let path = match emuterra_core::keygen_file::expand_home(&path) {
        Some(expanded) => expanded,
        None => path,
    };

    Ok(KeygenRequest {
        key_type,
        comment: value_of(values, COMMENT).trim().to_string(),
        passphrase,
        path,
    })
}

/// Writes the key the request describes.
///
/// The file half is [`emuterra_core::keygen_file`]'s — the same one the
/// shell's `emt key generate` calls — so the window and the command line cannot
/// disagree about what may be overwritten.
pub fn generate(
    request: &KeygenRequest,
) -> Result<emuterra_core::keygen_file::KeyPair, KeygenError> {
    let passphrase = request.passphrase.as_ref().map(|s| s.expose().to_string());
    emuterra_core::keygen_file::write_key_pair(
        &request.path,
        request.key_type,
        &request.comment,
        passphrase.as_deref(),
    )
    .map_err(|e| KeygenError::Write {
        reason: e.to_string(),
    })
}

/// How a generation ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeygenOutcome {
    /// The key was written.
    Written(emuterra_core::keygen_file::KeyPair),
    /// The person **stopped** it: nothing was written.
    Cancelled,
    /// It could not be written, and this is the reason.
    Failed(String),
}

/// **Why the generation runs on a worker thread**
///
/// Because an RSA-4096 key takes **seconds** to make, and the generation was
/// on the event-loop thread: the window drew nothing for as long as the key
/// was made, and the *Cancel* button could not be pressed because the panel
/// could not be reached (QA5C).
///
/// The worker owns the **slow** half and the window owns the **screen**: the
/// worker reports through a channel and the window drains it every frame.
///
/// ## Why the cancel is a **flag**
///
/// Because the generation itself cannot be interrupted — the key is made by
/// the algorithm and there is no half-made key — the person is asked
/// **after** the slow half and **before** the first byte is written. A
/// cancelled generation therefore leaves **nothing** on the disk, and never a
/// half-written file.
pub struct KeygenWorker {
    /// What the worker says when it is done.
    rx: std::sync::mpsc::Receiver<KeygenOutcome>,
    /// The flag the person sets.
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl KeygenWorker {
    /// **Starts** the generation on a thread of its own.
    pub fn start(request: KeygenRequest) -> KeygenWorker {
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&cancel);
        let gate = take_test_gate(&request.path);
        std::thread::spawn(move || {
            let outcome = generate_cancellable(&request, &|| {
                if let Some(gate) = &gate {
                    gate.pass();
                }
                flag.load(std::sync::atomic::Ordering::Relaxed)
            });
            let _ = tx.send(outcome);
        });
        KeygenWorker { rx, cancel }
    }

    /// **Stops** the generation: nothing more is written.
    pub fn cancel(&self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the generation was **stopped**.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Takes what the worker said, when it has said something.
    pub fn drain(&mut self) -> Option<KeygenOutcome> {
        self.rx.try_recv().ok()
    }
}

/// A hold on a key generation, for a test that must watch a generation that is
/// **running** (PG-1): the worker tells the test it has begun, at its first
/// look at the cancel flag, and waits there until the test lets it go.
///
/// It replaces a count of ticks, which a slow machine or a fast key could
/// beat. The gate is installed for **one path** ([`hold_the_generation_of`]),
/// so another generation in the same process is not held.
pub struct KeygenGate {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    passed: std::sync::atomic::AtomicBool,
}

impl KeygenGate {
    /// Tells the test the generation is running, then waits for the release;
    /// only the first look holds.
    fn pass(&self) {
        if self.passed.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let _ = self.started.send(());
        if let Ok(release) = self.release.lock() {
            let _ = release.recv();
        }
    }
}

/// What the test keeps of a gate.
pub struct KeygenHold {
    /// Receives one message when the generation has begun.
    pub started: std::sync::mpsc::Receiver<()>,
    /// Sending (or dropping) it lets the generation go on.
    pub release: std::sync::mpsc::Sender<()>,
}

type GateSlot = (std::path::PathBuf, std::sync::Arc<KeygenGate>);

fn test_gates() -> &'static std::sync::Mutex<Vec<GateSlot>> {
    static GATES: std::sync::OnceLock<std::sync::Mutex<Vec<GateSlot>>> = std::sync::OnceLock::new();
    GATES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// Holds the next generation that writes `path` at its first cancel check.
#[doc(hidden)]
pub fn hold_the_generation_of(path: &std::path::Path) -> KeygenHold {
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let gate = std::sync::Arc::new(KeygenGate {
        started: started_tx,
        release: std::sync::Mutex::new(release_rx),
        passed: std::sync::atomic::AtomicBool::new(false),
    });
    if let Ok(mut gates) = test_gates().lock() {
        gates.push((path.to_path_buf(), gate));
    }
    KeygenHold {
        started: started_rx,
        release: release_tx,
    }
}

fn take_test_gate(path: &std::path::Path) -> Option<std::sync::Arc<KeygenGate>> {
    let mut gates = test_gates().lock().ok()?;
    let at = gates.iter().position(|(p, _)| p == path)?;
    Some(gates.remove(at).1)
}

/// Writes the key the request describes, and **stops** when the person says so.
///
/// The file half is [`emuterra_core::keygen_file`]'s — the same one the
/// shell's `emt key generate` calls — so the window and the command line cannot
/// disagree about what may be overwritten, and the cancel is the **file
/// half's** rule and not a second one.
pub fn generate_cancellable(
    request: &KeygenRequest,
    cancelled: &dyn Fn() -> bool,
) -> KeygenOutcome {
    let passphrase = request.passphrase.as_ref().map(|s| s.expose().to_string());
    match emuterra_core::keygen_file::write_key_pair_cancellable(
        &request.path,
        request.key_type,
        &request.comment,
        passphrase.as_deref(),
        cancelled,
    ) {
        Ok(pair) => KeygenOutcome::Written(pair),
        Err(emuterra_core::keygen_file::KeygenFileError::Cancelled) => KeygenOutcome::Cancelled,
        Err(why) => KeygenOutcome::Failed(why.to_string()),
    }
}

/// The status-strip sentence while the selected kind of key is being made.
pub fn generating_note(key_type: KeyType) -> String {
    tr!("keygen-dialog.generating", "kind" => key_type.as_str())
}

/// The sentence the status strip carries after the key was written.
///
/// It names the **fingerprint** — the one fact about a key pair a person
/// checks against the server's `authorized_keys` — and the file it was written
/// to.
pub fn fingerprint_note(pair: &emuterra_core::keygen_file::KeyPair) -> String {
    tr!("keygen-dialog.fingerprint", "fingerprint" => &pair.fingerprint_sha256.to_string(), "path" => &pair.private_path.display().to_string())
}

/// The value of `key` in the panel's values, or `""`.
///
/// `""` and not an `Option`: a row the panel does not have is a row whose
/// value is unset, and the two are the same thing to every caller here.
fn value_of<'a>(values: &'a [(String, String)], key: &str) -> &'a str {
    values
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kinds_are_the_schema_s_list() {
        let allowed = emuterra_session::defaults::spec_for("ssh.keygen_type")
            .and_then(|s| s.allowed)
            .expect("the key has a list");
        assert_eq!(key_types(), allowed, "and not a list written out here");
        assert!(
            !key_types().contains(&"dsa"),
            "DSA is not offered: OpenSSH removed it from its default build in 9.8"
        );
    }

    #[test]
    fn the_defaults_are_the_schema_s_own() {
        let d = Defaults::default();
        assert_eq!(
            Some(d.key_type.as_str()),
            emuterra_session::defaults::spec_for("ssh.keygen_type").map(|s| s.default),
            "the kind of key comes from the schema"
        );
    }

    #[test]
    fn the_in_progress_note_names_the_selected_key_type() {
        let ed25519 = generating_note(KeyType::Ed25519);
        assert!(ed25519.contains("ed25519"), "{ed25519}");
        assert!(!ed25519.contains("RSA"), "{ed25519}");

        let rsa = generating_note(KeyType::Rsa4096);
        assert!(rsa.contains("rsa-4096"), "{rsa}");
    }

    #[test]
    fn the_first_focusable_row_is_the_kind_of_key() {
        let modal = modal(&Defaults::default());
        assert!(
            matches!(modal.focused(), Some(ModalRow::Select { key, .. }) if key == KEY_TYPE),
            "the keyboard starts on the kind of key"
        );
    }
}
