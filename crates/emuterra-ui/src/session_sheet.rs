//! The per-session property sheet's **model** — the four tabs, the fields of
//! each, and the pending values.
//!
//! ## What is here, and what is not
//!
//! The sheet is **Basic · Advanced · Terminal · Keys**, and it **stays a modal**.
//! This module is only the **model**: the tab, one field's key, label, value,
//! kind and secrecy, the fields of one tab, and the pending map. Nothing here
//! measures, paints or handles a key.
//!
//! ## The host's attributes belong to the **bookmark**
//!
//! `emuterra-sshconf` is a **reader**, the product never edits the person's
//! `~/.ssh/config`, and [`emuterra_session::bookmarks::BookmarkStore::upsert`]
//! is the one writer of the bookmark file. So the sheet's editable host
//! attributes exist **only when the host has a bookmark** — and
//! [`HostDetails`] cannot answer that: an imported bookmark sets no value at
//! all, so it contributes no [`emuterra_core::host_details::Source::Bookmark`]
//! layer. That is why [`SessionSheet`] and [`fields_for`] take the bookmark
//! itself, and why a host without one gets a [`Notice::NoBookmark`] and a
//! read-only Basic tab instead of a form that cannot be written.
//!
//! ## The Terminal tab is the syntax and a link
//!
//! The schema has **no session scope** — every key is one global setting in one
//! file — so *"the keys that belong to a session"* has no answer. The product's
//! per-session terminal setting that exists is the **syntax** (a bookmark's, else
//! `terminal.syntax`); the program's other terminal settings live in Settings ›
//! Terminal, and the tab **links** there rather than becoming a second editor of
//! the same 94 keys.
//!
//! ## The pending rule is **not** here
//!
//! [`SessionSheet::edit`] calls [`crate::pending::pending_value`]. A second
//! implementation would let this sheet and the Settings page disagree about the
//! same keystrokes.
//!
//! ## The Keys tab **links** to the shared table
//!
//! Keyboard shortcuts are **not** per host: the table is the program's one, and
//! it is edited in the **Keybindings** panel. So the Keys tab is **one link
//! row** and no copy of the table — a read-only copy of a global table looked
//! broken, and it said nothing a person could act on. The link's destination
//! is [`KEYBINDINGS`], and the window follows it to the Keybindings panel.
//!
//! ## The three buttons are **not** here
//!
//! *Show*, *Copy* and *Forget* are side effects and happen at once, so they are not pending values and have no state of this model.
//! They are wired in [`crate::host_details_dialog`], on the panel's own reveal,
//! clipboard write and store deletion; this module only says which value a copy
//! copied ([`Copied`]) and carries the password the person typed
//! ([`SessionSheet::pending_password`]).

use std::collections::BTreeMap;

use emuterra_core::host_details::HostDetails;
use emuterra_secrets::Secret;
use emuterra_session::bookmarks::Bookmark;
use emuterra_session::tr;
use emuterra_session::{check_value, defaults, Settings};

use crate::pending::pending_value;
use crate::settings_page::RowMessage;

// ---------------------------------------------------------------------------
// The tabs
// ---------------------------------------------------------------------------

/// The sections, in the order the sheet's navigation list draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tab {
    /// The host's own attributes: alias, hostname, port, user.
    Basic,
    /// The auth: mode, remember, legacy algorithms, identity file, password.
    Advanced,
    /// The session's terminal setting — the syntax — and the link to Settings.
    Terminal,
    /// The link to the program's keyboard shortcuts (the Keybindings panel).
    Keys,
    /// The host's free-text note: one multi-line field.
    Note,
}

impl Tab {
    /// The sections, in that order.
    ///
    /// One list, so "the sections" in a test, in the navigation list and in the
    /// accessibility tree is the same five.
    pub const ALL: [Tab; 5] = [
        Tab::Basic,
        Tab::Advanced,
        Tab::Terminal,
        Tab::Keys,
        Tab::Note,
    ];

    /// The tab's title, from the catalogue.
    pub fn title(self) -> String {
        match self {
            Tab::Basic => tr!("session-sheet.tab-basic"),
            Tab::Advanced => tr!("session-sheet.tab-advanced"),
            Tab::Terminal => tr!("session-sheet.tab-terminal"),
            Tab::Keys => tr!("session-sheet.tab-keys"),
            Tab::Note => tr!("session-sheet.tab-note"),
        }
    }

    /// The tab's catalogue key.
    pub fn catalogue_key(self) -> &'static str {
        match self {
            Tab::Basic => "session-sheet.tab-basic",
            Tab::Advanced => "session-sheet.tab-advanced",
            Tab::Terminal => "session-sheet.tab-terminal",
            Tab::Keys => "session-sheet.tab-keys",
            Tab::Note => "session-sheet.tab-note",
        }
    }

    /// The legend the tab's **group box** carries: the one etched box the tab's
    /// fields sit in, named the way the Settings page's boxes are named — from
    /// the catalogue, never spelled in the painter.
    ///
    /// A legend is not the tab's title again: under the strip the person is
    /// already reading the strip's word, and the box names **what its fields
    /// are about** — the page's own idiom, where a category's rows are grouped
    /// under their own headings.
    pub fn group_legend(self) -> String {
        match self {
            Tab::Basic => tr!("session-sheet.group-basic"),
            Tab::Advanced => tr!("session-sheet.group-advanced"),
            Tab::Terminal => tr!("session-sheet.group-terminal"),
            Tab::Keys => tr!("session-sheet.group-keys"),
            Tab::Note => tr!("session-sheet.group-note"),
        }
    }
}

// ---------------------------------------------------------------------------
// One field
// ---------------------------------------------------------------------------

/// How the painter draws a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// A text field (a well, not a plate — `Field.edge`'s rule).
    Text,
    /// A checkbox, with `value` `"true"` or `"false"`.
    Checkbox,
    /// A combo whose choices are [`SessionField::choices`].
    Combo,
    /// A multi-line text field (the host's note): `Enter` inserts a newline and
    /// `value` is the text itself, line breaks included.
    Multiline,
    /// A link to another page — such as *Settings › Terminal*.
    ///
    /// Not editable and not pending: it is a place to go, and `value` names the
    /// place ([`SETTINGS_TERMINAL`]) rather than text to write.
    Link,
}

/// One field of one tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionField {
    /// The field's identity: the schema's key for a setting, the host's own
    /// name for a host attribute.
    pub key: &'static str,
    /// The label a person reads.
    pub label: String,
    /// The value the host holds now, or the link's destination.
    pub value: String,
    /// How it is drawn.
    pub kind: FieldKind,
    /// Whether the value is a secret.
    ///
    /// A secret field's `value` is [`REDACTED`] or empty and is **never** the
    /// credential: [`HostDetails`] has no field a password could be put in, so
    /// the model cannot leak one by accident.
    pub secret: bool,
    /// Whether the person may change it.
    ///
    /// `false` for a host with no bookmark, for the link, and for
    /// the Keys tab's link row — a place to go, not a value to write.
    pub editable: bool,
    /// A combo's choices, in the schema's order. Empty for every other kind.
    pub choices: Vec<&'static str>,
}

impl SessionField {
    fn text(key: &'static str, label: String, value: String, editable: bool) -> Self {
        Self {
            key,
            label,
            value,
            kind: FieldKind::Text,
            secret: false,
            editable,
            choices: Vec::new(),
        }
    }

    fn multiline(key: &'static str, label: String, value: String, editable: bool) -> Self {
        Self {
            key,
            label,
            value,
            kind: FieldKind::Multiline,
            secret: false,
            editable,
            choices: Vec::new(),
        }
    }

    fn checkbox(key: &'static str, label: String, value: bool, editable: bool) -> Self {
        Self {
            key,
            label,
            value: value.to_string(),
            kind: FieldKind::Checkbox,
            secret: false,
            editable,
            choices: Vec::new(),
        }
    }

    fn combo(
        key: &'static str,
        label: String,
        value: String,
        choices: Vec<&'static str>,
        editable: bool,
    ) -> Self {
        Self {
            key,
            label,
            value,
            kind: FieldKind::Combo,
            secret: false,
            editable,
            choices,
        }
    }

    fn link(key: &'static str, label: String, destination: &'static str) -> Self {
        Self {
            key,
            label,
            value: destination.to_string(),
            kind: FieldKind::Link,
            secret: false,
            editable: false,
            choices: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// The field keys
// ---------------------------------------------------------------------------

/// The alias — the bookmark's name.
pub const ALIAS: &str = "alias";
/// The hostname in force.
pub const HOSTNAME: &str = "hostname";
/// The port in force.
pub const PORT: &str = "port";
/// The user in force.
pub const USER: &str = "user";
/// The bookmark's host tags.
pub const TAGS: &str = "tags";
/// The bookmark's free-text note (`Bookmark.note`), shown as the host row's tooltip.
pub const NOTE: &str = "note";
/// The auth mode — the bookmark's `auth.mode`.
pub const AUTH_MODE: &str = "auth.mode";
/// The remember switch — the bookmark's `auth.remember`.
pub const AUTH_REMEMBER: &str = "auth.remember";
/// The bookmark's weak-algorithms switch.
pub const LEGACY_ALGORITHMS: &str = "legacy_algorithms";
/// The bookmark's own private key.
pub const IDENTITY_FILE: &str = "identity_file";
/// The bookmark's `ProxyJump` — the jump host the *New session* form also
/// writes.
pub const PROXY_JUMP: &str = "proxy_jump";
/// The saved password — a secret field, never a value.
pub const PASSWORD: &str = "password";
/// The second masked row that confirms a typed password (not a settings key).
pub const PASSWORD_CONFIRM: &str = "password-confirm";
/// The session's syntax highlighting.
pub const SYNTAX: &str = "syntax";
/// The bookmark's pin of `sftp.mode` (a passthrough key of the same name).
///
/// Not `sftp.mode`: a dotted schema key goes to the settings batch, and this
/// one is the **bookmark's** own value.
pub const SFTP_MODE: &str = "sftp_mode";
/// The bookmark's own `StrictHostKeyChecking` — the *Host key checking* select.
/// `inherit` leaves the SSH config's value in force.
pub const STRICT_HOST_KEY_CHECKING: &str = "strict_host_key_checking";
/// The select's choices, in the order the row offers them: the config's value
/// first, then the four words of `ssh_config(5)` from the safe end.
pub const STRICT_CHOICES: [&str; 5] = [
    emuterra_session::bookmarks::STRICT_INHERIT,
    "ask",
    "accept-new",
    "yes",
    "no",
];
/// The macro this host **runs when it connects** : the *Startup macro*.
///
/// ## Why the row is a name and the bookmark is a blob
///
/// The person chooses a **macro by name**, and the name is what the row shows and
/// what they edit. The bookmark holds the **sealed blob**
/// (`Bookmark::startup_macro`), because that is what the connect opens and
/// storing the steps in the clear would be a second, weaker copy of a macro that
/// lives in the macro store anyway. The name is therefore not stored twice: the
/// window **seals** the named macro at the commit — sealing needs the credential
/// store, and the sheet has none — and **opens** the blob when it builds the row,
/// so the row reads what the file holds.
pub const STARTUP_MACRO: &str = "startup_macro";
/// The link to Settings › Terminal.
pub const TERMINAL_LINK: &str = "settings.terminal";

/// The schema key whose `allowed` list is the auth mode's vocabulary.
pub const AUTH_VOCABULARY: &str = "ssh.password_policy";

/// The value of the *Settings › Terminal* link.
///
/// A place, not a setting: the painter turns it into the page's jump, and
/// nothing writes it.
pub const SETTINGS_TERMINAL: &str = "settings:terminal";

/// The **field key** of the Keys tab's one link row.
///
/// The row's own identity, the way [`TERMINAL_LINK`] is the Terminal tab's
/// link row's identity.
pub const KEYBINDINGS_LINK: &str = "keybindings.link";

/// The value of the **keyboard shortcuts** link.
///
/// A place, not a setting: the painter turns it into the panel's jump, and
/// nothing writes it. The window follows it to the **Keybindings** panel.
pub const KEYBINDINGS: &str = "keybindings";

/// The **key** of what a secret field's value is.
///
/// The value is the **catalogue's** word for "withheld", and the word is read
/// out of the catalogue where the field is drawn — so a sheet in Serbian says
/// *withheld* in Serbian. The log's own marker
/// ([`emuterra_secrets::Secret`]'s `Debug` and `Display`) stays the
/// developer's English, and a reader scanning a log still sees one marker
/// there.
pub const REDACTED: &str = "session-sheet.redacted";

/// The action a host with no bookmark is offered: the host manager's
/// *Import…*, which is `emt import`.
pub const IMPORT_ACTION: &str = "import";

/// The footer's status sentence for the number of changes not yet written
/// (rows *one*, *few*, *many* of the catalogue's plural rule).
pub const UNSAVED_KEYS: [&str; 3] = [
    "session-sheet.unsaved.one",
    "session-sheet.unsaved.few",
    "session-sheet.unsaved.many",
];

// ---------------------------------------------------------------------------
// What the sheet says when it cannot edit
// ---------------------------------------------------------------------------

/// What the sheet has to say above its tabs, when it has to say something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The host lives only in the ssh config, so it has no writable model.
    NoBookmark,
}

impl Notice {
    /// The sentence a person reads.
    pub fn text(self) -> String {
        match self {
            Notice::NoBookmark => tr!("session-sheet.no-bookmark"),
        }
    }

    /// The action the notice offers, as an action key.
    pub fn action(self) -> Option<&'static str> {
        match self {
            Notice::NoBookmark => Some(IMPORT_ACTION),
        }
    }
}

// ---------------------------------------------------------------------------
// What a copy copied
// ---------------------------------------------------------------------------

/// Where the sheet's *Copy* took the value from.
///
/// *Copy* is a side effect and happens at once, and the two values a person can
/// mean are different ones: the password they typed into the field and have not
/// committed, and the one the store already holds. The sheet **says which it
/// copied**, because a person who edited the field and pressed *Copy* wants the
/// new value and a person who did not wants the saved one — and a copy that
/// guessed wrong is a copy that silently pastes the wrong password.
///
/// The variant carries **no value**: the secret leaves through the clipboard
/// write and nowhere else, so no `Debug`, no sentence and no failure message can
/// print it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// The value the person typed and has not committed.
    Pending,
    /// The saved value, read from the credential store.
    Saved,
}

impl Copied {
    /// The sentence the sheet says about the copy.
    pub fn sentence(self) -> String {
        match self {
            Copied::Pending => tr!("session-sheet.copied-the-typed"),
            Copied::Saved => tr!("session-sheet.copied-the-saved"),
        }
    }
}

// ---------------------------------------------------------------------------
// The fields of one tab
// ---------------------------------------------------------------------------

/// The fields of `tab`, read from the host's model and the schema.
///
/// `bookmark` is the host's writable model ([`None`] for a config-only host).
/// The sign-in rows the **Basic** tab carries, in the order it draws them.
const SIGN_IN_ORDER: [&str; 4] = [AUTH_MODE, PASSWORD, AUTH_REMEMBER, IDENTITY_FILE];

pub fn fields_for(
    tab: Tab,
    host: &HostDetails,
    bookmark: Option<&Bookmark>,
    settings: &Settings,
    startup_macro: StartupMacro,
) -> Vec<SessionField> {
    // The **sign-in** rows — how the host is logged into, the password and the key —
    // stand on **Basic**, beside the user they belong to: a person who opens the editor
    // to change a password should not have to hunt for it on another tab.
    let advanced = advanced_fields(host, bookmark, settings, startup_macro);
    let (sign_in, rest): (Vec<SessionField>, Vec<SessionField>) = advanced
        .into_iter()
        .partition(|field| SIGN_IN_ORDER.contains(&field.key));
    match tab {
        Tab::Basic => {
            let mut fields = basic_fields(host, bookmark);
            let tags = fields
                .iter()
                .position(|field| field.key == TAGS)
                .map(|at| fields.remove(at));
            let mut sign_in = sign_in;
            sign_in.sort_by_key(|field| SIGN_IN_ORDER.iter().position(|key| *key == field.key));
            fields.extend(sign_in);
            fields.extend(tags);
            fields
        }
        Tab::Advanced => rest,
        Tab::Terminal => terminal_fields(bookmark, settings),
        Tab::Keys => keys_fields(),
        Tab::Note => note_fields(bookmark),
    }
}

/// What the sheet knows about the host's startup macro.
///
/// Three states and not two, because a **locked store** is not "no macro": the
/// bookmark can carry a sealed blob this machine cannot open right now, and a row
/// that showed that as *None* would let the person press OK and **wipe a macro
/// they never meant to remove**. So the unreadable blob is its own state, the row
/// is read-only in it, and the words say why.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StartupMacro {
    /// The host has no startup macro.
    #[default]
    None,
    /// The host runs **that** macro when it connects.
    Named(String),
    /// A sealed blob is there and this machine could not open it.
    Sealed,
}

impl StartupMacro {
    /// The name to show, or the empty string when there is none to show.
    pub fn name(&self) -> &str {
        match self {
            StartupMacro::Named(name) => name,
            _ => "",
        }
    }

    /// Whether the row may be edited (a control that looks
    /// editable and is not is a control that lies).
    pub fn editable(&self) -> bool {
        !matches!(self, StartupMacro::Sealed)
    }
}

/// The Basic tab: the host's own attributes.
///
/// The values are the **host's** — [`HostDetails`]'s effective values, the same
/// ones the host panel and `emt show` print — not a copy kept here. The
/// editing is the **bookmark's**: a host without one is read-only.
fn basic_fields(host: &HostDetails, bookmark: Option<&Bookmark>) -> Vec<SessionField> {
    let editable = bookmark.is_some();
    let mut fields = vec![
        SessionField::text(
            ALIAS,
            tr!("session-sheet.alias"),
            host.alias.clone(),
            editable,
        ),
        SessionField::text(
            HOSTNAME,
            tr!("session-sheet.hostname"),
            host_value(host, HOSTNAME).unwrap_or_default().to_string(),
            editable,
        ),
        SessionField::text(
            PORT,
            tr!("connect-dialog.port"),
            host_value(host, PORT).unwrap_or_default().to_string(),
            editable,
        ),
        SessionField::text(
            USER,
            tr!("connect-dialog.user"),
            host_value(host, USER).unwrap_or_default().to_string(),
            editable,
        ),
    ];
    if let Some(bookmark) = bookmark {
        fields.push(SessionField::text(
            TAGS,
            tr!("session-sheet.tags"),
            bookmark.tags.join(", "),
            true,
        ));
    }
    fields
}

/// The Note section: the host's free text, one multi-line field.
///
/// The value is the note itself, line breaks included — the field is
/// multi-line, so nothing is escaped (the single-line `\n` form of 398c73147
/// is gone). A stored `\r\n` reads as `\n`.
fn note_fields(bookmark: Option<&Bookmark>) -> Vec<SessionField> {
    match bookmark {
        Some(bookmark) => vec![SessionField::multiline(
            NOTE,
            tr!("session-sheet.note"),
            normalise_note(&bookmark.note),
            true,
        )],
        None => Vec::new(),
    }
}

/// A note with `\n` line breaks and no blank space around it — the one form the
/// field shows and the bookmark file keeps.
fn normalise_note(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

/// The Advanced tab: the auth.
///
/// The mode's choices are the **schema's** (`ssh.password_policy`'s `allowed`),
/// the list the Connect dialog offers — a mode a person can write into the file
/// and cannot choose here would be two vocabularies for one word.
///
/// The password is a **secret** field and stays editable for a config-only host:
/// the password lives in the credential store, which has a writer for every
/// host, not in the bookmark (a bookmark holds alias, hostname, port, user, the
/// auth mode and the identity file — not the password).
fn advanced_fields(
    host: &HostDetails,
    bookmark: Option<&Bookmark>,
    settings: &Settings,
    startup_macro: StartupMacro,
) -> Vec<SessionField> {
    let editable = bookmark.is_some();
    let mode = bookmark
        .map(|b| b.auth.mode.as_str())
        .filter(|mode| !mode.is_empty())
        .unwrap_or_else(|| settings.str_or_default(AUTH_VOCABULARY));
    let choices = defaults::spec_for(AUTH_VOCABULARY)
        .and_then(|spec| spec.allowed)
        .map(<[&'static str]>::to_vec)
        .unwrap_or_default();
    let remember = bookmark
        .map(|b| b.auth.remember)
        .unwrap_or_else(|| settings.bool_or_default("ssh.save_passwords"));
    let legacy = bookmark.map(|b| b.legacy_algorithms).unwrap_or(false);
    let strict = bookmark
        .and_then(|b| b.strict_host_key_checking)
        .map_or(emuterra_session::bookmarks::STRICT_INHERIT, |mode| {
            mode.as_str()
        });
    let sftp_mode = bookmark
        .and_then(Bookmark::sftp_mode)
        .map(str::to_string)
        .unwrap_or_else(|| settings.str_or_default("sftp.mode").to_string());
    let sftp_modes = defaults::spec_for("sftp.mode")
        .and_then(|spec| spec.allowed)
        .map(<[&'static str]>::to_vec)
        .unwrap_or_default();
    // The bookmark's own key when it names one, else the key the host would use
    // — the first identity the config resolves, which is the fact the panel
    // shows. An empty string is "no key", not a path.
    let identity = bookmark
        .and_then(|b| b.identity_file.clone())
        .or_else(|| {
            host.identities
                .first()
                .map(|identity| identity.path.display().to_string())
        })
        .unwrap_or_default();

    vec![
        SessionField::combo(
            AUTH_MODE,
            tr!("connect-dialog.auth-mode"),
            mode.to_string(),
            choices,
            editable,
        ),
        SessionField::checkbox(
            AUTH_REMEMBER,
            tr!("session-sheet.remember"),
            remember,
            editable,
        ),
        SessionField::checkbox(
            LEGACY_ALGORITHMS,
            tr!("connect-dialog.legacy-algorithms"),
            legacy,
            editable,
        ),
        // The bookmark's override of the config's `StrictHostKeyChecking`. The
        // window names the *inherit* choice with the config's own word
        // (`HostDetails::inherited_host_key_checking`).
        SessionField::combo(
            STRICT_HOST_KEY_CHECKING,
            tr!("session-sheet.host-key-checking"),
            strict.to_string(),
            STRICT_CHOICES.to_vec(),
            editable,
        ),
        SessionField::text(
            IDENTITY_FILE,
            tr!("session-sheet.identity-file"),
            identity,
            editable,
        ),
        SessionField::text(
            PROXY_JUMP,
            tr!("connect-dialog.proxy-jump"),
            bookmark
                .and_then(Bookmark::proxy_jump)
                .unwrap_or_default()
                .to_string(),
            editable,
        ),
        SessionField::combo(
            SFTP_MODE,
            tr!("session-sheet.sftp-mode"),
            sftp_mode,
            sftp_modes,
            editable,
        ),
        // The macro that runs **when this host connects**. The value is the
        // **name** the window read out of the bookmark's sealed blob; an
        // unreadable blob is the `Sealed` state, which shows the redaction and
        // cannot be edited, so a locked store cannot be made to
        // wipe a macro by pressing OK on a row that read "None".
        //
        // It is a `Text` field here because the sheet's vocabulary of fixed
        // choices is the **schema's** (`SessionField::choices`), and this list is
        // the machine's: the macros that exist in the macro directory. The window
        // draws the row as a **Select** out of that directory, so the person never
        // types a name that has no macro behind it.
        SessionField {
            key: STARTUP_MACRO,
            label: tr!("session-sheet.startup-macro"),
            value: match &startup_macro {
                StartupMacro::Sealed => tr!(REDACTED),
                other => other.name().to_string(),
            },
            kind: FieldKind::Text,
            secret: false,
            editable: editable && startup_macro.editable(),
            choices: Vec::new(),
        },
        SessionField {
            key: PASSWORD,
            label: tr!("host-details-dialog.password"),
            value: if host.password_saved {
                tr!(REDACTED)
            } else {
                String::new()
            },
            kind: FieldKind::Text,
            secret: true,
            editable: true,
            choices: Vec::new(),
        },
    ]
}

/// The Terminal tab: the syntax, and the link to the rest.
fn terminal_fields(bookmark: Option<&Bookmark>, settings: &Settings) -> Vec<SessionField> {
    let syntax = bookmark
        .and_then(Bookmark::syntax)
        .map(str::to_string)
        .unwrap_or_else(|| settings.str_or_default("terminal.syntax").to_string());

    vec![
        SessionField::text(
            SYNTAX,
            tr!("context.syntax-highlighting"),
            syntax,
            bookmark.is_some(),
        ),
        // The link's **words** are the place it names: a
        // row that says "Terminal settings" and then names another place is
        // two sentences where one link belongs.
        SessionField::link(
            TERMINAL_LINK,
            tr!("session-sheet.link-settings-terminal"),
            SETTINGS_TERMINAL,
        ),
    ]
}

/// The Keys tab: **one link** to the program's keyboard shortcuts.
///
/// The shortcuts are **not** per host — the table is the program's one and it
/// is edited in the **Keybindings** panel — so the tab is a place to go and not
/// a copy of the table. The link's **words** are the place it names (the
/// Terminal tab's link rule).
fn keys_fields() -> Vec<SessionField> {
    vec![SessionField::link(
        KEYBINDINGS_LINK,
        tr!("session-sheet.link-keybindings"),
        KEYBINDINGS,
    )]
}

/// The effective value of a host attribute, from the host's own model.
fn host_value<'a>(host: &'a HostDetails, name: &str) -> Option<&'a str> {
    host.values
        .iter()
        .find(|value| value.name == name)
        .map(|value| value.value.as_str())
}

// ---------------------------------------------------------------------------
// The sheet
// ---------------------------------------------------------------------------

/// The sheet's state: the host, the tab, the focus and the pending values.
///
/// The settings are **not** held: the window owns the image of the file, and a
/// sheet that kept a copy would be a second answer to "what is on disk" — the
/// rule the Settings page records. [`SessionSheet::fields`] takes the settings
/// as an argument, the way the page's own rows do.
pub struct SessionSheet {
    host: HostDetails,
    bookmark: Option<Bookmark>,
    tab: Tab,
    /// The index of the focused field **within the current tab's fields**.
    focus: usize,
    /// The person's edits, keyed by field key. A value is here only while it
    /// differs from the one on disk — [`SessionSheet::edit`] enforces that with
    /// the shared rule.
    pending: BTreeMap<String, String>,
    /// Per-row messages from the **last commit**, keyed by field key: a value
    /// refused at commit keeps its pending value and says so at the row (the
    /// Settings page's rule).
    messages: BTreeMap<String, RowMessage>,
    /// The file name of the private key the *Key file* row took in place of a
    /// `.pub` path the person picked (the hint under the field).
    identity_hint: Option<String>,
    /// What the **commit** wrote, and where — the sheet says which it wrote. `None` until something was written.
    wrote: Option<Wrote>,
    /// The **name** of the host's startup macro, as the window read it.
    ///
    /// Not a second answer to "what is on disk": the disk holds the **sealed
    /// blob**, and this is the name the window got by opening it, kept only so the
    /// Advanced tab can show a word instead of base64. The window sets it when it
    /// opens the sheet and again after a write, from the store's own answer.
    startup_macro: StartupMacro,
    /// What was typed into the *Confirm password* row. Kept here so a rebuild of the
    /// rows does not lose it; it never leaves the sheet and is cleared with the
    /// pending values.
    password_confirm: String,
}

impl SessionSheet {
    /// Builds the sheet for one host.
    ///
    /// `bookmark` is the host's writable model: [`Some`] when the host has a
    /// bookmark, [`None`] when it lives only in the ssh config. The sheet reads
    /// neither file; the caller (the window) already has both.
    pub fn new(host: HostDetails, bookmark: Option<Bookmark>) -> Self {
        Self {
            host,
            bookmark,
            tab: Tab::Basic,
            focus: 0,
            pending: BTreeMap::new(),
            messages: BTreeMap::new(),
            identity_hint: None,
            wrote: None,
            startup_macro: StartupMacro::None,
            password_confirm: String::new(),
        }
    }

    /// Says what the host's startup macro is, as the window read it out of the
    /// bookmark's sealed blob.
    pub fn set_startup_macro(&mut self, state: StartupMacro) {
        self.startup_macro = state;
    }

    /// The startup macro's state, as the window last read it.
    pub fn startup_macro(&self) -> &StartupMacro {
        &self.startup_macro
    }

    /// The host the sheet is about.
    pub fn host(&self) -> &HostDetails {
        &self.host
    }

    /// The host's bookmark, when it has one.
    pub fn bookmark(&self) -> Option<&Bookmark> {
        self.bookmark.as_ref()
    }

    /// Whether the host has a writable model at all.
    pub fn has_bookmark(&self) -> bool {
        self.bookmark.is_some()
    }

    /// What the sheet has to say, when it has something to say.
    pub fn notice(&self) -> Option<Notice> {
        (!self.has_bookmark()).then_some(Notice::NoBookmark)
    }

    /// The active tab.
    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// Selects a tab, and puts the focus on its first field.
    pub fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.focus = 0;
    }

    /// The fields of `tab`, for this host and this image of the settings.
    pub fn fields(&self, tab: Tab, settings: &Settings) -> Vec<SessionField> {
        fields_for(
            tab,
            &self.host,
            self.bookmark.as_ref(),
            settings,
            self.startup_macro.clone(),
        )
    }

    /// The fields of the active tab.
    pub fn current_fields(&self, settings: &Settings) -> Vec<SessionField> {
        self.fields(self.tab, settings)
    }

    /// The index of the focused field within the current tab.
    ///
    /// ## The **field**, and not the window's focus
    ///
    /// This is the model's own bookkeeping: **which field of the shown tab**
    /// is focused. The window's focus is a **row** — the strip, a field, the
    /// panel's actions or the foot — and the window keeps it (the panel's own
    /// `focus`), because a row is what a `Tab` walks and what a click lands
    /// on. The two are different things said about different subjects, and
    /// this one is not the window's.
    pub fn focus(&self) -> usize {
        self.focus
    }

    /// Puts the focus on `at`, clamped to the tab's fields.
    pub fn set_focus(&mut self, at: usize, fields: &[SessionField]) {
        self.focus = if fields.is_empty() {
            0
        } else {
            at.min(fields.len() - 1)
        };
    }

    /// Moves the focus to the next field, wrapping at the end.
    pub fn focus_next(&mut self, fields: &[SessionField]) {
        if !fields.is_empty() {
            self.focus = (self.focus + 1) % fields.len();
        }
    }

    /// Moves the focus to the previous field, wrapping at the start.
    pub fn focus_previous(&mut self, fields: &[SessionField]) {
        if !fields.is_empty() {
            self.focus = (self.focus + fields.len() - 1) % fields.len();
        }
    }

    /// The field the focus is on, if the tab has one.
    pub fn focused<'a>(&self, fields: &'a [SessionField]) -> Option<&'a SessionField> {
        fields.get(self.focus)
    }

    /// Edits a field: records the asked value as pending **only when it differs
    /// from the value on disk**.
    ///
    /// The comparison is [`pending_value`]'s — the one rule the Settings page
    /// uses. `fields` must be the tab's fields, because the saved value is the
    /// field's own; a key no field of the tab has is a caller's mistake and the
    /// map is left alone.
    ///
    /// ## A field that is not editable is refused, and the refusal is seen
    ///
    /// A pending value is a value the person changed, and a
    /// row nobody may change is a row nobody changed — the Keys tab's rows,
    /// the Terminal syntax of a host without a bookmark, a config-only host's
    /// attributes. The refusal is **not** a silent no-op: the row is told
    /// ([`SessionSheet::say`], as the commit's refusals are), so what happened
    /// shows where the person asked.
    ///
    /// The return is whether the value is pending now.
    pub fn edit(&mut self, fields: &[SessionField], key: &str, asked: &str) -> bool {
        let Some(field) = fields.iter().find(|field| field.key == key) else {
            return false;
        };
        if !field.editable {
            self.say(
                key,
                RowMessage::Refused {
                    reason: tr!("session-sheet.read-only"),
                },
            );
            return false;
        }
        // A `.pub` path is the public half: the private sibling is the key.
        let swapped;
        let mut asked = asked;
        if key == IDENTITY_FILE {
            self.identity_hint = None;
            self.unsay(key);
            match identity_path_verdict(asked) {
                IdentityVerdict::Swapped { private, name } => {
                    self.identity_hint = Some(name);
                    swapped = private;
                    asked = &swapped;
                }
                IdentityVerdict::PublicOnly => {
                    self.say(
                        key,
                        RowMessage::Refused {
                            reason: tr!("session-sheet.identity-is-public"),
                        },
                    );
                }
                IdentityVerdict::Fine => {}
            }
        }
        match pending_value(&field.value, asked) {
            Some(value) => {
                self.pending.insert(key.to_string(), value.to_string());
                true
            }
            None => {
                self.pending.remove(key);
                false
            }
        }
    }

    /// The value a person sees: the pending one when there is one, the saved one
    /// otherwise.
    pub fn value_of<'a>(&'a self, fields: &'a [SessionField], key: &str) -> Option<&'a str> {
        self.pending.get(key).map(String::as_str).or_else(|| {
            fields
                .iter()
                .find(|field| field.key == key)
                .map(|field| field.value.as_str())
        })
    }

    /// Whether `key` has a pending value.
    pub fn is_pending(&self, key: &str) -> bool {
        self.pending.contains_key(key)
    }

    /// The password the person typed and has not committed, if there is one.
    ///
    /// *Copy* reads it here so the two readers cannot disagree
    /// about which value is "the typed one".
    ///
    /// **A [`Secret`] and not a `&str`.** The pending map holds strings — a
    /// typed password is text — but the value that leaves this function is a
    /// **secret**, and a type that says so is the rule that a caller cannot
    /// break by accident: a `&str` can be formatted, printed and put in a
    /// message, and a `Secret` cannot (`Debug` is `«redacted»`, and the value
    /// leaves only through [`Secret::expose`]).
    pub fn pending_password(&self) -> Option<emuterra_secrets::Secret> {
        self.pending
            .get(PASSWORD)
            .map(emuterra_secrets::Secret::new)
    }

    /// Records that the host's password is **no longer** in the store.
    ///
    /// *Forget* calls [`crate::host_details_dialog::HostPanel::forget`] — the
    /// store's deletion — and marks the model **after** it answered `Ok`. A store
    /// that refused therefore leaves the sheet still saying the password is
    /// there; a sheet that said it first would say it about a password that is
    /// still saved.
    pub fn password_forgotten(&mut self) {
        self.host.password_saved = false;
    }

    /// The pending values, keyed by field key.
    pub fn pending(&self) -> &BTreeMap<String, String> {
        &self.pending
    }

    /// Whether anything is waiting for OK or Apply.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Drops every pending value — Cancel's half, and Apply's after a write.
    pub fn discard(&mut self) {
        self.pending.clear();
        self.password_confirm.clear();
    }

    /// What was typed into the confirm row.
    pub fn password_confirm(&self) -> &str {
        &self.password_confirm
    }

    /// Records what the confirm row holds.
    pub fn set_password_confirm(&mut self, text: &str) {
        self.password_confirm = text.to_string();
    }

    /// Whether the typed password and its confirmation agree. `true` when no
    /// password is pending.
    pub fn password_confirmed(&self) -> bool {
        match self.pending.get(PASSWORD) {
            Some(typed) => *typed == self.password_confirm,
            None => true,
        }
    }
}

// ---------------------------------------------------------------------------
// The transaction
// ---------------------------------------------------------------------------

/// The bookmark file's name, as the sheet names the file it wrote.
pub const BOOKMARK_FILE: &str = "bookmarks.toml";
/// The settings file's name, as the sheet names the file it wrote.
///
/// ## Why the constant lives **here**
///
/// It is the **one** name of the file: the sheet that writes it, the import
/// dialog that reads the one beside an ssh config and the rotation dialog
/// that writes the key into it all read it from here. A second copy of the
/// name is a drift risk for no gain — a file whose name changed in one place
/// and not the other is a file the program half knows.
pub const SETTINGS_FILE: &str = "settings.toml";

/// One host attribute's write, parsed from the pending value.
///
/// The parse is the **only** translation between text typed into a field and
/// what the bookmark file holds: [`AttrEdit::apply_to`] is the one place a key
/// becomes a field of a [`Bookmark`], so a commit and a future surface cannot
/// disagree about where a port goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttrEdit {
    /// The field's key — [`ALIAS`], [`HOSTNAME`], [`PORT`], [`USER`],
    /// [`AUTH_MODE`], [`AUTH_REMEMBER`], [`LEGACY_ALGORITHMS`],
    /// [`IDENTITY_FILE`] or [`SYNTAX`].
    pub key: &'static str,
    /// The parsed value, ready to be put into a bookmark.
    pub value: AttrValue,
}

/// A parsed attribute value.
///
/// [`Rename`] is deliberately **not** a [`Bookmark`] field: the alias row
/// renames the bookmark, and the store's [`BookmarkStore::rename_bookmark`] is
/// the only writer that can — it is the one that refuses a taken name.
///
/// [`Rename`]: AttrValue::Rename
/// [`BookmarkStore::rename_bookmark`]: emuterra_session::bookmarks::BookmarkStore::rename_bookmark
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrValue {
    /// Text written into a string field.
    Text(String),
    /// A normalized set of host tags.
    Tags(Vec<String>),
    /// A port — parsed, so `0` and non-numbers never reach the bookmark.
    Port(u16),
    /// A checkbox, `"true"` or `"false"`.
    Switch(bool),
    /// The auth mode, judged with [`check_value`] (the one judgement).
    Mode(String),
    /// The bookmark's new name ([`ALIAS`]), judged with `tree_menu::name_problem`.
    Rename(String),
    /// The syntax passthrough: `Some` writes the key, `None` removes it.
    Syntax(Option<String>),
    /// The `sftp.mode` pin (`auto`, `sftp`, `scp`), judged with [`check_value`].
    SftpMode(String),
    /// The startup macro's **name**, as the person chose it — empty means *None*.
    ///
    /// It is what the parse produces and **never** what the write applies: the
    /// window seals the name into [`AttrValue::StartupMacro`] before the bookmark
    /// is handed to the store, because sealing is a credential-store operation
    /// and the sheet holds no store.
    StartupMacroName(String),
    /// The startup macro's **sealed blob**, or `None` when the row says *None*.
    StartupMacro(Option<String>),
    /// The bookmark's `StrictHostKeyChecking` override — `None` is *inherit*.
    StrictHostKeyChecking(Option<emuterra_sshconf::StrictMode>),
}

impl AttrEdit {
    /// Writes one parsed value into a bookmark.
    ///
    /// [`AttrValue::Rename`] is **not** applied: the rename is the store's
    /// [`BookmarkStore::rename_bookmark`], called by the window before the
    /// bookmark's data is written — a data write under a name the store has
    /// not agreed to would be a second writer of identity.
    ///
    /// [`BookmarkStore::rename_bookmark`]: emuterra_session::bookmarks::BookmarkStore::rename_bookmark
    pub fn apply_to(&self, bookmark: &mut Bookmark) {
        match (self.key, &self.value) {
            (HOSTNAME, AttrValue::Text(text)) => bookmark.hostname = text.clone(),
            (USER, AttrValue::Text(text)) => bookmark.user = text.clone(),
            (TAGS, AttrValue::Tags(tags)) => bookmark.tags = tags.clone(),
            (NOTE, AttrValue::Text(text)) => bookmark.note = text.clone(),
            (IDENTITY_FILE, AttrValue::Text(text)) => {
                bookmark.identity_file = (!text.is_empty()).then(|| text.clone());
            }
            (PROXY_JUMP, AttrValue::Text(text)) => {
                bookmark.set_proxy_jump(Some(text.clone()));
            }
            (PORT, AttrValue::Port(port)) => bookmark.port = *port,
            (AUTH_REMEMBER, AttrValue::Switch(on)) => bookmark.auth.remember = *on,
            (LEGACY_ALGORITHMS, AttrValue::Switch(on)) => bookmark.legacy_algorithms = *on,
            (AUTH_MODE, AttrValue::Mode(mode)) => bookmark.auth.mode = mode.clone(),
            (SYNTAX, AttrValue::Syntax(Some(syntax))) => {
                // The syntax is the Terminal tab's **passthrough** key: a bookmark's own terminal setting, and the store keeps
                // unknown keys so a newer version keeps it too.
                bookmark
                    .passthrough
                    .insert(SYNTAX.to_string(), toml::Value::String(syntax.clone()));
            }
            (SFTP_MODE, AttrValue::SftpMode(mode)) => {
                bookmark
                    .passthrough
                    .insert(SFTP_MODE.to_string(), toml::Value::String(mode.clone()));
            }
            (STRICT_HOST_KEY_CHECKING, AttrValue::StrictHostKeyChecking(mode)) => {
                bookmark.strict_host_key_checking = *mode;
            }
            (SYNTAX, AttrValue::Syntax(None)) => {
                bookmark.passthrough.remove(SYNTAX);
            }
            (STARTUP_MACRO, AttrValue::StartupMacro(blob)) => {
                // The blob is the connect's whole answer: `open_startup_macro`
                // reads this field and nothing else.
                bookmark.startup_macro = blob.clone();
            }
            (STARTUP_MACRO, AttrValue::StartupMacroName(_)) => {
                // The window seals the name into a blob **before** the write, so
                // this pairing has no bookmark value to write. It is here rather
                // than in the catch-all because a reader of this match must see
                // that the name is not forgotten, and a seal that silently wrote
                // nothing would be a startup macro that never runs.
            }
            // Any other pairing is one `parse_attribute` cannot produce — the
            // parse and the apply are one grammar. The arm keeps the match
            // total rather than claiming unreachable.
            _ => {}
        }
    }
}

/// What the commit writes, and where — the plain facts the sheet says: the **bookmark file**'s fields, the **settings file**'s
/// keys, and whether the **credential store** was written with the typed
/// password. No variant and no sentence here is built from a value, so a
/// `Debug` of this type says nothing a password could be read from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wrote {
    /// The schema keys written to the settings file.
    pub settings: Vec<String>,
    /// The field keys written to the bookmark file.
    pub attributes: Vec<&'static str>,
    /// Whether the typed password reached the credential store.
    pub password: bool,
    /// Whether the write **moved the address** the password is stored under.
    ///
    /// The old secret stays in the store — another bookmark may use that
    /// address, and a secret does not travel — so the person is told that it
    /// is still there.
    pub address_changed: bool,
}

impl Wrote {
    /// The files the write touched, in the order the sheet names them.
    ///
    /// The credential store is **not** a file of this list — it is the panel's
    /// store, and the sheet says it on its own (the sentence's password
    /// clause), because a file list that invented a store file would send a
    /// person looking for one.
    pub fn files(&self) -> Vec<&'static str> {
        let mut files = Vec::new();
        if !self.attributes.is_empty() {
            files.push(BOOKMARK_FILE);
        }
        if !self.settings.is_empty() {
            files.push(SETTINGS_FILE);
        }
        files
    }

    /// The sentence the sheet says about the write.
    pub fn sentence(&self) -> String {
        let files = self.files();
        let mut sentence = if files.is_empty() {
            String::new()
        } else {
            tr!("session-sheet.wrote", "files" => &files.join(", "))
        };
        if self.password {
            if !sentence.is_empty() {
                sentence.push(' ');
            }
            sentence.push_str(&tr!("session-sheet.wrote-password"));
            if self.address_changed {
                sentence.push(' ');
                sentence.push_str(&tr!("session-sheet.wrote-password-moved"));
            }
        }
        sentence
    }
}

/// What the sheet's commit turns the pending values into, **before** any file
/// is written: the plan the window executes.
///
/// The window holds the writers — the store and the settings file — so the
/// sheet's work here is to **judge the values and say which writer each one
/// needs**. A struct, so the write is one decision the window reads once: the
/// fields are exactly the two files and the credential store, and nothing
/// pending is written twice.
///
/// [`TerminalApp`]: crate::app::TerminalApp
#[derive(Debug, Clone, Default)]
pub struct CommitPlan {
    /// The schema keys' pairs, for one `Settings::update_many`. **Empty today** — no sheet field holds a settings key yet; the
    /// machinery stays for the day one arrives, and
    /// [`crate::app::TerminalApp::write_session_sheet`] runs it unchanged.
    pub pairs: Vec<(String, String)>,
    /// The bookmark's new name (the alias row's [`Rename`], judged with
    /// `name_problem`).
    ///
    /// [`Rename`]: AttrValue::Rename
    pub rename: Option<String>,
    /// The bookmark's data edits, parsed, in pending order.
    pub edits: Vec<AttrEdit>,
    /// The rows' messages — a value `check_value` refused at the row (the
    /// CLI's own sentence), the port and switch sentences, a clamp. A refused
    /// field has no edit, so it stays pending; the others commit around it.
    pub messages: Vec<(&'static str, RowMessage)>,
    /// The typed password, for the credential store — pending even when it is
    /// an **empty** string, which the writer refuses (a store cannot be
    /// asked to save nothing).
    pub password: Option<Secret>,
}

impl CommitPlan {
    /// Whether there is nothing at all to do.
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
            && self.rename.is_none()
            && self.edits.is_empty()
            && self.messages.is_empty()
            && self.password.is_none()
    }

    /// The bookmark's data edits' keys, for the "what was written" record.
    ///
    /// Public because the plan leaves this crate: the window records what the
    /// store said from it.
    pub fn edit_keys(&self) -> Vec<&'static str> {
        self.edits.iter().map(|edit| edit.key).collect()
    }
}

/// The field key's **constant** when the key is a bookmark attribute.
///
/// The pending map holds `String`s; the writers need the `'static` names. A
/// pending key that is neither the password nor a schema key nor one of
/// these is a caller's mistake and nobody writes it — the same rule the
/// sheet's own `edit` enforces for tabs (`edit` only takes keys a field of
/// the tab has).
fn attr_key(key: &str) -> Option<&'static str> {
    match key {
        ALIAS => Some(ALIAS),
        HOSTNAME => Some(HOSTNAME),
        PORT => Some(PORT),
        USER => Some(USER),
        TAGS => Some(TAGS),
        NOTE => Some(NOTE),
        AUTH_MODE => Some(AUTH_MODE),
        AUTH_REMEMBER => Some(AUTH_REMEMBER),
        LEGACY_ALGORITHMS => Some(LEGACY_ALGORITHMS),
        IDENTITY_FILE => Some(IDENTITY_FILE),
        PROXY_JUMP => Some(PROXY_JUMP),
        SYNTAX => Some(SYNTAX),
        SFTP_MODE => Some(SFTP_MODE),
        STRICT_HOST_KEY_CHECKING => Some(STRICT_HOST_KEY_CHECKING),
        STARTUP_MACRO => Some(STARTUP_MACRO),
        _ => None,
    }
}

/// What the *Key file* row's text stands for.
enum IdentityVerdict {
    /// Not a `.pub` path.
    Fine,
    /// A `.pub` path with a private sibling: `private` is the path to keep.
    Swapped { private: String, name: String },
    /// A `.pub` path with no private sibling.
    PublicOnly,
}

/// Judges an identity path with the shared rule of `emuterra-fsutil`.
fn identity_path_verdict(text: &str) -> IdentityVerdict {
    use emuterra_fsutil::identity_key::{resolve_identity_path, IdentityPath};
    let text = text.trim();
    if text.is_empty() {
        return IdentityVerdict::Fine;
    }
    let path = std::path::Path::new(text);
    // A `~/…` path is looked up under the home folder and kept as written.
    let looked_up = match text.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|home| std::path::PathBuf::from(home).join(rest))
            .unwrap_or_else(|| path.to_path_buf()),
        None => path.to_path_buf(),
    };
    match resolve_identity_path(&looked_up) {
        IdentityPath::AsGiven(_) => IdentityVerdict::Fine,
        IdentityPath::PrivateSibling { private } => IdentityVerdict::Swapped {
            private: text.strip_suffix(".pub").unwrap_or(text).to_string(),
            name: private
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        },
        IdentityPath::PublicOnly(_) => IdentityVerdict::PublicOnly,
    }
}

/// Parses and judges **one** pending attribute value.
///
/// The rules each live in the one place that owns them:
/// * the **mode** is judged by [`check_value`] — the same judgement the CLI
///   and the Settings page run, so the sentence the row shows is the CLI's
///   own;
/// * the **alias** is judged by `crate::tree_menu::name_problem` — the one
///   name rule, the same one the connect dialogs run;
/// * the **port** is parsed the way connect parses one: a number from 1
///   inclusive, because ssh has no port 0;
/// * a **checkbox** is `"true"` or `"false"` and nothing else.
///
/// [`check_value`]: emuterra_session::check_value
fn parse_attribute(key: &'static str, asked: &str) -> (Option<AttrEdit>, Option<RowMessage>) {
    match key {
        ALIAS => match crate::tree_menu::name_problem(asked.trim(), false) {
            None => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Rename(asked.trim().to_string()),
                }),
                None,
            ),
            Some(problem) => (None, Some(RowMessage::Refused { reason: problem })),
        },
        HOSTNAME => (
            Some(AttrEdit {
                key,
                value: AttrValue::Text(asked.trim().to_string()),
            }),
            None,
        ),
        PORT => match asked.trim().parse::<u16>() {
            Ok(port) if port > 0 => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Port(port),
                }),
                None,
            ),
            _ => (
                None,
                Some(RowMessage::Refused {
                    reason: tr!("session-sheet.not-a-port", "value" => asked),
                }),
            ),
        },
        USER => (
            Some(AttrEdit {
                key,
                value: AttrValue::Text(asked.trim().to_string()),
            }),
            None,
        ),
        NOTE => (
            Some(AttrEdit {
                key,
                value: AttrValue::Text(normalise_note(asked)),
            }),
            None,
        ),
        TAGS => {
            let mut tags = Vec::new();
            for raw in asked
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
            {
                let Some(tag) = emuterra_session::bookmarks::normalize_tag(raw) else {
                    return (
                        None,
                        Some(RowMessage::Refused {
                            reason: tr!("session-sheet.tag-invalid"),
                        }),
                    );
                };
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
            (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Tags(tags),
                }),
                None,
            )
        }
        AUTH_MODE => match check_value(AUTH_VOCABULARY, asked) {
            emuterra_session::ValueOutcome::Accepted => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Mode(asked.to_string()),
                }),
                None,
            ),
            emuterra_session::ValueOutcome::Clamped { asked: was, used } => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Mode(used.clone()),
                }),
                Some(RowMessage::Clamped { asked: was, used }),
            ),
            emuterra_session::ValueOutcome::Refused(why) => (
                None,
                Some(RowMessage::Refused {
                    reason: why.to_string(),
                }),
            ),
        },
        SFTP_MODE => match check_value("sftp.mode", asked) {
            emuterra_session::ValueOutcome::Accepted => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::SftpMode(asked.to_string()),
                }),
                None,
            ),
            emuterra_session::ValueOutcome::Clamped { asked: was, used } => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::SftpMode(used.clone()),
                }),
                Some(RowMessage::Clamped { asked: was, used }),
            ),
            emuterra_session::ValueOutcome::Refused(why) => (
                None,
                Some(RowMessage::Refused {
                    reason: why.to_string(),
                }),
            ),
        },
        // The one reader the CLI's `--strict-host-key-checking` uses too.
        STRICT_HOST_KEY_CHECKING => match emuterra_session::bookmarks::parse_strict_choice(asked) {
            Ok(mode) => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::StrictHostKeyChecking(mode),
                }),
                None,
            ),
            Err(reason) => (None, Some(RowMessage::Refused { reason })),
        },
        // The startup macro is a **name**, and the sheet has no way to know
        // whether a macro of that name exists — the macro store is a directory
        // the window owns. So the parse accepts the shape and the **window**
        // judges the fact when it seals: a name with no macro behind it is
        // refused at the commit, at this row, with the store's own sentence.
        STARTUP_MACRO => (
            Some(AttrEdit {
                key,
                value: AttrValue::StartupMacroName(asked.trim().to_string()),
            }),
            None,
        ),
        AUTH_REMEMBER | LEGACY_ALGORITHMS => match asked {
            "true" => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Switch(true),
                }),
                None,
            ),
            "false" => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Switch(false),
                }),
                None,
            ),
            other => (
                None,
                Some(RowMessage::Refused {
                    reason: tr!("session-sheet.not-a-switch", "value" => other),
                }),
            ),
        },
        IDENTITY_FILE => match identity_path_verdict(asked) {
            IdentityVerdict::PublicOnly => (
                None,
                Some(RowMessage::Refused {
                    reason: tr!("session-sheet.identity-is-public"),
                }),
            ),
            IdentityVerdict::Swapped { private, .. } => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Text(private),
                }),
                None,
            ),
            IdentityVerdict::Fine => (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Text(asked.to_string()),
                }),
                None,
            ),
        },
        PROXY_JUMP => (
            Some(AttrEdit {
                key,
                value: AttrValue::Text(asked.to_string()),
            }),
            None,
        ),
        SYNTAX => {
            let syntax = asked.trim();
            (
                Some(AttrEdit {
                    key,
                    value: AttrValue::Syntax((!syntax.is_empty()).then(|| syntax.to_string())),
                }),
                None,
            )
        }
        // `attr_key` answered the same match already; no other key is parsed.
        _ => (None, None),
    }
}

impl SessionSheet {
    /// The sheet's **commit plan**: what the pending
    /// values become. Nothing is written here — the window holds the writers
    /// and runs the plan; the sheet judged the values and sorted them by
    /// writer.
    ///
    /// A pending key that is the password goes to the plan's store field, a
    /// schema key to the settings batch (empty today — the fields that exist
    /// are the bookmark's), a bookmark attribute to the edits — and a field
    /// [`check_value`] or the name rule refuses gets **no edit** and a
    /// message for its row, so the others commit around it and it stays
    /// pending until the person fixes it.
    pub fn commit_plan(&self) -> CommitPlan {
        let mut plan = CommitPlan::default();
        for (key, asked) in &self.pending {
            if key == PASSWORD {
                // The one pending value whose writer is not a file: the
                // credential store holds it. It leaves as a [`Secret`]
                // already at parse time.
                plan.password = Some(Secret::new(asked.clone()));
                continue;
            }
            // A schema key goes into **one** settings batch.
            // The sheet has no such field yet; `defaults::spec_for` is the one
            // answer to "is this the schema's key", so the day one arrives the
            // commit answers for it without a change here.
            if defaults::spec_for(key).is_some() {
                plan.pairs.push((key.clone(), asked.clone()));
                continue;
            }
            // The host's own attributes — written **only** when
            // the host has a bookmark, because a host without one has no
            // writable model (the sheet's Basic tab says so and offers
            // *Import…*). `edit` keeps the **pending map** free of such
            // values already — a row nobody may change is a row nobody
            // changed — so this arm is the commit not trusting a caller: a
            // pending value that reached the map behind `edit`'s rule is
            // written nowhere.
            let Some(key) = attr_key(key) else { continue };
            if self.bookmark.is_none() {
                continue;
            }
            let (edit, message) = parse_attribute(key, asked);
            if let Some(edit) = edit {
                if edit.key == ALIAS {
                    plan.rename = match edit.value {
                        AttrValue::Rename(name) => Some(name),
                        _ => None,
                    };
                } else {
                    plan.edits.push(edit);
                }
            }
            if let Some(message) = message {
                plan.messages.push((key, message));
            }
        }
        plan
    }

    /// Whether any row carries a message from the last commit.
    pub fn has_messages(&self) -> bool {
        !self.messages.is_empty()
    }

    /// The row message `key` carries, if there is one.
    pub fn message_of(&self, key: &str) -> Option<&RowMessage> {
        self.messages.get(key)
    }

    /// Says something **at a row** — the commit's refusal sentence, the
    /// clamp's sentence.
    pub fn say(&mut self, key: &str, message: RowMessage) {
        self.messages.insert(key.to_string(), message);
    }

    /// Takes a row's message away — a written key's answer goes with the
    /// write, the way the Settings page does it.
    pub fn unsay(&mut self, key: &str) {
        self.messages.remove(key);
    }

    /// Drops one pending value — a written key is no longer an edit.
    pub fn unpending(&mut self, key: &str) {
        self.pending.remove(key);
        if key == PASSWORD {
            self.password_confirm.clear();
        }
    }

    /// Records that the host's password **is** in the store now.
    ///
    /// The mirror of [`SessionSheet::password_forgotten`].
    pub fn password_saved(&mut self) {
        self.host.password_saved = true;
    }

    /// **Cancel** — the pending values and the rows' messages go, and nothing
    /// is written anywhere.
    ///
    /// The `wrote` record **stays**: it is about the files — the write a
    /// previous commit made — and Cancel does not undo a write, it discards
    /// the transaction that was open.
    pub fn cancel(&mut self) {
        self.pending.clear();
        self.password_confirm.clear();
        self.messages.clear();
        self.identity_hint = None;
    }

    /// The file name of the private key taken in place of a picked `.pub`
    /// file — the hint under the *Key file* row.
    pub fn identity_hint(&self) -> Option<&str> {
        self.identity_hint.as_deref()
    }

    /// What the last commit wrote, if something was written.
    pub fn wrote(&self) -> Option<&Wrote> {
        self.wrote.as_ref()
    }

    /// Records where the commit wrote. The sheet says which it wrote, and it says it with these facts and no re-wording.
    pub fn record_wrote(&mut self, wrote: Wrote) {
        self.wrote = Some(wrote);
    }

    /// Takes the files' truth into the sheet: the window re-read the host's
    /// details and the bookmark from the **store's** answer to the write, and
    /// hands both over.
    ///
    /// The pending values of keys that refused are **kept** — they compare
    /// against what is on disk now, and a person who fixes "knife" to a valid
    /// mode must not be fighting an edit that vanished. The sheet holds no
    /// settings: the fields read them as an argument, the way the page's rows
    /// do.
    pub fn adopt(&mut self, host: HostDetails, bookmark: Option<Bookmark>) {
        self.host = host;
        self.bookmark = bookmark;
    }
}
