//! The machine-wide GPU device lane for test runs.
//!
//! ## Why the gate's serialisation was not enough
//!
//! `ci/test.sh`'s device half runs the device-taking binaries one at a time,
//! and every executor shares this one machine. Two runners each serialising
//! *their own* device runs still put **two devices on the GPU at once**. The
//! fix is one lock the **whole machine** honours: the shell side lives in
//! `ci/lib-device-lock.sh` and `ci/gpu-run-one.ps1`; this module is the same
//! lock seen from **inside** a test process, so a plain `cargo test -p
//! emuterra-ui` serialises against the gate instead of beside it — the rule
//! cannot be forgotten by an executor the way a wrapper script can be.
//!
//! ## The protocol (shared with bash and PowerShell — do not vary it here)
//!
//! A lock **directory** named `emuterra-gpu-device.lock` under the temp
//! directory — `${TMPDIR:-/tmp}` on Linux, and MSYS `/tmp` **is** `%TEMP%`,
//! which is also what `std::env::temp_dir()` answers on Windows — created with
//! the file system's own atomic mkdir. Inside it one `holder` file, five lines:
//!
//! ```text
//! pid=<process id>          winpid=<Windows pid; the same on Linux>
//! name=<label>              since=<epoch at acquisition>
//! beat=<epoch, refreshed while held>
//! ```
//!
//! A holder that was killed never releases, and the three holders cannot all
//! read each other's pid namespaces — so **the heartbeat is the liveness every
//! side can check**: a live holder refreshes `beat` while it lives, a dead one
//! stops, and a lock whose beat fell silent past `EMUTERRA_DEVICE_LOCK_STALE_S`
//! (default 45 s) is taken over, with a line on stderr saying so — a takeover
//! that happens silently is a serialisation nobody can audit. Pid liveness is
//! the fast path where a portable answer exists (`/proc` on unix, `tasklist` on
//! Windows — both through plain `std`; this crate keeps its no-unsafe rule) —
//! **but only for a lock whose beat has not spoken**: a beat younger than the
//! stale bound is the holder's own evidence of life and outranks any pid
//! reading. The recorded shape that needs this: a bash holder that hands off by
//! **exec** leaves the `winpid=` number naming a process that is gone while its
//! heartbeat keeps writing, and a pid-first rule takes the lane from a holder
//! that is very much alive and running on the GPU.
//!
//! ## When [`hold_for_process`] does *nothing*
//!
//! * `EMUTERRA_GPU_LOCK=off` — the escape a person can point at from outside.
//! * `EMUTERRA_GPU_LOCK_HELD` set — the runner around this process already
//!   holds the lane (`ci/test.sh` exports it around its device binaries,
//!   `ci/gpu-run-one.ps1` in front of the process it starts); asking again
//!   would be waiting for yourself.
//! * The process is a **product binary** (`emuterra`, `emuterra-gui` — the
//!   bin targets cargo also builds into `deps/` with a hash suffix). A test
//!   that starts a real window must not make that window wait on a CI rule
//!   while a sibling window of the same test holds it. The product never
//!   sets those variables and never queues behind a test.
//!
//! ## How long a **test** waits, and why it is not the gate's hour
//!
//! The shell and PowerShell voices of this lock wait
//! `EMUTERRA_DEVICE_LOCK_TIMEOUT_S` (default **3600 s**) because a *gate* run
//! is entitled to queue behind another gate run. A process that reaches this
//! module from `cargo test` is not a gate: it is one test binary out of 136,
//! and an hour in that queue is indistinguishable from the fault the run is
//! about — a process blocked on the device. Measured: a device test sat **34
//! minutes** in the lane queue with 21 s of CPU. So the wait a test process
//! gets by default is [`TEST_LANE_WAIT_S`], and a caller that means to wait
//! longer says so with the same variable the gate reads. Nothing here changes
//! what the product does: the product does not queue at all.

//! ## The lane is **machine-wide**, and that is the point
//!
//! The goal "a test never depends on what else runs on the machine" does
//! **not** extend to the device lane, and it must not: the lane is the
//! guard that keeps the GPU from being driven by two processes at once. A
//! **per-binary** lane would put exactly that back: two test binaries, two
//! lanes, two devices, one GPU.
//!
//! So the lane stays where it is — one lock for the whole machine — and
//! the isolation this repository asks of the tests is asked of the
//! **endpoints** (the IPC namespace), not of the device. A test binary
//! that takes a device **waits** for the lane, and says so on stderr while
//! it waits; that wait is the guard doing its job, not a test that depends
//! on the machine's mood.
//!
//! What a test **may** do is take a lane of its own, and it says so
//! out loud: `EMUTERRA_DEVICE_LOCK` names the lane a process takes (the
//! shell and PowerShell voices of the lock read the same variable), and
//! `EMUTERRA_GPU_LOCK=off` says "this process takes no lane at all". Both
//! are **test-side** choices: the product never sets them and never queues.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Why the lane was not taken.
#[derive(Debug)]
pub struct LaneBusy(String);

/// The lane wait a **test** process gets when nobody names one: five minutes
/// behind a live holder, then the test fails with `LaneBusy` and the line
/// says it waited.
///
/// The bound is deliberately not the gate's 3600 s. `ci/test.sh`'s device half
/// and `ci/gpu-run-one.ps1` hold the lane **around** the binaries they start
/// and export `EMUTERRA_GPU_LOCK_HELD`, so the gate's hour is never read here;
/// what reaches this default is a direct `cargo test -p emuterra-ui` on a
/// machine somebody is working on. Behind a holder that stopped answering, an
/// hour of waiting is a hung gate; five minutes is a failed test that names
/// the holder. A test that wants a different bound — `device_poll` asks for
/// ninety seconds — sets `EMUTERRA_DEVICE_LOCK_TIMEOUT_S` itself, and so does
/// a person running the suite beside a long measurement.
pub const TEST_LANE_WAIT_S: u64 = 300;

/// The wait this process will give the lane: `EMUTERRA_DEVICE_LOCK_TIMEOUT_S`
/// when it answers with a number, [`TEST_LANE_WAIT_S`] otherwise — including
/// when it answers with nothing or with junk, because a bound that silently
/// disappears is the hang this exists to prevent.
#[must_use]
pub fn lane_wait_s(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(TEST_LANE_WAIT_S)
}

impl std::fmt::Display for LaneBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the GPU device lane stayed busy: {}", self.0)
    }
}

impl std::error::Error for LaneBusy {}

fn epoch_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn env_int(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

/// The default lock path the three holders agree on without being told: the
/// temp directory, `emuterra-gpu-device.lock`.
///
/// The override (`EMUTERRA_DEVICE_LOCK`) names a lane of the caller's own:
/// it is the **test-side** escape of the machine-wide lane — a run that
/// must not queue behind the gate names a lane of its own, and the shell
/// and PowerShell voices of the lock read the same variable.
#[must_use]
pub fn default_lock_dir() -> PathBuf {
    lock_dir_from(std::env::var_os("EMUTERRA_DEVICE_LOCK"))
}

/// The lane a named path means, or the machine's own.
///
/// The **pure** half of [`default_lock_dir`]: a test may say what a lane
/// is without touching the environment the rest of the suite runs under.
#[must_use]
pub fn lock_dir_from(named: Option<OsString>) -> PathBuf {
    if let Some(path) = named {
        return PathBuf::from(path);
    }
    std::env::temp_dir().join("emuterra-gpu-device.lock")
}

fn holder_label() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "test".to_string())
}

/// The bin targets of this workspace, hashed suffix removed. They are the
/// product: whatever test harness surrounds them, the window they open is a
/// person's window, not a lane holder.
fn is_product_binary() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(stem) = exe.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return false;
    };
    let name = match stem.rfind('-') {
        Some(i) => {
            let hash = &stem[i + 1..];
            if hash.len() >= 16 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                &stem[..i]
            } else {
                stem.as_str()
            }
        }
        None => stem.as_str(),
    };
    matches!(name, "emt" | "emuterra-gui" | "emuterra_gui")
}

fn write_holder(dir: &Path, since: u64, beat: u64) -> std::io::Result<()> {
    let pid = std::process::id();
    std::fs::write(
        dir.join("holder"),
        format!(
            "pid={pid}\nwinpid={pid}\nname={}\nsince={since}\nbeat={beat}\n",
            holder_label()
        ),
    )
}

/// The three fields the takeover decision reads.
fn read_holder(dir: &Path) -> Option<(u64, u64, u64)> {
    let text = std::fs::read_to_string(dir.join("holder")).ok()?;
    let mut pid = 0;
    let mut winpid = 0;
    let mut since = 0;
    let mut beat = 0;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("pid=") {
            pid = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("winpid=") {
            winpid = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("since=") {
            since = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("beat=") {
            beat = v.trim().parse().unwrap_or(0);
        }
    }
    if since == 0 {
        return None;
    }
    // The pid **this side can ask about**: on Windows that is the `winpid`
    // line (a bash holder's own pid is a cygwin number `tasklist` does not
    // know, and reading it as absent would steal a live lane); elsewhere the
    // one number is both namespaces.
    let _ = pid;
    // `winpid` only answers on Windows; elsewhere the parse still runs (the
    // holder file carries the line) but nothing reads it — say so the way
    // `pid` above does, instead of an allow.
    #[cfg(not(windows))]
    let _ = winpid;
    #[cfg(windows)]
    let ask = if winpid > 0 { winpid } else { pid };
    #[cfg(not(windows))]
    let ask = pid;
    Some((ask, since, beat))
}

#[cfg(windows)]
fn hide_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Pid liveness, only where a portable answer exists. `None` = "this side
/// cannot tell", and the heartbeat carries the decision.
fn pid_alive(pid: u64) -> Option<bool> {
    #[cfg(unix)]
    {
        Some(std::path::Path::new(&format!("/proc/{pid}")).exists())
    }
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("tasklist.exe");
        command.args(["/FI", &format!("PID eq {pid}"), "/NH"]);
        hide_console(&mut command);
        let out = command.output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        Some(text.split_whitespace().any(|w| w == pid.to_string()))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        None
    }
}

/// The lane, held. Dropping it (or [`Lane::release`]) leaves the directory
/// for the next holder; a holder that was killed never gets there, and the
/// stale rules above are what free the lane for it.
pub struct Lane {
    dir: PathBuf,
    beat_stop: std::sync::Arc<AtomicBool>,
}

impl Lane {
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn release(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        self.beat_stop.store(true, Ordering::SeqCst);
        self.release();
    }
}

/// Take the lane at `dir`, waiting at most `timeout_s` for a live holder,
/// convicting a silent or dead one past `stale_s`. One attempt per call —
/// [`hold_for_process`] is the waiting one.
///
/// # Errors
///
/// [`LaneBusy`] when the lock directory could not be created or the holder
/// file not written — a file-system fault, not a busy lane: a live holder
/// answers `Ok(None)`.
pub fn try_take(dir: &Path, stale_s: u64) -> Result<Option<Lane>, LaneBusy> {
    match std::fs::create_dir(dir) {
        Ok(()) => {
            let since = epoch_now();
            if let Err(e) = write_holder(dir, since, since) {
                let _ = std::fs::remove_dir(dir);
                return Err(LaneBusy(format!("{}: {e}", dir.display())));
            }
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let hb_stop = std::sync::Arc::clone(&stop);
            let hb_dir = dir.to_path_buf();
            // The heartbeat: refresh our beat while the lane is held. A
            // killed holder's thread dies with it and the beat falls silent
            // — which is exactly what the stale rule reads.
            std::thread::spawn(move || loop {
                for _ in 0..50 {
                    if hb_stop.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                let Some((_, since, _)) = read_holder(&hb_dir) else {
                    return; // somebody already cleared it
                };
                if write_holder(&hb_dir, since, epoch_now()).is_err() {
                    return;
                }
            });
            Ok(Some(Lane {
                dir: dir.to_path_buf(),
                beat_stop: stop,
            }))
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            // Somebody else's lock. Only what **every** holder side can read
            // can convict it: a heartbeat that fell silent, or a pid this
            // side can see dead on a lock that has had time to be written.
            let Some((pid, since, beat)) = read_holder(dir) else {
                let age = epoch_now().saturating_sub(
                    dir.metadata().and_then(|m| m.modified()).map_or(0, |t| {
                        t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
                    }),
                );
                if age > stale_s {
                    let _ = std::fs::remove_dir_all(dir);
                    eprintln!("device-lock: taking over a holder-less lock directory {age}s old");
                }
                return Ok(None);
            };
            let now = epoch_now();
            let last = if beat > 0 { beat } else { since };
            let silent = now.saturating_sub(last) > stale_s;
            // **A live beat is never stale.** The heartbeat is the one fact
            // every namespace can read, and a holder that exec'd another
            // program keeps beating while the pid it recorded is gone: the
            // pid fast path may convict only a lock whose own heartbeat has
            // said nothing.
            let live_beat = beat > 0 && now.saturating_sub(beat) <= stale_s;
            let dead = !live_beat
                && matches!(pid_alive(pid), Some(false))
                && now.saturating_sub(since) > 10;
            if silent || dead {
                let _ = std::fs::remove_dir_all(dir);
                eprintln!(
                    "device-lock: taking over the stale lock of pid {pid} ({}s since its last beat) — the holder is gone",
                    epoch_now().saturating_sub(last)
                );
            }
            Ok(None)
        }
        Err(e) => Err(LaneBusy(format!("{}: {e}", dir.display()))),
    }
}

/// The process's own hold, decided once: `Some` when this process stands in
/// the lane. Module-level because a `static` after statements is the shape
/// clippy's `items_after_statements` names, and the answer is not a local.
static HELD: OnceLock<std::sync::Arc<Lane>> = OnceLock::new();
/// Serializes the first lane acquisition inside one test process. Without this
/// mutex, concurrent test threads can all observe an empty `HELD`, and all but
/// one then wait behind the lane their own process already owns.
static HELD_INIT: OnceLock<std::sync::Mutex<()>> = OnceLock::new();

/// Take the lane for the life of this process, unless the rules above say
/// this process is not a GPU-taking test runner. Called at the top of
/// [`crate::device::adapter_and_device`]; every later device call in the same
/// process rides on the first one — the `OnceLock` is what makes the rule
/// "one GPU-taking **process** at a time", not "one device call". The guard
/// is deliberately leaked: the device outlives the call that made it, and a
/// process that ends is read as a dead holder by the same stale rules a
/// killed one is.
///
/// # Errors
///
/// [`LaneBusy`] when the wait named by `EMUTERRA_DEVICE_LOCK_TIMEOUT_S` ran
/// out behind a live holder (or [`TEST_LANE_WAIT_S`] when nobody named one),
/// or the lock could not be read or written.
pub fn hold_for_process() -> Result<(), LaneBusy> {
    if std::env::var("EMUTERRA_GPU_LOCK").is_ok_and(|v| v == "off") {
        return Ok(());
    }
    if std::env::var_os("EMUTERRA_GPU_LOCK_HELD").is_some() {
        return Ok(());
    }
    if is_product_binary() {
        return Ok(());
    }
    if HELD.get().is_some() {
        return Ok(());
    }
    let _initializing = HELD_INIT
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if HELD.get().is_some() {
        return Ok(());
    }
    let dir = default_lock_dir();
    let stale_s = env_int("EMUTERRA_DEVICE_LOCK_STALE_S", 45);
    let timeout_s = lane_wait_s(
        std::env::var("EMUTERRA_DEVICE_LOCK_TIMEOUT_S")
            .ok()
            .as_deref(),
    );
    let started = Instant::now();
    let mut next_log = 0u64;
    loop {
        if let Some(lane) = try_take(&dir, stale_s)? {
            HELD.set(std::sync::Arc::new(lane)).ok();
            return Ok(());
        }
        let waited = started.elapsed().as_secs();
        if waited >= next_log {
            eprintln!(
                "device-lock: waiting for the GPU device lane ({waited}s waited, {})",
                dir.display()
            );
            next_log = waited + 30;
        }
        if waited >= timeout_s {
            return Err(LaneBusy(format!(
                "{timeout_s}s waited for the holder at {}",
                dir.display()
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_first_holds_share_one_process_lane() {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-device-lane-first-hold-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let output =
            std::process::Command::new(std::env::current_exe().expect("the test executable"))
                .args([
                    "device_lane::tests::concurrent_first_hold_child",
                    "--exact",
                    "--ignored",
                    "--nocapture",
                ])
                .env("EMUTERRA_DEVICE_LOCK", &dir)
                .env("EMUTERRA_DEVICE_LOCK_TIMEOUT_S", "1")
                .env_remove("EMUTERRA_GPU_LOCK")
                .env_remove("EMUTERRA_GPU_LOCK_HELD")
                .output()
                .expect("the child starts");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            output.status.success(),
            "simultaneous callers must share the process lane; child stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    #[ignore = "child half of the first-hold concurrency proof"]
    fn concurrent_first_hold_child() {
        let ready = std::sync::Arc::new(std::sync::Barrier::new(32));
        let workers: Vec<_> = (0..32)
            .map(|_| {
                let ready = std::sync::Arc::clone(&ready);
                std::thread::spawn(move || {
                    ready.wait();
                    hold_for_process().expect("all callers share the one process lane");
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("the caller finishes");
        }
    }

    /// **Two processes do not share one lane.**
    ///
    /// The lane is the guard that keeps two devices off one GPU, so the
    /// claim is worth a proof of its own: a process that holds the lane and
    /// a **second** process that asks for the same lane — the second one is
    /// refused, and says so by its exit code.
    ///
    /// The child is the test binary itself, with the lane named in the
    /// environment: the same variable the shell and PowerShell voices of
    /// the lock read, and the same one a second test binary would use.
    #[test]
    fn two_processes_do_not_share_one_lane() {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-device-lane-two-processes-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let lane = try_take(&dir, 45)
            .expect("the lane is free")
            .expect("the lane is taken");

        let output =
            std::process::Command::new(std::env::current_exe().expect("the test executable"))
                .args([
                    "device_lane::tests::child_takes_the_named_lane",
                    "--exact",
                    "--ignored",
                    "--nocapture",
                ])
                .env("EMUTERRA_DEVICE_LOCK", &dir)
                .env("EMUTERRA_DEVICE_LOCK_TIMEOUT_S", "1")
                .env_remove("EMUTERRA_GPU_LOCK")
                .env_remove("EMUTERRA_GPU_LOCK_HELD")
                .output()
                .expect("the child starts");

        assert_eq!(
            output.status.code(),
            Some(3),
            "the second process must not take a lane that is held: stdout: {} stderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        drop(lane);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The child half of the two-process proof: take the lane the
    /// environment names, and say by the exit code what happened.
    #[test]
    #[ignore = "child half of the two-process lane proof"]
    fn child_takes_the_named_lane() {
        let dir = default_lock_dir();
        match try_take(&dir, 45) {
            Ok(Some(lane)) => {
                drop(lane);
                std::process::exit(0);
            }
            // The lane is held by somebody else: the answer the parent reads.
            Ok(None) => std::process::exit(3),
            Err(_) => std::process::exit(4),
        }
    }

    /// The lane is **machine-wide**, and a caller may name one of its own.
    ///
    /// The claim is in two halves: without a name the lane is the machine's
    /// one (every process on the machine agrees on it — that is what keeps
    /// two devices off one GPU), and with a name it is the caller's own
    /// (the test-side escape, and the variable the shell and PowerShell
    /// voices of the lock read).
    #[test]
    fn the_lane_is_the_machines_own_unless_one_is_named() {
        assert_eq!(
            lock_dir_from(None),
            std::env::temp_dir().join("emuterra-gpu-device.lock"),
            "the machine's one lane"
        );
        assert_eq!(
            lock_dir_from(Some(OsString::from("/tmp/lane-of-my-own"))),
            PathBuf::from("/tmp/lane-of-my-own"),
            "a lane of the caller's own"
        );
        assert_eq!(
            default_lock_dir(),
            lock_dir_from(std::env::var_os("EMUTERRA_DEVICE_LOCK")),
            "the environment and the pure rule agree"
        );
    }

    /// **A device test never inherits the gate's hour.** The wait is bounded
    /// by default, so a holder that stopped answering costs a failed test that
    /// names the wait — not a runner occupied until something external kills
    /// it. The bound is read from one pure function, so the rule is testable
    /// without a GPU, without another process, and without touching the
    /// environment the rest of the suite runs under.
    #[test]
    fn the_default_lane_wait_is_bounded_and_not_the_gates_hour() {
        assert_eq!(lane_wait_s(None), TEST_LANE_WAIT_S);
        // The number itself is the claim: five minutes, not the gate's hour.
        assert_eq!(TEST_LANE_WAIT_S, 300);
    }

    /// The override is the same variable the shell and PowerShell voices read,
    /// and it wins in both directions — longer for a run beside a long
    /// measurement, shorter for a test that would rather say "not measured
    /// now" (what `tests/device_poll.rs` asks for).
    #[test]
    fn the_named_wait_overrides_the_bound_in_both_directions() {
        assert_eq!(lane_wait_s(Some("90")), 90);
        assert_eq!(lane_wait_s(Some(" 1800 ")), 1800);
        assert_eq!(lane_wait_s(Some("3600")), 3600);
    }

    /// Junk is not "no bound". A value that does not parse falls back to the
    /// bounded default rather than to zero (which would fail every test behind
    /// a live holder) or to the hour (which is the hang this rule exists to
    /// stop).
    #[test]
    fn an_unparsable_wait_falls_back_to_the_bound_and_not_to_zero() {
        for bad in ["", "   ", "off", "30s", "-5", "1e9x"] {
            assert_eq!(lane_wait_s(Some(bad)), TEST_LANE_WAIT_S, "for {bad:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_helper_process_has_no_console_window() {
        use std::process::Command;
        use std::time::Duration;

        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Milliseconds 1500",
        ]);
        hide_console(&mut command);
        let mut child = command.spawn().expect("start hidden helper");
        std::thread::sleep(Duration::from_millis(100));
        let has_window = has_console_window(child.id());
        child.kill().expect("stop helper");
        child.wait().expect("reap helper");
        assert!(
            !has_window,
            "a hidden helper must not own a ConsoleWindowClass window"
        );
    }

    #[cfg(windows)]
    fn has_console_window(pid: u32) -> bool {
        use core::ffi::c_void;

        type Hwnd = *mut c_void;
        type Lparam = isize;
        type Bool = i32;
        type Callback = Option<unsafe extern "system" fn(Hwnd, Lparam) -> Bool>;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn EnumWindows(callback: Callback, lparam: Lparam) -> Bool;
            fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
            fn GetClassNameW(window: Hwnd, class_name: *mut u16, max_count: i32) -> i32;
        }

        struct Search {
            pid: u32,
            found: bool,
        }

        unsafe extern "system" fn visit(window: Hwnd, lparam: Lparam) -> Bool {
            // SAFETY: lparam points to the live Search on the caller's stack; EnumWindows
            // invokes this callback synchronously and does not retain the pointer.
            let search = unsafe { &mut *(lparam as *mut Search) };
            let mut owner = 0;
            // SAFETY: both output locations are valid for the duration of the call.
            unsafe { GetWindowThreadProcessId(window, &mut owner) };
            let mut class_name = [0u16; 64];
            // SAFETY: the buffer is writable for its declared element count.
            let len =
                unsafe { GetClassNameW(window, class_name.as_mut_ptr(), class_name.len() as i32) };
            if owner == search.pid
                && String::from_utf16_lossy(&class_name[..len.max(0) as usize])
                    == "ConsoleWindowClass"
            {
                search.found = true;
                0
            } else {
                1
            }
        }

        let mut search = Search { pid, found: false };
        // SAFETY: search lives for the synchronous EnumWindows call; visit only reads and writes
        // that value and calls user32 with valid window and buffer arguments.
        unsafe { EnumWindows(Some(visit), &mut search as *mut Search as Lparam) };
        search.found
    }
}
