//! The **sealed startup macro** in the window.
//!
//! ## What is being claimed
//!
//! 1. `the_startup_macro_runs_after_authentication` — a bookmark that carries
//!    a **sealed** macro plays it into its pane **after** the session has
//!    opened, and the bytes the macro types reach the pane.
//! 2. the write side, in the host's **Startup macro** row:
//!    `the_startup_macro_row_writes_a_sealed_blob_the_connect_can_open` — the
//!    row holds a **name**, the bookmark gets the **sealed blob**, and the
//!    connect's own opener reads it back;
//!    `the_startup_macro_row_clears_with_none_and_refuses_a_name_that_is_not_there`
//!    — *None* clears it, and a name with no macro behind it is refused **at its
//!    row** while the rest of the same commit still writes;
//!    `a_startup_macro_this_machine_cannot_open_is_redacted_and_not_editable` —
//!    a blob the store cannot open is its own state, read-only, so a press of OK
//!    cannot wipe a macro the person was never shown.
//! 3. `a_locked_store_skips_the_startup_macro_and_says_why` — a credential
//!    store that cannot be read means the macro **does not run**, and the
//!    status strip says why.
//!
//! ## What is **not** claimed here
//!
//! The seal itself — that a blob does not open with a wrong key and holds no
//! step in the clear — is proved in
//! `crates/emuterra-core/tests/macro_seal.rs`, where the AEAD and the key
//! live. This file is about the **window**: the order (the macro runs after
//! the session authenticates), the write (a chosen name becomes that blob), and
//! the honesty (a macro that cannot run, or cannot be read, says so).

use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::macro_seal;
use emuterra_secrets::{MemoryStore, Secret, SecretError, SecretKey, SecretStore};
use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::macros::{Macro, Step};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::host_details_dialog::{HostSource, SystemClock};

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The **marker** the macro types — a word that is not on any screen before.
const MARKER: &str = "startup-marker";

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local pane.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// A store that **cannot be read** — the vault is locked.
struct LockedStore;

impl SecretStore for LockedStore {
    fn get(&self, _key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn set(&self, _key: &SecretKey, _secret: &Secret) -> Result<(), SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn delete(&self, _key: &SecretKey) -> Result<(), SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
        Err(SecretError::Backend("the vault is locked".to_string()))
    }
    fn service(&self) -> &str {
        ""
    }
    fn display_name(&self) -> &str {
        "the locked vault"
    }
}

/// The **bookmarks file** with a bookmark of that name carrying a sealed macro.
///
/// The file is a **temporary** one: a test that wrote into the developer's own
/// bookmarks would be a test that changes the world.
fn a_bookmarks_file(dir: &std::path::Path, name: &str, blob: &str) -> std::path::PathBuf {
    let store = BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"));
    store
        .upsert(Bookmark {
            name: name.to_string(),
            hostname: "web-1.example".to_string(),
            port: 22,
            user: "root".to_string(),
            startup_macro: Some(blob.to_string()),
            ..Bookmark::default()
        })
        .expect("the bookmark is written");
    dir.join("bookmarks.toml")
}

/// The host source the window is handed — the paths and the **store**.
fn a_host_source(
    dir: &std::path::Path,
    bookmarks: std::path::PathBuf,
    store: Arc<dyn SecretStore>,
) -> HostSource {
    HostSource {
        ssh_config: dir.join("ssh_config"),
        bookmarks,
        settings_path: Some(dir.join("settings.toml")),
        store,
        agent: None,
        reveal_s: 0,
        clipboard_clear_s: 0,
        clock: Arc::new(SystemClock::new()),
    }
}

// ---------------------------------------------------------------------------
// 1. the macro runs
// ---------------------------------------------------------------------------

#[test]
fn the_startup_macro_runs_after_authentication() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let secrets = MemoryStore::new();
    let blob = macro_seal::seal(
        &Macro::with_steps(
            "deploy",
            vec![Step::Keys(format!("echo {MARKER}\r").into_bytes())],
        ),
        &secrets,
    )
    .expect("the macro is sealed");
    let bookmarks = a_bookmarks_file(dir.path(), "web-1", &blob);

    let mut app =
        an_app().with_host_source(a_host_source(dir.path(), bookmarks, Arc::new(secrets)));

    // **Before** the session opens there is no macro: a pane is a session, and
    // a session that has not answered is not a pane.
    assert!(
        app.startup_macro().is_none(),
        "a startup macro was playing before any session opened"
    );

    // The session opens: the pane is added, and the session has
    // authenticated.
    let mut session =
        emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    crate::shell_ready::wait_for_shell_ready("the local startup-macro shell", || {
        let _ = session.pump();
        let grid = session.terminal().grid();
        (0..grid.rows()).any(|row| !grid.row_text(row).trim().is_empty())
    });
    app.add_pane(session, "web-1".to_string());
    assert!(
        app.startup_macro().is_some(),
        "the sealed startup macro was not opened: {}",
        app.note()
    );

    // The macro plays: its bytes go into the pane, and the shell answers.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !app.pane_contains(1, MARKER) {
        app.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        app.pane_contains(1, MARKER),
        "the startup macro's bytes never reached the pane: {}",
        app.note()
    );
}

// ---------------------------------------------------------------------------
// 2. the **write** side: the host's own *Startup macro* row
// ---------------------------------------------------------------------------

/// The machine has a macro directory with the named macro in it.
fn a_macro_dir(dir: &std::path::Path, names: &[&str]) -> std::path::PathBuf {
    let macros = dir.join("macros");
    let store = emuterra_session::macros::MacroStore::new(macros.clone());
    for name in names {
        store
            .save(&Macro::with_steps(
                *name,
                vec![Step::Keys(format!("echo {MARKER}\r").into_bytes())],
            ))
            .expect("the macro is written");
    }
    macros
}

/// The window's *Startup macro* row **writes a sealed blob**, and the connect's
/// own opener reads it back.
///
/// The row holds the **name**, the file holds the **blob**, and the window is the
/// only place that can move a name into a blob — the macro directory and the
/// installation key are both handed to it, and the sheet holds neither.
///
/// The proof is the seal, in both directions: a bookmark whose steps sit in the
/// clear would be a macro that types a password into a terminal, stored where any
/// backup copies it.
#[test]
fn the_startup_macro_row_writes_a_sealed_blob_the_connect_can_open() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let secrets = Arc::new(MemoryStore::new());
    let macros = a_macro_dir(dir.path(), &["greeting"]);
    let bookmarks = {
        let store = BookmarkStore::with_settings(
            dir.path().join("bookmarks.toml"),
            dir.path().join("settings.toml"),
        );
        store
            .upsert(Bookmark {
                name: "web-1".to_string(),
                hostname: "web-1.example".to_string(),
                port: 22,
                user: "root".to_string(),
                ..Bookmark::default()
            })
            .expect("the bookmark is written");
        dir.path().join("bookmarks.toml")
    };
    let mut app = an_app()
        .with_host_source(a_host_source(
            dir.path(),
            bookmarks.clone(),
            Arc::clone(&secrets) as Arc<dyn SecretStore>,
        ))
        .with_macro_dir(macros);
    assert!(app.open_host_details("web-1"), "the sheet opens");
    assert!(app.session_sheet().is_some(), "and it is the sheet");

    // The row is on the **Advanced** tab, and it holds no name yet.
    {
        let sheet = app.session_sheet_mut().expect("the sheet");
        sheet.select(emuterra_ui::session_sheet::Tab::Advanced);
        let fields = sheet.current_fields(&emuterra_session::Settings::default());
        let row = fields
            .iter()
            .find(|f| f.key == emuterra_ui::session_sheet::STARTUP_MACRO)
            .expect("the Advanced tab has the startup macro row");
        assert_eq!(row.value, "", "a host with no blob shows no name");
        assert!(row.editable, "and the row may be set");
        assert!(
            sheet.edit(
                &fields,
                emuterra_ui::session_sheet::STARTUP_MACRO,
                "greeting"
            ),
            "the name is accepted"
        );
    }
    assert!(
        app.session_sheet_commit(),
        "the commit wrote something: {}",
        app.note()
    );

    // The file holds a **sealed blob** — and not the steps.
    let saved = BookmarkStore::with_settings(bookmarks.clone(), dir.path().join("settings.toml"))
        .load()
        .expect("the bookmarks read");
    let blob = saved
        .iter()
        .find(|b| b.name == "web-1")
        .and_then(|b| b.startup_macro.clone())
        .expect("the bookmark carries the startup macro now");
    assert!(
        !blob.contains(MARKER),
        "the macro's bytes are in the clear in the bookmarks file: {blob}"
    );

    // And the connect's own opener reads it back as the macro it was.
    let opened = macro_seal::open(&blob, secrets.as_ref()).expect("the blob opens");
    assert_eq!(opened.name, "greeting");
    assert_eq!(opened.steps.len(), 1);

    // The row now **shows the name** it wrote, read out of the blob the store
    // answered with — not from the pending value the sheet had.
    let sheet = app.session_sheet().expect("the sheet is still open");
    assert_eq!(
        sheet.startup_macro(),
        &emuterra_ui::session_sheet::StartupMacro::Named("greeting".to_string()),
        "the row reads back what the file holds"
    );
}

/// **None** clears the field, and a name with no macro behind it is refused **at
/// its own row** while the rest of the commit still writes.
///
/// The two halves are the same rule from the sheet: a value the window cannot
/// honour is one row's refusal, said at that row, and never a silent write of
/// nothing — and never the loss of the other rows the person also changed.
#[test]
fn the_startup_macro_row_clears_with_none_and_refuses_a_name_that_is_not_there() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let secrets = Arc::new(MemoryStore::new());
    let macros = a_macro_dir(dir.path(), &["greeting"]);
    // A bookmark that ALREADY has a sealed macro, so *None* has something to clear.
    let seal_store = macro_seal::seal(
        &Macro::with_steps("greeting", vec![Step::Keys(b"echo hi\r".to_vec())]),
        secrets.as_ref(),
    )
    .expect("the macro is sealed");
    let bookmarks = a_bookmarks_file(dir.path(), "web-1", &seal_store);
    let mut app = an_app()
        .with_host_source(a_host_source(
            dir.path(),
            bookmarks.clone(),
            Arc::clone(&secrets) as Arc<dyn SecretStore>,
        ))
        .with_macro_dir(macros);
    assert!(app.open_host_details("web-1"));

    // 1. *None* clears the field.
    {
        let sheet = app.session_sheet_mut().expect("the sheet");
        sheet.select(emuterra_ui::session_sheet::Tab::Advanced);
        let fields = sheet.current_fields(&emuterra_session::Settings::default());
        assert_eq!(
            fields
                .iter()
                .find(|f| f.key == emuterra_ui::session_sheet::STARTUP_MACRO)
                .expect("the row")
                .value,
            "greeting",
            "the row shows the name inside the blob it has"
        );
        assert!(sheet.edit(&fields, emuterra_ui::session_sheet::STARTUP_MACRO, ""));
    }
    assert!(app.session_sheet_commit(), "the clear wrote");
    let saved = BookmarkStore::with_settings(bookmarks.clone(), dir.path().join("settings.toml"))
        .load()
        .expect("the bookmarks read");
    assert_eq!(
        saved
            .iter()
            .find(|b| b.name == "web-1")
            .and_then(|b| b.startup_macro.clone()),
        None,
        "*None* took the blob out of the bookmark"
    );

    // 2. a name with no macro behind it is refused at the row, and the other row
    //    of the same commit still lands.
    {
        let sheet = app.session_sheet_mut().expect("the sheet");
        sheet.select(emuterra_ui::session_sheet::Tab::Advanced);
        let fields = sheet.current_fields(&emuterra_session::Settings::default());
        assert!(sheet.edit(
            &fields,
            emuterra_ui::session_sheet::STARTUP_MACRO,
            "no-such-macro"
        ));
        // The other row of the same commit is on the **Basic** tab — `edit` only
        // takes keys of the tab that is showing, which is the sheet's own rule.
        sheet.select(emuterra_ui::session_sheet::Tab::Basic);
        let basic = sheet.current_fields(&emuterra_session::Settings::default());
        assert!(
            sheet.edit(&basic, emuterra_ui::session_sheet::USER, "deploy"),
            "the other row is editable"
        );
    }
    assert!(app.session_sheet_commit(), "the commit wrote the other row");
    let saved = BookmarkStore::with_settings(bookmarks, dir.path().join("settings.toml"))
        .load()
        .expect("the bookmarks read");
    let after = saved
        .iter()
        .find(|b| b.name == "web-1")
        .expect("the bookmark");
    assert_eq!(
        after.user, "deploy",
        "the row the window could honour wrote"
    );
    assert_eq!(
        after.startup_macro, None,
        "a name with no macro behind it wrote no blob"
    );
    let sheet = app.session_sheet().expect("the sheet is open");
    let message = sheet
        .message_of(emuterra_ui::session_sheet::STARTUP_MACRO)
        .expect("the refused row says why at itself");
    assert!(
        matches!(
            message,
            emuterra_ui::settings_page::RowMessage::Refused { .. }
        ),
        "the row's message is a refusal: {message:?}"
    );
}

/// A blob this machine **cannot open** is not *None*, and its row cannot be
/// edited.
///
/// The state exists for one reason: a row that read *None* for a macro it could
/// not see would let a person press **OK** — for any reason at all — and wipe a
/// startup macro they never chose to remove. So the row shows the redaction, and
/// `editable` is false in this state (a control that looks
/// editable and is not is a control that lies).
#[test]
fn a_startup_macro_this_machine_cannot_open_is_redacted_and_not_editable() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let secrets = MemoryStore::new();
    let blob = macro_seal::seal(
        &Macro::with_steps("greeting", vec![Step::Keys(b"echo hi\r".to_vec())]),
        &secrets,
    )
    .expect("the macro is sealed");
    let bookmarks = a_bookmarks_file(dir.path(), "web-1", &blob);
    // The window is handed a store that cannot be read at all: the vault is locked.
    let mut app = an_app().with_host_source(a_host_source(
        dir.path(),
        bookmarks,
        Arc::new(LockedStore) as Arc<dyn SecretStore>,
    ));
    assert!(app.open_host_details("web-1"));
    let sheet = app.session_sheet_mut().expect("the sheet");
    assert_eq!(
        sheet.startup_macro(),
        &emuterra_ui::session_sheet::StartupMacro::Sealed,
        "a blob that will not open is its own state, not *None*"
    );
    sheet.select(emuterra_ui::session_sheet::Tab::Advanced);
    let fields = sheet.current_fields(&emuterra_session::Settings::default());
    let row = fields
        .iter()
        .find(|f| f.key == emuterra_ui::session_sheet::STARTUP_MACRO)
        .expect("the row");
    assert!(
        !row.editable,
        "the row is read-only while it cannot be read"
    );
    assert_ne!(row.value, "", "and it does not claim there is no macro");
    assert!(
        !sheet.edit(
            &fields,
            emuterra_ui::session_sheet::STARTUP_MACRO,
            "greeting"
        ),
        "an edit of a read-only row is refused, so OK cannot wipe the macro"
    );
}

// ---------------------------------------------------------------------------
// 3. the locked store **at the connect**
// ---------------------------------------------------------------------------
#[test]
fn a_locked_store_skips_the_startup_macro_and_says_why() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // The blob is sealed under a key of **another** store — the locked one
    // cannot read it, and that is the whole point of the claim.
    let sealed = MemoryStore::new();
    let blob = macro_seal::seal(
        &Macro::with_steps(
            "deploy",
            vec![Step::Keys(format!("echo {MARKER}\r").into_bytes())],
        ),
        &sealed,
    )
    .expect("the macro is sealed");
    let bookmarks = a_bookmarks_file(dir.path(), "web-1", &blob);

    let mut app =
        an_app().with_host_source(a_host_source(dir.path(), bookmarks, Arc::new(LockedStore)));

    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    app.add_pane(session, "web-1".to_string());

    assert!(
        app.startup_macro().is_none(),
        "a macro was played with a store that could not be read"
    );
    let note = app.note();
    assert!(
        note.contains("the startup macro did not run"),
        "the strip does not say that the macro did not run: {note}"
    );
    assert!(
        note.contains("locked"),
        "the strip does not say why: {note}"
    );
    assert!(
        !app.pane_contains(1, MARKER),
        "the macro ran even though the store could not be read"
    );
}
