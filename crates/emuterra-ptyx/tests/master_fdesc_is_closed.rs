//! ## Why this file is **Linux-only**
//!
//! It proves the claim by reading `/proc/self/fd`, and `/proc` is a Linux thing.
//! Found by **building and running** the Windows test binaries: the test failed
//! there with
//!
//! ```text
//! /proc/self/fd: The system cannot find the path specified. (os error 3)
//! ```
//!
//! against correct code. The Windows equivalent is a **handle**, and it exists:
//! `windows_conpty.rs::the_console_closes_without_a_handle_leak`.
//!
//! So the file is gated rather than rewritten. A test whose subject does not exist
//! on a platform should say so, not be turned into a check of something else.

#![cfg(target_os = "linux")]

//! The master's file descriptor is **closed** by the drop.
//!
//! ## Its own file, and why
//!
//! It counts fds of the whole process, and the other tests in `no_child_survives.rs`
//! hold pairs **in the same process**: one of them dropping its pair between this test's
//! "before" and its "during" makes the count go down and the assertion fail for a reason
//! that has nothing to do with the code. That is exactly what an earlier version did, and
//! it failed with
//!
//! ```text
//! the pair opened no pty fdesc, so this test cannot see the leak
//! ```
//!
//! — a sentence about the test that a reader would take for a sentence about the leak.
//!
//! A test that counts a shared resource gets one process to itself, or it is measuring
//! its neighbours.

/// The fds of this process that point at a pty: a `/dev/pts/...` slave or the
/// `/dev/ptmx` master.
///
/// **Both, and the master is the one that matters** — it is the descriptor under test.
/// An earlier version filtered on the fd's *path* rather than on its **link target**, so
/// it counted the slave and never saw the master at all.
fn pty_fds() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .expect("/proc/self/fd")
        .filter_map(|e| e.ok())
        .filter(|e| {
            let target = std::fs::read_link(e.path()).unwrap_or_default();
            let s = target.to_string_lossy();
            s.starts_with("/dev/pts/") || s.contains("ptmx")
        })
        .count()
}

#[test]
fn dropping_the_pair_closes_the_master_fdesc() {
    let before = pty_fds();
    {
        let pair = emuterra_ptyx::spawn(
            &emuterra_ptyx::PtyCommand::new("sleep")
                .arg("30")
                .size(emuterra_ptyx::PtySize::new(80, 24)),
        )
        .expect("spawn");
        assert!(
            pty_fds() > before,
            "opening the pair added no pty fdesc at all: {} -> {}. Without a pair this \\
             test is measuring nothing, which is the failure mode it exists to avoid.",
            before,
            pty_fds()
        );
        drop(pair);
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline && pty_fds() > before {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        pty_fds(),
        before,
        "dropping the pair left a pty fdesc open: {} before, {} after. A long-lived \\
         application would run out of descriptors after a few hundred sessions, and the \\
         symptom — the window stopped accepting input — points nowhere near this.",
        before,
        pty_fds()
    );
}
