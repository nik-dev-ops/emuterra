//! The window's **updater panel**.
//!
//! ## What the panel is
//!
//! The window's *Help → Check for updates…* row opens it. It answers three
//! questions, in this order:
//!
//! 2. **what does the server offer?** — the version the check found, if a
//!    check has been made;
//! 3. **may it be installed?** — and the answer is **no**, until the
//!    release key is in the binary (see below).
//!
//! ## The **interlock**: nothing may be installed from a published key
//!
//! The compiled-in minisign key is still the **published test key**
//! ([`emuterra_update::key`]): its secret is in public, so **anybody** can
//! sign a manifest this build would believe — and a build installed from such
//! a manifest is a build somebody else wrote.
//!
//! So the panel **says so**, and the window refuses the install. The refusal
//! is not a bug in the panel: it is the reason the panel can be opened at all
//! in a build that carries a published key.
//!
//! ## The rule: **installing always asks**
//!
//! *"Checking is on by default … **installing always asks**"*. The rule is
//! [`install_step`], and it is a **pure function** of two facts — what is on
//! offer and whether the person has confirmed — so that the window and the test
//! cannot disagree about it.
//!
//! ## The check runs on a **worker thread**
//!
//! The window's thread draws; it does not wait for a server. So the check runs
//! on a thread of its own and reaches the window through a channel, and the
//! window's tick drains it — the same shape as the rotation's worker.

use crate::modal::{Modal, ModalButton, ModalRow, Tone};
use emuterra_session::tr;
use std::sync::mpsc::Receiver;

/// The button that asks for the install.
pub const INSTALL: &str = "install";
/// The button that closes the panel.
pub const CLOSE: &str = "close";
/// The button that confirms the install.
pub const CONFIRM: &str = "confirm";
/// The button that cancels the install.
pub const CANCEL: &str = "cancel";

/// The updater's facts, as the panel shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateFacts {
    /// The update server — `None` when `update.url` is empty.
    pub server: Option<String>,
    /// The channel the program is on.
    pub channel: String,
    /// Whether the program checks for a new version on its own.
    pub automatic: bool,
    /// The version that is waiting for the next start.
    pub staged: Option<String>,
    /// The version the check found.
    pub available: Option<String>,
    /// Whether the compiled-in key is still the published **test** key.
    ///
    /// `true` means **nothing may be installed**.
    pub test_key: bool,
    /// Why the last check **failed**, when it did (the fetch, the signature, the manifest).
    pub error: Option<String>,
    /// Whether a check has **finished** (successfully or not) since the panel was opened.
    pub checked: bool,
}

/// The **one** thing the update page says about the check.
///
/// Before this the page printed "nothing newer to install" next to a fetch error, and also
/// when no server was configured at all: two sentences that cannot both be true.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    /// `update.url` is empty: there is nobody to ask.
    NotConfigured,
    /// A server is named and the check has not answered yet.
    Checking,
    /// The check failed; the reason is the error's.
    CannotCheck(String),
    /// The check found a version.
    Available(String),
    /// The check ran and found nothing newer.
    UpToDate,
}

impl UpdateFacts {
    /// The one status the page shows.
    pub fn status(&self) -> UpdateStatus {
        if self.server.is_none() {
            return UpdateStatus::NotConfigured;
        }
        if let Some(why) = &self.error {
            return UpdateStatus::CannotCheck(why.clone());
        }
        if let Some(version) = &self.available {
            return UpdateStatus::Available(version.clone());
        }
        if self.checked {
            UpdateStatus::UpToDate
        } else {
            UpdateStatus::Checking
        }
    }
}

impl UpdateFacts {
    /// The facts of a program that is **not** configured — no server named.
    pub fn unconfigured() -> UpdateFacts {
        UpdateFacts {
            server: None,
            channel: "stable".to_string(),
            automatic: true,
            staged: None,
            available: None,
            test_key: emuterra_update::key::is_test_key(),
            error: None,
            checked: false,
        }
    }
}

/// What the window does when the person asks to install an update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallStep {
    /// There is nothing to install.
    Nothing,
    /// The question is **asked** — and nothing has been installed.
    Ask {
        /// The version that is on offer.
        version: String,
    },
    /// The install happens — the person has said yes.
    Install {
        /// The version that is installed.
        version: String,
    },
    /// The install is **refused**, and the reason is why.
    Refused {
        /// The sentence the person is shown.
        reason: String,
    },
}

/// The rule: **installing always asks**.
///
/// The two facts are *what is on offer* and *whether the person confirmed*.
/// There is **no** arm that installs without a confirmation, so a caller that
/// wants an install has to come through the question — and the test says so.
///
/// The refusal is **not** here: it is a fact about the **binary** (the
/// compiled-in key is the published test key), and the caller checks it before
/// it asks.
pub fn install_step(facts: &UpdateFacts, confirmed: bool) -> InstallStep {
    let Some(version) = facts.available.clone().or_else(|| facts.staged.clone()) else {
        return InstallStep::Nothing;
    };
    if confirmed {
        InstallStep::Install { version }
    } else {
        InstallStep::Ask { version }
    }
}

/// The panel's rows, as the window draws them.
pub fn rows(facts: &UpdateFacts) -> Vec<ModalRow> {
    let server = facts
        .server
        .clone()
        .unwrap_or_else(|| tr!("update.no-server"));
    let channel = facts.channel.clone();
    let state = if facts.automatic {
        tr!("update.on")
    } else {
        tr!("update.off")
    };
    let mut rows = vec![ModalRow::Heading(tr!("update.title"))];
    // The server, the channel and the automatic check are **labelled** rows:
    // the catalogue's word in the label column and the fact in the control
    // column. Each one was one glued sentence — a label and a value in a
    // `Text` row the painter cannot align with the rest.
    rows.push(ModalRow::Labelled {
        label: tr!("update.server"),
        value: server,
    });
    rows.push(ModalRow::Labelled {
        label: tr!("update.channel"),
        value: channel,
    });
    rows.push(ModalRow::Labelled {
        label: tr!("update.automatic"),
        value: state,
    });
    // What the check found is an info bar, toned by what it found.
    let (tone, text) = match facts.status() {
        UpdateStatus::NotConfigured => (Tone::Plain, tr!("update.not-configured")),
        UpdateStatus::Checking => (Tone::Plain, tr!("update.checking")),
        UpdateStatus::CannotCheck(why) => (
            Tone::Warning,
            tr!("update.cannot-check", "why" => why.as_str()),
        ),
        UpdateStatus::Available(version) => (
            Tone::Accent,
            tr!("update.available", "version" => version.as_str()),
        ),
        UpdateStatus::UpToDate => (Tone::Success, tr!("update.up-to-date")),
    };
    rows.push(ModalRow::InfoBar { tone, text });
    if let Some(version) = &facts.staged {
        rows.push(ModalRow::InfoBar {
            tone: Tone::Success,
            text: tr!("update.staged", "version" => version.as_str()),
        });
    }
    if facts.test_key {
        rows.push(ModalRow::InfoBar {
            tone: Tone::Warning,
            text: tr!("update.test-key"),
        });
    }
    // The foot's **order** is the window's one rule: the **primary** first,
    // then the secondary actions, right-aligned — `button_paint_order`, the
    // Windows order.
    let mut buttons = vec![ModalButton::new(CLOSE, tr!("button-close"))];
    if facts.available.is_some() || facts.staged.is_some() {
        // **Install** is the action the panel exists for.
        buttons.push(ModalButton::new(INSTALL, tr!("update.install")).primary());
    }
    // **Close** is the default: an update that is only being looked at is
    // not an update anybody asked to install.
    let selected = 0;
    rows.push(ModalRow::Buttons { buttons, selected });
    rows
}

/// The panel that **asks** whether the update may be installed.
///
/// The question is its own panel, and the answer is its own button: the
/// button that says yes is the only way the install can happen.
///
/// ## The body sentence is never a help row
///
/// The catalogue's site here is that body, and it is **what the two
/// buttons answer**: which version, and when it lands. A person weighing
/// *Install* against the *Cancel* default has to read the sentence with
/// the help off too — the delete count's rule (dcda28f2) — so its kind is
/// `Text` and stays `Text`.
///
/// ## The kind is **stated**
///
/// `Modal::new` drops the heading above the body because it equals the
/// title, which leaves the body at row 0, and the same
/// constructor's rule used to promote any row-0 `Text` past its character
/// threshold to `Help`. The rendered body passes that threshold for
/// versions of nine characters or more — this build's own candidate does,
/// and the Serbian sentence passes for any real version — so whether the
/// help toggle hid the question was a character count. The panel now
/// **states** that its first line is a question
/// ([`crate::modal::FirstRowKind::Question`]), and the promotion does not
/// touch it in either language.
pub fn confirmation_rows(version: &str) -> Vec<ModalRow> {
    vec![
        ModalRow::Heading(tr!("update.confirm-title")),
        // The question the *Install* button answers — `Text` deliberately: the panel states that its first line is a question, so
        // the row-0 promotion does not touch it.
        ModalRow::Text(tr!(
            "update.confirm-body",
            "version" => version
        )),
        ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                // **Install** is the action the panel exists for — and it
                // is **not** the default: *Cancel* is.
                ModalButton::new(CONFIRM, tr!("update.confirm-button")).primary(),
            ],
            // The default is **Cancel**: a stray `Enter` on a question whose
            // wrong answer costs something must do nothing.
            selected: 0,
        },
    ]
}

/// The panel that says **where the notices are**.
pub fn licences_rows(path: Option<&str>, crates: usize, assets: usize) -> Vec<ModalRow> {
    let mut rows = vec![ModalRow::Heading(tr!("licences.title"))];
    match path {
        Some(path) => rows.push(ModalRow::Labelled {
            label: tr!("licences.path-label"),
            value: path.to_string(),
        }),
        None => rows.push(ModalRow::InfoBar {
            tone: Tone::Warning,
            text: tr!("licences.missing"),
        }),
    }
    let crates = crates.to_string();
    let assets = assets.to_string();
    rows.push(ModalRow::Labelled {
        label: tr!("licences.count-label"),
        value: tr!(
            "licences.count",
            "crates" => crates.as_str(),
            "assets" => assets.as_str()
        ),
    });
    rows.push(ModalRow::Buttons {
        buttons: vec![ModalButton::new(CLOSE, tr!("button-close"))],
        selected: 0,
    });
    rows
}

/// The notices file, **beside this program** — where the installer puts it.
///
/// `None` when there is none: a program that searched the whole disk for it
/// would be a program that reads the machine's directory layout for no
/// reason.
/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckOutcome {
    /// The version on offer — `None` when there is nothing new.
    pub version: Option<String>,
    /// The sentence the panel shows.
    pub reason: String,
}

/// Runs the check on a **worker thread** and hands the window an inbox.
///
/// The window's thread draws; it does not wait for a server. So the check
/// runs on a thread of its own, and the window drains the inbox in its
/// tick.
///
/// A program with **no server** named answers at once — there is nobody to
/// ask, and a thread that asks nobody is a thread that was started for
/// nothing.
pub fn spawn_check(
    facts: &UpdateFacts,
    record: Option<std::path::PathBuf>,
) -> Option<Receiver<Result<CheckOutcome, UpdateCheckError>>> {
    let server = facts.server.clone()?;
    if server.trim().is_empty() {
        return None;
    }
    let channel = facts.channel.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    // A check is remembered in the person's files; without them nobody is asked.
    let Some(record) = record else {
        let _ = tx.send(Err(UpdateCheckError::Refused {
            reason: tr!("update-panel.no-record"),
        }));
        return Some(rx);
    };
    std::thread::spawn(move || {
        let _ = tx.send(check_now(&server, &channel, record));
    });
    Some(rx)
}

/// Why the update check could not be made.
///
/// Each variant is **one** refusal of the check, and `Display` prints the
/// panel's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckError {
    /// The program's own version could not be read.
    BadVersion {
        /// The reason the parser gave.
        why: String,
    },
    /// The check itself was refused.
    Refused {
        /// The reason the updater gave.
        reason: String,
    },
}

impl std::fmt::Display for UpdateCheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadVersion { why } => {
                f.write_str(&tr!("update-panel.bad-version", "why" => why.as_str()))
            }
            Self::Refused { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for UpdateCheckError {}

impl From<UpdateCheckError> for String {
    fn from(error: UpdateCheckError) -> String {
        error.to_string()
    }
}

/// The check itself — the fetch, the verification and the decision.
fn check_now(
    server: &str,
    channel: &str,
    record: std::path::PathBuf,
) -> Result<CheckOutcome, UpdateCheckError> {
    let channel =
        emuterra_update::Channel::parse(channel).unwrap_or(emuterra_update::Channel::Stable);
    let settings = emuterra_update::UpdateSettings::new(server, channel, true, 24);
    let current = emuterra_update::Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| {
        UpdateCheckError::BadVersion {
            why: e.text.to_string(),
        }
    })?;
    let target = emuterra_update::current_target();
    let transport = emuterra_update_http::HttpTransport::with_default_timeout();
    let found = emuterra_update::CheckLog::new(record)
        .check(
            &transport,
            &settings,
            &current,
            &target,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        )
        .map_err(|e| UpdateCheckError::Refused {
            reason: e.to_string(),
        })?;
    let version = match &found.decision {
        emuterra_update::Decision::Update { version, .. } => Some(version.to_string()),
        _ => None,
    };
    Ok(CheckOutcome {
        version,
        reason: found.decision.reason(),
    })
}

/// The window's own state of the updater.
///
/// **One field** in the window, and it holds the facts, the worker that is
/// checking and the version that waits for a confirmation — because the three
/// are one thing: what the updater knows.
#[derive(Debug, Default)]
pub struct UpdateState {
    /// What the panel shows.
    pub facts: UpdateFacts,
    /// The worker that is checking, when one is.
    pub checking: Option<Receiver<Result<CheckOutcome, UpdateCheckError>>>,
    /// The version that waits for the person's confirmation.
    pub confirming: Option<String>,
}

impl UpdateState {
    /// The panel, as the window draws it.
    pub fn modal(&self) -> Modal {
        Modal::new(tr!("update.title"), rows(&self.facts))
            .with_purpose(crate::modal::ModalPurpose::Updates)
    }

    /// The **confirmation** panel, when one is asked for.
    pub fn confirmation(&self) -> Option<Modal> {
        let version = self.confirming.as_ref()?;
        Some(
            Modal::new_with_first_row(
                tr!("update.confirm-title"),
                confirmation_rows(version),
                crate::modal::FirstRowKind::Question,
            )
            .with_purpose(crate::modal::ModalPurpose::Updates)
            .with_help_kind("update-install-confirm"),
        )
    }
}
