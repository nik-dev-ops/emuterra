//! **The per-session property sheet's model** — the four tabs, their fields and
//! the pending values.
//!
//! ## What is proved here
//!
//! 1. the tabs are exactly **Basic · Advanced · Terminal · Keys**, in that
//!    order;
//! 2. the **Basic** tab's values are the **host model's** — mutating the model
//!    mutates the fields, so a copy kept in the sheet would be visible;
//! 3. a host **without a bookmark** has **no editable attributes**, and the
//!    sheet says so and offers *Import…*;
//! 4. the **Advanced** tab's auth mode is a combo over the **schema's** list
//!    (`ssh.password_policy`'s `allowed`), and the **password** is a secret field
//!    whose value is the redacted marker;
//! 5. the **Terminal** tab is the **syntax** and the **link** — not a copy of the
//!    schema's `terminal.*` section;
//! 6. the **Keys** tab is **one link** to the program's keyboard shortcuts —
//!    the shortcuts are not per host, so the tab is a place to go and not a
//!    copy of the global table;
//! 7. a secret is **never printed**;
//! 8. the pending rule is **`pending::pending_value`'s** — a value equal to the
//!    saved one is not pending, and the default asked over a different saved
//!    value **stays** — and the source check below pins that the sheet calls the
//!    function instead of inlining a second rule;
//! 9. *Copy* writes the clipboard **at once**, copies the typed value when there
//!    is one and the saved one when there is not, says which, and leaves the
//!    sheet untouched;
//! 10. *Show* reveals at once, for `ui.password_reveal_s`, and the reveal ends by
//!     itself on the panel's clock;
//! 11. *Forget* deletes from the store **before** the sheet says so;
//! 12. none of the three prints the secret — not in an answer, not in the
//!     sheet's sentence, not in a failure;
//! 13. the three have **one** implementation, not two.
//!
//! ## The fixture is two hosts and two files
//!
//! `web-1` has a bookmark (and so the writable model); `lab` lives only in the
//! ssh config. The ssh config and the bookmarks are a temporary directory's, and
//! the password store is a `MemoryStore` — nothing here reads the developer's own
//! files.
//!
//! ## The buttons are side effects
//!
//! *Show*, *Copy* and *Forget* happen **at once** and are the
//! panel's own reveal, clipboard write and store deletion, wired to this sheet's
//! model: the copy cannot touch the pending map (it takes the sheet shared), the
//! reveal ends on the panel's clock, and *Forget* deletes **before** the sheet
//! says the password is gone.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_core::host_details::{host_details, HostDetails};
use emuterra_secrets::{MemoryStore, Secret, SecretError, SecretKey, SecretStore};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::{defaults, Settings};
use emuterra_ui::clipboard::{ClipError, Clipboard, MemoryClipboard};
use emuterra_ui::host_details_dialog::{HostPanel, HostSource, TestClock};
use emuterra_ui::session_sheet::{
    fields_for, Copied, FieldKind, Notice, SessionField, SessionSheet, Tab, ALIAS, AUTH_MODE,
    AUTH_REMEMBER, HOSTNAME, IDENTITY_FILE, IMPORT_ACTION, KEYBINDINGS, KEYBINDINGS_LINK,
    LEGACY_ALGORITHMS, PASSWORD, PORT, REDACTED, SETTINGS_TERMINAL, SFTP_MODE,
    STRICT_HOST_KEY_CHECKING, SYNTAX, TERMINAL_LINK, USER,
};

/// The marker of the secret that must never be seen.
const MARKER: &str = "MARKER-SECRET-123";

/// The **English** wording of the redacted marker, pinned literally.
///
/// The catalogue's row is the source of truth for *which* key carries the
/// marker; this constant is the source of truth for *what it says in English*.
/// A test that only compared the window with the catalogue could not tell a
/// changed English wording from an unchanged one.
const REDACTED_ENGLISH: &str = "\u{ab}redacted\u{bb}";

/// The value the person types into the sheet's password field.
const TYPED: &str = "TYPED-PASSWORD-456";

/// The host with a bookmark.
const BOOKMARKED: &str = "web-1";

/// The schema's own value for a key of **seconds**, read from the schema.
///
/// The one home for a default is the schema, so a test that needs the
/// reveal's window or the clipboard's window reads it there — a copy in the
/// test drifts the moment the schema moves.
fn schema_seconds(key: &str) -> u64 {
    defaults::spec_for(key)
        .unwrap_or_else(|| panic!("the schema has the key `{key}`"))
        .default
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("the schema's `{key}` is a number of seconds"))
}
/// The host that lives only in the ssh config.
const CONFIG_ONLY: &str = "lab";

/// The key the fixture's secret is stored under: the host's **effective**
/// hostname, port and user, which is what the panel mints from the details.
fn secret_key() -> SecretKey {
    SecretKey::ssh("192.0.2.11", 2222, "deploy")
}

/// A temporary directory with the three files the sheet reads, and **one**
/// password store: the panel, the sheet and the assertions have to see the same
/// secrets, or a copy would prove nothing.
struct Fixture {
    dir: tempfile::TempDir,
    settings: Settings,
    settings_path: PathBuf,
    store: Arc<MemoryStore>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("the temporary directory is made");
        let fixture = Self {
            dir,
            settings: Settings::default(),
            settings_path: PathBuf::new(),
            store: Arc::new(MemoryStore::new()),
        };
        fixture
            .store
            .set(&secret_key(), &Secret::new(MARKER))
            .expect("the marker is stored");
        std::fs::write(
            fixture.config(),
            "\
Host web-1
  HostName 192.0.2.10
  User deploy
  Port 2222

Host lab
  HostName 192.0.2.20
  User tester
  Port 22
",
        )
        .expect("the ssh config is written");
        std::fs::write(
            fixture.bookmarks(),
            "\
[[bookmark]]
name = \"web-1\"
hostname = \"192.0.2.11\"
port = 2222
user = \"deploy\"
auth = { mode = \"ask\", remember = true }
legacy_algorithms = true
identity_file = \"~/.ssh/id_ed25519\"
syntax = \"cisco\"
note = \"\"
tags = []
tunnels = []
",
        )
        .expect("the bookmarks are written");
        let settings_path = fixture.path("settings.toml");
        std::fs::write(&settings_path, "[terminal]\nsyntax = \"sql\"\n")
            .expect("the settings are written");
        let settings = Settings::load(&settings_path).expect("the settings load");
        Self {
            settings,
            settings_path,
            ..fixture
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn config(&self) -> PathBuf {
        self.path("config")
    }

    fn bookmarks(&self) -> PathBuf {
        self.path("bookmarks.toml")
    }

    /// The host's model, as the panel's own path builds it.
    fn details(&self, alias: &str) -> HostDetails {
        host_details(
            alias,
            &self.config(),
            &self.bookmarks(),
            self.store.as_ref(),
            None,
        )
        .expect("the host's details")
    }

    /// The host's bookmark, read through the store's reader.
    fn bookmark(&self, alias: &str) -> Option<Bookmark> {
        BookmarkStore::with_settings(self.bookmarks(), self.settings_path.clone())
            .load()
            .expect("the bookmarks load")
            .into_iter()
            .find(|bookmark| bookmark.name == alias)
    }

    fn sheet(&self, alias: &str) -> SessionSheet {
        SessionSheet::new(self.details(alias), self.bookmark(alias))
    }

    /// Where the panel reads its facts from — the same files and the **same**
    /// store, so the panel and the sheet are about one host.
    fn source(&self, clock: Arc<TestClock>) -> HostSource {
        let inner: Arc<MemoryStore> = Arc::clone(&self.store);
        let store: Arc<dyn SecretStore> = inner;
        HostSource {
            ssh_config: self.config(),
            bookmarks: self.bookmarks(),
            settings_path: Some(self.settings_path.clone()),
            store,
            agent: None,
            // The reveal's and the clipboard's windows are the schema's
            // `ui.password_reveal_s` and `terminal.clipboard_clear_s` — read
            // **from the schema**, so a change to either is a change here and
            // not a copy that drifts.
            reveal_s: schema_seconds("ui.password_reveal_s"),
            clipboard_clear_s: schema_seconds("terminal.clipboard_clear_s"),
            clock,
        }
    }

    /// The panel of the bookmarked host.
    fn panel(&self, clock: Arc<TestClock>) -> HostPanel {
        HostPanel::open(BOOKMARKED, &self.source(clock)).expect("the host is in the config")
    }
}

/// A store that holds the password and **refuses to delete it** — the store a
/// *Forget* has to survive without the sheet claiming the password is gone.
struct RefusingStore {
    inner: MemoryStore,
}

impl RefusingStore {
    fn holding_marker() -> Self {
        let inner = MemoryStore::new();
        inner
            .set(&secret_key(), &Secret::new(MARKER))
            .expect("the marker is stored");
        Self { inner }
    }
}

impl SecretStore for RefusingStore {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        self.inner.get(key)
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.inner.set(key, secret)
    }

    fn delete(&self, _key: &SecretKey) -> Result<(), SecretError> {
        Err(SecretError::Denied)
    }

    fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
        self.inner.list()
    }

    fn service(&self) -> &str {
        self.inner.service()
    }

    fn display_name(&self) -> &str {
        self.inner.display_name()
    }
}

/// The field whose key is `key`.
fn field<'a>(fields: &'a [SessionField], key: &str) -> &'a SessionField {
    fields
        .iter()
        .find(|field| field.key == key)
        .unwrap_or_else(|| panic!("the tab has a `{key}` field: {fields:?}"))
}

#[test]
fn the_five_sections_are_basic_advanced_terminal_keys_note_in_that_order() {
    assert_eq!(
        Tab::ALL.map(Tab::title),
        ["Basic", "Advanced", "Terminal", "Keys", "Note"],
        "the sheet's sections are the classic four and the note, in their order"
    );
}

#[test]
fn the_basic_tab_holds_the_hosts_own_attributes() {
    let fixture = Fixture::new();
    let host = fixture.details(BOOKMARKED);
    let bookmark = fixture.bookmark(BOOKMARKED);
    let fields = fields_for(
        Tab::Basic,
        &host,
        bookmark.as_ref(),
        &fixture.settings,
        // No startup macro: the tab asked for is Basic, and the name is the
        // Advanced tab's row.
        emuterra_ui::session_sheet::StartupMacro::None,
    );

    assert_eq!(
        fields.iter().map(|field| field.key).collect::<Vec<_>>(),
        [
            ALIAS,
            HOSTNAME,
            PORT,
            USER,
            AUTH_MODE,
            PASSWORD,
            AUTH_REMEMBER,
            IDENTITY_FILE,
            "tags"
        ],
        "the Basic tab is the host's own attributes and how it is signed into"
    );
    assert_eq!(field(&fields, ALIAS).value, BOOKMARKED);
    assert_eq!(
        field(&fields, HOSTNAME).value,
        "192.0.2.11",
        "the bookmark's hostname is the effective one"
    );
    assert_eq!(field(&fields, PORT).value, "2222");
    assert_eq!(field(&fields, USER).value, "deploy");
    assert!(
        fields.iter().all(|field| field.editable),
        "a host with a bookmark has editable attributes"
    );
}

#[test]
fn the_values_are_read_from_the_host_model_and_not_from_a_copy() {
    let fixture = Fixture::new();
    let mut host = fixture.details(BOOKMARKED);
    let bookmark = fixture.bookmark(BOOKMARKED);

    for value in &mut host.values {
        if value.name == HOSTNAME {
            value.value = "198.51.100.7".to_string();
        }
    }

    let fields = fields_for(
        Tab::Basic,
        &host,
        bookmark.as_ref(),
        &fixture.settings,
        // No startup macro: the tab asked for is Basic, and the name is the
        // Advanced tab's row.
        emuterra_ui::session_sheet::StartupMacro::None,
    );
    assert_eq!(
        field(&fields, HOSTNAME).value,
        "198.51.100.7",
        "the field follows the host model, so the sheet keeps no copy of it"
    );
}

#[test]
fn a_host_with_no_bookmark_has_no_editable_attributes() {
    let fixture = Fixture::new();
    let sheet = fixture.sheet(CONFIG_ONLY);

    assert!(!sheet.has_bookmark(), "`lab` is only in the ssh config");
    assert_eq!(
        sheet.notice(),
        Some(Notice::NoBookmark),
        "the sheet says the host has no writable model"
    );
    assert_eq!(
        sheet.notice().and_then(Notice::action),
        Some(IMPORT_ACTION),
        "and offers the product's own answer, the host manager's Import…"
    );

    let basic = sheet.fields(Tab::Basic, &fixture.settings);
    assert_eq!(basic.len(), 8, "the values are still shown");
    assert!(
        basic
            .iter()
            .filter(|field| !field.secret)
            .all(|field| !field.editable),
        "a host with no bookmark has no editable attributes"
    );
    assert_eq!(field(&basic, HOSTNAME).value, "192.0.2.20");

    let advanced = sheet.fields(Tab::Basic, &fixture.settings);
    assert!(
        advanced
            .iter()
            .filter(|field| !field.secret)
            .all(|field| !field.editable),
        "the auth's attributes are the bookmark's too"
    );
    assert!(
        field(&advanced, PASSWORD).editable,
        "the password lives in the credential store, which writes for every host"
    );
}

#[test]
fn the_basic_tab_holds_the_sign_in() {
    let fixture = Fixture::new();
    let sheet = fixture.sheet(BOOKMARKED);
    let fields = sheet.fields(Tab::Basic, &fixture.settings);

    let mode = field(&fields, AUTH_MODE);
    assert_eq!(mode.kind, FieldKind::Combo, "the mode is chosen, not typed");
    assert_eq!(mode.value, "ask", "the bookmark's own mode");
    let schema = defaults::spec_for("ssh.password_policy")
        .and_then(|spec| spec.allowed)
        .expect("the schema lists the auth modes");
    assert_eq!(
        mode.choices, schema,
        "the combo's choices are the schema's `ssh.password_policy` list"
    );

    assert_eq!(field(&fields, AUTH_REMEMBER).kind, FieldKind::Checkbox);
    assert_eq!(field(&fields, AUTH_REMEMBER).value, "true");
    let advanced = sheet.fields(Tab::Advanced, &fixture.settings);
    assert_eq!(field(&advanced, LEGACY_ALGORITHMS).value, "true");
    assert_eq!(field(&fields, IDENTITY_FILE).value, "~/.ssh/id_ed25519");

    let password = field(&fields, PASSWORD);
    assert!(password.secret, "the password is a secret field");
    assert_eq!(
        password.value,
        emuterra_session::tr!(REDACTED),
        "a saved password is shown as the redacted marker, never as a value"
    );
    // The **English wording**, pinned literally.
    //
    // The catalogue lookup above compares the window with the catalogue and
    // cannot fail for a wrong English wording. This line compares it with the
    // sentence the window drew before the catalogue existed, so a change to
    // that sentence is a visible diff here and not a silent one.
    assert_eq!(
        password.value, REDACTED_ENGLISH,
        "the English wording the window draws today"
    );
}

#[test]
fn a_secret_field_is_never_printed() {
    let fixture = Fixture::new();
    let host = fixture.details(BOOKMARKED);
    assert!(host.password_saved, "the fixture's store holds the marker");

    let sheet = fixture.sheet(BOOKMARKED);
    let fields = sheet.fields(Tab::Basic, &fixture.settings);

    let redacted = emuterra_session::tr!(REDACTED);
    assert_eq!(field(&fields, PASSWORD).value, redacted);
    // The English wording, pinned literally — see the note on the other
    // assertion: the catalogue lookup cannot fail for a wrong English wording.
    assert_eq!(field(&fields, PASSWORD).value, REDACTED_ENGLISH);
    assert_eq!(
        sheet.value_of(&fields, PASSWORD),
        Some(redacted.as_str()),
        "the shown value is the marker even before any edit"
    );
    let printed = format!("{fields:?}");
    assert!(
        !printed.contains(MARKER)
            && !sheet
                .host()
                .values
                .iter()
                .any(|value| value.value == MARKER),
        "no projection of the model carries the secret"
    );
}

#[test]
fn the_terminal_tab_holds_the_syntax_and_the_link() {
    let fixture = Fixture::new();
    let sheet = fixture.sheet(BOOKMARKED);
    let fields = sheet.fields(Tab::Terminal, &fixture.settings);

    assert_eq!(
        fields.len(),
        2,
        "the session's terminal tab is the syntax and the link, not the schema's 94 keys: {fields:?}"
    );
    let syntax = field(&fields, SYNTAX);
    assert_eq!(
        syntax.value, "cisco",
        "the bookmark's own syntax is the session's setting"
    );
    assert!(syntax.editable);

    let link = field(&fields, TERMINAL_LINK);
    assert_eq!(link.kind, FieldKind::Link);
    assert_eq!(link.value, SETTINGS_TERMINAL);
    assert!(
        !link.editable,
        "a link is a place to go, not a value to write"
    );
}

#[test]
fn a_config_only_host_falls_back_to_the_settings_syntax() {
    let fixture = Fixture::new();
    let sheet = fixture.sheet(CONFIG_ONLY);
    let fields = sheet.fields(Tab::Terminal, &fixture.settings);

    let syntax = field(&fields, SYNTAX);
    assert_eq!(syntax.value, "sql", "the global `terminal.syntax`");
    assert!(!syntax.editable, "the syntax is the bookmark's own setting");
}

#[test]
fn the_keys_tab_is_one_link_to_the_shared_table() {
    let fixture = Fixture::new();
    let sheet = fixture.sheet(BOOKMARKED);
    let fields = sheet.fields(Tab::Keys, &fixture.settings);

    assert_eq!(
        fields.len(),
        1,
        "the Keys tab is one link, not a copy of the global table: {fields:?}"
    );
    let link = &fields[0];
    assert_eq!(link.kind, FieldKind::Link, "the one row is a link");
    assert_eq!(link.key, KEYBINDINGS_LINK, "the row's own identity");
    assert_eq!(
        link.value, KEYBINDINGS,
        "the row names the place it goes to"
    );
    assert!(
        !link.editable,
        "a link is a place to go, not a value to write"
    );
    assert!(
        !link.label.is_empty(),
        "the link's words name the place: {:?}",
        link.label
    );
    assert!(
        !link.label.contains('_'),
        "the link shows words, not an id: {:?}",
        link.label
    );
}

#[test]
fn the_pending_rule_is_the_shared_one() {
    let fixture = Fixture::new();
    let mut sheet = fixture.sheet(BOOKMARKED);
    let fields = sheet.fields(Tab::Basic, &fixture.settings);

    assert!(
        !sheet.edit(&fields, HOSTNAME, "192.0.2.11"),
        "a value equal to the saved one is not a pending value"
    );
    assert!(!sheet.has_pending());

    assert!(
        sheet.edit(&fields, HOSTNAME, "192.0.2.12"),
        "a value that differs is pending"
    );
    assert_eq!(sheet.value_of(&fields, HOSTNAME), Some("192.0.2.12"));
    assert!(sheet.is_pending(HOSTNAME));

    assert!(
        !sheet.edit(&fields, HOSTNAME, "192.0.2.11"),
        "putting it back to the saved value drops the edit"
    );
    assert!(!sheet.has_pending());

    assert!(
        sheet.edit(&fields, PORT, "22"),
        "the default (ssh's 22) over a different saved port is still a change"
    );
    assert_eq!(
        sheet.pending().get(PORT).map(String::as_str),
        Some("22"),
        "a value equal to the default but different from the current one stays pending"
    );

    let before = sheet.pending().clone();
    sheet.discard();
    assert!(!sheet.has_pending(), "Cancel's half drops every edit");
    assert_eq!(before.len(), 1);
    assert_eq!(
        sheet.value_of(&fields, PORT),
        Some("2222"),
        "and the shown value is the saved one again"
    );
}

/// The sheet must **call** [`emuterra_ui::pending::pending_value`], not write a
/// second copy of the rule.
#[test]
fn the_sheet_calls_the_shared_pending_rule_instead_of_copying_it() {
    let source =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/session_sheet.rs"))
            .expect("the sheet's source is readable");
    assert!(
        source.matches("pending_value(").count() >= 1,
        "`session_sheet::edit` should reach `pending::pending_value`"
    );
    assert!(
        !source.contains("asked != current") && !source.contains("asked == current"),
        "the sheet inlines the pending rule instead of calling `pending_value`"
    );
}

#[test]
fn the_focus_stays_inside_the_tabs_fields() {
    let fixture = Fixture::new();
    let mut sheet = fixture.sheet(BOOKMARKED);
    let basic = sheet.fields(Tab::Basic, &fixture.settings);

    sheet.select(Tab::Advanced);
    let advanced = sheet.fields(Tab::Advanced, &fixture.settings);
    assert_eq!(sheet.tab(), Tab::Advanced);
    assert_eq!(sheet.focus(), 0, "a tab opens on its first field");
    assert_eq!(
        sheet.focused(&advanced).map(|field| field.key),
        Some(LEGACY_ALGORITHMS)
    );

    sheet.focus_next(&advanced);
    assert_eq!(sheet.focus(), 1);
    sheet.focus_previous(&advanced);
    assert_eq!(sheet.focus(), 0);
    sheet.focus_previous(&advanced);
    assert_eq!(
        sheet.focus(),
        advanced.len() - 1,
        "the previous field before the first wraps to the last"
    );
    sheet.set_focus(99, &advanced);
    assert_eq!(sheet.focus(), advanced.len() - 1, "the focus is clamped");

    sheet.select(Tab::Basic);
    assert_eq!(sheet.focus(), 0);
    assert_eq!(sheet.focused(&basic).map(|field| field.key), Some(ALIAS));
    assert_eq!(sheet.host().alias, BOOKMARKED);
}

// ---------------------------------------------------------------------------
// The buttons are side effects
// ---------------------------------------------------------------------------

/// The fixture's advanced-tab fields, as the panel edits them.
fn advanced(fixture: &Fixture, sheet: &SessionSheet) -> Vec<SessionField> {
    sheet.fields(Tab::Basic, &fixture.settings)
}

/// *Copy* is a side effect: the clipboard is written **at once**, before any
/// commit, and the sheet — pending values and all — is untouched.
#[test]
fn copy_writes_the_clipboard_at_once_and_leaves_the_sheet_unchanged() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel(Arc::new(TestClock::new()));
    let mut sheet = fixture.sheet(BOOKMARKED);

    // Something *is* pending, so "unchanged" is a claim with something to lose.
    let basic = sheet.fields(Tab::Basic, &fixture.settings);
    assert!(
        sheet.edit(&basic, HOSTNAME, "198.51.100.99"),
        "the sheet has a pending value before the copy"
    );
    let pending_before = sheet.pending().clone();
    let settings_before = std::fs::read(&fixture.settings_path).expect("the settings are readable");
    let bookmarks_before = std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable");

    let mut clipboard = MemoryClipboard::new();
    let copied = panel
        .sheet_copy(&sheet, &mut clipboard)
        .expect("the copy works");

    assert_eq!(
        copied,
        Copied::Saved,
        "with nothing typed, the saved password is copied"
    );
    let text = clipboard.get_text().expect("the clipboard answers");
    assert!(
        text == MARKER,
        "the saved password is on the clipboard when the button returns"
    );
    assert_eq!(clipboard.writes(), 1, "the copy is one clipboard write");
    assert_eq!(
        sheet.pending(),
        &pending_before,
        "a copy adds no pending value and drops none"
    );
    assert_eq!(
        std::fs::read(&fixture.settings_path).expect("the settings are readable"),
        settings_before,
        "a copy commits nothing to the settings file"
    );
    assert_eq!(
        std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable"),
        bookmarks_before,
        "a copy writes no bookmark"
    );
    assert!(
        panel.clipboard_clear_at().is_some(),
        "the copy arms the clear rather than leaving the password there for good"
    );
    assert!(
        !panel.clipboard_is_due(),
        "and the armed clear is in the future: the password is on the clipboard for now"
    );
}

/// *Copy* takes the value the person typed when there is one, and the saved one
/// when there is not — and the sheet's **own text** says which.
#[test]
fn copy_copies_the_typed_value_when_there_is_one_and_the_saved_one_when_there_is_not() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel(Arc::new(TestClock::new()));
    let mut sheet = fixture.sheet(BOOKMARKED);
    let advanced = advanced(&fixture, &sheet);
    let mut clipboard = MemoryClipboard::new();

    let first = panel
        .sheet_copy(&sheet, &mut clipboard)
        .expect("the saved copy works");
    assert_eq!(first, Copied::Saved);
    assert!(
        clipboard.get_text().expect("the clipboard answers") == MARKER,
        "the store's own value is copied when nothing is typed"
    );

    assert!(
        sheet.edit(&advanced, PASSWORD, TYPED),
        "a typed password is a pending value"
    );
    let second = panel
        .sheet_copy(&sheet, &mut clipboard)
        .expect("the typed copy works");
    assert_eq!(
        second,
        Copied::Pending,
        "the value the person typed is the one copied"
    );
    assert!(
        clipboard.get_text().expect("the clipboard answers") == TYPED,
        "the clipboard holds the typed password, not the saved one"
    );

    let saved_sentence = Copied::Saved.sentence();
    let typed_sentence = Copied::Pending.sentence();
    assert_ne!(
        saved_sentence, typed_sentence,
        "the sheet's text says which value it copied"
    );
    assert!(
        saved_sentence.contains("saved"),
        "the saved copy's sentence says so"
    );
    assert!(
        typed_sentence.contains("typed"),
        "the typed copy's sentence says so"
    );

    sheet.discard();
    let third = panel
        .sheet_copy(&sheet, &mut clipboard)
        .expect("the saved copy works");
    assert_eq!(
        third,
        Copied::Saved,
        "dropping the typed value leaves the saved one to copy"
    );
}

/// *Show* reveals at once, the window is `ui.password_reveal_s`, and the reveal
/// ends **by itself** — no button, no sleep, the panel's own clock.
#[test]
fn show_reveals_at_once_for_the_sheets_own_window_and_ends_by_itself() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut source = fixture.source(Arc::clone(&clock));
    source.reveal_s = 5;
    let mut panel = HostPanel::open(BOOKMARKED, &source).expect("the host is in the config");

    assert!(!panel.is_revealed(), "a fresh panel reveals nothing");
    assert!(
        panel.sheet_show(),
        "Show reveals the saved password at once"
    );
    assert!(panel.is_revealed(), "and it is on the screen");
    let revealed = panel.revealed_secret().expect("the reveal has a value");
    assert!(
        revealed.expose() == MARKER,
        "the revealed value is the saved password"
    );

    // The clock is **stepped**, never waited for.
    clock.advance(4_999);
    assert!(!panel.tick(), "the reveal is five seconds long, not four");
    assert!(panel.is_revealed(), "the password is still revealed");

    clock.advance(2);
    assert!(panel.tick(), "the reveal ends by itself");
    assert!(!panel.is_revealed(), "and the password is masked again");
    assert!(
        panel.revealed_secret().is_none(),
        "the value is dropped with the reveal"
    );
}

/// *Forget* deletes **at once** — by the time the button returns the store has
/// no password, and only then does the sheet say so.
#[test]
fn forget_deletes_the_password_at_once_and_the_sheet_says_so() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel(Arc::new(TestClock::new()));
    let mut sheet = fixture.sheet(BOOKMARKED);

    let before = advanced(&fixture, &sheet);
    assert_eq!(
        field(&before, PASSWORD).value,
        emuterra_session::tr!(REDACTED),
        "the sheet starts out saying there is a saved password"
    );
    // The English wording, pinned literally — see the note on the other
    // assertion: the catalogue lookup cannot fail for a wrong English wording.
    assert_eq!(
        field(&before, PASSWORD).value,
        REDACTED_ENGLISH,
        "the English wording the window draws today"
    );
    assert!(
        fixture
            .store
            .get(&secret_key())
            .expect("the store answers")
            .is_some(),
        "and the store holds it"
    );

    panel
        .sheet_forget(&mut sheet)
        .expect("the password is forgotten");

    assert!(
        fixture
            .store
            .get(&secret_key())
            .expect("the store answers")
            .is_none(),
        "the password is gone from the store when the button returns"
    );
    assert!(
        !sheet.host().password_saved,
        "and the sheet says the store has none"
    );
    let after = advanced(&fixture, &sheet);
    let password = field(&after, PASSWORD);
    assert!(
        password.secret,
        "the field is still the password's own field — it is the password's, and it is masked"
    );
    assert_eq!(
        password.value, "",
        "the field is empty, not the redacted marker: there is nothing to redact"
    );
    assert!(
        !panel.details().password_saved,
        "the panel's own snapshot agrees"
    );
    assert!(
        panel.forget().is_err(),
        "and a second forget is refused, because there is nothing left"
    );
}

/// A store that refuses the deletion must leave the sheet **saying the password
/// is still saved** — the order of the two halves is the proof.
#[test]
fn a_store_that_refuses_the_deletion_leaves_the_sheet_saying_the_password_is_saved() {
    let fixture = Fixture::new();
    let store: Arc<dyn SecretStore> = Arc::new(RefusingStore::holding_marker());
    let mut source = fixture.source(Arc::new(TestClock::new()));
    source.store = store;
    let mut panel = HostPanel::open(BOOKMARKED, &source).expect("the host is in the config");
    let mut sheet = fixture.sheet(BOOKMARKED);

    let refused = panel
        .sheet_forget(&mut sheet)
        .expect_err("the store refuses the deletion")
        .to_string();
    assert!(
        refused.contains("could not be forgotten"),
        "the refusal is reported"
    );
    assert!(
        sheet.host().password_saved,
        "the sheet still says the password is saved, because it is"
    );
    let after = advanced(&fixture, &sheet);
    assert_eq!(
        field(&after, PASSWORD).value,
        emuterra_session::tr!(REDACTED),
        "and the field still says there is one"
    );
    // The English wording, pinned literally — see the note on the other
    // assertion: the catalogue lookup cannot fail for a wrong English wording.
    assert_eq!(
        field(&after, PASSWORD).value,
        REDACTED_ENGLISH,
        "the English wording the window draws today"
    );
}

/// No assertion, no answer and no failure output carries the password.
#[test]
fn the_buttons_never_print_the_secret() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel(Arc::new(TestClock::new()));
    let mut sheet = fixture.sheet(BOOKMARKED);
    let advanced = advanced(&fixture, &sheet);

    // The answer is the **variant**, and the sheet's sentence is the catalogue's
    // — neither is built from a value.
    let answers = format!(
        "{:?} {:?} {} {}",
        Copied::Pending,
        Copied::Saved,
        Copied::Pending.sentence(),
        Copied::Saved.sentence()
    );
    assert!(
        !answers.contains(MARKER) && !answers.contains(TYPED),
        "a copy's answer or sentence carries the password"
    );

    // A failing clipboard has a message, and the message must not have the value
    // in it: the error a person reads is not the place the password is shown.
    assert!(sheet.edit(&advanced, PASSWORD, TYPED));
    let mut broken = MemoryClipboard::failing(ClipError::Unavailable("no display".to_string()));
    let failed = panel
        .sheet_copy(&sheet, &mut broken)
        .expect_err("the clipboard refuses")
        .to_string();
    assert!(
        !failed.contains(TYPED) && !failed.contains(MARKER),
        "a failure message carries the password"
    );

    // And an empty field is refused with a sentence about the field.
    assert!(sheet.edit(&advanced, PASSWORD, ""));
    let empty = panel
        .sheet_copy(&sheet, &mut broken)
        .expect_err("an empty field has nothing to copy")
        .to_string();
    assert!(
        !empty.contains(MARKER) && !empty.contains(TYPED),
        "the empty field's refusal carries no password"
    );
}

/// The three buttons have **one** implementation: the panel's. A second copy of
/// the clipboard write, of the store's deletion or of the reveal's window would
/// live in the sheet's source, and this check reads it there.
#[test]
fn the_buttons_have_one_implementation_and_not_two() {
    let panel = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/host_details_dialog.rs"
    ))
    .expect("the panel's source is readable");
    let sheet =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/session_sheet.rs"))
            .expect("the sheet's source is readable");

    assert_eq!(
        panel.matches("set_text(").count(),
        1,
        "there is one clipboard write, in `HostPanel::put_on_clipboard`"
    );
    assert_eq!(
        panel.matches("store.delete(").count(),
        1,
        "there is one store deletion, in `HostPanel::forget`"
    );
    assert_eq!(
        panel.matches("revealed_until = Some(").count(),
        1,
        "there is one reveal, started in one place"
    );
    for second_copy in ["set_text(", "store.delete(", "SecretStore", "Instant::"] {
        assert!(
            !sheet.contains(second_copy),
            "the sheet's source carries `{second_copy}`, so a button has a second implementation"
        );
    }
}

// ---------------------------------------------------------------------------
// The transaction: OK, Cancel, Apply
// ---------------------------------------------------------------------------

/// An application with a local shell, the way the host-panel tests build one.
fn an_app() -> emuterra_ui::TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
}

/// The window with the host panel **and with it the session sheet** open for
/// `alias`.
///
/// [`TerminalApp::open_host_details`]: emuterra_ui::TerminalApp::open_host_details
fn sheet_app(fixture: &Fixture, alias: &str, clock: Arc<TestClock>) -> emuterra_ui::TerminalApp {
    let app = an_app();
    let mut app = app.with_host_source(fixture.source(clock));
    assert!(
        app.open_host_details(alias),
        "the host is in the config, so the panel — and the sheet — opens"
    );
    app
}

/// The single `[[bookmark]]` row of the fixture's file, as TOML.
///
/// The store **rewrites** the file, so the claims here are about the parsed
/// document and not about bytes — with one exception: *Cancel* writes
/// **nothing**, and for that claim the bytes are the proof.
fn the_bookmark(fixture: &Fixture) -> toml::Table {
    let doc: toml::Table = toml::from_str(
        &std::fs::read_to_string(fixture.bookmarks()).expect("the bookmark file is readable"),
    )
    .expect("the bookmark file is still TOML");
    let rows = doc
        .get("bookmark")
        .and_then(|rows| rows.as_array())
        .expect("the file's `[[bookmark]]` rows");
    assert_eq!(rows.len(), 1, "a write added no row and duplicated none",);
    rows[0].as_table().expect("the row is a table").clone()
}

/// The value of one key of a bookmark row, with a message that says the row.
fn value<'a>(row: &'a toml::Table, key: &str) -> &'a toml::Value {
    row.get(key)
        .unwrap_or_else(|| panic!("the row has `{key}`: {row:?}"))
}

/// The *Basic* and *Advanced* tabs' fields, as the tests edit them.
fn tabs(sheet: &SessionSheet, fixture: &Fixture) -> (Vec<SessionField>, Vec<SessionField>) {
    (
        sheet.fields(Tab::Basic, &fixture.settings),
        // The sign-in rows (the password among them) stand on Basic; the
        // second list is every editable row the tests reach.
        [
            sheet.fields(Tab::Basic, &fixture.settings),
            sheet.fields(Tab::Advanced, &fixture.settings),
        ]
        .concat(),
    )
}

/// Puts a **second** bookmark in the fixture's file, before the sheet opens —
/// the name a *taken*-alias refusal is about.
fn a_second_bookmark(fixture: &Fixture) {
    let store = BookmarkStore::with_settings(fixture.bookmarks(), fixture.settings_path.clone());
    store
        .upsert(Bookmark {
            name: "db-1".to_string(),
            hostname: "192.0.2.33".to_string(),
            ..Default::default()
        })
        .expect("the second bookmark is written");
}

/// *Cancel* writes **nothing**: pending values dropped, both files
/// byte-identical, the store untouched, nothing claimed about a write.
#[test]
fn cancel_writes_nothing_and_leaves_both_files_byte_identical() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, advanced) = tabs(sheet, &fixture);
        sheet.edit(&basic, HOSTNAME, "192.0.2.12");
        sheet.edit(&basic, USER, "release");
        sheet.edit(&advanced, PASSWORD, TYPED);
        sheet.set_password_confirm(TYPED);
    }
    let settings_before = std::fs::read(&fixture.settings_path).expect("the settings are readable");
    let bookmarks_before = std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable");

    assert!(
        app.session_sheet_cancel(),
        "there was a transaction to cancel"
    );
    assert_eq!(
        std::fs::read(&fixture.settings_path).expect("the settings are readable"),
        settings_before,
        "the settings file is byte-identical"
    );
    assert_eq!(
        std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable"),
        bookmarks_before,
        "the bookmark file is byte-identical"
    );
    let saved = fixture
        .store
        .get(&secret_key())
        .expect("the store answers")
        .map(|saved| saved.expose() == MARKER);
    assert!(
        saved == Some(true),
        "the saved password is still the saved one — a typed value was nowhere written"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    assert!(!sheet.has_pending(), "Cancel drops the pending values");
    assert!(!sheet.has_messages(), "and the rows' messages go with them");
    assert!(
        sheet.wrote().is_none(),
        "nothing was written, so nothing is claimed"
    );
}

/// **OK writes exactly the pending fields** — the bookmark file holds the two
/// edits and nothing else, and the settings file, whose writer the commit has
/// for no field today, is **byte-identical**.
#[test]
fn ok_writes_exactly_the_pending_fields_and_leaves_the_settings_file_alone() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, HOSTNAME, "192.0.2.12");
        sheet.edit(&basic, USER, "release");
    }
    let settings_before = std::fs::read(&fixture.settings_path).expect("the settings are readable");

    assert!(
        app.session_sheet_commit(),
        "the commit wrote the bookmark file"
    );
    let row = the_bookmark(&fixture);
    assert_eq!(
        value(&row, "name").as_str(),
        Some(BOOKMARKED),
        "the name is not an edit and is not touched"
    );
    assert_eq!(value(&row, "hostname").as_str(), Some("192.0.2.12"));
    assert_eq!(value(&row, "user").as_str(), Some("release"));
    assert_eq!(
        value(&row, "port").as_integer(),
        Some(2222),
        "a field that is not pending is written as it was"
    );
    let auth = row
        .get("auth")
        .and_then(|auth| auth.as_table())
        .expect("the row's auth table");
    assert_eq!(
        auth.get("mode").and_then(|mode| mode.as_str()),
        Some("ask"),
        "the auth that was not pending is written as it was"
    );
    assert_eq!(auth.get("remember").and_then(|r| r.as_bool()), Some(true));
    assert_eq!(
        value(&row, "legacy_algorithms").as_bool(),
        Some(true),
        "the switch that was not pending survives the write"
    );
    assert_eq!(
        value(&row, "identity_file").as_str(),
        Some("~/.ssh/id_ed25519"),
        "the identity that was not pending survives the write"
    );
    assert_eq!(
        value(&row, "syntax").as_str(),
        Some("cisco"),
        "the bookmark's passthrough syntax survives the write"
    );
    assert_eq!(
        std::fs::read(&fixture.settings_path).expect("the settings are readable"),
        settings_before,
        "the settings file is byte-identical: no pending field of this sheet is a settings key"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    assert!(!sheet.has_pending(), "OK leaves nothing pending");
}

/// **The write is one batch**: all three pending fields reach the bookmark file in **one** write of
/// it, and the value the judgement refuses in the middle does not stop the
/// ones before and after it.
#[test]
fn a_refused_value_in_the_middle_does_not_stop_the_fields_around_it() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, advanced) = tabs(sheet, &fixture);
        sheet.edit(&basic, HOSTNAME, "192.0.2.12");
        sheet.edit(&advanced, AUTH_MODE, "knife");
        sheet.edit(&basic, PORT, "2244");
    }
    assert!(
        app.session_sheet_commit(),
        "the batch wrote the bookmark file"
    );
    let row = the_bookmark(&fixture);
    assert_eq!(
        value(&row, "hostname").as_str(),
        Some("192.0.2.12"),
        "the field before the refusal was written"
    );
    assert_eq!(
        value(&row, "port").as_integer(),
        Some(2244),
        "so was the one after it"
    );
    let auth = row
        .get("auth")
        .and_then(|auth| auth.as_table())
        .expect("the auth");
    assert_eq!(
        auth.get("mode").and_then(|mode| mode.as_str()),
        Some("ask"),
        "the refused value is not written: the file still holds what it held"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    assert!(
        sheet.is_pending(AUTH_MODE),
        "a refused value keeps its pending value, so the person fixes it and commits again"
    );
    assert!(
        !sheet.is_pending(HOSTNAME) && !sheet.is_pending(PORT),
        "the written fields are no longer pending"
    );
}

/// **A refused value is refused at the row** with the **CLI's own sentence** —
/// the same judgement, `emuterra_session::check_value` — and the other fields
/// are still committed.
#[test]
fn a_refused_value_is_refused_at_the_row_with_the_clients_own_sentence() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (_, advanced) = tabs(sheet, &fixture);
        sheet.edit(&advanced, AUTH_MODE, "knife");
        sheet.edit(&advanced, IDENTITY_FILE, "~/.ssh/id_rsa_new");
    }
    assert!(
        app.session_sheet_commit(),
        "the commit wrote what the judgement did not refuse"
    );
    let cli = match emuterra_session::check_value("ssh.password_policy", "knife") {
        emuterra_session::ValueOutcome::Refused(why) => why.to_string(),
        other => panic!("the mode the judgement refuses: {other:?}"),
    };
    let sheet = app.session_sheet().expect("the sheet is open");
    let reason = sheet
        .message_of(AUTH_MODE)
        .map(|message| message.text(AUTH_MODE))
        .expect("the row says so");
    assert_eq!(
        reason, cli,
        "the sentence the row carries is the CLI's own, not a re-worded copy"
    );
    assert!(
        sheet.is_pending(AUTH_MODE),
        "the refused value keeps its pending value"
    );
    let after = app.session_sheet().map(|sheet| sheet.bookmark().cloned());
    let after = after.expect("the sheet is open").expect("the bookmark");
    assert_eq!(
        after.identity_file.as_deref(),
        Some("~/.ssh/id_rsa_new"),
        "the field that was not refused is still committed"
    );
}

/// The attributes go to the **bookmark file**, and the sheet says which it
/// wrote — `wrote`'s files and the sheet's own sentence.
#[test]
fn the_sheets_attributes_go_to_the_bookmark_file_and_the_sheet_says_which() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, HOSTNAME, "192.0.2.12");
    }
    assert!(app.session_sheet_commit());
    let sheet = app.session_sheet().expect("the sheet is open");
    let wrote = sheet.wrote().expect("the sheet says what it wrote");
    assert_eq!(wrote.files(), ["bookmarks.toml"]);
    assert_eq!(wrote.settings.len(), 0, "no settings key was written");
    assert!(
        !wrote.password,
        "no password was typed, so the store was written by nothing here"
    );
    let sentence = wrote.sentence();
    assert!(
        sentence.contains("bookmarks.toml"),
        "the sheet's own sentence names the file: {sentence}"
    );
}

/// A host with **no bookmark is refused at the rows**, and the commit writes
/// nothing. Kept here, in the transaction,
/// because the store's guard (a pending attribute of a config-only host is
/// written nowhere) stands behind `edit`'s refusal.
#[test]
fn a_host_with_no_bookmark_writes_nothing_for_its_attributes() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, CONFIG_ONLY, Arc::new(TestClock::new()));
    let bookmarks_before = std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable");
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        assert!(
            !sheet.edit(&basic, HOSTNAME, "192.0.2.99"),
            "the attribute row of a config-only host is read-only"
        );
        assert!(
            sheet.message_of(HOSTNAME).is_some(),
            "the refusal is visible at the row"
        );
    }
    assert!(
        !app.session_sheet_commit(),
        "there is no writer for a config-only host's attributes, so nothing was written"
    );
    assert_eq!(
        std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable"),
        bookmarks_before,
        "the bookmark file is byte-identical"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    assert!(sheet.wrote().is_none(), "nothing is claimed about a write");
    assert!(
        !sheet.is_pending(HOSTNAME),
        "the attribute row of a config-only host is read-only: the edit was refused \
         at the row, and nothing is pending"
    );
}

/// The typed password is committed **through the store** — the panel's one
/// writer — and the sheet says the host has a saved password again.
#[test]
fn the_typed_password_is_committed_through_the_store() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (_, advanced) = tabs(sheet, &fixture);
        sheet.edit(&advanced, PASSWORD, TYPED);
        sheet.set_password_confirm(TYPED);
    }
    assert!(app.session_sheet_commit(), "the commit wrote the store");
    let saved = app.session_sheet().map(|sheet| sheet.host().password_saved);
    assert!(saved == Some(true), "the sheet says the password is saved");
    let secret = app
        .session_sheet()
        .expect("the sheet is open")
        .wrote()
        .map(|wrote| wrote.password);
    assert_eq!(
        secret,
        Some(true),
        "the write's record says the store was written"
    );
    let stored = fixture
        .store
        .get(&secret_key())
        .expect("the store answers")
        .expect("the password is in the store now");
    assert!(
        stored.expose() == TYPED,
        "the store holds the typed password, not the marker"
    );
}

/// An **empty** typed password is refused at the row with the save form's own
/// sentence, and the store is untouched: a store cannot be asked to remember
/// nothing.
#[test]
fn an_empty_typed_password_is_refused_at_the_row_and_the_store_is_untouched() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (_, advanced) = tabs(sheet, &fixture);
        sheet.edit(&advanced, PASSWORD, "");
    }
    assert!(
        !app.session_sheet_commit(),
        "nothing was written; the empty value is not a password"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    let message = sheet.message_of(PASSWORD).expect("the row says so");
    match message {
        emuterra_ui::settings_page::RowMessage::Refused { reason } => assert_eq!(
            reason.as_str(),
            "A password may not be empty.",
            "the save form's own sentence, in its one home"
        ),
        other => panic!("a refusal, and not {other:?}"),
    }
    assert!(
        sheet.is_pending(PASSWORD),
        "the empty value keeps its pending value"
    );
    let stored = fixture
        .store
        .get(&secret_key())
        .expect("the store answers")
        .map(|saved| saved.expose() == MARKER);
    assert!(stored == Some(true), "the store was not written to");
}

/// **A taken alias refuses the whole write**: the rename and
/// the attributes are **one** bookmark in **one** locked edit of the store,
/// so a refusal leaves the file byte for byte what it was — the port edit is
/// not written "around" the refusal, and both rows keep their pending values.
#[test]
fn a_taken_alias_refuses_the_whole_write_and_leaves_the_file_byte_identical() {
    let fixture = Fixture::new();
    a_second_bookmark(&fixture);
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let bookmarks_before = std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable");
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, ALIAS, "db-1");
        sheet.edit(&basic, PORT, "2244");
    }
    assert!(
        !app.session_sheet_commit(),
        "nothing was written: the alias is taken, and the write is one bookmark"
    );
    assert_eq!(
        std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable"),
        bookmarks_before,
        "the file is byte-identical — the commit did not write the port around the refusal, \
         so it cannot be torn (the alias changed, the hostname did not)"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    let reason = sheet
        .message_of(ALIAS)
        .map(|message| message.text(ALIAS))
        .expect("the alias row says so");
    assert!(
        reason.contains("already a bookmark named `db-1`"),
        "the store's one refusal is the row's sentence: {reason}"
    );
    assert!(
        sheet.is_pending(ALIAS) && sheet.is_pending(PORT),
        "both pending values stay for the next OK"
    );
    assert!(
        sheet.wrote().is_none(),
        "nothing is claimed about a write that did not happen"
    );
}

/// **The typed password is written under the address the commit leads to**: the detail's effective values with the sheet's written
/// edits applied — not the panel's pre-commit snapshot. The next connection
/// mints the key from the files' truth, so the password has to be there.
#[test]
fn a_typed_password_is_written_under_the_address_the_commit_led_to() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, advanced) = tabs(sheet, &fixture);
        sheet.edit(&basic, HOSTNAME, "192.0.2.12");
        sheet.edit(&advanced, PASSWORD, TYPED);
        sheet.set_password_confirm(TYPED);
    }
    assert!(
        app.session_sheet_commit(),
        "the commit wrote the bookmark file and the store"
    );
    let new_key = SecretKey::ssh("192.0.2.12", 2222, "deploy");
    let stored = fixture
        .store
        .get(&new_key)
        .expect("the store answers")
        .expect("the password is in the store under the new address");
    assert!(
        stored.expose() == TYPED,
        "the password belongs to the address the file holds after the commit"
    );
    let old = fixture
        .store
        .get(&secret_key())
        .expect("the store answers")
        .map(|saved| saved.expose() == MARKER);
    assert!(
        old == Some(true),
        "the old key is untouched — and the typed value is not under it"
    );
}

/// **A rename on its own is a write**: the alias is in the file, so the sheet
/// must say so — the sentence names the file, the row loses its pending
/// value, and the commit answers **true**.
///
/// Before the fix the commit wrote the file and answered **false**: the sheet
/// said nothing, did not close and did not even ask for a redraw — a person
/// was left looking at a panel whose file had changed, and the panel said it
/// had written nothing.
#[test]
fn a_rename_on_its_own_is_a_write() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, ALIAS, "web-9");
    }

    assert!(
        app.session_sheet_commit(),
        "the commit wrote the bookmark file — a rename is a write"
    );

    let row = the_bookmark(&fixture);
    assert_eq!(
        value(&row, "name").as_str(),
        Some("web-9"),
        "the file holds the new name"
    );

    let sheet = app.session_sheet().expect("the sheet is open");
    assert!(!sheet.has_pending(), "the alias is not pending any more");
    let wrote = sheet.wrote().expect("the sheet says what it wrote");
    assert!(
        wrote.files().contains(&"bookmarks.toml"),
        "and it names the file it wrote: {:?}",
        wrote.files()
    );
    assert!(
        wrote.sentence().contains("bookmarks.toml"),
        "and the sentence names it too: {}",
        wrote.sentence()
    );
}

/// **The commit's guard is proven, not merely there**: a model with **no
/// bookmark** carries **no** edit, even when a caller hands it an editable
/// field.
///
/// The model's own `edit` refuses a read-only field, so this is the **second**
/// line of defence — and a defence nobody can reach is not a defence. The
/// test hands the model a field it would not have built itself, which is the
/// only way in: the sheet's fields are read-only for a host with no bookmark,
/// so the model would never take the edit.
#[test]
fn the_commit_plan_writes_no_edit_for_a_bookmark_less_model() {
    let fixture = Fixture::new();
    let host = emuterra_core::host_details::host_details(
        CONFIG_ONLY,
        &fixture.config(),
        &fixture.bookmarks(),
        fixture.store.as_ref(),
        None,
    )
    .expect("the host is in the config");
    let mut sheet = SessionSheet::new(host, None);
    // A field the model would not have built: **editable**, on a host that has
    // no bookmark to write it into.
    let fields = vec![SessionField {
        key: PORT,
        label: "Port".to_string(),
        value: "22".to_string(),
        kind: emuterra_ui::session_sheet::FieldKind::Text,
        secret: false,
        editable: true,
        choices: Vec::new(),
    }];
    assert!(
        sheet.edit(&fields, PORT, "2244"),
        "the edit was taken — the model does not know it is a host with no bookmark"
    );
    let plan = sheet.commit_plan();
    assert!(
        plan.edits.is_empty(),
        "the plan carries no edit for a host with no bookmark: {:?}",
        plan.edits
    );
}

/// **A password written under the new address, and the old one is said to be
/// still in the store**.
///
/// The key is the **file's** address after the commit, not a re-read that can
/// fail: a password written under the **old** address is a password nobody can
/// use. And the old secret is **not** deleted — another bookmark may use that
/// address — so the sheet **says** it is still there.
#[test]
fn the_password_is_written_under_the_new_address_and_the_old_one_is_named() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, advanced) = tabs(sheet, &fixture);
        sheet.edit(&basic, HOSTNAME, "192.0.2.12");
        sheet.edit(&advanced, PASSWORD, TYPED);
        sheet.set_password_confirm(TYPED);
    }
    assert!(
        app.session_sheet_commit(),
        "the commit wrote the bookmark file and the store"
    );

    // The **new** address holds the typed password…
    let new_key = SecretKey::ssh("192.0.2.12", 2222, "deploy");
    assert!(
        fixture
            .store
            .get(&new_key)
            .expect("the store answers")
            .is_some(),
        "the password is in the store under the new address"
    );
    // …and the **old** one is still there — the store does not take a
    // password away from a host that may still need it.
    assert!(
        fixture
            .store
            .get(&secret_key())
            .expect("the store answers")
            .is_some(),
        "the old secret is still in the store"
    );

    // And the sheet **says** so.
    let sheet = app.session_sheet().expect("the sheet is open");
    let sentence = sheet
        .wrote()
        .expect("the sheet says what it wrote")
        .sentence();
    assert!(
        sentence.contains("still in the store"),
        "the sentence names the old secret: {sentence}"
    );
}

/// **The panel's key is the address's**, and it follows the address the
/// window hands it.
///
/// The key is the **one** place the password's address is decided, and the
/// panel's **details** — a re-read of the files — do not decide it: a re-read
/// can fail, and a key minted from a re-read that failed is the **old**
/// address.
#[test]
fn the_panels_key_follows_the_address_it_is_given() {
    let fixture = Fixture::new();
    let source = fixture.source(Arc::new(TestClock::new()));
    let mut panel = emuterra_ui::host_details_dialog::HostPanel::open(BOOKMARKED, &source)
        .expect("the panel opens");
    assert_eq!(
        panel.key(),
        &SecretKey::ssh("192.0.2.11", 2222, "deploy"),
        "the panel opens on the host's own address"
    );
    panel.adopt_address("192.0.2.12", 2222, "deploy");
    assert_eq!(
        panel.key(),
        &SecretKey::ssh("192.0.2.12", 2222, "deploy"),
        "and the key follows the address it is given"
    );
}

/// **The panel's snapshot follows the commit** — the details the panel holds,
/// its alias and the key the store writes under are re-minted from the files'
/// truth, so the panel and the sheet cannot disagree about the host.
#[test]
fn the_panels_snapshot_follows_the_commit() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, ALIAS, "web-9");
        sheet.edit(&basic, HOSTNAME, "198.51.100.7");
    }
    assert!(app.session_sheet_commit(), "the commit wrote the file");

    let panel = app.host_panel().expect("the panel is open");
    assert_eq!(
        panel.alias(),
        "web-9",
        "the panel's alias is the files' one"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    assert_eq!(
        panel.details(),
        sheet.host(),
        "the panel and the sheet hold one truth about the host"
    );
    let panel_hostname = panel
        .details()
        .values
        .iter()
        .find(|value| value.name == HOSTNAME)
        .map(|value| value.value.clone())
        .expect("the panel's details carry the hostname");
    assert_eq!(
        panel_hostname, "198.51.100.7",
        "the panel's details are the post-commit effective values"
    );
}

/// **A read-only row refuses its edit at the row** and holds
/// no pending value — a row nobody may change is a row nobody changed, and
/// the refusal is visible, not a silent no-op. The Keys tab's link row, the
/// syntax of a host without a bookmark and a config-only host's attributes
/// are all refused here; the password row is the one editable field a
/// config-only host keeps, and it still takes a value.
#[test]
fn a_read_only_row_refuses_its_edit_at_the_row() {
    let fixture = Fixture::new();
    let read_only = "This row cannot be changed here.";

    // The Keys tab's link row is a place to go, not a value to write.
    let mut sheet = fixture.sheet(BOOKMARKED);
    let keys = sheet.fields(Tab::Keys, &fixture.settings);
    assert!(!keys.is_empty(), "the Keys tab has a row");
    let binding = keys[0].key;
    assert!(
        !sheet.edit(&keys, binding, "ctrl+d"),
        "the row is read-only"
    );
    assert!(
        !sheet.is_pending(binding),
        "a row nobody may change is a row nobody changed"
    );
    assert_eq!(
        sheet
            .message_of(binding)
            .map(|message| message.text(binding))
            .expect("the row says so"),
        read_only,
        "the refusal is visible at the row"
    );

    // A config-only host: the attributes are the bookmark's...
    let mut lab = fixture.sheet(CONFIG_ONLY);
    let (basic, advanced) = tabs(&lab, &fixture);
    assert!(
        !lab.edit(&basic, HOSTNAME, "192.0.2.99"),
        "the attribute row of a host without a bookmark is read-only"
    );
    assert!(!lab.is_pending(HOSTNAME), "and it is not pending");
    assert_eq!(
        lab.message_of(HOSTNAME)
            .map(|message| message.text(HOSTNAME))
            .expect("the row says so"),
        read_only,
        "the refusal is visible at the row"
    );

    // ...and so is the Terminal syntax, which is the bookmark's own.
    let terminal = lab.fields(Tab::Terminal, &fixture.settings);
    assert!(
        !field(&terminal, SYNTAX).editable,
        "no bookmark, no syntax edit"
    );
    assert!(
        !lab.edit(&terminal, SYNTAX, "sql"),
        "the read-only row refuses the edit"
    );
    assert!(!lab.is_pending(SYNTAX), "and it is not pending");

    // The password is the one editable field a config-only host keeps: the
    // credential store writes for every host.
    assert!(
        field(&advanced, PASSWORD).editable,
        "the password row is editable for a config-only host"
    );
    assert!(
        lab.edit(&advanced, PASSWORD, TYPED),
        "the editable row takes its value"
    );
    assert!(lab.is_pending(PASSWORD), "and it is pending");
}

// ---------------------------------------------------------------------------
// The sheet on the window.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::modal::{ModalButton, ModalRow};

/// A `Key` with only the code set, the way the keyboard tests build one.
fn sheet_key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// `Ctrl`+`Tab` — the sheet's own tab chord.
fn ctrl_tab() -> Key {
    Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// The indexes of the sheet's `Buttons` rows that carry `key` among their
/// buttons — the row a click on that word would answer at.
fn rows_with_button(app: &emuterra_ui::TerminalApp, key: &str) -> Vec<usize> {
    app.modal_rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            matches!(
                row,
                ModalRow::Buttons { buttons, .. }
                    if buttons.iter().any(|button| button.key == key)
            )
        })
        .map(|(i, _)| i)
        .collect()
}

/// The foot's index: the **last** row, the buttons row that carries *OK*,
/// *Cancel* and *Apply*.
fn foot_row(app: &emuterra_ui::TerminalApp) -> usize {
    let rows = app.modal_rows();
    let last = rows.len() - 1;
    let ModalRow::Buttons { buttons, .. } = &rows[last] else {
        panic!(
            "the sheet's last row is its foot, not {:#?}",
            rows[last].text()
        );
    };
    // The whole-session commands stand at the foot's left (*Save as preset…*); the
    // page's own foot is the rest.
    let keys: Vec<&str> = buttons
        .iter()
        .filter(|button| !button.foot_left)
        .map(|button| button.key.as_str())
        .collect();
    // A host that lives only in the ssh config has nothing to save: its primary
    // is Import and Save is not shown.
    assert!(
        keys == vec!["ok", "cancel"] || keys == vec!["import", "cancel"],
        "the foot is Save · Cancel (no Apply), or Import · Cancel for a config-only host — not {keys:?}"
    );
    last
}

/// Walks `Down` until the focus is on `row`, through the rows the walker skips.
fn walk_to(app: &mut emuterra_ui::TerminalApp, row: usize) {
    let mut guard = 0;
    while app.modal_focus() != row {
        assert!(
            guard < app.modal_rows().len() + 2,
            "the walk to {row} never landed: focus is at {}",
            app.modal_focus()
        );
        guard += 1;
        assert!(app.modal_press(sheet_key(KeyCode::Down)));
    }
}

/// **The window's modal is the sheet**: what is over the grid after
/// `open_host_details` carries the four tabs, the foot's *Save · Cancel*
/// and the panel's own actions — not the snapshot rows the old panel modal
/// drew. The two projections the other surfaces read — *Save as preset* and
/// the password's mask — are still in it, because they are rows other tests
/// and the sweeps walk.
#[test]
fn the_window_s_modal_is_the_sheet() {
    let fixture = Fixture::new();
    let app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));

    let joined = app.modal_lines().join("\n");
    // The four tabs, as a strip the reader can name.
    let titles: Vec<String> = Tab::ALL.iter().map(|tab| tab.title()).collect();
    assert!(
        joined.contains(&titles.join(" · ")),
        "the sheet says its tabs: {joined}"
    );
    // The foot, in the page's order.
    assert!(joined.contains("Save") && joined.contains("Cancel"));
    assert!(!joined.contains("Apply"), "the foot has no Apply: {joined}");
    assert!(
        !joined.contains("OK"),
        "the foot's verb is Save, never OK: {joined}"
    );
    // The panel's own actions are rows of the sheet, on every tab.
    assert!(joined.contains("Save as preset"), "{joined}");
    // What the sheet never says.
    assert!(!joined.contains(MARKER), "{joined}");
    assert!(
        !joined.contains(&emuterra_session::tr!(REDACTED)),
        "{joined}"
    );
    // The **English** wording of the marker, too: the sheet must not print it
    // in either language.
    assert!(!joined.contains(REDACTED_ENGLISH), "{joined}");
}

/// **The sheet's tabs and foot are the page's painters, not a second one**. The tabs are measured by the same `chrome::category_strip`
/// the Settings page opens its strip with — the same inputs answer the same
/// bands — and the foot's three buttons sit right-aligned in the order
/// **OK · Cancel · Apply**, each as wide as its own label. The tab's rows sit
/// in **one** etched group box, and every distance is a whole multiple of
/// `ui.spacing_unit`.
#[test]
fn the_sheet_s_tabs_and_foot_come_from_the_pages_own_painter() {
    use emuterra_ui::chrome::{layout, ChromeConfig, Measurer};

    let fixture = Fixture::new();
    let sheet = fixture.sheet(BOOKMARKED);
    let (basic, advanced, terminal, keys) = (
        sheet.fields(Tab::Basic, &fixture.settings),
        sheet.fields(Tab::Advanced, &fixture.settings),
        sheet.fields(Tab::Terminal, &fixture.settings),
        sheet.fields(Tab::Keys, &fixture.settings),
    );
    let titles: Vec<String> = Tab::ALL.iter().map(|tab| tab.title()).collect();
    let legends: Vec<String> = Tab::ALL.iter().map(|tab| tab.group_legend()).collect();
    let counts: Vec<usize> = vec![basic.len(), advanced.len(), terminal.len(), keys.len()];

    // The rows the window builds for the *Basic* tab, shaped as the recipe:
    // notice, strip, the tab's fields, the panel's actions row and the foot.
    // The painter identity is what is asked here; the *content* of these rows
    // is the other tests' business.
    let rows = vec![
        ModalRow::Text("The session's sheet.".to_string()),
        ModalRow::Tabs {
            labels: titles.clone(),
            selected: 0,
            legend: legends[0].clone(),
            counts: counts.clone(),
            pages: Vec::new(),
        },
        ModalRow::Input {
            key: ALIAS.to_string(),
            label: "Alias".to_string(),
            field: emuterra_ui::field::Field::with_text("web-1"),
        },
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("rotate", "Rotate key"),
                ModalButton::new("save-as-preset", "Save as preset…"),
                ModalButton::new("close", "Close"),
            ],
            selected: 2,
        },
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("ok", "OK"),
                ModalButton::new("cancel", "Cancel"),
                ModalButton::new("apply", "Apply"),
            ],
            selected: 0,
        },
    ];

    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);
    let l = layout((1024, 768), &cfg);
    let geo = emuterra_ui::chrome::sheet_layout(
        &l, &cfg, &m, BOOKMARKED, &rows, 0, None, &titles, &legends, &counts,
    );

    // **The tabs are the page's.** Feeding the same band, the same titles,
    // counts, selection and scroll to the page's own painter answers the same
    // bands — a sheet painter that laid the tabs out by hand could not have
    // produced these numbers twice.
    let title_strs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let direct = emuterra_ui::chrome::category_strip(
        geo.strip,
        &m,
        &cfg,
        &title_strs,
        &counts,
        0,
        geo.tabs.scroll,
        geo.tabs.crown,
    );
    for (drawn, direct) in geo.tabs.tabs.iter().zip(&direct.tabs) {
        assert_eq!(drawn.band, direct.band, "the strip's band is the page's");
        assert_eq!(drawn.active, direct.active, "and its raised state too");
    }
    assert_eq!(geo.tabs.scroll, direct.scroll, "the strip scrolls the same");
    assert_eq!(
        geo.tabs.overflow, direct.overflow,
        "and the arrows say the same"
    );
    assert!(
        geo.tabs.tabs[0].active && !geo.tabs.tabs[1].active,
        "the tab the sheet shows is the raised one"
    );

    // **The foot is the page's foot.** Right-aligned, in the order
    // OK · Cancel · Apply, each button's width its own label's.
    let [ok, cancel, apply] = geo.foot_buttons;
    let (ok, cancel, apply) = (
        ok.expect("the foot holds OK"),
        cancel.expect("the foot holds Cancel"),
        apply.expect("the foot holds Apply"),
    );
    assert!(
        ok.x < cancel.x && cancel.x < apply.x,
        "OK · Cancel · Apply left to right: {ok:?} {cancel:?} {apply:?}"
    );
    assert!(
        (apply.x + apply.w - (geo.foot.x + geo.foot.w)).abs() < 0.01,
        "the buttons are right-aligned to the foot's edge: {apply:?} in {:?}",
        geo.foot
    );

    // **One etched box** around the tab's rows: the field rows sit inside it
    // and the legend stands on its top edge, the way the page's boxes stand.
    let field_rows: Vec<f32> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row, ModalRow::Input { .. }))
        .map(|(i, _)| geo.rows[i].y)
        .collect();
    let opened = !field_rows.is_empty();
    for y in field_rows {
        assert!(
            y > geo.group.frame.y && y + m.line_height() < geo.group.frame.y + geo.group.frame.h,
            "the tab's rows sit in the one group box: {y} in {:?}",
            geo.group.frame
        );
    }
    assert!(opened, "the tab has rows to box");
    assert_eq!(
        geo.group.legend.y, geo.group.frame.y,
        "the legend stands on the box's top edge"
    );

    // **The grid**: every distance of the sheet is a whole multiple of
    // `ui.spacing_unit`, as the page's distances are.
    let unit = cfg.spacing_unit;
    let on_grid = |value: f32| (value / unit - (value / unit).round()).abs() * unit < 0.51;
    let spots: Vec<(&str, f32)> = vec![
        ("strip.x", geo.strip.x),
        ("group.x", geo.group.frame.x),
        ("group.w", geo.group.frame.w),
        ("foot.x", geo.foot.x),
        ("foot.w", geo.foot.w),
        ("ok.w", ok.w),
    ];
    for (name, value) in spots {
        assert!(on_grid(value), "{name} is off the spacing grid: {value}");
    }
}

/// **The password's mask is one mark per grapheme of the saved password**: a grapheme, not a byte and not a char — a password with an
/// accented name and a family name's sign in it counts each sign once. *Show*
/// reveals the value in the painter only, so `modal_lines` still says the mask
/// and nothing on the sheet moves for the reveal.
#[test]
fn the_password_mask_is_one_mark_per_grapheme() {
    let fixture = Fixture::new();
    fixture
        .store
        .set(&secret_key(), &Secret::new("e\u{301}\u{1f642}9"))
        .expect("the mixed-grapheme password is stored");
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));

    // The password's row is the **Basic** tab's — the tab the sheet opens on.
    assert_eq!(
        app.session_sheet().map(|sheet| sheet.tab()),
        Some(Tab::Basic),
        "the sheet opens on the tab that holds the password"
    );

    // `e\'`, the family sign and `9`: three graphemes, four chars.
    let joined = app.modal_lines().join("\n");
    assert_eq!(
        joined.matches('\u{2022}').count(),
        3,
        "one mark per grapheme, not per char: {joined}"
    );
    assert!(
        !joined.contains(&emuterra_session::tr!(REDACTED)),
        "the marker is not the mask"
    );
    // The **English** wording of the mask, too: it must not be printed in
    // either language.
    assert!(
        !joined.contains(REDACTED_ENGLISH),
        "the marker is not the mask"
    );

    // *Show* — the sheet's own button, reached with the keyboard — reveals
    // **in the painter**. The projection still says the mask, so nothing a
    // reader reads carries the value, and the sheet's rows are exactly the
    // rows there were.
    let show_row = rows_with_button(&app, "show");
    assert_eq!(
        show_row.len(),
        1,
        "the password's actions are one row of the Basic tab"
    );
    let rows_before = app.modal_rows().len();
    walk_to(&mut app, show_row[0]);
    assert!(
        app.modal_press(sheet_key(KeyCode::Enter)),
        "`Enter` on the row answers"
    );
    assert!(
        app.host_panel()
            .and_then(|panel| panel.revealed_secret())
            .is_some(),
        "the reveal happened on the panel's clock"
    );
    let revealed = app.modal_lines().join("\n");
    assert!(
        revealed.matches('\u{2022}').count() == 3,
        "the projection still says the mask: {revealed}"
    );
    assert_eq!(
        app.modal_rows().len(),
        rows_before,
        "nothing on the sheet grew or shrank for the reveal"
    );
}

/// **The Terminal tab's link is a link**: it names the place it goes, and
/// the row carries the **destination**.
///
/// The words are the place — *Settings › Terminal* — because a row that says
/// "Terminal settings" and then names another place is two sentences where
/// one link belongs. And the row is a **link** and not a line of text: a
/// `Text` row cannot take the focus, so it has no keyboard path and no
/// pointer target, and a word that looks like a link and cannot be followed
/// is a word that lies.
#[test]
fn the_terminal_tab_s_link_names_its_destination() {
    let fixture = Fixture::new();
    let app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));

    // The Terminal tab: the chord moves the sheet there.
    let mut app = app;
    // The chord is `Ctrl`+`Tab`: **two** presses from *Basic* reach
    // *Terminal* (Basic → Advanced → Terminal).
    app.press(Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    });
    app.press(Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    });
    assert_eq!(
        app.session_sheet().map(|sheet| sheet.tab()),
        Some(Tab::Terminal),
        "the chord moved the sheet to the Terminal tab"
    );

    let rows = app.modal_rows().to_vec();
    let link = rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Link { key, label } => Some((key.clone(), label.clone())),
            _ => None,
        })
        .expect("the Terminal tab has a link row");
    assert_eq!(
        link.0,
        emuterra_ui::session_sheet::SETTINGS_TERMINAL,
        "the row carries the destination, so the window knows where to go"
    );
    assert_eq!(
        link.1, "Settings › Terminal",
        "and the words are the place it names"
    );
    assert!(
        app.modal_lines().join("\n").contains("Settings › Terminal"),
        "the panel says it too"
    );
}

/// **`Enter` on the link follows it**: the sheet goes and the Settings page
/// opens on the **Terminal** category.
///
/// The link is a **destination**, and a destination a person cannot reach is
/// a sentence in the accent colour.
#[test]
fn enter_on_the_link_opens_the_settings_page_on_terminal() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    // The chord is `Ctrl`+`Tab`: **two** presses from *Basic* reach
    // *Terminal* (Basic → Advanced → Terminal).
    app.press(Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    });
    app.press(Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    });

    let link_row = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Link { .. }))
        .expect("the Terminal tab has a link row");
    walk_to(&mut app, link_row);
    assert!(
        app.modal_press(sheet_key(KeyCode::Enter)),
        "`Enter` answers"
    );

    assert!(
        app.session_sheet().is_none(),
        "the sheet went with the link: {:#?}",
        app.modal_lines()
    );
    assert!(app.settings_page_is_shown(), "the Settings page opened");
    assert_eq!(
        emuterra_session::sections::SECTIONS.get(app.settings_page().category),
        Some(&"Terminal"),
        "on the Terminal category, the place the link named"
    );
}

/// **A click on the link follows it too**: the pointer is a door, and a link
/// a person can only reach with the keyboard is half a link.
#[test]
fn a_click_on_the_link_follows_it() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    // The chord is `Ctrl`+`Tab`: **two** presses from *Basic* reach
    // *Terminal* (Basic → Advanced → Terminal).
    app.press(Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    });
    app.press(Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: true,
        alt: false,
    });

    let link_row = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Link { .. }))
        .expect("the Terminal tab has a link row");
    // The row's own band, the way the hit map draws it. The map is the
    // window's **own** — it is computed from the rows the window drew, so a
    // link that is not a target is a link nobody can click.
    app.refresh_hits((1200, 800));
    let band = app
        .hit_map()
        .modal_buttons
        .iter()
        .find_map(|spot| match spot.hit {
            emuterra_ui::chrome::Hit::ModalRow(row) if row == link_row => Some(spot.band),
            _ => None,
        })
        .expect("the link's row is a target: a link a person cannot click is half a link");
    // The lower edge of the row: in a form with groups the select above it has a
    // hit band 20 px lower than its row (reported, not this test's to fix), and
    // it shadows the link's top.
    app.click_at(band.x + 2.0, band.y + band.h - 2.0);

    assert!(
        app.session_sheet().is_none(),
        "the sheet went with the link: {:#?}",
        app.modal_lines()
    );
    assert!(app.settings_page_is_shown(), "the Settings page opened");
    assert_eq!(
        emuterra_session::sections::SECTIONS.get(app.settings_page().category),
        Some(&"Terminal"),
        "on the Terminal category, the place the link named"
    );
}

/// **The sheet's `OK` closes it and writes** (in window clothes):
/// the keyboard's `Enter` on the foot writes the pending value, the panel over
/// the grid goes, and the sheet's model goes with it.
#[test]
fn ok_closes_the_sheet_and_writes_the_pending_edit() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, PORT, "2244");
    }

    let foot = foot_row(&app);
    walk_to(&mut app, foot);
    assert!(
        app.modal_press(sheet_key(KeyCode::Enter)),
        "`Enter` answers"
    );
    assert!(
        app.modal_rows().is_empty(),
        "the sheet closed: {:#?}",
        app.modal_lines()
    );
    assert!(
        app.session_sheet().is_none(),
        "the sheet's model went with it"
    );
    assert_eq!(
        value(&the_bookmark(&fixture), "port").as_integer(),
        Some(2244),
        "the write happened"
    );
}

/// **The sheet's `Cancel` closes it and writes nothing** — both files
/// byte-identical and the store untouched.
#[test]
fn cancel_closes_the_sheet_and_writes_nothing() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (basic, _) = tabs(sheet, &fixture);
        sheet.edit(&basic, PORT, "2244");
    }
    let bookmarks_before = std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable");

    let foot = foot_row(&app);
    walk_to(&mut app, foot);
    // *Cancel* is the foot's second button: one `Right` from the default *OK*.
    assert!(app.modal_press(sheet_key(KeyCode::Right)));
    assert!(
        app.modal_press(sheet_key(KeyCode::Enter)),
        "`Enter` answers"
    );
    assert!(
        app.modal_rows().is_empty(),
        "the sheet closed: {:#?}",
        app.modal_lines()
    );
    assert_eq!(
        std::fs::read(fixture.bookmarks()).expect("the bookmarks are readable"),
        bookmarks_before,
        "the file is byte-identical"
    );
    assert!(
        app.session_sheet().is_none(),
        "the model went with the sheet"
    );
}

/// **A refused value keeps the sheet open when `OK` is answered** — a write
/// the judgement refuses does not close the panel, or the person would lose
/// the sheet that said what was wrong.
#[test]
fn a_refused_value_keeps_the_sheet_open_when_ok_is_pressed() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        // The **Advanced** tab's fields — the second of the pair: the auth
        // mode is the Advanced tab's row, and the Basic tab has no such key.
        let (_, advanced) = tabs(sheet, &fixture);
        sheet.edit(&advanced, AUTH_MODE, "knife");
    }

    let foot = foot_row(&app);
    walk_to(&mut app, foot);
    assert!(
        app.modal_press(sheet_key(KeyCode::Enter)),
        "`Enter` answers"
    );
    assert!(
        app.session_sheet().is_some(),
        "the sheet stayed open: {:#?}",
        app.modal_lines()
    );
    assert!(
        !app.modal_rows().is_empty(),
        "the panel over the grid is still the sheet"
    );
}

/// **A config-only host's attributes are rows, not fields** —
/// the *Basic* tab of a host without a bookmark draws no editable row at all,
/// and the sheet stays the sheet with its actions and foot.
#[test]
fn a_config_only_host_draws_read_only_rows() {
    let fixture = Fixture::new();
    let app = sheet_app(&fixture, CONFIG_ONLY, Arc::new(TestClock::new()));

    let rows = app.modal_rows();
    assert!(
        rows.iter().any(|row| matches!(row, ModalRow::Nav { .. })),
        "the sheet is the sheet: {:#?}",
        rows
    );
    assert!(
        rows.iter().any(|row| matches!(
            row,
            ModalRow::Buttons { buttons, .. }
                if buttons.iter().any(|button| button.key == "import")
        )),
        "the import action is offered: {:#?}",
        rows
    );
    // Import is the foot's primary and the body has no Import button; Save
    // is not shown.
    let last = rows.last().expect("a foot");
    let ModalRow::Buttons { buttons, .. } = last else {
        panic!("the foot");
    };
    let import = buttons
        .iter()
        .find(|b| b.key == "import")
        .expect("Import in the foot");
    assert_eq!(import.role, emuterra_ui::modal::ButtonRole::Primary);
    assert_eq!(import.label, "Import to edit");
    assert!(
        buttons.iter().all(|b| b.key != "ok"),
        "no Save: {buttons:?}"
    );
    assert_eq!(
        rows_with_button(&app, "import"),
        vec![rows.len() - 1],
        "no Import button in the body"
    );
    // Nothing is editable, so no input at all (no empty password
    // field), and no empty value: it says "Not set".
    assert!(
        rows.iter()
            .all(|row| !matches!(row, ModalRow::Input { key, .. } if key != "tags")),
        "the *Basic* tab of a host without a bookmark has no editable field: {:?}",
        rows.iter()
            .filter_map(|row| match row {
                ModalRow::Input { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    );
    assert!(
        rows.iter()
            .any(|row| matches!(row, ModalRow::Labelled { value, .. } if value == "Not set")),
        "an empty value says Not set"
    );
    assert!(
        rows.iter().all(|row| !matches!(row, ModalRow::Labelled { value, .. } if value == "true" || value == "false" || value.is_empty())),
        "values are words, not raw config"
    );
    // Choices read as the words the editable select shows (`always` is
    // *Always offer*, not the config's raw word), and a switch is Yes/No.
    assert!(
        rows.iter().any(|row| matches!(row, ModalRow::Labelled { label, value } if label == "Save password" && value == "Always save")),
        "the auth mode says what it offers: {:#?}",
        rows
    );
    assert!(
        rows.iter().any(|row| matches!(row, ModalRow::Labelled { label, value } if label == "Remember the password" && value == "Yes")),
        "a true switch says Yes: {:#?}",
        rows
    );
    assert!(
        rows.iter().all(|row| !matches!(row, ModalRow::Labelled { value, .. } if value == "always" || value == "ask" || value == "never")),
        "no raw auth mode word: {:#?}",
        rows
    );
    // The first section has its title, read-only as well.
    assert!(
        rows.iter()
            .any(|row| matches!(row, ModalRow::Group(title) if title == "Connection")),
        "the Connection section is titled: {:#?}",
        rows
    );
    // B7: nothing here is editable, so the first focus is the primary foot
    // button (Import to edit), not the key actions' Install button.
    let last = rows.len() - 1;
    assert_eq!(
        app.modal_focus(),
        last,
        "the focus starts on the foot's primary button"
    );
    let ModalRow::Buttons { buttons, selected } = &rows[last] else {
        panic!("the foot");
    };
    assert_eq!(buttons[*selected].key, "import");
    foot_row(&app);
}

/// **The editable form's titles and select labels**: the first
/// section is titled *Connection* and the auth mode's options carry the
/// catalogue's words, never the schema's raw values.
#[test]
fn the_editable_sheet_titles_its_first_section_and_labels_its_choices() {
    let fixture = Fixture::new();
    let app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let rows = app.modal_rows();
    assert!(
        matches!(&rows[0], ModalRow::Text(alias) if alias == BOOKMARKED),
        "the host's name leads: {:#?}",
        rows.first()
    );
    let connection = rows
        .iter()
        .position(|row| matches!(row, ModalRow::Group(title) if title == "Connection"))
        .expect("the first section has its title");
    let nav = rows
        .iter()
        .position(|row| matches!(row, ModalRow::Nav { .. }))
        .expect("the navigation list");
    assert!(
        connection > nav,
        "the section title stands in the body under the list: {:#?}",
        rows
    );
    let select = rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Select {
                key,
                label,
                options,
                ..
            } if key == AUTH_MODE => Some((label, options)),
            _ => None,
        })
        .expect("the auth mode is a select");
    assert_eq!(select.0, "Save password");
    let labels: Vec<&str> = select.1.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["Always save", "Ask each time", "Never save"],
        "the select's options are words, not the schema's raw values"
    );
    let labels: Vec<&str> = rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Select { key, label, .. } if key == "auth.mode" => Some(label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, vec!["Save password"]);
}

/// The destructive body action *Forget* stands 24 px off from
/// *Show* and *Copy*, the way every destructive action in a body does.
#[test]
fn forget_is_set_apart_from_the_password_actions() {
    let fixture = Fixture::new();
    let app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let actions = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { buttons, .. } if buttons.iter().any(|b| b.key == "forget") => {
                Some(buttons.clone())
            }
            _ => None,
        })
        .expect("the password's action row");
    let forget = actions.iter().find(|b| b.key == "forget").expect("Forget");
    assert!(forget.separated, "Forget is separated from Copy");
    assert_eq!(forget.role, emuterra_ui::modal::ButtonRole::Danger);
    assert!(
        actions.iter().any(|b| b.key == "copy"),
        "Forget is not alone: {actions:?}"
    );
}

#[test]
fn details_tag_chips_filter_and_the_remove_target_deletes_one_tag() {
    let fixture = Fixture::new();
    let bookmarks = std::fs::read_to_string(fixture.bookmarks()).expect("fixture bookmarks read");
    std::fs::write(
        fixture.bookmarks(),
        bookmarks.replace("tags = []", "tags = [\"prod\", \"eu\"]"),
    )
    .expect("fixture tags written");
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    app.refresh_hits((1200, 1400));
    let filter = app
        .hit_map()
        .modal_buttons
        .iter()
        .find(|spot| {
            spot.hit
                == emuterra_ui::chrome::Hit::ModalTagFilter(
                    app.modal_rows()
                        .iter()
                        .position(|row| matches!(row, ModalRow::Tags { .. }))
                        .unwrap(),
                    0,
                )
        })
        .expect("the first details tag has a filter target")
        .band;
    assert_eq!(
        app.click_at(filter.x + filter.w * 0.25, filter.y + filter.h * 0.5),
        emuterra_ui::chrome::Hit::ModalTagFilter(
            app.modal_rows()
                .iter()
                .position(|row| matches!(row, ModalRow::Tags { .. }))
                .unwrap(),
            0,
        )
    );
    assert_eq!(app.filter_field().value(), "tag:prod");

    app.refresh_hits((1200, 1400));
    let remove = app
        .hit_map()
        .modal_buttons
        .iter()
        .find(|spot| {
            spot.hit
                == emuterra_ui::chrome::Hit::ModalTagRemove(
                    app.modal_rows()
                        .iter()
                        .position(|row| matches!(row, ModalRow::Tags { .. }))
                        .unwrap(),
                    1,
                )
        })
        .expect("the second details tag has a remove target")
        .band;
    app.click_at(remove.x + remove.w * 0.5, remove.y + remove.h * 0.5);
    assert!(
        matches!(app.modal_rows().iter().find(|row| matches!(row, ModalRow::Tags { .. })),
        Some(ModalRow::Tags { tags, .. }) if tags == &["prod"])
    );
}

/// **The host details keep a count and nothing else** — the mask the sheet
/// draws is the saved password's **grapheme count**, and the accessor that
/// answers for it carries no value.
#[test]
fn the_mask_asks_the_panel_for_a_count_and_gets_no_value() {
    let fixture = Fixture::new();
    fixture
        .store
        .set(&secret_key(), &Secret::new("ab🙂99"))
        .expect("the accessory password is stored");
    let clock = Arc::new(TestClock::new());
    let panel = fixture.panel(clock);
    assert_eq!(
        panel.password_graphemes(),
        5,
        "a, b, the family sign and two nines"
    );
}

/// **The pin of the file-transfer protocol** : the Advanced tab
/// has a select over `sftp.mode`'s three values, it starts at the setting, and
/// a commit writes the bookmark's own `sftp_mode` key.
#[test]
fn the_advanced_tab_pins_the_sftp_mode() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let (_basic, advanced) = tabs(sheet, &fixture);
        let fields = sheet.fields(Tab::Advanced, &fixture.settings);
        let mode = field(&fields, SFTP_MODE);
        assert_eq!(mode.kind, FieldKind::Combo);
        assert_eq!(mode.value, "auto", "the setting's default");
        assert_eq!(mode.choices, vec!["auto", "sftp", "scp"]);
        sheet.edit(&advanced, SFTP_MODE, "scp");
    }
    assert!(app.session_sheet_commit(), "the bookmark file was written");
    let row = the_bookmark(&fixture);
    assert_eq!(value(&row, "sftp_mode").as_str(), Some("scp"));
}

/// **A click on an item of the navigation list shows that section**: the list is
/// one `Nav` row, its items are the hit map's `ModalListItem` targets, and the
/// sheet follows the item the pointer chose, in any order. A click on some other
/// list's item is not the sheet's.
#[test]
fn a_click_on_a_nav_item_shows_that_section() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let tabs = Tab::ALL;
    assert_eq!(app.session_sheet_tab(), Some(tabs[0].title()));
    let nav = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Nav { .. }))
        .expect("the sheet has a navigation list");

    // The list's items are targets of the hit map: one per section.
    app.refresh_hits((1200, 1400));
    let targets = app
        .hit_map()
        .modal_buttons
        .iter()
        .filter(|spot| {
            matches!(spot.hit, emuterra_ui::chrome::Hit::ModalListItem { row, .. } if row == nav)
        })
        .count();
    assert_eq!(targets, tabs.len(), "one target per section");

    for index in [4, 1, 0, 3] {
        assert!(app.sheet_nav_click(nav, index), "the sheet's list answers");
        assert_eq!(app.session_sheet_tab(), Some(tabs[index].title()));
        assert!(
            matches!(&app.modal_rows()[nav], ModalRow::Nav { selected, .. } if *selected == index),
            "the list marks the section the sheet shows"
        );
    }
    assert!(
        !app.sheet_nav_click(nav + 1, 0),
        "a row that is not the list is not the sheet's"
    );
}

/// **Ctrl+PageUp / Ctrl+PageDown move the sheet's part**: the Windows
/// dialog chord — the keyboard's second door to the same cycle the arrows
/// and `Ctrl+Tab` use, wrapping at the ends. The open sheet owns the chord;
/// the bare `PageUp`/`PageDown` still belong to the panel's rows.
#[test]
fn ctrl_page_keys_move_the_sheet_part_and_wrap() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let tabs = Tab::ALL;
    let chord = |code| Key {
        code,
        shift: false,
        ctrl: true,
        alt: false,
    };
    assert_eq!(app.session_sheet_tab(), Some(tabs[0].title()));

    // Forward one part, and back.
    app.press(chord(KeyCode::PageDown));
    assert_eq!(app.session_sheet_tab(), Some(tabs[1].title()));
    app.press(chord(KeyCode::PageUp));
    assert_eq!(app.session_sheet_tab(), Some(tabs[0].title()));

    // The cycle wraps at both ends, the sheet's own rule.
    app.press(chord(KeyCode::PageUp));
    assert_eq!(app.session_sheet_tab(), Some(tabs[tabs.len() - 1].title()));
    app.press(chord(KeyCode::PageDown));
    assert_eq!(app.session_sheet_tab(), Some(tabs[0].title()));

    // The bare keys are still the panel's: they scroll the rows, not the part.
    app.press(sheet_key(KeyCode::PageDown));
    assert_eq!(
        app.session_sheet_tab(),
        Some(tabs[0].title()),
        "bare PageDown scrolls the panel, it does not move the part"
    );
}

/// The Keys tab's **group heading** says the shortcuts are everybody's.
///
/// Keyboard shortcuts are **not** per host — the table is the program's one —
/// so the tab's box says so, and the one row in it is a place to go.
#[test]
fn the_keys_tab_s_group_heading_says_the_shortcuts_are_every_hosts() {
    assert_eq!(
        Tab::Keys.group_legend(),
        "Shortcuts for every host",
        "the heading says the shortcuts are not this host's"
    );
}

/// **The Keys tab's one link is followed to the Keybindings panel**.
///
/// The shortcuts are edited in the **Keybindings** panel, so the link is a
/// door: following it closes the sheet and opens that panel.
#[test]
fn the_keys_tab_s_link_opens_the_keybindings_panel() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));

    // The sheet opens on the **Basic** tab; the chord moves it to **Keys**.
    for _ in 0..3 {
        app.press(ctrl_tab());
    }
    assert_eq!(
        app.session_sheet_tab().as_deref(),
        Some("Keys"),
        "the Keys tab is the one shown"
    );

    // The tab's **one** row: the link, and its destination is the panel.
    let link = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Link { key, .. } if key == KEYBINDINGS))
        .expect("the Keys tab's one link row");
    assert_eq!(
        app.modal_rows()
            .iter()
            .filter(|row| matches!(row, ModalRow::Link { .. }))
            .count(),
        1,
        "the tab holds one link and no copy of the table"
    );

    walk_to(&mut app, link);
    assert!(
        app.modal_press(sheet_key(KeyCode::Enter)),
        "Enter follows the link"
    );

    assert!(
        app.session_sheet().is_none(),
        "the sheet went with the link, the way it goes for the Settings link"
    );
    assert!(app.keybindings_is_open(), "the Keybindings panel is open");
}

/// **The navigation list stays in one row, and marks the section shown**: a
/// section change rebuilds the rows below the list and never moves the list, so
/// the pointer is not under a different item after a click. (The window's size is
/// the panel kind's, not the section's: the old rule that every tab draws the
/// largest tab's size is the window's minimum size now.)
#[test]
fn the_navigation_list_keeps_its_row_and_marks_the_shown_section() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let mut places = Vec::new();
    for index in 0..Tab::ALL.len() {
        let nav = app
            .modal_rows()
            .iter()
            .position(|row| matches!(row, ModalRow::Nav { .. }));
        let selected = match nav.map(|row| &app.modal_rows()[row]) {
            Some(ModalRow::Nav { selected, items }) => {
                assert_eq!(items.len(), Tab::ALL.len());
                Some(*selected)
            }
            _ => None,
        };
        places.push((nav, selected));
        assert_eq!(selected, Some(index), "the list marks the shown section");
        app.press(Key {
            code: KeyCode::Tab,
            shift: false,
            ctrl: true,
            alt: false,
        });
    }
    assert!(
        places.windows(2).all(|pair| pair[0].0 == pair[1].0),
        "the list is in the same row on every section: {places:?}"
    );
}

/// **Syntax highlighting is chosen, never typed**, and the key file has its
/// **Browse…** — both rows the New session form has too.
#[test]
fn the_syntax_is_a_select_and_the_key_file_has_browse() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let rows = app.modal_rows().to_vec();
    let key = rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == IDENTITY_FILE))
        .expect("Basic holds the key file");
    assert!(
        matches!(&rows[key + 1], ModalRow::Buttons { buttons, .. }
            if buttons.len() == 3 && buttons[0].key == "browse"),
        "Browse… leads the key file's one action row: {:?}",
        rows[key + 1]
    );
    for _ in 0..2 {
        app.press(Key {
            code: KeyCode::Tab,
            shift: false,
            ctrl: true,
            alt: false,
        });
    }
    assert!(
        app.modal_rows().iter().any(|row| matches!(row,
            ModalRow::Select { key, options, .. }
                if key == "syntax" && options.iter().any(|o| o.value == "standard"))),
        "the Terminal tab's syntax is a drop-down list"
    );
}

/// **The bookmark's host-key override**: the Advanced tab has a *Host key
/// checking* select that starts at *inherit*, names the SSH config's own
/// word on that choice, and a commit writes the bookmark's
/// `strict_host_key_checking` — and *inherit* takes the key out again. The
/// re-derived host details follow at once (no restart).
#[test]
fn the_advanced_tab_overrides_the_host_key_checking() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        assert_eq!(
            sheet.host().inherited_host_key_checking.as_deref(),
            Some("ask"),
            "the config names no policy, so it is ssh's own `ask`"
        );
        let (_basic, advanced) = tabs(sheet, &fixture);
        let row = field(&advanced, STRICT_HOST_KEY_CHECKING);
        assert_eq!(row.kind, FieldKind::Combo);
        assert_eq!(row.value, "inherit", "no override yet");
        assert_eq!(
            row.choices,
            vec!["inherit", "ask", "accept-new", "yes", "no"]
        );
        sheet.edit(&advanced, STRICT_HOST_KEY_CHECKING, "no");
    }
    assert!(app.session_sheet_commit(), "the bookmark file was written");
    let row = the_bookmark(&fixture);
    assert_eq!(value(&row, "strict_host_key_checking").as_str(), Some("no"));
    {
        let sheet = app.session_sheet_mut().expect("the sheet stays open");
        let effective = sheet
            .host()
            .values
            .iter()
            .find(|v| v.name == "host key checking")
            .expect("the host key row");
        assert_eq!(effective.value, "no", "the details follow the write");
        assert_eq!(
            effective.source,
            emuterra_session::hosts::Source::Bookmark,
            "and say the value is the bookmark's"
        );
        assert_eq!(
            sheet.host().inherited_host_key_checking.as_deref(),
            Some("ask"),
            "the config's own word is still what inherit means"
        );
        let (_basic, advanced) = tabs(sheet, &fixture);
        assert_eq!(field(&advanced, STRICT_HOST_KEY_CHECKING).value, "no");
        sheet.edit(&advanced, STRICT_HOST_KEY_CHECKING, "inherit");
    }
    assert!(app.session_sheet_commit(), "the bookmark file was written");
    let row = the_bookmark(&fixture);
    assert!(
        !row.contains_key("strict_host_key_checking"),
        "inherit removes the override: {row:?}"
    );
}

/// A word the select does not offer is refused at its row, with the word.
#[test]
fn an_unknown_host_key_word_is_refused_at_the_row() {
    let fixture = Fixture::new();
    let mut sheet = fixture.sheet(BOOKMARKED);
    let advanced = sheet.fields(Tab::Advanced, &fixture.settings);
    sheet.edit(&advanced, STRICT_HOST_KEY_CHECKING, "sometimes");
    let plan = sheet.commit_plan();
    assert!(plan.edits.is_empty(), "nothing is written");
    assert!(
        plan.messages
            .iter()
            .any(|(key, _)| *key == STRICT_HOST_KEY_CHECKING),
        "{:?}",
        plan.messages
    );
}

/// The note is the Note section's one multi-line row, bound to `Bookmark.note`:
/// the value is the note itself (line breaks included, no escapes), it round-trips
/// unchanged through the field, and an edit is written to the bookmark file.
#[test]
fn the_note_row_is_multiline_round_trips_and_is_written_to_the_bookmark() {
    use emuterra_ui::session_sheet::NOTE;
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let note = sheet.fields(Tab::Note, &fixture.settings);
        assert_eq!(
            note.len(),
            1,
            "the Note section is the note and nothing else"
        );
        let row = field(&note, NOTE);
        assert_eq!(row.kind, FieldKind::Multiline);
        assert!(row.editable);
        assert_eq!(row.value, "", "the saved note is empty");
        // A backslash typed by hand stays a backslash: nothing is an escape.
        assert!(sheet.edit(&note, NOTE, "ticket 4821\nC:\\new\nrenew in March"));
    }
    assert!(app.session_sheet_commit());
    assert_eq!(
        value(&the_bookmark(&fixture), "note").as_str(),
        Some("ticket 4821\nC:\\new\nrenew in March")
    );
}

/// A note saved by the single-line form of 398c73147 is a real multi-line note in
/// the file, and the field shows it as written; a `\r\n` in the file reads as
/// `\n`.
#[test]
fn a_saved_multiline_note_is_shown_unchanged_and_a_second_save_keeps_it() {
    use emuterra_ui::session_sheet::NOTE;
    let fixture = Fixture::new();
    let saved = "owner: ops\nC:\\new\nrenew in March";
    let text = std::fs::read_to_string(fixture.bookmarks()).expect("the bookmarks are read");
    let text = text.replace(
        "note = \"\"",
        &format!(
            "note = {}",
            toml::Value::String(saved.replace('\n', "\r\n")),
        ),
    );
    std::fs::write(fixture.bookmarks(), text).expect("the bookmarks are written");
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    {
        let sheet = app.session_sheet_mut().expect("the sheet is open");
        let note = sheet.fields(Tab::Note, &fixture.settings);
        assert_eq!(
            field(&note, NOTE).value,
            saved,
            "shown as written, LF breaks"
        );
        // Saving the same text is no change.
        assert!(!sheet.edit(&note, NOTE, saved) || sheet.pending().is_empty());
        let basic = sheet.fields(Tab::Basic, &fixture.settings);
        assert!(sheet.edit(&basic, USER, "ops"));
    }
    assert!(app.session_sheet_commit());
    assert_eq!(
        value(&the_bookmark(&fixture), "note").as_str(),
        Some(saved.replace('\n', "\r\n").as_str()),
        "another row's save leaves the stored note as it was"
    );
}

/// A host without a bookmark has no note to show or write.
#[test]
fn a_host_with_no_bookmark_has_no_note_row() {
    let fixture = Fixture::new();
    let host = fixture.details("lab");
    let fields = fields_for(
        Tab::Note,
        &host,
        None,
        &fixture.settings,
        emuterra_ui::session_sheet::StartupMacro::None,
    );
    assert!(fields.is_empty());
}

/// **The sheet's panel is an editor layout**: an Editor, a navigation list in place
/// of the tab strip, titled sections, the legacy algorithms in an expander whose
/// header says the current value, and a foot of *Save · Cancel · Apply* — a verb,
/// never *OK* — with the answers' keys unchanged.
#[test]
fn the_sheet_panel_is_the_editor_layout_with_nav_sections_and_a_save_foot() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let rows = app.modal_rows().to_vec();
    assert!(rows
        .iter()
        .any(|r| matches!(r, ModalRow::Nav { items, selected }
        if items.len() == 5 && *selected == 0)));
    assert!(!rows.iter().any(|r| matches!(r, ModalRow::Tabs { .. })));
    let groups: Vec<_> = rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Group(title) => Some(title.as_str()),
            _ => None,
        })
        .collect();
    // A group of one control (the tags) takes no title of its own.
    assert_eq!(groups, ["Connection", "Sign-in"]);
    match rows.last() {
        Some(ModalRow::Buttons { buttons, .. }) => {
            let seen: Vec<_> = buttons
                .iter()
                .filter(|b| !b.foot_left)
                .map(|b| (b.key.as_str(), b.label.as_str()))
                .collect();
            assert_eq!(seen, [("ok", "Save"), ("cancel", "Cancel")]);
        }
        other => panic!("the foot is the last row: {other:?}"),
    }
    assert!(
        app.sheet_nav_click(
            rows.iter()
                .position(|r| matches!(r, ModalRow::Nav { .. }))
                .unwrap(),
            1
        ),
        "Advanced"
    );
    let advanced = app.modal_rows().to_vec();
    let expander = advanced
        .iter()
        .find_map(|r| match r {
            ModalRow::Expander {
                title,
                summary,
                open,
                ..
            } => Some((title.as_str(), summary.as_str(), *open)),
            _ => None,
        })
        .expect("the legacy algorithms are an expander");
    assert_eq!(
        expander,
        ("Legacy algorithms", "On", false),
        "the fixture host has them on; the header says so"
    );
}

/// **A host with no bookmark says so in an info bar** and has no Note field.
#[test]
fn a_config_only_host_has_an_info_bar_and_an_empty_note_section() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, CONFIG_ONLY, Arc::new(TestClock::new()));
    assert!(app
        .modal_rows()
        .iter()
        .any(|r| matches!(r, ModalRow::InfoBar { .. })));
    let nav = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Nav { .. }))
        .unwrap();
    assert!(app.sheet_nav_click(nav, 4));
    assert!(
        app.modal_rows()
            .iter()
            .all(|r| !matches!(r, ModalRow::Input { .. })),
        "no note field without a bookmark"
    );
}

/// **The sheet in a dialog window**: its kind is Editor (760×560 minimum), the
/// sections that fit the minimum paint with no scroll and every hit target lies
/// inside the client; the two longer sections have a natural size above it (the
/// panel scrolls there until the navigation list moves to a side rail).
#[test]
fn the_sheet_in_a_dialog_window_has_every_target_inside_its_client() {
    use emuterra_ui::chrome::{self, Band, ChromeConfig, DialogFacts, HitMap, Measurer};
    use emuterra_ui::modal::{Modal, ModalPurpose, PanelKind};
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);
    let nav = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Nav { .. }))
        .unwrap();
    for index in 0..Tab::ALL.len() {
        app.sheet_nav_click(nav, index);
        let modal = Modal::new(app.modal_title(), app.modal_rows().to_vec())
            .with_purpose(ModalPurpose::Host);
        assert_eq!(modal.kind(), PanelKind::Editor);
        let facts = DialogFacts {
            modal: &modal,
            icon: emuterra_ui::icons::IconId("info"),
            scroll: 0.0,
            help_visible: true,
            kind: PanelKind::Editor,
            title: &modal.title,
        };
        let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts);
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let mut hits = HitMap::blank(0.0, client);
        chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
        assert!(!hits.modal_buttons.is_empty());
        for spot in &hits.modal_buttons {
            assert!(
                spot.band.x >= -0.5
                    && spot.band.y >= -0.5
                    && spot.band.x + spot.band.w <= w + 0.5
                    && spot.band.y + spot.band.h <= h + 0.5,
                "section {index}: {:?} {:?} outside {w}x{h}",
                spot.hit,
                spot.band
            );
        }
        if index >= 2 {
            assert_eq!((w, h), (760.0, 560.0), "section {index} fits the minimum");
        }
    }
}

/// **The legacy-algorithms switch lives inside its expander**: closed, the panel
/// holds the header only (its summary says On or Off); opened, the switch is the
/// row right under the header, turning it is a pending change, and the summary
/// follows the switch.
#[test]
fn the_legacy_switch_is_inside_its_expander_and_the_summary_follows_it() {
    use emuterra_ui::session_sheet::LEGACY_ALGORITHMS;
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let nav = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Nav { .. }))
        .unwrap();
    assert!(app.sheet_nav_click(nav, 1));
    let is_switch =
        |r: &ModalRow| matches!(r, ModalRow::Choice { key, .. } if key == LEGACY_ALGORITHMS);
    assert!(
        !app.modal_rows().iter().any(is_switch),
        "closed, the expander shows no switch and no duplicate checkbox"
    );
    let header = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Expander { .. }))
        .expect("the expander");
    walk_to(&mut app, header);
    assert!(app.modal_press(sheet_key(KeyCode::Char(' '))));
    assert!(
        is_switch(&app.modal_rows()[header + 1]),
        "opened, the switch is the row under the header: {:?}",
        app.modal_rows()[header + 1]
    );
    assert_eq!(
        app.modal_rows().iter().filter(|r| is_switch(r)).count(),
        1,
        "one switch"
    );
    walk_to(&mut app, header + 1);
    assert!(app.modal_press(sheet_key(KeyCode::Char(' '))));
    assert!(
        app.session_sheet().unwrap().is_pending(LEGACY_ALGORITHMS),
        "turning it is a pending change"
    );
    assert!(
        matches!(&app.modal_rows()[header], ModalRow::Expander { summary, .. } if summary == "Off"),
        "the header says the new value: {:?}",
        app.modal_rows()[header]
    );
}

/// **Basic keeps the password's neighbours together**: *Remember the password*
/// stands directly under the password, the password's actions follow it, and
/// *Save as preset…* is a button at the foot's left, not a row of the body.
#[test]
fn remember_stands_under_the_password_and_the_preset_is_in_the_foot() {
    use emuterra_ui::session_sheet::AUTH_REMEMBER;
    let fixture = Fixture::new();
    let app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let rows = app.modal_rows();
    let password = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == PASSWORD))
        .expect("the password row");
    assert!(
        matches!(&rows[password + 1], ModalRow::Choice { key, .. } if key == AUTH_REMEMBER),
        "Remember the password is directly under the password: {:?}",
        rows[password + 1]
    );
    assert!(
        matches!(&rows[password + 2], ModalRow::Buttons { buttons, .. }
            if buttons.iter().any(|b| b.key == "show")),
        "the password's actions follow: {:?}",
        rows[password + 2]
    );
    let body = &rows[..rows.len() - 1];
    assert!(
        !body
            .iter()
            .any(|r| matches!(r, ModalRow::Buttons { buttons, .. }
            if buttons.iter().any(|b| b.key == "save-as-preset"))),
        "the preset is not a body row"
    );
    match rows.last() {
        Some(ModalRow::Buttons { buttons, .. }) => assert!(
            buttons
                .iter()
                .any(|b| b.key == "save-as-preset" && b.foot_left),
            "the preset stands at the foot's left: {buttons:?}"
        ),
        other => panic!("the foot: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The password is a field of the sheet: typing replaces the stored password, a
// confirm row appears under it, Save checks the two.
// ---------------------------------------------------------------------------

fn type_text(app: &mut emuterra_ui::TerminalApp, text: &str) {
    for c in text.chars() {
        assert!(app.modal_press(sheet_key(KeyCode::Char(c))), "typing {c}");
    }
}

fn row_of(app: &emuterra_ui::TerminalApp, wanted: &str) -> Option<usize> {
    app.modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == wanted))
}

fn stored_password(fixture: &Fixture) -> String {
    fixture
        .store
        .get(&secret_key())
        .expect("the store answers")
        .expect("a password is stored")
        .expose()
        .to_string()
}

fn press_save(app: &mut emuterra_ui::TerminalApp) {
    let foot = foot_row(app);
    walk_to(app, foot);
    assert!(app.modal_press(sheet_key(KeyCode::Enter)), "Enter answers");
}

#[test]
fn editing_the_password_shows_a_confirm_row_and_a_mismatch_refuses_save() {
    use emuterra_ui::session_sheet::PASSWORD_CONFIRM;
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    assert!(
        row_of(&app, PASSWORD_CONFIRM).is_none(),
        "no confirm row while the password is untouched"
    );
    let password = row_of(&app, PASSWORD).expect("the password is a field");
    walk_to(&mut app, password);
    type_text(&mut app, "new-secret");
    assert_eq!(
        row_of(&app, PASSWORD_CONFIRM),
        Some(password + 1),
        "the confirm row stands directly under the password"
    );
    let pending = app
        .session_sheet()
        .and_then(|sheet| sheet.pending_password())
        .expect("a typed password is pending");
    assert_eq!(pending.expose(), "new-secret", "typing replaced the mask");
    // The confirm row holds a different text: Save is refused, nothing is written.
    walk_to(&mut app, password + 1);
    type_text(&mut app, "other");
    press_save(&mut app);
    assert_eq!(
        stored_password(&fixture),
        MARKER,
        "a mismatch writes nothing"
    );
    assert!(app.modal_is_open(), "the sheet stays open");
    let said = app.modal_lines().join("\n");
    assert!(
        said.contains(&emuterra_session::tr!(
            "host-details-dialog.passwords-differ"
        )),
        "the mismatch is said under the confirm row: {said}"
    );
}

#[test]
fn a_matching_confirmation_writes_the_new_password_and_an_untouched_field_writes_nothing() {
    use emuterra_ui::session_sheet::PASSWORD_CONFIRM;
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    // Untouched: Save writes nothing (the store keeps the marker).
    assert!(!app.session_sheet_commit(), "nothing is pending");
    assert_eq!(stored_password(&fixture), MARKER);
    // Typed and confirmed.
    let password = row_of(&app, PASSWORD).expect("the password is a field");
    walk_to(&mut app, password);
    type_text(&mut app, "new-secret");
    let confirm = row_of(&app, PASSWORD_CONFIRM).expect("the confirm row");
    walk_to(&mut app, confirm);
    type_text(&mut app, "new-secret");
    assert!(app.session_sheet_commit(), "the match is written");
    assert_eq!(stored_password(&fixture), "new-secret");
}

/// The **Keys** tab is one link, and it now says in one
/// line what the tab is — so the page is not an empty-looking link.
#[test]
fn the_keys_tab_explains_itself_above_its_link() {
    let fixture = Fixture::new();
    let mut app = sheet_app(&fixture, BOOKMARKED, Arc::new(TestClock::new()));
    let nav = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Nav { .. }))
        .expect("the navigation list");
    let keys = Tab::ALL
        .iter()
        .position(|t| *t == Tab::Keys)
        .expect("the Keys tab");
    assert!(app.sheet_nav_click(nav, keys), "the Keys section opens");
    let rows = app.modal_rows();
    let link = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Link { .. }))
        .expect("the Keys tab's link");
    // The sheet's own first line is the host's alias; the explanation is the
    // **last** line of text above the link.
    let explanation = rows[..link].iter().rev().find_map(|r| match r {
        ModalRow::Text(text) => Some(text.clone()),
        _ => None,
    });
    let explanation = explanation.expect("a line above the link says what the tab is");
    assert!(
        explanation.ends_with('.'),
        "the explanation is a sentence: {explanation}"
    );
}

/// A `.pub` path in the *Key file* row: the private sibling is kept and the
/// row says so; a `.pub` with no sibling is refused at the row and writes
/// no edit.
#[test]
fn a_pub_key_file_becomes_its_private_sibling_or_is_refused() {
    let fixture = Fixture::new();
    let mut sheet = fixture.sheet(BOOKMARKED);
    let basic = sheet.fields(Tab::Basic, &fixture.settings);
    let dir = tempfile::tempdir().expect("a temp dir");
    let private = dir.path().join("id_demo");
    let public = dir.path().join("id_demo.pub");
    std::fs::write(&private, "throwaway").expect("the private file");
    std::fs::write(&public, "throwaway").expect("the public file");

    sheet.edit(&basic, "identity_file", public.to_str().expect("utf-8"));
    assert_eq!(
        sheet.value_of(&basic, "identity_file"),
        private.to_str(),
        "the private sibling is what the row holds"
    );
    assert_eq!(sheet.identity_hint(), Some("id_demo"));
    assert!(sheet.message_of("identity_file").is_none());

    std::fs::remove_file(&private).expect("remove the private file");
    sheet.edit(&basic, "identity_file", public.to_str().expect("utf-8"));
    assert!(sheet.identity_hint().is_none());
    assert!(
        sheet.message_of("identity_file").is_some(),
        "a public key alone is an error at the row"
    );
    let plan = sheet.commit_plan();
    assert!(
        plan.edits.iter().all(|e| e.key != "identity_file"),
        "no edit is written for a public key"
    );
    assert!(plan.messages.iter().any(|(key, _)| *key == "identity_file"));
}
