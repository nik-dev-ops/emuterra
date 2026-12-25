//! The chain's intermediate sessions are closed with the target.
//!
//! ## Why this file is **alone**
//!
//! The claim is about the **file-descriptor count of the process**, and the
//! count is a **process-wide** number: the other tests of the binary would
//! open and close descriptors of their own and the measurement would be of
//! them. So this test is in a binary of its own, with one test in it.
//!
//! The method is `ci/fd-loop.py`'s: the count is read from the **operating
//! system** (`/proc/self/fd`), not from a counter this program keeps — a
//! counter would be the program reporting on itself.
//!
//! **Unix only**: the count is `/proc/self/fd` here, and on Windows it is the
//! handle count, which needs `windows-sys` and `unsafe` (and this crate
//! forbids `unsafe`). The test **skips** with that reason rather than
//! pretending to have measured something.

// The module and the imports are **Unix only**: on Windows the test below is
// the skip, and a module nothing uses would warn about its own imports.
#[cfg(unix)]
mod support;

#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use emuterra_core::{connect_chain, WindowSize};

#[cfg(unix)]
use support::{Decider, Fixture, Provider};

/// The count of **TCP sockets** this process has open.
///
/// The sockets and not all the descriptors: the runtime that services the
/// connection is **parked for ever** by design (`connect.rs`'s module docs
/// say so — it is the runtime that keeps `russh`'s sessions alive), and it
/// holds an event descriptor for as long as the process lives. The claim is
/// about the **sessions**, and the sessions are **TCP** sockets.
///
/// TCP and not every socket: when the build enables `tokio`'s `signal`
/// feature (the command line asks for it, and a workspace build unifies the
/// features, as `ci/test.sh` does), each runtime also holds a **Unix** socket —
/// the pipe its signal driver listens on — for as long as the runtime lives.
/// That socket is not a session, and counting it made this test fail only in
/// the suite's build (6 against a baseline of 5) and never per package.
#[cfg(unix)]
fn sockets() -> usize {
    // The inodes of the TCP sockets (`/proc/net/tcp` and `tcp6`: the inode is
    // the tenth column); an fd's `socket:[inode]` link names the same number.
    let mut tcp = std::collections::HashSet::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = std::fs::read_to_string(table) {
            for line in text.lines().skip(1) {
                if let Some(inode) = line.split_whitespace().nth(9) {
                    tcp.insert(inode.to_string());
                }
            }
        }
    }
    std::fs::read_dir("/proc/self/fd")
        .expect("the descriptor directory is readable on Linux")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            std::fs::read_link(entry.path())
                .map(|target| {
                    let target = target.to_string_lossy().into_owned();
                    target
                        .strip_prefix("socket:[")
                        .and_then(|rest| rest.strip_suffix(']'))
                        .map(|inode| tcp.contains(inode))
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        })
        .count()
}

/// The chain's hops are closed with the target: the count comes back to its
/// baseline.
#[cfg(unix)]
#[test]
fn closing_the_target_closes_every_intermediate_session() {
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let fixture = Fixture::new("descriptors", &runtime);

    let baseline = sockets();
    let chain = fixture.chain(5).expect("the chain is valid");
    let provider = Arc::new(Provider {
        decider: Arc::new(Decider),
        passphrase: None,
    });
    let session =
        connect_chain(chain, WindowSize::default(), provider).expect("the chain connects");

    let during = sockets();
    assert!(
        during > baseline,
        "the chain must hold open the sessions of its hops: {baseline} → {during}"
    );

    // The session ends: the hops are disconnected with it.
    drop(session);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut after = sockets();
    while after > baseline && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        after = sockets();
    }
    assert_eq!(
        after, baseline,
        "the intermediate sessions must be closed with the target: {baseline} → {after}"
    );
}

/// The same claim, on a platform whose descriptor count this file cannot
/// read.
///
/// The test **skips** with the reason — a test that pretends to have measured
/// something is worse than a test that says it did not.
#[cfg(not(unix))]
#[test]
fn closing_the_target_closes_every_intermediate_session() {
    eprintln!(
        "skipped: the descriptor count is `/proc/self/fd` on Unix, and the Windows \
         handle count needs `windows-sys` and `unsafe` (which this crate forbids)"
    );
}
