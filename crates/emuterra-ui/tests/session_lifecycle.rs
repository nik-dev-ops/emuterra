//! **The lifecycle of a session in the window** .
//!
//! No host is dialled: the connector of these tests answers from memory, and
//! the "remote" transport is a scripted one.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::layout::{LayoutAxis, LayoutFile, NodeLayout, PaneOrigin, TabLayout};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::connect::ConnectTarget;
use emuterra_ui::layout::{LayoutConfig, RestoreConnect, StartTab};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};
use emuterra_ui::windows::RoutedOutcome;

const WINDOW: (u32, u32) = (1100, 720);

fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

fn an_app() -> TerminalApp {
    an_app_with_settings(&settings())
}

fn an_app_with_settings(settings: &emuterra_session::Settings) -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
}

fn layout_config() -> LayoutConfig {
    LayoutConfig {
        path: None,
        debounce_ms: 1000,
        restore_on_start: true,
        restore_connect: RestoreConnect::Placeholder,
        start_tab: StartTab::Last,
    }
}

/// The writes the window made, and the sink that records them.
fn a_sink() -> (Arc<Mutex<Vec<LayoutFile>>>, emuterra_ui::layout::LayoutSink) {
    let writes: Arc<Mutex<Vec<LayoutFile>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&writes);
    let sink: emuterra_ui::layout::LayoutSink = Box::new(move |file: &LayoutFile| {
        recorded.lock().expect("the lock").push(file.clone());
        Ok(())
    });
    (writes, sink)
}

/// A file with `locals` local tabs and one split tab of two hosts.
fn a_file(locals: usize) -> LayoutFile {
    let mut tabs: Vec<TabLayout> = (0..locals)
        .map(|_| TabLayout {
            focused: 0,
            custom_title: None,
            color: None,
            tree: NodeLayout::leaf("Local", PaneOrigin::Local { program: None }),
        })
        .collect();
    tabs.push(TabLayout {
        focused: 0,
        custom_title: None,
        color: None,
        tree: NodeLayout::split(
            LayoutAxis::Vertical,
            0.5,
            NodeLayout::leaf("web-1", PaneOrigin::host("web-1")),
            NodeLayout::leaf("web-2", PaneOrigin::host("web-2")),
        ),
    });
    LayoutFile::new(vec![emuterra_session::layout::WindowLayout { tabs }])
}

fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

fn plain(code: KeyCode) -> Key {
    key(code, false, false)
}

/// A deterministic source that cuts one output stream at a chosen byte
/// boundary, then reports that the transport has no more output.
struct BoundaryTransport {
    bytes: Vec<u8>,
    split: usize,
    cursor: usize,
}

impl Transport for BoundaryTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cursor == self.bytes.len() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let end = if self.cursor < self.split {
            self.split
        } else {
            self.bytes.len()
        };
        let n = buf.len().min(end - self.cursor);
        buf[..n].copy_from_slice(&self.bytes[self.cursor..self.cursor + n]);
        self.cursor += n;
        Ok(n)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

#[test]
fn osc_7_8_and_133_survive_every_native_pump_byte_boundary() {
    #[derive(Debug, PartialEq, Eq)]
    struct Facts {
        cwd: Option<emuterra_termcore::cwd::Cwd>,
        link: Option<(String, String)>,
        commands: Vec<emuterra_termcore::Command>,
    }

    let output = concat!(
        "\x1b]7;file:///tmp/native-lessons\x07",
        "\x1b]8;;https://example.invalid/lesson\x1b\\linked text\x1b]8;;\x1b\\\r\n",
        "\x1b]133;A\x1b\\$ \x1b]133;B\x1b\\echo native lessons",
        "\x1b]133;C\x1b\\\r\ndone\r\n\x1b]133;D;0\x1b\\"
    )
    .as_bytes()
    .to_vec();

    let facts = |split| {
        let transport = BoundaryTransport {
            bytes: output.clone(),
            split,
            cursor: 0,
        };
        let mut session = Session::from_transport(Box::new(transport), 80, 24);
        while session.pump().expect("native pump reads the stream") > 0 {}
        let grid = session.terminal().grid();
        Facts {
            cwd: grid.cwd().cloned(),
            link: grid
                .link_at_with_text(0, 0)
                .map(|(link, text)| (link.url.clone(), text)),
            commands: grid.commands(),
        }
    };

    let unsplit = facts(output.len());
    assert_eq!(
        unsplit.cwd.as_ref().map(|cwd| cwd.path.as_str()),
        Some("/tmp/native-lessons")
    );
    assert_eq!(
        unsplit.link.as_ref().map(|(url, _)| url.as_str()),
        Some("https://example.invalid/lesson")
    );
    assert!(
        unsplit
            .commands
            .iter()
            .any(|command| command.text == "echo native lessons"),
        "shell marks were not retained: {:?}",
        unsplit.commands
    );

    for split in 1..output.len() {
        assert_eq!(
            facts(split),
            unsplit,
            "output changed when split at byte {split}"
        );
    }
}

/// A scripted "remote" transport: it says what it is told to, ends when the
/// flag is raised, and counts nothing else.
struct Scripted {
    ended: Arc<AtomicBool>,
    greeting: Vec<u8>,
}

impl Transport for Scripted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.greeting.is_empty() {
            let n = self.greeting.len().min(buf.len());
            buf[..n].copy_from_slice(&self.greeting[..n]);
            self.greeting.drain(..n);
            return Ok(n);
        }
        if self.ended.load(Ordering::SeqCst) {
            return Ok(0);
        }
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }
    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }
    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }
    fn fault(&mut self) -> Option<String> {
        None
    }
    fn is_remote(&self) -> bool {
        true
    }
}

type TestConnector = Box<
    dyn Fn(&ConnectTarget, emuterra_ui::prompt::PromptBridge) -> Result<Session, String>
        + Send
        + Sync,
>;

/// A connector that records the targets it was asked for and answers with a
/// scripted remote session — or with a refusal when `fail` is raised.
fn a_connector(
    ended: Arc<AtomicBool>,
    fail: Arc<AtomicBool>,
) -> (Arc<Mutex<Vec<ConnectTarget>>>, TestConnector) {
    let calls: Arc<Mutex<Vec<ConnectTarget>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    let connector: TestConnector = Box::new(move |target, _bridge| {
        recorded.lock().expect("the lock").push(target.clone());
        if fail.load(Ordering::SeqCst) {
            return Err("connection refused".to_string());
        }
        Ok(Session::from_transport(
            Box::new(Scripted {
                ended: Arc::clone(&ended),
                greeting: b"welcome\r\n$ ".to_vec(),
            }),
            80,
            24,
        ))
    });
    (calls, connector)
}

/// A connector whose connect **never finishes**.
///
/// The window is left waiting for a session that does not come: the panel is
/// opened while the connect runs, and that is the state the panel has to
/// name. The connect thread sleeps and never answers — it is still there when
/// the test binary ends.
fn a_blocking_connector() -> (Arc<Mutex<Vec<ConnectTarget>>>, TestConnector) {
    let calls: Arc<Mutex<Vec<ConnectTarget>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    let connector: TestConnector = Box::new(move |target, _bridge| {
        recorded.lock().expect("the lock").push(target.clone());
        // The connect **runs**: it never answers, and the window waits.
        loop {
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    (calls, connector)
}

fn wait_until(app: &mut TerminalApp, mut done: impl FnMut(&mut TerminalApp) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.tick();
        if done(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    done(app)
}

fn grid_text(app: &TerminalApp) -> String {
    let grid = app.session().expect("a session").terminal().grid();
    (0..grid.rows())
        .map(|row| grid.viewport_row_text(row))
        .collect::<Vec<_>>()
        .join("\n")
}

// ── the layout survives the close ───────────────────────────────────────

/// The window with three tabs, a split among them, and a sink that records the
/// layout writes.
fn a_window_with_tabs() -> (TerminalApp, Arc<Mutex<Vec<LayoutFile>>>) {
    let (writes, sink) = a_sink();
    let mut app = an_app().with_layout(layout_config()).with_layout_sink(sink);
    let report = app.restore_layout(&a_file(2), RestoreConnect::Placeholder);
    assert_eq!(report.tabs, 3, "the three tabs came back");
    (app, writes)
}

/// What the router does when the loop ends: one more write of every window.
fn the_routers_last_write(app: &mut TerminalApp) {
    app.write_layout();
}

fn last_write_tabs(writes: &Arc<Mutex<Vec<LayoutFile>>>) -> Vec<TabLayout> {
    writes
        .lock()
        .expect("the lock")
        .last()
        .expect("the layout was written at least once")
        .windows[0]
        .tabs
        .clone()
}

#[test]
fn the_window_cross_leaves_the_layout_it_had() {
    let (mut app, writes) = a_window_with_tabs();
    let outcome = app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert_eq!(outcome, RoutedOutcome::Close);
    the_routers_last_write(&mut app);
    let tabs = last_write_tabs(&writes);
    assert_eq!(
        tabs.len(),
        3,
        "the close wrote the three tabs, not `tabs = []`"
    );
    assert!(
        matches!(tabs[2].tree, NodeLayout::Split { .. }),
        "and the split with them: {:?}",
        tabs[2].tree
    );
}

#[test]
fn ctrl_q_leaves_the_layout_it_had() {
    let (mut app, writes) = a_window_with_tabs();
    let action = app
        .press(key(KeyCode::Char('q'), true, false))
        .expect("Ctrl+Q is the quit");
    assert_eq!(action, Action::Quit);
    assert!(app.act(action), "the quit goes");
    the_routers_last_write(&mut app);
    assert_eq!(last_write_tabs(&writes).len(), 3);
}

#[test]
fn the_menus_quit_leaves_the_layout_it_had() {
    let (mut app, writes) = a_window_with_tabs();
    app.run_chrome_action_value("quit", emuterra_ui::chrome::ChromeAction::Quit);
    assert!(app.wants_to_close(), "the window asks to be closed");
    the_routers_last_write(&mut app);
    assert_eq!(last_write_tabs(&writes).len(), 3);
}

// ── one quit path ───────────────────────────────────────────────────────

#[test]
fn ctrl_q_asks_when_the_setting_says_so() {
    let (writes, sink) = a_sink();
    let mut app = an_app()
        .with_layout(layout_config())
        .with_layout_sink(sink)
        .with_confirm_close_with_sessions(true);
    let action = app
        .press(key(KeyCode::Char('q'), true, false))
        .expect("Ctrl+Q is the quit");
    assert!(!app.act(action), "the quit asked instead of going");
    assert!(app.modal_is_open(), "the question is on the screen");
    assert!(
        writes.lock().expect("the lock").is_empty(),
        "nothing was torn down"
    );
    assert!(app.pane_count() > 0, "the panes are still there");

    // Cancel is the default; Left moves to Close, Enter answers.
    assert!(app.press(plain(KeyCode::Left)).is_none());
    let answer = app.press(plain(KeyCode::Enter));
    assert_eq!(answer, Some(Action::Quit), "the answer is the quit");
    assert!(app.act(answer.expect("an action")), "and the quit goes");
}

#[test]
fn ctrl_q_does_not_ask_when_the_setting_says_no() {
    let mut app = an_app().with_confirm_close_with_sessions(false);
    let action = app
        .press(key(KeyCode::Char('q'), true, false))
        .expect("Ctrl+Q is the quit");
    assert!(app.act(action), "no question, the quit goes");
    assert!(!app.modal_is_open());
}

#[test]
fn confirm_quit_setting_disables_the_window_close_question() {
    let mut settings = settings();
    settings
        .set("ui.confirm_quit", "false")
        .expect("valid setting");
    let mut app = an_app_with_settings(&settings).with_confirm_close_with_sessions(true);
    let action = app
        .press(key(KeyCode::Char('q'), true, false))
        .expect("Ctrl+Q is the quit");
    assert!(app.act(action), "the setting makes the quit immediate");
    assert!(!app.modal_is_open(), "the window did not ask");
}

#[test]
fn the_menus_quit_asks_too() {
    let mut app = an_app().with_confirm_close_with_sessions(true);
    app.run_chrome_action_value("quit", emuterra_ui::chrome::ChromeAction::Quit);
    assert!(app.modal_is_open(), "the menu's Quit asks");
    assert!(
        !app.wants_to_close(),
        "and the window did not ask to close yet"
    );
}

/// The mouse's click on the panel's *Close* button closes — the keyboard's
/// `Left` + `Enter` did, the click did nothing .
#[test]
fn the_close_questions_button_answers_a_click() {
    let mut app = an_app().with_confirm_close_with_sessions(true);
    app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(app.modal_is_open(), "the question is on the screen");
    app.refresh_hits(WINDOW);
    let (ordinal, _, _) = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == "close")
        .expect("the panel has a Close button");
    let spot = app
        .hit_map()
        .modal_buttons
        .into_iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::ModalButton(ordinal))
        .expect("the Close button is in the hit map");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    let device = winit::event::DeviceId::dummy();
    app.on_window_event(winit::event::WindowEvent::CursorMoved {
        device_id: device,
        position: winit::dpi::PhysicalPosition::new(f64::from(at.0), f64::from(at.1)),
    });
    let outcome = app.on_window_event(winit::event::WindowEvent::MouseInput {
        device_id: device,
        state: winit::event::ElementState::Pressed,
        button: winit::event::MouseButton::Left,
    });
    assert_eq!(
        outcome,
        RoutedOutcome::Close,
        "the click on Close closes the window"
    );
}

// ── the close-tab chord ────────────────────────────────────────────────

#[test]
fn the_close_tab_chord_closes_the_help_page_and_not_the_session_behind_it() {
    let mut app = an_app();
    app.open_local_tab();
    let panes = app.pane_count();
    app.show_help_page();
    assert!(app.help_page_is_shown(), "the Help page is showing");
    let action = app
        .press(key(KeyCode::Char('w'), true, true))
        .expect("Ctrl+Shift+W is the close-tab chord");
    assert_eq!(action, Action::CloseTab);
    app.act(action);
    assert!(!app.help_page_is_shown(), "the page closed");
    assert_eq!(app.pane_count(), panes, "and no session went with it");
}

#[test]
fn closing_a_live_remote_tab_asks_when_the_setting_says_so() {
    let ended = Arc::new(AtomicBool::new(false));
    let (_calls, connector) = a_connector(Arc::clone(&ended), Arc::new(AtomicBool::new(false)));
    let mut app = an_app()
        .with_confirm_close_with_sessions(true)
        .on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    assert!(
        wait_until(&mut app, |a| a.pane_count() == 2),
        "the session opened"
    );
    let panes = app.pane_count();
    let action = app
        .press(key(KeyCode::Char('w'), true, true))
        .expect("the close-tab chord");
    app.act(action);
    assert!(app.modal_is_open(), "a live session asks first");
    assert_eq!(app.pane_count(), panes, "and is still there");
    // Left → Close, Enter.
    app.press(plain(KeyCode::Left));
    app.press(plain(KeyCode::Enter));
    assert_eq!(app.pane_count(), panes - 1, "the answer closed the tab");
}

#[test]
fn opening_a_split_pane_passes_its_grid_and_pixel_size_to_the_connector() {
    let mut app = an_app();
    app.set_window_size((816, 639));
    assert!(app.split_pane(emuterra_ui::split::SplitAxis::Vertical));
    let expected = app.active_ssh_window_size();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut app = app.on_open_session_with_size(move |_target, _bridge, size| {
        tx.send(size)
            .expect("the test is waiting for the connect size");
        Session::spawn_local(size.cols as u16, size.rows as u16).map_err(|e| e.to_string())
    });

    app.open_host_by_name("test.invalid")
        .expect("the connect starts");
    let actual = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("the connector receives the initial pane size");
    assert_eq!(actual, expected);
    assert!(actual.width_px.is_some() && actual.height_px.is_some());
}

// ── a failed connect has a tab ──────────────────────────────────────────

#[test]
fn a_failed_connect_opens_a_tab_that_says_why_and_retries_with_r() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    let tabs_before = app.tab_count();
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    assert!(
        wait_until(&mut app, |a| a.tab_count() == tabs_before + 1),
        "the failed connect has a tab"
    );
    let text = grid_text(&app);
    assert!(text.contains("127.0.0.1:1"), "the target is named: {text}");
    assert!(
        text.contains("connection refused"),
        "the reason is named: {text}"
    );
    // The tab says it is not connected; the tab of the first session is not
    // painted red because of it.
    let tabs = app.tab_titles();
    assert!(!tabs.last().expect("a tab").connected);
    // `R` dials the same target again, and this time it answers.
    fail.store(false, Ordering::SeqCst);
    app.press(plain(KeyCode::Char('r')));
    assert!(
        wait_until(&mut app, |a| a
            .tab_titles()
            .last()
            .is_some_and(|t| t.connected)),
        "the retry connected: {}",
        grid_text(&app)
    );
    let calls = calls.lock().expect("the lock");
    assert_eq!(calls.len(), 2, "two dials");
    assert_eq!(calls[0], calls[1], "the same target both times");
    assert_eq!(app.tab_count(), tabs_before + 1, "in the same tab");
}

// ── a dead connection looks dead ────────────────────────────────────────

#[test]
fn a_session_whose_channel_closed_says_so_and_reconnects_with_r() {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::new(AtomicBool::new(false)));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    assert!(wait_until(&mut app, |a| a
        .tab_titles()
        .last()
        .is_some_and(|t| t.connected)));
    assert!(wait_until(&mut app, |a| grid_text(a).contains("welcome")));

    // The server side goes away.
    ended.store(true, Ordering::SeqCst);
    assert!(
        wait_until(&mut app, |a| a
            .tab_titles()
            .last()
            .is_some_and(|t| !t.connected)),
        "the tab stopped looking alive"
    );
    let text = grid_text(&app);
    assert!(
        text.contains("stopped"),
        "the pane says the session stopped: {text}"
    );
    assert!(
        text.contains("welcome"),
        "the terminal keeps its last output and scrollback: {text}"
    );
    assert_eq!(
        app.tab_titles().last().expect("the remote tab").icon(),
        emuterra_ui::icons::IconId("warning"),
        "the disconnected tab has a visible warning icon"
    );
    assert!(
        app.note().contains("web-1"),
        "and the strip names it: {}",
        app.note()
    );

    // `R` brings it back, into the same tab.
    ended.store(false, Ordering::SeqCst);
    app.press(plain(KeyCode::Char('R')));
    assert!(
        wait_until(&mut app, |a| a
            .tab_titles()
            .last()
            .is_some_and(|t| t.connected)),
        "the reconnect did not come back"
    );
    assert_eq!(calls.lock().expect("the lock").len(), 2);
}

// ── the SFTP browser follows the session that shows ────────────────────

/// A lister of one folder that holds one file, named by the session it serves.
struct OneFile(&'static str);

impl emuterra_core::sftp::DirectoryLister for OneFile {
    fn list(
        &mut self,
        _path: &str,
    ) -> Result<emuterra_core::sftp::RemoteListing, emuterra_core::sftp::SftpFault> {
        Ok(emuterra_core::sftp::RemoteListing {
            entries: vec![emuterra_core::sftp::RemoteEntry {
                name: self.0.to_string(),
                kind: emuterra_core::sftp::RemoteEntryKind::File,
                size: 1,
                modified: None,
                uid: None,
                gid: None,
                permissions: None,
                target: None,
            }],
            truncated: false,
        })
    }
}

impl emuterra_core::sftp::RemoteFiles for OneFile {
    fn mkdir(&mut self, _path: &str) -> Result<(), emuterra_core::sftp::SftpFault> {
        Ok(())
    }
    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), emuterra_core::sftp::SftpFault> {
        Ok(())
    }
    fn remove(&mut self, _path: &str, _dir: bool) -> Result<(), emuterra_core::sftp::SftpFault> {
        Ok(())
    }
    fn set_permissions(
        &mut self,
        _path: &str,
        _mode: u32,
    ) -> Result<(), emuterra_core::sftp::SftpFault> {
        Ok(())
    }
    fn stat(
        &mut self,
        _path: &str,
    ) -> Result<emuterra_core::sftp::RemoteEntry, emuterra_core::sftp::SftpFault> {
        Err(emuterra_core::sftp::SftpFault::Other(
            "not scripted".to_string(),
        ))
    }
}

fn show_sftp_side_tab(app: &mut TerminalApp) {
    app.refresh_hits(WINDOW);
    let map = app.hit_map();
    let spot = map
        .side_tabs
        .iter()
        .find(|spot| {
            spot.hit == emuterra_ui::chrome::Hit::SideTab(emuterra_ui::chrome::SideTab::Sftp)
        })
        .expect("the SFTP side tab is on screen");
    app.click_at(
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert_eq!(app.side_tab(), emuterra_ui::chrome::SideTab::Sftp);
}

fn rows_named(app: &mut TerminalApp) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.tick();
        app.collect_sftp_events();
        let rows = app.sftp_rows();
        if !rows.is_empty() {
            return rows.into_iter().map(|r| r.name).collect();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Vec::new()
}

/// The browser opened on one tab is not the browser of every tab: on another
/// session it is that session's, and the first one comes back when its tab does
/// — with the channel it had .
#[test]
fn the_sftp_browser_follows_the_session_that_shows() {
    let ended = Arc::new(AtomicBool::new(false));
    let (_calls, connector) = a_connector(Arc::clone(&ended), Arc::new(AtomicBool::new(false)));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    assert!(wait_until(&mut app, |a| a.pane_count() == 2));
    let remote_tab = app.active_tab();

    // The side tab opens on the remote session, with its channel.
    show_sftp_side_tab(&mut app);
    app.open_sftp_pane_with(Box::new(OneFile("remote.txt")), Some("web-1".into()));
    assert_eq!(rows_named(&mut app), vec!["remote.txt".to_string()]);

    // Another tab (the first, a local shell) shows: the browser is not the
    // remote's any more.
    app.select_tab(remote_tab - 1);
    app.tick();
    assert!(
        app.sftp_rows().is_empty(),
        "the local tab has no remote side: {:?}",
        app.sftp_note()
    );

    // And back: the remote's browser is back, with its listing.
    app.select_tab(remote_tab);
    app.tick();
    assert_eq!(
        rows_named(&mut app),
        vec!["remote.txt".to_string()],
        "the remote session has its browser again"
    );
}

// ── The Retry / Reconnect button ──────────────────

/// Where `needle` is in the active pane's grid: viewport row and column.
fn find_in_grid(app: &TerminalApp, needle: &str) -> Option<(u16, u16)> {
    let grid = app.session().expect("a session").terminal().grid();
    (0..grid.rows()).find_map(|row| {
        grid.viewport_row_text(row)
            .find(needle)
            .map(|col| (row, col as u16))
    })
}

/// A click in the middle of the grid cell `(row, col)` of the first pane.
fn click_cell(app: &mut TerminalApp, row: u16, col: u16) {
    app.refresh_hits(WINDOW);
    let (cw, ch) = app.cell_size();
    let (ox, oy) = app.grid_origin();
    app.click_at(
        ox + (f32::from(col) + 0.5) * cw,
        oy + (f32::from(row) + 0.5) * ch,
    );
}

#[test]
fn a_failed_connect_pane_draws_a_retry_button_that_a_click_presses() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    let tabs_before = app.tab_count();
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    assert!(wait_until(&mut app, |a| a.tab_count() == tabs_before + 1));
    let (row, col) = find_in_grid(&app, "Retry").expect("a button labelled Retry is drawn");

    // A click on the button is the same action as `R`.
    fail.store(false, Ordering::SeqCst);
    click_cell(&mut app, row, col + 1);
    assert!(
        wait_until(&mut app, |a| a
            .tab_titles()
            .last()
            .is_some_and(|t| t.connected)),
        "the click on the button did not retry: {}",
        grid_text(&app)
    );
    assert_eq!(calls.lock().expect("the lock").len(), 2, "two dials");
    assert_eq!(app.tab_count(), tabs_before + 1, "in the same tab");
}

#[test]
fn the_retry_button_is_three_rows_tall_so_no_glyph_is_cut_at_its_bottom() {
    // A one-row reverse-video button cut the descender of `y` at its bottom edge. The
    // label's row has a reversed padding row above and below it; a click on either presses it,
    // a click two rows away does not.
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    // The failed connect's **plate**, not any text: the connect's own progress
    // line can be drawn before the failure arrives.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    let (row, col) = find_in_grid(&app, "Retry").expect("a button labelled Retry is drawn");
    {
        let grid = app.session().expect("a session").terminal().grid();
        for r in [row - 1, row, row + 1] {
            let cell = grid.cell(r, col + 1).expect("a cell");
            assert!(
                cell.attrs().inverse(),
                "row {r} of the button is not reversed"
            );
        }
        let beyond = grid.cell(row + 2, col + 1).expect("a cell");
        assert!(
            !beyond.attrs().inverse(),
            "the button is taller than three rows"
        );
    }
    click_cell(&mut app, row + 2, col + 1);
    for _ in 0..5 {
        app.tick();
    }
    assert_eq!(
        calls.lock().expect("the lock").len(),
        1,
        "two rows below is outside"
    );
    fail.store(false, Ordering::SeqCst);
    click_cell(&mut app, row + 1, col + 1);
    assert!(
        wait_until(&mut app, |a| a
            .tab_titles()
            .last()
            .is_some_and(|t| t.connected)),
        "a click on the lower padding row did not retry"
    );
}

#[test]
fn a_click_beside_the_retry_button_does_not_retry() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    // The failed connect's **plate**, not any text: the connect's own progress
    // line can be drawn before the failure arrives.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    let (row, col) = find_in_grid(&app, "Retry").expect("a button labelled Retry is drawn");
    // Far to the right of the button, on its own row.
    click_cell(&mut app, row, col + 40);
    for _ in 0..5 {
        app.tick();
    }
    assert_eq!(calls.lock().expect("the lock").len(), 1, "no second dial");
}

#[test]
fn a_restored_placeholder_pane_draws_a_connect_button_that_a_click_presses() {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::new(AtomicBool::new(false)));
    let mut app = an_app().on_open_session(connector);
    let report = app.restore_layout(&a_file(0), RestoreConnect::Placeholder);
    assert_eq!(report.panes, 2, "two placeholder panes");
    app.select_tab(app.tab_count() - 1);
    assert!(
        calls.lock().expect("the lock").is_empty(),
        "nothing dialled by itself"
    );
    let (row, col) = find_in_grid(&app, "Connect").expect("a button labelled Connect is drawn");
    // A click beside it does nothing.
    click_cell(&mut app, row, col + 40);
    assert!(calls.lock().expect("the lock").is_empty(), "no dial");

    click_cell(&mut app, row, col + 2);
    assert!(
        wait_until(&mut app, |_| !calls.lock().expect("the lock").is_empty()),
        "the click on the button did not connect: {}",
        grid_text(&app)
    );
}

#[test]
fn an_ended_session_pane_draws_a_reconnect_button_that_a_click_presses() {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::new(AtomicBool::new(false)));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    assert!(wait_until(&mut app, |a| grid_text(a).contains("welcome")));
    ended.store(true, Ordering::SeqCst);
    assert!(wait_until(&mut app, |a| a
        .tab_titles()
        .last()
        .is_some_and(|t| !t.connected)));
    let (row, col) = find_in_grid(&app, "Reconnect").expect("a button labelled Reconnect is drawn");

    ended.store(false, Ordering::SeqCst);
    click_cell(&mut app, row, col + 2);
    assert!(
        wait_until(&mut app, |a| a
            .tab_titles()
            .last()
            .is_some_and(|t| t.connected)),
        "the click on the button did not reconnect"
    );
    assert_eq!(calls.lock().expect("the lock").len(), 2);
}

#[test]
fn space_presses_the_button_like_r_and_enter() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    // The failed connect's **plate**, not any text: the connect's own progress
    // line can be drawn before the failure arrives.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    fail.store(false, Ordering::SeqCst);
    app.press(plain(KeyCode::Char(' ')));
    assert!(wait_until(&mut app, |a| a
        .tab_titles()
        .last()
        .is_some_and(|t| t.connected)));
    assert_eq!(calls.lock().expect("the lock").len(), 2);
}

// ── a failed connect's status is short, and its full text is kept ───────

#[test]
fn a_refused_host_key_is_short_in_the_status_strip_and_whole_in_its_tab() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (_calls, connector) = a_connector(ended, fail);
    // A connector that refuses the way a declined changed host key does.
    let refusing: TestConnector = Box::new(move |_target, _bridge| {
        Err(
            "Host key changed since it was last accepted: HOST KEY CHANGED for 127.0.0.1:2222 \
             (recorded in known_hosts:12)"
                .to_string(),
        )
    });
    drop(connector);
    let mut app = an_app().on_open_session(refusing);
    app.open_host_by_name("127.0.0.1:2222")
        .expect("the connect starts");
    // The failed connect's **plate**, not any text: the refusal's own text
    // arrives with the plate, and the note with it.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    let note = app.note().to_string();
    assert!(
        note.chars().count() < 80,
        "the strip's sentence is short: {note}"
    );
    assert!(
        note.contains("host key changed"),
        "and says what happened: {note}"
    );
    assert!(
        !note.contains("known_hosts:12"),
        "the long text is not in the strip: {note}"
    );
    assert!(
        grid_text(&app).contains("known_hosts:12"),
        "the whole text is on the failed connection's own tab: {}",
        grid_text(&app)
    );
    assert!(
        app.notices()
            .iter()
            .any(|n| n.text.contains("known_hosts:12")),
        "and in a notice"
    );
}

#[test]
fn a_failed_connect_pane_is_laid_out_at_its_final_size_on_the_first_frame() {
    // The plate was written at the placeholder's 80x24, the pane was
    // resized to the window's grid *before* the button's source was recorded, so the plate
    // was never rewritten at the final width. And the state change must ask for a frame by
    // itself, without an input event.
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (_calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    app.set_window_size(WINDOW);
    app.refresh_hits(WINDOW);
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    let asked = app.redraw_requests();
    // Wait for the plate itself, not for any text: under a loaded machine the first text in
    // the pane can be the connect's own progress line, drawn before the failure arrives.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    assert!(
        app.redraw_requests() > asked,
        "a connect that failed asked for no frame"
    );
    let (row, col) = find_in_grid(&app, "Retry").expect("a button labelled Retry is drawn");
    let grid = app.session().expect("a session").terminal().grid();
    assert!(grid.cols() > 80, "the pane was not resized to the window");
    for r in [row - 1, row, row + 1] {
        let cell = grid.cell(r, col + 1).expect("a cell");
        assert!(
            cell.attrs().inverse(),
            "row {r} of the plate is not reversed"
        );
    }
    assert!(
        col >= 2,
        "the plate touches the left edge on the first frame"
    );
}

#[test]
fn the_sftp_panel_of_a_failed_remote_session_says_it_is_not_connected() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (_calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    // The failed connect's **plate**, not any text: until the failure is drawn
    // the pane is still a local one, and the panel says so.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    app.open_sftp_pane();
    let note = app.sftp_note();
    assert_eq!(
        note,
        emuterra_session::tr!("empty-states.sftp-not-connected")
    );
    assert!(!note.contains("local"), "{note}");
}

/// The Files page's remote pane of a remote session that is not
/// connected says so, like the SFTP side panel — and not "no remote side".
#[test]
fn the_files_page_of_a_failed_remote_session_says_it_is_not_connected() {
    let ended = Arc::new(AtomicBool::new(false));
    let fail = Arc::new(AtomicBool::new(true));
    let (_calls, connector) = a_connector(Arc::clone(&ended), Arc::clone(&fail));
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("127.0.0.1:1")
        .expect("the connect starts");
    // The failed connect's **plate**, not any text: until the failure is drawn
    // the pane is still a local one, and the page says so.
    assert!(wait_until(&mut app, |a| find_in_grid(a, "Retry").is_some()));
    app.open_files_tab();
    let page = app.files_page_model().expect("the Files page model");
    let empty = page.remote_empty.expect("the remote pane is empty");
    assert_eq!(
        empty.sentence,
        emuterra_session::tr!("empty-states.sftp-not-connected")
    );
    assert!(!empty.sentence.contains("local"), "{}", empty.sentence);
}

/// The connect runs on a worker thread and the panel can be opened while it
/// runs: the panel said *"there is no remote side — this session is local"*,
/// and a pane opened from a host is never local.
#[test]
fn the_sftp_panel_of_a_connecting_session_says_it_is_connecting() {
    let (_calls, connector) = a_blocking_connector();
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    // The connect is **running**: the window is waiting for the session, and
    // the panel is opened while it waits.
    assert!(
        wait_until(&mut app, |a| a.note().contains("web-1")),
        "the status strip does not name the connect: {}",
        app.note()
    );
    app.open_sftp_pane();
    let note = app.sftp_note();
    assert_eq!(
        note,
        emuterra_session::tr!("empty-states.sftp-connecting"),
        "the panel does not say that the session is connecting"
    );
    assert!(!note.contains("local"), "{note}");
}

/// The **Files page**'s remote pane says the same words as the SFTP
/// side panel — the three states are one answer in both places.
#[test]
fn the_files_page_of_a_connecting_session_says_it_is_connecting() {
    let (_calls, connector) = a_blocking_connector();
    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    app.open_files_tab();
    let page = app.files_page_model().expect("the Files page model");
    let empty = page.remote_empty.expect("the remote pane is empty");
    assert_eq!(
        empty.sentence,
        emuterra_session::tr!("empty-states.sftp-connecting"),
        "the page does not say that the session is connecting"
    );
    assert!(!empty.sentence.contains("local"), "{}", empty.sentence);
}

/// The server is the crate's own in-process one over an in-memory channel — no
/// host and no network — and the session rides it the way a real SSH session
/// rides its own connection.
#[test]
fn the_sftp_panel_opened_while_connecting_attaches_to_the_session_that_arrives() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let root = dir.path().join("srv");
    std::fs::create_dir_all(&root).expect("the server's folder");
    std::fs::write(root.join("remote.txt"), b"hello").expect("the server's file");
    let (client_side, server_side) = tokio::io::duplex(1024 * 1024);
    let server = emuterra_sshfs::test_server::TestServer::new(root.clone(), Default::default());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime for the server");
    runtime.spawn(server.serve(server_side));

    let ended = Arc::new(AtomicBool::new(false));
    // The gate: the connect waits at it, and the panel is opened while it
    // waits.
    let gate = Arc::new(AtomicBool::new(false));
    let waiting = Arc::clone(&gate);
    let channel = Arc::new(Mutex::new(Some(client_side)));
    let connector: TestConnector = Box::new(move |_target, _bridge| {
        while !waiting.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let side = channel
            .lock()
            .expect("the lock")
            .take()
            .expect("the channel");
        let mut session = Session::from_transport(
            Box::new(Scripted {
                ended: Arc::clone(&ended),
                greeting: b"welcome\r\n$ ".to_vec(),
            }),
            80,
            24,
        );
        // The session's **own** SFTP channel: the browser rides it.
        session.attach_sftp_stream(emuterra_sshcore::ChannelStream::new(side));
        Ok(session)
    });

    let mut app = an_app().on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    show_sftp_side_tab(&mut app);
    assert_eq!(
        app.sftp_note(),
        emuterra_session::tr!("empty-states.sftp-connecting"),
        "the panel does not say that the session is connecting"
    );

    // The connect finishes.
    gate.store(true, Ordering::SeqCst);
    assert!(
        wait_until(&mut app, |a| a.tab_count() == 2),
        "the session's tab is not there"
    );

    // And the panel lists the files of the session that arrived.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut rows: Vec<String> = Vec::new();
    while Instant::now() < deadline {
        app.tick();
        app.collect_sftp_events();
        rows = app.sftp_rows().into_iter().map(|row| row.name).collect();
        if !rows.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        rows,
        vec!["remote.txt".to_string()],
        "the panel did not attach to the session that arrived"
    );
}

/// A failed bookmark connect names the **real** `user@host:port`, with the
/// bookmark's name beside it — not `user@<bookmark name>:port`.
#[test]
fn a_failed_bookmark_connect_names_the_real_host() {
    let target = ConnectTarget {
        name: "web-1".to_string(),
        port: Some(2294),
        user: Some("user".to_string()),
        policy: None,
        command_line: vec![("Hostname".to_string(), "192.0.2.10".to_string())],
    };
    let (address, name) = emuterra_ui::connect::failure_target(Some(&target), "web-1");
    assert_eq!(address, "user@192.0.2.10:2294");
    assert_eq!(name.as_deref(), Some("web-1"));

    let plain = ConnectTarget::named("web-2");
    let (address, name) = emuterra_ui::connect::failure_target(Some(&plain), "web-2");
    assert_eq!((address.as_str(), name), ("web-2", None));
}

// ── CODE-A-1: an answer for a pane that is gone ──────────────────────────────

/// A file with **one** tab that holds **two** host panes, side by side.
fn a_file_of_two_hosts() -> LayoutFile {
    LayoutFile::new(vec![emuterra_session::layout::WindowLayout {
        tabs: vec![TabLayout {
            focused: 0,
            custom_title: None,
            color: None,
            tree: NodeLayout::split(
                LayoutAxis::Vertical,
                0.5,
                NodeLayout::leaf("web-1", PaneOrigin::host("web-1")),
                NodeLayout::leaf("web-2", PaneOrigin::host("web-2")),
            ),
        }],
    }])
}

/// A connector that answers **only** when `release` is raised: the connect
/// stays in flight while the window is changed under it.
fn a_gated_connector(
    ended: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
) -> (Arc<Mutex<Vec<ConnectTarget>>>, TestConnector) {
    let calls: Arc<Mutex<Vec<ConnectTarget>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    let connector: TestConnector = Box::new(move |target, _bridge| {
        recorded.lock().expect("the lock").push(target.clone());
        while !release.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(Session::from_transport(
            Box::new(Scripted {
                ended: Arc::clone(&ended),
                greeting: b"welcome\r\n$ ".to_vec(),
            }),
            80,
            24,
        ))
    });
    (calls, connector)
}

/// A window with two restored host panes, the **second** of which asked for
/// its connect and is still waiting for the answer.
fn a_window_waiting_for_the_second_pane(
    release: &Arc<AtomicBool>,
) -> (TerminalApp, emuterra_ui::pane_tree::PaneId) {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, connector) = a_gated_connector(ended, Arc::clone(release));
    let mut app = an_app()
        .with_layout(layout_config())
        .on_open_session(connector);
    let report = app.restore_layout(&a_file_of_two_hosts(), RestoreConnect::Placeholder);
    assert_eq!(report.panes, 2, "the two host panes came back");
    assert_eq!(
        app.pane_host_names(),
        vec![Some("web-1".to_string()), Some("web-2".to_string())],
        "in the order the file holds them"
    );
    let connecting = app.pane_id(1).expect("the second pane's identity");
    assert!(app.connect_placeholder(1), "the placeholder asked for it");
    assert!(
        wait_until(&mut app, |_| calls.lock().expect("the lock").len() == 1),
        "the connect was asked for"
    );
    (app, connecting)
}

/// Closing the pane **above** the one that is connecting must not make the
/// answer panic, and must not fill the pane that took its place.
///
/// The pending connect remembers the pane by **identity**: the panes above a
/// closed one shift down, and an index that outlives the pane it named points
/// at another terminal (or past the end).
#[test]
fn reconnect_completion_after_closing_another_pane_does_not_panic() {
    let release = Arc::new(AtomicBool::new(false));
    let (mut app, connecting) = a_window_waiting_for_the_second_pane(&release);

    // The pane above it closes **while the connect is in flight**.
    assert!(app.close_pane(0), "the pane above was closed");
    assert_eq!(app.pane_count(), 1);
    assert_eq!(
        app.pane_id(0),
        Some(connecting),
        "the pane that asked is the one that is left"
    );
    let tabs = app.tab_count();

    // The answer arrives.
    release.store(true, Ordering::SeqCst);
    assert!(
        wait_until(&mut app, |a| a.pane_contains(0, "welcome")),
        "the answer did not fill the pane that asked: {:?}",
        app.pane_host_names()
    );
    assert_eq!(
        app.pane_host_names(),
        vec![Some("web-2".to_string())],
        "the answer went into another pane"
    );
    assert_eq!(app.tab_count(), tabs, "the answer opened a tab of its own");
}

/// Closing the pane that is **connecting** drops the answer: the session it
/// opened closes with it, and nothing else is written.
#[test]
fn closing_the_connecting_pane_drops_the_answer() {
    let release = Arc::new(AtomicBool::new(false));
    let (mut app, _connecting) = a_window_waiting_for_the_second_pane(&release);

    assert!(app.close_pane(1), "the connecting pane was closed");
    assert_eq!(app.pane_count(), 1);
    let tabs = app.tab_count();

    // The answer arrives for a pane that is gone.
    release.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        app.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !app.pane_contains(0, "welcome"),
        "the answer filled the pane that took the closed one's place"
    );
    assert_eq!(app.pane_count(), 1, "the answer opened a pane");
    assert_eq!(app.tab_count(), tabs, "the answer opened a tab");
}

// ── Automatic reconnect: what stops it ───────────────────────────────────────

/// A window that reconnects by itself at once, with one host session whose
/// link the test can end. `later` answers every connect after the first.
fn a_reconnecting_window(
    ended: Arc<AtomicBool>,
    exit: Option<u32>,
    later: fn(emuterra_ui::prompt::PromptBridge) -> String,
) -> (Arc<AtomicUsize>, TerminalApp) {
    let mut settings = settings();
    for (key, value) in [
        ("ssh.auto_reconnect", "true"),
        ("ssh.reconnect_base_ms", "1"),
        ("ssh.reconnect_max_ms", "1"),
    ] {
        settings.set(key, value).expect("the setting");
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let connector: TestConnector = Box::new(move |_target, bridge| {
        if counted.fetch_add(1, Ordering::SeqCst) > 0 {
            return Err(later(bridge));
        }
        let scripted = Scripted {
            ended: Arc::clone(&ended),
            greeting: b"welcome\r\n$ ".to_vec(),
        };
        Ok(Session::from_transport(
            Box::new(Exiting { scripted, exit }),
            80,
            24,
        ))
    });
    let mut app = an_app_with_settings(&settings)
        .with_settings(&settings)
        .on_open_session(connector);
    app.open_host_by_name("web-1").expect("the connect starts");
    assert!(wait_until(&mut app, |a| a.tab_count() == 2));
    (calls, app)
}

/// [`Scripted`] whose program also said how it ended.
struct Exiting {
    scripted: Scripted,
    exit: Option<u32>,
}

impl Transport for Exiting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.scripted.read(buf)
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.scripted.write(bytes)
    }
    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        self.scripted.resize(cols, rows)
    }
    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }
    fn fault(&mut self) -> Option<String> {
        None
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn exit_status(&self) -> Option<u32> {
        self.exit
    }
}

/// Ticks for long enough that a retry which was going to happen has happened.
fn let_retries_run(app: &mut TerminalApp) {
    let until = Instant::now() + Duration::from_millis(200);
    while Instant::now() < until {
        app.tick();
        std::thread::yield_now();
    }
}

fn stop_the_session(app: &mut TerminalApp, ended: &AtomicBool) {
    let title = emuterra_session::tr!("session.stopped-note", "name" => "web-1");
    ended.store(true, Ordering::SeqCst);
    assert!(wait_until(app, |a| a.note() == title), "{}", app.note());
}

#[test]
fn esc_on_the_reconnect_banner_stops_the_retries_and_r_starts_them() {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, mut app) =
        a_reconnecting_window(Arc::clone(&ended), None, |_| "refused".to_string());
    stop_the_session(&mut app, &ended);
    app.press(plain(KeyCode::Escape));
    let_retries_run(&mut app);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "a dismissed pane dialled");
    app.press(plain(KeyCode::Char('r')));
    assert!(wait_until(&mut app, |_| calls.load(Ordering::SeqCst) > 2));
}

#[test]
fn a_cancelled_question_stops_the_retries() {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, mut app) = a_reconnecting_window(Arc::clone(&ended), None, |bridge| {
        bridge.ask(emuterra_ui::prompt::PromptRequest::VaultUnlock {
            path: "vault".to_string(),
            create: false,
            last_error: None,
            reason: None,
        });
        "not signed in".to_string()
    });
    stop_the_session(&mut app, &ended);
    assert!(wait_until(&mut app, |a| a.open_prompt_id().is_some()));
    app.window_press(plain(KeyCode::Escape));
    let_retries_run(&mut app);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "the question came back");
    assert_eq!(app.open_prompt_id(), None);
}

#[test]
fn a_shell_that_ended_with_a_status_is_not_reconnected_by_itself() {
    let ended = Arc::new(AtomicBool::new(false));
    let (calls, mut app) =
        a_reconnecting_window(Arc::clone(&ended), Some(0), |_| "refused".to_string());
    stop_the_session(&mut app, &ended);
    let_retries_run(&mut app);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
