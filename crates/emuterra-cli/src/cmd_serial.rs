//! `emt serial …` — the serial console from the shell.
//!
//! # What this module is
//!
//! The shell's four doors to the serial console:
//!
//! | command | what it does |
//! |---|---|
//! | `ls` | the ports of this machine, or the person's own `serial.ports` list |
//! | `open PORT\|PROFILE` | attaches the terminal to the line (`~.` detaches, the `cu` convention) |
//! | `send PORT FILE` | writes the file's bytes **as they are** — no modem protocol |
//! | `recv PORT [--timeout S] [--until TEXT]` | reads the bytes, and stops at a text |
//!
//! The command is in the **default** build: the serial console touches **no SSH** and **no
//! credential store**, so it does not need the `trust` feature and the fast scripting binary keeps
//! its size. The port itself, the line settings, the enumeration and the profiles are
//! `emuterra-serial`'s and `emuterra-session`'s; this module is the **wiring** and holds no rule of
//! its own.
//!
//! # The two conventions that are not ours
//!
//! * **`~.` on a line of its own detaches.** It is `cu`'s escape and the only
//!   one this build honours; the person types `Enter`, `~`, `.` and the
//!   terminal is given back.
//! * **A port is a path and a profile is a name.** The two are one argument:
//!   a name that `serial_profiles.toml` knows is a profile (its own port and
//!   line), and anything else is the port path itself.
//!
//! # The keys read here
//!
//! `serial.ports` and `serial.scan_usb` through `emuterra_serial::list_ports`,
//! the five line keys through `LineSettings::from_settings`, and a profile's
//! own five through `SerialProfile::effective`. **This module adds no settings
//! key**: every value it opens a line with comes from the schema.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clap::Subcommand;
use emuterra_ptyx::RawMode;
use emuterra_serial::{
    list_ports, platform_listing, FlowControl, LineSettings, Parity, PortError, PortKind,
    SerialLog, SerialPort,
};
use emuterra_session::serial_profiles::serial_profiles_file_beside;
use emuterra_session::{Paths, SerialProfileStore};

use crate::{Ctx, Output, EXIT_CONFIG, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK};

/// The pause between two reads of a port that has nothing to say.
///
/// It is a **loop granularity** and not a product setting: a serial line is
/// polled, and the value is small enough that a person cannot feel it and
/// large enough that a waiting command is not a busy loop. Nothing a person
/// can configure depends on it.
const POLL: Duration = Duration::from_millis(5);

/// The commands of `emt serial`.
#[derive(Subcommand)]
pub enum SerialAction {
    /// List the serial ports of this machine
    Ls,
    /// Attach the terminal to a port, or to a saved serial profile
    ///
    /// Type `~.` on a new line to detach.
    Open {
        /// The port path, or the name of a serial profile
        #[arg(value_name = "PORT|PROFILE")]
        target: String,
    },
    /// Write a file's bytes to a port, as they are
    ///
    /// Bytes are sent unchanged.
    Send {
        /// The port path, or the name of a saved profile
        #[arg(value_name = "PORT")]
        port: String,
        /// The file whose bytes are written
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
    /// Read from a port and write the bytes to standard output
    ///
    /// Reads until Ctrl+C unless `--until` or `--timeout` is given.
    Recv {
        /// The port path, or the name of a saved profile
        #[arg(value_name = "PORT")]
        port: String,
        /// Stop after this many seconds, whatever has arrived
        #[arg(long, value_name = "S")]
        timeout: Option<u64>,
        /// Stop when this text has arrived — and print it with the bytes before it
        #[arg(long, value_name = "TEXT")]
        until: Option<String>,
    },
}

/// `emt serial …` — the choice of the four commands.
pub fn run(ctx: &Ctx, action: SerialAction) -> u8 {
    match action {
        SerialAction::Ls => ls_output(ctx).print(),
        SerialAction::Open { target } => open(ctx, &target),
        SerialAction::Send { port, file } => send(ctx, &port, &file),
        SerialAction::Recv {
            port,
            timeout,
            until,
        } => {
            let outcome = recv(ctx, &port, timeout, until.as_deref());
            if !outcome.stderr.is_empty() {
                eprint!("{}", outcome.stderr);
            }
            if !outcome.stdout.is_empty() {
                // The bytes go to stdout **as they are**: standard output is
                // data, and a serial line carries bytes and not text.
                let _ = std::io::stdout().write_all(&outcome.stdout);
                let _ = std::io::stdout().flush();
            }
            outcome.code
        }
    }
}

/// The English word of a port's kind, as `--json` and the table print it.
fn kind_word(kind: PortKind) -> &'static str {
    match kind {
        PortKind::Usb => "usb",
        PortKind::Builtin => "builtin",
        PortKind::Configured => "configured",
    }
}

/// The ports of this machine, as the command computes them.
///
/// It is a function and not a `println!` because "the listing names every
/// port" is a claim about **bytes**, and a test cannot read the process's
/// stdout. `run` prints what this hands back and changes nothing.
pub fn ls_output(ctx: &Ctx) -> Output {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => {
            return Output::fault(format!("✗ {error}\n"), error.exit_code());
        }
    };
    let ports = list_ports(&settings, &platform_listing());

    if ctx.json {
        let value = serde_json::json!({
            "ports": ports.iter().map(|port| serde_json::json!({
                "name": port.name,
                "path": port.path,
                "kind": kind_word(port.kind),
            })).collect::<Vec<_>>(),
        });
        let text = serde_json::to_string_pretty(&value).unwrap_or_default();
        return Output::data(format!("{text}\n"), EXIT_OK);
    }

    let mut text = String::new();
    if ports.is_empty() {
        // The empty answer is explicit, and it names the way to fill it: a
        // bare header would read as a machine that has ports and would not
        // list them.
        return Output {
            stdout: String::new(),
            stderr:
                "no serial ports were found — `serial.ports` in settings.toml names them by hand\n"
                    .to_string(),
            code: EXIT_OK,
        };
    }
    text.push_str(&format!("{:<16} {:<11} {}\n", "NAME", "KIND", "PATH"));
    for port in &ports {
        text.push_str(&format!(
            "{} {:<11} {}\n",
            crate::table::pad(&port.name, 16),
            kind_word(port.kind),
            port.path
        ));
    }
    Output::data(text, EXIT_OK)
}

/// The port and the line a target names.
///
/// A target that `serial_profiles.toml` knows is that profile's port and
/// line; anything else is the port path, opened with the settings' line. A
/// profiles file that cannot be read does **not** stop a port from being
/// opened: the fault is said on stderr and the target is taken as a port,
/// because a damaged preferences file must not take the device away.
fn resolve_target(
    ctx: &Ctx,
    target: &str,
) -> Result<(String, LineSettings, Option<String>), Output> {
    let settings = ctx
        .settings_lenient()
        .map_err(|error| Output::fault(format!("✗ {error}\n"), error.exit_code()))?;

    let path = match &ctx.bookmarks_path {
        Some(bookmarks) => serial_profiles_file_beside(bookmarks),
        None => Paths::resolve().serial_profiles_file(),
    };
    let settings_path = ctx
        .settings_path
        .clone()
        .unwrap_or_else(|| Paths::resolve().settings_file());
    let store = SerialProfileStore::with_settings(path, settings_path);

    match store.profile(target) {
        Ok(Some(profile)) => {
            let effective = profile.effective(&settings);
            let line = LineSettings {
                baud: effective.baud,
                parity: Parity::from_word(&effective.parity),
                data_bits: effective.data_bits,
                stop_bits: effective.stop_bits,
                flow: FlowControl::from_word(&effective.flow),
            };
            Ok((effective.port, line, Some(effective.name)))
        }
        Ok(None) => Ok((
            target.to_string(),
            LineSettings::from_settings(&settings),
            None,
        )),
        Err(error) => {
            if !ctx.quiet {
                eprintln!(
                    "serial: {}",
                    crate::i18n::t_with(
                        "cmd.serial.port-taken",
                        &[("why", &error.to_string()), ("target", target)]
                    )
                );
            }
            Ok((
                target.to_string(),
                LineSettings::from_settings(&settings),
                None,
            ))
        }
    }
}

/// The exit code of a port fault.
fn port_fault(error: &PortError) -> u8 {
    match error {
        PortError::Open { .. } => EXIT_NOT_FOUND,
        PortError::Configure { .. } | PortError::UnsupportedSpeed { .. } => EXIT_CONFIG,
    }
}

/// The port of this platform, opened with its line.
#[cfg(unix)]
fn open_port(name: &str, line: &LineSettings) -> Result<emuterra_serial::UnixPort, PortError> {
    emuterra_serial::UnixPort::open(name, line)
}

/// The port of this platform, opened with its line.
#[cfg(windows)]
fn open_port(name: &str, line: &LineSettings) -> Result<emuterra_serial::WindowsPort, PortError> {
    emuterra_serial::WindowsPort::open(name, line)
}

/// `emt serial open PORT|PROFILE`.
///
/// The port is opened **before** the terminal is changed: a device that is
/// not there must not leave the person's terminal in raw mode while it says
/// so. The raw-mode guard is `emuterra-ptyx`'s, and it restores the terminal
/// on drop **and** by a panic hook.
pub fn open(ctx: &Ctx, target: &str) -> u8 {
    let (name, line, profile) = match resolve_target(ctx, target) {
        Ok(resolved) => resolved,
        Err(output) => return output.print(),
    };
    let port = match open_port(&name, &line) {
        Ok(port) => port,
        Err(error) => {
            eprintln!("✗ {error}");
            return port_fault(&error);
        }
    };
    if !ctx.quiet {
        match &profile {
            Some(profile) => eprintln!(
                "serial: {}",
                crate::i18n::t_with(
                    "cmd.serial.opened-with-profile",
                    &[
                        ("name", &name),
                        ("what", &line.summary()),
                        ("profile", profile),
                    ],
                )
            ),
            None => eprintln!(
                "serial: {}",
                crate::i18n::t_with(
                    "cmd.serial.opened",
                    &[("name", &name), ("what", &line.summary())]
                )
            ),
        }
        eprintln!("serial: {}", crate::i18n::t("cmd.serial.detach-hint"));
    }

    let _raw = match RawMode::enter() {
        Ok(raw) => raw,
        Err(error) => {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with("cmd.serial.no-raw", &[("why", &error.to_string())])
            );
            return EXIT_GENERAL;
        }
    };

    let stdin = std::io::stdin();
    let input = stdin.lock();
    session_of(ctx, &name, port, input)
}

/// **The session of an open port** — the log the settings name, and the bytes.
///
/// The port is open and the terminal is raw; this is what happens next. The
/// **input** is an argument so that the session can be walked without a
/// terminal — a test gives it bytes of its own and reads the file the log
/// wrote.
pub fn session_of<P, R>(ctx: &Ctx, name: &str, port: P, input: R) -> u8
where
    P: SerialPort + Send + 'static,
    R: Read,
{
    attach_to(port, input, open_log(ctx, name))
}

/// **The log the settings name** — the window's own log, opened the same way.
///
/// The three keys — `serial.log_enabled`, `serial.log_path` and
/// `serial.log_format` — are read by [`SerialLog::from_settings`], which is
/// the **same** function the window's [`SerialLogSetup`] calls: one rule
/// about the path and the format, in one place.
///
/// A log that cannot be opened is **said on stderr** and the session goes on:
/// the person asked for a console, and a console that stops because a file
/// could not be written is not what they asked for.
fn open_log(ctx: &Ctx, port_name: &str) -> Option<SerialLog> {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("✗ {error}");
            return None;
        }
    };
    match SerialLog::from_settings(&settings, &config_dir(ctx), port_name) {
        Ok(log) => log,
        Err(error) => {
            eprintln!(
                "serial: {}",
                crate::i18n::t_with("cmd.serial.no-log", &[("why", &error.to_string())])
            );
            None
        }
    }
}

/// **The configuration directory** the empty `serial.log_path` means.
///
/// The **settings file's** own directory when the person named one — the
/// file and the log are then in one place, and a test's temporary directory
/// is the only directory a test writes in — and the program's own
/// configuration directory otherwise.
fn config_dir(ctx: &Ctx) -> PathBuf {
    ctx.settings_path
        .as_ref()
        .and_then(|path| path.parent())
        .map(|dir| dir.to_path_buf())
        .unwrap_or_else(|| Paths::resolve().config)
}

/// The **seconds** the stamped log takes — the clock, read once per write.
fn seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or_default()
}

/// The byte loop, with the **input** and the **log** as arguments.
///
/// The input is a parameter so that the loop can be walked without a
/// terminal: a test gives it bytes of its own and reads the file the log
/// wrote. The product's own call is [`session_of`], which hands over the
/// standard input.
pub fn attach_to<P, R>(port: P, input: R, log: Option<SerialLog>) -> u8
where
    P: SerialPort + Send + 'static,
    R: Read,
{
    let port = Arc::new(Mutex::new(port));
    let stop = Arc::new(AtomicBool::new(false));
    // The log is written by the **reader** and finished by the **writer**, so
    // it is behind a lock of its own.
    let log = Arc::new(Mutex::new(log));

    let reader = {
        let port = Arc::clone(&port);
        let stop = Arc::clone(&stop);
        let log = Arc::clone(&log);
        std::thread::spawn(move || {
            let mut stdout = std::io::stdout();
            let mut buffer = [0u8; 1024];
            while !stop.load(Ordering::Relaxed) {
                let read = match port.lock() {
                    // `try_read` and not `read`: the port's own read waits
                    // for the device, and a thread that waits cannot notice
                    // that the person has detached.
                    Ok(mut port) => port.try_read(&mut buffer),
                    Err(_) => Ok(0),
                };
                match read {
                    Ok(0) => {}
                    Ok(count) => {
                        let _ = stdout.write_all(&buffer[..count]);
                        let _ = stdout.flush();
                        write_to_log(&log, &buffer[..count]);
                    }
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            || error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
                std::thread::sleep(POLL);
            }
        })
    };

    let mut stdin = input;
    let mut byte = [0u8; 1];
    let mut at_line_start = true;
    loop {
        match stdin.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                if at_line_start && byte[0] == b'~' {
                    // The escape needs the **next** byte: `~.` leaves, and
                    // anything else is the person's own tilde, written on.
                    let mut next = [0u8; 1];
                    match stdin.read(&mut next) {
                        Ok(1) if next[0] == b'.' => break,
                        Ok(1) => {
                            if write_port(&port, &[b'~', next[0]]).is_err() {
                                break;
                            }
                            at_line_start = next[0] == b'\n' || next[0] == b'\r';
                            continue;
                        }
                        _ => {
                            let _ = write_port(&port, b"~");
                            break;
                        }
                    }
                }
                if write_port(&port, &byte).is_err() {
                    break;
                }
                at_line_start = byte[0] == b'\n' || byte[0] == b'\r';
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }

    stop.store(true, Ordering::Relaxed);
    let _ = reader.join();
    // The **log** is finished: a device whose last line has no newline — a
    // boot prompt, the end of a capture — must still reach the log.
    finish_log(&log);
    EXIT_OK
}

/// Writes the bytes the device sent to the **log**.
///
/// A log that cannot be written is **said on stderr** and given up: the
/// bytes still reach the person, and a log that stopped without saying so
/// is a log somebody trusts when they should not.
fn write_to_log(log: &Arc<Mutex<Option<SerialLog>>>, bytes: &[u8]) {
    let failure = {
        let mut guard = log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_mut() {
            Some(log) => log.write(bytes, seconds()).err(),
            None => None,
        }
    };
    let Some(error) = failure else {
        return;
    };
    eprintln!(
        "serial: {}",
        crate::i18n::t_with("cmd.serial.log-stopped", &[("why", &error.to_string())])
    );
    let mut guard = log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = None;
}

/// Stamps and writes what is left of the **log**.
fn finish_log(log: &Arc<Mutex<Option<SerialLog>>>) {
    let mut guard = log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(log) = guard.as_mut() else {
        return;
    };
    if let Err(error) = log.finish(seconds()) {
        eprintln!(
            "serial: {}",
            crate::i18n::t_with("cmd.serial.log-stopped", &[("why", &error.to_string())])
        );
    }
}

/// Writes bytes to the shared port, and says when the line failed.
fn write_port<P>(port: &Arc<Mutex<P>>, bytes: &[u8]) -> std::io::Result<()>
where
    P: Write,
{
    let mut port = port
        .lock()
        .map_err(|_| std::io::Error::other("the port's lock was poisoned"))?;
    port.write_all(bytes)
}

/// **Writes every byte of a file to the port**, and waits for the device.
///
/// The port's own write is **bounded**: it hands the bytes to a queue and
/// answers at once, and a queue that is full says "not now". The command
/// line is not the window, so it may **wait** — it waits for the queue to
/// empty and then offers the rest. The file is written whole, which is what
/// `serial send` promises.
fn write_everything<P>(port: &mut P, bytes: &[u8]) -> std::io::Result<()>
where
    P: Write,
{
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut sent = 0usize;
    while sent < bytes.len() {
        match port.write(&bytes[sent..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "the port took no bytes",
                ))
            }
            Ok(taken) => sent += taken,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                // The port's queue is full: wait for the device to take what
                // is there, and offer the rest.
                port.flush()?;
                if std::time::Instant::now() >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "the device did not take the output",
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => return Err(error),
        }
    }
    port.flush()
}

/// `emt serial send PORT FILE` — the file's bytes, as they are.
pub fn send(ctx: &Ctx, target: &str, file: &Path) -> u8 {
    let (name, line, _) = match resolve_target(ctx, target) {
        Ok(resolved) => resolved,
        Err(output) => return output.print(),
    };
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with(
                    "cmd.serial.cannot-read",
                    &[
                        ("what", &file.display().to_string()),
                        ("why", &error.to_string()),
                    ],
                )
            );
            return EXIT_NOT_FOUND;
        }
    };
    let mut port = match open_port(&name, &line) {
        Ok(port) => port,
        Err(error) => {
            eprintln!("✗ {error}");
            return port_fault(&error);
        }
    };
    if let Err(error) = write_everything(&mut port, &bytes) {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with(
                "cmd.serial.not-reached",
                &[("name", &name), ("why", &error.to_string())]
            )
        );
        return EXIT_GENERAL;
    }
    if !ctx.quiet {
        eprintln!(
            "serial: {}",
            crate::i18n::t_with(
                "cmd.serial.written",
                &[("count", &bytes.len().to_string()), ("name", &name),],
            )
        );
    }
    EXIT_OK
}

/// What `recv` produced: the bytes for **stdout** and the messages for
/// **stderr** — kept apart so that a test can read the bytes and a person
/// can see the notes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// What the port sent, as it is.
    pub stdout: Vec<u8>,
    /// The messages.
    pub stderr: String,
    /// The exit code.
    pub code: u8,
}

/// The first position at which `needle` appears in `haystack`, if it does.
///
/// A small search of our own: the crate has no `memchr`, and the text a
/// person waits for is short. The comparison is over bytes, so a `--until`
/// that is not valid text cannot be matched by accident.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// `emt serial recv PORT [--timeout S] [--until TEXT]`.
pub fn recv(ctx: &Ctx, target: &str, timeout: Option<u64>, until: Option<&str>) -> Received {
    let (name, line, _) = match resolve_target(ctx, target) {
        Ok(resolved) => resolved,
        Err(output) => {
            return Received {
                stdout: Vec::new(),
                stderr: output.stderr,
                code: output.code,
            }
        }
    };
    let mut port = match open_port(&name, &line) {
        Ok(port) => port,
        Err(error) => {
            return Received {
                stdout: Vec::new(),
                stderr: format!("✗ {error}\n"),
                code: port_fault(&error),
            }
        }
    };
    recv_from(&name, &mut port, timeout, until)
}

/// The read loop, over a port the caller already has.
///
/// The deadline is `--timeout` — **in seconds**, the command's own flag and
/// not the global `--timeout` of a connect (which is in milliseconds): two
/// flags of the same name with two units would be a trap for a script. With
/// no `--timeout` the read waits until `Ctrl+C`.
///
/// The `--until` text is written **with** the bytes and nothing after it: the
/// answer a person waited for is whole, and the next line is not part of the
/// question.
fn recv_from<P>(name: &str, port: &mut P, timeout: Option<u64>, until: Option<&str>) -> Received
where
    P: SerialPort,
{
    let limit = timeout.map(Duration::from_secs);
    let start = Instant::now();
    let needle = until.map(str::as_bytes).filter(|text| !text.is_empty());

    let mut collected: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        match port.try_read(&mut buffer) {
            Ok(0) => {}
            Ok(count) => {
                collected.extend_from_slice(&buffer[..count]);
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return Received {
                    stdout: collected,
                    stderr: format!("✗ the read from {name} failed: {error}\n"),
                    code: EXIT_GENERAL,
                }
            }
        }

        if let Some(needle) = needle {
            if let Some(position) = find(&collected, needle) {
                let end = position + needle.len();
                collected.truncate(end);
                return Received {
                    stdout: collected,
                    stderr: String::new(),
                    code: EXIT_OK,
                };
            }
        }

        if let Some(limit) = limit {
            if start.elapsed() >= limit {
                if needle.is_some() {
                    // The text never came: the command's job was not done,
                    // and a script has to be able to tell.
                    return Received {
                        stdout: collected,
                        stderr: format!("✗ {name}: the text did not arrive within the timeout\n"),
                        code: EXIT_GENERAL,
                    };
                }
                return Received {
                    stdout: collected,
                    stderr: String::new(),
                    code: EXIT_OK,
                };
            }
        }

        std::thread::sleep(POLL);
    }
}
