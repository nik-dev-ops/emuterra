//! The view model of the **server keys** dialog: the rows, their badges, the
//! selection, the add form's validation, the confirmation that repeats
//! exactly what will be removed, and the folder table.
//!
//! Pure data and rules, no drawing and no I/O: the window
//! renders this, and this decides what a badge means or when
//! *Remove* is allowed. Text is returned as a [`Sentence`] (a catalogue key
//! and its arguments) and each front end renders it through its copy of
//! the one catalogue (`assets/i18n`, keys `remote-keys.*`).
//!
//! Badges carry text **and** a [`Tone`]: colour is never the only signal.

use std::collections::BTreeSet;

use emuterra_core::remote_keys::accounts::valid_account_name;
use emuterra_core::remote_keys::edit::{EditError, KeyInputError};
use emuterra_core::remote_keys::group::{GroupPlan, HostEntry, Outcome};
use emuterra_core::remote_keys::lockout;
use emuterra_core::remote_keys::parse::KeyFlag;
use emuterra_core::remote_keys::service::{
    parse_public_key, EditResult, KeyRow, LocalKeyInfo, Snapshot,
};
use emuterra_core::remote_keys::{ErrorKind, Refusal, RemoteKeysError, ServerFileState};

/// A catalogue key and its arguments: text that has not been put into a
/// language yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    /// The key in `assets/i18n/*.ftl`.
    pub key: &'static str,
    /// The named arguments.
    pub args: Vec<(&'static str, String)>,
}

impl Sentence {
    /// A sentence with no arguments.
    pub fn plain(key: &'static str) -> Self {
        Self {
            key,
            args: Vec::new(),
        }
    }

    /// A sentence with arguments.
    pub fn with(key: &'static str, args: Vec<(&'static str, String)>) -> Self {
        Self { key, args }
    }

    /// Renders the sentence through `translate(key, args)`.
    pub fn render(&self, translate: impl Fn(&str, &[(&str, &str)]) -> String) -> String {
        let args: Vec<(&str, &str)> = self.args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        translate(self.key, &args)
    }
}

/// How loud a badge is. Never the only signal: every badge has a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A fact, not a warning.
    Neutral,
    /// Worth a look.
    Info,
    /// A risk (weak, expired).
    Warning,
    /// Takes the person's own way in.
    Lock,
}

/// What a badge says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeKind {
    /// DSA, or RSA under 3072 bits.
    Weak,
    /// ECDSA P-256.
    EcdsaP256,
    /// `expiry-time` is in the past.
    Expired,
    /// A certificate authority line.
    CertAuthority,
    /// The key this connection logged in with.
    Session,
    /// A key of this machine.
    InVault,
    /// Not a key of this machine.
    Unknown,
}

/// One badge of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    /// What it says.
    pub kind: BadgeKind,
    /// How loud.
    pub tone: Tone,
    /// The visible text.
    pub text: Sentence,
    /// The name a screen reader reads (e.g. "weak key: RSA 2048").
    pub accessible: Sentence,
}

/// The type column: `ED25519`, `RSA 4096`, `CA`, ...
pub fn type_label(key_type: &str, bits: Option<u32>, cert_authority: bool) -> String {
    if cert_authority {
        return "CA".to_string();
    }
    let name = match key_type {
        "ssh-ed25519" => "ED25519".to_string(),
        "ssh-rsa" => "RSA".to_string(),
        "ssh-dss" => "DSA".to_string(),
        "ecdsa-sha2-nistp256" => "ECDSA P-256".to_string(),
        "ecdsa-sha2-nistp384" => "ECDSA P-384".to_string(),
        "ecdsa-sha2-nistp521" => "ECDSA P-521".to_string(),
        "sk-ssh-ed25519@openssh.com" => "ED25519-SK".to_string(),
        "sk-ecdsa-sha2-nistp256@openssh.com" => "ECDSA-SK".to_string(),
        other => other.to_string(),
    };
    match (key_type, bits) {
        ("ssh-rsa" | "ssh-dss", Some(bits)) => format!("{name} {bits}"),
        _ => name,
    }
}

/// `SHA256:3f2a9c1d…9a1c`: the start and the end, enough to recognise a key;
/// the full text stays in [`Row::fingerprint`] (hover, copy).
pub fn short_fingerprint(fingerprint: &str) -> String {
    let (prefix, body) = fingerprint.split_once(':').unwrap_or(("", fingerprint));
    let chars: Vec<char> = body.chars().collect();
    if chars.len() <= 16 {
        return fingerprint.to_string();
    }
    let head: String = chars[..8].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}:{head}…{tail}")
}

fn badges_of(row: &KeyRow, session_exact: bool) -> Vec<Badge> {
    let mut badges = Vec::new();
    if row.cert_authority {
        badges.push(Badge {
            kind: BadgeKind::CertAuthority,
            tone: Tone::Info,
            text: Sentence::plain("remote-keys.badge-ca"),
            accessible: Sentence::plain("remote-keys.badge-ca-accessible"),
        });
    }
    for flag in &row.flags {
        badges.push(match flag {
            KeyFlag::Dsa => Badge {
                kind: BadgeKind::Weak,
                tone: Tone::Warning,
                text: Sentence::plain("remote-keys.badge-weak"),
                accessible: Sentence::with(
                    "remote-keys.badge-weak-accessible",
                    vec![("type", "DSA".to_string())],
                ),
            },
            KeyFlag::RsaShort(bits) => Badge {
                kind: BadgeKind::Weak,
                tone: Tone::Warning,
                text: Sentence::plain("remote-keys.badge-weak"),
                accessible: Sentence::with(
                    "remote-keys.badge-weak-accessible",
                    vec![("type", format!("RSA {bits}"))],
                ),
            },
            KeyFlag::EcdsaP256 => Badge {
                kind: BadgeKind::EcdsaP256,
                tone: Tone::Neutral,
                text: Sentence::plain("remote-keys.badge-ecdsa"),
                accessible: Sentence::plain("remote-keys.badge-ecdsa-accessible"),
            },
            KeyFlag::Expired => Badge {
                kind: BadgeKind::Expired,
                tone: Tone::Warning,
                text: Sentence::plain("remote-keys.badge-expired"),
                accessible: Sentence::plain("remote-keys.badge-expired-accessible"),
            },
        });
    }
    if row.session_key {
        badges.push(Badge {
            kind: BadgeKind::Session,
            tone: Tone::Lock,
            text: Sentence::plain(if session_exact {
                "remote-keys.badge-session"
            } else {
                "remote-keys.badge-session-maybe"
            }),
            accessible: Sentence::plain(if session_exact {
                "remote-keys.badge-session-accessible"
            } else {
                "remote-keys.badge-session-maybe-accessible"
            }),
        });
    }
    match &row.local_name {
        Some(name) => badges.push(Badge {
            kind: BadgeKind::InVault,
            tone: Tone::Neutral,
            text: Sentence::with("remote-keys.badge-in-vault", vec![("name", name.clone())]),
            accessible: Sentence::with(
                "remote-keys.badge-in-vault-accessible",
                vec![("name", name.clone())],
            ),
        }),
        None if !row.cert_authority => badges.push(Badge {
            kind: BadgeKind::Unknown,
            tone: Tone::Neutral,
            text: Sentence::plain("remote-keys.badge-unknown"),
            accessible: Sentence::plain("remote-keys.badge-unknown-accessible"),
        }),
        None => {}
    }
    badges
}

/// One row of the key table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The full fingerprint (hover, copy, selection key).
    pub fingerprint: String,
    /// The shortened fingerprint the column shows.
    pub short_fingerprint: String,
    /// `ED25519`, `RSA 4096`, `CA`, ...
    pub type_label: String,
    /// The comment, or empty (the front end writes "no comment").
    pub comment: String,
    /// The options, plain text, or empty.
    pub options: String,
    /// The whole line, for Ctrl+C.
    pub line: String,
    /// The badges, in reading order.
    pub badges: Vec<Badge>,
    /// Whether the row is checked.
    pub selected: bool,
    /// The row is this session's key: it can be checked, with a lock shown.
    pub locked: bool,
}

/// What the dialog is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Skeleton rows while the server is asked.
    Loading,
    /// A named error with *Retry*.
    Failed(Sentence),
    /// The account's keys.
    Ready,
}

/// The summary line over the table: counts and flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Keys in the file.
    pub keys: usize,
    /// Keys with a risk badge.
    pub flagged: usize,
}

/// A removal that has been asked for and not yet confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    /// "Remove 2 keys from deploy@web-01?"
    pub title: Sentence,
    /// One line per key: type, fingerprint, comment, account, host.
    pub lines: Vec<Sentence>,
    /// Lock-out and side-effect warnings.
    pub warnings: Vec<Sentence>,
    /// The removal would leave the account without a key and the account is
    /// the connection's own: the person must tick *I have another way in*.
    pub needs_other_way_in: bool,
    /// The fingerprints, for the call.
    pub fingerprints: Vec<String>,
    /// The destructive button is the danger button and the default focus is
    /// *Cancel*, always.
    pub default_focus_cancel: bool,
}

/// The model of the single-host dialog.
#[derive(Clone, Debug)]
pub struct Model {
    host: String,
    state: State,
    snapshot: Option<Snapshot>,
    rows: Vec<Row>,
    selected: BTreeSet<String>,
    cursor: usize,
}

impl Model {
    /// A dialog that is waiting for the server.
    pub fn loading(host: &str) -> Self {
        Self {
            host: host.to_string(),
            state: State::Loading,
            snapshot: None,
            rows: Vec::new(),
            selected: BTreeSet::new(),
            cursor: 0,
        }
    }

    /// The host (alias).
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The state.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Replaces the dialog's content with a fresh read. The selection keeps
    /// the keys that are still there.
    pub fn set_snapshot(&mut self, snapshot: Snapshot) {
        let rows: Vec<KeyRow> = snapshot
            .current
            .target
            .as_ref()
            .map(|t| t.keys.clone())
            .unwrap_or_default();
        self.selected
            .retain(|fp| rows.iter().any(|r| &r.fingerprint == fp));
        self.snapshot = Some(snapshot);
        self.state = State::Ready;
        self.rebuild();
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }

    /// The read failed.
    pub fn set_failed(&mut self, what: Sentence) {
        self.state = State::Failed(what);
    }

    /// A new read has been asked for.
    pub fn set_loading(&mut self) {
        self.state = State::Loading;
    }

    fn rebuild(&mut self) {
        let Some(snapshot) = &self.snapshot else {
            self.rows.clear();
            return;
        };
        let exact = snapshot.session_key_exact;
        self.rows = snapshot
            .current
            .target
            .as_ref()
            .map(|t| {
                t.keys
                    .iter()
                    .map(|k| Row {
                        fingerprint: k.fingerprint.clone(),
                        short_fingerprint: short_fingerprint(&k.fingerprint),
                        type_label: type_label(&k.key_type, k.bits, k.cert_authority),
                        comment: k.comment.clone(),
                        options: k.options.clone(),
                        line: k.line.clone(),
                        badges: badges_of(k, exact),
                        selected: self.selected.contains(&k.fingerprint),
                        locked: k.session_key,
                    })
                    .collect()
            })
            .unwrap_or_default();
    }

    /// The rows, in the file's order.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The snapshot, once there is one.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// The account shown.
    pub fn account(&self) -> &str {
        self.snapshot
            .as_ref()
            .map(|s| s.current.name.as_str())
            .unwrap_or_default()
    }

    /// The hash the next edit is compared against.
    pub fn expected_sha256(&self) -> Option<String> {
        self.snapshot
            .as_ref()
            .and_then(|s| s.current.target.as_ref())
            .and_then(|t| t.sha256.clone())
    }

    /// Whether the account's keys can be changed at all.
    pub fn editable(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| {
            s.current.editable
                && s.current.managed_by.is_none()
                && s.current.target.as_ref().is_some_and(|t| t.error.is_none())
        })
    }

    /// The line under the account select: who we are connected as and how
    /// many accounts there are.
    pub fn connection_line(&self) -> Option<Sentence> {
        let s = self.snapshot.as_ref()?;
        Some(if s.is_root {
            Sentence::with(
                "remote-keys.connected-as-root",
                vec![
                    ("user", s.connected_as.clone()),
                    ("count", (s.accounts.len() + s.hidden).to_string()),
                ],
            )
        } else {
            Sentence::with(
                "remote-keys.connected-as",
                vec![("user", s.connected_as.clone())],
            )
        })
    }

    /// The accounts the select offers: the value, and the words to show for
    /// it when they are more than the name (the key count, when it is known).
    pub fn account_options(&self) -> Vec<(String, Option<Sentence>)> {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Vec::new();
        };
        snapshot
            .accounts
            .iter()
            .map(|a| {
                let words = a.keys.map(|keys| {
                    Sentence::with(
                        "remote-keys.account-option",
                        vec![("name", a.name.clone()), ("keys", keys.to_string())],
                    )
                });
                (a.name.clone(), words)
            })
            .collect()
    }

    /// The account select is shown only when connected as root.
    pub fn shows_account_select(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.is_root)
    }

    /// The warning lines under the table: lines not understood, permission
    /// problems, keys managed by a command, accounts not shown.
    pub fn notices(&self) -> Vec<Sentence> {
        let mut out = Vec::new();
        let Some(s) = &self.snapshot else {
            return out;
        };
        if let Some(command) = &s.current.managed_by {
            out.push(Sentence::with(
                "remote-keys.managed-by",
                vec![("command", command.clone())],
            ));
        }
        if !s.current.editable {
            out.push(Sentence::plain("remote-keys.read-only-account"));
        }
        if let Some(t) = &s.current.target {
            if let Some(error) = &t.error {
                out.push(Sentence::with(
                    "remote-keys.file-error",
                    vec![("error", error.clone())],
                ));
            }
            if !t.unparsed.is_empty() {
                let lines: Vec<String> =
                    t.unparsed.iter().take(10).map(|n| n.to_string()).collect();
                out.push(Sentence::with(
                    "remote-keys.unparsed",
                    vec![
                        ("count", t.unparsed.len().to_string()),
                        ("lines", lines.join(", ")),
                    ],
                ));
            }
            if !t.permission_paths.is_empty() {
                out.push(Sentence::with(
                    "remote-keys.permissions",
                    vec![("path", t.permission_paths[0].clone())],
                ));
            }
        }
        if s.hidden > 0 {
            out.push(Sentence::with(
                "remote-keys.more-accounts",
                vec![("count", s.hidden.to_string())],
            ));
        }
        out
    }

    /// The counts over the table.
    pub fn summary(&self) -> Summary {
        Summary {
            keys: self.rows.len(),
            flagged: self
                .rows
                .iter()
                .filter(|r| r.badges.iter().any(|b| b.tone == Tone::Warning))
                .count(),
        }
    }

    /// The empty state's sentence, when the table has no row.
    pub fn empty_state(&self) -> Option<Sentence> {
        if self.state != State::Ready || !self.rows.is_empty() {
            return None;
        }
        // A file that could not be read is not an account without keys: the
        // error says why (see [`Self::notices`]).
        Some(Sentence::plain(if self.file_error().is_some() {
            "remote-keys.empty-unreadable"
        } else {
            "remote-keys.empty"
        }))
    }

    /// The read error of the account's key file, when it could not be read.
    pub fn file_error(&self) -> Option<Sentence> {
        let error = self
            .snapshot
            .as_ref()?
            .current
            .target
            .as_ref()?
            .error
            .as_ref()?;
        Some(Sentence::with(
            "remote-keys.file-error",
            vec![("error", error.clone())],
        ))
    }

    // ---- selection and keyboard ------------------------------------------

    /// The row the keyboard is on.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Moves the cursor by `delta` rows and stops at both ends.
    pub fn move_cursor(&mut self, delta: isize) {
        if self.rows.is_empty() {
            self.cursor = 0;
            return;
        }
        let last = self.rows.len() as isize - 1;
        self.cursor = (self.cursor as isize + delta).clamp(0, last) as usize;
    }

    /// Puts the cursor on `index`.
    pub fn set_cursor(&mut self, index: usize) {
        self.cursor = index.min(self.rows.len().saturating_sub(1));
    }

    /// Checks or unchecks row `index` (Space, a click on the box).
    pub fn toggle(&mut self, index: usize) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        let fingerprint = row.fingerprint.clone();
        if !self.selected.remove(&fingerprint) {
            self.selected.insert(fingerprint);
        }
        self.rebuild();
    }

    /// Sets the checked rows from row indices (a front end that owns the
    /// check boxes reports them back here).
    pub fn select_rows(&mut self, indices: &[usize]) {
        self.selected = indices
            .iter()
            .filter_map(|i| self.rows.get(*i))
            .map(|r| r.fingerprint.clone())
            .collect();
        self.rebuild();
    }

    /// Unchecks everything.
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.rebuild();
    }

    /// The checked fingerprints.
    pub fn selected_fingerprints(&self) -> Vec<String> {
        self.selected.iter().cloned().collect()
    }

    /// Whether *Remove selected* is enabled: something is checked and the
    /// account can be edited.
    pub fn can_remove(&self) -> bool {
        self.editable() && !self.selected.is_empty()
    }

    /// The text Ctrl+C copies: the full line of the row under the cursor.
    pub fn copy_text(&self) -> Option<String> {
        self.rows.get(self.cursor).map(|r| r.line.clone())
    }

    /// The fingerprints already in the file, for the add form.
    pub fn present_fingerprints(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.fingerprint.clone()).collect()
    }

    /// Delete: the confirmation for what is checked (or, with nothing
    /// checked, the row under the cursor).
    pub fn confirm_removal(&self) -> Option<Confirmation> {
        let snapshot = self.snapshot.as_ref()?;
        if !self.editable() {
            return None;
        }
        let picked: Vec<&Row> = if self.selected.is_empty() {
            self.rows.get(self.cursor).into_iter().collect()
        } else {
            self.rows.iter().filter(|r| r.selected).collect()
        };
        if picked.is_empty() {
            return None;
        }
        let fingerprints: BTreeSet<String> = picked.iter().map(|r| r.fingerprint.clone()).collect();
        let account = snapshot.current.name.clone();
        let host = snapshot.host.clone();
        let fingerprint_count = fingerprints.len();
        let mut lines: Vec<Sentence> = self
            .rows
            .iter()
            .filter(|r| fingerprints.contains(&r.fingerprint))
            .map(|r| {
                Sentence::with(
                    "remote-keys.confirm-line",
                    vec![
                        ("type", r.type_label.clone()),
                        ("fingerprint", r.fingerprint.clone()),
                        ("comment", r.comment.clone()),
                    ],
                )
            })
            .collect();
        // The body names up to eight entries, then "and N more".
        if lines.len() > 8 {
            let more = lines.len() - 8;
            lines.truncate(8);
            lines.push(Sentence::with(
                "remote-keys.confirm-more",
                vec![("count", more.to_string())],
            ));
        }
        let remaining = self
            .rows
            .iter()
            .filter(|r| !fingerprints.contains(&r.fingerprint))
            .count()
            + snapshot.current.other_keys;
        let own = snapshot.current.name == snapshot.connected_as;
        let mut warnings = Vec::new();
        if own
            && self
                .rows
                .iter()
                .any(|r| fingerprints.contains(&r.fingerprint) && r.locked)
        {
            warnings.push(Sentence::plain("remote-keys.warn-session-key"));
        }
        let needs_other_way_in = own && remaining == 0;
        if needs_other_way_in {
            warnings.push(Sentence::plain("remote-keys.warn-last-key"));
        } else if !own && remaining == 0 {
            warnings.push(Sentence::with(
                "remote-keys.warn-other-account",
                vec![("account", account.clone())],
            ));
        }
        let duplicates = self
            .rows
            .iter()
            .filter(|r| fingerprints.contains(&r.fingerprint))
            .count()
            .saturating_sub(fingerprints.len());
        if duplicates > 0 {
            warnings.push(Sentence::with(
                "remote-keys.warn-duplicates",
                vec![("count", duplicates.to_string())],
            ));
        }
        let title_key = match emuterra_session::i18n::plural_category(fingerprint_count as u64) {
            emuterra_session::i18n::PluralCategory::One => "remote-keys.confirm-title-one",
            emuterra_session::i18n::PluralCategory::Few => "remote-keys.confirm-title-few",
            emuterra_session::i18n::PluralCategory::Many => "remote-keys.confirm-title-many",
        };
        Some(Confirmation {
            title: Sentence::with(
                title_key,
                vec![
                    ("count", fingerprint_count.to_string()),
                    ("account", account),
                    ("host", host),
                ],
            ),
            lines,
            warnings,
            needs_other_way_in,
            fingerprints: fingerprints.into_iter().collect(),
            default_focus_cancel: true,
        })
    }
}

// ---------------------------------------------------------------------------
// The add form
// ---------------------------------------------------------------------------

/// Where the key to add comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddSource {
    /// A key of this machine, by index into the list given to the form.
    Local(usize),
    /// A pasted public key line.
    Paste,
}

/// What the live validation says about the add form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddCheck {
    /// Nothing to check yet: the field is empty.
    Empty,
    /// The key can be added; its fingerprint.
    Ready {
        /// `SHA256:...`
        fingerprint: String,
    },
    /// Refused, with the reason.
    Refused(Sentence),
    /// The account accepts it already.
    AlreadyAccepted {
        /// `SHA256:...`
        fingerprint: String,
    },
}

/// Whether `text` is a day `YYYYMMDD`.
fn valid_expiry(text: &str) -> bool {
    let digits: String = text.chars().filter(|c| *c != '-').collect();
    if digits.len() != 8 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let month: u32 = digits[4..6].parse().unwrap_or(0);
    let day: u32 = digits[6..8].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

/// The catalogue key of the sentence for a key text that was refused.
fn key_error_sentence(error: &KeyInputError) -> &'static str {
    match error {
        KeyInputError::PrivateKey => "remote-keys.add-private-key",
        KeyInputError::MultipleLines => "remote-keys.add-multiple-lines",
        KeyInputError::TooLong => "remote-keys.add-too-long",
        _ => "remote-keys.add-not-a-key",
    }
}

/// The add key sub-form.
#[derive(Clone, Debug)]
pub struct AddForm {
    /// The account the key is added to (the list's account unless the form's
    /// own select names another, as root).
    pub account: String,
    /// The keys of this machine.
    pub local: Vec<LocalKeyInfo>,
    /// The chosen source.
    pub source: AddSource,
    /// The pasted line.
    pub pasted: String,
    /// Why the last clipboard or file text was not taken, as a catalogue key;
    /// shown while the field is empty.
    pub refused: Option<&'static str>,
    /// The raw options field (experts), written as typed.
    pub options: String,
    /// Whether the *Advanced: restrict this key* part is open.
    pub advanced: bool,
    /// `from="…"`: the addresses the key may be used from, comma separated.
    pub from: String,
    /// `command="…"`: the one command the key may run.
    pub command: String,
    /// `expiry-time="YYYYMMDD"`: the day the key stops being accepted.
    pub expires: String,
    /// `restrict`: everything off at once (implies the three `no-…` choices).
    pub restrict: bool,
    /// `no-pty`: the key gets no terminal.
    pub no_pty: bool,
    /// `no-port-forwarding`: the key may not forward ports.
    pub no_forwarding: bool,
    /// `no-agent-forwarding` and `no-X11-forwarding`.
    pub no_agent_x11: bool,
}

impl AddForm {
    /// A form over the keys of this machine; with none the paste source is
    /// chosen.
    pub fn new(local: Vec<LocalKeyInfo>) -> Self {
        let source = if local.is_empty() {
            AddSource::Paste
        } else {
            AddSource::Local(0)
        };
        Self {
            account: String::new(),
            local,
            source,
            pasted: String::new(),
            refused: None,
            options: String::new(),
            advanced: false,
            from: String::new(),
            command: String::new(),
            expires: String::new(),
            restrict: false,
            no_pty: false,
            no_forwarding: false,
            no_agent_x11: false,
        }
    }

    /// The form starting on `account` (the account the list shows).
    pub fn with_account(mut self, account: &str) -> Self {
        self.account = account.to_string();
        self
    }

    /// Takes a key from outside the form (the clipboard or a chosen file) into
    /// the paste field. Text that is not one public key is **not** shown: a
    /// clipboard may hold a password or a private key. The field stays empty
    /// and the form says why; `no_key` is the sentence for text that is no key.
    pub fn take_key_text(&mut self, text: &str, no_key: &'static str) {
        self.source = AddSource::Paste;
        match parse_public_key(text.trim(), "") {
            Ok(_) => {
                self.pasted = text.trim().to_string();
                self.refused = None;
            }
            Err(error) => {
                self.pasted.clear();
                self.refused = Some(match key_error_sentence(&error) {
                    "remote-keys.add-not-a-key" => no_key,
                    other => other,
                });
            }
        }
    }

    /// The paste field as the person left it. Typing ends an earlier refusal.
    pub fn set_pasted(&mut self, text: &str) {
        self.pasted = text.to_string();
        if !text.is_empty() {
            self.refused = None;
        }
    }

    /// The `authorized_keys` option string the form describes: the choices of
    /// the advanced part, then the raw field. Empty while the advanced part is
    /// closed (what is hidden is not applied).
    ///
    /// The values that are written inside double quotes cannot contain a quote
    /// (they are refused by [`Self::options_problem`] and dropped here), so a
    /// field can never end its quoted value and add an option of its own.
    pub fn options_string(&self) -> String {
        if !self.advanced {
            return String::new();
        }
        let clean = |text: &str, spaces: bool| -> String {
            text.chars()
                .filter(|c| !c.is_control() && *c != '"' && (spaces || !c.is_whitespace()))
                .collect()
        };
        let mut parts: Vec<String> = Vec::new();
        if self.restrict {
            parts.push("restrict".to_string());
        }
        let from = clean(&self.from, false);
        if !from.is_empty() {
            parts.push(format!("from=\"{from}\""));
        }
        let command = clean(self.command.trim(), true);
        if !command.is_empty() {
            parts.push(format!("command=\"{command}\""));
        }
        let expires: String = self.expires.chars().filter(char::is_ascii_digit).collect();
        if !expires.is_empty() {
            parts.push(format!("expiry-time=\"{expires}\""));
        }
        if !self.restrict {
            if self.no_pty {
                parts.push("no-pty".to_string());
            }
            if self.no_forwarding {
                parts.push("no-port-forwarding".to_string());
            }
            if self.no_agent_x11 {
                parts.push("no-agent-forwarding".to_string());
                parts.push("no-X11-forwarding".to_string());
            }
        }
        let raw = self.options.trim();
        if !raw.is_empty() {
            parts.push(raw.to_string());
        }
        parts.join(",")
    }

    /// What is wrong with the advanced fields, as the catalogue key of the
    /// sentence that says so; `None` when they are fine (or closed).
    pub fn options_problem(&self) -> Option<&'static str> {
        if !self.advanced {
            return None;
        }
        let from = self.from.trim();
        if !from.is_empty() {
            let pattern_ok = |p: &str| {
                let p = p.strip_prefix('!').unwrap_or(p);
                !p.is_empty()
                    && p.chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".*?:/_-[]".contains(c))
            };
            if !from.split(',').map(str::trim).all(pattern_ok) {
                return Some("remote-keys.add-from-invalid");
            }
        }
        let command = self.command.trim();
        if !command.is_empty()
            && command
                .chars()
                .any(|c| c == '"' || c == '\\' || c.is_control())
        {
            return Some("remote-keys.add-command-invalid");
        }
        let expires = self.expires.trim();
        if !expires.is_empty() && !valid_expiry(expires) {
            return Some("remote-keys.add-expiry-invalid");
        }
        None
    }

    fn text(&self) -> String {
        match &self.source {
            AddSource::Local(i) => self
                .local
                .get(*i)
                .map(|k| k.public_line.clone())
                .unwrap_or_default(),
            AddSource::Paste => self.pasted.clone(),
        }
    }

    /// Validates the form against the fingerprints the account holds.
    pub fn check(&self, present: &[String]) -> AddCheck {
        let text = self.text();
        if let (false, Some(problem)) = (text.trim().is_empty(), self.options_problem()) {
            return AddCheck::Refused(Sentence::plain(problem));
        }
        match parse_public_key(&text, &self.options_string()) {
            Err(KeyInputError::Empty) => match (&self.source, self.refused) {
                (AddSource::Paste, Some(why)) => AddCheck::Refused(Sentence::plain(why)),
                _ => AddCheck::Empty,
            },
            Err(error) => AddCheck::Refused(Sentence::plain(key_error_sentence(&error))),
            Ok(key) => {
                let fingerprint = key.fingerprint().to_string();
                if present.contains(&fingerprint) {
                    AddCheck::AlreadyAccepted { fingerprint }
                } else {
                    AddCheck::Ready { fingerprint }
                }
            }
        }
    }

    /// Whether *Add* is enabled.
    pub fn can_add(&self, present: &[String]) -> bool {
        matches!(self.check(present), AddCheck::Ready { .. })
    }
}

// ---------------------------------------------------------------------------
// The folder dialog
// ---------------------------------------------------------------------------

/// Which account a folder run edits on every host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderAccount {
    /// The account each host connects as (the default).
    Connected,
    /// Another account, named in the setup step and never created.
    Another(String),
}

impl FolderAccount {
    /// The account named, when one is.
    pub fn name(&self) -> Option<&str> {
        match self {
            FolderAccount::Connected => None,
            FolderAccount::Another(name) => Some(name),
        }
    }

    /// The inline error under the name field; `None` when the choice can be
    /// previewed.
    pub fn error(&self) -> Option<Sentence> {
        match self {
            FolderAccount::Connected => None,
            FolderAccount::Another(name) if valid_account_name(name) => None,
            FolderAccount::Another(_) => {
                Some(Sentence::plain("remote-keys.folder-account-invalid"))
            }
        }
    }
}

/// Where a folder run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderPhase {
    /// The operation is being chosen.
    Setup,
    /// Hosts are being read.
    Previewing,
    /// The plan is shown.
    Previewed,
    /// The plan is being run.
    Running,
    /// Finished.
    Done,
}

/// One row of the host table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRow {
    /// The host alias.
    pub host: String,
    /// The account, or empty when the host was not reached.
    pub account: String,
    /// The outcome's stable name.
    pub outcome: &'static str,
    /// The outcome as text.
    pub text: Sentence,
    /// How loud.
    pub tone: Tone,
    /// Whether the run will do something here.
    pub actionable: bool,
    /// A consequence shown beside the outcome (another account's last key).
    pub warning: Option<Sentence>,
}

/// The outcome of one host as a row.
pub fn folder_row(entry: &HostEntry) -> FolderRow {
    let (key, tone, detail) = match &entry.outcome {
        Outcome::WillAdd => ("remote-keys.outcome-will-add", Tone::Info, None),
        Outcome::WillRemove => ("remote-keys.outcome-will-remove", Tone::Info, None),
        Outcome::AlreadyPresent => ("remote-keys.outcome-already-present", Tone::Neutral, None),
        Outcome::NotPresent => ("remote-keys.outcome-not-present", Tone::Neutral, None),
        Outcome::WouldLockOut(d) => ("remote-keys.outcome-would-lock-out", Tone::Warning, Some(d)),
        Outcome::Unreachable(d) => ("remote-keys.outcome-unreachable", Tone::Warning, Some(d)),
        Outcome::Failed(d) => ("remote-keys.outcome-failed", Tone::Warning, Some(d)),
        Outcome::Added => ("remote-keys.outcome-added", Tone::Neutral, None),
        Outcome::Removed => ("remote-keys.outcome-removed", Tone::Neutral, None),
        Outcome::SkippedChanged => ("remote-keys.outcome-skipped-changed", Tone::Warning, None),
        Outcome::NoSuchAccount => ("remote-keys.outcome-no-such-account", Tone::Neutral, None),
        Outcome::NeedsRoot => ("remote-keys.outcome-needs-root", Tone::Neutral, None),
        Outcome::SkippedIdentity => ("remote-keys.outcome-skipped-identity", Tone::Warning, None),
    };
    let args = detail
        .map(|d| vec![("detail", d.clone())])
        .unwrap_or_default();
    FolderRow {
        host: entry.host.clone(),
        account: entry.account.clone(),
        outcome: entry.outcome.as_str(),
        text: Sentence::with(key, args),
        tone,
        actionable: entry.outcome.is_actionable(),
        warning: entry
            .warning
            .map(|_| Sentence::plain("remote-keys.outcome-last-key-warning")),
    }
}

/// The folder dialog's table and phase.
#[derive(Clone, Debug)]
pub struct FolderModel {
    folder: String,
    phase: FolderPhase,
    rows: Vec<FolderRow>,
}

impl FolderModel {
    /// A folder dialog at its setup.
    pub fn new(folder: &str) -> Self {
        Self {
            folder: folder.to_string(),
            phase: FolderPhase::Setup,
            rows: Vec::new(),
        }
    }

    /// The folder path.
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// The phase.
    pub fn phase(&self) -> FolderPhase {
        self.phase
    }

    /// The rows.
    pub fn rows(&self) -> &[FolderRow] {
        &self.rows
    }

    /// Hosts are being read.
    pub fn start_preview(&mut self) {
        self.phase = FolderPhase::Previewing;
        self.rows.clear();
    }

    /// The preview arrived.
    pub fn set_preview(&mut self, plan: &GroupPlan) {
        self.rows = plan.entries.iter().map(folder_row).collect();
        self.phase = FolderPhase::Previewed;
    }

    /// The run starts: only the previewed plan.
    pub fn start_run(&mut self) {
        self.phase = FolderPhase::Running;
    }

    /// One host finished during the run.
    pub fn host_done(&mut self, entry: &HostEntry) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.host == entry.host) {
            *row = folder_row(entry);
        }
    }

    /// The run ended.
    pub fn finish(&mut self) {
        self.phase = FolderPhase::Done;
    }

    /// Whether *Run* is enabled: a plan is shown and it has something to do.
    pub fn can_run(&self) -> bool {
        self.phase == FolderPhase::Previewed && self.rows.iter().any(|r| r.actionable)
    }

    /// How many hosts the run will change.
    pub fn actionable(&self) -> usize {
        self.rows.iter().filter(|r| r.actionable).count()
    }

    /// Hosts whose removal leaves an account with no key (a warning, not a
    /// refusal).
    pub fn warning_hosts(&self) -> usize {
        self.rows.iter().filter(|r| r.warning.is_some()).count()
    }

    /// Hosts skipped by a rule (lock-out, changed file or connection, needs
    /// root, no such account), counted apart from failures.
    pub fn skipped(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| {
                matches!(
                    r.outcome,
                    "skipped-would-lock-out"
                        | "skipped-changed"
                        | "skipped-identity-changed"
                        | "no-such-account"
                        | "needs-root"
                )
            })
            .count()
    }

    /// Hosts that failed or could not be reached.
    pub fn failed(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r.outcome, "unreachable" | "failed"))
            .count()
    }

    /// The final summary line.
    pub fn summary(&self) -> Sentence {
        let done = self
            .rows
            .iter()
            .filter(|r| matches!(r.outcome, "added" | "removed"))
            .count();
        Sentence::with(
            "remote-keys.folder-summary",
            vec![
                ("done", done.to_string()),
                ("failed", self.failed().to_string()),
                ("skipped", self.skipped().to_string()),
                ("total", self.rows.len().to_string()),
            ],
        )
    }
}

// ---------------------------------------------------------------------------
// Errors and results
// ---------------------------------------------------------------------------

/// What the server's file holds after an operation, as a sentence.
pub fn server_state_sentence(state: ServerFileState) -> Sentence {
    Sentence::plain(match state {
        ServerFileState::Unchanged => "remote-keys.state-unchanged",
        ServerFileState::ChangedAndVerified => "remote-keys.state-changed-verified",
        ServerFileState::RestoredFromBackup => "remote-keys.state-restored",
        ServerFileState::ChangedNotRestored => "remote-keys.state-not-restored",
        ServerFileState::Unknown => "remote-keys.state-unknown",
    })
}

/// A failure as person-words: what happened (names the step) and what the
/// server's file holds now. Detail text from the server is already sanitised.
pub fn error_sentences(error: &RemoteKeysError) -> Vec<Sentence> {
    let key = match &error.kind {
        ErrorKind::Connect => "remote-keys.error-connect",
        ErrorKind::Server => "remote-keys.error-server",
        ErrorKind::Changed => "remote-keys.error-changed",
        ErrorKind::VerifyFailed => "remote-keys.error-verify",
        ErrorKind::Refused(refusal) => match refusal {
            Refusal::NotRoot => "remote-keys.refused-not-root",
            Refusal::AccountName => "remote-keys.refused-account-name",
            Refusal::OutsideHome => "remote-keys.refused-outside-home",
            Refusal::Symlink => "remote-keys.refused-symlink",
            Refusal::TooLarge => "remote-keys.refused-too-large",
            Refusal::ManagedByCommand => "remote-keys.refused-managed",
            Refusal::UnsafeArgument => "remote-keys.refused-unsafe",
            Refusal::PlanInvariant => "remote-keys.refused-plan",
        },
        ErrorKind::LockOut(refusal) => match refusal {
            lockout::Refusal::LastKey => "remote-keys.lockout-last-key",
            lockout::Refusal::SessionKeyNoAlternative => "remote-keys.lockout-session-key",
            lockout::Refusal::SecondConnectionFailed(_) => "remote-keys.lockout-second",
        },
        ErrorKind::Edit(EditError::AlreadyPresent(_)) => "remote-keys.edit-already",
        ErrorKind::Edit(_) => "remote-keys.edit-missing",
    };
    vec![
        Sentence::with(
            key,
            vec![
                ("step", error.step.as_str().to_string()),
                ("detail", error.detail.clone()),
            ],
        ),
        server_state_sentence(error.server_state),
    ]
}

/// What a finished edit did, as one sentence per effect.
pub fn result_sentences(result: &EditResult, account: &str, host: &str) -> Vec<Sentence> {
    let mut out = Vec::new();
    let place = |key: &'static str, fingerprint: &str| {
        Sentence::with(
            key,
            vec![
                ("fingerprint", fingerprint.to_string()),
                ("account", account.to_string()),
                ("host", host.to_string()),
            ],
        )
    };
    if let Some(fp) = &result.added {
        out.push(place(
            if result.dry_run {
                "remote-keys.result-would-add"
            } else {
                "remote-keys.result-added"
            },
            fp,
        ));
    }
    for removed in &result.removed {
        out.push(place(
            if result.dry_run {
                "remote-keys.result-would-remove"
            } else {
                "remote-keys.result-removed"
            },
            &removed.fingerprint,
        ));
    }
    if let Some(backup) = &result.backup {
        out.push(Sentence::with(
            "remote-keys.result-backup",
            vec![("path", backup.clone())],
        ));
    }
    out
}

/// Whether `text` is a `SHA256:` fingerprint (43 base64 characters).
pub fn valid_fingerprint(text: &str) -> bool {
    text.strip_prefix("SHA256:").is_some_and(|rest| {
        rest.len() == 43
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_core::remote_keys::service::{
        AccountEntry, AccountSnapshot, FileSnapshot, Snapshot,
    };

    fn key(fp: &str, ty: &str, bits: Option<u32>, comment: &str) -> KeyRow {
        KeyRow {
            fingerprint: fp.to_string(),
            key_type: ty.to_string(),
            bits,
            comment: comment.to_string(),
            options: String::new(),
            line: format!("{ty} AAAA {comment}"),
            cert_authority: false,
            flags: Vec::new(),
            local_name: None,
            session_key: false,
        }
    }

    fn snapshot(keys: Vec<KeyRow>, connected: &str, account: &str) -> Snapshot {
        Snapshot {
            host: "web-01".into(),
            connected_as: connected.into(),
            is_root: connected == "root",
            accounts: vec![AccountEntry {
                name: account.into(),
                editable: true,
                keys: Some(2),
            }],
            hidden: 0,
            session_key_exact: true,
            current: AccountSnapshot {
                name: account.into(),
                editable: true,
                managed_by: None,
                target: Some(FileSnapshot {
                    path: "/home/deploy/.ssh/authorized_keys".into(),
                    sha256: Some("abc".into()),
                    keys,
                    unparsed: vec![7],
                    permission_paths: Vec::new(),
                    error: None,
                }),
                other_keys: 0,
            },
        }
    }

    fn model(keys: Vec<KeyRow>) -> Model {
        let mut m = Model::loading("web-01");
        m.set_snapshot(snapshot(keys, "deploy", "deploy"));
        m
    }

    #[test]
    fn the_advanced_choices_build_the_option_string() {
        let mut form = AddForm::new(Vec::new());
        form.from = "192.0.2.0/24, *.example.com".to_string();
        form.command = "/usr/local/bin/backup.sh".to_string();
        form.expires = "2027-01-31".to_string();
        form.no_pty = true;
        form.no_forwarding = true;
        form.no_agent_x11 = true;
        form.options = "environment=\"A=1\"".to_string();
        // Closed: nothing is applied.
        assert_eq!(form.options_string(), "");
        form.advanced = true;
        assert_eq!(
            form.options_string(),
            "from=\"192.0.2.0/24,*.example.com\",command=\"/usr/local/bin/backup.sh\",\
             expiry-time=\"20270131\",no-pty,no-port-forwarding,no-agent-forwarding,\
             no-X11-forwarding,environment=\"A=1\""
        );
        // `restrict` implies the three no-… choices, which are then not repeated.
        form.restrict = true;
        let built = form.options_string();
        assert!(built.starts_with("restrict,from="), "{built}");
        assert!(
            !built.contains("no-pty") && !built.contains("no-agent"),
            "{built}"
        );
    }

    #[test]
    fn a_quote_in_a_field_cannot_add_an_option() {
        let mut form = AddForm::new(Vec::new());
        form.advanced = true;
        form.from = "192.0.2.1\",command=\"rm".to_string();
        let built = form.options_string();
        assert_eq!(built.matches('"').count(), 2, "{built}");
        assert!(
            built.starts_with("from=\"") && built.ends_with('"'),
            "the whole text stays inside the one quoted value: {built}"
        );
        assert!(form.options_problem().is_some(), "and it is refused");
    }

    #[test]
    fn the_advanced_fields_are_validated() {
        let mut form = AddForm::new(Vec::new());
        form.advanced = true;
        assert_eq!(form.options_problem(), None);
        form.from = "192.0.2.10, 198.51.100.0/24, *.example.com, !bad.example.com".to_string();
        assert_eq!(form.options_problem(), None);
        form.from = "192.0.2.10, ,x".to_string();
        assert_eq!(form.options_problem(), Some("remote-keys.add-from-invalid"));
        form.from = "host name".to_string();
        assert_eq!(form.options_problem(), Some("remote-keys.add-from-invalid"));
        form.from.clear();
        form.command = "say \"hi\"".to_string();
        assert_eq!(
            form.options_problem(),
            Some("remote-keys.add-command-invalid")
        );
        form.command.clear();
        for bad in ["2027", "20271301", "20270132", "2027-1-31", "abcdefgh"] {
            form.expires = bad.to_string();
            assert_eq!(
                form.options_problem(),
                Some("remote-keys.add-expiry-invalid"),
                "{bad}"
            );
        }
        for good in ["20270131", "2027-01-31"] {
            form.expires = good.to_string();
            assert_eq!(form.options_problem(), None, "{good}");
        }
        // A closed advanced part applies and checks nothing.
        form.advanced = false;
        form.expires = "nonsense".to_string();
        assert_eq!(form.options_problem(), None);
    }

    #[test]
    fn labels_and_short_fingerprints() {
        assert_eq!(type_label("ssh-rsa", Some(4096), false), "RSA 4096");
        assert_eq!(type_label("ssh-ed25519", Some(256), false), "ED25519");
        assert_eq!(type_label("ssh-ed25519", None, true), "CA");
        let fp = "SHA256:3f2a9c1d7e8b0a1b2c3d4e5f60718293a4b5c6d7e8f";
        let short = short_fingerprint(fp);
        assert!(short.starts_with("SHA256:3f2a9c1d…"), "{short}");
        assert!(short.ends_with("…7e8f"), "{short}");
        assert_eq!(short_fingerprint("SHA256:short"), "SHA256:short");
    }

    #[test]
    fn badges_carry_text_and_an_accessible_name() {
        let mut weak = key(
            "SHA256:aaaaaaaaaaaaaaaaaaaaaaaa",
            "ssh-rsa",
            Some(2048),
            "old",
        );
        weak.flags = vec![KeyFlag::RsaShort(2048)];
        weak.session_key = true;
        weak.local_name = Some("id_rsa".into());
        let m = model(vec![weak]);
        let badges = &m.rows()[0].badges;
        let kinds: Vec<BadgeKind> = badges.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            vec![BadgeKind::Weak, BadgeKind::Session, BadgeKind::InVault]
        );
        assert_eq!(badges[0].accessible.args[0].1, "RSA 2048");
        assert_eq!(badges[0].tone, Tone::Warning);
        assert_eq!(
            m.summary(),
            Summary {
                keys: 1,
                flagged: 1
            }
        );
    }

    #[test]
    fn unknown_and_ca_badges() {
        let mut ca = key(
            "SHA256:caaaaaaaaaaaaaaaaaaaaaaaa",
            "ssh-ed25519",
            None,
            "ca",
        );
        ca.cert_authority = true;
        let other = key("SHA256:bbbbbbbbbbbbbbbbbbbbbbbbb", "ssh-ed25519", None, "");
        let m = model(vec![ca, other]);
        assert_eq!(m.rows()[0].badges[0].kind, BadgeKind::CertAuthority);
        assert_eq!(m.rows()[0].badges.len(), 1, "a CA is not 'unknown'");
        assert_eq!(m.rows()[1].badges[0].kind, BadgeKind::Unknown);
    }

    #[test]
    fn an_inexact_session_key_says_maybe() {
        let mut k = key("SHA256:aaaaaaaaaaaaaaaaaaaaaaaa", "ssh-ed25519", None, "a");
        k.session_key = true;
        let mut s = snapshot(vec![k], "deploy", "deploy");
        s.session_key_exact = false;
        let mut m = Model::loading("web-01");
        m.set_snapshot(s);
        assert_eq!(
            m.rows()[0].badges[0].text.key,
            "remote-keys.badge-session-maybe"
        );
    }

    #[test]
    fn selection_keyboard_and_remove_button() {
        let mut m = model(vec![
            key("SHA256:aaaaaaaaaaaaaaaaaaaaaaaa", "ssh-ed25519", None, "a"),
            key("SHA256:bbbbbbbbbbbbbbbbbbbbbbbb", "ssh-ed25519", None, "b"),
        ]);
        assert!(!m.can_remove());
        m.move_cursor(5);
        assert_eq!(m.cursor(), 1, "stops at the end");
        m.move_cursor(-9);
        assert_eq!(m.cursor(), 0, "and at the start");
        m.toggle(1);
        assert!(m.can_remove());
        assert!(m.rows()[1].selected && !m.rows()[0].selected);
        m.toggle(1);
        assert!(!m.can_remove());
        assert_eq!(m.copy_text().as_deref(), Some("ssh-ed25519 AAAA a"));
    }

    #[test]
    fn the_selection_survives_a_reload_only_for_keys_still_there() {
        let mut m = model(vec![
            key("SHA256:aaaaaaaaaaaaaaaaaaaaaaaa", "ssh-ed25519", None, "a"),
            key("SHA256:bbbbbbbbbbbbbbbbbbbbbbbb", "ssh-ed25519", None, "b"),
        ]);
        m.toggle(0);
        m.toggle(1);
        m.set_snapshot(snapshot(
            vec![key(
                "SHA256:bbbbbbbbbbbbbbbbbbbbbbbb",
                "ssh-ed25519",
                None,
                "b",
            )],
            "deploy",
            "deploy",
        ));
        assert_eq!(
            m.selected_fingerprints(),
            vec!["SHA256:bbbbbbbbbbbbbbbbbbbbbbbb"]
        );
    }

    #[test]
    fn the_confirmation_repeats_what_goes_and_defaults_to_cancel() {
        let mut m = model(vec![
            key(
                "SHA256:aaaaaaaaaaaaaaaaaaaaaaaa",
                "ssh-ed25519",
                None,
                "laptop",
            ),
            key(
                "SHA256:bbbbbbbbbbbbbbbbbbbbbbbb",
                "ssh-rsa",
                Some(4096),
                "ci",
            ),
        ]);
        m.toggle(0);
        let c = m.confirm_removal().expect("a confirmation");
        assert!(c.default_focus_cancel);
        assert_eq!(c.lines.len(), 1);
        let args: std::collections::BTreeMap<_, _> = c.lines[0].args.iter().cloned().collect();
        assert_eq!(args["fingerprint"], "SHA256:aaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(args["comment"], "laptop");
        let title_args: std::collections::BTreeMap<_, _> = c.title.args.iter().cloned().collect();
        assert_eq!(title_args["account"], "deploy");
        assert_eq!(title_args["host"], "web-01");
        assert!(!c.needs_other_way_in);
        assert!(c.warnings.is_empty());
    }

    #[test]
    fn removing_the_last_key_of_my_account_needs_the_checkbox_and_warns() {
        let mut k = key("SHA256:aaaaaaaaaaaaaaaaaaaaaaaa", "ssh-ed25519", None, "a");
        k.session_key = true;
        let mut m = model(vec![k]);
        m.toggle(0);
        let c = m.confirm_removal().expect("a confirmation");
        assert!(c.needs_other_way_in);
        let keys: Vec<&str> = c.warnings.iter().map(|w| w.key).collect();
        assert!(keys.contains(&"remote-keys.warn-session-key"), "{keys:?}");
        assert!(keys.contains(&"remote-keys.warn-last-key"), "{keys:?}");
    }

    #[test]
    fn another_accounts_last_key_is_a_warning_not_a_checkbox() {
        let mut m = Model::loading("web-01");
        m.set_snapshot(snapshot(
            vec![key(
                "SHA256:aaaaaaaaaaaaaaaaaaaaaaaa",
                "ssh-ed25519",
                None,
                "a",
            )],
            "root",
            "deploy",
        ));
        m.toggle(0);
        let c = m.confirm_removal().expect("a confirmation");
        assert!(!c.needs_other_way_in);
        assert_eq!(c.warnings[0].key, "remote-keys.warn-other-account");
    }

    #[test]
    fn delete_with_nothing_checked_asks_about_the_row_under_the_cursor() {
        let m = model(vec![key(
            "SHA256:aaaaaaaaaaaaaaaaaaaaaaaa",
            "ssh-ed25519",
            None,
            "a",
        )]);
        assert_eq!(m.confirm_removal().expect("one").fingerprints.len(), 1);
    }

    #[test]
    fn a_read_only_account_cannot_remove() {
        let mut s = snapshot(
            vec![key(
                "SHA256:aaaaaaaaaaaaaaaaaaaaaaaa",
                "ssh-ed25519",
                None,
                "a",
            )],
            "root",
            "daemon",
        );
        s.current.managed_by = Some("/usr/bin/lookup".into());
        let mut m = Model::loading("web-01");
        m.set_snapshot(s);
        m.toggle(0);
        assert!(!m.can_remove());
        assert!(m.confirm_removal().is_none());
        assert!(m
            .notices()
            .iter()
            .any(|n| n.key == "remote-keys.managed-by"));
    }

    #[test]
    fn states_and_notices() {
        let mut m = Model::loading("web-01");
        assert_eq!(m.state(), &State::Loading);
        assert!(m.empty_state().is_none());
        m.set_snapshot(snapshot(Vec::new(), "deploy", "deploy"));
        assert_eq!(m.empty_state().expect("empty").key, "remote-keys.empty");
        let n = m.notices();
        assert_eq!(n[0].key, "remote-keys.unparsed");
        m.set_failed(Sentence::plain("remote-keys.error-connect"));
        assert!(matches!(m.state(), State::Failed(_)));
    }

    #[test]
    fn the_add_form_validates_live() {
        let ed = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl laptop@example";
        let mut form = AddForm::new(Vec::new());
        assert_eq!(form.source, AddSource::Paste);
        assert_eq!(form.check(&[]), AddCheck::Empty);
        form.pasted = "-----BEGIN OPENSSH PRIVATE KEY-----".into();
        assert_eq!(
            form.check(&[]),
            AddCheck::Refused(Sentence::plain("remote-keys.add-private-key"))
        );
        form.pasted = "hello".into();
        assert!(matches!(form.check(&[]), AddCheck::Refused(_)));
        form.pasted = ed.into();
        let AddCheck::Ready { fingerprint } = form.check(&[]) else {
            panic!("a valid key is ready");
        };
        assert!(form.can_add(&[]));
        assert!(!form.can_add(std::slice::from_ref(&fingerprint)));
        assert_eq!(
            form.check(std::slice::from_ref(&fingerprint)),
            AddCheck::AlreadyAccepted { fingerprint }
        );
        form.options = "no-pty".into();
        assert!(form.can_add(&[]));
    }

    #[test]
    fn the_folder_table_runs_only_a_previewed_plan_with_work_in_it() {
        let entry = |host: &str, outcome| HostEntry {
            host: host.into(),
            account: "deploy".into(),
            connected_as: "root".into(),
            account_uid: Some(1000),
            file: None,
            expected_sha256: None,
            outcome,
            warning: None,
        };
        let mut f = FolderModel::new("prod");
        assert!(!f.can_run());
        f.start_preview();
        f.set_preview(&GroupPlan {
            entries: vec![
                entry("a", Outcome::WillAdd),
                entry("b", Outcome::AlreadyPresent),
                entry("c", Outcome::Unreachable("down".into())),
                entry("d", Outcome::WouldLockOut("last".into())),
            ],
        });
        assert!(f.can_run());
        assert_eq!(f.actionable(), 1);
        assert_eq!(f.rows()[2].tone, Tone::Warning);
        assert_eq!(f.rows()[3].text.key, "remote-keys.outcome-would-lock-out");
        f.start_run();
        f.host_done(&entry("a", Outcome::Added));
        f.finish();
        assert_eq!(f.phase(), FolderPhase::Done);
        let s = f.summary();
        let arg = |name: &str| {
            s.args
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(arg("done"), Some("1"));
        assert_eq!(arg("total"), Some("4"));
        assert_eq!(arg("failed"), Some("1"), "only the unreachable host failed");
        assert_eq!(
            arg("skipped"),
            Some("1"),
            "the lock-out host is a skip, apart from failures"
        );
    }

    #[test]
    fn a_preview_with_nothing_to_do_cannot_run() {
        let mut f = FolderModel::new("prod");
        f.set_preview(&GroupPlan {
            entries: vec![HostEntry {
                host: "a".into(),
                account: "u".into(),
                connected_as: "root".into(),
                account_uid: Some(1000),
                file: None,
                expected_sha256: None,
                outcome: Outcome::NotPresent,
                warning: None,
            }],
        });
        assert!(!f.can_run());
    }

    #[test]
    fn the_folder_account_choice_validates_the_name_and_has_no_error_when_connected() {
        assert_eq!(FolderAccount::Connected.error(), None);
        assert_eq!(FolderAccount::Another("deploy".into()).error(), None);
        for bad in ["", "Deploy", "a b", "a;b", "1x"] {
            assert_eq!(
                FolderAccount::Another(bad.into()).error(),
                Some(Sentence::plain("remote-keys.folder-account-invalid")),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn the_add_form_starts_on_the_account_it_is_given() {
        let form = AddForm::new(Vec::new()).with_account("deploy");
        assert_eq!(form.account, "deploy");
        assert_eq!(AddForm::new(Vec::new()).account, "");
    }

    #[test]
    fn the_new_outcomes_are_skips_and_the_last_key_warning_is_a_row_note() {
        let entry = |outcome, warning| HostEntry {
            host: "web-01".into(),
            account: "deploy".into(),
            connected_as: "root".into(),
            account_uid: Some(1000),
            file: None,
            expected_sha256: None,
            outcome,
            warning,
        };
        let missing = folder_row(&entry(Outcome::NoSuchAccount, None));
        assert_eq!(missing.outcome, "no-such-account");
        assert_eq!(missing.text.key, "remote-keys.outcome-no-such-account");
        assert_eq!(missing.tone, Tone::Neutral);
        assert!(!missing.actionable);
        let needs_root = folder_row(&entry(Outcome::NeedsRoot, None));
        assert_eq!(needs_root.outcome, "needs-root");
        assert_eq!(needs_root.text.key, "remote-keys.outcome-needs-root");
        assert!(!needs_root.actionable);
        let skipped = folder_row(&entry(Outcome::SkippedIdentity, None));
        assert_eq!(skipped.outcome, "skipped-identity-changed");
        assert_eq!(skipped.text.key, "remote-keys.outcome-skipped-identity");
        let cautioned = folder_row(&entry(
            Outcome::WillRemove,
            Some(emuterra_core::remote_keys::group::GroupWarning::LastKeyOfAccount),
        ));
        assert_eq!(
            cautioned.warning,
            Some(Sentence::plain("remote-keys.outcome-last-key-warning"))
        );
        assert!(cautioned.actionable);
        assert_eq!(folder_row(&entry(Outcome::WillRemove, None)).warning, None);

        let mut f = FolderModel::new("prod");
        f.set_preview(&GroupPlan {
            entries: vec![
                entry(
                    Outcome::WillRemove,
                    Some(emuterra_core::remote_keys::group::GroupWarning::LastKeyOfAccount),
                ),
                entry(Outcome::NoSuchAccount, None),
                entry(Outcome::NeedsRoot, None),
                entry(Outcome::Unreachable("down".into()), None),
            ],
        });
        assert_eq!(f.warning_hosts(), 1);
        assert_eq!(f.skipped(), 2, "no such account and needs root are skips");
        assert_eq!(f.failed(), 1);
    }

    #[test]
    fn errors_name_the_step_and_the_server_state() {
        let error = RemoteKeysError::new(
            emuterra_core::remote_keys::Step::Check,
            ErrorKind::Changed,
            "",
            ServerFileState::Unchanged,
        );
        let s = error_sentences(&error);
        assert_eq!(s[0].key, "remote-keys.error-changed");
        assert_eq!(s[0].args[0], ("step", "check".to_string()));
        assert_eq!(s[1].key, "remote-keys.state-unchanged");
        let lock = RemoteKeysError::new(
            emuterra_core::remote_keys::Step::Check,
            ErrorKind::LockOut(lockout::Refusal::LastKey),
            "",
            ServerFileState::Unchanged,
        );
        assert_eq!(
            error_sentences(&lock)[0].key,
            "remote-keys.lockout-last-key"
        );
    }

    #[test]
    fn fingerprints_are_checked() {
        assert!(valid_fingerprint(
            "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        ));
        assert!(!valid_fingerprint("SHA256:short"));
        assert!(!valid_fingerprint("MD5:aa"));
    }
}
