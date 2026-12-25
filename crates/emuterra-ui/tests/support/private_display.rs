//! A private `Xvfb` for a test that opens a **real X11 window**.
//!
//! ## Why the tests bring their own display
//!
//! Two reasons, both measured on this machine:
//!
//! * `ui.display_backend = x11` now really forces X11 (it used to set
//!   `WINIT_UNIX_BACKEND`, which winit removed in 0.29), so a test that asks
//!   for X11 gets X11 even when `WAYLAND_DISPLAY` is set;
//! * the person's own display has a **window manager**, which is entitled to
//!   place a new window where it likes, and WSLg's X server is the one the
//!   repository's own notes call unstable for repeated windows (winit#4306).
//!   Two window tests in a row on `:0` failed here with
//!   `X11Error { error_kind: Drawable, … GetGeometry }`; the same tests on an
//!   `Xvfb` with no window manager pass every time.
//!
//! So the display is this test's own, started on a free number and killed when
//! the guard drops. `DISPLAY` is set for the test and put back afterwards: the
//! variable is process-wide, and the test binary is one process.
//!
//! ## The lock
//!
//! `setenv`/`getenv` are not thread-safe — the reason Rust 2024 made
//! `set_var` unsafe — and a test binary runs its tests on several threads. So
//! **one** lock (`TestEnv`) serialises every environment mutation in a binary,
//! and the private display's guard owns it for the guard's **whole lifetime**:
//! while the display exists no other private display can start, and `DISPLAY`
//! names **this** server for the whole test.
//!
//! The residual race against an **unrelated** thread's `getenv` (the `tempfile`
//! crate reading `TMPDIR`, say) remains — no lock this file can take will stop
//! a library that does not know about it. That is the platform's, and the
//! report says so rather than hiding it.
//!
//! Include it with:
//!
//! ```ignore
//! #[path = "support/private_display.rs"]
//! mod private_display;
//! ```
//!
//! and hold the guard for as long as the window lives:
//!
//! ```ignore
//! let mut display = private_display::PrivateDisplay::start().expect("Xvfb");
//! display.set_env("XDG_DATA_HOME", data.path());
//! ```

// Each test binary includes this module and uses part of it: the geometry
// test needs `set_env`, the other four only start the server. A shared test
// helper is compiled once per binary, so the unused half is expected.
#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The one lock for every process-wide environment mutation in this binary.
static ENV_LOCK: Mutex<()> = Mutex::new(());

/// The environment of a test, with the values it changed and their old values.
struct TestEnv {
    /// Held from the first mutation to the drop: this is the lock.
    _lock: MutexGuard<'static, ()>,
    /// `(name, old value)`, in the order the names were first set.
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl TestEnv {
    fn lock() -> Self {
        TestEnv {
            _lock: ENV_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            saved: Vec::new(),
        }
    }

    fn set(&mut self, name: &'static str, value: impl AsRef<OsStr>) {
        if !self.saved.iter().any(|(saved, _)| *saved == name) {
            self.saved.push((name, std::env::var_os(name)));
        }
        std::env::set_var(name, value);
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        for (name, was) in self.saved.drain(..).rev() {
            match was {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
}

/// An `Xvfb` server owned by one test, and the environment it names.
pub struct PrivateDisplay {
    /// `None` on Windows, where a window is created directly and no server
    /// is needed.
    child: Option<Child>,
    /// Held for the **whole** life of the server, so `DISPLAY` names this
    /// server for the whole test and no two private displays overlap.
    env: TestEnv,
}

impl PrivateDisplay {
    /// Starts a server and lets **`Xvfb` choose** the display.
    ///
    /// `-displayfd 1` makes `Xvfb` pick a free display number and write it to
    /// the descriptor we hand it (its piped stdout). The number is then
    /// **ours by construction**: no other process can take it between a guess
    /// and a spawn, which is the race a "pick the first free socket" loop has
    /// (another server can win the number between `exists()` and the spawn,
    /// and its socket is then mistaken for ours).
    ///
    /// `None` when `Xvfb` is not installed, exits before reporting, or never
    /// creates the socket: the caller turns that into a sentence naming the
    /// package, because a test that needs a display without a window manager
    /// cannot quietly use the person's own.
    pub fn start() -> Option<Self> {
        // Windows has no X server to start and no window manager to dodge: the
        // test opens its window on the real desktop, so the guard owns only
        // the environment lock.
        #[cfg(windows)]
        {
            let env = TestEnv::lock();
            Some(PrivateDisplay { child: None, env })
        }
        #[cfg(not(windows))]
        {
            let (child, number) = start_with_displayfd().or_else(start_abstract_only)?;
            let mut env = TestEnv::lock();
            env.set("DISPLAY", format!(":{number}"));
            Some(PrivateDisplay {
                child: Some(child),
                env,
            })
        }
    }

    /// Sets an environment variable for the test this display belongs to.
    ///
    /// The mutation happens under the lock the guard holds, and the old value
    /// is put back when the guard drops — the same lifetime as `DISPLAY`.
    pub fn set_env(&mut self, name: &'static str, value: impl AsRef<OsStr>) {
        self.env.set(name, value);
    }
}

/// The normal start: `Xvfb` picks the number and a socket file appears.
#[cfg_attr(windows, allow(dead_code))]
fn start_with_displayfd() -> Option<(Child, u32)> {
    let mut child = Command::new("Xvfb")
        .args([
            "-displayfd",
            "1",
            "-screen",
            "0",
            "1280x800x24",
            "-nolisten",
            "tcp",
            "-ac",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // The line is read in a thread: an `Xvfb` that fails before writing
    // would leave a blocking `read_line` on the main thread for ever, and
    // the timeout below is the bound.
    let stdout = child.stdout.take().expect("Xvfb's stdout is piped");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = sender.send(line);
    });
    let number: Option<u32> = receiver
        .recv_timeout(Duration::from_secs(5))
        .ok()
        .and_then(|line| line.trim().parse().ok());
    let Some(number) = number else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let socket = PathBuf::from(format!("/tmp/.X11-unix/X{number}"));
    if wait_until_up(&mut child, || socket.exists()) {
        Some((child, number))
    } else {
        let _ = child.kill();
        let _ = child.wait();
        None
    }
}

/// The fallback for a host whose `/tmp/.X11-unix` cannot be written (WSLg: a
/// read-only tmpfs holding WSLg's own `X0`). `-nolisten unix` leaves only the
/// **abstract** socket, and `-displayfd` would then choose display **0**.
/// Numbers 0-9 are never used. `Xvfb` itself refuses a number whose abstract
/// socket is taken, and the next one is tried.
fn start_abstract_only() -> Option<(Child, u32)> {
    for number in 90..130u32 {
        if Path::new(&format!("/tmp/.X11-unix/X{number}")).exists() || abstract_socket_taken(number)
        {
            continue;
        }
        let mut child = Command::new("Xvfb")
            .arg(format!(":{number}"))
            .args([
                "-screen",
                "0",
                "1280x800x24",
                "-nolisten",
                "tcp",
                "-nolisten",
                "unix",
                "-ac",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        if wait_until_up(&mut child, || abstract_socket_taken(number)) {
            return Some((child, number));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    None
}

/// Whether an abstract unix socket `@/tmp/.X11-unix/X<number>` is listening.
fn abstract_socket_taken(number: u32) -> bool {
    let name = format!("@/tmp/.X11-unix/X{number}");
    std::fs::read_to_string("/proc/net/unix")
        .map(|table| {
            table
                .lines()
                .any(|line| line.split_whitespace().last() == Some(name.as_str()))
        })
        .unwrap_or(false)
}

/// Polls `up` for five seconds; false when the server exits first.
fn wait_until_up(child: &mut Child, up: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(None) => {}
            _ => return false,
        }
        if up() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

impl Drop for PrivateDisplay {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // `self.env` drops after this body and restores the variables.
    }
}
