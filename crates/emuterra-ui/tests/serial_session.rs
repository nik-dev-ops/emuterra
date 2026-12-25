//! The **serial session in the window**.
//!
//! ## What these tests are about
//!
//! Four claims:
//!
//! * `a_serial_session_is_an_ordinary_tab` — the tab is an **ordinary** tab
//!   (a `TabKind::Session` with a different transport) and **not** a new kind
//!   of tab, and it draws its **own** picture: a device is neither an SSH
//!   session nor a local shell.
//! * `the_status_bar_says_the_port_and_the_line_settings` — the bar says
//!   `COM3 115200 8N1`: the device and the line, which is one fact.
//! * `the_sidebar_lists_the_profiles_and_the_ports` — the *Serial* section
//!   lists the **profiles** and the **ports**, and a device a profile already
//!   names is **one** row.
//! * `a_disconnect_keeps_the_tab_and_says_so` — a device that is unplugged is
//!   a **status**, not a closed tab: the tab stays, the history stays, and the
//!   bar says what the program saw.
//!
//! ## The port is a **fake**
//!
//! No test of this project opens a real device: the fake port is bytes in a
//! buffer and an error on demand, so the whole file runs in a millisecond and
//! touches no hardware.
//!
//! **The one exception is the last test in this file** — the real-port half of
//! the serial support. It is **`#[ignore]`d** and it runs **only** when
//! `EMUTERRA_TEST_SERIAL_PAIR` names a pair of `COM` ports wired to each
//! other, because a machine that has no such pair cannot answer it.

use std::io::{Read, Write};

use emuterra_serial::{
    FlowControl, LineSettings, Parity, PortError, SerialPort, SerialSession, SessionSettings,
};
use emuterra_session::Settings;
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{bottom_bar_texts, ChromeConfig, RowKind, SessionKind};
use emuterra_ui::serial_transport::{serial_tree_rows, SerialTransport};
use emuterra_ui::tabs::TabKind;
use emuterra_ui::transport::Transport;

// ---------------------------------------------------------------------------
// The fake port
// ---------------------------------------------------------------------------

/// A port that is bytes in a buffer and an error on demand.
struct FakePort {
    /// The name the session answers with — `COM3`.
    name: String,
    /// The line the port is in.
    line: LineSettings,
    /// The bytes the device has sent.
    incoming: Vec<u8>,
    /// The bytes the person has written.
    ///
    /// **Shared**, and for the reason `broken` is shared: the port is moved
    /// into the session, and the run that types at the window has to be able
    /// to ask, afterwards, what actually reached the device.
    written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    /// Whether the device is gone.
    ///
    /// A **shared** flag and not a field: the port is moved into the session,
    /// and the test has to be able to unplug the device after that.
    broken: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl FakePort {
    /// A port named `COM3` on the `115200 8N1` line.
    fn com3() -> FakePort {
        FakePort {
            name: "COM3".to_string(),
            line: LineSettings {
                baud: 115200,
                parity: Parity::None,
                data_bits: 8,
                stop_bits: 1,
                flow: FlowControl::None,
            },
            incoming: Vec::new(),
            written: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            broken: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

impl FakePort {
    /// Whether the device has been unplugged.
    fn is_broken(&self) -> bool {
        self.broken.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl SerialPort for FakePort {
    fn settings(&self) -> LineSettings {
        self.line
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn set_settings(&mut self, settings: &LineSettings) -> Result<(), PortError> {
        self.line = *settings;
        Ok(())
    }

    /// **Reads what is there now** — and a broken device answers with an
    /// error, which is what a device that was unplugged does.
    fn try_read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.is_broken() {
            return Err(std::io::Error::other("the device is gone"));
        }
        let taken = buf.len().min(self.incoming.len());
        buf[..taken].copy_from_slice(&self.incoming[..taken]);
        self.incoming.drain(..taken);
        Ok(taken)
    }
}

impl Read for FakePort {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.try_read(buf)
    }
}

impl Write for FakePort {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.is_broken() {
            return Err(std::io::Error::other("the device is gone"));
        }
        self.written
            .lock()
            .expect("the mutex is not poisoned")
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The opener the session gets: it never succeeds, because no test of this
/// file waits for a reconnect.
fn never(_name: &str, _line: &LineSettings) -> Result<FakePort, PortError> {
    Err(PortError::Open {
        name: "COM3".to_string(),
        reason: "the test opens no device".to_string(),
    })
}

/// The four rules a serial session runs with in this file.
fn rules() -> SessionSettings {
    SessionSettings {
        echo: false,
        line_mode: emuterra_serial::LineMode::Raw,
        auto_reconnect: false,
        reconnect_delay_ms: 0,
    }
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// A window with a **serial** tab in it.
fn a_window_with_a_serial_tab(port: FakePort) -> TerminalApp {
    let settings = Settings::default();
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    let transport = SerialTransport::new(SerialSession::new(port, rules(), never));
    let session = emuterra_ui::session::Session::from_transport(Box::new(transport), 80, 24);
    app.add_pane(session, "COM3".to_string());
    app
}

/// The window's font — the same file every other test of the window uses.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// A serial session is an **ordinary tab** — and it draws its own picture.
///
/// ## Why the icon is the assertion
///
/// The mutation this test is here for gives the serial tab the `Remote`
/// kind: the tab still opens, the grid still draws and the bar still says the
/// port — and the picture on the tab says "an SSH session", which is a lie
/// about a device on this machine. So the icon is what has to be checked.
#[test]
fn a_serial_session_is_an_ordinary_tab() {
    let app = a_window_with_a_serial_tab(FakePort::com3());
    let tabs = app.tab_titles();
    // The device is a tab of its own, beside the shell the window was built
    // with (and the Home tab, which is pinned and owns no session).
    let serial = tabs
        .iter()
        .find(|tab| tab.title == "COM3")
        .expect("the device has a tab");
    assert_eq!(tabs.len(), app.pane_count() + usize::from(app.home_tab()));
    assert_eq!(
        serial.kind,
        SessionKind::Serial,
        "the device's tab is a **serial** tab"
    );
    // **No new kind of tab**: the tab strip's own arithmetic still answers
    // `Session(pane)` for it, and there is no `TabKind::Serial` to add.
    let kinds = emuterra_ui::tabs::tab_list(
        app.home_tab(),
        app.pane_count(),
        emuterra_ui::tabs::Pages {
            settings: false,
            files: false,
            ..emuterra_ui::tabs::Pages::default()
        },
    );
    assert!(
        kinds
            .iter()
            .all(|kind| matches!(kind, TabKind::Home | TabKind::Session(_))),
        "the device's tab is an ordinary session tab: {kinds:?}"
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| matches!(kind, TabKind::Session(_)))
            .count(),
        app.pane_count(),
        "every pane is a session tab, the device's among them"
    );
    // The picture is its **own**: a device is neither a host nor a local
    // shell, and the tint is what tells them apart.
    assert_ne!(
        SessionKind::Serial.icon(),
        SessionKind::Remote.icon(),
        "a device is not an SSH session"
    );
    assert_ne!(
        SessionKind::Serial.icon(),
        SessionKind::Local.icon(),
        "a device is not a local shell"
    );
    assert_eq!(
        serial.icon(),
        SessionKind::Serial.icon(),
        "the tab draws the serial picture"
    );
}

/// The status bar says the **port** and the **line settings**.
///
/// `COM3 115200 8N1` — the device and the line, which is one fact, and the
/// form every device's manual writes it in.
#[test]
fn the_status_bar_says_the_port_and_the_line_settings() {
    let app = a_window_with_a_serial_tab(FakePort::com3());
    let strip = app.status_strip("12:00");
    let (left, _right) = bottom_bar_texts(&strip);
    assert_eq!(left, "COM3 115200 8N1");
    // The **dot** says the device is up: a serial session is not a local
    // shell, and `None` would be the local shell's answer.
    assert_eq!(strip.connected, Some(true));
    // A device has no round trip to time: no latency, so no cell.
    assert_eq!(strip.latency_ms, None, "a serial line has no latency");
}

/// The sidebar lists the **profiles** and the **ports**.
///
/// And a device a profile already names is **one** row: a profile names a
/// device, so listing the device again would make a person open the same
/// device twice without knowing it.
#[test]
fn the_sidebar_lists_the_profiles_and_the_ports() {
    let profiles = vec![emuterra_session::SerialProfile::new(
        "switch-1",
        "/dev/ttyUSB0",
    )];
    let devices = vec![
        emuterra_session::hosts::SerialDevice {
            name: "ttyUSB0".to_string(),
            path: "/dev/ttyUSB0".to_string(),
        },
        emuterra_session::hosts::SerialDevice {
            name: "ttyUSB1".to_string(),
            path: "/dev/ttyUSB1".to_string(),
        },
    ];
    let rows = emuterra_session::hosts::serial_rows(&profiles, &devices);
    assert_eq!(rows.len(), 2, "the profile and the port that is not in it");
    assert_eq!(rows[0].label, "switch-1");
    assert_eq!(rows[0].port, "/dev/ttyUSB0");
    assert_eq!(
        rows[0].kind,
        emuterra_session::hosts::SerialRowKind::Profile
    );
    assert_eq!(rows[1].label, "ttyUSB1");
    assert_eq!(rows[1].port, "/dev/ttyUSB1");
    assert_eq!(rows[1].kind, emuterra_session::hosts::SerialRowKind::Port);

    // The **section**: a folder and the devices under it.
    let tree = serial_tree_rows(&rows);
    assert_eq!(tree.len(), 3, "the section and its two rows");
    assert!(matches!(tree[0].kind, RowKind::Folder { .. }));
    assert_eq!(tree[1].label, "switch-1");
    assert_eq!(tree[1].kind, RowKind::Serial);
    assert_eq!(tree[2].kind, RowKind::Serial);
}

/// A disconnect **keeps the tab** and says so.
///
/// A device that was unplugged is a **status**: the tab stays, the history
/// stays and the bar says what the program saw. A tab that closed would take
/// the history with it — and a person who unplugged a cable to move it would
/// lose the screen.
#[test]
fn a_disconnect_keeps_the_tab_and_says_so() {
    let port = FakePort::com3();
    let broken = std::sync::Arc::clone(&port.broken);
    let mut app = a_window_with_a_serial_tab(port);
    let before = app.tab_titles().len();

    // The device goes away, and the window **reads** it.
    broken.store(true, std::sync::atomic::Ordering::Relaxed);
    let pumped = app
        .active_session_mut()
        .expect("the device's tab is active")
        .pump();
    assert!(
        pumped.is_ok(),
        "a device that is gone is not a fault of the session: {:?}",
        pumped.err()
    );
    assert_eq!(
        app.tab_titles().len(),
        before,
        "the tab stays: a disconnection is a status and not a closed tab"
    );

    let strip = app.status_strip("12:00");
    assert_eq!(strip.connected, Some(false), "the dot says it is down");
    assert!(
        strip.note.contains("COM3"),
        "the bar names the device: {}",
        strip.note
    );
    assert!(
        strip.note.contains("the device is gone"),
        "the bar says what the program saw: {}",
        strip.note
    );
}

// ---------------------------------------------------------------------------
// The log
// ---------------------------------------------------------------------------

/// The settings of a window whose serial sessions **write a log**.
///
/// The three keys are the schema's own (`serial.log_enabled`,
/// `serial.log_format`), read out of a **file** — the window owns no
/// settings, so the caller reads them and hands them over.
fn settings_with_a_log(body: &str) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, body).expect("the settings file");
    Settings::load(&path).expect("the settings to load")
}

/// A window whose serial sessions write a log into `config`.
fn a_window_with_a_log(config: &std::path::Path, body: &str) -> TerminalApp {
    let settings = settings_with_a_log(body);
    let app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    app.with_serial_setup(emuterra_ui::serial_transport::SerialSetup::from_settings(
        &settings, config,
    ))
}

/// **The window writes the device's bytes into its log.**
///
/// The bytes the device sent are recorded, in the crate's own format and in
/// the file the settings name — the window's half of `serial.log_enabled`,
/// `serial.log_path` and `serial.log_format`.
#[test]
fn the_window_writes_the_devices_bytes_into_its_log() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let mut app = a_window_with_a_log(
        directory.path(),
        r#"
[serial]
log_enabled = true
log_format = "raw"
"#,
    );

    let log = app.open_the_serial_log("COM3").expect("the log opens");
    assert_eq!(
        log.path(),
        directory.path().join("serial-COM3.log"),
        "the log is in the configuration directory"
    );

    // The device says something, and the transport reads it.
    let mut port = FakePort::com3();
    port.incoming.extend_from_slice(b"hello\r\n");
    let mut transport =
        SerialTransport::new(SerialSession::new(port, rules(), never).with_log(log));
    let mut buffer = [0u8; 32];
    let read = transport.read(&mut buffer).expect("the bytes");
    assert_eq!(&buffer[..read], b"hello\r\n", "the device's bytes arrived");

    // The log has them: **raw** is raw, the carriage return included.
    drop(transport);
    assert_eq!(
        std::fs::read(directory.path().join("serial-COM3.log")).expect("the log file"),
        b"hello\r\n",
        "the device's bytes are in the log"
    );
}

/// **A log that is off opens no file at all.**
///
/// A log path created for a log nobody asked for is a file the person did not
/// want, and the default is off.
#[test]
fn a_log_that_is_off_opens_no_file() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let mut app = a_window_with_a_log(directory.path(), "[serial]\n");
    assert!(
        app.open_the_serial_log("COM3").is_none(),
        "no log is opened"
    );
    assert!(
        !directory.path().join("serial-COM3.log").exists(),
        "and no file is created"
    );
}

/// **A log that cannot be opened is said on the strip.**
///
/// The device is still a device: the session opens anyway, and the program
/// says that the log it was asked for is not there.
#[test]
fn a_log_that_cannot_be_opened_is_said_on_the_strip() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    // A **file** where the log's own directory should be: the log cannot be
    // opened, and the program says so.
    let blocker = directory.path().join("blocker");
    std::fs::write(&blocker, b"not a directory").expect("the file");
    let mut app = a_window_with_a_log(
        directory.path(),
        &format!(
            r#"
[serial]
log_enabled = true
log_path = "{}"
"#,
            blocker
                .join("serial-COM3.log")
                .display()
                .to_string()
                .replace('\\', "/")
        ),
    );

    assert!(
        app.open_the_serial_log("COM3").is_none(),
        "the log does not open"
    );
    assert!(
        app.note().contains("COM3"),
        "the strip says which device's log failed: {}",
        app.note()
    );
}

/// A transport whose **log stopped** — the window says so on the strip.
///
/// The transport is a **fake**: the real log gives itself up when a write
/// fails, and a write that fails on purpose would need a disk that is full.
struct StoppedLogTransport;

impl Transport for StoppedLogTransport {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "nothing yet",
        ))
    }

    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }

    fn serial_status(&self) -> Option<emuterra_ui::transport::SerialStatus> {
        Some(emuterra_ui::transport::SerialStatus {
            port: "COM3".to_string(),
            line: "115200 8N1".to_string(),
            connected: true,
            reason: None,
            backlog: 0,
        })
    }

    /// The log gave itself up — the crate's own rule: a log that stopped
    /// without saying so is a log a person trusts when they should not.
    fn serial_log_error(&self) -> Option<String> {
        Some("the disk is full".to_string())
    }
}

/// **A log that stopped is said on the strip.**
///
/// The device keeps working — the bytes still arrive — and the program says
/// that the log it was asked for is not there any more.
#[test]
fn a_log_that_stopped_is_said_on_the_strip() {
    let settings = Settings::default();
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    let session =
        emuterra_ui::session::Session::from_transport(Box::new(StoppedLogTransport), 80, 24);
    app.add_pane(session, "COM3".to_string());

    app.tick();
    assert!(
        app.note().contains("the disk is full"),
        "the strip says why the log stopped: {}",
        app.note()
    );
    assert!(
        app.note().contains("COM3"),
        "the strip names the device: {}",
        app.note()
    );
}

// ── One run — open, type, the device answers, disconnect, the log ──

/// **One run of the serial console, end to end, and the log's bytes read back
/// off the disk**.
///
/// The row's own smallest proof was "open, type, disconnect, and read the
/// three log files' bytes". All of it happens here, in one run per format of
/// `serial.log_format`, through the window's own doors:
///
/// | The step | The door |
/// |---|---|
/// | open | `open_the_serial_log` (the window's own reader of the three `serial.log_*` keys) and the tab the session is put in |
/// | type | `TerminalApp::write_to_pane` — the bytes the keyboard would have produced |
/// | the device answers | the frame's pump, and the grid is read back with `pane_contains` |
/// | disconnect | the device is unplugged; the tab stays, the bar says what the program saw |
/// | the log | the tab is closed, the transport's `Drop` **finishes** the log, and the file is read |
///
/// ## Why the port is the crate's fake, and what that does not prove
///
/// No test here opens a real device unless it is asked to: a machine without a virtual pair
/// has only ports that are one end of a link to another device, not a loopback pair. The
/// real-port half is therefore opt-in:
/// `crates/emuterra-serial/tests/windows.rs::a_loopback_pair_carries_the_bytes_both_ways`
/// runs the bytes both ways as soon as `EMUTERRA_TEST_SERIAL_PAIR=COM10:COM11` names a pair.
///
/// ## The line that has no newline
///
/// The device's third line ends without one — a boot prompt, the end of a
/// capture — because the half of the log rule that a test can only reach at
/// the **end** of a session is `SerialLog::finish`. `raw` must still hold the
/// bytes as they arrived; `timestamped` must still give that last fragment a
/// line of its own, stamped.
#[test]
fn one_run_opens_types_disconnects_and_leaves_the_log_on_disk() {
    for format in ["raw", "timestamped"] {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let mut app = a_window_with_a_log(
            directory.path(),
            &format!("[serial]\nlog_enabled = true\nlog_format = \"{format}\"\n"),
        );
        let log = app
            .open_the_serial_log("COM3")
            .expect("the log the settings name opens");
        let written_to = directory.path().join("serial-COM3.log");
        assert_eq!(
            log.path(),
            &written_to,
            "the empty `serial.log_path` means the configuration directory and the port's name"
        );

        // The device has three lines to say, and the last has no newline.
        let mut port = FakePort::com3();
        let typed = std::sync::Arc::clone(&port.written);
        let broken = std::sync::Arc::clone(&port.broken);
        port.incoming
            .extend_from_slice(b"boot: ready\r\npress any key\r\nlast line with no newline");

        let transport =
            SerialTransport::new(SerialSession::new(port, rules(), never).with_log(log));
        let session = emuterra_ui::session::Session::from_transport(Box::new(transport), 80, 24);
        app.add_pane(session, "COM3".to_string());
        let pane = app.pane_count() - 1;
        let tabs_before = app.tab_titles().len();

        // **Type.** The person's keystrokes, through the door the keyboard uses.
        app.write_to_pane(pane, b"show version\r");

        // **The device answers**, and the bytes reach the grid on the frame.
        let mut frames = 0usize;
        while !app.pane_contains(pane, "press any key") {
            app.tick();
            frames += 1;
            assert!(frames < 400, "the device's bytes never reached the pane");
        }
        assert!(
            app.pane_contains(pane, "boot: ready"),
            "the first line is on the screen too"
        );
        assert_eq!(
            typed.lock().expect("the mutex is not poisoned").as_slice(),
            b"show version\r",
            "and what the person typed reached the device — the log is not the only way bytes move"
        );

        // **Disconnect.** The device goes away; the tab stays, and the bar says
        // what the program saw.
        broken.store(true, std::sync::atomic::Ordering::Relaxed);
        app.tick();
        assert_eq!(
            app.tab_titles().len(),
            tabs_before,
            "a disconnection closes no tab"
        );
        let strip = app.status_strip("12:00");
        assert_eq!(strip.connected, Some(false), "the dot says it is down");
        assert!(
            strip.note.contains("the device is gone"),
            "the bar says what the program saw: {}",
            strip.note
        );

        // **The log's bytes.** Closing the tab drops the transport, and the
        // drop finishes the log — so the line with no newline is in the file.
        assert!(app.close_pane(pane), "the tab closes");
        let bytes = std::fs::read(&written_to).expect("the log file is there");
        if format == "raw" {
            assert_eq!(
                bytes, b"boot: ready\r\npress any key\r\nlast line with no newline",
                "raw is the bytes as they arrived, carriage returns and all"
            );
        } else {
            let text = String::from_utf8(bytes).expect("a stamped log is text");
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(
                lines.len(),
                3,
                "one stamped line per received line, the unfinished one included: {text:?}"
            );
            for (line, wanted) in
                lines
                    .iter()
                    .zip(["boot: ready", "press any key", "last line with no newline"])
            {
                // The day is this run's, so only the shape is pinned here;
                // the exact arithmetic is the crate's own test.
                let (stamp, rest) = line.split_at(20);
                assert_eq!(
                    stamp.chars().nth(4),
                    Some('-'),
                    "the stamp is a date and a time: {line:?}"
                );
                assert_eq!(
                    stamp.chars().nth(19),
                    Some('Z'),
                    "and it ends with the zone the crate writes: {line:?}"
                );
                assert_eq!(
                    &rest[1..],
                    wanted,
                    "one space between the stamp and the line"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The real-port half
// ---------------------------------------------------------------------------

/// **The pair the real-port test uses**, from the environment.
///
/// `EMUTERRA_TEST_SERIAL_PAIR=COM10,COM11` (or `COM10:COM11`) names the two
/// `COM` ports wired to each other. Without it there is nothing to open, and
/// the test says so instead of passing quietly.
#[cfg(windows)]
fn real_pair_from_env() -> Option<(String, String)> {
    let raw = std::env::var("EMUTERRA_TEST_SERIAL_PAIR").ok()?;
    let (left, right) = raw.split_once(',').or_else(|| raw.split_once(':'))?;
    let (left, right) = (left.trim(), right.trim());
    if left.is_empty() || right.is_empty() {
        return None;
    }
    Some((left.to_string(), right.to_string()))
}

/// **The window's serial pane, on a real device, carries the bytes both ways.**
///
/// This is the **device half**, over a **virtual pair**: the window opens
/// the first `COM` port through the window's own door (`open_serial_tab` → `open_platform_port` →
/// the crate's `WindowsPort`), and the second port is the far end of the bridge.
///
/// The three things the row asks for, and where each is proved:
///
/// | what | how |
/// |---|---|
/// | the bytes go **out** | the pane is written to, and the far end reads them |
/// | the bytes come **back** | the far end writes, and the pane shows them |
/// | the **line ending** is the setting's | `serial.line_mode = "line"` holds the bytes until `Enter` |
/// | the **log** is the settings' | `serial.log_enabled` puts the device's bytes in the file |
///
/// The test is **`#[ignore]`d**: a machine with no pair has no answer to
/// give, and a test that opens a device nobody owns is a test that fails for
/// a reason that has nothing to do with the product. It runs with
/// `EMUTERRA_TEST_SERIAL_PAIR=COM10,COM11 cargo test -p emuterra-ui --test
/// model -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "needs two real COM ports wired to each other (EMUTERRA_TEST_SERIAL_PAIR)"]
fn the_window_serial_pane_on_a_real_pair_carries_the_bytes_both_ways() {
    use std::io::Write;
    use std::time::{Duration, Instant};

    use emuterra_serial::{LineSettings, WindowsPort};

    let Some((first, second)) = real_pair_from_env() else {
        eprintln!(
            "skipped: set EMUTERRA_TEST_SERIAL_PAIR=COM10,COM11 to a pair of COM ports wired \
             to each other, and this test will carry the bytes both ways"
        );
        return;
    };

    let line = LineSettings {
        baud: 115200,
        parity: emuterra_serial::Parity::None,
        data_bits: 8,
        stop_bits: 1,
        flow: emuterra_serial::FlowControl::None,
    };

    // The **far end** of the bridge — the device the window talks to.
    let mut far = WindowsPort::open(&second, &line).expect("the far end opens");

    // The window, with the settings the row names: the line mode is
    // **"line"** (the bytes wait for `Enter`) and the **log** is on.
    let directory = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_with_a_log(&format!(
        "[serial]\nlog_enabled = true\nlog_format = \"raw\"\nline_mode = \"line\"\n\
             baud = {}\n",
        line.baud
    ));
    let mut app = a_window_with_a_log(directory.path(), "[serial]\n");
    app = app.with_serial_setup(emuterra_ui::serial_transport::SerialSetup::from_settings(
        &settings,
        directory.path(),
    ));
    let target = emuterra_ui::serial_transport::SerialTarget {
        label: first.clone(),
        port: first.clone(),
        line,
    };
    assert!(
        app.open_serial_tab(&target),
        "the window opens the device: {}",
        app.note()
    );
    let pane = app.pane_count() - 1;

    // **The bytes go out** — and the **line mode holds them** until `Enter`.
    app.write_to_pane(pane, b"show version");
    let mut buffer = [0u8; 64];
    let mut held = 0usize;
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        if let Ok(read) = far.try_read(&mut buffer) {
            held += read;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        held, 0,
        "the line mode holds the typed bytes until Enter — and nothing went out"
    );

    // **Enter** — and the line goes out whole.
    app.write_to_pane(pane, b"\r");
    let mut written = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && written.len() < b"show version\r".len() {
        if let Ok(read) = far.try_read(&mut buffer) {
            written.extend_from_slice(&buffer[..read]);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        String::from_utf8_lossy(&written),
        "show version\r",
        "what the person typed reached the device, and the line ended where the setting says"
    );

    // **The bytes come back** — and they reach the pane.
    far.write_all(b"boot: ready\r\n")
        .expect("the far end writes");
    let mut frames = 0usize;
    while !app.pane_contains(pane, "boot: ready") {
        app.tick();
        frames += 1;
        assert!(frames < 400, "the device's bytes never reached the pane");
    }

    // **The log is the settings'** — the device's bytes are in the file.
    app.close_pane(pane);
    let bytes = std::fs::read(directory.path().join(format!("serial-{first}.log")))
        .expect("the log file is there");
    assert!(
        bytes
            .windows(b"boot: ready".len())
            .any(|w| w == b"boot: ready"),
        "the device's bytes are in the log: {bytes:?}"
    );
}

/// A **timestamped** log carries the wall-clock time of each line.
#[test]
fn a_timestamped_log_carries_the_wall_clock_time() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("serial-COM3.log");
    let log = emuterra_serial::SerialLog::open(
        true,
        "",
        emuterra_serial::LogFormat::Timestamped,
        directory.path(),
        "COM3",
    )
    .expect("the log opens")
    .expect("the log is on");
    let now = || {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch");
        emuterra_serial::rfc3339(since.as_secs() as i64)
    };

    let mut port = FakePort::com3();
    port.incoming.extend_from_slice(b"hello\nprompt> ");
    let mut transport =
        SerialTransport::new(SerialSession::new(port, rules(), never).with_log(log));
    let before = now();
    let mut buffer = [0u8; 32];
    transport.read(&mut buffer).expect("the bytes");
    drop(transport);
    let after = now();

    let text = std::fs::read_to_string(path).expect("the log file");
    assert_eq!(text.lines().count(), 2, "{text}");
    for line in text.lines() {
        let stamp = line.split(' ').next().unwrap_or_default();
        assert!(
            before.as_str() <= stamp && stamp <= after.as_str(),
            "{line}: expected {before}..{after}"
        );
    }
}
