//! The serial session model's claims, as tests.
//!
//! Every test here is a **rule of the product**, written out by hand: local
//! echo shows what is typed, line mode buffers until `Enter`, `auto` takes the
//! line discipline after the first `Enter`, a dead port is reopened after the
//! delay (and never when the setting is off), the log writes the bytes it was
//! given in the format it was given, and a port name cannot name a file outside
//! the log directory.
//!
//! The port is a **fake** with a shared set of facts, so a test can see what
//! went out and the session can be given a port that fails on demand. The clock
//! is an argument — `tick(249)` is a quarter of a second after the session
//! started, whatever the wall clock says. The settings are read out of a
//! **temporary directory** — every one of the tests — so that no test of the
//! developer's own machine touches a file of theirs.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;

use emuterra_serial::{
    log_path, FlowControl, LineMode, LineSettings, LogFormat, Parity, PortError, SerialLog,
    SerialPort, SerialSession, SessionError, SessionSettings, SessionState,
};
use emuterra_session::settings::Settings;

/// The line a fake port is opened with.
fn line() -> LineSettings {
    LineSettings {
        baud: 115_200,
        parity: Parity::None,
        data_bits: 8,
        stop_bits: 1,
        flow: FlowControl::None,
    }
}

/// The settings of a file written into a temporary directory.
///
/// The directory lives as long as the `Settings` does, because the loader reads
/// the file **once** — the settings are the file's own contents, not a view of
/// the file.
fn settings_from(body: &str) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, body).expect("the settings file");
    Settings::load(&path).expect("the settings to load")
}

/// The facts a fake port shares with the test that built it.
///
/// `Rc<RefCell<_>>` and not a value: the opener hands the session a **new**
/// port, and the test must be able to see what the session did with the port it
/// was given and with the one it was handed later.
#[derive(Default)]
struct Facts {
    /// What the device has sent and the session has not read yet.
    incoming: VecDeque<u8>,
    /// What the session wrote to the device.
    written: Vec<u8>,
    /// Whether a read answers an error — a device that went away.
    fail_read: bool,
    /// Whether a write answers an error.
    fail_write: bool,
    /// Whether a write answers `WouldBlock` — a device that is **not taking
    /// output** at this moment, which is not a broken device.
    busy_write: bool,
}

/// A port that is a byte stream in memory.
#[derive(Clone)]
struct FakePort {
    name: String,
    line: LineSettings,
    facts: Rc<RefCell<Facts>>,
}

impl FakePort {
    /// A port with nothing to read and nothing written.
    fn new(name: &str) -> FakePort {
        FakePort {
            name: name.to_string(),
            line: line(),
            facts: Rc::new(RefCell::new(Facts::default())),
        }
    }

    /// A port whose reads fail — the device that went away.
    fn failing(name: &str) -> FakePort {
        let port = FakePort::new(name);
        port.facts.borrow_mut().fail_read = true;
        port
    }

    /// A port that is **not taking output** — the device that stopped
    /// listening, which is busy and not gone.
    fn busy(name: &str) -> FakePort {
        let port = FakePort::new(name);
        port.facts.borrow_mut().busy_write = true;
        port
    }

    /// The facts, for a test that keeps the port after the session took it.
    fn facts(&self) -> Rc<RefCell<Facts>> {
        self.facts.clone()
    }

    /// Puts bytes on the wire as if the device had sent them.
    fn feed(&self, bytes: &[u8]) {
        self.facts
            .borrow_mut()
            .incoming
            .extend(bytes.iter().copied());
    }
}

impl Read for FakePort {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut facts = self.facts.borrow_mut();
        if facts.fail_read {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the device went away",
            ));
        }
        let taken = buf.len().min(facts.incoming.len());
        for slot in buf.iter_mut().take(taken) {
            *slot = facts.incoming.pop_front().expect("a byte of the wire");
        }
        Ok(taken)
    }
}

impl Write for FakePort {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut facts = self.facts.borrow_mut();
        if facts.fail_write {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "no carrier"));
        }
        if facts.busy_write {
            // The device is not taking output **right now**. `WouldBlock` is
            // the honest answer for that, and it is not a failure of the port.
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "the device is not accepting output",
            ));
        }
        facts.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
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
}

/// An opener that must not be called: a session whose setting is off, or one
/// whose port has not failed, never reopens anything.
fn never_reopen(_name: &str, _line: &LineSettings) -> Result<FakePort, PortError> {
    panic!("the opener was called and should not have been")
}

#[test]
fn echo_on_shows_what_is_typed() {
    let settings = settings_from(
        r#"
[serial]
echo = true
line_mode = "raw"
"#,
    );
    let port = FakePort::new("/dev/ttyUSB0");
    let facts = port.facts();
    let mut session = SerialSession::from_settings(port, &settings, never_reopen);

    assert_eq!(session.write(b"hi").expect("the write"), 2);

    // The echo is on the **read** side: the person's own keys are drawn before
    // the device answers.
    let mut buffer = [0u8; 8];
    let read = session.read(&mut buffer).expect("the echo");
    assert_eq!(&buffer[..read], b"hi");

    // And it is a copy, not a substitute: the bytes also went to the port.
    assert_eq!(facts.borrow().written, b"hi");

    // With the echo off there is nothing to draw, and the session still sends.
    let settings = settings_from(
        r#"
[serial]
echo = false
line_mode = "raw"
"#,
    );
    let port = FakePort::new("/dev/ttyUSB0");
    let facts = port.facts();
    let mut session = SerialSession::from_settings(port, &settings, never_reopen);
    session.write(b"hi").expect("the write");
    assert_eq!(session.read(&mut buffer).expect("no echo"), 0);
    assert_eq!(facts.borrow().written, b"hi");
}

#[test]
fn line_mode_buffers_until_enter() {
    let settings = settings_from(
        r#"
[serial]
line_mode = "line"
"#,
    );
    let port = FakePort::new("/dev/ttyUSB0");
    let facts = port.facts();
    let mut session = SerialSession::from_settings(port, &settings, never_reopen);

    // A line mode takes the bytes and **holds** them: nothing goes out before
    // the person has finished the line.
    assert_eq!(session.write(b"abc").expect("the line so far"), 3);
    assert!(
        facts.borrow().written.is_empty(),
        "a line mode sent a partial line: {:?}",
        facts.borrow().written
    );

    // The `Enter` releases the whole line, terminator included.
    assert_eq!(session.write(b"\r").expect("the enter"), 1);
    assert_eq!(facts.borrow().written, b"abc\r");
}

#[test]
fn auto_mode_switches_to_line_after_the_first_enter() {
    let settings = settings_from(
        r#"
[serial]
line_mode = "auto"
"#,
    );
    let port = FakePort::new("/dev/ttyUSB0");
    let facts = port.facts();
    let mut session = SerialSession::from_settings(port, &settings, never_reopen);

    // Before the first `Enter` the session is raw: a person who types a
    // character on a console expects it to be sent.
    session.write(b"abc").expect("raw bytes");
    assert_eq!(facts.borrow().written, b"abc");

    // The first `Enter` is raw too, and it is the fact that turns the mode.
    session.write(b"\r").expect("the first enter");
    assert_eq!(facts.borrow().written, b"abc\r");

    // From now on a line waits for its `Enter`.
    session.write(b"def").expect("a line in progress");
    assert_eq!(facts.borrow().written, b"abc\r");
    session.write(b"\n").expect("the second enter");
    assert_eq!(facts.borrow().written, b"abc\rdef\n");
}

#[test]
fn a_disconnected_port_is_reopened_after_the_delay() {
    let settings = settings_from(
        r#"
[serial]
auto_reconnect = true
reconnect_delay_ms = 250
"#,
    );
    let port = FakePort::failing("/dev/ttyUSB0");
    let opens = Rc::new(Cell::new(0));
    let reopened = FakePort::new("/dev/ttyUSB0");
    let reopened_facts = reopened.facts();
    let mut session = {
        let opens = opens.clone();
        let reopened = reopened.clone();
        SerialSession::from_settings(port, &settings, move |_name: &str, _line: &LineSettings| {
            opens.set(opens.get() + 1);
            Ok(reopened.clone())
        })
    };

    let mut buffer = [0u8; 4];
    let error = session
        .read(&mut buffer)
        .expect_err("the port is gone and the read says so");
    assert!(matches!(error, SessionError::Io(_)));
    assert_eq!(
        session.state(),
        SessionState::Disconnected {
            since_ms: 0,
            retry_at_ms: Some(250),
        }
    );

    // Before the delay: still disconnected, and the opener is not asked.
    assert!(!session.tick(249));
    assert_eq!(opens.get(), 0);
    assert_eq!(
        session.state(),
        SessionState::Disconnected {
            since_ms: 0,
            retry_at_ms: Some(250),
        }
    );

    // At the delay the port is reopened — once.
    assert!(session.tick(250));
    assert_eq!(opens.get(), 1);
    assert!(session.is_connected());
    assert_eq!(session.state(), SessionState::Connected);

    // And the session writes to the port it was handed back, not the dead one.
    session.write(b"x").expect("the reopened port");
    assert_eq!(reopened_facts.borrow().written, b"x");
}

#[test]
fn auto_reconnect_off_stays_disconnected() {
    let settings = settings_from(
        r#"
[serial]
auto_reconnect = false
"#,
    );
    let port = FakePort::failing("/dev/ttyUSB0");
    let opens = Rc::new(Cell::new(0));
    let mut session = {
        let opens = opens.clone();
        SerialSession::from_settings(port, &settings, move |_name: &str, _line: &LineSettings| {
            opens.set(opens.get() + 1);
            Ok(FakePort::new("/dev/ttyUSB0"))
        })
    };

    let mut buffer = [0u8; 4];
    session.read(&mut buffer).expect_err("the port is gone");
    assert_eq!(
        session.state(),
        SessionState::Disconnected {
            since_ms: 0,
            retry_at_ms: None,
        }
    );

    // A day later it is still disconnected: with the setting off there is no
    // attempt to make, and the opener is never asked.
    assert!(!session.tick(86_400_000));
    assert_eq!(opens.get(), 0);
    assert!(matches!(
        session.read(&mut buffer),
        Err(SessionError::Disconnected)
    ));
    assert!(matches!(
        session.write(b"x"),
        Err(SessionError::Disconnected)
    ));
}

#[test]
fn the_log_writes_raw_bytes() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_from(
        r#"
[serial]
log_enabled = true
log_format = "raw"
"#,
    );
    let mut log = SerialLog::from_settings(&settings, directory.path(), "COM1")
        .expect("the log to open")
        .expect("the log is on");

    assert_eq!(log.format(), LogFormat::Raw);
    assert_eq!(log.path(), directory.path().join("serial-COM1.log"));

    log.write(b"hello\r\n", 0).expect("the bytes");
    log.finish(0).expect("the end");

    // Raw is raw: the carriage return is part of the record.
    assert_eq!(
        std::fs::read(log.path()).expect("the log file"),
        b"hello\r\n"
    );
}

#[test]
fn the_timestamped_log_stamps_every_line() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_from(
        r#"
[serial]
log_enabled = true
log_format = "timestamped"
"#,
    );
    let mut log = SerialLog::from_settings(&settings, directory.path(), "COM1")
        .expect("the log to open")
        .expect("the log is on");

    // The second is the test's own: the log reads no clock.
    log.write(b"one\ntwo", 1_767_225_600).expect("two lines");
    log.finish(1_767_225_600).expect("the last line");

    // Every line carries the stamp, the line that had no newline included.
    assert_eq!(
        std::fs::read_to_string(log.path()).expect("the log file"),
        "2026-01-01T00:00:00Z one\n2026-01-01T00:00:00Z two\n"
    );
}

#[test]
fn a_port_name_cannot_escape_the_log_directory() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_from(
        r#"
[serial]
log_enabled = true
"#,
    );

    // The three shapes the task names: a Windows name, a Unix path, and a name
    // that tries to walk up.
    for name in ["COM1", "/dev/ttyUSB0", "../x"] {
        let path = log_path(&settings, directory.path(), name);
        assert_eq!(
            path.parent(),
            Some(directory.path()),
            "`{name}` named a file outside the log directory: {}",
            path.display()
        );
        assert!(
            path.starts_with(directory.path()),
            "`{name}` escaped: {}",
            path.display()
        );

        let mut log = SerialLog::from_settings(&settings, directory.path(), name)
            .expect("the log to open")
            .expect("the log is on");
        log.write(b"x", 0).expect("a byte");
        assert!(log.path().is_file(), "`{name}` wrote no file");
    }

    // The three are three different files, and none of them is a directory
    // entry that escapes.
    let files: Vec<String> = std::fs::read_dir(directory.path())
        .expect("the directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        files.len(),
        3,
        "three port names wrote {files:?} instead of three files"
    );
}

#[test]
fn the_session_logs_what_the_port_sent() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_from(
        r#"
[serial]
log_enabled = true
log_format = "raw"
line_mode = "raw"
"#,
    );
    let port = FakePort::new("COM1");
    port.feed(b"boot\r\n");
    let log = SerialLog::from_settings(&settings, directory.path(), "COM1")
        .expect("the log to open")
        .expect("the log is on");
    let mut session = SerialSession::from_settings(port, &settings, never_reopen).with_log(log);

    let mut buffer = [0u8; 16];
    let read = session.read(&mut buffer).expect("the device's answer");
    assert_eq!(&buffer[..read], b"boot\r\n");

    session
        .log_mut()
        .expect("the log")
        .finish(0)
        .expect("the end");
    let path = session.log().expect("the log").path().to_path_buf();
    assert_eq!(std::fs::read(path).expect("the log file"), b"boot\r\n");
}

#[test]
fn a_session_reads_its_four_keys() {
    let settings = settings_from(
        r#"
[serial]
echo = true
line_mode = "line"
auto_reconnect = false
reconnect_delay_ms = 250
"#,
    );
    assert_eq!(
        SessionSettings::from_settings(&settings),
        SessionSettings {
            echo: true,
            line_mode: LineMode::Line,
            auto_reconnect: false,
            reconnect_delay_ms: 250,
        }
    );

    // An unknown word is the schema's default and not a fourth mode: the
    // schema has already refused it.
    assert_eq!(LineMode::from_word("canonical"), LineMode::Auto);
    assert_eq!(LineMode::from_word("raw"), LineMode::Raw);
    assert_eq!(LineMode::from_word("line"), LineMode::Line);
}

#[test]
fn a_log_that_is_off_opens_no_file() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let settings = settings_from(
        r#"
[serial]
log_enabled = false
"#,
    );
    assert!(
        SerialLog::from_settings(&settings, directory.path(), "COM1")
            .expect("no error")
            .is_none()
    );
    assert!(!directory.path().join("serial-COM1.log").exists());
}

/// A port that is **quiet**: its blocking read would wait for ever, and its
/// `try_read` says "nothing yet".
///
/// This is the shape of a serial line with nothing to say, and it is the case
/// the window meets every frame: `Session::pump` calls the transport's read on
/// the window's thread, so a session that took the blocking door would freeze
/// the window the moment a quiet tab was opened.
struct QuietPort {
    name: String,
    line: LineSettings,
}

impl Read for QuietPort {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        panic!("the session took the blocking read; the window would freeze");
    }
}

impl Write for QuietPort {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SerialPort for QuietPort {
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

    fn try_read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

/// Reopens a quiet port with the line it is asked for.
fn reopen_a_quiet_port(name: &str, line: &LineSettings) -> Result<QuietPort, PortError> {
    Ok(QuietPort {
        name: name.to_string(),
        line: *line,
    })
}

#[test]
fn a_read_of_a_quiet_port_does_not_wait_for_the_device() {
    let settings = settings_from(
        r#"
[serial]
echo = false
"#,
    );
    let port = QuietPort {
        name: "/dev/ttyUSB0".to_string(),
        line: line(),
    };
    let mut session = SerialSession::from_settings(port, &settings, reopen_a_quiet_port);
    let mut buffer = [0u8; 16];
    assert_eq!(
        session
            .read(&mut buffer)
            .expect("a quiet port is not an error"),
        0,
        "the session's read must answer at once with nothing"
    );
}

// ── The device that is not taking output ───────────────────────────────────

/// **A device that is not taking output is not a gone device.**
///
/// The finding is the Windows one: a write to a device that stopped
/// accepting output held the window's frame loop, and the window froze. The
/// fix has two halves, and this is the half that is not the platform's: the
/// session must treat "the device is busy" as **busy** — the bytes are kept,
/// the port stays open, and the bytes go out when the device takes them again.
///
/// On the code before the fix the write answered an I/O error, the session
/// called the port **gone**, and the tab said "disconnected" for a device
/// that was only behind.
#[test]
fn a_device_that_is_not_taking_output_keeps_the_bytes_and_stays_connected() {
    let settings = settings_from(
        r#"
[serial]
line_mode = "raw"
"#,
    );
    let port = FakePort::busy("/dev/ttyUSB0");
    let facts = port.facts();
    let mut session = SerialSession::from_settings(port, &settings, never_reopen);

    // The write is **taken**: the person typed it, and the session has it.
    assert_eq!(session.write(b"hello").expect("the write"), 5);
    assert!(
        session.is_connected(),
        "a device that is not taking output is not a device that is gone"
    );
    assert!(
        facts.borrow().written.is_empty(),
        "the bytes went nowhere: {:?}",
        facts.borrow().written
    );

    // The device takes output again: the bytes go out, unprompted, on the
    // next tick — the window's own heartbeat.
    facts.borrow_mut().busy_write = false;
    session.tick(10);
    assert_eq!(
        facts.borrow().written,
        b"hello",
        "the bytes the device would not take were kept, not dropped"
    );
    assert!(
        session.is_connected(),
        "the device took the bytes again and the session is still there"
    );
}

/// **A port that fails for another reason is still a gone port.**
///
/// The backpressure rule must not swallow a real failure: a broken pipe is a
/// device that is gone, and the session says so.
#[test]
fn a_port_that_fails_is_still_disconnected() {
    let settings = settings_from(
        r#"
[serial]
line_mode = "raw"
"#,
    );
    let port = FakePort::new("/dev/ttyUSB0");
    let facts = port.facts();
    facts.borrow_mut().fail_write = true;
    let mut session = SerialSession::from_settings(port, &settings, never_reopen);

    let error = session.write(b"hello").expect_err("the write fails");
    assert!(matches!(error, SessionError::Io(_)));
    assert!(
        !session.is_connected(),
        "a port that failed is a port that is gone"
    );
}
