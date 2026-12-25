//! The helpers of the tests that drive a **real terminal**: a **pty** on Unix
//! and the **ConPTY** pseudoconsole on Windows, both through
//! `emuterra_ptyx::spawn`.
//!
//! They live here because four of this binary's modules need them — `secret`,
//! `password` and `ssh` — and `crates/emuterra-ptyx/tests/common/mod.rs`
//! records what one of these helpers does when it exists twice: it goes stale
//! in one of the copies, and one helper wrong is one test wrong.

use std::time::{Duration, Instant};

/// How long one step of a walk is given. The child is a shell, an `emuterra`
/// start and a vault's key derivation, so this is a bound on a slow machine
/// and not a wait that hides a defect.
///
/// **A hang guard, and a generous one.** The walk under this bound starts
/// **real programs** — the command line's own binary, a vault's key
/// derivation, an SSH handshake — and on a machine whose antivirus scans
/// every new binary the program alone takes **seconds** to come up (measured
/// on the machine this was written on: `emt --version` took 7–14 s, and
/// the round trip it carried took 105 ms). A walk that also runs beside a
/// release build can cross a minute in the parts that are not the product's.
/// Every wait here is a **condition** — the terminal said this, the child
/// ended — and this bound is only what turns a hang into a failure.
pub(crate) const PATIENCE: Duration = Duration::from_secs(120);

/// This very test binary, one named `#[ignore]`d helper, started **under a
/// pty** with the env var that says which helper it is. A helper run without
/// that gate says so and ends: taking the terminal is something a test that
/// runs beside the others must not do to its own process.
pub(crate) fn child_under_a_pty(helper: &str, env_var: &str) -> emuterra_ptyx::PtyPair {
    emuterra_ptyx::spawn(
        &emuterra_ptyx::PtyCommand::new(std::env::current_exe().expect("this test binary"))
            .args([helper, "--exact", "--ignored", "--nocapture"])
            .env(env_var, "1")
            .env("NO_COLOR", "1")
            .size(emuterra_ptyx::PtySize::new(80, 24)),
    )
    .expect("the helper starts under a pty")
}

/// Types one line at the terminal, with the end-of-line that terminal wants:
/// `LF` on a Unix pty, `CR` at a Windows console (the reader of `read_a_secret`
/// takes the `CR` back off the value it returns).
pub(crate) fn type_at(master: &mut dyn emuterra_ptyx::Pty, text: &str) {
    #[cfg(unix)]
    let ending: &[u8] = b"\n";
    #[cfg(windows)]
    let ending: &[u8] = b"\r";
    let mut bytes = text.as_bytes().to_vec();
    bytes.extend_from_slice(ending);
    let mut sent = 0usize;
    while sent < bytes.len() {
        match master.write(&bytes[sent..]) {
            Ok(0) => panic!("the terminal took nothing of the line"),
            Ok(n) => sent += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => panic!("the line could not be typed at the terminal: {e}"),
        }
    }
}

/// Reads the terminal until `needle` is in `seen` — the transcript the walk
/// carries — appending everything it read on the way.
///
/// The needle is looked for in the **whole** walk and not only in what this one
/// call read, because a terminal answers several questions in one burst: on the
/// first Windows run of the secret walk `CTRL-AFTER` had already arrived beside
/// the `SET-DONE-0` the walk was waiting for, and a helper that kept only its
/// own chunk then waited for a marker it had itself thrown away.
///
/// A bounded read is the whole point: `crates/emuterra-ptyx/tests/common/mod.rs`
/// counts the copy of this that treated `WouldBlock` — "nothing yet" — as "stop
/// waiting", and one helper that exists twice is one helper wrong in one copy.
/// The same loop works on both platforms because ConPTY's `read` answers
/// `WouldBlock` on its own.
pub(crate) fn until_seen(
    seen: &mut String,
    master: &mut dyn emuterra_ptyx::Pty,
    needle: &str,
    within: Duration,
) {
    master
        .set_nonblocking(true)
        .expect("the terminal's master can be read without blocking");
    let deadline = Instant::now() + within;
    while !seen.contains(needle) {
        if Instant::now() >= deadline {
            panic!("`{needle}` was not written to the terminal within {within:?}:\n{seen}");
        }
        if let Some(text) = read_chunk(master) {
            seen.push_str(&text);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whatever the terminal still holds, taken for `within` after the last write —
/// an echo that arrives late is still an echo, and the claim is about the whole
/// transcript.
pub(crate) fn drain_into(seen: &mut String, master: &mut dyn emuterra_ptyx::Pty, within: Duration) {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if let Some(text) = read_chunk(master) {
            seen.push_str(&text);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// One read of the master, if it has anything.
fn read_chunk(master: &mut dyn emuterra_ptyx::Pty) -> Option<String> {
    let mut buffer = [0u8; 4096];
    match master.read(&mut buffer) {
        Ok(0) => None,
        Ok(n) => {
            answer_queries(master, &buffer[..n]);
            Some(String::from_utf8_lossy(&buffer[..n]).into_owned())
        }
        Err(_) => None,
    }
}

/// Stands in for a terminal and answers the queries a shell asks while starting.
///
/// `cmd.exe` asks `CSI 6 n` — "where is the cursor?" — and **waits for the
/// answer** before it runs anything, so a test that reads the transport and never
/// replies sees a child that wrote nothing but the question. It is the same fact
/// `crates/emuterra-ptyx/tests/common/mod.rs` records from the first real Windows
/// run; the production answer is `emuterra-ui`'s `Session::pump`. On Unix no
/// shell asks, and writing nothing costs nothing.
fn answer_queries(master: &mut dyn emuterra_ptyx::Pty, seen: &[u8]) {
    if contains_bytes(seen, b"\x1b[6n") {
        let _ = master.write(b"\x1b[1;1R");
    }
    if contains_bytes(seen, b"\x1b[5n") {
        let _ = master.write(b"\x1b[0n");
    }
}

/// Whether `haystack` holds `needle` — four lines, so that these tests need no
/// dependency for one search.
fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Waits for the child to end, and fails rather than hanging the test binary.
pub(crate) fn wait_for(
    child: &mut emuterra_ptyx::PtyChild,
    within: Duration,
) -> emuterra_ptyx::ExitStatus {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return status;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the child did not exit within {within:?}");
}

/// This very test binary, one named `#[ignore]`d helper, started with a
/// **pipe** on its standard input.
///
/// ## Why a pipe and not the terminal
///
/// The helpers that take the **terminal** are the ones that have to *show*
/// something — a password that is typed, a question that is answered. The
/// helpers here are the other kind: the claim is about what the program does
/// when there is **no person** to answer, and a person is a **terminal**. A
/// test whose own standard input is a console is a test that asks the person
/// sitting at the keyboard — and on a developer's machine that question goes
/// to the developer's terminal, and the test **waits**.
///
/// So the child reads from a **pipe**: the end of the pipe is not a terminal,
/// the guard that hides the typing refuses it, and the program says what it
/// says when there is nobody there — the same words on every machine.
pub(crate) fn child_with_a_pipe(
    helper: &str,
    env_var: &str,
    extra: &[(&str, &str)],
) -> std::process::Child {
    let mut command =
        std::process::Command::new(std::env::current_exe().expect("this test binary"));
    command
        .args([helper, "--exact", "--ignored", "--nocapture"])
        .env(env_var, "1")
        .env("NO_COLOR", "1");
    for (name, value) in extra {
        command.env(name, value);
    }
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the helper starts with a pipe on its standard input")
}
