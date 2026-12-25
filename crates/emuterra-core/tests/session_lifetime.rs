//! **A session's runtime ends with the session** — the leak the 24-hour soak found.
//!
//! ## What was wrong
//!
//! `emuterra_core::connect` opens the connection on a tokio runtime of its own
//! thread and hands the `SyncSession` to the caller. The thread used to park
//! for ever (`std::future::pending`), because the runtime is what services
//! `russh` and it must outlive the call. It outlived the **session**, too: the
//! soak measured **33 threads and 4 descriptors per connect**, never given
//! back — tokio's multi-thread runtime has one worker per core — and **363
//! threads and 46 descriptors after eleven reconnects of one session**. A
//! window that opened and closed twenty tabs leaked all of it.
//!
//! The fix is [`emuterra_sshcore::sync_session::SyncSession::signal_when_dropped`]:
//! the session tells the thread when it is dropped, and the thread ends.
//!
//! ## The instrument
//!
//! The operating system's own counts — `/proc/self/task` and `/proc/self/fd` —
//! and not a counter this program keeps. **Linux only**: on another platform
//! the test says it skipped rather than passing vacuously.
//!
//! The test has a **control**: it asserts that the thread count went **up**
//! after a connect, before it asserts that it comes back down. A test that
//! only checks the "down" half would pass in a build where the runtime was
//! never started at all.
//!
//! No real host: the server is the in-process `russh` fixture on `127.0.0.1`,
//! and the alias is `fixture`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::WindowSize;
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, ServerOptions};
use emuterra_sshcore::NoPassword;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias `write_fixture` gives the loopback server.
const ALIAS: &str = "fixture";

/// The user the fixture accepts.
const USER: &str = "tester";

/// The greeting the server sends when the shell is requested.
const GREETING: &str = "the session-lifetime fixture is up\r\n";

/// How many times a session is opened and dropped.
const CYCLES: usize = 5;

/// How long the counts may take to come back — a thread's exit is asynchronous.
const SETTLE: Duration = Duration::from_secs(10);

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-session-lifetime-{tag}-{}-{:?}",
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

/// How many threads this process has, from `/proc/self/task`.
#[cfg(target_os = "linux")]
fn thread_count() -> usize {
    std::fs::read_dir("/proc/self/task")
        .map(|entries| entries.count())
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn thread_count() -> usize {
    0
}

/// How many descriptors this process has open, from `/proc/self/fd`.
#[cfg(target_os = "linux")]
fn fd_count() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .map(|entries| entries.count())
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn fd_count() -> usize {
    0
}

/// Waits until both counts are back within `margin` of the baseline, or fails
/// with the numbers it saw.
fn settle(baseline_threads: usize, baseline_fds: usize, margin: usize) -> (usize, usize) {
    let deadline = Instant::now() + SETTLE;
    loop {
        let threads = thread_count();
        let fds = fd_count();
        if threads <= baseline_threads + margin && fds <= baseline_fds + margin {
            return (threads, fds);
        }
        if Instant::now() >= deadline {
            return (threads, fds);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Opens one session to the fixture through the product's connect.
fn connect(dir: &TempDir) -> emuterra_core::SyncSession {
    let config = dir.0.join("session.config");
    let resolved = emuterra_core::resolve_alias(ALIAS, &config);
    let verifier = Arc::new(KnownHostsVerifier::new(
        &resolved,
        true,
        Arc::new(NoDecider),
    ));
    emuterra_core::connect(
        &resolved,
        WindowSize::default(),
        Box::new(NoPassword),
        verifier,
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .expect("the session to the fixture")
}

#[test]
fn dropping_a_session_gives_its_runtime_back() {
    if !cfg!(target_os = "linux") {
        eprintln!("skipped: the thread and descriptor counts are read from /proc");
        return;
    }

    let dir = TempDir::new("drop");
    let runtime = Runtime::new().expect("a runtime for the fixture");
    let listener = runtime
        .block_on(async { TcpListener::bind(("127.0.0.1", 0)).await })
        .expect("a listener on the loopback");
    let port = listener.local_addr().expect("the address").port();

    let host = ed25519_key();
    let client = ed25519_key();
    write_fixture(&dir.0, port, USER, &host, &client).expect("the fixture's files");
    let _server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host,
            authorized_keys: vec![client.public_key().clone()],
            greeting: Some(GREETING.to_string()),
            ..Default::default()
        },
        listener,
    ));

    // The baseline is taken **after** the fixture is up: the server's own
    // runtime is part of the process and is not what this test is about.
    let baseline_threads = thread_count();
    let baseline_fds = fd_count();

    for cycle in 0..CYCLES {
        let session = connect(&dir);
        // The control: the runtime of the session is in the process while the
        // session is. Without this, a connect that never started a runtime
        // would make the assertion below pass for the wrong reason.
        let during_threads = thread_count();
        assert!(
            during_threads > baseline_threads,
            "cycle {cycle}: the session's runtime is not in the process \
             ({during_threads} threads, baseline {baseline_threads}), so this test proves nothing"
        );
        drop(session);

        let (threads, fds) = settle(baseline_threads, baseline_fds, 2);
        assert!(
            threads <= baseline_threads + 2,
            "cycle {cycle}: {} threads are still in the process after the session was \
             dropped, baseline {baseline_threads} — the runtime of a finished session is \
             still parked (the leak the soak found)",
            threads
        );
        assert!(
            fds <= baseline_fds + 2,
            "cycle {cycle}: {} descriptors are still open after the session was dropped, \
             baseline {baseline_fds} — the runtime of a finished session is still parked",
            fds
        );
    }
}
