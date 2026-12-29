//! **The SFTP side tab is a browser**.
//!
//! ## The defect these tests exist for
//!
//! The pane had a **middle-click** path and no **left-click** handler at all,
//! and no right-click menu. A left click on a row fell past it (and could reach
//! the terminal behind the sidebar), and a right click pasted into the shell,
//! because the terminal's default right click is *paste*. The tab had been
//! built as a listing and never wired to the operations that already existed
//! one tab over.
//!
//! ## What is pinned here
//!
//! * a left click **selects** a row and gives the browser the keyboard; a
//!   double click opens a folder; `Enter`/`Backspace`/`Ctrl+A` work, and the
//!   keyboard never leaks to the shell;
//! * a right click on a row and on the empty space opens the browser's menu and
//!   **does not paste**;
//! * every menu row does what its label says — with the pane's own worker and
//!   the operations the Files tab already had, not a second mover.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_core::sftp::{
    DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles, RemoteListing, SftpFault,
};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, SideTab};
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::context_menu::{ContextAction, Rows};
use emuterra_ui::file_dialog::{FilePicker, Pick, PickHandle, PickRequest, PickerError};
use emuterra_ui::sftp_pane::{open_choice, OpenChoice, SftpSettings};
use emuterra_ui::transport::Transport;
use emuterra_ui::urls::{FileOpener, SharedFileOpener};

// ── the picker's script ─────────────────────────────────────────────────────

/// A **scripted** picker: it answers what the test says and asks nobody.
///
/// The operating system's own dialog is the real one; this one is the test's,
/// so a test can press *Download…* without a display server and without a
/// person answering a dialog.
struct ScriptedPicker {
    /// The answer the next ask gets.
    answer: Mutex<Result<Pick, PickerError>>,
    /// What it was asked.
    asked: Mutex<Vec<PickRequest>>,
}

impl ScriptedPicker {
    fn new(answer: Result<Pick, PickerError>) -> ScriptedPicker {
        ScriptedPicker {
            answer: Mutex::new(answer),
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl FilePicker for ScriptedPicker {
    fn pick_save(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().expect("the asked list").push(request);
        let answer = self.answer.lock().expect("the answer").clone();
        emuterra_ui::file_dialog::on_worker(move || answer)
    }

    fn pick_open(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().expect("the asked list").push(request);
        let answer = self.answer.lock().expect("the answer").clone();
        emuterra_ui::file_dialog::on_worker(move || answer)
    }
}

// ── the server's script ─────────────────────────────────────────────────────

/// What the scripted lister was asked for, shared with the test.
type Asked = Arc<Mutex<Vec<String>>>;

struct Scripted {
    listings: Vec<(String, Vec<RemoteEntry>)>,
    asked: Asked,
    operations: Arc<Mutex<Vec<String>>>,
}

impl Scripted {
    fn new(asked: Asked, operations: Arc<Mutex<Vec<String>>>) -> Scripted {
        Scripted {
            listings: Vec::new(),
            asked,
            operations,
        }
    }

    fn with(mut self, path: &str, entries: Vec<RemoteEntry>) -> Scripted {
        self.listings.push((path.to_string(), entries));
        self
    }
}

impl DirectoryLister for Scripted {
    fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault> {
        self.asked
            .lock()
            .expect("the asked list")
            .push(path.to_string());
        // A folder the script does not have **and that is called so** is the
        // server's "no such file" (the typed-path refusal's fixture).
        if path.contains("nope") {
            return Err(SftpFault::Refused("no such file".to_string()));
        }
        for (scripted, entries) in &self.listings {
            if scripted == path {
                return Ok(RemoteListing {
                    entries: entries.clone(),
                    truncated: false,
                });
            }
        }
        Ok(RemoteListing {
            entries: Vec::new(),
            truncated: false,
        })
    }
}

impl RemoteFiles for Scripted {
    fn mkdir(&mut self, path: &str) -> Result<(), SftpFault> {
        self.operations
            .lock()
            .expect("the operations")
            .push(format!("mkdir {path}"));
        Ok(())
    }

    fn rename(&mut self, old: &str, new: &str) -> Result<(), SftpFault> {
        self.operations
            .lock()
            .expect("the operations")
            .push(format!("rename {old} {new}"));
        Ok(())
    }

    fn remove(&mut self, path: &str, is_directory: bool) -> Result<(), SftpFault> {
        self.operations
            .lock()
            .expect("the operations")
            .push(format!("remove {path} {is_directory}"));
        Ok(())
    }

    fn set_permissions(&mut self, path: &str, permissions: u32) -> Result<(), SftpFault> {
        self.operations
            .lock()
            .expect("the operations")
            .push(format!("chmod {path} {permissions:o}"));
        Ok(())
    }

    fn copy_file(
        &mut self,
        src: &str,
        dst: &str,
    ) -> Result<emuterra_core::sftp::CopyWay, SftpFault> {
        self.operations
            .lock()
            .expect("the operations")
            .push(format!("copy {src} {dst}"));
        Ok(emuterra_core::sftp::CopyWay::OnServer)
    }

    fn stat(&mut self, path: &str) -> Result<RemoteEntry, SftpFault> {
        self.operations
            .lock()
            .expect("the operations")
            .push(format!("stat {path}"));
        Ok(file(path.rsplit('/').next().unwrap_or("entry"), 12))
    }
}

fn file(name: &str, size: u64) -> RemoteEntry {
    RemoteEntry {
        name: name.to_string(),
        kind: RemoteEntryKind::File,
        size,
        modified: Some(1_700_000_000),
        uid: Some(1000),
        gid: Some(1000),
        permissions: Some(0o100_644),
        target: None,
    }
}

fn dir(name: &str) -> RemoteEntry {
    RemoteEntry {
        kind: RemoteEntryKind::Directory,
        ..file(name, 0)
    }
}

// ── the window ──────────────────────────────────────────────────────────────

const SIZE: (u32, u32) = (1400, 900);

struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

struct ClipboardInAnArc(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for ClipboardInAnArc {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").is_available()
    }
}

/// The files the window's **opener** was asked to open.
type Opened = Arc<Mutex<Vec<std::path::PathBuf>>>;

/// A `FileOpener` that launches nothing and records the path.
struct RecordingOpener(Opened);

impl FileOpener for RecordingOpener {
    fn open_file(&self, path: &std::path::Path) -> Result<(), String> {
        self.0
            .lock()
            .expect("the opener's lock")
            .push(path.to_path_buf());
        Ok(())
    }
}

struct Fixture {
    app: TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    clipboard: Arc<Mutex<MemoryClipboard>>,
    asked: Asked,
    operations: Arc<Mutex<Vec<String>>>,
    opened: Opened,
    /// The **scripted picker** the download and the upload ask.
    picker: Arc<ScriptedPicker>,
    /// The directory the picker's answer lives in.
    ///
    /// The **underscore** is the point: the directory is here to be **kept
    /// alive** — the file in it is the answer the picker gives — and nothing
    /// reads it.
    _chosen_dir: tempfile::TempDir,
    /// The file the picker's answer names.
    chosen: std::path::PathBuf,
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn ctrl(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// A folder of the test's own for the local pane to start in: a window has no
/// home folder unless the program hands it one.
fn local_start() -> String {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("a temporary folder"))
        .path()
        .to_string_lossy()
        .into_owned()
}

impl Fixture {
    /// The window with the browser open on `/srv/log`.
    fn new() -> Fixture {
        let mut settings = emuterra_session::Settings::default();
        // These tests are about the queue: the confirmation form has its own tests.
        settings
            .set("sftp.confirm_transfer", "false")
            .expect("a schema key");
        settings
            .set("sftp.local_start_dir", &local_start())
            .expect("a schema key");
        let written = Arc::new(Mutex::new(Vec::new()));
        let session = SessionFrom(Recorder {
            written: written.clone(),
        });
        let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
        let opened: Opened = Arc::new(Mutex::new(Vec::new()));
        let app = session.into_app(
            &settings,
            clipboard.clone(),
            Arc::new(RecordingOpener(opened.clone())),
        );
        let asked = Arc::new(Mutex::new(Vec::new()));
        let operations = Arc::new(Mutex::new(Vec::new()));
        // The picker answers **where the person chose**: the test's own
        // directory, and the file the test names.
        let chosen_dir = tempfile::tempdir().expect("a directory");
        let chosen = chosen_dir.path().join("chosen.txt");
        std::fs::write(&chosen, b"x").expect("the chosen file");
        let picker = Arc::new(ScriptedPicker::new(Ok(Pick::Chosen(vec![chosen.clone()]))));
        let app = app.with_file_picker(picker.clone());
        let mut fixture = Fixture {
            app,
            written,
            clipboard,
            asked,
            operations,
            opened,
            picker,
            _chosen_dir: chosen_dir,
            chosen,
        };
        fixture.show_sftp_tab();
        fixture
    }

    fn show_sftp_tab(&mut self) {
        self.app.refresh_hits(SIZE);
        let map = self.app.hit_map();
        let spot = map
            .side_tabs
            .iter()
            .find(|spot| spot.hit == emuterra_ui::chrome::Hit::SideTab(SideTab::Sftp))
            .expect("the SFTP side tab is on screen");
        self.app.click_at(
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        assert_eq!(self.app.side_tab(), SideTab::Sftp);
    }

    /// Opens the scripted lister on `/srv/log` and drains the listing.
    fn open_log(&mut self) {
        let lister = Scripted::new(self.asked.clone(), self.operations.clone())
            .with(
                "/srv/log",
                vec![dir("inner"), file("a.log", 12), file("run.bin", 9)],
            )
            .with("/srv/log/inner", vec![file("deep.txt", 3), dir("nested")])
            .with(
                "/opt",
                vec![dir("apps"), dir("appstore"), dir("data"), file("a.txt", 1)],
            );
        self.app
            .open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
        if let Some(pane) = self.app.sftp_pane_mut() {
            pane.open("/srv/log");
        }
        self.drain();
        self.app.refresh_hits(SIZE);
    }

    /// Waits for the picker's answer and drains it.
    fn drain_pick(&mut self) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if self.app.tick_file_pick() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the picker's answer did not arrive")
    }

    fn drain(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            self.app.collect_sftp_events();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn row_point(&self, index: usize) -> (f32, f32) {
        let map = self.app.hit_map();
        let spot = map
            .sftp_rows
            .get(index)
            .unwrap_or_else(|| panic!("the browser has no row {index}"));
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    }

    /// The centre of the **path row**, from the frame's own hit map.
    fn path_point(&self) -> (f32, f32) {
        let map = self.app.hit_map();
        let spot = map.sftp_path.expect("the browser has a path row");
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    }

    /// The centre of toolbar button `tool`.
    fn tool_point(&self, tool: emuterra_ui::chrome::SftpTool) -> (f32, f32) {
        let map = self.app.hit_map();
        let spot = map
            .sftp_tools
            .iter()
            .find(|spot| spot.hit == emuterra_ui::chrome::Hit::SftpTool(tool))
            .unwrap_or_else(|| panic!("the browser has no {tool:?} button"));
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    }

    /// Types `text` into the panel's focused row after selecting what is there.
    fn opened(&self) -> Vec<std::path::PathBuf> {
        self.opened.lock().expect("the opener's lock").clone()
    }

    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    fn clipboard_text(&self) -> String {
        self.clipboard
            .lock()
            .expect("the clipboard's lock")
            .get_text()
            .unwrap_or_default()
    }

    /// Opens the browser's row menu at row `index`.
    fn open_row_menu(&mut self, index: usize) {
        let point = self.row_point(index);
        assert!(
            self.app.on_button(emuterra_ui::mouse::Button::Right, point),
            "the right click was not consumed by the browser"
        );
        assert!(self.app.context_menu().is_some(), "no menu was opened");
    }

    /// Chooses a row of the open menu **with the keyboard** — the same path a
    /// person takes, so the menu and its action cannot drift apart.
    fn choose(&mut self, action: ContextAction) {
        let rows = self.app.context_menu().expect("a menu is open");
        let index = rows
            .iter()
            .position(|row| row.action == action)
            .unwrap_or_else(|| panic!("the menu has no {action:?} row"));
        for _ in 0..=index {
            assert!(
                self.app.menu_key(key(KeyCode::Down)),
                "the menu lost the keyboard"
            );
        }
        assert!(self.app.menu_key(key(KeyCode::Enter)));
    }
}

/// A tiny adapter so the fixture can hand a transport to the window without a
/// second copy of the settings plumbing.
struct SessionFrom(Recorder);

impl SessionFrom {
    fn into_app(
        self,
        settings: &emuterra_session::Settings,
        clipboard: Arc<Mutex<MemoryClipboard>>,
        opener: SharedFileOpener,
    ) -> TerminalApp {
        let config = emuterra_ui::session::config_from_settings(
            settings,
            &emuterra_session::paths::Paths::resolve(),
        );
        let session = emuterra_ui::session::Session::from_transport_with_config(
            Box::new(self.0),
            80,
            24,
            config,
        );
        TerminalApp::with_session(
            "sftp-browser",
            session,
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(a_font()),
            Bindings::from_settings(settings).expect("the bindings parse"),
            0,
            ChromeConfig::from_settings(settings),
        )
        .with_settings(settings)
        .with_mouse(
            emuterra_ui::mouse::MouseConfig::from_settings(settings),
            Box::new(ClipboardInAnArc(clipboard)),
            None,
        )
        .set_sftp_settings(SftpSettings::default())
        .with_file_opener(opener)
    }
}

// ── the claims ──────────────────────────────────────────────────────────────

#[test]
fn a_left_click_selects_a_row_and_takes_the_keyboard() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    assert!(
        !fixture.app.sftp_focused(),
        "nothing has given it the keyboard"
    );

    let point = fixture.row_point(0);
    assert_eq!(
        fixture.app.click_at(point.0, point.1),
        emuterra_ui::chrome::Hit::SftpRow(0),
        "the click is on a row"
    );
    assert!(fixture.app.sftp_focused(), "the row click gave no keyboard");
    let rows = fixture.app.sftp_rows();
    assert!(rows[0].selected, "the clicked row is not selected");
    assert!(!rows[1].selected, "a plain click left another row selected");
}

#[test]
fn a_double_click_opens_a_folder() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    assert_eq!(fixture.app.sftp_path(), "/srv/log");

    let point = fixture.row_point(0); // `inner` — directories come first
    fixture.app.double_click_at(point.0, point.1);
    assert_eq!(
        fixture.app.sftp_path(),
        "/srv/log/inner",
        "the double click did not enter the folder"
    );
}

#[test]
fn ctrl_a_selects_every_row_of_the_browser() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.click_at(point.0, point.1);

    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('a'))), None);
    let rows = fixture.app.sftp_rows();
    assert!(
        rows.iter().all(|row| row.selected),
        "Ctrl+A selected a part"
    );
}

#[test]
fn enter_opens_the_folder_and_backspace_goes_up() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.click_at(point.0, point.1);

    assert_eq!(fixture.app.press(key(KeyCode::Enter)), None);
    assert_eq!(fixture.app.sftp_path(), "/srv/log/inner");

    assert_eq!(fixture.app.press(key(KeyCode::Backspace)), None);
    assert_eq!(fixture.app.sftp_path(), "/srv/log");
}

#[test]
fn the_browser_keyboard_never_reaches_the_shell() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.click_at(point.0, point.1);
    let before = fixture.bytes();

    for k in [
        ctrl(KeyCode::Char('b')),
        key(KeyCode::Char('x')),
        key(KeyCode::F(5)),
        key(KeyCode::PageDown),
    ] {
        assert_eq!(
            fixture.app.press(k),
            None,
            "a browser key escaped to the window"
        );
    }
    assert_eq!(
        fixture.bytes(),
        before,
        "the shell behind the browser received a key"
    );
}

#[test]
fn a_right_click_over_the_pane_opens_the_menu_and_does_not_paste() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture
        .clipboard
        .lock()
        .expect("the clipboard's lock")
        .set_text("PASTE-ME")
        .expect("the clipboard is written");
    let before = fixture.bytes();

    fixture.open_row_menu(0);
    let labels: Vec<&str> = fixture
        .app
        .context_menu()
        .expect("the menu")
        .iter()
        .map(|row| row.label_key)
        .collect();
    assert_eq!(
        labels,
        vec![
            "context.open",
            "context.download",
            "context.upload",
            "context.upload-folder",
            "context.new-folder",
            "context.rename",
            "context.delete",
            "context.permissions",
            "context.properties",
            "context.copy-path",
            "context.go-to",
            "context.refresh",
            "context.up",
        ],
        "the row menu is not the complete surface"
    );
    assert_eq!(
        fixture.bytes(),
        before,
        "a right click pasted the clipboard into the shell"
    );
    assert_eq!(fixture.clipboard_text(), "PASTE-ME");
}

#[test]
fn the_empty_space_has_its_own_menu_and_is_the_pane() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let sidebar = emuterra_ui::chrome::layout(
        SIZE,
        &ChromeConfig::from_settings(&emuterra_session::Settings::default()),
    )
    .sidebar;
    let point = (sidebar.x + sidebar.w * 0.5, sidebar.y + sidebar.h - 4.0);
    assert_eq!(
        fixture.app.click_at(point.0, point.1),
        emuterra_ui::chrome::Hit::SftpEmpty,
        "the empty space is not the browser's"
    );
    assert!(fixture.app.sftp_focused());

    // A middle click on the empty space is the browser's too: the terminal's
    // middle click is a paste, and this pane is not the terminal.
    fixture
        .clipboard
        .lock()
        .expect("the clipboard's lock")
        .set_text("PASTE-ME")
        .expect("the clipboard is written");
    let before = fixture.bytes();
    assert!(fixture
        .app
        .on_button(emuterra_ui::mouse::Button::Middle, point));
    assert_eq!(
        fixture.bytes(),
        before,
        "a middle click on the empty space pasted into the shell"
    );

    assert!(fixture
        .app
        .on_button(emuterra_ui::mouse::Button::Right, point));
    let labels: Vec<&str> = fixture
        .app
        .context_menu()
        .expect("the menu")
        .iter()
        .map(|row| row.label_key)
        .collect();
    assert_eq!(
        labels,
        vec![
            "context.upload",
            "context.upload-folder",
            "context.new-folder",
            "context.go-to",
            "context.refresh",
            "context.up"
        ],
        "the empty-space menu offers rows with nothing to act on"
    );
}

#[test]
fn the_row_menu_opens_the_folder() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpOpen);
    assert_eq!(fixture.app.sftp_path(), "/srv/log/inner");
}

#[test]
fn the_row_menu_copies_the_full_path() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpCopyPath);
    assert_eq!(fixture.clipboard_text(), "/srv/log/inner");
}

#[test]
fn the_row_menu_refreshes_and_goes_up() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let before = fixture.asked.lock().expect("the asked list").len();

    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpRefresh);
    fixture.drain();
    let after = fixture.asked.lock().expect("the asked list").len();
    assert!(after > before, "Refresh did not ask the server again");

    fixture.drain();
    fixture.app.refresh_hits(SIZE);
    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpUp);
    assert_eq!(fixture.app.sftp_path(), "/srv");
}

#[test]
fn the_row_menu_opens_the_operations_the_worker_supports() {
    // Rename, Delete and New folder are the **existing** `FileOp` panels; each
    // one is opened, not reimplemented.
    for (action, title) in [
        (ContextAction::SftpRename, "Rename"),
        (ContextAction::SftpDelete, "Delete"),
        (ContextAction::SftpNewFolder, "New folder"),
    ] {
        let mut fixture = Fixture::new();
        fixture.open_log();
        fixture.open_row_menu(0);
        fixture.choose(action);
        assert!(
            fixture.app.file_ops_is_open(),
            "{action:?} did not open a file-operation panel"
        );
        assert!(
            fixture
                .app
                .modal_title()
                .to_lowercase()
                .contains(&title.to_lowercase()),
            "{action:?} opened {:?}",
            fixture.app.modal_title()
        );
    }
}

#[test]
fn the_row_menu_properties_and_permissions_ask_the_pane_s_worker() {
    for (action, operation) in [
        (ContextAction::SftpProperties, "stat"),
        (ContextAction::SftpPermissions, "stat"),
    ] {
        let mut fixture = Fixture::new();
        fixture.open_log();
        fixture.open_row_menu(0);
        fixture.choose(action);
        fixture.drain();
        assert!(
            fixture
                .operations
                .lock()
                .expect("the operations")
                .iter()
                .any(|line| line.starts_with(operation)),
            "{action:?} did not ask the worker for the attributes"
        );
        assert!(
            fixture.app.file_ops_is_open(),
            "{action:?} did not open its panel"
        );
    }
}

#[test]
fn the_row_menu_downloads_into_the_local_pane_and_uploads_into_the_remote_one() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.app.open_files_tab();
    let local_dir = fixture
        .app
        .files_tab()
        .expect("the local tab")
        .local_path
        .to_string_lossy()
        .into_owned();
    {
        let tab = fixture.app.files_tab_mut().expect("the local tab");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("report.txt")]);
        tab.local.move_cursor(0);
    }

    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpDownload);
    // The **typed panel is gone**: the download asks with the operating
    // system's own **Save dialog**, and the answer is what the queue gets.
    // The **Files** panel is open — the test opened it — and the download
    // did **not** put a *Download* panel over it: the download asks the OS.
    assert_ne!(
        fixture.app.modal_title(),
        "Download",
        "the download opened the window's own panel, and the panel is retired"
    );
    let asked = fixture.picker.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "the download asked the picker once");
    assert_eq!(
        asked[0].suggested_name, "inner",
        "the dialog suggests the file's own name"
    );
    drop(asked);
    fixture.drain_pick();
    let plan = fixture.app.sftp_planned_transfers();
    assert_eq!(plan.len(), 1, "the answer became one transfer: {plan:?}");
    assert_eq!(
        plan[0].destination,
        fixture.chosen.to_string_lossy().into_owned(),
        "and the transfer goes where the person said"
    );
    let (plan, _) = fixture.app.sftp_download_plan();
    // The dialog's own plan is the selected folder, into the local folder.
    assert_eq!(
        plan.first().map(|t| t.source.as_str()),
        Some("/srv/log/inner")
    );
    assert_eq!(
        plan.first().map(|t| t.destination.as_str()),
        Some(format!("{local_dir}/inner").as_str())
    );

    fixture.app.refresh_hits(SIZE);
    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpUpload);
    let (upload, _) = fixture.app.sftp_upload_plan();
    assert_eq!(
        upload.first().map(|t| t.destination.as_str()),
        Some("/srv/log/report.txt"),
        "Upload did not land in the browser's current folder"
    );
}

#[test]
fn the_row_menu_goes_to_a_typed_path() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.open_row_menu(0);
    fixture.choose(ContextAction::SftpGoTo);
    assert!(
        fixture.app.sftp_path_editing(),
        "Go to... did not give the path row the keyboard"
    );
    assert_eq!(
        fixture.app.sftp_path_field_text(),
        "/srv/log",
        "the path row does not hold the folder the pane is in"
    );
    assert!(
        !fixture.app.modal_is_open(),
        "Go to... still opened a panel; the row is the field"
    );
}

#[test]
fn ctrl_click_toggles_and_shift_click_extends() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let first = fixture.row_point(0);
    let second = fixture.row_point(1);
    let third = fixture.row_point(2);

    fixture.app.click_at(first.0, first.1);
    fixture
        .app
        .set_mods(winit::keyboard::ModifiersState::CONTROL);
    fixture.app.click_at(second.0, second.1);
    let rows = fixture.app.sftp_rows();
    assert!(
        rows[0].selected && rows[1].selected,
        "Ctrl+click did not add the second row"
    );

    fixture.app.set_mods(winit::keyboard::ModifiersState::SHIFT);
    fixture.app.click_at(third.0, third.1);
    let rows = fixture.app.sftp_rows();
    assert!(
        rows[1].selected && rows[2].selected,
        "Shift+click did not extend from the anchor"
    );
}

#[test]
fn ctrl_l_gives_the_path_row_the_keyboard() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.click_at(point.0, point.1);
    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('l'))), None);
    assert!(
        fixture.app.sftp_path_editing(),
        "Ctrl+L did not give the path row the keyboard"
    );
    assert!(
        !fixture.app.modal_is_open(),
        "Ctrl+L still opened a panel; the row is the field"
    );
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log");
}

#[test]
fn a_text_file_opens_in_the_editor_and_a_binary_one_downloads() {
    use emuterra_core::edit::DoubleClickAction;
    assert_eq!(
        open_choice(DoubleClickAction::Preview, "notes.txt"),
        OpenChoice::Edit
    );
    assert_eq!(
        open_choice(DoubleClickAction::Preview, "run.bin"),
        OpenChoice::Download,
        "a binary went to the editor"
    );
    assert_eq!(
        open_choice(DoubleClickAction::Ask, "notes.txt"),
        OpenChoice::Ask,
        "`ask` must still ask"
    );
    assert_eq!(
        open_choice(DoubleClickAction::Download, "notes.txt"),
        OpenChoice::Download
    );

    // The window's own seam asks the same rule with the settings it was given.
    let mut fixture = Fixture::new();
    fixture.open_log();
    assert_eq!(
        fixture.app.sftp_open_choice("notes.txt"),
        OpenChoice::Edit,
        "the window does not route a text file to the editor"
    );
    assert_eq!(
        fixture.app.sftp_open_choice("run.bin"),
        OpenChoice::Download,
        "the window does not route a binary to the download"
    );
}

#[test]
fn the_menu_tables_are_the_complete_surface() {
    assert_eq!(Rows::SftpRow.items().len(), 13, "a row menu row is missing");
    assert_eq!(
        Rows::SftpEmpty.items().len(),
        6,
        "the empty-space menu has a row with nothing to act on"
    );
    for row in Rows::SftpRow.items().iter().chain(Rows::SftpEmpty.items()) {
        assert!(row.is_built(), "`{}` is not built", row.label_key);
        assert!(row.key.is_none(), "`{}` claims a chord", row.label_key);
    }
}

// ── the path row, the toolbar and the download dialog ──────────

/// The path row is a **field**: a click gives it the caret, typing replaces
/// the folder and `Enter` opens it.
#[test]
fn a_click_on_the_path_row_focuses_the_field_and_enter_opens_it() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    assert_eq!(
        fixture.app.click_at(point.0, point.1),
        emuterra_ui::chrome::Hit::SftpPath,
        "the click is on the path row"
    );
    assert!(
        fixture.app.sftp_path_editing(),
        "the path did not take the caret"
    );
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log");

    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('a'))), None);
    for ch in "/home/user".chars() {
        assert_eq!(fixture.app.press(key(KeyCode::Char(ch))), None);
    }
    assert_eq!(fixture.app.sftp_path_field_text(), "/home/user");
    assert_eq!(fixture.app.press(key(KeyCode::Enter)), None);
    assert_eq!(
        fixture.app.sftp_path(),
        "/home/user",
        "Enter did not open the path"
    );
    assert!(!fixture.app.sftp_path_editing(), "the field kept the caret");
    assert_eq!(fixture.app.sftp_path_field_text(), "/home/user");
}

/// `Esc` puts the pane's folder back and gives the row's keyboard back to the
/// browser.
#[test]
fn escape_restores_the_path_and_gives_the_keyboard_back() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    fixture.app.click_at(point.0, point.1);
    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('a'))), None);
    for ch in "/tmp".chars() {
        assert_eq!(fixture.app.press(key(KeyCode::Char(ch))), None);
    }
    assert_eq!(fixture.app.press(key(KeyCode::Escape)), None);
    assert_eq!(
        fixture.app.sftp_path_field_text(),
        "/srv/log",
        "Esc did not put the pane's folder back"
    );
    assert!(!fixture.app.sftp_path_editing());
    assert!(
        fixture.app.sftp_focused(),
        "Esc took the browser's keyboard away instead of the field's"
    );
    assert_eq!(fixture.app.sftp_path(), "/srv/log", "Esc opened a path");
}

/// The four **field chords** work on the path: select all, copy, cut and
/// paste are the field's own.
#[test]
fn the_path_field_chords_select_copy_and_paste_the_path() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    fixture.app.click_at(point.0, point.1);

    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('a'))), None);
    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('c'))), None);
    assert_eq!(fixture.clipboard_text(), "/srv/log");

    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('x'))), None);
    assert_eq!(fixture.app.sftp_path_field_text(), "");
    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('v'))), None);
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log");
}

/// **No byte** of the path's editing reaches the shell behind the pane.
#[test]
fn no_path_byte_reaches_the_shell() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    fixture.app.click_at(point.0, point.1);
    let before = fixture.bytes();
    for key in [
        key(KeyCode::Char('a')),
        key(KeyCode::Backspace),
        key(KeyCode::Left),
        key(KeyCode::Delete),
        ctrl(KeyCode::Char('v')),
    ] {
        assert_eq!(fixture.app.press(key), None);
    }
    assert_eq!(
        fixture.bytes(),
        before,
        "a path key reached the shell behind the browser"
    );
}

/// The path row follows the pane: a folder opened by a double click, `Up` and
/// `Refresh` all leave the field saying where the pane is.
#[test]
fn the_path_syncs_after_open_up_and_refresh() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log");

    let point = fixture.row_point(0);
    fixture.app.double_click_at(point.0, point.1);
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log/inner");

    fixture.app.sftp_go_up();
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log");

    fixture.app.sftp_refresh();
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/log");
}

/// Every toolbar button is **drawn where it is hit**, and there are five.
#[test]
fn every_toolbar_button_is_hit_where_it_is_drawn() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let map = fixture.app.hit_map();
    // The groups that fit are drawn and the rest are behind *More*: a button
    // is missing only when neither is true.
    let shown = map
        .sftp_tools
        .iter()
        .filter(|spot| {
            spot.hit != emuterra_ui::chrome::Hit::SftpTool(emuterra_ui::chrome::SftpTool::More)
        })
        .count();
    let more = map.sftp_tools.len() - shown;
    assert!(shown >= 2, "a toolbar button is missing");
    assert_eq!(
        more,
        usize::from(shown < emuterra_ui::chrome::SFTP_TOOLS.len()),
        "the buttons that do not fit are not behind More"
    );
    for spot in &map.sftp_tools {
        let cx = spot.band.x + spot.band.w * 0.5;
        let cy = spot.band.y + spot.band.h * 0.5;
        assert_eq!(
            map.hit_test(cx, cy),
            spot.hit,
            "{:?} is not hit where it is drawn",
            spot.hit
        );
    }
}

/// Each of the five does its own action.
#[test]
fn each_toolbar_button_does_its_action() {
    use emuterra_ui::chrome::SftpTool;

    // Up: into `inner`, then up again.
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.double_click_at(point.0, point.1);
    assert_eq!(fixture.app.sftp_path(), "/srv/log/inner");
    fixture.app.refresh_hits(SIZE);
    let point = fixture.tool_point(SftpTool::Up);
    assert_eq!(
        fixture.app.click_at(point.0, point.1),
        emuterra_ui::chrome::Hit::SftpTool(SftpTool::Up)
    );
    assert_eq!(fixture.app.sftp_path(), "/srv/log", "Up did not go up");

    // Refresh: the server is asked again.
    let mut fixture = Fixture::new();
    fixture.open_log();
    let before = fixture.asked.lock().expect("the asked list").len();
    let point = fixture.tool_point(SftpTool::Refresh);
    fixture.app.click_at(point.0, point.1);
    fixture.drain();
    let after = fixture.asked.lock().expect("the asked list").len();
    assert!(after > before, "Refresh did not ask the server again");

    // Download: it asks the **OS's own Save dialog**.
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture
        .app
        .click_at(fixture.row_point(0).0, fixture.row_point(0).1);
    fixture.app.refresh_hits(SIZE);
    let point = fixture.tool_point(SftpTool::Download);
    fixture.app.click_at(point.0, point.1);
    assert!(
        !fixture.app.modal_is_open(),
        "Download opened the window's own panel, and the panel is retired"
    );
    let asked = fixture.picker.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "Download did not ask the picker");
    drop(asked);

    // Upload: the OS's own Open dialog, never the local pane's selection.
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.tool_point(SftpTool::Upload);
    fixture.app.click_at(point.0, point.1);
    let asked = fixture.picker.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "Upload did not ask the picker");
    assert!(!asked[0].directory);
    drop(asked);

    // Upload folder: the same, with the directory dialog.
    let mut fixture = Fixture::new();
    fixture.open_log();
    // Not a button of the strip any more: the menu and a drag carry it, and
    // the window's own action is the same one.
    fixture.app.sftp_tool_action(SftpTool::UploadFolder);
    let asked = fixture.picker.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "Upload folder did not ask the picker");
    assert!(asked[0].directory);
    drop(asked);

    // New folder: the existing FileOp panel.
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.tool_point(SftpTool::NewFolder);
    fixture.app.click_at(point.0, point.1);
    assert!(fixture.app.file_ops_is_open(), "New folder opened no panel");
    assert!(
        fixture
            .app
            .modal_title()
            .to_lowercase()
            .contains("new folder"),
        "the panel is {:?}",
        fixture.app.modal_title()
    );
}

/// The toolbar's clicks never reach the shell, and a panel they open closes
/// with `Esc` so the next button is reachable.
#[test]
fn the_toolbar_buttons_do_not_fall_through_to_the_terminal() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let before = fixture.bytes();
    // Every button the strip draws (the folded ones are behind More).
    fixture.app.refresh_hits(SIZE);
    let drawn: Vec<_> = fixture
        .app
        .hit_map()
        .sftp_tools
        .iter()
        .filter_map(|spot| match spot.hit {
            emuterra_ui::chrome::Hit::SftpTool(tool) => Some(tool),
            _ => None,
        })
        .collect();
    for tool in drawn {
        if tool == emuterra_ui::chrome::SftpTool::More {
            continue;
        }
        fixture.app.refresh_hits(SIZE);
        let point = fixture.tool_point(tool);
        assert_eq!(
            fixture.app.click_at(point.0, point.1),
            emuterra_ui::chrome::Hit::SftpTool(tool),
            "{tool:?} fell through"
        );
        if fixture.app.modal_is_open() {
            assert_eq!(fixture.app.press(key(KeyCode::Escape)), None);
        }
    }
    assert_eq!(fixture.bytes(), before, "a toolbar click reached the shell");
}

/// The strip is a fifth smaller than the window's toolbar, and it still draws
/// and hits all five in a narrow sidebar.
#[test]
fn a_small_sidebar_still_draws_and_hits_every_toolbar_button() {
    use emuterra_termgpu::image::ImageId;
    use emuterra_ui::chrome::{
        hit_map, layout, paint, Band, ChromeState, SftpPaneView, SideTab, StatusStrip, SFTP_TOOLS,
    };
    let settings = emuterra_session::Settings::default();
    let font = a_font();
    let mut cfg = ChromeConfig::from_settings(&settings);
    cfg.sidebar_width = 160.0;
    let l = layout((900, 700), &cfg);
    assert!(!l.sidebar.is_empty(), "the small sidebar was collapsed");
    assert!(
        emuterra_ui::chrome::sftp_toolbar_height(&cfg) < l.toolbar.h,
        "the sidebar's toolbar is not smaller than the window's"
    );
    let ratio = emuterra_ui::chrome::sftp_toolbar_height(&cfg) / l.toolbar.h;
    assert!(
        (ratio - 0.8).abs() < 0.01,
        "the sidebar's toolbar is {ratio:.2} of the window's, not about 0.8"
    );
    let view = SftpPaneView {
        state: None,
        details_open: false,
        load: Default::default(),
        skeleton: false,
        path: "/srv".to_string(),
        alias: None,
        location: "/srv".to_string(),
        path_edit: None,
        note: String::new(),
        queue: Default::default(),
        first: 0,
        total: 0,
        rows: Vec::new(),
        focused: true,
        scp: false,
        sudo: false,
        tools: Vec::new(),
        path_error: None,
        path_menu_open: false,
        columns: Vec::new(),
        status: String::new(),
        float: None,
    };
    let state = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: Some(&view),
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: SideTab::Sftp,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    assert!(
        map.sftp_tools
            .iter()
            .any(|s| s.hit
                == emuterra_ui::chrome::Hit::SftpTool(emuterra_ui::chrome::SftpTool::More)),
        "a narrow sidebar lost its More button"
    );
    assert!(map.sftp_tools.len() >= 3, "a narrow sidebar lost a button");
    let _: &Band = &l.sidebar;
    for spot in &map.sftp_tools {
        assert!(!spot.band.is_empty(), "{:?} was not drawn", spot.hit);
        assert!(
            spot.band.x >= l.sidebar.x && spot.band.x + spot.band.w <= l.sidebar.x + l.sidebar.w,
            "{:?} is wider than the sidebar",
            spot.hit
        );
        let cx = spot.band.x + spot.band.w * 0.5;
        let cy = spot.band.y + spot.band.h * 0.5;
        assert_eq!(map.hit_test(cx, cy), spot.hit);
    }
    // **Drawn**, not only mapped: five icons in the toolbar's own band and a
    // label for each button (a narrow sidebar ellipsizes the long ones, which
    // is why the stem is compared and not the whole word).
    let mut some = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let painted = paint(&font, &mut some, &l, &cfg, &state, &map);
    let m_place = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let place = emuterra_ui::chrome::sftp_pane_layout(&l, &cfg, &m_place);
    let icons = painted
        .icons
        .iter()
        .filter(|q| q.x >= l.sidebar.x && q.y >= place.toolbar.y)
        .filter(|q| q.y + q.h <= place.toolbar.y + place.toolbar.h + 0.5)
        .count();
    assert_eq!(
        icons,
        map.sftp_tools.len(),
        "a narrow sidebar drew {icons} toolbar icons: {:?}",
        painted
            .icons
            .iter()
            .map(|q| (q.x, q.y, q.w, q.h))
            .collect::<Vec<_>>()
            .as_slice()
    );
    // The strip is icons only (the words are the tooltips): no label on it.
    let words = painted
        .labels
        .iter()
        .filter(|label| {
            label.y >= place.toolbar.y
                && label.y <= place.toolbar.y + place.toolbar.h
                && !label.text.is_empty()
        })
        .count();
    assert_eq!(words, 0, "the icon-only strip draws no words");
    let _ = SFTP_TOOLS;
}

/// `Download…` asks where the file goes, and the folder starts as the local
/// pane's.
#[test]
fn download_asks_the_picker_with_the_files_own_name() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture
        .app
        .click_at(fixture.row_point(0).0, fixture.row_point(0).1);
    fixture.app.refresh_hits(SIZE);
    let point = fixture.tool_point(emuterra_ui::chrome::SftpTool::Download);
    fixture.app.click_at(point.0, point.1);

    // The **OS's own Save dialog** — not the window's panel.
    assert!(
        !fixture.app.modal_is_open(),
        "the download asked the window's own panel, and the panel is retired"
    );
    let asked = fixture.picker.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "the download asked the picker once");
    assert_eq!(
        asked[0].suggested_name, "inner",
        "the dialog suggests the file's own name"
    );
}

/// The **answer** queues the selection **at the chosen path** — the
/// person's answer, and not a folder typed into a field.
#[test]
fn the_answer_queues_the_selection_at_the_chosen_path() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture
        .app
        .click_at(fixture.row_point(0).0, fixture.row_point(0).1);
    fixture.app.refresh_hits(SIZE);
    let point = fixture.tool_point(emuterra_ui::chrome::SftpTool::Download);
    fixture.app.click_at(point.0, point.1);
    fixture.drain_pick();

    let plan = fixture.app.sftp_planned_transfers();
    assert_eq!(plan.len(), 1, "one transfer was planned: {plan:?}");
    assert_eq!(
        plan.first().map(|t| t.source.as_str()),
        Some("/srv/log/inner"),
        "and it comes from the selection"
    );
    assert_eq!(
        plan.first().map(|t| t.destination.as_str()),
        Some(fixture.chosen.to_string_lossy().into_owned()).as_deref(),
        "and it goes where the person said"
    );
    let queue = fixture.app.files_tab().expect("the Files tab").queue.rows();
    assert!(
        queue.iter().any(|row| row.name == "inner"),
        "the selection was not queued: {:?}",
        queue.iter().map(|row| &row.name).collect::<Vec<_>>()
    );
}

/// A **cancelled** answer queues nothing and fetches nothing — and the
/// person is shown no error.
#[test]
fn a_cancelled_answer_queues_nothing_and_fetches_nothing() {
    let mut fixture = Fixture::new();
    // The picker says *no*: the person changed their mind.
    *fixture.picker.answer.lock().expect("the answer") = Ok(Pick::Cancelled);
    fixture.open_log();
    fixture
        .app
        .click_at(fixture.row_point(0).0, fixture.row_point(0).1);
    fixture.app.refresh_hits(SIZE);
    let point = fixture.tool_point(emuterra_ui::chrome::SftpTool::Download);
    fixture.app.click_at(point.0, point.1);
    fixture.drain_pick();

    assert!(
        fixture
            .app
            .files_tab()
            .map(|tab| tab.queue.rows().is_empty())
            .unwrap_or(true),
        "a cancelled answer queued a transfer"
    );
    assert!(fixture.app.sftp_pending_open().is_none());
    assert!(
        !fixture.app.note().to_lowercase().contains("error"),
        "the person was shown an error for changing their mind: {:?}",
        fixture.app.note()
    );
}

/// A **binary** `Open` asks where it goes, and the fetched file is opened with
/// the window's own opener. A **text** file still goes to the editor.
#[test]
fn a_binary_open_asks_and_opens_the_fetched_path_with_a_fake_opener() {
    let mut fixture = Fixture::new();
    fixture.open_log();

    // `run.bin` is the binary (rows: inner, a.log, run.bin).
    let point = fixture.row_point(2);
    fixture.app.double_click_at(point.0, point.1);
    assert!(
        !fixture.app.modal_is_open(),
        "a binary Open downloaded without asking: {}",
        fixture.app.note()
    );

    // The **OS's own Save dialog** asks where the file goes, and the Open
    // outcome waits for that exact local path.
    fixture.drain_pick();
    let local = fixture
        .app
        .sftp_pending_open()
        .expect("the Open outcome is waiting for its file")
        .to_path_buf();
    assert_eq!(
        local, fixture.chosen,
        "the file is fetched where the person said"
    );

    // The fetch's answer: the window opens it with the opener it was given.
    assert!(fixture.app.sftp_open_fetched(&local));
    assert_eq!(
        fixture.opened(),
        vec![local],
        "the fetched file was not opened"
    );
    assert!(
        fixture.app.note().contains("opened"),
        "{}",
        fixture.app.note()
    );

    // A **text** file never asks: it opens in the editor.
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(1); // `a.log`
    fixture.app.double_click_at(point.0, point.1);
    assert!(
        !fixture.app.modal_is_open(),
        "a text Open asked where to download instead of editing"
    );
    assert!(
        fixture.app.note().contains("remote") || fixture.app.note().contains("edit"),
        "the text Open said {:?}",
        fixture.app.note()
    );
}

/// **One picker at a time**: a binary *Open* while the download's dialog is
/// up does not put a **second** dialog on the screen.
///
/// The *Open* comes through the download's **own** door, so the guard that
/// stops a second dialog has to be in that door — a guard in one caller only
/// is a door that is sometimes open twice.
#[test]
fn a_binary_open_while_the_picker_is_up_does_not_ask_again() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture
        .app
        .click_at(fixture.row_point(0).0, fixture.row_point(0).1);
    fixture.app.refresh_hits(SIZE);
    let point = fixture.tool_point(emuterra_ui::chrome::SftpTool::Download);
    fixture.app.click_at(point.0, point.1);

    // The picker is up: the download's dialog.
    let point = fixture.row_point(2); // `run.bin`
    fixture.app.double_click_at(point.0, point.1);

    let asked = fixture.picker.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "a second dialog was asked for");
}

/// A row click takes the caret away from the path: the keyboard follows the
/// object the person is looking at, and `Backspace` in a row is the parent key
/// again.
#[test]
fn a_row_click_gives_the_path_field_s_keyboard_back_to_the_browser() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    fixture.app.click_at(point.0, point.1);
    assert!(fixture.app.sftp_path_editing());

    let point = fixture.row_point(0);
    fixture.app.click_at(point.0, point.1);
    assert!(
        !fixture.app.sftp_path_editing(),
        "the path kept the caret after a row was clicked"
    );
    assert_eq!(
        fixture.app.sftp_path_field_text(),
        "/srv/log",
        "an abandoned edit stayed in the field"
    );
    assert_eq!(fixture.app.press(key(KeyCode::Backspace)), None);
    assert_eq!(
        fixture.app.sftp_path(),
        "/srv",
        "Backspace in the rows did not go up"
    );
}

// ── Duplicate (server-side copy of one file) ───────────────────────────────

#[test]
fn the_duplicate_row_exists_only_for_a_single_remote_file() {
    // Row 0 is the folder `inner`, row 1 the file `a.log`.
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.open_row_menu(0);
    let rows = fixture.app.context_menu().expect("a menu");
    assert!(
        !rows
            .iter()
            .any(|row| row.action == ContextAction::SftpDuplicate),
        "a folder has no Duplicate row"
    );
    assert!(fixture.app.menu_key(key(KeyCode::Escape)));

    fixture.open_row_menu(1);
    let rows = fixture.app.context_menu().expect("a menu");
    assert!(
        rows.iter()
            .any(|row| row.action == ContextAction::SftpDuplicate),
        "a single file has a Duplicate row"
    );
    // Two rows selected: no Duplicate.
    assert!(fixture.app.menu_key(key(KeyCode::Escape)));
    if let Some(pane) = fixture.app.sftp_pane_mut() {
        pane.select_at(1, emuterra_ui::file_pane::SelectMode::Plain);
        pane.select_at(2, emuterra_ui::file_pane::SelectMode::Toggle);
    }
    fixture.app.sftp_duplicate();
    assert!(
        !fixture.app.file_ops_is_open(),
        "two files are not duplicated"
    );
}

#[test]
fn duplicate_asks_the_name_copies_on_the_worker_and_says_which_way() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.open_row_menu(1);
    fixture.choose(ContextAction::SftpDuplicate);
    assert!(fixture.app.file_ops_is_open());
    // The title is the goal **and** the subject: it names the copy the panel is
    // about to make, the way the rename panel names the entry it renames.
    let title = fixture.app.modal_title();
    assert!(
        title.starts_with("Duplicate “") && title.ends_with('”'),
        "the duplicate panel's title names its subject: {title}"
    );
    let values = vec![("name".to_string(), "a copy.log".to_string())];
    assert!(fixture.app.file_ops_button("duplicate", &values));
    fixture.drain();
    assert!(
        fixture
            .operations
            .lock()
            .expect("the operations")
            .iter()
            .any(|line| line == "copy /srv/log/a.log /srv/log/a copy.log"),
        "the worker was not asked to copy"
    );
    assert!(
        fixture.app.note().contains("Copied on the server"),
        "the status strip says: {:?}",
        fixture.app.note()
    );
}

#[test]
fn duplicate_refuses_a_name_that_is_already_there() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.open_row_menu(1);
    fixture.choose(ContextAction::SftpDuplicate);
    let values = vec![("name".to_string(), "run.bin".to_string())];
    assert!(fixture.app.file_ops_button("duplicate", &values));
    fixture.drain();
    assert!(fixture.app.file_ops_is_open(), "the panel stays open");
    assert!(
        !fixture
            .operations
            .lock()
            .expect("the operations")
            .iter()
            .any(|line| line.starts_with("copy ")),
        "nothing was copied"
    );
}

#[test]
fn the_suggested_copy_name_keeps_the_extension_and_never_collides() {
    use emuterra_ui::file_ops_dialog::duplicate_name;
    assert_eq!(duplicate_name("a.log", &[]), "a copy.log");
    assert_eq!(duplicate_name("Makefile", &[]), "Makefile copy");
    assert_eq!(duplicate_name(".bashrc", &[]), ".bashrc copy");
    assert_eq!(
        duplicate_name("a.log", &["a copy.log".to_string()]),
        "a copy 2.log"
    );
}

/// The wheel over the SFTP side panel moves its rows down (`rows_down`).
#[test]
fn the_wheel_over_the_browser_scrolls_its_rows_down() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.on_pointer_moved(point.0, point.1);
    let before = fixture.app.sftp_rows().len();
    assert!(fixture
        .app
        .on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(-1.0)));
    fixture.app.refresh_hits(SIZE);
    assert_eq!(
        fixture.app.sftp_rows().len(),
        before - 1,
        "the first row scrolled out of the top"
    );
}

/// Ctrl+click and Shift+click through the window's pointer path, and a right
/// click that keeps a selection it lands inside.
#[test]
fn a_right_click_inside_the_selection_keeps_it_and_download_queues_all() {
    use winit::keyboard::ModifiersState as M;
    let mut fixture = Fixture::new();
    fixture.open_log();
    let selected = |f: &Fixture| f.app.sftp_rows().iter().filter(|r| r.selected).count();
    let p = [
        fixture.row_point(0),
        fixture.row_point(1),
        fixture.row_point(2),
    ];

    fixture.app.click_at(p[0].0, p[0].1);
    fixture.app.set_mods(M::CONTROL);
    fixture.app.click_at(p[2].0, p[2].1);
    assert_eq!(selected(&fixture), 2, "Ctrl+click toggles");
    fixture.app.set_mods(M::empty());
    fixture.app.click_at(p[0].0, p[0].1);
    assert_eq!(selected(&fixture), 1, "a plain click selects one");
    fixture.app.set_mods(M::SHIFT);
    fixture.app.click_at(p[2].0, p[2].1);
    assert_eq!(selected(&fixture), 3, "Shift+click selects the range");
    fixture.app.set_mods(M::empty());

    // Right click on a selected row: the selection stays.
    fixture.open_row_menu(1);
    assert_eq!(
        selected(&fixture),
        3,
        "the right click threw the selection away"
    );
    // Rename is single-row: disabled with several selected.
    let menu = fixture.app.context_menu().expect("the menu");
    let rename = menu
        .iter()
        .position(|row| row.action == ContextAction::SftpRename)
        .expect("a rename row");
    assert!(
        fixture.app.context_disabled_rows().contains(&rename),
        "Rename is enabled with three rows selected"
    );
    fixture.choose(ContextAction::SftpDownload);
    fixture.drain_pick();
    assert_eq!(
        fixture.app.sftp_planned_transfers().len(),
        3,
        "Download queues the selection"
    );

    // Right click on an unselected row selects only that row.
    fixture.app.click_at(p[0].0, p[0].1);
    fixture.app.click_at(p[1].0, p[1].1);
    fixture.app.set_mods(M::CONTROL);
    fixture.app.click_at(p[0].0, p[0].1);
    fixture.app.set_mods(M::empty());
    assert_eq!(selected(&fixture), 2);
    fixture.open_row_menu(2);
    assert_eq!(selected(&fixture), 1, "an unselected row is selected alone");
}

// ── Files commander parts 1 and 2 ───────────────────────────────────────────

/// A button that cannot act says why.
#[test]
fn a_toolbar_button_that_cannot_act_is_disabled_with_its_reason() {
    use emuterra_ui::chrome::{SftpTool, SFTP_TOOLS};
    let mut fixture = Fixture::new();
    fixture.open_log();
    let states = fixture.app.sftp_tool_states();
    let at = |tool: SftpTool| states[SFTP_TOOLS.iter().position(|t| *t == tool).unwrap()].clone();
    let sudo = at(SftpTool::Sudo);
    assert!(sudo.enabled, "sudo is a toggle now");
    assert!(!sudo.pressed, "and it starts off");
    fixture
        .app
        .sftp_pane_mut()
        .expect("a browser")
        .set_scp(true);
    let states = fixture.app.sftp_tool_states();
    let over_scp = states[SFTP_TOOLS
        .iter()
        .position(|t| *t == SftpTool::Sudo)
        .unwrap()]
    .clone();
    assert!(!over_scp.enabled);
    assert_eq!(over_scp.reason.as_deref(), Some("sudo needs SFTP"));
    fixture
        .app
        .sftp_pane_mut()
        .expect("a browser")
        .set_scp(false);
    // Nothing is selected: Download and Delete have nothing to act on.
    assert!(!at(SftpTool::Download).enabled);
    assert!(!at(SftpTool::Delete).enabled);
    assert!(at(SftpTool::NewFolder).enabled);
    // The tooltip says the name, the key from the keymap and the reason.
    let tip = fixture.app.sftp_tool_tooltip(SftpTool::Download);
    assert!(tip.starts_with("Download"), "{tip}");
    assert!(tip.to_lowercase().contains("ctrl+d"), "{tip}");
    assert!(tip.contains("Select a file or folder first"), "{tip}");
    // A click on the row makes both usable.
    fixture
        .app
        .click_at(fixture.row_point(1).0, fixture.row_point(1).1);
    let states = fixture.app.sftp_tool_states();
    assert!(
        states[SFTP_TOOLS
            .iter()
            .position(|t| *t == SftpTool::Delete)
            .unwrap()]
        .enabled
    );
}

/// The *Copy path* key copies the selected full path, from the keymap's own
/// setting.
#[test]
fn the_copy_path_key_copies_the_selected_full_path() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(1);
    fixture.app.click_at(point.0, point.1);
    let chord = Key {
        code: KeyCode::Char('c'),
        shift: true,
        ctrl: true,
        alt: false,
    };
    assert_eq!(fixture.app.press(chord), None);
    assert_eq!(fixture.clipboard_text(), "/srv/log/a.log");
}

/// `Alt+Down` opens the path box's list: home, `/`, the parents and the
/// visited folders; `Esc` closes it.
#[test]
fn alt_down_opens_the_path_list_and_escape_closes_it() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.row_point(0);
    fixture.app.click_at(point.0, point.1);
    let chord = Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: true,
    };
    assert_eq!(fixture.app.press(chord), None);
    let view = fixture.app.sftp_pane_view().expect("a pane");
    let float = view.float.expect("the list is open");
    let values: Vec<&str> = float.options.iter().map(|o| o.value.as_str()).collect();
    assert!(values.contains(&"/"), "{values:?}");
    assert!(values.contains(&"/srv"), "{values:?}");
    assert_eq!(fixture.app.press(key(KeyCode::Escape)), None);
    assert!(fixture.app.sftp_pane_view().unwrap().float.is_none());
}

/// A path the server refuses keeps the typed text and shows the reason in the
/// reserved row.
#[test]
fn a_refused_typed_path_keeps_its_text_and_says_why() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    fixture.app.click_at(point.0, point.1);
    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('a'))), None);
    for ch in "/srv/nope".chars() {
        assert_eq!(fixture.app.press(key(KeyCode::Char(ch))), None);
    }
    assert_eq!(fixture.app.press(key(KeyCode::Enter)), None);
    fixture.drain();
    assert_eq!(fixture.app.sftp_path(), "/srv/log", "the folder stays");
    assert!(
        fixture.app.sftp_path_editing(),
        "the box takes the text back"
    );
    assert_eq!(fixture.app.sftp_path_field_text(), "/srv/nope");
    let view = fixture.app.sftp_pane_view().expect("a pane");
    assert!(view.path_error.is_some(), "the reason is in the row");
}

/// `Tab` in the path box lists a **parent other than the pane's folder** on
/// the worker and completes from that listing; the pane's own folder and rows
/// stay where they are (Files commander part 1).
#[test]
fn tab_lists_the_typed_parent_on_the_worker_and_completes() {
    let mut fixture = Fixture::new();
    fixture.open_log();
    let point = fixture.path_point();
    fixture.app.click_at(point.0, point.1);
    assert_eq!(fixture.app.press(ctrl(KeyCode::Char('a'))), None);
    for ch in "/opt/ap".chars() {
        assert_eq!(fixture.app.press(key(KeyCode::Char(ch))), None);
    }
    assert_eq!(fixture.app.press(key(KeyCode::Tab)), None);
    fixture.drain();
    assert!(
        fixture
            .asked
            .lock()
            .expect("the asked list")
            .iter()
            .any(|path| path == "/opt"),
        "the worker listed the typed parent"
    );
    // Two folders start with `ap`: the longest text they share.
    assert_eq!(fixture.app.sftp_path_field_text(), "/opt/apps");
    assert_eq!(fixture.app.sftp_path(), "/srv/log", "the pane did not move");
    let view = fixture.app.sftp_pane_view().expect("a pane");
    let names: Vec<&str> = view.rows.iter().map(|row| row.name.as_str()).collect();
    assert!(
        names.contains(&"a.log"),
        "the pane's listing is not replaced: {names:?}"
    );
}

// ── the sidebar's transfer panel: keyboard and handle ──────────

fn a_transfer(
    id: u64,
    name: &str,
    state: emuterra_ui::transfer_queue::QueueState,
) -> emuterra_ui::transfer_queue::QueueRow {
    emuterra_ui::transfer_queue::QueueRow {
        id,
        name: name.to_string(),
        done: 4,
        total: 8,
        state,
        ascii: false,
        note: None,
        host: None,
        details: None,
    }
}

#[test]
fn tab_gives_the_keyboard_to_the_transfer_panel_and_its_keys_choose_and_act() {
    use emuterra_ui::transfer_queue::QueueState;
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.app.ensure_files_tab_for_test();
    let tab = fixture.app.files_tab_mut().expect("the Files tab");
    tab.queue
        .push(a_transfer(7, "run.bin", QueueState::Running));
    tab.queue
        .push(a_transfer(8, "later.bin", QueueState::Paused));
    // A click on a row gives the browser the keyboard.
    let at = fixture.row_point(0);
    fixture.app.click_at(at.0, at.1);
    assert!(fixture.app.sftp_focused());
    assert!(!fixture.app.sftp_queue_view().focused);

    // `Tab` goes into the panel and chooses the first transfer (the most recent).
    assert_eq!(fixture.app.press(key(KeyCode::Tab)), None);
    let view = fixture.app.sftp_queue_view();
    assert!(view.focused, "Tab did not give the panel the keyboard");
    assert_eq!(view.rows[0].id, 8);
    assert!(view.rows[0].chosen);

    // `Down` and `Up` choose; the end stays put.
    fixture.app.press(key(KeyCode::Down));
    assert!(fixture.app.sftp_queue_view().rows[1].chosen);
    fixture.app.press(key(KeyCode::Down));
    assert!(fixture.app.sftp_queue_view().rows[1].chosen);
    fixture.app.press(key(KeyCode::Up));
    assert!(fixture.app.sftp_queue_view().rows[0].chosen);

    // `Space` acts on the chosen transfer: it is the table's own action, which
    // makes the row the chosen one of the Files tab as well.
    fixture.app.press(key(KeyCode::Char(' ')));
    assert_eq!(fixture.app.files_tab().expect("tab").chosen, Some(8));

    // `Esc` goes back to the list, `Tab` again returns.
    fixture.app.press(key(KeyCode::Escape));
    assert!(!fixture.app.sftp_queue_view().focused);
    assert!(fixture.app.sftp_focused(), "Esc gave the keyboard away");
    fixture.app.press(key(KeyCode::Tab));
    assert!(fixture.app.sftp_queue_view().focused);
    fixture.app.press(key(KeyCode::Tab));
    assert!(!fixture.app.sftp_queue_view().focused);
}

#[test]
fn dragging_the_panels_top_edge_changes_its_height_and_the_state_file_keeps_it() {
    use emuterra_ui::transfer_queue::QueueState;
    let mut fixture = Fixture::new();
    fixture.open_log();
    fixture.app.ensure_files_tab_for_test();
    let tab = fixture.app.files_tab_mut().expect("the Files tab");
    for id in 1..=5 {
        tab.queue
            .push(a_transfer(id, &format!("f{id}.bin"), QueueState::Running));
    }
    fixture.app.refresh_hits(SIZE);
    assert_eq!(fixture.app.sftp_queue_view().pref_rows, 3);
    let grip = fixture
        .app
        .hit_map()
        .sftp_extras
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::SidebarTransfersGrip)
        .map(|s| s.band)
        .expect("the handle is a target");
    assert!(grip.h >= 6.0);
    let (x, y) = (grip.x + grip.w * 0.5, grip.y + grip.h * 0.5);
    let row_h = emuterra_ui::chrome::panel_row_height(&ChromeConfig::from_settings(
        &emuterra_session::Settings::default(),
    ));
    fixture.app.on_pointer_moved(x, y);
    fixture.app.click_at(x, y);
    // Up by a row and a half: one more row. Far up: the most there is.
    fixture.app.on_pointer_moved(x, y - row_h);
    assert_eq!(fixture.app.sftp_queue_view().pref_rows, 4);
    fixture.app.on_pointer_moved(x, y - 10.0 * row_h);
    assert_eq!(fixture.app.sftp_queue_view().pref_rows, 5);
    // Far down: never fewer than one.
    fixture.app.on_pointer_moved(x, y + 10.0 * row_h);
    assert_eq!(fixture.app.sftp_queue_view().pref_rows, 1);
    fixture.app.on_pointer_moved(x, y - row_h);
    fixture.app.on_button_released();
    assert_eq!(fixture.app.sftp_queue_view().pref_rows, 4);
}
