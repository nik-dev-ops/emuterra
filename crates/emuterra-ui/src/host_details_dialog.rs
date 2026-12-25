//! The host's panel: **every value with its source**, the password **hidden**,
//! and the key in use.
//!
//! ## What the panel is
//!
//! One place that says everything about one host: the values and where each
//! came from, whether a password is saved, and which private key the session
//! would use — with its algorithm and its `SHA256:` fingerprint.
//!
//! ## The three rules about the password
//!
//! * **It is never in a projection.** [`crate::modal::ModalRow::text`] — which
//!   every test, every status line and every copy-to-clipboard is built from —
//!   says the **hidden** text of the secret row, always. The painter is the
//!   only place the value appears, and only while the reveal is on.
//! * **The reveal is for `ui.password_reveal_s` and then it is over.** The
//!   clock is a **trait**, so a test can step it: a test that waited for the
//!   reveal to end would be a test that sleeps, and a test that sleeps is a
//!   test that is slow and flaky.
//!
//! ## Why no `Text` row of this panel is a help row
//!
//! The catalogue's site here is the store's note, and at the code it is
//! **state, not explanation**: it says why the store could not answer, and
//! the *Unlock* button is its way out — the same rule as the password panel's
//! last error, the vault panel's reason and the folder
//! key panel's state follow, because a reason the help toggle can
//! hide is a reason that will not be read. The value rows and the identity
//! rows are the panel's **subject** — it exists to say every value with its
//! source — and a help line that hides what a panel is about leaves a panel
//! that says nothing. The form that changes the password already splits the
//! two kinds: the refusal leads as `Text`, the store's name sits as `Help`.
//!
//! ## Why the state is here and not in the window
//!
//! Because the rules are **rules**, and a rule that lives in an event handler
//! is a rule no test can reach: the reveal's length, the copy's lifetime and
//! the "the two typed values must match" rule are three decisions, and they
//! are three functions here. The window asks; it does not decide.
//!
//! ## The property sheet's buttons are these buttons
//!
//! The host panel **becomes** the per-session property sheet, whose fields are
//! pending and whose buttons are **side effects** that happen at once. The
//! sheet's *Show*, *Copy* and *Forget* are therefore [`HostPanel::sheet_show`],
//! [`HostPanel::sheet_copy`] and [`HostPanel::sheet_forget`] — the same reveal,
//! the same clipboard write and the same deletion as the panel's own, not a
//! second copy of any of them.

use emuterra_session::tr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::clipboard::Clipboard;
use crate::field::{Field, MASK_CHAR};
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::session_sheet::{Copied, SessionSheet};
use emuterra_core::host_details::{host_details, AgentSnapshot, HostDetails};
use emuterra_secrets::{Secret, SecretKey, SecretStore};

// ---------------------------------------------------------------------------
// The clock
// ---------------------------------------------------------------------------

/// A clock the panel can be asked the time by.
///
/// ## Why a trait and not `Instant::now()`
///
/// Because "the reveal ends after 30 s" is a claim a test has to be able to
/// **check**, and a test that waits for it is a test that sleeps: slow, and
/// flaky on a loaded machine. A clock the test steps turns the claim into an
/// assertion.
pub trait Clock: Send + Sync {
    /// Milliseconds on a monotonic timeline.
    ///
    /// Only **differences** mean anything; the origin is arbitrary.
    fn now_ms(&self) -> u64;
}

/// The system clock, measured from the moment it was made.
#[derive(Debug)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}

/// A clock a test steps.
///
/// It is in the library and not in a test file because the **window's** own
/// tests need it too, and a helper that lives in one test file is a helper the
/// other test file cannot use.
#[derive(Debug, Default)]
pub struct TestClock {
    now: std::sync::atomic::AtomicU64,
}

impl TestClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Moves the clock forward.
    pub fn advance(&self, ms: u64) {
        self.now.fetch_add(ms, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.now.load(std::sync::atomic::Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------
// Where the facts come from
// ---------------------------------------------------------------------------

/// Everything the panel needs to know about the world.
///
/// It is **one** value and not four parameters, because a caller that passed a
/// store from one place and a clock from another could end up with a reveal
/// that ends on somebody else's clock.
#[derive(Clone)]
pub struct HostSource {
    /// The ssh config.
    pub ssh_config: PathBuf,
    /// The bookmarks file.
    pub bookmarks: PathBuf,
    /// The settings file.
    ///
    /// The **bookmark store** reads its backup policy from it, so the window's
    /// import and the CLI's import have to write the same file the same way —
    /// and the store is built with both paths.
    pub settings_path: Option<PathBuf>,
    /// The credential store.
    pub store: Arc<dyn SecretStore>,
    /// The agent's keys, already read. `None` = nobody knows.
    pub agent: Option<AgentSnapshot>,
    /// How long a reveal lasts, in seconds (`ui.password_reveal_s`).
    pub reveal_s: u64,
    /// How long a copied password stays on the clipboard, in seconds
    /// (`terminal.clipboard_clear_s`).
    pub clipboard_clear_s: u64,
    /// The clock the reveal and the copy are measured on.
    pub clock: Arc<dyn Clock>,
}

// ---------------------------------------------------------------------------
// The panel
// ---------------------------------------------------------------------------

/// The host panel's state.
pub struct HostPanel {
    alias: String,
    details: HostDetails,
    store: Arc<dyn SecretStore>,
    /// The key the password is stored under.
    key: SecretKey,
    /// How long a reveal lasts, in milliseconds.
    reveal_ms: u64,
    /// How long a copied password stays on the clipboard, in milliseconds.
    clipboard_clear_ms: u64,
    clock: Arc<dyn Clock>,
    /// When the reveal ends, in the clock's units. `None` = not revealed.
    revealed_until: Option<u64>,
    /// When the clipboard is cleared, in the clock's units.
    clipboard_clear_at: Option<u64>,
    /// The form the *Change…* button opens.
    change: Option<ChangeForm>,
}

/// The *Change…* form's two fields and the reason they did not match.
#[derive(Debug, Default)]
struct ChangeForm {
    /// The reason the last attempt was refused.
    error: Option<String>,
    /// Whether the reason belongs under the confirmation field (a mismatch) or
    /// under the new-password field (an empty value or a store refusal).
    under_confirm: bool,
}

/// The button keys of the panel. They are the **keys**, never the labels.
pub const SHOW: &str = "show";
/// Hide the password again.
pub const HIDE: &str = "hide";
/// Copy the password to the clipboard.
pub const COPY: &str = "copy";
/// Open the form that changes the password.
pub const CHANGE: &str = "change";
/// **Unlock** the store, when it is locked and cannot answer.
pub const UNLOCK: &str = "unlock";
/// Save the new password and go back to the view.
pub const SAVE: &str = "save";
/// Leave the form without saving.
pub const CANCEL: &str = "cancel";
/// Forget the saved password.
pub const FORGET: &str = "forget";
/// Start the **key rotation**.
pub const ROTATE: &str = "rotate";
/// Open the **server keys** dialog (remote authorized keys).
pub const REMOTE_KEYS: &str = "remote-keys";
/// Save the host's session settings as a **preset**.
pub const SAVE_AS_PRESET: &str = "save-as-preset";
/// Kept as a compatibility key for callers that may still submit a Close action.
pub const CLOSE: &str = "close";
/// Start the **install** of a key on a host that uses a password.
pub const INSTALL: &str = "install";
/// The key of the secret row.
const PASSWORD_KEY: &str = "password";

/// The sentence an **empty** password is refused with.
///
/// One wording, in the one home: [`HostPanel::save_password`]'s form and the
/// sheet's commit path (the window's, before `HostPanel::sheet_commit_password`
/// is asked) refuse the same empty value, and two sentences for one rule is
/// two answers to one question.
pub const EMPTY_PASSWORD: &str = "host-details-dialog.empty-password";

/// Why the host panel could not do what it was asked.
///
/// Each variant is **one** refusal of the panel, and `Display` prints the
/// panel's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostDetailsError {
    /// There is no saved password to copy.
    NoSavedPasswordToCopy,
    /// The saved password could not be read.
    PasswordNotRead {
        /// The reason the store gave.
        why: String,
    },
    /// The two typed passwords differ.
    PasswordsDiffer,
    /// The typed password is empty.
    EmptyPassword,
    /// The password was not saved.
    PasswordNotSaved {
        /// The reason the store gave.
        why: String,
    },
    /// There is no saved password to forget.
    NoSavedPasswordToForget,
    /// The saved password was not forgotten.
    PasswordNotForgotten {
        /// The reason the store gave.
        why: String,
    },
    /// There is nothing to copy.
    NothingToCopy,
    /// The clipboard refused the value.
    ClipboardRefused {
        /// The reason the clipboard gave.
        why: String,
    },
}

impl std::fmt::Display for HostDetailsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSavedPasswordToCopy => {
                f.write_str(&tr!("host-details-dialog.no-saved-password-to-copy"))
            }
            Self::PasswordNotRead { why } => f.write_str(&tr!(
                "host-details-dialog.password-not-read",
                "why" => why.as_str(),
            )),
            Self::PasswordsDiffer => f.write_str(&tr!("host-details-dialog.passwords-differ")),
            Self::EmptyPassword => f.write_str(&tr!(EMPTY_PASSWORD)),
            Self::PasswordNotSaved { why } => f.write_str(&tr!(
                "host-details-dialog.password-not-saved",
                "why" => why.as_str(),
            )),
            Self::NoSavedPasswordToForget => {
                f.write_str(&tr!("host-details-dialog.no-saved-password-to-forget"))
            }
            Self::PasswordNotForgotten { why } => f.write_str(&tr!(
                "host-details-dialog.password-not-forgotten",
                "why" => why.as_str(),
            )),
            Self::NothingToCopy => f.write_str(&tr!("host-details-dialog.nothing-to-copy")),
            Self::ClipboardRefused { why } => f.write_str(&tr!(
                "host-details-dialog.clipboard-refused",
                "why" => why.as_str(),
            )),
        }
    }
}

impl std::error::Error for HostDetailsError {}

impl From<HostDetailsError> for String {
    fn from(error: HostDetailsError) -> String {
        error.to_string()
    }
}

impl HostPanel {
    /// The key a host's password is stored under — the **effective** address
    /// of the details, minted once.
    ///
    /// The bookmark's own fields are **not** the source: a bookmark that
    /// leaves the user empty means "the default", and the key must be the
    /// effective one. [`Self::open`] builds it and [`Self::adopt`] re-mints
    /// it, and no second minting of the key exists.
    fn key_of(details: &HostDetails) -> SecretKey {
        SecretKey::ssh(
            &value_of(details, "hostname").unwrap_or_default(),
            port_of(details),
            &value_of(details, "user").unwrap_or_default(),
        )
    }

    /// Builds the panel for one host.
    ///
    /// The details are **read here**, once: the panel is a snapshot, and a panel
    /// that re-read the store on every row would be a panel that could show two
    /// different answers in two frames.
    pub fn open(
        alias: &str,
        source: &HostSource,
    ) -> Result<Self, emuterra_core::host_details::DetailsError> {
        let details = host_details(
            alias,
            &source.ssh_config,
            &source.bookmarks,
            source.store.as_ref(),
            source.agent.as_ref(),
        )?;
        Ok(Self {
            alias: alias.to_string(),
            key: Self::key_of(&details),
            details,
            store: Arc::clone(&source.store),
            reveal_ms: source.reveal_s.saturating_mul(1000),
            clipboard_clear_ms: source.clipboard_clear_s.saturating_mul(1000),
            clock: Arc::clone(&source.clock),
            revealed_until: None,
            clipboard_clear_at: None,
            change: None,
        })
    }

    /// **Adopts** the files' truth — the panel's snapshot follows a commit
    /// instead of going stale beside it.
    ///
    /// The details are the ones re-derived from the files **after** the
    /// commit, the alias goes with them (a rename moved the host), and the
    /// **key is re-minted** from the effective address the details now hold —
    /// The password a commit writes belongs to the address
    /// the file holds **after** the commit, never to the snapshot that was
    /// here before it. One re-minting, from the one minting rule
    /// ([`Self::key_of`]), so a stale key is not a thing the caller can
    /// forget to refresh.
    /// Re-mints the **key** the password is written under, from the
    /// **address** the files hold after a commit.
    ///
    /// ## Why the address and not the details
    ///
    /// Because the details are a **re-read**, and a re-read can fail: a write
    /// that succeeded and a re-read that did not would leave the password
    /// under the **old** address — a password nobody can use, and the sheet
    /// would say it was saved. The address is the file's own, so it cannot
    /// fail.
    ///
    /// ## Why the old secret is **not** deleted
    ///
    /// Because another bookmark may use that address: a secret does not travel
    /// from one host to another, and deleting it would take a password away
    /// from a host that still needs it. The sheet **says** it (the
    /// `wrote-password-moved` clause), so the person knows the store holds it.
    pub fn adopt_address(&mut self, hostname: &str, port: u16, user: &str) {
        self.key = SecretKey::ssh(hostname, port, user);
    }

    /// Adopts the **details** the files hold after a commit.
    ///
    /// ## The **key** is not re-minted here
    ///
    /// Because the key is the **address**'s, and the address after a commit
    /// is the **file's** own — the merged bookmark's. The window mints it
    /// with [`Self::adopt_address`], right after this call: a re-read of the
    /// files can fail, and a key minted from a re-read that failed is the
    /// **old** address — a password written under it is a password nobody can
    /// use.
    pub fn adopt(&mut self, details: HostDetails) {
        self.alias = details.alias.clone();
        self.details = details;
    }

    /// The **key** the panel writes the password under — the address's own.
    ///
    /// It is public because the rule is the panel's and a test has to be able
    /// to ask the panel which address it writes under. The key is an
    /// **address** (a user, a host and a port), never a secret.
    pub fn key(&self) -> &SecretKey {
        &self.key
    }

    /// The alias the panel is about.
    pub fn alias(&self) -> &str {
        &self.alias
    }

    /// The details behind the panel.
    pub fn details(&self) -> &HostDetails {
        &self.details
    }

    /// Whether the store is **locked** — it holds the password, but it cannot
    /// answer until the master password has been given.
    pub fn is_store_locked(&self) -> bool {
        self.details.store_locked
    }

    /// The **store's** note, in the words a person reads.
    ///
    /// `None` when the store answered. A **locked** store gets the
    /// catalogue's own sentence — *"The vault is locked"* — because the raw
    /// error names a path and a rule, and the panel's job here is to say what
    /// happened and to offer the way out.
    pub fn store_note(&self) -> Option<String> {
        let note = self.details.store_note.as_ref()?;
        if self.details.store_locked {
            Some(tr!("vault-dialog.locked").to_string())
        } else {
            Some(note.clone())
        }
    }

    /// Whether the form that changes the password is open.
    pub fn is_changing(&self) -> bool {
        self.change.is_some()
    }

    /// The panel, as the window draws it.
    ///
    /// ## The secret row and the value
    ///
    /// The row's **hidden** text is always the mask; the value is put in the
    /// row only while the reveal is on, and the row is the one place the
    /// painter gets it. Every projection of the panel — `ModalRow::text`,
    /// `TerminalApp::modal_lines` — says the mask.
    pub fn modal(&self) -> Modal {
        if self.change.is_some() {
            return self.change_modal();
        }
        let mut rows = Vec::new();
        rows.push(ModalRow::Text(self.alias.clone()));
        rows.push(ModalRow::Text(self.target_line()));

        for value in &self.details.values {
            // A **record** row, not a labelled pair: the directive's own
            // name, its value and where the value came from are three
            // columns of one table, and the name is data the files wrote,
            // not a label from the catalogue.
            rows.push(ModalRow::Text(format!(
                "{:<18} {}   {}",
                value.name,
                value.value,
                source_text(&value.source)
            )));
        }

        rows.push(ModalRow::Heading(tr!("host-details-dialog.password")));
        rows.push(self.secret_row());

        // The **store's** note — why the store could not answer. It is drawn
        // whenever there is one: a panel that said "no saved password" while
        // the store was locked would send a person to the wrong place. It
        // stays a `Text` row — it names the state the *Unlock*
        // button answers, and with the help off a person still has to see
        // why the password below it says nothing.
        if let Some(note) = self.store_note() {
            rows.push(ModalRow::Text(note));
        }

        if !self.details.identities.is_empty() {
            rows.push(ModalRow::Heading(tr!("host-details-dialog.keys")));
            for identity in &self.details.identities {
                // Each fact about a key is a **labelled** row: the
                // catalogue's word in the label column and the key's own
                // data in the control column. They were one `{:<18}`-padded
                // sentence — a glued pair the painter cannot align with the
                // panel's other labels.
                rows.push(ModalRow::Labelled {
                    label: tr!("host-details-dialog.identity"),
                    value: identity.path.display().to_string(),
                });
                rows.push(ModalRow::Labelled {
                    label: tr!("host-details-dialog.type"),
                    value: identity
                        .algorithm
                        .as_deref()
                        .unwrap_or(tr!("host-details-dialog.unknown").as_str())
                        .to_string(),
                });
                rows.push(ModalRow::Labelled {
                    label: tr!("host-details-dialog.fingerprint"),
                    value: identity
                        .fingerprint_sha256
                        .as_deref()
                        .unwrap_or(tr!("host-details-dialog.unknown").as_str())
                        .to_string(),
                });
                if let Some(note) = &identity.note {
                    rows.push(ModalRow::Labelled {
                        label: tr!("host-details-dialog.note"),
                        value: note.clone(),
                    });
                }
                rows.push(ModalRow::Labelled {
                    label: tr!("host-details-dialog.agent"),
                    value: match identity.in_agent {
                        Some(true) => tr!("host-details-dialog.holds-this-key"),
                        Some(false) => tr!("host-details-dialog.does-not-hold-this-key"),
                        None => tr!("host-details-dialog.not-asked"),
                    },
                });
            }
        }

        let buttons = self.action_buttons();
        // The host operations stay together in the body. Closing is a separate
        // footer action, so it cannot be mistaken for a host operation.
        rows.push(ModalRow::Buttons {
            buttons,
            selected: 0,
        });
        rows.push(ModalRow::Buttons {
            buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
            selected: 0,
        });

        Modal::new(
            tr!("host-details-dialog.title-for", "host" => self.alias.as_str()),
            rows,
        )
        .with_purpose(ModalPurpose::Host)
    }

    /// The panel's own **actions** — the buttons a person presses.
    ///
    /// **One list, and not two.** The sheet draws them now — the sheet *is*
    /// this panel over the grid — and the panel's own modal (the password
    /// change's form and the old snapshot rows) draws them too, so the list
    /// lives here and both callers read it.
    ///
    /// The password's three — *Show*, *Copy*, *Forget* — are the sheet's
    /// **side effects**: they happen at once, and the sheet
    /// says which one it did.
    pub fn action_buttons(&self) -> Vec<ModalButton> {
        let mut buttons = Vec::new();
        if self.details.password_saved {
            if self.revealed_until.is_some() {
                buttons.push(ModalButton::new(HIDE, tr!("host-details-dialog.hide")));
            } else {
                buttons.push(ModalButton::new(SHOW, tr!("host-details-dialog.show")));
            }
            buttons.push(ModalButton::new(COPY, tr!("button-copy")));
            // **Forget** throws the saved password away, so it wears the
            // danger look and stands off from its neighbours.
            buttons.push(
                ModalButton::new(FORGET, tr!("host-details-dialog.forget"))
                    .danger()
                    .separated(),
            );
        } else if self.details.store_locked {
            // A **locked** store cannot take a password, and it cannot say
            // whether it holds one — so the button is the **unlock**, which
            // is the way out. The password's own buttons come back when the
            // store can answer.
            buttons.push(ModalButton::new(UNLOCK, tr!("button-unlock")));
        }
        // **Install or rotate, never both**: a host with no private key has
        // nothing to rotate, and a host with one is refused an install — so
        // the panel offers the one that can happen.
        if self.details.identities.iter().any(|i| i.path.exists()) {
            buttons.push(ModalButton::new(
                ROTATE,
                tr!("host-details-dialog.rotate-key"),
            ));
        } else {
            buttons.push(ModalButton::new(
                INSTALL,
                tr!("host-details-dialog.install-key"),
            ));
        }
        // The keys the server accepts for this account (remote authorized keys).
        buttons.push(ModalButton::new(
            REMOTE_KEYS,
            tr!("host-details-dialog.server-keys"),
        ));
        // It is here because this panel is where a person reads what the
        // session would use — the same reason the rotation is here.
        buttons.push(ModalButton::new(
            SAVE_AS_PRESET,
            tr!("host-details-dialog.save-as-preset"),
        ));
        buttons
    }

    /// The form that changes the password.
    ///
    /// **Two fields and not one**: a password typed twice is the only way the
    /// person can be sure of what they typed, and the mismatch is said on the
    /// panel rather than guessed at.
    fn change_modal(&self) -> Modal {
        let mut rows = Vec::new();
        rows.push(ModalRow::Heading(tr!(
            "host-details-dialog.change-the-password-of",
            "alias" => &self.alias
        )));
        let error = self.change.as_ref().and_then(|c| {
            c.error
                .as_deref()
                .map(|text| (text.to_string(), c.under_confirm))
        });
        let store = store_word(self.store.display_name());
        rows.push(ModalRow::Input {
            key: "new-password".to_string(),
            label: tr!("host-details-dialog.new-password").to_string(),
            field: Field::default().masked(true),
        });
        // The refusal stands under the field it is about.
        if let Some((text, false)) = &error {
            rows.push(ModalRow::Status {
                text: text.clone(),
                tone: crate::modal::Tone::Error,
            });
        }
        rows.push(ModalRow::Input {
            key: "confirm-password".to_string(),
            label: tr!("host-details-dialog.again").to_string(),
            field: Field::default().masked(true),
        });
        if let Some((text, true)) = &error {
            rows.push(ModalRow::Status {
                text: text.clone(),
                tone: crate::modal::Tone::Error,
            });
        }
        // The hint stands under the fields it explains.
        rows.push(ModalRow::Help(tr!(
            "host-details-dialog.the-password-goes-into",
            "store" => &store
        )));
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // **Save** is the action the panel exists for.
                ModalButton::new(SAVE, tr!("button-save")).primary(),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            selected: 0,
        });
        Modal::new(tr!(CHANGE_TITLE), rows)
            .with_purpose(ModalPurpose::Host)
            .with_help_kind("host-details-change-password")
    }

    /// The password row: the mask, and — while the reveal is on — the value.
    fn secret_row(&self) -> ModalRow {
        // A **locked** store cannot say whether it holds a password, so the row
        // does not say "no saved password" either: that would be a claim the
        // store never made. It says where the password is.
        let hidden = if self.details.store_locked {
            tr!("host-details-dialog.password-locked")
        } else if self.details.password_saved {
            MASK_CHAR.to_string()
        } else {
            tr!(NO_PASSWORD)
        };
        let revealed = self.revealed_secret();
        ModalRow::Secret {
            key: PASSWORD_KEY.to_string(),
            label: tr!("host-details-dialog.saved").to_string(),
            hidden,
            revealed,
        }
    }

    /// The secret while the reveal is on, and `None` otherwise.
    ///
    /// **One** read for two rows, and one clock under them: the panel's own
    /// [`ModalRow::Secret`] and the sheet's password field both take the revealed
    /// value from here, so they cannot show two different values — and a panel
    /// that was never drawn never asks the store for a secret.
    pub fn revealed_secret(&self) -> Option<Secret> {
        self.revealed_until?;
        match self.store.get(&self.key) {
            Ok(Some(secret)) => Some(secret),
            Ok(None) => None,
            Err(_) => None,
        }
    }

    /// The line that says which host this is, in the form a person would type.
    fn target_line(&self) -> String {
        let host = value_of(&self.details, "hostname").unwrap_or_default();
        let user = value_of(&self.details, "user").unwrap_or_default();
        let port = port_of(&self.details);
        format!("{user}@{host}:{port}")
    }

    /// Shows the password, for `ui.password_reveal_s`.
    ///
    /// The **value is not fetched here**: the row fetches it when it is built,
    /// so a panel that was never drawn never asked the store for a secret.
    pub fn show(&mut self) {
        if !self.details.password_saved {
            return;
        }
        self.revealed_until = Some(self.clock.now_ms().saturating_add(self.reveal_ms));
    }

    /// Hides the password again.
    pub fn hide(&mut self) {
        self.revealed_until = None;
    }

    /// Whether the password is on the screen right now.
    pub fn is_revealed(&self) -> bool {
        self.revealed_until.is_some()
    }

    /// Copies the password to the clipboard, and arms the clear.
    pub fn copy(&mut self, clipboard: &mut dyn Clipboard) -> Result<(), HostDetailsError> {
        let secret = self.saved_secret()?;
        self.put_on_clipboard(&secret, clipboard)
    }

    /// The saved password, or the reason there is none to read.
    fn saved_secret(&self) -> Result<Secret, HostDetailsError> {
        if !self.details.password_saved {
            return Err(HostDetailsError::NoSavedPasswordToCopy);
        }
        match self.store.get(&self.key) {
            Ok(Some(secret)) => Ok(secret),
            Ok(None) => Err(HostDetailsError::NoSavedPasswordToCopy),
            Err(e) => Err(HostDetailsError::PasswordNotRead { why: e.to_string() }),
        }
    }

    /// The **one** clipboard write, and the **one** place the clear is armed.
    ///
    /// Every copy goes through here — the panel's and the sheet's, of the saved
    /// value and of the typed one — so the program has one clipboard write for a
    /// password and one clear, not one per button. The value is exposed at this
    /// boundary and nowhere else.
    fn put_on_clipboard(
        &mut self,
        secret: &Secret,
        clipboard: &mut dyn Clipboard,
    ) -> Result<(), HostDetailsError> {
        clipboard
            .set_text(secret.expose())
            .map_err(|e| HostDetailsError::ClipboardRefused { why: e.to_string() })?;
        self.clipboard_clear_at = Some(self.clock.now_ms().saturating_add(self.clipboard_clear_ms));
        Ok(())
    }

    /// Whether the clipboard is due to be cleared.
    pub fn clipboard_is_due(&self) -> bool {
        self.clipboard_clear_at
            .is_some_and(|at| self.clock.now_ms() >= at)
    }

    /// The moment the clipboard is cleared, in the clock's units.
    pub fn clipboard_clear_at(&self) -> Option<u64> {
        self.clipboard_clear_at
    }

    /// Forgets that a copy is waiting to be cleared.
    ///
    /// The window calls this when it has cleared the clipboard, so the panel
    /// does not clear it again on every frame after that.
    pub fn clear_clipboard_timer(&mut self) {
        self.clipboard_clear_at = None;
    }

    /// Opens the form that changes the password.
    pub fn begin_change(&mut self) {
        self.change = Some(ChangeForm::default());
    }

    /// Leaves the form without saving.
    pub fn cancel_change(&mut self) {
        self.change = None;
    }

    /// The reason the last change was refused, if it was.
    pub fn change_error(&self) -> Option<&str> {
        self.change.as_ref().and_then(|c| c.error.as_deref())
    }

    /// Saves a new password — the two values must be the same.
    ///
    /// The two values arrive as `String`s because they were typed into two
    /// fields; they are turned into a [`Secret`] **here**, and the `Secret` is
    /// what the store gets. The `String`s are dropped as soon as the `Secret`
    /// has taken their bytes.
    pub fn save_password(&mut self, first: &str, second: &str) -> Result<(), HostDetailsError> {
        if first != second {
            let message = tr!("host-details-dialog.passwords-differ");
            self.change = Some(ChangeForm {
                error: Some(message.to_string()),
                under_confirm: true,
            });
            return Err(HostDetailsError::PasswordsDiffer);
        }
        if first.is_empty() {
            self.change = Some(ChangeForm {
                error: Some(tr!(EMPTY_PASSWORD)),
                under_confirm: false,
            });
            return Err(HostDetailsError::EmptyPassword);
        }
        let secret = Secret::new(first.to_string());
        if let Err(e) = self.store.set(&self.key, &secret) {
            let message = tr!("host-details-dialog.password-not-saved", "why" => &e.to_string());
            self.change = Some(ChangeForm {
                error: Some(message.clone()),
                under_confirm: false,
            });
            return Err(HostDetailsError::PasswordNotSaved { why: e.to_string() });
        }
        self.details.password_saved = true;
        self.change = None;
        Ok(())
    }

    /// Forgets the saved password.
    pub fn forget(&mut self) -> Result<(), HostDetailsError> {
        if !self.details.password_saved {
            return Err(HostDetailsError::NoSavedPasswordToForget);
        }
        if let Err(e) = self.store.delete(&self.key) {
            return Err(HostDetailsError::PasswordNotForgotten { why: e.to_string() });
        }
        self.details.password_saved = false;
        self.revealed_until = None;
        Ok(())
    }

    /// Whether anything changed that the panel has to be rebuilt for.
    ///
    /// The reveal is the thing that changes **by itself**, and the panel is
    /// rebuilt when it ends: the value is dropped and the mask is back.
    pub fn tick(&mut self) -> bool {
        let expired = self
            .revealed_until
            .is_some_and(|until| self.clock.now_ms() >= until);
        if expired {
            self.revealed_until = None;
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// The sheet's three buttons
// ---------------------------------------------------------------------------

/// *Show*, *Copy* and *Forget* over the sheet's model, on the panel's own code.
///
/// The sheet's buttons are **side effects** and happen **at once**; only its
/// fields are pending. So they are not actions on the sheet's state at all: each
/// one calls the rule the panel already has — the reveal's clock, the clipboard
/// write and its clear, the store's deletion — and only *Forget* touches the
/// sheet, to record a fact the store has already made true.
impl HostPanel {
    /// The sheet's *Show*: the secret is revealed **now**, for
    /// `ui.password_reveal_s`, and [`HostPanel::tick`] ends the reveal by itself.
    ///
    /// [`HostPanel::show`] is the code and the window: the sheet's *Show* is the
    /// same act on the same clock, so there is no second timer to disagree with
    /// the first. The answer is whether there is something to reveal — a host
    /// with no saved password reveals nothing, and the sheet's button must not
    /// claim otherwise.
    pub fn sheet_show(&mut self) -> bool {
        self.show();
        self.is_revealed()
    }

    /// The sheet's *Copy*: the clipboard is written **at once**, before any
    /// commit, and the sheet is **left unchanged**.
    ///
    /// The sheet arrives as `&SessionSheet` — shared — so this cannot turn the
    /// copy into a pending value: the pending map is not reachable through a
    /// shared reference. The value copied is the one the person typed when there
    /// is one (someone who edited the field and pressed *Copy*
    /// wants the new password) and the saved one when there is not; the saved
    /// value is [`HostPanel::copy`]'s, the panel's own code.
    ///
    /// An empty typed value is refused rather than written: `""` is not a
    /// password, and writing it would take the clipboard with it — the same rule
    /// `clipboard::copy_selection` records for a selection that has no text.
    pub fn sheet_copy(
        &mut self,
        sheet: &SessionSheet,
        clipboard: &mut dyn Clipboard,
    ) -> Result<Copied, HostDetailsError> {
        match sheet.pending_password() {
            Some(typed) if typed.expose().is_empty() => Err(HostDetailsError::NothingToCopy),
            Some(typed) => {
                self.put_on_clipboard(&typed, clipboard)?;
                Ok(Copied::Pending)
            }
            None => {
                self.copy(clipboard)?;
                Ok(Copied::Saved)
            }
        }
    }

    /// The sheet's *Forget*: the store's deletion happens **before** the sheet
    /// says so.
    ///
    /// [`HostPanel::forget`] is the deletion — the key the password is under, the
    /// store it goes to and the reveal's end are its rule, and this adds none.
    /// The sheet learns that the password is gone only after that answered `Ok`,
    /// so a store that refused leaves the sheet saying the password is still
    /// saved. A sheet that said it first would say it about a password that is
    /// still in the store.
    pub fn sheet_forget(&mut self, sheet: &mut SessionSheet) -> Result<(), HostDetailsError> {
        self.forget()?;
        sheet.password_forgotten();
        Ok(())
    }

    /// The sheet commit's password half: the value the person typed is written
    /// through **this** panel's store.
    ///
    /// [`SessionSheet::pending_password`] is the one pending value whose writer
    /// is not the settings file: the credential store holds it, the panel knows
    /// the key it is stored under — minted from the host's own details — and
    /// [`HostPanel::save_password`] is the write. Two writers of one password
    /// would be one answer here and another there when one of them was asked to
    /// handle the key's minting.
    ///
    /// The **empty** typed value never reaches here: the sheet's commit path
    /// refuses it at the row **before** the store is asked, with the same
    /// sentence the save form uses ([`EMPTY_PASSWORD`]) — a store cannot be
    /// asked to remember nothing. The sheet is marked only **after** the store
    /// answered `Ok`, the same order *Forget* keeps: a store that refused
    /// leaves the sheet saying the password is still what it was. The sheet
    /// commit's password half: the value the person typed is written through
    /// **this** panel's store.
    ///
    /// [`SessionSheet::pending_password`] is the one pending value whose writer
    /// is not the settings file: the credential store holds it, the panel knows
    /// the key it is stored under — minted from the host's own details — and
    /// [`HostPanel::save_password`] is the write. Two writers of one password
    /// would be one answer here and another there when one of them was asked to
    /// handle the key's minting.
    ///
    /// The **empty** typed value never reaches here: the sheet's commit path
    /// refuses it at the row **before** the store is asked, with the same
    /// sentence the save form uses ([`EMPTY_PASSWORD`]) — a store cannot be
    /// asked to remember nothing. The sheet is marked only **after** the store
    /// answered `Ok`, the same order *Forget* keeps: a store that refused
    /// leaves the sheet saying the password is still what it was.
    pub fn sheet_commit_password(
        &mut self,
        sheet: &mut crate::session_sheet::SessionSheet,
        typed: &Secret,
    ) -> Result<(), HostDetailsError> {
        if let Err(e) = self.store.set(&self.key, typed) {
            return Err(HostDetailsError::PasswordNotSaved { why: e.to_string() });
        }
        self.details.password_saved = true;
        sheet.password_saved();
        Ok(())
    }

    /// How many marks the sheet's mask draws, **and nothing else**.
    ///
    /// The mask is one [`MASK_CHAR`] per **grapheme** of the saved password —
    /// a value with an accented spelling or a family name's sign in it counts
    /// each sign once, so the sheet draws the length a person typed and not an
    /// arbitrary batch. The answer is a **count**, and never the value: the
    /// accessor carries no more than the length a mask needs, the same boundary
    /// [`Secret`]'s redacted projections keep — a number is not a password, and
    /// the sheet has nothing else to ask the store for. A host with no saved
    /// password has no row and `0`, which a builder turns into no mask at all.
    pub fn password_graphemes(&self) -> usize {
        if !self.details.password_saved {
            return 0;
        }
        use unicode_segmentation::UnicodeSegmentation;
        match self.store.get(&self.key) {
            Ok(Some(secret)) => secret.expose().graphemes(true).count(),
            _ => 0,
        }
    }

    /// The password's **mask** — what the sheet draws while the value is
    /// hidden.
    ///
    /// **One bullet per grapheme** of the saved password, so the row is the
    /// same width whether the value is hidden or shown: a reveal that made the
    /// row wider would make the panel one line taller and push **its own
    /// buttons** out of the window — the defect the mouse-only sweep found
    /// (the host panel's *Show* did not become *Hide*).
    ///
    /// A host with **no** saved password has no mask to draw, and the row says
    /// so instead.
    pub fn password_mask(&self) -> String {
        let count = self.password_graphemes();
        if count == 0 {
            tr!(NO_PASSWORD)
        } else {
            MASK_CHAR.to_string().repeat(count)
        }
    }
}

/// The store's display name in the catalogue's words: the secrets crate names
/// the store in English (it has no catalogue), so the panel translates the
/// three names it knows and keeps any other name as it is.
pub(crate) fn store_word(name: &str) -> String {
    match name {
        "the encrypted vault file" => tr!("host-details-dialog.store-vault"),
        "the system keychain" => tr!("host-details-dialog.store-keychain"),
        "this program's memory (nothing is written to disk)" => {
            tr!("host-details-dialog.store-memory")
        }
        other => other.to_string(),
    }
}

/// The value of one row of the details, by its name.
fn value_of(details: &HostDetails, name: &str) -> Option<String> {
    details
        .values
        .iter()
        .find(|v| v.name == name)
        .map(|v| v.value.clone())
}

/// The port of the host, as a number.
fn port_of(details: &HostDetails) -> u16 {
    value_of(details, "port")
        .and_then(|p| p.trim().parse::<u16>().ok())
        .unwrap_or(emuterra_sshconf::defaults::DEFAULT_SSH_PORT)
}

/// Where a value came from, in a sentence a person reads.
fn source_text(source: &emuterra_core::host_details::Source) -> String {
    use emuterra_core::host_details::Source;
    match source {
        Source::Default => tr!("host-details-dialog.source.default"),
        Source::SshConfig { file, line } => format!("← {}:{}", file.display(), line),
        Source::Bookmark => tr!("host-details-dialog.source.bookmark"),
        Source::Runtime => tr!("host-details-dialog.source.runtime"),
    }
}

/// The title of the form that changes the password.
const CHANGE_TITLE: &str = "host-details-dialog.change-title";

/// What the panel says when there is no saved password.
const NO_PASSWORD: &str = "host-details-dialog.no-saved-password";
