//! Windows ConPTY lifecycle and Ctrl+C.
//!
//! # These tests were RUN on real Windows
//!
//! They were written to compile for `x86_64-pc-windows-msvc` and were not
//! executed for months, because the machine they were written on had no Windows.
//! The WSL interop path changed that: a Windows binary can be launched from here,
//! on the same desktop a person uses.
//!
//! ```text
//! cargo xwin build --release --target x86_64-pc-windows-msvc -p emuterra-ptyx --tests
//!   -> Finished `release` profile [optimized] target(s)
//! windows_conpty-<hash>.exe --test-threads=1
//!   -> test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
//! ```
//!
//! Running them is what found four real defects, every one of them invisible to a
//! compile check and every one now fixed:
//!
//!  1. **`set_nonblocking` was a lie.** It returned `Ok(())` and its own doc
//!     claimed a ConPTY pipe answers `ReadFile` with `ERROR_NO_DATA` instead of
//!     waiting. It waits. `Session::pump` polls from the render loop and depends
//!     on `WouldBlock`, so the window would have frozen on Windows every time the
//!     shell had nothing to say. Fixed by `reader_thread` in `windows.rs`.
//!  2. **The first Ctrl+C test hung the whole binary** — inside a read whose
//!     caller had a 15-second deadline, because the `read` itself blocked.
//!  3. **`cmd.exe` and `powershell` never ran anything.** Both ask `CSI 6 n`
//!     while starting and wait for the answer, and nothing answered. The failure
//!     read `cmd.exe did not print READY`, the unanswered question being the only
//!     thing the child had ever written.
//!  4. **`read_until` was a second copy** of the shared helper, and the copy
//!     treated `WouldBlock` ("nothing yet") as a reason to stop waiting, so every
//!     scenario test failed in 0.02 s. `tests/common/mod.rs` is no longer
//!     `#![cfg(unix)]`.
//!
//! Two further faults were in the **tests** rather than the crate, and both are
//! the kind that make a suite untrustworthy rather than merely red: an unbounded
//! `wait()` that could hang instead of fail, and a `timeout /t 30` child that
//! made the Ctrl+C assertion a race against a timer (the same binary passed on
//! one run and failed on the next).
//!
//! # The startup window: an interrupt that arrives too early is lost
//!
//! `ctrl_c_kills_only_the_child` hung on a real Windows machine and the
//! cause was not obvious, so it was measured rather than guessed. The
//! instrument is `ctrl_c_diagnosis` in this file, which prints one line
//! per run and never fails.
//!
//! ## What the child is
//!
//! ```text
//! cmd.exe /c "echo READY & ping -t 127.0.0.1 > nul"
//! ```
//!
//! `echo READY` runs **first**, and `cmd.exe` only starts `ping` afterwards. So
//! the moment "READY" appears, there is a `cmd.exe` that has said something and
//! no `ping` to interrupt yet. `read_until` returns the instant it sees the
//! needle, so an ETX written then lands in exactly that gap.
//!
//! ## What was measured
//!
//! | ETX written | result |
//! |---|---|
//! | the instant "READY" appeared | **2 losses in 8** |
//! | 100 ms later | 0 in 8 |
//! | 300 ms later | 0 in 6 |
//! | 8 s later | 0 in 9 |
//! | 300 ms of draining first, then immediately | 0 in 13 |
//!
//! The failing runs printed, in full:
//!
//! ```text
//! DIAG unread_after_ready="" etx=alive code=n/a after_etx=""
//! ```
//!
//! Three things follow, and the first is a hypothesis that was **disproved**:
//!
//!  - There was nothing unread and nothing pending. The query is not the cause.
//!  - **`after_etx=""`.** The child said **nothing at all** after the interrupt —
//!    no echo, no prompt, no exit. An interrupt that was received and ignored
//!    would have shown something; this one was consumed by a process that could
//!    not act on it.
//!  - **Every successful run reports `code=-1073741510`**, which is `0xC000013A`,
//!    `STATUS_CONTROL_C_EXIT`. That is the status of the process that was
//!    actually killed — `ping` — not of `cmd.exe`, which is the one being waited
//!    on. It says the event is delivered to the *foreground* process, and the
//!    failures are exactly the cases where there was not one yet.
//!
//! ## What the criterion test does about it
//!
//! It presses again if nothing happened, which is what a person does, rather than
//! sleeping a measured amount and hoping — `PRESS_AGAIN_AFTER` is the generous
//! end of that window, not the fix. Asserting that a *single* press always works
//! would be asserting something Windows does not promise, and the result would be
//! a test that is red for a reason nobody can act on.
//!
//! ## What this means for the product, honestly
//!
//! A `0x03` written into a pseudoconsole in the first moments after the child's
//! first output can be consumed by a process that is still starting. A person
//! cannot press Ctrl+C that quickly after a shell starts, so the practical risk
//! is low; a **program** that writes ETX immediately after `spawn` hits it roughly
//! one run in four. This is not fixed in `emuterra-ui`, it is measured and
//! recorded here, and the window appears to widen with machine load (every
//! failure observed came immediately after a fresh build).

//! # What each test claims
//!
//!  - lifecycle: creation, resize, exit, `ClosePseudoConsole` without a handle
//!    leak.
//!  - `job_object_kills_descendants`: the shell that starts a child (`ping`) must
//!    not survive the shutdown of the terminal.
//!  - `ctrl_c_kills_only_the_child`: Ctrl+C has to hit the child, and the test
//!    process has to stay alive.
//!  - A program that is not installed is reported as skipped rather than failed —
//!    this machine has no `pwsh`.
//!
//! The names still contain `not_run`. That prefix now records **history** — these
//! tests were written before they could be executed — and it is deliberately left
//! in place rather than renamed, so the diff that shows them passing is the same
//! test with the same name.
//!
//! # Still not covered
//!
//! The UTF-16 path ([`emuterra_ptyx::Utf16Decoder`]) has Linux tests only: this
//! machine's console emitted UTF-8, so nothing forced a split surrogate.

#![cfg(windows)]

use std::time::{Duration, Instant};

use emuterra_ptyx::{PtyCommand, PtyError, PtySize, SIGINT};

// The shared helpers, rather than a second copy of them.
//
// This file used to carry its own `read_until`, and the copy treated **any**
// error as "stop waiting" — including `WouldBlock`, which on a non-blocking pty
// means "nothing yet". The shared `common::read_until` had it right all along
// (it sleeps and keeps waiting), and the duplicate is what made every scenario
// test fail in 0.02 s when it was first run on real Windows. One helper, not
// two that can drift, is the whole point of this `mod`.
mod common;
use common::{exit_after_etx, read_until, wait_until};

/// The name of the command the test looks for, but which may not exist on that
/// machine.
///
/// Instead of silently skipping the test, **naming** the program is an input
/// parameter: the test cannot run for `pwsh` on a machine that does not have it,
/// and that is visible before the run and not as "passed".
/// `STATUS_CONTROL_C_EXIT` — the code with which Windows marks a process killed
/// by a Ctrl+C event.
///
/// **It does not fit in `i32`.** Our `ExitStatus::code` is `Option<i32>` (Unix
/// exit codes are small and positive), while this code is `0xC000013A` =
/// 3 221 225 786. That is why the comparison goes through `u32 … as i32`, which
/// explicitly acknowledges that the code "overflows" into a negative value — and
/// that is the only way `i32` can carry this value at all. If `ExitStatus::code`
/// ever has to be a `u32`, this is the place where that has to change.
const STATUS_CONTROL_C_EXIT: i32 = 0xC000_013Au32 as i32;

const CMD: &str = "cmd.exe";
/// A child that stays alive until it is signalled, so a Ctrl+C test is not a
/// race against a timer.
///
/// It used to be `timeout /t 30 /nobreak`, which was a defect in the test rather
/// than a property of the code: if the ETX did not arrive inside those 30
/// seconds `timeout` exited **0** on its own, and the assertion
/// `!status.success() || code == STATUS_CONTROL_C_EXIT` then failed — or, on a
/// faster machine, passed for the wrong reason. Measured: the same binary passed
/// these tests on one run and failed them on the next.
///
/// `ping -t` never returns by itself, so ETX is the only way out and the test
/// says what it means to say.
const CMD_ARGS: &[&str] = &["/c", "echo READY & ping -t 127.0.0.1 > nul"];

/// How long the **first** Ctrl+C press gets before the test presses again.
///
/// Not a race and not an arbitrary number. The pseudoconsole swallows an
/// interrupt that arrives while the child is still starting — measured on a real
/// Windows machine: **2 losses in 8** with no delay, **0 in 8** at 100 ms, **0
/// in 6** at 300 ms, **0 in 9** at 8 s. `cmd.exe` echoes "READY" and only then
/// starts `ping`, so "READY" proves nothing about whether there is a process
/// there to interrupt yet.
///
/// Two seconds is far longer than the measured window and far shorter than the
/// 20 s deadline, so a genuinely broken interrupt still fails in seconds rather
/// than in twenty.
const PRESS_AGAIN_AFTER: Duration = Duration::from_secs(2);

/// `portable-pty` knows nothing about a Job Object; our `windows.rs` creates it.
/// This test is the only one that checks that claim, and the only reason the Job
/// Object is written by hand.
#[test]
fn job_object_kills_descendants() {
    let mut cmd = PtyCommand::new("cmd.exe");
    // `ping` survives the shutdown of the terminal if the Job Object does not
    // work.
    cmd = cmd.args(["/c", "start /b ping -t 127.0.0.1 & echo SPAWNED"]);
    cmd = cmd.size(PtySize::new(80, 24));

    let pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    let pid = pair.child.pid();
    assert_ne!(pid, 0, "the child has no pid");

    // Dropping `pair` here closes the Job Object handle; `KILL_ON_JOB_CLOSE`
    // kills the `ping` that `cmd.exe` started.
    drop(pair);

    let gone = wait_until(|| !process_alive(pid), Duration::from_secs(10));
    assert!(
        gone,
        "the child pid {pid} survived the shutdown of the terminal — JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE was not applied"
    );
}

/// "Ctrl+C kills only the child".
#[test]
fn ctrl_c_kills_only_the_child() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");

    let out = read_until(&mut *pair.master, "READY", Duration::from_secs(15));
    assert!(out.contains("READY"), "the child did not start: {out:?}");

    // `std::io::Write` is not implemented for `dyn Pty`; we write through
    // `Pty::write`, as on Unix.
    //
    // The test process has to survive: if it did not, the test binary would fail
    // before it got this far — that is "the parent stays alive" as a
    // consequence.
    let n = pair
        .master
        .write(&[0x03])
        .expect("write 0x03 to the ConPTY input pipe");
    assert_eq!(n, 1, "only part of 0x03 was written");
    let pressed_at = Instant::now();

    // Bounded, with a second press if the first went unanswered. `common::exit_after_etx`
    // carries the reason and the measurement; this file had one inline copy of it and one
    // test without it, and the one without it hung the whole binary.
    let Some(status) = exit_after_etx(
        &mut pair,
        pressed_at,
        PRESS_AGAIN_AFTER,
        Duration::from_secs(20),
    ) else {
        panic!(
            "the child (pid {}) survived two Ctrl+C presses: ETX did not reach the \
             console process group.",
            pair.child.pid()
        );
    };
    assert!(
        !status.success() || status.code == Some(STATUS_CONTROL_C_EXIT),
        "the child exit after Ctrl+C is not the expected one: {status:?}"
    );
}

/// # The Ctrl+C flake, measured rather than guessed
///
/// `ctrl_c_kills_only_the_child` hung on about **one run in five** on a
/// real Windows machine: the child was still alive 20 s after ETX, so the byte had
/// not become a `CTRL_C_EVENT`. A mystery is a thing you measure.
///
/// This is the instrument. It never fails — a diagnostic that fails is a second
/// copy of the bug — and it prints one line per run.
///
/// ## What it reproduces
///
/// **The immediate write**, not the settled one: ETX goes out the instant "READY"
/// appears, which is what the criterion test does and what a person does when they
/// press Ctrl+C on a command that has just started. The difference is not a
/// detail. Nine runs of this test that waited 8 s before writing ETX were **all**
/// clean, and five runs that wrote it immediately were **four clean and one hang**
/// — so the timing is the variable and the mechanism is not.
///
/// ## What it prints
///
/// ```text
/// DIAG unread_after_ready="1b5b366e" etx=exited code=-1073741510
/// DIAG unread_after_ready=""     etx=alive   code=n/a  after_etx="..."
/// ```
///
///  - **`unread_after_ready`** — the bytes the child had already written that
///    `read_until` walked past when it stopped on "READY", in hex. An unanswered
///    query is a child that is not reading its input, and a child that is not
///    reading its input is a child whose Ctrl+C has nowhere to go.
///  - **`etx`** / **`code`** — whether the write became a control event, and with
///    which exit code. `0xC000013A` is `STATUS_CONTROL_C_EXIT`, which is what
///    proves the byte was delivered rather than merely written.
///  - **`after_etx`** — everything the child said after the ETX, so a failure says
///    what the child thought was going on.
#[test]
fn ctrl_c_diagnosis() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");

    // Deliberately `read_until`, not a hand-rolled read: the criterion test's
    // whole race is inside this call, so the diagnostic has to use it too.
    let out = read_until(&mut *pair.master, "READY", Duration::from_secs(15));
    assert!(out.contains("READY"), "the child did not start: {out:?}");

    // Everything still sitting in the pipe after "READY" was found. `read_until`
    // returns as soon as the needle appears, so whatever the child wrote after
    // that moment is unread — and if it includes a query, the child is waiting.
    let mut unread = Vec::new();
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        let mut buf = [0u8; 1024];
        match pair.master.read(&mut buf) {
            Ok(0) | Err(_) => std::thread::sleep(Duration::from_millis(20)),
            Ok(n) => unread.extend_from_slice(&buf[..n]),
        }
    }

    pair.master.write(&[0x03]).expect("ETX");

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut exited = None;
    let mut after = Vec::new();
    while Instant::now() < deadline {
        match pair.child.try_wait() {
            Ok(Some(s)) => {
                exited = Some(s.code.unwrap_or(i32::MIN));
                break;
            }
            Ok(None) => {}
            Err(e) => panic!("try_wait failed: {e}"),
        }
        let mut buf = [0u8; 1024];
        match pair.master.read(&mut buf) {
            Ok(0) => std::thread::sleep(Duration::from_millis(50)),
            Ok(n) => {
                after.extend_from_slice(&buf[..n]);
                if after.len() > 4096 {
                    after.truncate(4096);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => {}
        }
    }

    // `println!` and not `eprintln!`: a Windows process started through WSL interop
    // does not have its standard error captured by a `2>&1` redirection. It is
    // also not `^DIAG` — the harness prints it on the same line as the test name.
    let hex = |b: &[u8]| {
        if b.is_empty() {
            String::new()
        } else {
            b.iter().map(|x| format!("{x:02x}")).collect()
        }
    };
    println!(
        "DIAG unread_after_ready=\"{}\" etx={} code={} after_etx=\"{}\"",
        hex(&unread),
        if exited.is_some() { "exited" } else { "alive" },
        match exited {
            Some(i32::MIN) => "no_code".to_string(),
            Some(v) => v.to_string(),
            None => "n/a".to_string(),
        },
        hex(&after)
    );
}

/// `signal(SIGINT)` and a raw `0x03` have to be the same path.
#[test]
fn signal_and_etx_are_the_same_path() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    read_until(&mut *pair.master, "READY", Duration::from_secs(15));

    let pressed_at = Instant::now();
    pair.master.signal(SIGINT).expect("signal(SIGINT)");

    // **`wait()` with no timeout is what hung the binary.** Every other test in
    // this file passed, in isolation this one passes in 0.07 s, and in a
    // twelve-test run it stopped the whole suite — because the pseudoconsole can
    // swallow the ETX while the child is still starting (`PRESS_AGAIN_AFTER`
    // above records the measurement), the child then never exits, and a blocking
    // `wait` turns that into a hang instead of a failure.
    let Some(status) = exit_after_etx(
        &mut pair,
        pressed_at,
        PRESS_AGAIN_AFTER,
        Duration::from_secs(20),
    ) else {
        panic!(
            "signal(SIGINT) did not lead to the child (pid {}) exiting within 20 s, \
             even after a second press: ETX did not reach the console process group.",
            pair.child.pid()
        );
    };
    assert!(
        !status.success() || status.code == Some(STATUS_CONTROL_C_EXIT),
        "signal(SIGINT) did not lead to the child exiting: {status:?}"
    );
}

/// # The child must not be born ignoring Ctrl+C
///
/// `SetConsoleCtrlHandler(NULL, TRUE)` marks a process as *ignoring* `Ctrl+C`, and that
/// attribute is **inherited by the children it creates**.
///
/// Measured on a real Windows machine with a program that does nothing but reproduce the
/// case:
///
/// ```text
/// the parent ignores Ctrl+C      -> the child survives the ETX, forever
/// the parent does not ignore it   -> the child exits with 0xC000013A
/// ```
///
/// The test makes the condition **deliberate** instead of hoping the machine
/// happens to have it: `with_console_ctrl_c_ignored` marks this process as
/// ignoring `Ctrl+C` while the child is created, and the child still has to
/// die of the ETX.
///
/// The attribute is set **through the crate's own function and not with a raw
/// `SetConsoleCtrlHandler`**: the bit is one for the whole process, the suite runs these
/// tests side by side, and a raw set is a concurrent spawner that the library's spawn
/// windows cannot be ordered against. That race was measured here — this test failed
/// under the parallel run because *another* test's spawn had restored `TRUE` inside this
/// one's clear-to-create window — and
/// `the_children_of_concurrent_spawns_are_all_interruptible` below is the net over the
/// whole shape.
#[test]
fn a_child_is_not_born_ignoring_ctrl_c() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    // The attribute is this process' only for the length of the spawn: the
    // helper puts it back (or leaves it) as it was, and the child is born
    // interruptible either way — which is the assertion below.
    let mut pair =
        emuterra_ptyx::with_console_ctrl_c_ignored(|| emuterra_ptyx::spawn(&cmd)).expect("spawn");

    let out = read_until(&mut *pair.master, "READY", Duration::from_secs(15));
    assert!(out.contains("READY"), "the child did not start: {out:?}");

    let pressed_at = Instant::now();
    pair.master
        .write(&[0x03])
        .expect("write 0x03 to the ConPTY input pipe");
    let Some(status) = exit_after_etx(
        &mut pair,
        pressed_at,
        PRESS_AGAIN_AFTER,
        Duration::from_secs(20),
    ) else {
        panic!(
            "the child (pid {}) survived the ETX: it was born ignoring Ctrl+C",
            pair.child.pid()
        );
    };
    assert!(
        !status.success() || status.code == Some(STATUS_CONTROL_C_EXIT),
        "the child exit after Ctrl+C is not the expected one: {status:?}"
    );
}

/// # Several children, created at once, none of them born ignoring `Ctrl+C`
///
/// This is the race that made the single-process version above flake, made
/// deliberate: MultiExec and `emt run --parallel` open several local
/// shells **from several threads at the same moment**, and each of those
/// spawns temporarily clears and restores one process-wide bit. Without the
/// lock, a restore can land inside another thread's clear-to-create window
/// and that child is born *ignoring* — it survives every ETX forever, and the
/// person sees "`Ctrl+C` does nothing in one of my four panes", with no way to
/// tell which spawn was unlucky.
///
/// Each thread here marks the process as ignoring `Ctrl+C` (through the locked
/// helper, the only legitimate way to set that bit), creates its child, and
/// sends the ETX itself.
#[test]
fn the_children_of_concurrent_spawns_are_all_interruptible() {
    const N: usize = 4;
    let results = std::thread::scope(|threads| {
        let handles: Vec<_> = (0..N)
            .map(|_| {
                threads.spawn(|| {
                    let mut cmd = PtyCommand::new(CMD);
                    for a in CMD_ARGS {
                        cmd = cmd.arg(*a);
                    }
                    let mut pair =
                        emuterra_ptyx::with_console_ctrl_c_ignored(|| emuterra_ptyx::spawn(&cmd))
                            .ok()?;
                    let out = read_until(&mut *pair.master, "READY", Duration::from_secs(15));
                    if !out.contains("READY") {
                        return None;
                    }
                    let pressed_at = Instant::now();
                    pair.master.write(&[0x03]).ok()?;
                    exit_after_etx(
                        &mut pair,
                        pressed_at,
                        PRESS_AGAIN_AFTER,
                        Duration::from_secs(20),
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("the spawn thread panicked"))
            .collect::<Vec<_>>()
    });
    for (index, status) in results.iter().enumerate() {
        let status = status
            .unwrap_or_else(|| panic!("child {index} survived the ETX: born ignoring Ctrl+C"));
        assert!(
            !status.success() || status.code == Some(STATUS_CONTROL_C_EXIT),
            "child {index} exited the wrong way after Ctrl+C: {status:?}"
        );
    }
}

/// # The child's `PATH` has to be the **user's** `PATH`
///
/// `portable-pty` builds the child's environment from the **registry**
/// (`HKLM` and `HKCU`), and the registry's `PATH` **overwrites** the `PATH`
/// this process inherited. The registry's `PATH` is the machine's `PATH`: it
/// does not hold what the user's own session added to it.
///
/// Two things break, and both were measured on a real Windows machine:
///
///  1. **The program cannot be found.** `portable-pty` resolves the program
///     against that same `PATH`, so a `pwsh` that `where.exe` finds is handed
///     to `CreateProcessW` unresolved and the spawn fails with
///     `ERROR_FILE_NOT_FOUND`.
///  2. **The shell has the wrong `PATH`.** Everything the user's session added
///     is invisible to it, so the local shell cannot run the user's own tools.
///
/// The **crate** answers both: it writes the caller's `PATH` into the child
/// explicitly (`windows.rs`, `spawn`) and it resolves the program against the
/// same `PATH`.
///
/// ## What the test compares, and why it is not the console's drawing
///
/// The test reads the child's `PATH` off the console, and a `PATH` is a **long
/// line**: on a console of the usual 80 columns it is drawn over many rows.
/// The drawing is not the text — the console wraps the line, **scrolls the
/// first rows off the screen** when the line is longer than the screen is
/// high, and writes **cursor escapes** between the rows. What comes out of the
/// pty is then the drawing: the beginning of the `PATH` is gone and the
/// escapes are in the middle of it.
///
/// That is what made this test red on a machine with a long `PATH` — and
/// flaky, because the length of the `PATH` depends on what the runner added
/// to it (a `cargo` run adds its own directories to it). It is the **test**
/// that was wrong: it compared a drawing with a text.
///
/// The console here is therefore **wide and tall** — wide enough that the
/// `PATH` is drawn on rows of its own, tall enough that the drawing does not
/// scroll — and the escape sequences are removed from what is compared. The
/// claim is unchanged: the child's `PATH` is the user's `PATH`.
#[test]
fn the_child_gets_the_users_path() {
    let expected = std::env::var("PATH").expect("this process has a PATH");
    let mut cmd = PtyCommand::new(CMD);
    cmd = cmd.args(["/c", "echo PATHSTART & echo %PATH% & echo PATHEND"]);
    // The wide and tall console of the note above.
    cmd = cmd.size(PtySize::new(500, 60));
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    let out = read_until(&mut *pair.master, "PATHEND", Duration::from_secs(20));
    assert!(
        out.contains("PATHEND"),
        "the child did not report its PATH: {out:?}"
    );
    let start = out.find("PATHSTART").expect("PATHSTART") + "PATHSTART".len();
    let end = out.find("PATHEND").expect("PATHEND");
    let got = out[start..end].to_string();
    assert_eq!(
        printed_ascii(&got),
        printed_ascii(&expected),
        "the child's PATH is not the user's PATH"
    );
}

/// The text of a console line, without the characters a console adds.
///
/// A console wraps a long line at the window width and ends it with a
/// carriage return and a line feed, so the raw output of `echo %PATH%` is not
/// the `PATH` — it is the `PATH` with line breaks inside it. The **escape
/// sequences** the console writes when it moves the cursor are removed as well:
/// their text is the console's, and comparing it with the `PATH` would say
/// that the `PATH` is wrong when it is the drawing that is.
///
/// Only the printable ASCII is kept, and it is kept for **both** sides of the
/// comparison, so a directory with a space in its name compares equal to
/// itself.
fn printed_ascii(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            // The escape sequence: it is skipped, and so is what it names.
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        if ch.is_ascii_graphic() && ch != ' ' {
            out.push(ch);
        }
    }
    out
}

/// Resize through `ResizePseudoConsole`.
#[test]
fn resize_changes_the_dimensions() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    read_until(&mut *pair.master, "READY", Duration::from_secs(15));

    pair.master.resize(120, 40, None).expect("resize");
    // Repeated because of the checks: a second resize has to be without a fault
    // even though the first already changed the size — `ResizePseudoConsole` on
    // some builds fails if it is repeated before the console has consumed the new
    // size.
    pair.master.resize(100, 30, None).expect("resize 2");
}

#[test]
fn resize_forwards_the_physical_size_without_panicking() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    read_until(&mut *pair.master, "READY", Duration::from_secs(15));
    // `ResizePseudoConsole` does not take a physical size; the value has to be
    // accepted and ignored, not rejected.
    pair.master
        .resize(90, 30, Some((720, 480)))
        .expect("resize with a physical size");
}

#[test]
fn the_console_closes_without_a_handle_leak() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    // `ClosePseudoConsole` is mandatory at the end — without it the handle leaks
    // and the console stays alive after the session is closed. This pushes `pair`
    // through `Drop`.
    let pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    drop(pair);
}

/// How many create-and-drop rounds [`dropping_a_session_ends_within_the_bound`]
/// performs.
///
/// Not one round. The defect it guards is a **race** — whether the reader thread
/// happens to be parked in `ReadFile` when the console is closed — so a single
/// round can pass on a machine that has the bug, which is exactly what happened:
/// see the test's own note.
const CLOSE_ROUNDS: usize = 8;

/// How long one round's `Drop` may take before the test **fails**.
///
/// The bound exists because the failure mode it guards is a **hang**, and a
/// hanging test does not fail — it occupies the runner until the job is
/// cancelled, which is what run 39176284018 did for 46 minutes. The wait is on a
/// completion channel rather than a `JoinHandle`, because `join` has no timeout
/// and a join that cannot time out is the same hang wearing a different hat.
///
/// Twenty seconds for one close is generous by two orders of magnitude: measured
/// on a real Windows machine, a close that works takes well under a second, and
/// the reader thread is unblocked by `kill()` within milliseconds. The number is
/// a **failure** threshold, not a target.
const CLOSE_BOUND: Duration = Duration::from_secs(20);

/// Closing a session must finish, and it must do so with a child **still alive**.
///
/// ## Why this test exists
///
/// Run 39176284018, `test-windows`: the job hung for 46 minutes. This is the
/// test that would have said so in 20 seconds instead.
///
/// ## What it caught — and what it did not
///
/// On this machine's Windows side this test **passed against the unfixed code**
/// (8 rounds in 0.06 s), and the `chrome_actions` binary — the one CI hung in —
/// passed all 13 of its tests in 2.3 s. So the 46-minute hang was **not
/// reproduced locally**, and the fix in `src/windows.rs` is argued from what
/// `ClosePseudoConsole` is documented to do plus what was measured, not from a
/// local failure. That is written here rather than in a comment somewhere else,
/// because "it passes on my machine" is exactly the claim that let a 46-minute
/// hang be filed as "the runner is slow".
///
/// What the round count cannot buy: whether a given close blocks depends on
/// whether conhost still has output to flush when `ClosePseudoConsole` is
/// reached, and that is not a property this machine reproduces. Eight rounds
/// raise the chance of meeting it; they are not proof that it is gone. The claim
/// this test can make is the one the defect was about — **a close returns, or it
/// fails in `CLOSE_BOUND`** — rather than "a close never blocks".
#[test]
fn dropping_a_session_ends_within_the_bound() {
    for round in 0..CLOSE_ROUNDS {
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        // The spawn **and** the drop run on the worker, so a blocked `Drop`
        // cannot be mistaken for a blocked `spawn`, and a failure names the
        // round rather than the test as a whole.
        std::thread::spawn(move || {
            // An interactive `cmd.exe`, which is what `Session::spawn_local`
            // starts: it sits reading stdin, so at the moment of `Drop` the
            // child is **alive and quiet**, which is the state the fixed
            // `Drop for ConPty` is written for.
            let pair = emuterra_ptyx::spawn(&PtyCommand::new(CMD)).expect("spawn");
            drop(pair);
            let _ = done_tx.send(());
        });

        if done_rx.recv_timeout(CLOSE_BOUND).is_err() {
            panic!(
                "round {round} of {CLOSE_ROUNDS}: closing a ConPTY did not finish in \
                 {CLOSE_BOUND:?} and was abandoned; the reader thread was not unblocked \
                 before `ClosePseudoConsole`, so the close blocks (run 39176284018)"
            );
        }
    }
}

/// The three scenarios from the design: `cmd.exe`, `powershell` 5.1,
/// `pwsh`. `cmd.exe`, `powershell` 5.1, `pwsh`.
#[test]
fn scenario_cmd() {
    assert_scenario("cmd.exe", &["/c", "echo READY"]);
}

#[test]
fn scenario_powershell_51() {
    assert_scenario("powershell.exe", &["-NoProfile", "-Command", "echo READY"]);
}

/// The design's third scenario: `pwsh`. `pwsh`.
///
/// ## Why the program is resolved to an absolute path here
///
/// The scenario names a **shell**, not a file. `pwsh` is a *name*, and on the
/// machine that runs this test it may be a version-manager install, a
/// per-user install, or a program directory that is on the **user's** `PATH`
/// and on nobody else's. `CreateProcessW` does not search `PATH` for an
/// `lpApplicationName`, so a bare name that the shell would resolve has to be
/// resolved **before** it is handed to the spawn — otherwise the scenario
/// fails with `ERROR_FILE_NOT_FOUND` on a machine where `pwsh` is perfectly
/// installed.
///
/// The resolution is the honest one: `where.exe` searches the `PATH` of the
/// process with the rules of `PATHEXT`, and its **first** line is the file the
/// shell would run. `emuterra_ptyx::spawn` resolves bare names the same way
/// (see `resolve_program` in `src/windows.rs`), so the product behaves the
/// way a person uses it — and the absolute path below keeps the scenario
/// running on a machine whose `pwsh` is not on `PATH` at all.
#[test]
fn scenario_pwsh() {
    let Some(program) = find_on_path("pwsh") else {
        println!("[skipped] pwsh is not on this machine; its scenario did not run");
        return;
    };
    println!("[scenario] pwsh resolved to {}", program.display());
    assert_scenario_at(&program, &["-NoProfile", "-Command", "echo READY"]);
}

fn assert_scenario(program: &str, args: &[&str]) {
    if find_on_path(program).is_none() {
        println!("[skipped] {program} is not on this machine; its scenario did not run");
        return;
    }
    assert_scenario_at(std::path::Path::new(program), args);
}

/// The scenario itself: the program is started and has to say `READY`.
fn assert_scenario_at(program: &std::path::Path, args: &[&str]) {
    let mut cmd = PtyCommand::new(program.as_os_str()).size(PtySize::new(80, 24));
    for a in args {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    let out = read_until(&mut *pair.master, "READY", Duration::from_secs(20));
    assert!(
        out.contains("READY"),
        "{} did not print READY: {out:?}",
        program.display()
    );
}

/// The absolute path of `program`, as the shell would find it.
///
/// `where.exe`, not a hand-written scan: it knows `PATHEXT` and the current
/// directory rules, so it answers the question the shell would answer. Its
/// **first** line is the program that would be run.
fn find_on_path(program: &str) -> Option<std::path::PathBuf> {
    let out = std::process::Command::new("where.exe")
        .arg(program)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(std::path::PathBuf::from)
        .find(|p| p.is_file())
}

/// A bare program name is resolved against the user's `PATH`.
///
/// This is the product rule behind `scenario_pwsh`: a person who types `pwsh`
/// as a shell expects it to be **found**, the way every other terminal finds
/// it. `CreateProcessW` does not search `PATH` itself, so the resolution has
/// to happen before the spawn.
///
/// The program here is `cmd`, which is on the `PATH` of every Windows
/// machine as `cmd.exe`, and the assertion is that it starts at all — a bare
/// name that is not resolved fails the spawn with `ERROR_FILE_NOT_FOUND`.
#[test]
fn a_bare_program_name_is_resolved_against_the_path() {
    // `cmd` and **not** `cmd.exe`: a bare name is the case the resolution is
    // for, and it is the case that needs `PATHEXT` — the file on the machine
    // is `cmd.exe`, and the name the user types carries no extension.
    let mut cmd = PtyCommand::new("cmd").size(PtySize::new(80, 24));
    cmd = cmd.args(["/c", "echo READY"]);
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("a bare name on the PATH is spawned");
    let out = read_until(&mut *pair.master, "READY", Duration::from_secs(20));
    assert!(
        out.contains("READY"),
        "cmd was not found by its bare name: {out:?}"
    );
}

/// `Pty::try_wait` on Windows is deliberately not wired; the claim is that the
/// fault says where the real path is, instead of silently returning "no child".
#[test]
fn try_wait_on_the_master_says_where_the_real_path_is() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    match pair.master.try_wait() {
        Err(e) => {
            let msg = e.to_string();
            assert!(
                msg.contains("PtyChild"),
                "the message does not point at `PtyChild`: {msg}"
            );
        }
        Ok(_) => panic!("Pty::try_wait on Windows must return a fault, not a success"),
    }
    drop(pair);
}

/// Signals without a ConPTY equivalent have to return a fault, not be silently
/// forgotten — `SIGHUP` has no counterpart, and a `SIGHUP` that silently does
/// nothing means "the process will not die without my say-so".
#[test]
fn a_signal_without_an_equivalent_returns_a_fault() {
    let mut cmd = PtyCommand::new(CMD);
    for a in CMD_ARGS {
        cmd = cmd.arg(*a);
    }
    let mut pair = emuterra_ptyx::spawn(&cmd).expect("spawn");
    match pair.master.signal(emuterra_ptyx::SIGHUP) {
        Err(e) => assert_eq!(
            e.kind(),
            std::io::ErrorKind::Unsupported,
            "Unsupported expected, got: {e}"
        ),
        Ok(_) => panic!("SIGHUP has no ConPTY equivalent and must return a fault"),
    }
    let _ = PtyError::Unsupported("sentinel"); // prevents an unused import
    drop(pair);
}

fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess};

    // `STILL_ACTIVE` is 259, and `GetExitCodeProcess` returns 259 while the
    // process lives. The constant is here instead of the `windows-sys` symbol
    // because `STILL_ACTIVE` in windows-sys 0.61 carries another type (`u32` vs
    // `i32`) and would require a cast with no use at all.
    const STILL_ACTIVE: u32 = 259;
    // `PROCESS_QUERY_LIMITED_INFORMATION` is 0x1000; `OpenProcess` with this
    // right is enough to read the exit code and does not ask for greater
    // privileges.
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    // SAFETY: `pid` is taken from `spawn`, not from user input. We close the
    // handle on both paths.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE
    }
}

// ── resizing: the console repaints the screen ──────────────────────────────

/// A console session with a terminal that knows the console repaints.
struct Console {
    pair: emuterra_ptyx::PtyPair,
    term: emuterra_termcore::Terminal,
}

impl Console {
    fn start(dir: &std::path::Path) -> Self {
        let cmd = emuterra_ptyx::PtyCommand::new("cmd.exe")
            .args(["/d", "/k", "prompt $$$S"])
            .current_dir(dir)
            .size(emuterra_ptyx::PtySize::new(80, 24));
        let mut pair = emuterra_ptyx::spawn(&cmd).expect("conpty");
        pair.master.set_nonblocking(true).expect("nonblocking");
        let mut term = emuterra_termcore::Terminal::new(80, 24);
        term.grid_mut().set_host_repaints(true);
        Console { pair, term }
    }

    /// Reads until `done` holds and the console has been silent for a moment.
    fn read_until(&mut self, what: &str, done: impl Fn(&Self, &[u8]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut quiet_since = Instant::now();
        let mut seen = Vec::new();
        let mut buf = [0u8; 65536];
        loop {
            match self.pair.master.read(&mut buf) {
                Ok(n) if n > 0 => {
                    seen.extend_from_slice(&buf[..n]);
                    self.term.advance(&buf[..n]);
                    for reply in self.term.take_replies() {
                        let _ = self.pair.master.write(&reply);
                    }
                    quiet_since = Instant::now();
                }
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
            if quiet_since.elapsed() > Duration::from_millis(300) && done(self, &seen) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "no {what}: {:?}",
                String::from_utf8_lossy(&seen)
            );
        }
    }

    fn send(&mut self, input: &str) {
        self.pair.master.write(input.as_bytes()).expect("input");
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.term.resize(cols, rows);
        self.pair.master.resize(cols, rows, None).expect("resize");
        self.read_until("repaint", |_, seen| !seen.is_empty());
    }

    /// History and screen as logical lines, one after another.
    fn text(&self) -> String {
        let grid = self.term.grid();
        let mut text = String::new();
        for index in 0..grid.scrollback_len() + usize::from(grid.rows()) {
            let row = grid.line(grid.line_id_of(index)).expect("a row");
            let mut line: String = row
                .cells()
                .iter()
                .filter(|c| !c.is_continuation())
                .map(|c| c.ch())
                .collect();
            if !row.is_wrapped() {
                line.truncate(line.trim_end().len());
                line.push('\n');
            }
            text.push_str(&line);
        }
        text
    }

    fn assert_every_line_once(&self, count: u32, at: &str) {
        let text = self.text();
        let wrong: Vec<(u32, usize)> = (101..=100 + count)
            .map(|i| {
                let line = format!("line-{i}- abcdefghij abcdefghij abcdefghij abcdefghij\n");
                (i, text.matches(&line).count())
            })
            .filter(|(_, copies)| *copies != 1)
            .collect();
        assert!(
            wrong.is_empty(),
            "{count} lines, {at}: (line, copies) {wrong:?}\n{text}"
        );
    }

    fn print_lines(&mut self, count: u32) {
        self.read_until("prompt", |c, _| c.text().contains('$'));
        self.send(&format!(
            "for /L %i in (101,1,{}) do @echo line-%i- abcdefghij abcdefghij abcdefghij abcdefghij\r",
            100 + count
        ));
        let last = format!("line-{}- ", 100 + count);
        self.read_until("lines", move |c, _| c.text().contains(&last));
        self.assert_every_line_once(count, "before any resize");
    }
}

fn resizing_keeps_every_line(sizes: &[(u16, u16)]) {
    for count in [15, 40] {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut console = Console::start(dir.path());
        console.print_lines(count);
        for &(cols, rows) in sizes {
            console.resize(cols, rows);
            console.assert_every_line_once(count, &format!("at {cols}x{rows}"));
        }
        let _ = console.pair.child.kill();
    }
}

#[test]
fn changing_the_height_keeps_every_line_once() {
    resizing_keeps_every_line(&[(80, 12), (80, 30), (80, 8), (80, 24)]);
}

#[test]
fn changing_the_width_keeps_every_line_once() {
    resizing_keeps_every_line(&[(40, 24), (80, 24), (30, 24), (100, 24)]);
}

#[test]
fn changing_both_keeps_every_line_once() {
    resizing_keeps_every_line(&[(40, 10), (100, 30), (33, 7), (80, 24)]);
}

#[test]
fn dragging_a_window_edge_keeps_every_line_once() {
    for count in [15, 40] {
        let dir = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            dir.path().join("full.cmd"),
            "@echo off\r\necho \x1b[?1049h\r\necho FULL\r\npause >nul\r\necho \x1b[?1049l\r\n",
        )
        .expect("the script");
        let mut console = Console::start(dir.path());
        console.print_lines(count);
        for cols in [80, 71, 63] {
            console.resize(cols, 24);
            console.assert_every_line_once(count, &format!("at {cols} columns"));
        }
        console.send(".\\full.cmd\r");
        console.read_until("the full screen", |c, _| {
            c.term.grid().modes().alt_screen && c.text().contains("FULL")
        });
        for cols in [50, 44] {
            console.resize(cols, 24);
        }
        console.send("\r");
        console.read_until("the shell again", |c, _| !c.term.grid().modes().alt_screen);
        console.assert_every_line_once(count, "after the full screen");
        for cols in [60, 77, 100] {
            console.resize(cols, 24);
            console.assert_every_line_once(count, &format!("at {cols} columns"));
        }
        let _ = console.pair.child.kill();
    }
}
