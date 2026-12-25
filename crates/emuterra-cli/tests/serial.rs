//! `emt serial …`.
//!
//! # What is proved here
//!
//! * `ls` names every port the settings and the enumeration give it;
//! * `send` writes a file's bytes **as they are** and `recv` reads the answer;
//! * `recv --until TEXT` stops at the text, and the text is in the output;
//! * a port that does not exist is *a target that names nothing*;
//! * the command is in the **default** build.
//!
//! # The device
//!
//! A **pty**, never a real device. `emuterra_ptyx::spawn` starts a `sh` that
//! writes its own tty name into a file and sleeps; that path is the "port" and
//! the master side is the other end of the line. The pty is opened exclusively
//! by `emuterra-serial` (`TIOCEXCL`), so every command gets a pty of its own —
//! a second open of the same one is refused by the kernel, which is the
//! product's rule and not a limitation of the test.
//!
//! On Windows a pty is not this program's to make without ConPTY and a
//! console, so the three device tests print a reason and pass. The command's
//! presence is checked on every platform.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use emuterra_cli::{cmd_serial, Ctx};
use emuterra_serial::{LineSettings, PortError, SerialPort};

/// A context whose settings, bookmarks and profiles are in a temporary
/// directory — so no test touches a file of the developer's machine.
fn a_ctx(dir: &Path) -> Ctx {
    Ctx {
        json: false,
        ssh_config: None,
        settings_path: Some(dir.join("settings.toml")),
        bookmarks_path: Some(dir.join("bookmarks.toml")),
        vault_path: Some(dir.join("vault.dat")),
        ..Default::default()
    }
}

/// A pty whose slave path is the "serial port".
///
/// The child writes its tty's name into `port-path` and sleeps; the wait for
/// that file is **bounded**, so a pty that never starts cannot hang a test.
#[cfg(unix)]
fn a_pty_port(dir: &Path, name: &str) -> Option<(emuterra_ptyx::PtyPair, PathBuf)> {
    let marker = dir.join(format!("port-path-{name}"));
    let command = emuterra_ptyx::PtyCommand::new("sh")
        .arg("-c")
        .arg(format!("tty > {}; exec sleep 30", marker.display()));
    let pair = emuterra_ptyx::spawn(&command).expect("a pty");

    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(5) {
        if let Ok(text) = std::fs::read_to_string(&marker) {
            let line = text.trim();
            if !line.is_empty() {
                return Some((pair, PathBuf::from(line)));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the child never wrote its tty's path");
}

/// **No pty on Windows**, and the reason is said.
///
/// A Windows pty is a **ConPTY console**, and this program's test process has
/// no console to give: the three device tests would have to open a real
/// device, which tests must not do. The test prints why it is skipped
/// and returns — a test that passed without a check would be a passing lie.
#[cfg(windows)]
fn a_pty_port(_dir: &Path, _name: &str) -> Option<(emuterra_ptyx::PtyPair, PathBuf)> {
    eprintln!(
        "skipped: a pty on Windows is a ConPTY console, and this test process has none; \
         the serial commands are checked on a Unix pty and the command's presence on \
         every platform"
    );
    None
}

/// The bytes the other end of the line sent, up to `want` of them.
///
/// The master is put into non-blocking mode and the wait is bounded: a test
/// that waited for data that never comes would be a test that hangs the suite.
fn read_master(
    pair: &mut emuterra_ptyx::PtyPair,
    want: usize,
    timeout: std::time::Duration,
) -> Vec<u8> {
    pair.master
        .set_nonblocking(true)
        .expect("the master accepts non-blocking mode");
    let start = std::time::Instant::now();
    let mut out = Vec::new();
    let mut buffer = [0u8; 256];
    while out.len() < want && start.elapsed() < timeout {
        match pair.master.read(&mut buffer) {
            Ok(0) => {}
            Ok(count) => out.extend_from_slice(&buffer[..count]),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(error) => panic!("the master could not be read: {error}"),
        }
    }
    out
}

#[test]
fn the_listing_names_every_port() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(
        dir.path().join("settings.toml"),
        "[serial]\nports = [\"/dev/ttyUSB0\", \"/dev/ttyS0\"]\n",
    )
    .expect("the settings file");

    let ctx = a_ctx(dir.path());
    let listed = cmd_serial::ls_output(&ctx);
    assert_eq!(listed.code, 0, "listing the ports is not a failure");
    for expected in [
        "ttyUSB0",
        "/dev/ttyUSB0",
        "ttyS0",
        "/dev/ttyS0",
        "configured",
    ] {
        assert!(
            listed.stdout.contains(expected),
            "the listing must name `{expected}`: {:?}",
            listed.stdout
        );
    }

    // The same answer as **data**, for a script.
    let json = a_ctx(dir.path());
    let json = Ctx { json: true, ..json };
    let listed = cmd_serial::ls_output(&json);
    assert_eq!(listed.code, 0);
    assert!(
        listed.stdout.contains("\"path\": \"/dev/ttyS0\""),
        "the JSON names the path: {:?}",
        listed.stdout
    );
    assert!(
        listed.stdout.contains("\"kind\": \"configured\""),
        "the JSON says what the port is: {:?}",
        listed.stdout
    );
}

#[test]
fn send_writes_the_file_and_recv_reads_the_answer() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let ctx = a_ctx(dir.path());

    // `send`: the file's bytes, and nothing added to them — a binary frame
    // with control bytes that a "helpful" line-ending translation would
    // corrupt.
    let payload: &[u8] = b"\x02ping\x03\n";
    let file = dir.path().join("frame.bin");
    std::fs::write(&file, payload).expect("the file");
    let Some((mut sender, send_port)) = a_pty_port(dir.path(), "send") else {
        return;
    };
    let code = cmd_serial::send(&ctx, send_port.to_str().expect("a path"), &file);
    assert_eq!(code, 0, "sending is not a failure");
    let arrived = read_master(
        &mut sender,
        payload.len(),
        std::time::Duration::from_secs(5),
    );
    assert_eq!(arrived, payload, "the bytes are the file's own");

    // `recv`: the other end's answer.
    let Some((mut receiver, recv_port)) = a_pty_port(dir.path(), "recv") else {
        return;
    };
    receiver
        .master
        .write(b"pong")
        .expect("the answer is written");
    let answer = cmd_serial::recv(&ctx, recv_port.to_str().expect("a path"), Some(1), None);
    assert_eq!(answer.code, 0, "reading an answer is not a failure");
    assert_eq!(answer.stdout, b"pong");
}

#[test]
fn recv_stops_at_the_text() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let ctx = a_ctx(dir.path());
    let Some((mut pair, port)) = a_pty_port(dir.path(), "until") else {
        return;
    };
    // The bytes are **line feeds** and not `CR LF`: the pty's own line
    // discipline turns a carriage return into a line feed before the program
    // sees it, and that is the kernel's rule about a terminal — not the
    // program's. A real serial line has no such rule.
    pair.master
        .write(b"one\nREADY\ntwo")
        .expect("the line is written");

    let answer = cmd_serial::recv(&ctx, port.to_str().expect("a path"), Some(2), Some("READY"));
    assert_eq!(answer.code, 0);
    assert_eq!(
        answer.stdout, b"one\nREADY",
        "the answer ends with the text and nothing after it"
    );
}

#[test]
fn a_port_that_does_not_exist_exits_five() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let ctx = a_ctx(dir.path());
    let file = dir.path().join("frame.bin");
    std::fs::write(&file, b"ping").expect("the file");
    let missing = dir.path().join("no-such-port");
    let code = cmd_serial::send(&ctx, missing.to_str().expect("a path"), &file);
    assert_eq!(code, 5, "a device that names nothing exits with 5");

    let answer = cmd_serial::recv(&ctx, missing.to_str().expect("a path"), Some(1), None);
    assert_eq!(answer.code, 5);
    assert!(!answer.stderr.is_empty(), "the refusal says why");

    // `open` refuses the same way — and it refuses **before** the terminal is
    // touched: a device that is not there must not leave the person's
    // terminal in raw mode while it says so.
    let code = cmd_serial::open(&ctx, missing.to_str().expect("a path"));
    assert_eq!(code, 5);
}

/// A **fake port**: it answers with its bytes once, and then it is quiet.
///
/// The bytes are the ones a device sent, and the **signal** says that they
/// were read — so a test can wait for the reading instead of sleeping.
struct FakePort {
    bytes: Vec<u8>,
    said: bool,
    read: Option<mpsc::Sender<()>>,
}

impl Read for FakePort {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.said {
            return Ok(0);
        }
        self.said = true;
        let count = self.bytes.len().min(buf.len());
        buf[..count].copy_from_slice(&self.bytes[..count]);
        if let Some(sender) = self.read.take() {
            let _ = sender.send(());
        }
        Ok(count)
    }
}

impl Write for FakePort {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SerialPort for FakePort {
    fn settings(&self) -> LineSettings {
        LineSettings::from_settings(&emuterra_session::Settings::default())
    }

    fn name(&self) -> &str {
        "COM1"
    }

    fn set_settings(&mut self, _settings: &LineSettings) -> Result<(), PortError> {
        Ok(())
    }
}

/// The **input** of a session that ends when the port has been read.
struct EndsAfterTheRead(mpsc::Receiver<()>);

impl Read for EndsAfterTheRead {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        // The wait is the port's own signal: the session ends when the
        // device's bytes were read, and not a moment before.
        let _ = self.0.recv();
        Ok(0)
    }
}

/// The settings that name the **log**, in the temporary directory.
fn log_settings(dir: &Path, path: &Path, format: &str) {
    let path = path.to_string_lossy().replace('\\', "/");
    std::fs::write(
        dir.join("settings.toml"),
        format!("[serial]\nlog_enabled = true\nlog_path = \"{path}\"\nlog_format = \"{format}\"\n"),
    )
    .expect("the settings are written");
}

/// The **log** of a session over a fake port — the bytes the device sent.
fn the_log(dir: &Path, format: &str) -> Vec<u8> {
    let log = dir.join("session.log");
    log_settings(dir, &log, format);
    let ctx = a_ctx(dir);
    let (sender, receiver) = mpsc::channel();
    let port = FakePort {
        bytes: b"hello\n".to_vec(),
        said: false,
        read: Some(sender),
    };
    let code = cmd_serial::session_of(&ctx, "COM1", port, EndsAfterTheRead(receiver));
    assert_eq!(code, 0, "the session ended: {code}");
    std::fs::read(&log).expect("the log was written")
}

/// The **log** of `emt serial open` is the log the settings name.
#[test]
fn open_writes_the_log_the_settings_name() {
    let dir = tempfile::tempdir().expect("a temporary directory");

    // **Raw**: the bytes as they arrived.
    let written = the_log(dir.path(), "raw");
    assert_eq!(
        written, b"hello\n",
        "the raw log holds the bytes of the device"
    );

    // **Timestamped**: one stamped line per received line.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let written = the_log(dir.path(), "timestamped");
    let text = String::from_utf8_lossy(&written).into_owned();
    assert!(
        text.ends_with(" hello\n"),
        "the stamped line holds the line: {text:?}"
    );
    assert!(
        text.starts_with("20"),
        "the stamped line starts with the stamp: {text:?}"
    );
}

/// A log that is **off** opens no file at all.
#[test]
fn a_log_that_is_off_writes_no_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let log = dir.path().join("session.log");
    std::fs::write(
        dir.path().join("settings.toml"),
        "[serial]\nlog_enabled = false\n",
    )
    .expect("the settings are written");
    let ctx = a_ctx(dir.path());
    let (sender, receiver) = mpsc::channel();
    let port = FakePort {
        bytes: b"hello\n".to_vec(),
        said: false,
        read: Some(sender),
    };
    let code = cmd_serial::session_of(&ctx, "COM1", port, EndsAfterTheRead(receiver));
    assert_eq!(code, 0);
    assert!(
        !log.exists(),
        "a log nobody asked for is a file the person did not want"
    );
}

#[test]
fn the_default_build_has_the_command() {
    let output = crate::test_profile::cli()
        .args(["serial", "--help"])
        .output()
        .expect("the binary runs");
    assert_eq!(
        output.status.code(),
        Some(0),
        "`emt serial --help` has to work: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    for command in ["ls", "open", "send", "recv"] {
        assert!(
            text.contains(command),
            "the help names `{command}`: {text:?}"
        );
    }
}
