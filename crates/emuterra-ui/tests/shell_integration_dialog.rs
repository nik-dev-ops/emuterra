//! The **shell-integration panel**.
//!
//! *Terminal → Shell integration…* is the window's half of `emt
//! shell-integration`. The claims this file makes:
//!
//! 1. **the panel shows what `status` prints** — the same facts, for the same
//!    shells, in the same order;
//! 2. ***Copy* puts the snippet on the clipboard** — the snippet for a
//!    **remote** host, which the program never writes to itself;
//! 3. ***Install* shows the diff and is **not** the default button** — a
//!    stray `Enter` writes nothing;
//! 4. **the panel and the command write the same bytes** — two temporary
//!    homes, one through each, and the two rc files are byte for byte the
//!    same;
//! 5. and **the new menu row has its parity row**.
//!
//! ## No real home, no real host
//!
//! Every test runs under a **temporary** home with a temporary settings file:
//! the panel edits the **person's own** rc files, and a test that read the
//! developer's `~/.bashrc` would be a test that reads somebody's machine. No
//! host is contacted and no shell is started on a host — the local pane is
//! the program's own, as in the other window tests.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_session::shell_integration::{remote_block, Shell};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::modal::ModalRow;
use emuterra_ui::shell_integration_dialog::{self, ShellIntegrationEnv};

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A clipboard the test can read after the window wrote to it.
struct ClipboardInAnArc(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for ClipboardInAnArc {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard").set_text(text)
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard").has_text()
    }

    fn is_available(&self) -> bool {
        true
    }
}

/// A **temporary** home and a **temporary** settings file.
///
/// The settings file is **beside** the home and not **in** it, so a test can
/// point the panel and the command at the same settings file while their
/// homes differ — which is what makes "the same bytes" a comparison of two
/// homes rather than of one.
struct Fixture {
    home: tempfile::TempDir,
    settings: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        Fixture {
            home: tempfile::tempdir().expect("a temporary home"),
            settings: tempfile::tempdir().expect("a temporary settings directory"),
        }
    }

    /// The home directory.
    fn home(&self) -> &Path {
        self.home.path()
    }

    /// The settings file — the one the **scripts** are written beside.
    fn settings_path(&self) -> PathBuf {
        self.settings.path().join("settings.toml")
    }

    /// The world the panel works in.
    fn env(&self) -> ShellIntegrationEnv {
        ShellIntegrationEnv {
            home: self.home().to_path_buf(),
            settings_path: Some(self.settings_path()),
        }
    }
}

/// An application with one local pane, the panel's world and a clipboard the
/// test can read.
fn an_app(env: ShellIntegrationEnv, clipboard: Arc<Mutex<MemoryClipboard>>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "shell-integration",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_clipboard(Box::new(ClipboardInAnArc(clipboard)))
    .with_shell_integration_env(env)
}

/// A key, as the window's own key map builds it.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Presses a key in the panel.
fn press(app: &mut TerminalApp, key: emuterra_termcore::Key) {
    assert!(app.modal_press(key), "the key did not reach the panel");
}

/// The items of the open panel's list with the given key.
fn list_items(app: &TerminalApp, key: &str) -> Vec<(String, String)> {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::List { key: k, items, .. } if k == key => Some(
                items
                    .iter()
                    .map(|item| (item.label.clone(), item.detail.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the panel has a list called `{key}`"))
}

/// The panel's **buttons**, and which one is the default.
fn buttons(app: &TerminalApp) -> (Vec<String>, usize) {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { buttons, selected } => {
                Some((buttons.iter().map(|b| b.key.clone()).collect(), *selected))
            }
            _ => None,
        })
        .expect("the panel has a button bar")
}

/// Opens the panel the way the **menu row** does.
fn open_through_the_menu(app: &mut TerminalApp) -> bool {
    let menu = emuterra_ui::menu_bar::menu("Terminal").expect("the Terminal menu");
    let row = menu
        .entries
        .iter()
        .find(|e| e.label_key == "menu-terminal.shell-integration")
        .expect("the menu has the row");
    app.run_chrome_action_value("Shell integration…", row.action)
}

/// Puts the keyboard on the panel's **button bar**.
fn focus_the_buttons(app: &mut TerminalApp) {
    for _ in 0..3 {
        press(app, named(winit::keyboard::NamedKey::Tab));
    }
}

/// Presses the button with the given key.
fn press_button(app: &mut TerminalApp, key: &str) {
    focus_the_buttons(app);
    let (keys, selected) = buttons(app);
    let target = keys
        .iter()
        .position(|k| k == key)
        .unwrap_or_else(|| panic!("the panel has a `{key}` button: {keys:?}"));
    // The button bar steps with the arrows and **stops at both ends**, so the
    // walk is towards the target and not a fixed number of presses.
    let mut current = selected;
    while current > target {
        press(app, named(winit::keyboard::NamedKey::ArrowLeft));
        current -= 1;
    }
    while current < target {
        press(app, named(winit::keyboard::NamedKey::ArrowRight));
        current += 1;
    }
    press(app, named(winit::keyboard::NamedKey::Enter));
}

/// The command's own context, for the same settings file.
fn a_ctx(settings_path: &Path, yes: bool) -> emuterra_cli::Ctx {
    emuterra_cli::Ctx {
        settings_path: Some(settings_path.to_path_buf()),
        yes,
        ..emuterra_cli::Ctx::default()
    }
}

/// **The panel shows what `status` prints.**
#[test]
fn the_panel_shows_what_status_prints() {
    let fixture = Fixture::new();
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let mut app = an_app(fixture.env(), clipboard);

    // The command's own answer, over the same home and the same settings.
    let rows = emuterra_cli::cmd_shell_integration::statuses(
        &a_ctx(&fixture.settings_path(), false),
        fixture.home(),
    )
    .expect("the status");

    assert!(open_through_the_menu(&mut app), "the panel did not open");

    let items = list_items(&app, shell_integration_dialog::SHELLS_KEY);
    assert_eq!(
        items.len(),
        rows.len(),
        "one row per shell: {items:?} and {rows:?}"
    );
    for (item, row) in items.iter().zip(rows.iter()) {
        assert_eq!(item.0, row.shell, "the shells are in the same order");
        // The **same facts**, in the same words: the injection, the block,
        // the rc file and the backups.
        let block = if row.installed {
            emuterra_session::tr!("shell-integration.block-yes")
        } else {
            emuterra_session::tr!("shell-integration.block-no")
        };
        let expected = emuterra_session::tr!(
            "shell-integration.status",
            "mode" => row.injection.as_str(),
            "block" => block.as_str(),
            "path" => row.rc_file.as_str(),
            "backups" => row.backups.len().to_string().as_str()
        );
        assert_eq!(item.1, expected, "the panel says what `status` prints");
    }
}

/// ***Copy* puts the snippet on the clipboard.**
#[test]
fn copy_puts_the_snippet_on_the_clipboard() {
    let fixture = Fixture::new();
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let mut app = an_app(fixture.env(), clipboard.clone());

    assert!(open_through_the_menu(&mut app), "the panel did not open");
    press_button(&mut app, shell_integration_dialog::COPY);

    let text = clipboard.lock().expect("the clipboard").get_text();
    assert_eq!(
        text.expect("the clipboard holds the snippet"),
        remote_block(Shell::Bash),
        "the snippet is the one the command prints"
    );
}

/// ***Install* shows the diff, and it is **not** the default button.**
#[test]
fn install_shows_the_diff_and_is_not_the_default() {
    let fixture = Fixture::new();
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let mut app = an_app(fixture.env(), clipboard);

    assert!(open_through_the_menu(&mut app), "the panel did not open");

    // The **diff** is shown, before anything is pressed.
    let diff = list_items(&app, shell_integration_dialog::DIFF_KEY);
    let diff_text = diff
        .iter()
        .map(|(label, _)| label.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        diff_text.contains(emuterra_session::shell_integration::BLOCK_BEGIN),
        "the diff shows the block that would be written: {diff_text}"
    );

    // **Install is not the default button**, and the default button writes
    // nothing: a panel whose default writes to a file is a panel where a
    // stray `Enter` writes to a file.
    let (keys, selected) = buttons(&app);
    let install = keys
        .iter()
        .position(|k| k == shell_integration_dialog::INSTALL)
        .expect("the panel has an Install button");
    assert_ne!(selected, install, "Install is not the default: {keys:?}");
    assert_eq!(
        keys[selected],
        shell_integration_dialog::CLOSE,
        "the default is the harmless one: {keys:?}"
    );

    // And pressing it writes nothing at all.
    //
    // The foot is walked in the **Windows** order, so `Tab` into the foot
    // lands on *Install* — and the panel's own default is *Close*. Two
    // *Right* presses walk from *Install* to *Close*, and *Enter* then closes
    // the panel and writes nothing.
    focus_the_buttons(&mut app);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowRight));
    press(&mut app, named(winit::keyboard::NamedKey::ArrowRight));
    press(&mut app, named(winit::keyboard::NamedKey::Enter));
    assert!(
        !fixture.home().join(".bashrc").exists(),
        "the default button wrote to the rc file"
    );
}

/// **The panel and the command write the same bytes.**
#[test]
fn the_panel_and_the_cli_write_the_same_bytes() {
    let panel_side = Fixture::new();
    let cli_side = Fixture::new();
    // The **same settings file** for both: the block names the script it
    // points at, and the script lives beside the settings file — so the two
    // sides have to name the same script for the two blocks to be the same.
    let settings = panel_side.settings_path();

    // The command's half.
    let out = emuterra_cli::cmd_shell_integration::install(
        &a_ctx(&settings, true),
        Shell::Bash,
        cli_side.home(),
    );
    assert_eq!(out.code, 0, "the command installed it: {}", out.stderr);

    // The panel's half.
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let mut app = an_app(panel_side.env(), clipboard);
    assert!(open_through_the_menu(&mut app), "the panel did not open");
    press_button(&mut app, shell_integration_dialog::INSTALL);

    let from_the_command =
        std::fs::read(cli_side.home().join(".bashrc")).expect("the command wrote");
    let from_the_panel = std::fs::read(panel_side.home().join(".bashrc")).expect("the panel wrote");
    assert_eq!(
        from_the_command, from_the_panel,
        "the two wrote the same bytes"
    );
    assert!(
        String::from_utf8_lossy(&from_the_panel)
            .contains(emuterra_session::shell_integration::BLOCK_BEGIN),
        "and the bytes are the block"
    );
}

/// **The new menu row has its parity row**.
#[test]
fn the_new_menu_row_has_its_parity_row() {
    // The window's row: it is **built**, so the table has to answer for it.
    let menu = emuterra_ui::menu_bar::menu("Terminal").expect("the Terminal menu");
    let row = menu
        .entries
        .iter()
        .find(|e| e.label_key == "menu-terminal.shell-integration")
        .expect("the menu has the row");
    assert!(row.disabled_reason().is_none(), "the row is built");
    assert_eq!(
        row.action,
        emuterra_ui::chrome::ChromeAction::ShowShellIntegration,
        "the row is the shell-integration panel"
    );

    // The table's row: the parity table is read out of the command's own
    // test file, the same way the command's test reads the window's files.
    let table = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../emuterra-cli/tests/cli.rs"),
    )
    .expect("the parity table is readable");
    assert!(
        table.contains("label: \"Shell integration…\""),
        "the parity table names the row"
    );
    assert!(
        table.contains("command: &[\"shell-integration\"]"),
        "and the command it answers with"
    );
}
