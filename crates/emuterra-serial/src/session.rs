//! The **serial session model** — line mode, local echo, reconnect and the log.
//!
//! # Why the model is pure
//!
//! The four rules of a serial session — *what is sent now and what waits for
//! `Enter`*, *whether the typed byte is shown*, *when a dead port is reopened*,
//! *what reaches the log* — are decisions, and a decision that lives inside a
//! thread that reads a real device can only be tested with a real device. So the
//! model is **pure over [`SerialPort`]**: it takes a byte stream, it is fed the
//! **time** as an argument, and it opens ports through an **injected opener**.
//!
//! Nothing here reads a clock, spawns a thread or touches a device. The caller
//! (the window's transport, or the shell's `emt serial`) hands in the
//! monotonic milliseconds, calls [`SerialSession::tick`] now and then, and
//! supplies the function that opens a port by name.
//!
//! # Line mode
//!
//! The three words are the schema's own (`serial.line_mode`):
//!
//! | Mode | What is written to the port |
//! |---|---|
//! | `raw` | every byte as it is typed; a serial line carries bytes, not lines |
//! | `line` | nothing until an `Enter` (`\r` or `\n`) arrives, then the whole line, terminator included |
//! | `auto` | `raw` until the **first** `Enter` has been sent, then `line` |
//!
//! `auto` is the schema's default, and it is the mode a console wants: the
//! first thing a person types is usually `Enter`, and a device that echoes
//! nothing makes raw mode look like a dead line. Once the person has pressed
//! `Enter` the session takes over the line discipline.
//!
//! # Local echo
//!
//! With `serial.echo` on, every byte the person **types** is put on the read
//! side, so it is drawn before the device answers. The echo is a fact about
//! typing and not about the line: a byte that is waiting in a line buffer is
//! echoed at once, and the port's own answer is read after the echo is drained.
//!
//! # Reconnect
//!
//! A port that answers an I/O error is **disconnected** — not closed, because the tab stays and its
//! history is not lost. With `serial.auto_reconnect` on, [`SerialSession::tick`] reopens it through
//! the injected opener once `serial.reconnect_delay_ms` has passed; a reopen that fails leaves it
//! disconnected and schedules the next attempt a delay later. With the setting off the session
//! stays disconnected until the caller opens a port itself.

use std::collections::VecDeque;
use std::fmt;
use std::io;

use emuterra_session::Settings;

use crate::log::SerialLog;
use crate::port::{PortError, SerialPort};
use crate::settings::{clamp_to_schema, LineSettings};

/// **How many bytes may wait for the device**, at most.
///
/// A device that is not taking output must not make the program grow without
/// bound: the bytes wait here, and a write that would exceed this is
/// **refused** with [`SessionError::Busy`] — the person is told, and nothing
/// is quietly dropped.
const MAX_PENDING: usize = 1024 * 1024;

/// **What the session says when the device is not taking output.**
///
/// One sentence, in one place: the status strip shows it, and the error
/// carries it.
const BUSY_REASON: &str = "the device is not accepting output";

/// **How a serial line is buffered** — the three words of `serial.line_mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMode {
    /// Every byte goes out as it is typed.
    Raw,
    /// Bytes wait until an `Enter` (`\r` or `\n`), then go out together.
    Line,
    /// `raw` until the first `Enter` has been sent, then `line`.
    Auto,
}

impl LineMode {
    /// The mode of a word of the schema's own vocabulary.
    ///
    /// An unknown word is **`auto`** — the schema's own default — because the
    /// schema has already refused the word and printed its warning, and a
    /// session that invented a fourth mode would be a mode the dialog cannot
    /// show.
    pub fn from_word(word: &str) -> LineMode {
        match word {
            "raw" => LineMode::Raw,
            "line" => LineMode::Line,
            _ => LineMode::Auto,
        }
    }

    /// The word the schema uses.
    pub fn as_str(self) -> &'static str {
        match self {
            LineMode::Raw => "raw",
            LineMode::Line => "line",
            LineMode::Auto => "auto",
        }
    }
}

/// The **four session settings**, read out of the schema.
///
/// **Every default comes from the schema**: a key that is absent falls back to
/// the schema's own value, and the delay is clamped to the schema's own range —
/// this struct holds no copy of a default that could drift away from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionSettings {
    /// `serial.echo` — put what is typed on the read side.
    pub echo: bool,
    /// `serial.line_mode` — when the typed bytes are written.
    pub line_mode: LineMode,
    /// `serial.auto_reconnect` — reopen a dead port.
    pub auto_reconnect: bool,
    /// `serial.reconnect_delay_ms` — how long to wait before reopening.
    pub reconnect_delay_ms: u64,
}

impl SessionSettings {
    /// **Reads the four keys out of the settings.**
    pub fn from_settings(settings: &Settings) -> SessionSettings {
        SessionSettings {
            echo: settings.bool_or_default("serial.echo"),
            line_mode: LineMode::from_word(settings.str_or_default("serial.line_mode")),
            auto_reconnect: settings.bool_or_default("serial.auto_reconnect"),
            reconnect_delay_ms: delay_of(settings),
        }
    }
}

/// The reconnect delay, as a `u64`, clamped to the schema's own range.
fn delay_of(settings: &Settings) -> u64 {
    let value = settings.int_or_default("serial.reconnect_delay_ms");
    let clamped = clamp_to_schema("serial.reconnect_delay_ms", value);
    u64::try_from(clamped).unwrap_or(0)
}

/// **Where the session is** — connected, or waiting to be reopened.
///
/// A disconnected session is not a closed one: the tab, the history and the
/// scrollback stay, and the status bar says **disconnected**. The state
/// therefore carries the facts a status line needs and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// The port is open and bytes flow.
    Connected,
    /// The port answered an error; nothing is written or read.
    Disconnected {
        /// The session's clock (milliseconds) when the port failed.
        since_ms: u64,
        /// When the session will try to reopen the port, or `None` when
        /// `serial.auto_reconnect` is off — in which case it **never** will.
        retry_at_ms: Option<u64>,
    },
}

/// What can go wrong in the session.
///
/// The variants are **kinds**, not sentences: a caller must be able to tell
/// *the port is gone and I am waiting* from *this read failed*, because the
/// first is a state the tab draws and the second is a fault the person is told
/// about.
#[derive(Debug)]
pub enum SessionError {
    /// The port is not open; the session is waiting for a reopen.
    Disconnected,
    /// The port answered an I/O error, and the session is now disconnected.
    Io(io::Error),
    /// The device is **not taking output** and the session's buffer is full.
    ///
    /// The port is **not** disconnected: it is busy, not gone. The bytes that
    /// did not fit were refused, and the person is told.
    Busy,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The **catalogue's** sentence, and not a second copy of it here.
            //
            // The window says this exact sentence to a person, and it says it
            // through the catalogue (`serial-transport.disconnected`); a copy
            // of it in this crate would be a second wording that can drift
            // from the one a person reads.
            SessionError::Disconnected => {
                f.write_str(&emuterra_session::tr!("serial-transport.disconnected"))
            }
            SessionError::Io(err) => write!(f, "the serial port failed: {err}"),
            SessionError::Busy => f.write_str(BUSY_REASON),
        }
    }
}

impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SessionError::Disconnected => None,
            SessionError::Io(err) => Some(err),
            SessionError::Busy => None,
        }
    }
}

impl From<io::Error> for SessionError {
    fn from(err: io::Error) -> SessionError {
        SessionError::Io(err)
    }
}

/// A serial **session**: a port, the four rules in force, and the state of the
/// line.
///
/// `P` is the port and `F` the **opener** — the function that opens a port by
/// name and line. The opener is a parameter and not a platform call so that
/// every test of a reconnect runs in a millisecond and touches no device.
pub struct SerialSession<P, F>
where
    P: SerialPort,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError>,
{
    /// The open port, if the session is connected.
    port: P,
    /// The name the port was opened by — kept because a reopen needs it and a
    /// dead port cannot be asked.
    name: String,
    /// The line the current port is in.
    line: LineSettings,
    /// The four rules in force.
    settings: SessionSettings,
    /// Connected, or disconnected with the time it happened.
    state: SessionState,
    /// The bytes typed with local echo on, waiting to be drawn.
    echo: VecDeque<u8>,
    /// The line mode's buffer: typed bytes that have not reached the port.
    line_buffer: Vec<u8>,
    /// Whether an `Enter` has been **sent** — the fact `auto` turns on.
    sent_enter: bool,
    /// The log, when `serial.log_enabled` was on and the file opened.
    log: Option<SerialLog>,
    /// Why the log was given up, if it was — a log that stopped is said, not
    /// swallowed.
    log_error: Option<String>,
    /// The session's clock, in milliseconds, as the caller last handed it over.
    now_ms: u64,
    /// The last fault, for the status line: the port's reason or the opener's.
    last_error: Option<String>,
    /// The bytes that were taken and are **waiting for the device**.
    ///
    /// A device that is not taking output is not a broken device: the bytes
    /// stay here and go out when the device takes them again. The buffer is
    /// bounded — see [`MAX_PENDING`] — and a write that would exceed it is
    /// **refused** with [`SessionError::Busy`] rather than quietly growing.
    pending: Vec<u8>,
    /// The injected opener: a port by name and line.
    opener: F,
}

impl<P, F> SerialSession<P, F>
where
    P: SerialPort,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError>,
{
    /// **A session over an open port.**
    ///
    /// The line in force is the port's own (`SerialPort::settings`), so the
    /// session cannot disagree with the device about the baud. The clock starts
    /// at zero and the caller moves it with [`SerialSession::tick`].
    pub fn new(port: P, settings: SessionSettings, opener: F) -> SerialSession<P, F> {
        let name = port.name().to_string();
        let line = port.settings();
        SerialSession {
            port,
            name,
            line,
            settings,
            state: SessionState::Connected,
            echo: VecDeque::new(),
            line_buffer: Vec::new(),
            sent_enter: false,
            log: None,
            log_error: None,
            now_ms: 0,
            last_error: None,
            pending: Vec::new(),
            opener,
        }
    }

    /// A session whose four rules are read out of the settings schema.
    pub fn from_settings(port: P, settings: &Settings, opener: F) -> SerialSession<P, F> {
        SerialSession::new(port, SessionSettings::from_settings(settings), opener)
    }

    /// **Attaches a log** — the bytes the port sends are written to it.
    ///
    /// The log is built by [`SerialLog::from_settings`], which reads its own
    /// three keys; a session without one logs nothing and is otherwise exactly
    /// the same session.
    pub fn with_log(mut self, log: SerialLog) -> SerialSession<P, F> {
        self.log = Some(log);
        self
    }

    /// The four rules in force.
    pub fn settings(&self) -> SessionSettings {
        self.settings
    }

    /// **Where the session is.**
    pub fn state(&self) -> SessionState {
        self.state
    }

    /// Whether the port is open.
    pub fn is_connected(&self) -> bool {
        matches!(self.state, SessionState::Connected)
    }

    /// The name the port was opened by.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The line the port is in.
    pub fn line(&self) -> LineSettings {
        self.line
    }

    /// The open port, for a caller that needs a platform fact of it.
    pub fn port(&self) -> &P {
        &self.port
    }

    /// The log, when one is attached.
    pub fn log(&self) -> Option<&SerialLog> {
        self.log.as_ref()
    }

    /// The log, when one is attached, for the caller that finishes it.
    pub fn log_mut(&mut self) -> Option<&mut SerialLog> {
        self.log.as_mut()
    }

    /// Why the log was given up, if it was.
    pub fn log_error(&self) -> Option<&str> {
        self.log_error.as_deref()
    }

    /// The last fault — the port's reason or the opener's — for the status line.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// **Writes what the person typed**, honouring echo and line mode.
    ///
    /// The return value is the number of **input** bytes taken: in line mode a
    /// byte that is waiting for `Enter` was taken even though it has not
    /// reached the port. A write on a disconnected session is
    /// [`SessionError::Disconnected`]; a port error disconnects the session and
    /// is returned.
    ///
    /// ## The device that is not taking output
    ///
    /// A write that the device refuses **right now** — the port answers
    /// `WouldBlock`, which is what a device that stopped taking output says
    /// — is **not** a broken port. The session keeps the bytes, they go out
    /// when the device takes them again (see [`SerialSession::tick`]), and the
    /// person is told that the device is behind. The port is **not**
    /// disconnected: a device that is busy is not a device that is gone.
    pub fn write(&mut self, bytes: &[u8]) -> Result<usize, SessionError> {
        if !self.is_connected() {
            return Err(SessionError::Disconnected);
        }
        if bytes.is_empty() {
            return Ok(0);
        }

        // The echo is a fact about **typing**, so it is queued before the port
        // is asked anything: a device that is slow to answer must not hide the
        // keys the person pressed.
        if self.settings.echo {
            self.echo.extend(bytes.iter().copied());
        }

        let mut outgoing = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            let buffered = match self.settings.line_mode {
                LineMode::Raw => false,
                LineMode::Line => true,
                // `auto` takes the line discipline once an `Enter` has gone
                // out; the first `Enter` itself is part of the raw half.
                LineMode::Auto => self.sent_enter,
            };
            if buffered {
                self.line_buffer.push(byte);
                if is_enter(byte) {
                    outgoing.append(&mut self.line_buffer);
                }
            } else {
                outgoing.push(byte);
                if is_enter(byte) {
                    self.sent_enter = true;
                }
            }
        }

        if !outgoing.is_empty() {
            self.send(&outgoing)?;
        }
        Ok(bytes.len())
    }

    /// **The bytes that are waiting for the device.**
    ///
    /// The number is what the status strip shows a person whose device is not
    /// taking output: the bytes are safe, and they are late.
    pub fn pending_bytes(&self) -> usize {
        self.pending.len()
    }

    /// **Hands the bytes to the port**, and keeps what the port would not take.
    ///
    /// The port answers `WouldBlock` when the device is not taking output at
    /// this moment; the bytes are then **kept** and sent again by
    /// [`SerialSession::tick`]. A port that fails for any other reason is a
    /// port that is gone, and the session says so.
    fn send(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        let mut sent = 0usize;
        while sent < bytes.len() {
            match self.port.write(&bytes[sent..]) {
                Ok(0) => break,
                Ok(taken) => sent += taken,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) => {
                    self.mark_disconnected(err.to_string());
                    return Err(SessionError::Io(err));
                }
            }
        }
        if sent == bytes.len() {
            return Ok(());
        }
        let rest = &bytes[sent..];
        if self.pending.len() + rest.len() > MAX_PENDING {
            // The device is not taking output and the buffer is full: the
            // bytes are **refused**, and the person is told. A buffer that
            // grew without bound would be a memory leak wearing a queue's
            // name.
            self.last_error = Some(BUSY_REASON.to_string());
            return Err(SessionError::Busy);
        }
        self.pending.extend_from_slice(rest);
        self.last_error = Some(BUSY_REASON.to_string());
        Ok(())
    }

    /// **Sends the bytes that are waiting**, as far as the device takes them.
    ///
    /// The tick is the window's own heartbeat, so this is where the bytes a
    /// busy device refused go out — without the window ever waiting for the
    /// device.
    fn flush_pending(&mut self) {
        while !self.pending.is_empty() {
            match self.port.write(&self.pending) {
                Ok(0) => break,
                Ok(taken) => {
                    self.pending.drain(..taken);
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) => {
                    self.mark_disconnected(err.to_string());
                    self.pending.clear();
                    return;
                }
            }
        }
        if self.pending.is_empty() {
            // The device is taking output again: the note about it is stale.
            if self.last_error.as_deref() == Some(BUSY_REASON) {
                self.last_error = None;
            }
        }
    }

    /// **Reads what the device sent**, after the local echo.
    ///
    /// The echo is drained first — the person's own keys are drawn before the
    /// device's answer — and the bytes the port sends are written to the log
    /// when one is attached. `Ok(0)` means *nothing yet*; a port error
    /// disconnects the session and is returned.
    ///
    /// **The read never waits for the device** (`SerialPort::try_read`): the
    /// window pumps every frame, and a blocking read here froze the window the
    /// moment a quiet serial tab was opened.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, SessionError> {
        if !self.is_connected() {
            return Err(SessionError::Disconnected);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if !self.echo.is_empty() {
            let taken = buf.len().min(self.echo.len());
            for (slot, byte) in buf.iter_mut().zip(self.echo.drain(..taken)) {
                *slot = byte;
            }
            return Ok(taken);
        }
        match self.port.try_read(buf) {
            Ok(0) => Ok(0),
            Ok(read) => {
                self.write_log(&buf[..read]);
                Ok(read)
            }
            Err(err) => {
                self.mark_disconnected(err.to_string());
                Err(SessionError::Io(err))
            }
        }
    }

    /// **Opens the port again**, now — the person's *Reconnect*.
    ///
    /// The opener is the session's own, so a port that is opened again is
    /// opened **exactly** like the first one: the same path, the same line,
    /// the same refusals.
    ///
    /// ## Why this is here and not in the window
    ///
    /// Because the session is what knows **which** port to open and **with
    /// which line**, and a window that opened the device by itself would be a
    /// second answer to "what shall be opened".
    ///
    /// A port that is **not** there is not an error of the program: the
    /// reason is kept, the session stays disconnected, and the reason is
    /// returned so that the person is told why.
    pub fn reconnect(&mut self) -> Result<(), String> {
        match (self.opener)(&self.name, &self.line) {
            Ok(port) => {
                self.line = port.settings();
                self.port = port;
                self.state = SessionState::Connected;
                self.last_error = None;
                Ok(())
            }
            Err(err) => {
                let reason = err.to_string();
                self.mark_disconnected(reason.clone());
                Err(reason)
            }
        }
    }

    /// **Moves the session's clock and reopens a dead port when it is due.**
    ///
    /// The time is the caller's — a monotonic count of milliseconds — and it is
    /// the only clock the model has: the timestamped log takes its seconds from
    /// it. Returns `true` exactly when a port was reopened.
    ///
    /// A reopen that fails leaves the session disconnected, records the
    /// opener's reason in [`SerialSession::last_error`], and schedules the next
    /// attempt one `serial.reconnect_delay_ms` later. It is **not** an error of
    /// the tick: the session is still waiting, and a wait that failed once is
    /// still a wait.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        self.now_ms = now_ms;
        // The bytes a busy device refused go out **here**: the tick is the
        // window's heartbeat, so the device is written to without the window
        // ever waiting for it.
        if self.is_connected() {
            self.flush_pending();
        }
        let (since_ms, retry_at_ms) = match self.state {
            SessionState::Connected => return false,
            SessionState::Disconnected {
                since_ms,
                retry_at_ms,
            } => (since_ms, retry_at_ms),
        };
        let Some(retry_at) = retry_at_ms else {
            return false;
        };
        if now_ms < retry_at {
            return false;
        }

        match (self.opener)(&self.name, &self.line) {
            Ok(port) => {
                self.line = port.settings();
                self.port = port;
                self.state = SessionState::Connected;
                self.last_error = None;
                true
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                self.state = SessionState::Disconnected {
                    since_ms,
                    retry_at_ms: Some(now_ms.saturating_add(self.settings.reconnect_delay_ms)),
                };
                false
            }
        }
    }

    /// **Marks the port dead** and schedules the reopen, if the setting is on.
    ///
    /// One transition, in one place: the read path and the write path both go
    /// through here, so they cannot disagree about what disconnected means.
    fn mark_disconnected(&mut self, reason: String) {
        self.last_error = Some(reason);
        self.line_buffer.clear();
        self.pending.clear();
        let retry_at_ms = if self.settings.auto_reconnect {
            Some(self.now_ms.saturating_add(self.settings.reconnect_delay_ms))
        } else {
            None
        };
        self.state = SessionState::Disconnected {
            since_ms: self.now_ms,
            retry_at_ms,
        };
    }

    /// Writes the received bytes to the log, and gives the log up if it fails.
    ///
    /// A log that cannot be written must not lose the bytes the device sent, so
    /// the read still answers them — and the reason is kept, because a log
    /// that stopped without saying so is a log a person trusts when they
    /// should not.
    fn write_log(&mut self, received: &[u8]) {
        let Some(log) = self.log.as_mut() else {
            return;
        };
        let seconds = i64::try_from(self.now_ms / 1000).unwrap_or(0);
        if let Err(err) = log.write(received, seconds) {
            self.log_error = Some(err.to_string());
            self.log = None;
        }
    }
}

impl<P, F> fmt::Debug for SerialSession<P, F>
where
    P: SerialPort,
    F: FnMut(&str, &LineSettings) -> Result<P, PortError>,
{
    /// The name, the line, the state and the rules — **not** the bytes and not
    /// the opener: a debug line is for a person reading a log, and a byte
    /// stream is not what they need.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SerialSession")
            .field("name", &self.name)
            .field("line", &self.line)
            .field("state", &self.state)
            .field("settings", &self.settings)
            .field("buffered", &self.line_buffer.len())
            .finish_non_exhaustive()
    }
}

/// Whether a byte is an `Enter` as a serial line spells it.
///
/// The two spellings are `\r` (the serial convention) and `\n` (the Unix one);
/// a terminal that sends either one has pressed `Enter`, and refusing one of
/// them would leave a person on a device that speaks the other unable to send
/// a line at all.
fn is_enter(byte: u8) -> bool {
    byte == b'\r' || byte == b'\n'
}
