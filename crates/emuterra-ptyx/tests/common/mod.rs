//! Shared helpers for the pty tests, on both platforms: reading from the master
//! with a deadline.
//!
//! Without a deadline a test would hang forever when an assertion does not hold.
//! That is not a style question but an operational one: `cargo test` without
//! `--nocapture` shows "test was interrupted after 60 s" and does not say which
//! assertion failed.
//!
//! ## Why this file is not `#![cfg(unix)]` any more
//!
//! It was, and the Windows test therefore carried its **own copy** of
//! `read_until` — which treated `WouldBlock` (meaning "nothing yet") as a reason
//! to stop waiting, so every scenario test failed in 0.02 s the first time the
//! Windows binary was actually run. A helper that has to exist twice will be
//! wrong in one copy; only the Unix-specific items are gated now.

// Each test binary compiles this module separately and uses a different subset
// of it: `unix_job_control.rs` uses the bash helpers, `windows_conpty.rs` uses
// `read_until` and `wait_until` but not `write_all`. Without this the Windows
// build warns about four items that its sibling uses.
#![allow(
    dead_code,
    reason = "each test binary compiles this module separately and uses a different subset of it"
)]

use std::time::{Duration, Instant};

/// An absolute path, not `$SHELL`: the test must not depend on the user
/// configuration.
#[cfg(unix)]
pub const BASH: &str = "/bin/bash";

/// Puts the master fd in non-blocking mode and returns it.
///
/// Without this `Pty::read` blocks, so the loop with a deadline below never
/// reaches the deadline check — "wait 10 s" would really mean "wait forever".
/// That was the cause of the whole test package hanging in an earlier version of
/// this file.
///
/// It returns the fdesc so the test can use it in `ioctl` checks; non-blocking
/// mode does not change the behaviour of `read` except that it returns
/// `WouldBlock` instead of blocking.
#[cfg(unix)]
pub fn set_nonblocking(master: &dyn emuterra_ptyx::Pty) -> i32 {
    let fd = master.master_fd().expect("master_fd on Unix");
    // SAFETY: `fd` is the open master fdesc; `F_GETFL` only reads the flags.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    assert!(
        flags != -1,
        "F_GETFL: {:?}",
        std::io::Error::last_os_error()
    );
    // SAFETY: `flags` is the value just read from the same fdesc; `O_NONBLOCK`
    // is a valid combination with the `O_RDWR` that `posix_openpt` already set.
    let rc = unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) };
    assert!(rc != -1, "F_SETFL: {:?}", std::io::Error::last_os_error());
    fd
}

#[cfg(unix)]
pub fn bash(script: &str) -> emuterra_ptyx::PtyCommand {
    emuterra_ptyx::PtyCommand::new(BASH)
        .arg("-c")
        .arg(script)
        .size(emuterra_ptyx::PtySize::new(80, 24))
}

#[cfg(unix)]
pub fn bash_sized(script: &str, cols: u16, rows: u16) -> emuterra_ptyx::PtyCommand {
    emuterra_ptyx::PtyCommand::new(BASH)
        .arg("-c")
        .arg(script)
        .size(emuterra_ptyx::PtySize::new(cols, rows))
}

/// Shared read with a deadline. Finishes when all the wanted markers appear, when
/// the deadline expires, or on EOF.
fn read_markers(master: &mut dyn emuterra_ptyx::Pty, needles: &[&str], within: Duration) -> String {
    let deadline = Instant::now() + within;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&buf).into_owned();
        if needles.iter().all(|n| text.contains(n)) {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        match master.read(&mut chunk) {
            Ok(0) => break, // EOF
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                answer_queries(master, &buf);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// Stands in for a terminal and answers the queries a shell asks.
///
/// ## Why a pty test has to do this
///
/// `cmd.exe` and `powershell` both ask `CSI 6 n` — "where is the cursor?" — while
/// starting, and **wait for the answer** before they run anything. A test that
/// drives the transport directly has no emulator above it, so the answer has to
/// come from here or the child simply stalls: on real Windows the scenario tests
/// failed with `cmd.exe did not print READY: "\u{1b}[6n"`, the unanswered question
/// being the only thing the child had ever written.
///
/// This is not the emulator's real implementation and does not pretend to be. The
/// production one is `emuterra-ui`'s `Session::pump`, which writes back the
/// replies the parser collects (`CSI 5 n` and `CSI 6 n`) and has its own test
/// (`a_cursor_position_query_is_answered`). Answering `1;1` is enough here because
/// these tests assert that the **transport** carries both directions.
fn answer_queries(master: &mut dyn emuterra_ptyx::Pty, seen: &[u8]) {
    // Cursor position request → `CSI row ; col R`, 1-based as VT requires.
    if contains(seen, b"\x1b[6n") {
        let _ = master.write(b"\x1b[1;1R");
    }
    // Terminal status request → "I am fine": `CSI 0 n`.
    if contains(seen, b"\x1b[5n") {
        let _ = master.write(b"\x1b[0n");
    }
}

/// Whether `haystack` contains `needle`.
///
/// Written out rather than pulled from a crate: a test helper that needs a
/// dependency is a dependency the project now has to audit and update, and this
/// is four lines.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Reads until `needle` appears.
pub fn read_until(master: &mut dyn emuterra_ptyx::Pty, needle: &str, within: Duration) -> String {
    read_markers(master, &[needle], within)
}

/// Reads until **all** the wanted markers appear.
///
/// The variant that stops at the first marker gives a test that sometimes passes
/// because of the order of the output, not because of the property it claims.
pub fn read_until_all(
    master: &mut dyn emuterra_ptyx::Pty,
    needles: &[&str],
    within: Duration,
) -> String {
    read_markers(master, needles, within)
}

/// `std::io::Write` is not implemented for `dyn Pty`, so we write through
/// `Pty::write` with an explicit loop — without the progress check the loop would
/// be infinite if `write` returned 0.
pub fn write_all(master: &mut dyn emuterra_ptyx::Pty, bytes: &[u8]) {
    let mut off = 0;
    while off < bytes.len() {
        let n = master
            .write(&bytes[off..])
            .expect("write to master; the master is closed or the pty is not writable");
        assert!(
            n > 0,
            "write returned 0 before the end of the buffer (off={off})"
        );
        off += n;
    }
}

/// `0x03` through the master: the kernel generates SIGINT to the process group
/// that is in the foreground on the slave terminal. There is no `kill` call —
/// this is the path Ctrl+C actually travels.
pub const ETX: &[u8] = b"\x03";

/// Blocks until `pred` becomes true or the deadline expires.
pub fn wait_until(mut pred: impl FnMut() -> bool, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    pred()
}

/// Waits for the child to exit after ETX, pressing **again** if the first press
/// went unanswered — and returns `None` at the deadline instead of blocking.
///
/// ## Why it is here and not in the Windows file
///
/// `windows_conpty.rs` had this logic **inline in one test** and missing from the
/// other. The test with the inline copy hung the whole binary on a real Windows
/// machine; the one without it hung again, in a twelve-test run where every other
/// test passed and this one passed alone in 0.07 s. The file's own header already
/// says "a helper that has to exist twice will be wrong in one copy" — so the shape
/// belongs here, once.
///
/// ## Why the second press
///
/// Measured on a real Windows machine: the pseudoconsole swallows an interrupt that
/// arrives while the child is still starting — **2 losses in 8** with no delay, **0
/// in 8** at 100 ms. `cmd.exe` echoes "READY" and only then starts the process to
/// interrupt, so "READY" proves nothing about whether there is something there to
/// interrupt yet.
///
/// A second press cannot hide a regression: if ETX never reached the pseudoconsole
/// neither press arrives and the deadline fails the test anyway. Asserting that one
/// press is enough would make the test flaky rather than strict.
///
/// ## Why `None` rather than a hang
///
/// `WindowsChild::wait` blocks with no timeout, and a test that blocks forever is
/// worse than one that fails: the suite hangs instead of reporting, and whoever
/// runs it learns nothing about which assertion was reached last. `None` at the
/// deadline is a **named** failure.
pub fn exit_after_etx(
    pair: &mut emuterra_ptyx::PtyPair,
    first_press_at: Instant,
    press_again_after: Duration,
    deadline_in: Duration,
) -> Option<emuterra_ptyx::ExitStatus> {
    let deadline = Instant::now() + deadline_in;
    let mut presses = 1;
    while Instant::now() < deadline {
        match pair.child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if presses == 1 && first_press_at.elapsed() >= press_again_after {
                    presses = 2;
                    write_all(&mut *pair.master, ETX);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("try_wait failed after Ctrl+C: {e}"),
        }
    }
    let _ = presses;
    None
}
