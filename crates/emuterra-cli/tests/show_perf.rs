//! The row `cli_show_warm` as a **gate**.
//!
//! ## What the row is
//!
//! The measurement was **55.992 ms** — over the bound — and the cause was
//! found: the command asked the **host browser** for the row of **one** host,
//! and the browser resolves **every** host of the config, and a resolution is
//! a walk of the whole config. The browser was therefore **O(n²)** in the
//! number of hosts, and `show` paid for all of it to answer a question about
//! one host.
//!
//! ## What this gate is
//!
//! The **work** of the command, measured **in the test's own process** — so
//! the number is the work and not the process start, which is the machine's
//! business and not the program's.
//!
//! The bound is **30 ms** and it is generous on purpose: the work is now a
//! few milliseconds, and a bound of a few milliseconds would be a bound that
//! fails on a slow machine and tells nobody anything. The number it replaces
//! was **46 ms** of work on the machine the row was measured on, so the gate
//! is under it: the old code fails this test and the new one passes it with
//! an order of magnitude of room.
//!
//! The **row itself** is measured by `ci/measure.py --show-alias web-1` (the
//! whole process, the fixture, the median of the runs) and its number lives
//! in `docs/budgets.md`. This gate is the part that must not come back.
//!
//! ## Why the bound is measured in **CPU time**
//!
//! The bound was a **wall-clock** bound, and a wall-clock bound inside a
//! parallel test run is a **flake**: the push gate measured **40 ms** of work
//! against the **30 ms** bound while four other test binaries were running on
//! the same machine, and the same code measured **5 ms** on its own. The work
//! did not get slower — the *clock* did: a process that is descheduled for 30
//! ms of somebody else's build has spent 30 ms of wall time and **not one
//! millisecond** of CPU.
//!
//! The bound is therefore read from the **CPU clock** of this process: the
//! cost of the work, which does not move when the machine is busy. The
//! number the bound compares against is the **same 30 ms** — the intent of
//! the row is unchanged, and the code that regressed to 46 ms of work still
//! fails it, because 46 ms of CPU is 46 ms of CPU on a quiet machine and on a
//! busy one.
//!
//! The CPU clock is read where the platform has one:
//!
//! * **Windows** — the process's own `TotalProcessorTime`, read by a short
//!   `powershell.exe` child (the standard library has no CPU clock, and the
//!   crate forbids `unsafe`, so there is no FFI here).
//! * **Linux** — `/proc/self/schedstat`, whose first field is the time this
//!   process has spent on a CPU, in nanoseconds.
//!
//! Where the platform has neither, the test **says so and stops**: a bound it
//! cannot measure is not a bound, and a silent fallback to the wall clock
//! would be the flake this gate is here to remove.
//!
//! ## Why the work runs **repeatedly**
//!
//! The Windows process clock counts in **ticks**, so a single run of a few
//! milliseconds is under the clock's own resolution. The work therefore runs
//! **twenty times** inside one measurement and the total is divided by twenty;
//! the number that is compared with the bound is the cost of **one** run.
//! The best of three such batches is the number the bound sees, because the
//! fastest batch is the one that was least disturbed.

use std::path::{Path, PathBuf};
use std::time::Instant;

/// The work of the command, in milliseconds, on the fixture of the row.
const BOUND_MS: u128 = 30;

/// How many runs of the work one measurement holds.
const REPEATS: u32 = 20;

/// How many measurements are taken; the **fastest** one is the number.
const BATCHES: u32 = 3;

/// The fixture of the row: **200 hosts** in one file.
///
/// The names are `web-N` and the addresses are out of RFC 5737's
/// documentation ranges — a fixture must not be able to name a real host.
fn the_fixture(dir: &Path) -> PathBuf {
    let config = dir.join("config");
    let mut body = String::new();
    for n in 0..200 {
        body.push_str(&format!(
            "Host web-{n}\n    HostName 192.0.2.{}\n    User tester\n    Port 22\n",
            n % 256
        ));
    }
    std::fs::write(&config, body).expect("the fixture is written");
    config
}

/// The CPU time this process has spent, in nanoseconds.
///
/// `None` means the platform has no CPU clock this test can read, and the
/// test says so instead of measuring something else.
#[cfg(windows)]
fn cpu_nanos() -> Option<u128> {
    // The standard library has no CPU clock, and this crate forbids `unsafe`,
    // so the number is read by a short-lived child that asks the OS for the
    // process's own `TotalProcessorTime` (in 100-nanosecond ticks).
    let pid = std::process::id();
    let script = format!(
        "$p = Get-Process -Id {pid} -ErrorAction Stop; \
         Write-Output ([int64]$p.TotalProcessorTime.Ticks)"
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let ticks: u128 = text.trim().parse().ok()?;
    ticks.checked_mul(100)
}

/// The CPU time this process has spent, in nanoseconds.
///
/// `/proc/self/schedstat` counts the time this process has spent **on a CPU**
/// in nanoseconds, which is exactly the number a wall clock cannot give.
#[cfg(target_os = "linux")]
fn cpu_nanos() -> Option<u128> {
    let text = std::fs::read_to_string("/proc/self/schedstat").ok()?;
    let first = text.split_whitespace().next()?;
    first.parse().ok()
}

/// The CPU time this process has spent, in nanoseconds.
#[cfg(not(any(windows, target_os = "linux")))]
fn cpu_nanos() -> Option<u128> {
    None
}

#[test]
fn the_show_command_answers_a_two_hundred_host_config_within_its_bound() {
    let Some(_clock) = cpu_nanos() else {
        // A bound this platform cannot measure is not a bound. The gate says
        // so out loud rather than falling back to the wall clock, which is the
        // flake this measurement exists to remove.
        eprintln!(
            "SKIPPED: this platform has no CPU clock the test can read, so the \
             `cli_show_warm` bound cannot be measured here"
        );
        return;
    };

    // The fixture's directory is **this run's own**: a fixed name would be a
    // shared file, and two runs at once would write it under each other.
    let dir = tempfile::tempdir().expect("a private fixture directory");
    let config = the_fixture(dir.path());
    let settings = dir.path().join("settings.toml");
    let bookmarks = dir.path().join("bookmarks.toml");
    for path in [&settings, &bookmarks] {
        std::fs::write(path, "").expect("the empty file is written");
    }
    let ctx = emuterra_cli::Ctx {
        json: false,
        ssh_config: Some(config),
        settings_path: Some(settings),
        bookmarks_path: Some(bookmarks),
        vault_path: Some(dir.path().join("vault.dat")),
        profile: None,
        quiet: true,
        verbose: false,
        yes: false,
        timeout: None,
        color: emuterra_cli::ColorChoice::Never,
    };

    // The cost of **one** clock reading, measured with nothing in between:
    // the reading itself costs the process a little (the child's own start-up
    // is charged to this process), and that little is subtracted from the
    // measurement of the work.
    let baseline = {
        let before = cpu_nanos().expect("the clock reads");
        let after = cpu_nanos().expect("the clock reads");
        after
            .checked_sub(before)
            .expect("the clock does not go back")
    };

    let mut best_cpu: Option<u128> = None;
    let mut best_wall_ms: u128 = u128::MAX;
    for _ in 0..BATCHES {
        let before = cpu_nanos().expect("the clock reads");
        let started = Instant::now();
        for _ in 0..REPEATS {
            let code = emuterra_cli::cmd_show::run(&ctx, "web-1");
            assert_eq!(code, 0, "`show` answers the host it was asked about");
        }
        let wall = started.elapsed().as_millis();
        let after = cpu_nanos().expect("the clock reads");
        let spent = after
            .checked_sub(before)
            .expect("the clock does not go back")
            .saturating_sub(baseline);
        let per_run = spent / u128::from(REPEATS);
        best_cpu = Some(best_cpu.map_or(per_run, |best| best.min(per_run)));
        best_wall_ms = best_wall_ms.min(wall / u128::from(REPEATS));
    }

    let cpu_ms = best_cpu.expect("the clock reads") / 1_000_000;
    eprintln!(
        "the work of `show` on the 200-host fixture: {cpu_ms} ms of CPU, \
         {best_wall_ms} ms of wall time, the bound is {BOUND_MS} ms"
    );
    assert!(
        cpu_ms < BOUND_MS,
        "the work of `show` on the 200-host fixture was {cpu_ms} ms of CPU \
         ({best_wall_ms} ms of wall time), and the bound is {BOUND_MS} ms"
    );
}
