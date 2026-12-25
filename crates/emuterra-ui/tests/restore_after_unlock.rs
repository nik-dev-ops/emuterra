//! **A restored host that waits on the vault comes back, or says why not**.
//!
//! The window restores a host pane as a placeholder and, with
//! `general.restore_connect = connect`, dials it. The saved password is in the
//! vault, the vault is locked, so the connect worker asks for the master password
//! through the prompt bridge. These tests drive that whole path: a real vault
//! file in a temporary directory, the product's `open_with_known_hosts_size`,
//! the fixture's loopback SSH server and fictional names. No real vault,
//! keychain or host is touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_secrets::{Secret, SecretKey, SecretStore, Vault, VaultStore};
use emuterra_session::layout::{LayoutAxis, LayoutFile, NodeLayout, PaneOrigin, TabLayout};
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, ServerOptions};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::layout::RestoreConnect;
use emuterra_ui::session::Session;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const BOUND: Duration = Duration::from_secs(15);
const ALIAS: &str = "fixture";
const SECOND_ALIAS: &str = "fixture-two";
const PASSWORD: &str = "fixture-password";
const MASTER: &str = "master-for-the-test-vault";
const GREETING: &str = "fixture server";

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-restore-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Everything one test needs: a server, the fixture's files and a vault file that
/// holds the server's password under the key the connect reads.
struct World {
    _dir: TempDir,
    _runtime: Runtime,
    config: PathBuf,
    vault: PathBuf,
}

impl World {
    fn new(tag: &str, saved_password: &str) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let host_key = ed25519_key();
        let client_key = ed25519_key();
        let listener = runtime
            .block_on(TcpListener::bind(("127.0.0.1", 0)))
            .expect("a listener");
        let port = listener.local_addr().expect("the address").port();
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host_key.clone(),
                password: Some(PASSWORD.to_string()),
                authorized_keys: vec![client_key.public_key().clone()],
                greeting: Some(format!("{GREETING}: crossed a real connection.\r\n")),
                ..Default::default()
            },
            listener,
        ));
        std::mem::forget(server);
        let files = write_fixture(&dir.0, port, "tester", &host_key, &client_key)
            .expect("the fixture files are written");
        // A second alias for the same server, so two restored panes dial two names.
        let text = std::fs::read_to_string(&files.password_config).expect("the configuration");
        let second = text.replace(&format!("Host {ALIAS}"), &format!("Host {SECOND_ALIAS}"));
        let config = dir.0.join("two-hosts.config");
        std::fs::write(&config, format!("{text}\n{second}")).expect("the configuration");
        let vault = dir.0.join("vault.dat");
        let mut v = Vault::create(vault.clone(), MASTER).expect("a vault");
        v.set(
            &SecretKey::ssh("127.0.0.1", port, "tester"),
            &Secret::new(saved_password),
        )
        .expect("the password is saved");
        v.save().expect("the vault is written");
        let _ = config_value(&config);
        Self {
            _dir: dir,
            _runtime: runtime,
            config,
            vault,
        }
    }
}

/// A window whose store is a **locked** vault file asking through the window's
/// own prompt bridge, and whose connector is the product's.
fn a_window(world: &World) -> TerminalApp {
    let mut app = a_window_recording(world, Arc::new(std::sync::Mutex::new(Vec::new())));
    app.set_window_size((816, 639));
    app
}

/// As [`a_window`], and every window size a connect was asked for is recorded.
fn a_window_recording(world: &World, sizes: Arc<std::sync::Mutex<Vec<(u32, u32)>>>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let (bridge, inbox) = emuterra_ui::prompt::prompt_channel();
    let store: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
        world.vault.clone(),
        emuterra_secrets::SERVICE_SSH,
        Arc::new(emuterra_ui::connect::BridgeUnlocker::new(bridge.clone())),
    ));
    let passwords = emuterra_ui::connect::PasswordSetup {
        store,
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
        )),
    };
    let app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_prompt_channel((bridge, inbox))
    .with_layout(emuterra_ui::layout::LayoutConfig {
        path: None,
        debounce_ms: 1000,
        restore_on_start: true,
        restore_connect: RestoreConnect::Connect,
        start_tab: emuterra_ui::layout::StartTab::Last,
    });
    let config = world.config.clone();
    app.on_open_session_with_size(move |target, bridge, size| {
        sizes.lock().expect("sizes").push((size.cols, size.rows));
        emuterra_ui::connect::open_with_known_hosts_size(
            target,
            &config,
            &passwords,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
            size,
        )
        .map_err(|e| e.to_string())
        .and_then(|opened| {
            let mut session = Session::from_ssh(opened.session, size.cols as u16, size.rows as u16)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            Ok(session)
        })
    })
}

fn file_with_hosts(names: &[&str]) -> LayoutFile {
    let mut tabs = Vec::new();
    for name in names {
        tabs.push(TabLayout {
            focused: 0,
            tree: NodeLayout::leaf(*name, PaneOrigin::host(*name)),
            custom_title: None,
            color: None,
        });
    }
    let _ = LayoutAxis::Vertical;
    LayoutFile::new(vec![emuterra_session::layout::WindowLayout { tabs }])
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; note {:?}, panel {:?}, panes {}",
            app.note(),
            app.modal_lines(),
            (0..app.pane_count())
                .map(|i| pane_text(app, i))
                .collect::<Vec<_>>()
                .join("|")
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn pane_text(app: &TerminalApp, index: usize) -> String {
    let mut out = String::new();
    for text in [
        "",
        GREETING,
        "not connected",
        "could not connect",
        "Details",
    ] {
        if !text.is_empty() && app.pane_contains(index, text) {
            out.push_str(text);
            out.push(';');
        }
    }
    out
}

fn type_into_panel(app: &mut TerminalApp, text: &str) {
    for c in text.chars() {
        assert!(app.modal_press(key(KeyCode::Char(c))), "a character");
    }
    assert!(app.modal_press(key(KeyCode::Enter)), "Enter answers");
}

fn is_vault_panel(app: &TerminalApp) -> bool {
    app.modal_is_open()
        && app.modal_title()
            == emuterra_session::i18n::Translator::for_language("en").t("vault-dialog.title")
}

#[test]
fn a_restored_host_connects_by_itself_after_the_vault_is_unlocked() {
    let world = World::new("one", PASSWORD);
    let mut app = a_window(&world);
    let report = app.restore_layout(&file_with_hosts(&[ALIAS]), RestoreConnect::Connect);
    assert_eq!(report.connected, 1);
    wait_until(&mut app, "the vault panel did not open", is_vault_panel);
    type_into_panel(&mut app, MASTER);
    let pane = app.pane_count() - 1;
    wait_until(
        &mut app,
        "the restored pane never showed the server",
        |app| app.pane_contains(pane, GREETING),
    );
    assert!(!app.modal_is_open());
}

/// The window is **not open yet** when the layout is restored (the restore runs
/// in the wiring, before the first frame), so the connect asks for a PTY with no
/// window to measure. The PTY must not be one cell, and the pane must be brought
/// to its real size once the session arrives.
#[test]
fn a_restored_session_is_at_the_panes_size_and_not_at_one_cell() {
    let world = World::new("size", PASSWORD);
    let sizes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut app = a_window_recording(&world, Arc::clone(&sizes));
    // Restored before the window has a size, as the wiring does it.
    app.restore_layout(&file_with_hosts(&[ALIAS]), RestoreConnect::Connect);
    wait_until(&mut app, "the vault panel did not open", is_vault_panel);
    let asked = sizes.lock().expect("sizes").clone();
    assert!(
        asked.iter().all(|(cols, rows)| *cols >= 20 && *rows >= 5),
        "the connect asked for a PTY of {asked:?} while no window had a size"
    );
    // The window opens and is sized while the vault panel is up.
    app.set_window_size((816, 639));
    app.toggle_sidebar();
    app.toggle_sidebar();
    type_into_panel(&mut app, MASTER);
    let pane = app.pane_count() - 1;
    wait_until(
        &mut app,
        "the restored pane never showed the server",
        |app| app.pane_contains(pane, GREETING),
    );
    let grid = app.applied_grid()[pane];
    let session = app.session().expect("the active session");
    let cells = (
        session.terminal().grid().cols(),
        session.terminal().grid().rows(),
    );
    assert_eq!(
        cells, grid,
        "the pane's session is at {cells:?} and the pane is {grid:?}: the remote screen is a one-cell blank"
    );
}

/// Several restored hosts wait on **one** question, and all resume when it is
/// answered.
#[test]
fn two_restored_hosts_share_one_vault_prompt_and_both_connect() {
    let world = World::new("two", PASSWORD);
    let mut app = a_window(&world);
    let report = app.restore_layout(
        &file_with_hosts(&[ALIAS, SECOND_ALIAS]),
        RestoreConnect::Connect,
    );
    assert_eq!(report.connected, 2);
    wait_until(&mut app, "the vault panel did not open", is_vault_panel);
    type_into_panel(&mut app, MASTER);
    wait_until(
        &mut app,
        "both restored panes did not show the server",
        |app| {
            (0..app.pane_count())
                .filter(|i| app.pane_contains(*i, GREETING))
                .count()
                == 2
        },
    );
    // Nothing asked a second time.
    for _ in 0..20 {
        app.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !app.modal_is_open(),
        "a second question: {:?}",
        app.modal_lines()
    );
}

/// A wrong master password is asked again, and the connect that waits keeps
/// waiting.
#[test]
fn a_wrong_master_password_asks_again_and_the_restored_host_keeps_waiting() {
    let world = World::new("wrong", PASSWORD);
    let mut app = a_window(&world);
    app.restore_layout(&file_with_hosts(&[ALIAS]), RestoreConnect::Connect);
    wait_until(&mut app, "the vault panel did not open", is_vault_panel);
    type_into_panel(&mut app, "not-the-master");
    // The panel is asked again (it is the same title, now with the refusal), and
    // the pane is still the placeholder: waiting, not blank, not failed.
    let mut asked_again = false;
    let deadline = Instant::now() + BOUND;
    while Instant::now() < deadline {
        app.tick();
        if is_vault_panel(&app)
            && app
                .modal_lines()
                .join("\n")
                .contains("wrong master password")
        {
            asked_again = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        asked_again,
        "the panel did not ask again: {:?}",
        app.modal_lines()
    );
    let pane = app.pane_count() - 1;
    assert!(app.pane_contains(pane, "not connected"));
    type_into_panel(&mut app, MASTER);
    wait_until(
        &mut app,
        "the restored pane never showed the server",
        |app| app.pane_contains(pane, GREETING),
    );
}

/// Dismissing the vault panel never leaves a blank pane: the connect goes on
/// without the vault and, when nothing else can answer, the pane says it could
/// not connect, with the reason and a way to retry.
#[test]
fn cancelling_the_vault_panel_leaves_a_sentence_in_every_restored_pane() {
    let world = World::new("cancel", PASSWORD);
    let mut app = a_window(&world);
    app.restore_layout(
        &file_with_hosts(&[ALIAS, SECOND_ALIAS]),
        RestoreConnect::Connect,
    );
    wait_until(&mut app, "the vault panel did not open", is_vault_panel);
    // Dismiss every question that comes (the vault, then the password panel).
    let deadline = Instant::now() + BOUND;
    let mut dismissed = 0;
    loop {
        app.tick();
        if app.modal_is_open() {
            assert!(app.modal_press(key(KeyCode::Escape)), "Escape dismisses");
            dismissed += 1;
        } else if (0..app.pane_count()).all(|i| app.pane_contains(i, "Could not connect")) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "after {dismissed} dismissals the panes say {:?}",
            (0..app.pane_count())
                .map(|i| pane_text(&app, i))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    for i in 0..app.pane_count() {
        assert!(app.pane_contains(i, "Retry"), "pane {i} offers Retry");
    }
}

/// A saved password the server refuses is a visible state too: the window asks
/// for the password and, dismissed, the pane says why.
#[test]
fn a_saved_password_the_server_refuses_ends_in_a_visible_failure() {
    let world = World::new("refused", "a-stale-password");
    let mut app = a_window(&world);
    app.restore_layout(&file_with_hosts(&[ALIAS]), RestoreConnect::Connect);
    wait_until(&mut app, "the vault panel did not open", is_vault_panel);
    type_into_panel(&mut app, MASTER);
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        if app.modal_is_open() && !is_vault_panel(&app) {
            assert!(app.modal_press(key(KeyCode::Escape)));
        }
        if app.pane_contains(app.pane_count() - 1, "Could not connect") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "panel {:?} pane {:?}",
            app.modal_lines(),
            pane_text(&app, app.pane_count() - 1)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The placeholder's **Connect** button is the product's primary button (the
/// theme's `accent` fill, `text_on_accent` on it), not the terminal's own grey
/// reverse video, and a pane that is only a sentence and a button shows no caret.
#[test]
fn the_placeholders_connect_button_is_the_primary_button_and_shows_no_caret() {
    let world = World::new("button", PASSWORD);
    let mut app = a_window(&world);
    app.restore_layout(&file_with_hosts(&[ALIAS]), RestoreConnect::Placeholder);
    let chrome =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let accent = emuterra_termcore::Color::Rgb(
        byte(chrome.accent[0]),
        byte(chrome.accent[1]),
        byte(chrome.accent[2]),
    );
    let session = app.session().expect("the restored pane is active");
    let grid = session.terminal().grid();
    let (row, col) = (0..grid.rows())
        .find_map(|row| {
            grid.viewport_row_text(row)
                .find("Connect")
                .map(|c| (row, c as u16))
        })
        .expect("a Connect button is drawn");
    let cell = grid.cell(row, col + 1).expect("a cell of the button");
    assert!(cell.attrs().inverse(), "the button is a block");
    assert_eq!(cell.fg(), accent, "the block is the accent fill");
    assert!(
        col >= 2,
        "the button starts after the two-column margin, not on the first column: {col}"
    );
    assert!(
        !grid.modes().cursor_visible,
        "a caret under a button of a pane that is not connected reads as a live blank terminal"
    );
}
