//! Dropping a `PtyPair` **ends the child** — and its process group.
//!
//! ## The defect
//!
//! `PtyPair` had no `Drop`. Every pair that went out of scope left its child running,
//! which cost three separate things, all measured rather than argued:
//!
//! 1. **In the application**: closing a tab left the shell alive. By the time a user
//!    quit, every session they had ever opened was still running with its pty.
//! 2. **In the test suite**: every test that opened a shell leaked one, and the
//!    `emuterra-ui` test binaries then **hung at exit**. Six of them were still alive
//!    hours later, one for **a day and three hours**, each with four `sh` children.
//! 3. **`/dev/pts` ran out**, and `parallel_ptys_do_not_leak_fdescs` — a test about
//!    leaks, in a different crate — began failing with `No space left on device`.
//!
//! ## What is checked
//!
//! The child is gone, **and so is the process group**: a shell's background jobs share
//! its group, so killing only the shell leaves them running. That is the same defect one
//! level down and an earlier version of the second test did not look for it.

#![cfg(target_os = "linux")]

//! ## Why this file is **Linux-only**
//!
//! It decides whether a pid is still running by reading the state letter out of
//! `/proc/<pid>/stat`, and `/proc` is a Linux thing. Two things follow, and both
//! were found by **building** this crate for `x86_64-pc-windows-msvc`, after years
//! of "no CI run has ever happened":
//!
//! * `cargo xwin build -p emuterra-ptyx --tests` **failed to compile** —
//!   `cannot find function 'state_of' in this scope`, twice — because `state_of`
//!   is `#[cfg(target_os = "linux")]` and the tests below use it unguarded. This
//!   is the whole cost of a workflow file nobody ever ran: a file that has never
//!   compiled.
//! * The `#[cfg(not(target_os = "linux"))]` fallback `alive()` returns **`true`**,
//!   unconditionally. So even after the name error is fixed this file would
//!   **fail everywhere but Linux** — every child "still alive".
//!
//! The Windows equivalent exists and is the right shape for Windows: a Job Object
//! with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` takes the whole tree with it when the
//! last handle closes, which is a guarantee the OS makes rather than one this test
//! polls for — `tests/windows_conpty.rs::job_object_kills_descendants`.
//!
//! There is **no macOS equivalent here**, and a `cfg(unix)` gate would be the
//! wrong one: on macOS `/proc` does not exist, `alive()` would find no file, return
//! `false`, and the test would **pass without checking anything**. A vacuous pass
//! is worse than a missing test, because it looks like coverage.

use std::time::{Duration, Instant};

/// `bash -c <script>`, the way the other tests in this crate start a child.
fn bash(script: &str) -> emuterra_ptyx::PtyCommand {
    let mut cmd = emuterra_ptyx::PtyCommand::new("bash");
    cmd = cmd.arg("-c").arg(script);
    cmd.size(emuterra_ptyx::PtySize::new(80, 24))
}

/// Whether a pid is a process that is **still running**.
///
/// ## Why not `kill(pid, 0)`
///
/// Because it answers `true` for a **zombie**, and that is not what "still running"
/// means. An earlier version of the process-group test failed with
///
/// ```
/// the shell's background job 789867 is still alive: the signal went to the child alone
/// ```
///
/// and it was **wrong about the cause**. `unix::signal` uses `kill(-pgid, sig)`, so the
/// signal did reach the whole group and the `sleep` was killed; what happened next is
/// that nobody reaped it — its parent, the shell, was dead too, and this machine's pid 1
/// does not reap — so it sat in state `Z` and `kill(pid, 0)` kept saying yes.
///
/// A zombie holds a pid and an fd table entry and nothing else: no memory to speak of
/// and no way to run. What is being checked is "does this still consume something", and a
/// zombie does not.
///
/// The state is field 3 of `/proc/<pid>/stat`, read **after the closing parenthesis** on
/// purpose: field 2 is the executable name in parentheses and may itself contain spaces
/// or parentheses, so the state is the token after the **last** `)`.
#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false; // no such process
    };
    let Some(rest) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
        return false;
    };
    let state = rest.split_whitespace().next().unwrap_or("Z");
    // `R` running, `S` sleeping, `D` uninterruptible, `T` stopped, `t` tracing stop.
    // `Z`, `X` and `x` are not running.
    !matches!(state, "Z" | "X" | "x")
}

/// The process's state letter, for a failure message.
///
/// Reported because "the job is still alive" and "the job is a zombie" look identical
/// from the outside, and the difference decides whether the signal reached it.
#[cfg(target_os = "linux")]
fn state_of(pid: u32) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|s| s.rfind(')').map(|i| s[i + 1..].to_string()))
        .and_then(|r| r.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "gone".to_string())
}

// There is deliberately **no** non-Linux `alive()`. It existed and returned `true`
// for everything, which on Windows made every test below fail and on macOS would
// have made them pass without reading a process state. The file is gated to Linux
// at the top instead.

/// Waits up to `limit` for `pid` to disappear.
fn wait_gone(pid: u32, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    !alive(pid)
}

#[test]
fn dropping_the_pair_ends_the_child() {
    let pid = {
        let pair = emuterra_ptyx::spawn(&bash("sleep 30")).expect("spawn");
        pair.child.pid()
        // `pair` goes out of scope here, which is the whole test.
    };
    assert!(
        wait_gone(pid, Duration::from_secs(5)),
        "the child {pid} is still alive five seconds after the pair was dropped. \\
         Without `Drop` the shell outlives the session that started it, and the \\
         test binary never finishes because the harness waits for the process to exit."
    );
}

#[test]
fn dropping_the_pair_ends_the_whole_process_group() {
    // The shell backgrounds a job and then **waits**, so the group has two live members
    // when the pair is dropped. Killing only the shell would leave the background job
    // running — invisible to anything that looks at the child's own pid.
    let (shell_pid, job_pid) = {
        let mut pair = emuterra_ptyx::spawn(&bash("sleep 31 & echo $!; wait")).expect("spawn");
        pair.master.set_nonblocking(true).expect("nonblocking");

        // Read the background job's pid out of the shell's own output.
        let mut buf = [0u8; 256];
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut text = String::new();
        while Instant::now() < deadline && !text.contains('\n') {
            match pair.master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => text.push_str(&String::from_utf8_lossy(&buf[..n])),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(_) => break,
            }
        }
        let job: u32 = text
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| panic!("the shell never printed its background pid: {text:?}"));
        (pair.child.pid(), job)
    };

    assert!(
        wait_gone(shell_pid, Duration::from_secs(5)),
        "the shell {shell_pid} survived the drop"
    );
    assert!(
        wait_gone(job_pid, Duration::from_secs(5)),
        "the shell's background job {job_pid} is in state {} and still counted as \
         running: the signal went to the child alone instead of its process group, so \
         a shell's background jobs are exactly as leaked as the shell was.",
        state_of(job_pid)
    );
}

/// The child is **reaped**, not merely killed — and this is the one thing `Drop` does
/// that closing the master does not.
///
/// ## Why the other three tests could all fail to notice a missing `Drop`
///
/// They were run as mutations and **all three passed**, including the one that deletes
/// `impl Drop for PtyPair` outright:
///
/// ```text
/// no Drop at all                             ->  4 passed, 0 failed
/// SIGKILL only, no SIGHUP first               ->  4 passed, 0 failed
/// the child signalled instead of its group   ->  4 passed, 0 failed
/// ```
///
/// The reason is that **closing the master fd already sends `SIGHUP`** to the pty's
/// foreground process group — that is the kernel's behaviour, not this crate's — and
/// `master` is a field of `PtyPair`, so dropping the pair drops it. The shell dies
/// either way, and `kill(pid, 0)` says it is gone either way.
///
/// What is left over is the **zombie**: a killed child that nobody waited for stays in
/// the process table as state `Z` forever, still holding a pid and an fd table entry.
/// `alive()` counts a zombie as *not* running, which is right for "does this consume
/// anything" and wrong for "was this cleaned up".
///
/// So this test asks the question the others could not: does `/proc/<pid>` still exist?
#[test]
fn dropping_the_pair_reaps_the_child_rather_than_leaving_a_zombie() {
    let pid = {
        let pair = emuterra_ptyx::spawn(&bash("sleep 30")).expect("spawn");
        pair.child.pid()
    };

    // `/proc/<pid>` exists for a **zombie**: the entry stays until the parent waits.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut still_in_proc = true;
    while Instant::now() < deadline && still_in_proc {
        still_in_proc = std::path::Path::new(&format!("/proc/{pid}")).exists();
        if still_in_proc {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(
        !still_in_proc,
        "pid {pid} is still in the process table in state {} five seconds after the pair \\
         was dropped. A killed child that is not waited for is a zombie: it holds a pid \\
         and an fd table entry for the life of the parent, and a long session opens one \\
         per tab.",
        state_of(pid)
    );
}

/// A **child that already exited** is not made into a zombie by the drop.
///
/// The reap runs after the kill; if the child was already reaped by the caller,
/// `try_wait` answers "no such child" and the loop gives up. This checks the other
/// order: the child exits on its own and the pair is dropped afterwards.
#[test]
fn dropping_a_pair_whose_child_already_exited_is_quiet() {
    let mut pair = emuterra_ptyx::spawn(&bash("exit 0")).expect("spawn");
    let pid = pair.child.pid();
    // Let it finish before the pair is dropped.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut done = false;
    while Instant::now() < deadline && !done {
        done = pair.child.try_wait().expect("try_wait").is_some();
        if !done {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(done, "the child never exited, so the setup is wrong");
    drop(pair);
    assert!(!alive(pid), "an exited-and-reaped child came back");
}
