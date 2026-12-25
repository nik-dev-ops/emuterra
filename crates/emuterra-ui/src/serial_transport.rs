//! The **serial session** as the window's transport.
//!
//! # What this module is
//!
//! The serial console is a **session like any other**: a [`Transport`] over
//! the port, a third `SessionKind` and a third `RowKind`, and the status bar's
//! `<port> <summary>` text. This module is the **first** of those — the
//! transport — and it is thin on purpose:
//!
//! * the **rules** of a serial session (line mode, local echo, reconnect, the
//!   log) are `emuterra-serial`'s [`SerialSession`], which is **pure** and
//!   tested against a fake port;
//! * the **window** above this line — the grid, the renderer, the key
//!   handling — is the same for a local shell, an SSH channel and a serial
//!   line, so none of it is written twice.
//!
//! # The three rules of the transport
//!
//! 1. **A serial line has no end.** The transport's contract says `Ok(0)` is
//!    the end of the stream, and a serial device does not have one: the bytes
//!    stop when the device stops sending. So "nothing yet" is
//!    [`io::ErrorKind::WouldBlock`] and never `Ok(0)` — a `Ok(0)` would close
//!    the tab of a device that is merely quiet.
//! 2. **A disconnect is a status, not a closed tab.** The port's failure is
//!    therefore **not** an I/O error the window would see — the session keeps
//!    the reason, the transport says "nothing yet", and the **status bar**
//!    says the port is disconnected.
//! 3. **The clock is the transport's.** The model takes the time as an
//!    argument so that it stays pure, and the transport is the impure layer
//!    that owns it: it hands the wall-clock time, advanced by the monotonic
//!    clock, to [`SerialSession::tick`], which is what reopens a dead port
//!    when `serial.auto_reconnect` is on and stamps the timestamped log.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use emuterra_serial::{
    LineSettings, LogFormat, PortError, SerialLog, SerialPort, SerialSession, SessionError,
    SessionSettings,
};

use crate::transport::{SerialStatus, Transport};

/// A serial session behind the window's [`Transport`] trait.
///
/// `P` is the port and `F` the **opener** — the function that opens a port by
/// name and line. Both are parameters, so a test can put a **fake** port
/// behind the transport and never touch a device.
pub struct SerialTransport<P, F>
where
    P: SerialPort + Send,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError> + Send,
{
    /// The session — the rules, the state and the port.
    session: SerialSession<P, F>,
    /// When the session was opened.
    opened: Instant,
    /// The wall-clock time of `opened`, in milliseconds since the Unix epoch.
    opened_unix_ms: u64,
}

impl<P, F> SerialTransport<P, F>
where
    P: SerialPort + Send,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError> + Send,
{
    /// A transport over an open session.
    pub fn new(mut session: SerialSession<P, F>) -> Self {
        let opened_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            });
        session.tick(opened_unix_ms);
        Self {
            session,
            opened: Instant::now(),
            opened_unix_ms,
        }
    }

    /// The session itself, for a caller that needs a fact of it.
    pub fn session(&self) -> &SerialSession<P, F> {
        &self.session
    }

    /// The session itself, mutably — for the log the caller finishes.
    pub fn session_mut(&mut self) -> &mut SerialSession<P, F> {
        &mut self.session
    }

    /// **Why the log stopped**, when it did.
    ///
    /// A log that stopped without saying so is a log a person trusts when
    /// they should not — and the window says it on the strip.
    pub fn log_error(&self) -> Option<&str> {
        self.session.log_error()
    }

    /// **What the status bar says** about this session.
    ///
    /// The port, the line in force (`115200 8N1`), whether the port is open,
    /// and the reason it is not — the reason is the port's own, kept by the
    /// session, and a person who unplugged a device needs to be told what the
    /// program saw.
    pub fn status(&self) -> SerialStatus {
        SerialStatus {
            port: self.session.name().to_string(),
            line: self.session.line().summary(),
            connected: self.session.is_connected(),
            reason: self.session.last_error().map(str::to_string),
            backlog: self.session.pending_bytes(),
        }
    }

    /// The time the model's clock is at, in milliseconds.
    ///
    /// Milliseconds since the Unix epoch, so a timestamped log carries the
    /// real time. It advances with the monotonic clock, so a change of the
    /// system clock does not disturb the reconnect delay.
    fn now_ms(&self) -> u64 {
        let elapsed = u64::try_from(self.opened.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.opened_unix_ms.saturating_add(elapsed)
    }
}

impl<P, F> Drop for SerialTransport<P, F>
where
    P: SerialPort + Send,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError> + Send,
{
    /// **Finishes the log** when the session goes.
    ///
    /// A device whose last line has no newline — a boot prompt, the end of a
    /// capture — must still reach the log: the line is stamped and written
    /// when the session ends, and not a moment later.
    fn drop(&mut self) {
        let seconds = i64::try_from(self.now_ms() / 1000).unwrap_or(0);
        if let Some(log) = self.session.log_mut() {
            let _ = log.finish(seconds);
        }
    }
}

impl<P, F> Transport for SerialTransport<P, F>
where
    P: SerialPort + Send,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError> + Send,
{
    /// **Reads what the device has said.**
    ///
    /// `WouldBlock` means "nothing yet" — the transport's own rule, and the
    /// reason a quiet device does not close its tab.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // The **reconnect** happens here, because this is the only place the
        // window comes back to the transport: a port that died is reopened
        // when the delay has passed, and the delay is the model's.
        self.session.tick(self.now_ms());
        match self.session.read(buf) {
            Ok(0) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                emuterra_session::tr!("serial-transport.nothing-yet"),
            )),
            Ok(read) => Ok(read),
            // A port that is gone is a **status**, not an end and not a fault:
            // the reason is in the session, and the status bar says it.
            Err(SessionError::Disconnected) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                emuterra_session::tr!("serial-transport.disconnected"),
            )),
            Err(SessionError::Io(_)) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                emuterra_session::tr!("serial-transport.disconnected"),
            )),
            Err(SessionError::Busy) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                emuterra_session::tr!("serial-transport.busy"),
            )),
        }
    }

    /// **Writes what the person typed.**
    ///
    /// The line mode and the local echo are the **session's** rules
    /// (`serial.line_mode`, `serial.echo`), so the bytes that reach the
    /// device are the bytes the model decided on.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self.session.write(bytes) {
            Ok(written) => Ok(written),
            Err(SessionError::Disconnected) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                emuterra_session::tr!("serial-transport.disconnected"),
            )),
            Err(SessionError::Io(err)) => Err(err),
            // The device is not taking output and the session's buffer is
            // full: the bytes were refused, and the caller is told.
            Err(SessionError::Busy) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                emuterra_session::tr!("serial-transport.busy"),
            )),
        }
    }

    /// A serial line has **no window size**.
    ///
    /// The answer is `Ok(())` and not an error: the device does not resize,
    /// and a window that is made bigger must not close a tab because of it.
    /// The **grid** is resized by the session itself, and that is the half
    /// that matters.
    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    /// A serial line has **no exit status**.
    ///
    /// `Ok(None)` is the honest answer: the device does not exit, and the port
    /// that is gone is a **disconnection** the status bar says.
    fn child_status(&mut self) -> io::Result<Option<crate::transport::TransportExit>> {
        Ok(None)
    }

    /// The code that serves this session never panics — the model is pure and
    /// the port's errors are values.
    fn fault(&mut self) -> Option<String> {
        None
    }

    /// **Why the session's log stopped**, when it did.
    ///
    /// A log that stopped without saying so is a log a person trusts when
    /// they should not, and the window says it on the strip.
    fn serial_log_error(&self) -> Option<String> {
        self.log_error().map(str::to_string)
    }

    /// A serial device is **on this machine**.
    ///
    /// The same answer a local shell gives, and for the same reason: the
    /// images a device sends are not a server's.
    fn is_remote(&self) -> bool {
        false
    }

    /// **Opens the device again** — the person's *Reconnect*.
    ///
    /// The session is what knows the port and the line, so the session is
    /// what opens it — and the reason a port that is not there is **kept**,
    /// so the status strip says why the device did not come back.
    fn reconnect(&mut self) -> io::Result<()> {
        self.session.reconnect().map_err(io::Error::other)
    }

    /// The **serial** facts of this transport.
    fn serial_status(&self) -> Option<SerialStatus> {
        Some(self.status())
    }
}

/// The port of **this** platform.
#[cfg(unix)]
pub type PlatformPort = emuterra_serial::UnixPort;

/// The port of **this** platform.
#[cfg(windows)]
pub type PlatformPort = emuterra_serial::WindowsPort;

/// Opens a port of this platform with a line.
///
/// The one place the platform's port is named, so the window and the command
/// line open a device the same way: `emt serial open` uses the same
/// crate's `open`, and a window that opened a device differently from the
/// shell would be a window whose device does not behave like the one the
/// person tested.
pub fn open_platform_port(name: &str, line: &LineSettings) -> Result<PlatformPort, PortError> {
    PlatformPort::open(name, line)
}

/// The sidebar's rows for the **Serial** section.
///
/// The **folder** and the devices under it, in the order the model gives them:
/// the profiles first and the ports after. The folder is the section's name
/// and the devices are its rows, and every one of them is a
/// [`crate::chrome::RowKind::Serial`] row — a device is neither a host nor a
/// local shell.
///
/// An **empty** list is an empty list and not a folder with nothing in it: a
/// section that is there and shows no device is a promise the machine cannot
/// keep.
pub fn serial_tree_rows(
    rows: &[emuterra_session::hosts::SerialRow],
) -> Vec<crate::chrome::TreeRow> {
    if rows.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(rows.len() + 1);
    out.push(crate::chrome::TreeRow {
        depth: 0,
        label: emuterra_session::tr!("serial.section"),
        kind: crate::chrome::RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    });
    for row in rows {
        out.push(crate::chrome::TreeRow {
            depth: 1,
            label: row.label.clone(),
            kind: crate::chrome::RowKind::Serial,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
    }
    out
}

/// The four **session rules** a serial session runs with.
///
/// They are the settings' own (`serial.echo`, `serial.line_mode`,
/// `serial.auto_reconnect`, `serial.reconnect_delay_ms`), read by
/// `emuterra-serial`'s [`SessionSettings`]. The window owns **no**
/// settings, so the caller reads them and hands them over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialSetup {
    /// The four rules.
    pub session: SessionSettings,
    /// The **log** the session writes.
    pub log: SerialLogSetup,
}

impl SerialSetup {
    /// The rules and the log, read out of the schema by the caller.
    ///
    /// `config` is the program's configuration directory — the one
    /// `serial.log_path`'s empty default means.
    pub fn from_settings(settings: &emuterra_session::Settings, config: &Path) -> SerialSetup {
        SerialSetup {
            session: SessionSettings::from_settings(settings),
            log: SerialLogSetup::from_settings(settings, config),
        }
    }
}

/// The **log** a serial session writes, as the settings name it.
///
/// The three keys — `serial.log_enabled`, `serial.log_path` and
/// `serial.log_format` — and the configuration directory the empty path
/// means. The window owns **no** settings, so the caller reads them and
/// hands them over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialLogSetup {
    /// Whether the log is written at all.
    ///
    /// Off is the default, and **off opens no file**: a log path created for a
    /// log nobody asked for is a file the person did not want.
    pub enabled: bool,
    /// The person's own path — empty means the configuration directory.
    pub path: String,
    /// The format in force.
    pub format: LogFormat,
    /// The program's configuration directory.
    pub config: PathBuf,
}

impl SerialLogSetup {
    /// The log's own three keys, read out of the schema by the caller.
    pub fn from_settings(settings: &emuterra_session::Settings, config: &Path) -> SerialLogSetup {
        SerialLogSetup {
            enabled: settings.bool_or_default("serial.log_enabled"),
            path: settings.str_or_default("serial.log_path").to_string(),
            format: LogFormat::from_word(settings.str_or_default("serial.log_format")),
            config: config.to_path_buf(),
        }
    }

    /// **Opens the log for that device** — or answers `None` when the log is
    /// off.
    ///
    /// The file is the crate's own (`emuterra_serial::SerialLog`), so the
    /// window writes the **same** log in the **same** format as the command
    /// line: one rule about the path and the format, in one place.
    pub fn open(&self, port_name: &str) -> io::Result<Option<SerialLog>> {
        SerialLog::open(
            self.enabled,
            &self.path,
            self.format,
            &self.config,
            port_name,
        )
    }
}

/// A **device** the sidebar's *Serial* section offers.
///
/// The label is what the row shows (a profile's name, or a port's name), the
/// port is the **device** — the path it is opened by — and the line is the
/// line it is opened with. The three are **one** decision, so they are one
/// value and the window cannot open a device with another device's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialTarget {
    /// The label the row shows.
    pub label: String,
    /// The device — the path it is opened by.
    pub port: String,
    /// The line the device is opened with.
    pub line: LineSettings,
}
