//! The **Connect dialog**.
//!
//! ## What it is
//!
//! The **Quick-connect field's long form**: a panel that takes a host, a port, a
//! user, an auth mode and a "save as bookmark" switch, and connects. The
//! Quick-connect row takes an **alias** and nothing else; this panel takes the
//! values a person types when the host is not in `~/.ssh/config` — or when it is
//! and the port is not the one the config says.
//!
//! ## Why it is a **form** and not a widget tree
//!
//! Because [`crate::modal::Modal`] and [`crate::field::Field`] are the window's
//! two form primitives and a third kind of control would be a second answer to
//! "how does a person type a value into this window". Every row here is a
//! `ModalRow` — an input, a choice or a button bar — and the panel is read back
//! through [`crate::modal::Modal::submit`], which is the same read every other
//! panel in this window uses.
//!
//! ## The rules, and where each one is
//!
//! * **The auth mode is the schema's list.** [`auth_modes`] reads `ssh.password_policy`'s
//!   allowed values out of the schema, so the three names are **not** written out here: a
//!   fourth mode in the schema would be a mode this panel accepts, without a second table to
//!   keep in step. The mode is a **row of choices**, not a field to type into — a person who
//!   mistypes a mode gets a refusal, and a person who chooses one cannot get it wrong.
//! * **The port's default is the protocol's.** `emuterra_sshconf::defaults::DEFAULT_SSH_PORT`
//!   is the same constant the CLI's `bookmark add` uses.
//! * **A bookmark is written through [`emuterra_session::bookmarks::BookmarkStore`].**
//!   It is the only place in the program allowed to write `bookmarks.toml`, and
//!   the panel goes through it rather than writing a file of its own.
//! * **A name that is already taken is refused.** The CLI's `bookmark add`
//!   refuses to overwrite a bookmark, because a bookmark carries tunnels, tags
//!   and a note that a host name does not — and the same rule is here, for the
//!   same reason.
//!
//! ## The CLI's half
//!
//! The command is the same operation, from the shell.

use emuterra_session::bookmarks::{AuthSettings, Bookmark, BookmarkStore};
use emuterra_session::tr;
use emuterra_session::ConfigError;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};

/// The panel's title, and the heading it draws.
pub const TITLE: &str = "connect-dialog.title";

/// The key of the **host** row — the alias or the hostname to connect to.
pub const HOST: &str = "host";
/// The key of the **port** row.
pub const PORT: &str = "port";
/// The key of the **user** row.
pub const USER: &str = "user";
/// The key file override row.
pub const IDENTITY_FILE: &str = "identity-file";
/// The **Browse…** button beside the key file row: it
/// opens the OS's own Open dialog, filtered for key files, and fills the row.
pub const BROWSE: &str = "browse";

/// The advanced options expander (the jump host and the legacy switch).
pub const ADVANCED: &str = "advanced";
/// The key of the SSH `ProxyJump` row.
pub const PROXY_JUMP: &str = "proxy-jump";
/// The key of the **password** row.
pub const PASSWORD: &str = "session-password";
/// The key of the **auth mode** row.
pub const AUTH_MODE: &str = "auth-mode";
/// The key of the **legacy algorithms** row.
pub const LEGACY: &str = "legacy-algorithms";
/// The key of the **save as bookmark** row.
pub const SAVE: &str = "save-as-bookmark";
/// The key of the **bookmark name** row.
pub const BOOKMARK_NAME: &str = "bookmark-name";
/// The key of the **folder** row — the folder the bookmark is put in.
///
/// It is a row of its own because a bookmark's folder is the **tree's**
/// shape, and a tree that is shaped by hand needs a place to say so: the
/// sidebar's *New session in this folder…* and *Move to folder…* both write
/// this one field.
// A bookmark's group is free text, not a filesystem path. Keep its key distinct
// from dialogs that use `folder` for an actual path so the shared width table
// gives this field the same width as the other New session fields.
pub const FOLDER: &str = "bookmark-folder";

/// The key of the **Connect** button.
pub const CONNECT: &str = "connect";
/// The key of the **Cancel** button.
pub const CANCEL: &str = "cancel";

/// The values the panel starts with.
///
/// ## Why the caller hands them over
///
/// Because the window owns no settings: the port, the auth mode and the
/// "remember a password" switch are **the person's** settings, and the caller
/// that read them is the one that hands them over. The *schema* — which modes
/// exist — is read here, because a table of legal values is code and not a
/// setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    /// The port the field starts with.
    pub port: u16,
    /// The auth mode the field starts with.
    pub auth_mode: String,
    /// Whether a password may be remembered — `ssh.save_passwords`.
    pub remember: bool,
    /// Whether the **legacy algorithms** row starts on.
    ///
    /// The default is **off**, and it is off because the legacy set is the weak
    /// one: a session that asks for it says "this host is old", and a person
    /// who did not ask for it should not get it.
    pub legacy: bool,
}

impl Default for Defaults {
    /// The **schema's** defaults, and not a second table of them.
    ///
    /// The port is the protocol's (`DEFAULT_SSH_PORT`), the auth mode is the
    /// schema's `ssh.password_policy` default and "remember" is the schema's
    /// `ssh.save_passwords` default.
    fn default() -> Self {
        Defaults {
            port: emuterra_sshconf::defaults::DEFAULT_SSH_PORT,
            auth_mode: emuterra_session::defaults::default_str("ssh.password_policy").to_string(),
            remember: emuterra_session::defaults::default_bool("ssh.save_passwords"),
            legacy: false,
        }
    }
}

/// The auth modes this build has — the **schema's** list.
///
/// `ssh.password_policy`'s allowed values, read out of the schema rather than
/// written out here: a mode the schema has and this panel does not would be a
/// mode a person could set in `settings.toml` and not choose here, and a mode
/// this panel has and the schema does not would be a mode nothing else agrees
/// with.
pub fn auth_modes() -> &'static [&'static str] {
    emuterra_session::defaults::spec_for("ssh.password_policy")
        .and_then(|s| s.allowed)
        .unwrap_or(&[])
}

/// The schema's auth modes, as the options of a [`ModalRow::Select`].
///
/// ## Why the value is the schema's word and the label the catalogue's
///
/// The schema's names are the vocabulary the settings file and the CLI's
/// `--password-policy` use, so they stay the **value**; a person reads the
/// catalogue's word.
pub fn auth_mode_options() -> Vec<crate::modal::SelectOption> {
    auth_modes()
        .iter()
        .map(|mode| crate::modal::SelectOption {
            value: (*mode).to_string(),
            // The value is the schema's word (the file and `--password-policy`
            // say it); what the person reads is the catalogue's.
            label: crate::setting_labels::value_label("ssh.password_policy", mode),
        })
        .collect()
}

/// What the panel collected.
///
/// ## Why it is a type and not the panel's own values
///
/// Because the panel's values are `Vec<(String, String)>` — a list of strings
/// in a row order — and a caller that read them by position would break the
/// day a row was added. [`read`] is the one function that turns them into this,
/// and it is the only place that decides what a missing value means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectRequest {
    /// The alias or the hostname to connect to.
    pub host: String,
    /// The port to connect to.
    pub port: u16,
    /// The user to connect as — empty means "the config's".
    pub user: String,
    /// An explicit private key path from `ssh -i`, empty when unset.
    pub identity_file: String,
    /// The SSH `ProxyJump` value, including an optional comma-separated chain.
    pub proxy_jump: String,
    /// The password policy for this session: `always`, `ask` or `never`.
    pub auth_mode: String,
    /// Whether the session is also **saved** as a bookmark.
    pub save: bool,
    /// The name the bookmark is saved under.
    pub bookmark_name: String,
    /// The **folder** the bookmark is put in — empty means no folder.
    ///
    /// It is the tree's shape, and it is written to the bookmark's `group`.
    pub folder: String,
    /// Whether the **legacy (weak) algorithms** are offered for this host.
    ///
    /// It is written to the bookmark's `legacy_algorithms`, and it is what the
    /// connect reads back for the host: a host that needs SHA-1 says so once,
    /// in the session that is saved for it.
    pub legacy: bool,
    /// Whether a password may be remembered — the policy's other half.
    ///
    /// It is **not** a row of the panel: the five fields do not include
    /// it, and it is a setting (`ssh.save_passwords`) rather than a choice this
    /// panel offers. It travels with the request because the bookmark's
    /// `auth.remember` is written from it.
    pub remember: bool,
}

/// The values the panel **starts** with.
///
/// ## Why the caller hands them over
///
/// Because the panel is used for **three** things — a new session, a new
/// session in a folder, and the **edit** of a host that is already saved — and
/// the three differ in what the fields hold. The window knows which of the
/// three it is opening, so the window hands the values over.
///
/// The **defaults** (the schema's port, the schema's auth mode) stay in
/// [`Defaults`]: they are the *policy*, and the policy is the same for the
/// three.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Initial {
    /// The host the field starts with.
    pub host: String,
    /// The port the field starts with — empty means the default.
    pub port: String,
    /// The user the field starts with.
    pub user: String,
    /// The password the field starts with, when the form is rebuilt.
    pub password: Option<emuterra_secrets::Secret>,
    /// The private key path the form starts with.
    pub identity_file: String,
    /// The `ProxyJump` chain the form starts with.
    pub proxy_jump: String,
    /// The name the bookmark is saved under.
    pub name: String,
    /// The folder the bookmark is put in.
    pub folder: String,
    /// Whether **Save as bookmark** starts on.
    ///
    /// It is on for the tree's *New session…* — a session a person adds to a
    /// tree is a session they want to find again — and off for the Quick
    /// connect's own use of the panel, where the session is the point and the
    /// bookmark is not.
    pub save: bool,
    /// The **auth mode** the form starts with — `None` means the default.
    ///
    /// It is here because the form is **rebuilt** when the *Save as
    /// bookmark* box is ticked: a rebuild that forgot the mode would put the
    /// person back on the default and lose the choice they made.
    pub auth_mode: Option<String>,
    /// Whether the **legacy algorithms** start on — `None` means the default.
    pub legacy: Option<bool>,
    /// Whether the form **edits a saved host** rather than starting a new
    /// session. An edit is titled *Edit session*, always saves (so it has no
    /// *Save as bookmark* box), names the bookmark's field *Name* and answers
    /// with **Save** rather than **Connect**.
    pub editing: bool,
    /// Whether the session is **already open**: the form only saves the host,
    /// so it has no *Save as bookmark* box and no password, and answers with
    /// **Save**.
    pub connected: bool,
}

/// The panel, with the values the caller hands over.
///
/// The **first** focusable row is the host field: a panel whose first keypress
/// goes somewhere else is a panel a person has to hunt in, and the host is the
/// one value every connect needs.
pub fn modal(defaults: &Defaults) -> Modal {
    modal_with(defaults, &Initial::default())
}

/// The panel, with the values the caller hands over **and** the values it
/// starts with.
pub fn modal_with(defaults: &Defaults, initial: &Initial) -> Modal {
    // The port the field starts with: the caller's own value, or the
    // schema's default. A **local** so the text outlives the call.
    let port = if initial.port.is_empty() {
        defaults.port.to_string()
    } else {
        initial.port.clone()
    };
    let password = initial.password.as_ref().map_or("", |p| p.expose());
    // Both of these forms store the host and open nothing.
    let stores_only = initial.editing || initial.connected;
    let mut rows = vec![
        // No headings: these are the fields every connect needs, in the order they
        // are filled in, and what is optional stands under *Advanced options*. The
        // form has to fit a small window whole, and a heading costs it a field.
        ModalRow::Input {
            key: HOST.to_string(),
            label: tr!("connect-dialog.host").to_string(),
            field: Field::with_text(&initial.host),
        },
        ModalRow::Input {
            key: PORT.to_string(),
            label: tr!("connect-dialog.port").to_string(),
            field: Field::with_text(&port),
        },
        ModalRow::Input {
            key: USER.to_string(),
            label: tr!("connect-dialog.user").to_string(),
            field: Field::with_text(&initial.user),
        },
        // The auth mode is a **choice**, not a field to type into: the schema has
        // three names, and a field a person can spell wrong is a field that
        // produces a mode nobody has. The options are the schema's own list, so
        // a fourth mode in the schema is a mode this panel offers.
        ModalRow::select(
            AUTH_MODE,
            &tr!("connect-dialog.auth-mode"),
            auth_mode_options(),
            initial.auth_mode.as_deref().unwrap_or(&defaults.auth_mode),
        )
        .unwrap_or_else(|why| {
            // The only way this can fail is a default that is not one of the
            // schema's own names — and a panel with no auth mode at all is
            // worse than one that starts on the first name the schema has.
            ModalRow::Text(tr!(
                "connect-dialog.auth-mode-not-the-schema-s",
                "why" => &why.to_string()
            ))
        }),
        // *Identity file* is the other way to sign in, so it follows the password.
        ModalRow::Input {
            key: IDENTITY_FILE.to_string(),
            label: tr!("connect-dialog.identity-file").to_string(),
            field: Field::with_text(&initial.identity_file),
        },
        // **Browse…** opens the OS's own Open dialog for a key file, right-aligned under the field exactly as the *Install
        // key* form's *Browse…* is.
        ModalRow::Buttons {
            // The **trailing** button of the identity file's row: it stands at
            // the end of that row.
            buttons: vec![ModalButton::new(BROWSE, tr!("connect-dialog.browse")).trailing()],
            selected: 0,
        },
        // The **advanced options** are one expander: the header says what is set, and
        // the jump host and the legacy switch stand inside it.
        advanced_expander(defaults, initial),
    ];
    // A saved host's password is changed in its own panel, which can also show
    // whether one is saved.
    if !stores_only {
        let below_the_user = rows
            .iter()
            .position(|row| matches!(row, ModalRow::Select { key, .. } if key == AUTH_MODE))
            .unwrap_or(rows.len());
        rows.insert(
            below_the_user,
            ModalRow::Input {
                key: PASSWORD.to_string(),
                label: tr!("connect-dialog.password").to_string(),
                field: Field::with_text(password).masked(true),
            },
        );
    }
    // An edit always saves: the box would only offer to throw the edit away.
    if !stores_only {
        rows.push(ModalRow::Choice {
            key: SAVE.to_string(),
            label: tr!("connect-dialog.save-as-bookmark").to_string(),
            selected: initial.save,
        });
    }
    // The **bookmark's own two fields** are a **disclosure**: they are there
    // when *Save as bookmark* is on and **not** there when it is off (the
    // popup guidelines' own rule — a disclosure shows what the choice above
    // it asks for).
    //
    // And the reason is not only the rule: the *New session* form is eleven
    // rows long, and a small window (1169 × 635) holds nine of them. A
    // popup that loses a row is a popup whose last field cannot be reached.
    if initial.save {
        rows.push(ModalRow::Input {
            key: BOOKMARK_NAME.to_string(),
            label: if initial.editing {
                tr!("connect-dialog.name").to_string()
            } else {
                tr!("connect-dialog.bookmark-name").to_string()
            },
            field: Field::with_text(&initial.name),
        });
        // The **folder** the bookmark is put in — the tree's own shape, and
        // the field the sidebar's *New session in this folder…* and *Move to
        // folder…* both write.
        rows.push(ModalRow::Input {
            key: FOLDER.to_string(),
            label: tr!("connect-dialog.folder").to_string(),
            field: Field::with_text(&initial.folder),
        });
    }
    let connect = ModalButton::new(
        CONNECT,
        if stores_only {
            tr!("button-save")
        } else {
            tr!("button-connect")
        },
    )
    .primary();
    rows.push(ModalRow::Buttons {
        buttons: vec![
            // The foot's **order** is the window's one rule: the **primary** first,
            // then the secondary actions, right-aligned — `button_paint_order`, the
            // Windows order.
            ModalButton::new(CANCEL, tr!("button-cancel")),
            // **Connect** is the panel's primary action: the accent fill
            // says which button the panel exists for.
            connect,
        ],
        // **Connect** is the default: the panel's whole purpose is to
        // connect, and a default of *Cancel* would put the wrong button
        // under the caret of the field the person is about to type into.
        selected: 1,
    });
    let title = if initial.editing {
        tr!("connect-dialog.edit-title")
    } else if initial.connected {
        tr!("connect-dialog.save-title")
    } else {
        tr!(TITLE)
    };
    let mut modal = Modal::new(title, rows).with_purpose(ModalPurpose::Connect);
    apply_validation(&mut modal);
    modal
}

/// The Connect button is disabled without a host and the foot says why; it
/// becomes enabled in the same frame in which a host is typed.
pub fn apply_validation(modal: &mut Modal) {
    let host = modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key, field, .. } if key == HOST => Some(field.value().to_string()),
            _ => None,
        })
        .unwrap_or_default();
    let missing = host.trim().is_empty();
    for row in &mut modal.rows {
        if let ModalRow::Buttons { buttons, .. } = row {
            for button in buttons {
                if button.key == CONNECT {
                    button.enabled = !missing;
                }
            }
        }
    }
    modal.footer_status = missing.then(|| tr!("connect-dialog.host-empty").to_string());
}

/// The password policy a mode names, or `None` for a name this build has not.
///
/// The mapping is [`emuterra_core::password::PasswordPolicy`]'s, so the panel
/// and the settings cannot disagree about what `ask` means.
pub fn policy_of(mode: &str) -> Option<emuterra_core::password::PasswordPolicy> {
    emuterra_core::password::PasswordPolicy::from_mode(mode)
}

/// Why the connect panel's values were refused.
///
/// Each variant names **one** rule of the panel, and `Display` prints the
/// sentence the rule has always printed — the i18n key of the rule is the
/// variant's own text, so a message never drifts from its catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// The host is empty.
    HostEmpty,
    /// The port is not a number between 1 and 65535.
    NotAPort {
        /// What the field said.
        raw: String,
    },
    /// The port is 0.
    PortZero,
    /// The auth mode is not one of the modes there are.
    NotAnAuthMode {
        /// What the field said.
        raw: String,
        /// The modes there are.
        modes: String,
    },
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HostEmpty => f.write_str(&tr!("connect-dialog.host-empty")),
            Self::NotAPort { raw } => {
                f.write_str(&tr!("connect-dialog.not-a-port", "raw" => raw.as_str()))
            }
            Self::PortZero => f.write_str(&tr!("connect-dialog.port-zero")),
            Self::NotAnAuthMode { raw, modes } => f.write_str(&tr!(
                "connect-dialog.not-an-auth-mode",
                "raw" => raw.as_str(),
                "modes" => modes.as_str(),
            )),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<ConnectError> for String {
    fn from(error: ConnectError) -> String {
        error.to_string()
    }
}

/// The values the panel collected, checked.
///
/// ## The rules, and each one is a **refusal** with a reason
///
/// * **An empty host is refused.** There is nothing to connect to, and a
///   connect to an empty name would be a connect to the machine's own name.
/// * **A port that is not a number is refused**, and so is a port of `0` — a
///   port of `0` is not a port anybody connects to.
/// * **An auth mode the schema does not have is refused**, and the reason
///   **names the modes there are**: a person who typed `as` needs to be told
///   what the three are, not that their word is wrong.
/// * **An empty port is the default** and **an empty user is "the config's"**:
///   an unset value is not a value, and the two are different from a value
///   that was given.
pub fn read(
    values: &[(String, String)],
    defaults: &Defaults,
) -> Result<ConnectRequest, ConnectError> {
    let host = value_of(values, HOST).trim().to_string();
    if host.is_empty() {
        return Err(ConnectError::HostEmpty);
    }

    let port = match value_of(values, PORT).trim() {
        "" => defaults.port,
        raw => raw.parse::<u16>().map_err(|_| ConnectError::NotAPort {
            raw: raw.to_string(),
        })?,
    };
    if port == 0 {
        return Err(ConnectError::PortZero);
    }

    let auth_mode = match value_of(values, AUTH_MODE).trim() {
        "" => defaults.auth_mode.clone(),
        raw => {
            if !auth_modes().contains(&raw) {
                return Err(ConnectError::NotAnAuthMode {
                    raw: raw.to_string(),
                    modes: auth_modes().join(", "),
                });
            }
            raw.to_string()
        }
    };

    let save = value_of(values, SAVE) == "true";
    let legacy = value_of(values, LEGACY) == "true";
    let bookmark_name = {
        let given = value_of(values, BOOKMARK_NAME).trim().to_string();
        if given.is_empty() {
            // The **host** is the name, and the reason is written down in the
            // status strip when the bookmark is saved — a name nobody chose is
            // a name somebody has to be told about.
            host.clone()
        } else {
            given
        }
    };

    Ok(ConnectRequest {
        host,
        port,
        user: value_of(values, USER).trim().to_string(),
        identity_file: value_of(values, IDENTITY_FILE).trim().to_string(),
        proxy_jump: value_of(values, PROXY_JUMP).trim().to_string(),
        auth_mode,
        save,
        bookmark_name,
        folder: value_of(values, FOLDER).trim().to_string(),
        legacy,
        remember: defaults.remember,
    })
}

/// The password the person typed, or `None` when they left the field empty.
///
/// It is not a part of [`ConnectRequest`], which is written to the bookmark.
pub fn password_of(values: &[(String, String)]) -> Option<emuterra_secrets::Secret> {
    let typed = value_of(values, PASSWORD);
    (!typed.is_empty()).then(|| emuterra_secrets::Secret::new(typed))
}

/// The bookmark the request describes.
///
/// Every field the panel took is written down: the name, the hostname, the
/// port, the user and the auth mode — which is the whole of `emt bookmark
/// add`'s set, so the CLI and this panel write the same shape of file.
pub fn bookmark_of(request: &ConnectRequest) -> Bookmark {
    let folder = request.folder.trim();
    let mut bookmark = Bookmark {
        name: request.bookmark_name.clone(),
        hostname: request.host.clone(),
        port: request.port,
        user: request.user.clone(),
        identity_file: (!request.identity_file.trim().is_empty())
            .then(|| request.identity_file.trim().to_string()),
        // The **folder** — the tree's shape. Empty means no folder, and an
        // empty group is written as no group at all: a bookmark with an empty
        // group and a bookmark with no group are the same bookmark.
        group: (!folder.is_empty()).then(|| folder.to_string()),
        auth: AuthSettings {
            mode: request.auth_mode.clone(),
            remember: request.remember,
            passthrough: Default::default(),
        },
        legacy_algorithms: request.legacy,
        ..Bookmark::default()
    };
    if !request.proxy_jump.trim().is_empty() {
        bookmark.passthrough.insert(
            "proxy_jump".into(),
            toml::Value::String(request.proxy_jump.trim().to_string()),
        );
    }
    bookmark
}

/// Save the request as a bookmark.
///
/// ## Why a name that is taken is **refused**
///
/// Because the CLI refuses it too (`emt bookmark add`), and for the same
/// reason: a bookmark carries tunnels, tags and a note, and a host name is not
/// all of them. Overwriting one would take those away without asking.
///
/// ## The boundary that stays recorded
///
/// The "already exists" check is **not** under the store's lock: `load` and
/// `upsert` are two calls, and two windows saving the same name at the same
/// moment both pass the check and the last write wins. The CLI has the same
/// boundary and writes it down in `cmd_bookmark.rs`; closing it completely
/// wants the check inside `BookmarkStore`, which is a place in
/// `emuterra-session` and not in this crate.
pub fn save(store: &BookmarkStore, request: &ConnectRequest) -> Result<Bookmark, ConfigError> {
    let existing = store.load()?;
    if existing.iter().any(|b| b.name == request.bookmark_name) {
        return Err(ConfigError::Io(tr!(
            "connect-dialog.bookmark-exists",
            "name" => &request.bookmark_name
        )));
    }
    let bookmark = bookmark_of(request);
    store.upsert(bookmark.clone())?;
    Ok(bookmark)
}

/// Writes the request's values over the bookmark named `alias` — the **edit**
/// of a host that is already saved.
///
/// ## What is **kept**
///
/// Everything the panel does not show: the **note**, the **tags**, the
/// **tunnels**, the **private key** and the keys this version does not know.
/// A form that wrote a whole bookmark would take them away, and a person who
/// opened *Edit…* to change the port would not expect to lose the note.
///
/// ## What is **written**
///
/// The host's own facts: the hostname, the port, the user, the folder, the
/// auth mode and the legacy-algorithms switch.
///
/// ## The name
///
/// It may be changed, and the rename goes through the store's own rule: a name
/// that is **taken** is refused, because a bookmark carries tunnels, tags and
/// a note, and overwriting one would take them away without asking.
pub fn save_editing(
    store: &BookmarkStore,
    request: &ConnectRequest,
    alias: &str,
) -> Result<Bookmark, ConfigError> {
    let existing = store.load()?;
    if !existing.iter().any(|b| b.name == alias) {
        return Err(ConfigError::Io(tr!(
            "connect-dialog.no-such-bookmark",
            "alias" => alias
        )));
    }
    let name = request.bookmark_name.trim();
    let name = if name.is_empty() { alias } else { name };
    if name != alias && existing.iter().any(|b| b.name == name) {
        return Err(ConfigError::Io(tr!(
            "connect-dialog.bookmark-exists",
            "name" => name
        )));
    }
    // **One** locked edit that renames the bookmark **in place** and applies
    // the form's values. The old code wrote the renamed copy with `upsert`,
    // which keys on the name, so the old entry stayed beside the new one; it
    // also dropped the key file and the ProxyJump the form showed.
    let edited = bookmark_of(request);
    let all = store.replace_bookmark(alias, name, |bookmark| {
        bookmark.hostname = edited.hostname.clone();
        bookmark.port = edited.port;
        bookmark.user = edited.user.clone();
        bookmark.group = edited.group.clone();
        bookmark.identity_file = edited.identity_file.clone();
        bookmark.set_proxy_jump(edited.proxy_jump().map(str::to_string));
        // The auth mode and the **remember** switch, and the keys the file
        // carried inside `auth` — the table is replaced field by field, not as
        // a whole, so a key a newer version wrote survives.
        bookmark.auth.mode = edited.auth.mode.clone();
        bookmark.auth.remember = edited.auth.remember;
        bookmark.legacy_algorithms = edited.legacy_algorithms;
        Ok(())
    })?;
    all.into_iter()
        .find(|b| b.name == name)
        .ok_or_else(|| ConfigError::Io(tr!("connect-dialog.no-such-bookmark", "alias" => name)))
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

/// The expander of the advanced options: the jump host and the legacy algorithms, with a
/// header that says what is set. It stands open when either is.
fn advanced_expander(defaults: &Defaults, initial: &Initial) -> ModalRow {
    let legacy = initial.legacy.unwrap_or(defaults.legacy);
    let mut parts = Vec::new();
    if !initial.proxy_jump.trim().is_empty() {
        parts.push(tr!("connect-dialog.advanced-jump", "host" => initial.proxy_jump.trim()));
    }
    if legacy {
        parts.push(tr!("connect-dialog.advanced-legacy"));
    }
    ModalRow::Expander {
        key: ADVANCED.to_string(),
        title: tr!("connect-dialog.advanced-title"),
        summary: if parts.is_empty() {
            tr!("connect-dialog.advanced-defaults")
        } else {
            parts.join(" \u{b7} ")
        },
        open: !parts.is_empty(),
        rows: vec![
            ModalRow::Input {
                key: PROXY_JUMP.to_string(),
                label: tr!("connect-dialog.proxy-jump").to_string(),
                field: Field::with_text(&initial.proxy_jump),
            },
            // It is **off** by default.
            ModalRow::Choice {
                key: LEGACY.to_string(),
                label: tr!("connect-dialog.legacy-algorithms").to_string(),
                selected: legacy,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_schema_s_own() {
        let d = Defaults::default();
        assert_eq!(d.port, emuterra_sshconf::defaults::DEFAULT_SSH_PORT);
        assert_eq!(
            Some(d.auth_mode.as_str()),
            emuterra_session::defaults::spec_for("ssh.password_policy").map(|s| s.default),
            "the auth mode's default comes from the schema"
        );
        assert_eq!(
            Some(d.remember),
            emuterra_session::defaults::spec_for("ssh.save_passwords").map(|s| s.default == "true"),
            "and so does 'remember'"
        );
    }

    #[test]
    fn the_auth_modes_are_the_schema_s_list() {
        let allowed = emuterra_session::defaults::spec_for("ssh.password_policy")
            .and_then(|s| s.allowed)
            .expect("the key has a list");
        assert_eq!(auth_modes(), allowed, "and not a list written out here");
    }

    /// The row says **what** the mode offers, and not a bare word.
    ///
    /// The words are the **catalogue's** (`settings-value-ssh-password_policy-*`),
    /// and the test is what keeps the three of them from falling back to the
    /// shared words (*Always*, *Ask*, *Never*).
    #[test]
    fn every_auth_mode_has_a_label_that_says_what_is_offered() {
        let labels: Vec<String> = auth_mode_options()
            .into_iter()
            .map(|option| option.label)
            .collect();
        assert_eq!(
            labels,
            vec!["Always save", "Ask each time", "Never save"],
            "the row's own words, and not the shared bare words"
        );
    }

    /// The panel with the *Save as bookmark* box on or off.
    fn modal_with_save(save: bool) -> Modal {
        modal_with(
            &Defaults::default(),
            &Initial {
                save,
                ..Default::default()
            },
        )
    }

    #[test]
    fn the_panel_has_a_row_for_every_field() {
        // The **bookmark's own two fields** are a disclosure: they are there
        // when *Save as bookmark* is on.
        let with_bookmark = modal_with_save(true);
        let keys: Vec<&str> = with_bookmark
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Input { key, .. }
                | ModalRow::Choice { key, .. }
                | ModalRow::Select { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            vec![
                HOST,
                PORT,
                USER,
                PASSWORD,
                AUTH_MODE,
                IDENTITY_FILE,
                SAVE,
                BOOKMARK_NAME,
                FOLDER
            ],
            "every visible field of the plan, in its order; the advanced two stand in the closed expander"
        );
        let submitted = with_bookmark.submit();
        for key in [PROXY_JUMP, LEGACY] {
            assert!(
                submitted.iter().any(|(name, _)| name == key),
                "`{key}` is still a field of the panel"
            );
        }

        // And **without** the box the two rows are not there.
        let without = modal_with_save(false);
        let keys: Vec<&str> = without
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Input { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            !keys.contains(&BOOKMARK_NAME) && !keys.contains(&FOLDER),
            "the disclosure is open although the box is off: {keys:?}"
        );
    }

    #[test]
    fn the_first_focusable_row_is_the_host() {
        let modal = modal(&Defaults::default());
        assert!(
            matches!(modal.focused(), Some(ModalRow::Input { key, .. }) if key == HOST),
            "the keyboard starts in the host field"
        );
    }
}
