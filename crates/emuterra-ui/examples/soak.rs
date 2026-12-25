//! **The 24-hour soak**: twenty sessions, output, resize and reconnect,
//! against the in-process fixture.
//!
//! ## What it holds, and why those things
//!
//! The harness holds twenty **product** sessions: each one is
//! `emuterra_ui::session::Session`, the same type the window's tab holds — the
//! SSH transport (`transport::SshTransport` over `SyncSession`), the terminal
//! parser, the grid and the scrollback. It is built over a real SSH connection
//! to the fixture of `emuterra-sshcore`, on `127.0.0.1`, through the product's
//! own connect (`emuterra_core::connect`), the product's own config resolution
//! (`emuterra_core::resolve_alias`) and the product's own host-key verifier
//! (`KnownHostsVerifier`, with the fixture's `known_hosts`).
//!
//! A harness that held only sockets would soak the socket, and a harness that
//! read bytes and threw them away would soak nothing: the memory a session
//! grows is the grid and the scrollback, and a soak that never parses output
//! cannot see it.
//!
//! ## What it does every tick
//!
//! * **pumps** every session — the same non-blocking `pump` the render loop
//!   calls, so output is parsed into the grid and the history;
//! * **writes** a line to every session (`--output-hz` times a second), which
//!   the fixture echoes back, so output crosses the connection in both
//!   directions;
//! * **resizes** every session (`--resize-secs`), alternating three sizes, so
//!   the reflow path is exercised for the whole run;
//! * **reconnects** every session (`--reconnect-secs`, staggered), which drops
//!   the connection and the session and builds both again — a session that
//!   does not come back is counted as a failure and retried.
//!
//! ## What it does **not** do
//!
//! It renders nothing: there is no window, no GPU and no display, and the
//! renderer is the one part of a session this harness does not hold. A session
//! that leaks in the renderer would not be seen here, and the row says so.
//!
//! ## The files it writes
//!
//! * `status.json` — the counters, rewritten atomically once a second. The
//!   sampling loop of `ci/soak.sh` reads it and samples the **process's** RSS
//!   and file descriptors itself, from `/proc`, so the two numbers do not come
//!   from the program they describe.
//! * `events.log` — the connects, the reconnects and every fault, one line
//!   each, so a failure has a time and a reason.
//!
//! It touches no real host and no `~/.ssh`: the fixture writes its own
//! configuration and its own keys into a directory that dies with it, and the
//! alias is `fixture` on `127.0.0.1`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

// The fixture the benchmarks and the *first prompt* example share. It is
// included by path for the same reason `first_prompt.rs` does: the module
// lives under `benches/` so it is never in a product's closure, and an example
// reaches it rather than a second fixture being written.
#[path = "../../emuterra-core/benches/common/mod.rs"]
#[allow(
    dead_code,
    reason = "the shared fixture has more than this harness uses; the rest is for the benchmarks and the first-prompt example"
)]
mod common;

use common::Fixture;

/// The alias the fixture's `session.config` gives the loopback server.
const FIXTURE_ALIAS: &str = "fixture";

/// How long one tick sleeps. The loop is non-blocking by construction
/// (`Session::pump`), so this is the harness's own pace and not a wait.
const TICK: Duration = Duration::from_millis(10);

/// How long a failed session waits before it is tried again.
const RETRY: Duration = Duration::from_secs(5);

/// The sizes a session alternates between, so `window-change` and the reflow
/// are both exercised. Every pair is a legal terminal.
const SIZES: [(u16, u16); 3] = [(80, 24), (120, 30), (100, 40)];

fn main() -> std::process::ExitCode {
    let options = match Options::parse(std::env::args().skip(1).collect()) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("soak: {message}");
            eprintln!(
                "usage: soak --out DIR [--sessions N] [--seconds N | --hours N] \
                 [--reconnect-secs N] [--resize-secs N] [--output-hz N] [--status-secs N]"
            );
            return std::process::ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("soak: {message}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// What the command line asked for.
struct Options {
    /// How many sessions are held at once.
    sessions: usize,
    /// How long the run lasts.
    duration: Duration,
    /// Where `status.json` and `events.log` go.
    out: PathBuf,
    /// How often one session is reconnected, in seconds.
    reconnect_secs: u64,
    /// How often one session is resized, in seconds.
    resize_secs: u64,
    /// How many output lines one session writes per second.
    output_hz: f64,
    /// How often `status.json` is rewritten, in seconds.
    status_secs: u64,
}

impl Options {
    fn parse(args: Vec<String>) -> Result<Options, String> {
        let mut options = Options {
            sessions: 20,
            duration: Duration::from_secs(24 * 60 * 60),
            out: PathBuf::new(),
            reconnect_secs: 900,
            resize_secs: 5,
            output_hz: 4.0,
            status_secs: 1,
        };
        let mut at = 0;
        while at < args.len() {
            let flag = args[at].as_str();
            let value = |at: usize| -> Result<&str, String> {
                args.get(at + 1)
                    .map(String::as_str)
                    .ok_or_else(|| format!("{flag} wants a value"))
            };
            match flag {
                "--out" => options.out = PathBuf::from(value(at)?),
                "--sessions" => options.sessions = number::<usize>(value(at)?, flag)?,
                "--seconds" => {
                    options.duration = Duration::from_secs(number::<u64>(value(at)?, flag)?);
                }
                "--hours" => {
                    options.duration = Duration::from_secs(number::<u64>(value(at)?, flag)? * 3600);
                }
                "--reconnect-secs" => {
                    options.reconnect_secs = number::<u64>(value(at)?, flag)?;
                }
                "--resize-secs" => options.resize_secs = number::<u64>(value(at)?, flag)?,
                "--output-hz" => options.output_hz = number::<f64>(value(at)?, flag)?,
                "--status-secs" => options.status_secs = number::<u64>(value(at)?, flag)?,
                other => return Err(format!("unknown flag `{other}`")),
            }
            at += 2;
        }
        if options.out.as_os_str().is_empty() {
            return Err("--out DIR is required".to_string());
        }
        if options.sessions == 0 {
            return Err("--sessions must be at least one".to_string());
        }
        if options.duration.is_zero() {
            return Err("the duration must be more than zero".to_string());
        }
        Ok(options)
    }
}

/// A number from the command line, with the flag's name in the complaint.
fn number<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String> {
    text.parse::<T>()
        .map_err(|_| format!("{flag} wants a number, not `{text}`"))
}

/// One held session: the product's session, and what the harness counted.
struct Slot {
    /// The session, when it is up.
    live: Option<emuterra_ui::session::Session>,
    /// When the next connect attempt is allowed — immediately at the start,
    /// and `RETRY` after a failure, so a refused connect does not spin.
    next_attempt: Instant,
    /// When the next reconnect is due.
    next_reconnect: Instant,
    /// When the next resize is due.
    next_resize: Instant,
    /// When the next output line is due.
    next_output: Instant,
    /// Which of [`SIZES`] is in force.
    size: usize,
    /// The number of the next output line.
    line: u64,
    /// The bytes written to the session.
    written: u64,
    /// How many resizes were done.
    resizes: u64,
    /// How many reconnects were done (the successful ones).
    reconnects: u64,
    /// How many connects failed, first or later.
    failures: u64,
    /// The last reason a connect or a pump failed.
    last_error: Option<String>,
}

impl Slot {
    /// A slot that is not connected yet, its first attempt due now.
    fn new(index: usize, sessions: usize, options: &Options, now: Instant) -> Slot {
        // The reconnects are staggered over the interval: twenty sessions that
        // drop at the same instant would be one event measured twenty times,
        // and nineteen of them would be down while the twentieth reconnects.
        let stagger = Duration::from_secs(
            (options.reconnect_secs as usize * index)
                .checked_div(sessions)
                .unwrap_or(0) as u64,
        );
        Slot {
            live: None,
            next_attempt: now,
            next_reconnect: now + Duration::from_secs(options.reconnect_secs) + stagger,
            next_resize: now + Duration::from_secs(options.resize_secs),
            next_output: now,
            size: 0,
            line: 0,
            written: 0,
            resizes: 0,
            reconnects: 0,
            failures: 0,
            last_error: None,
        }
    }
}

/// The counters `status.json` carries.
#[derive(Default)]
struct Counters {
    connected: usize,
    failed: usize,
    output_bytes: u64,
    resizes: u64,
    reconnects: u64,
    failures: u64,
}

fn run(options: &Options) -> Result<(), String> {
    std::fs::create_dir_all(&options.out).map_err(|e| format!("{}: {e}", options.out.display()))?;
    let mut events = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(options.out.join("events.log"))
        .map_err(|e| format!("{}: {e}", options.out.join("events.log").display()))?;
    let status = options.out.join("status.json");

    // The fixture: a real `russh` server on the loopback, in this process, with
    // its own host key, its own client key and its own configuration.
    let fixture = Fixture::start("soak");
    let started = Instant::now();
    let deadline = started + options.duration;
    let mut slots: Vec<Slot> = (0..options.sessions)
        .map(|index| Slot::new(index, options.sessions, options, started))
        .collect();

    let _ = writeln!(
        events,
        "start sessions={} seconds={} reconnect_secs={} resize_secs={} output_hz={} port={}",
        options.sessions,
        options.duration.as_secs(),
        options.reconnect_secs,
        options.resize_secs,
        options.output_hz,
        fixture.port
    );
    println!(
        "soak: {} sessions for {} s against 127.0.0.1:{}",
        options.sessions,
        options.duration.as_secs(),
        fixture.port
    );

    let mut next_status = started;
    // Assigned before every read: in the sampling branch of the loop, and once
    // more after it for the final row.
    let mut counters;
    let mut ticker = Instant::now();

    while Instant::now() < deadline {
        let now = Instant::now();

        for (index, slot) in slots.iter_mut().enumerate() {
            // 1. Connect, or try again after a failure. The first attempt is
            //    due immediately; a retry waits out `RETRY`.
            if slot.live.is_none() && now >= slot.next_attempt {
                match connect_once(&fixture) {
                    Ok(session) => {
                        slot.live = Some(session);
                        slot.last_error = None;
                        let _ = writeln!(events, "{} connect session={index} ok", elapsed(started));
                    }
                    Err(reason) => {
                        slot.failures += 1;
                        slot.last_error = Some(reason.clone());
                        slot.next_attempt = now + RETRY;
                        let _ = writeln!(
                            events,
                            "{} connect session={index} failed: {reason}",
                            elapsed(started)
                        );
                    }
                }
                // A slot that could not connect has nothing to pump this tick.
                if slot.live.is_none() {
                    continue;
                }
            }

            // 2. Pump what arrived. A fault or an EOF is a finding: the
            //    fixture does not close a session on its own.
            let Some(session) = slot.live.as_mut() else {
                continue;
            };
            if let Err(error) = session.pump() {
                slot.failures += 1;
                slot.last_error = Some(format!("pump: {error}"));
                let _ = writeln!(
                    events,
                    "{} pump session={index} failed: {error}",
                    elapsed(started)
                );
                slot.live = None;
                slot.next_attempt = now + RETRY;
                continue;
            }
            if session.is_eof() {
                slot.failures += 1;
                slot.last_error = Some("the session ended (EOF)".to_string());
                let _ = writeln!(
                    events,
                    "{} eof session={index} — the fixture closed the channel",
                    elapsed(started)
                );
                slot.live = None;
                slot.next_attempt = now + RETRY;
                continue;
            }

            // 3. Output: a line the fixture echoes back.
            if now >= slot.next_output {
                slot.line += 1;
                let line = format!(
                    "\x1b[3{}m[{index:02}] soak {}\x1b[0m the quick brown fox jumps over the lazy dog {}\r\n",
                    index % 7 + 1,
                    slot.line,
                    slot.line
                );
                match session.write_input(line.as_bytes()) {
                    Ok(()) => slot.written += line.len() as u64,
                    Err(error) => {
                        slot.failures += 1;
                        slot.last_error = Some(format!("write: {error}"));
                        let _ = writeln!(
                            events,
                            "{} write session={index} failed: {error}",
                            elapsed(started)
                        );
                        slot.live = None;
                        slot.next_attempt = now + RETRY;
                        continue;
                    }
                }
                let period = Duration::from_secs_f64(1.0 / options.output_hz.max(0.01));
                slot.next_output = now + period;
            }

            // 4. Resize, alternating the three sizes.
            if now >= slot.next_resize {
                slot.size = (slot.size + 1) % SIZES.len();
                let (cols, rows) = SIZES[slot.size];
                if let Err(error) = session.resize(cols, rows) {
                    slot.failures += 1;
                    slot.last_error = Some(format!("resize: {error}"));
                    let _ = writeln!(
                        events,
                        "{} resize session={index} failed: {error}",
                        elapsed(started)
                    );
                    slot.live = None;
                    slot.next_attempt = now + RETRY;
                    continue;
                }
                slot.resizes += 1;
                slot.next_resize = now + Duration::from_secs(options.resize_secs.max(1));
            }

            // 5. Reconnect: drop the session and the connection it rides, and
            //    build both again on the next pass.
            if now >= slot.next_reconnect {
                slot.live = None;
                slot.reconnects += 1;
                slot.next_attempt = now;
                slot.next_reconnect = now + Duration::from_secs(options.reconnect_secs.max(1));
                let _ = writeln!(
                    events,
                    "{} reconnect session={index} (dropping the connection)",
                    elapsed(started)
                );
            }
        }

        if now >= next_status {
            counters = count(&slots);
            write_status(&status, started, options.sessions, &counters, &slots)?;
            next_status = now + Duration::from_secs(options.status_secs.max(1));
        }

        // The tick's own pace. A tick that ran long (a reconnect is a
        // handshake) is not made up for: the next one is now.
        let elapsed_tick = ticker.elapsed();
        if elapsed_tick < TICK {
            std::thread::sleep(TICK - elapsed_tick);
        }
        ticker = Instant::now();
    }

    // The final status, so the sampling loop's last row is not a second old.
    counters = count(&slots);
    write_status(&status, started, options.sessions, &counters, &slots)?;
    let _ = writeln!(
        events,
        "{} stop connected={} failed={} output_bytes={} resizes={} reconnects={} failures={}",
        elapsed(started),
        counters.connected,
        counters.failed,
        counters.output_bytes,
        counters.resizes,
        counters.reconnects,
        counters.failures
    );

    // A clean shutdown: every session dropped, then the fixture. Nothing is
    // left running, and the process exits by itself.
    drop(slots);
    drop(fixture);
    println!(
        "soak: stopped after {} s — connected={} failed={} output_bytes={} resizes={} reconnects={} failures={}",
        started.elapsed().as_secs(),
        counters.connected,
        counters.failed,
        counters.output_bytes,
        counters.resizes,
        counters.reconnects,
        counters.failures
    );
    Ok(())
}

/// Opens one product session to the fixture, over the product's own path.
///
/// The alias is resolved through the fixture's `ssh/config` by the same
/// `resolve_alias` the CLI's `show` uses; the host key is checked by the
/// product's `KnownHostsVerifier` against the fixture's `known_hosts`; and the
/// connection is `emuterra_core::connect`, the call the window's connect makes.
/// There is no shortcut here that a person's session would not take.
fn connect_once(fixture: &Fixture) -> Result<emuterra_ui::session::Session, String> {
    let resolved = emuterra_core::resolve_alias(FIXTURE_ALIAS, &fixture.session_config);
    let verifier = Arc::new(emuterra_core::host_key::KnownHostsVerifier::new(
        &resolved,
        true,
        Arc::new(emuterra_core::host_key::NoDecider),
    ));
    let channel = emuterra_core::connect(
        &resolved,
        emuterra_core::WindowSize::default(),
        Box::new(NoPassword),
        verifier,
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    emuterra_ui::session::Session::from_ssh(channel, 80, 24).map_err(|e| e.to_string())
}

/// The fixture accepts a key and asks no question, so a password is never
/// needed. A source that cancelled is the closed answer, not a hang.
struct NoPassword;

impl emuterra_sshcore::PasswordSource for NoPassword {
    fn request(
        &mut self,
        _request: emuterra_sshcore::PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, emuterra_sshcore::PasswordResponse<'_>> {
        Box::pin(async move { emuterra_sshcore::PasswordResponse::Cancelled })
    }
}

/// The counters as the slots stand right now.
fn count(slots: &[Slot]) -> Counters {
    let mut counters = Counters::default();
    for slot in slots {
        if slot.live.is_some() {
            counters.connected += 1;
        }
        counters.output_bytes += slot.written;
        counters.resizes += slot.resizes;
        counters.reconnects += slot.reconnects;
        counters.failures += slot.failures;
        if slot.live.is_none() && slot.last_error.is_some() {
            counters.failed += 1;
        }
    }
    counters
}

/// Rewrites `status.json` atomically: a sampler that read a half-written file
/// would record a sample that never existed.
fn write_status(
    path: &Path,
    started: Instant,
    sessions: usize,
    counters: &Counters,
    slots: &[Slot],
) -> Result<(), String> {
    let last_error = slots
        .iter()
        .find_map(|slot| slot.last_error.as_deref())
        .unwrap_or("");
    let text = format!(
        "{{\"pid\":{},\"elapsed_s\":{},\"sessions\":{},\"connected\":{},\"failed\":{},\
         \"output_bytes\":{},\"resizes\":{},\"reconnects\":{},\"failures\":{},\"last_error\":{}}}\n",
        std::process::id(),
        started.elapsed().as_secs(),
        sessions,
        counters.connected,
        counters.failed,
        counters.output_bytes,
        counters.resizes,
        counters.reconnects,
        counters.failures,
        json_string(last_error)
    );
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text).map_err(|e| format!("{}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// A JSON string literal for the one free-text field. The error messages come
/// from this program and the fixture, and a quote in one must not make the
/// file unreadable.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Seconds since the run started, as the events log spells it.
fn elapsed(started: Instant) -> String {
    format!("+{}s", started.elapsed().as_secs())
}
