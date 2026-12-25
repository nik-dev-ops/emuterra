//! A panic in the thread that **serves** a session.
//!
//! ## The defect this file is about
//!
//! `SyncSession` runs the channel on a thread of its own. A panic in that
//! thread used to end the session **silently**: the queue's sender was
//! dropped, the reader saw the end of the stream, and the window showed a
//! session that was dead and healthy at the same time — a tab that looked
//! alive and would never say anything again.
//!
//! The `catch_unwind` at the top of the driver's thread turns the panic into a
//! **fault**, and a fault is a fact the window can be told.
//!
//! ## Why the panic is **injected**
//!
//! Because a real server that panics on demand does not exist, and a test that
//! cannot produce the failure it is about proves nothing. The injection is the
//! test-support twin of the real driver: the same thread, the same queue and
//! the **same** `catch_unwind` — so the catch under test is the one the
//! product runs, and not a copy of it that only the test knows about.

use std::time::{Duration, Instant};

use emuterra_sshcore::sync_session::SyncSession;

/// How long the fault may take to arrive.
///
/// A **bound** and not a wait: the loop below returns as soon as the fault is
/// there, and this is what it gives up after.
const FAULT_BOUND: Duration = Duration::from_secs(10);

/// A driver that panicked is reported as a **fault**, not as the end of the
/// stream.
///
/// The two are different facts and the reader has to be able to tell them
/// apart: "the remote closed the channel" is ordinary, and "the code that
/// served this session fell over" is a defect of this program.
#[test]
fn a_panicking_driver_is_reported_as_a_fault() {
    let mut session = SyncSession::panicking_driver("the driver fell over");
    let mut buf = [0u8; 64];

    // The fault travels down the queue, so a **read** is what brings it in.
    let deadline = Instant::now() + FAULT_BOUND;
    while session.fault().is_none() && Instant::now() < deadline {
        let _ = session.read(&mut buf);
        std::thread::sleep(Duration::from_millis(2));
    }

    assert_eq!(
        session.fault(),
        Some("it panicked: the driver fell over"),
        "the panic is reported with its own words, and the reason names that it \
         was a panic"
    );
}

/// After the fault, the session answers the **end of the stream**.
///
/// Not `WouldBlock` for ever: the bytes will never come again — the thread
/// that would have sent them is gone — and a window that polls a dead session
/// for ever spends its frame doing nothing. The **fault** is asked for
/// separately, so the end of the stream and the reason for it are two facts
/// and not one.
#[test]
fn after_the_fault_the_session_answers_the_end_of_the_stream() {
    let mut session = SyncSession::panicking_driver("the driver fell over");
    let mut buf = [0u8; 64];

    let deadline = Instant::now() + FAULT_BOUND;
    while session.fault().is_none() && Instant::now() < deadline {
        let _ = session.read(&mut buf);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        session.fault().is_some(),
        "the fault never arrived, so the rest of this test would be about nothing"
    );

    let read = session
        .read(&mut buf)
        .expect("a read after a fault is not an error");
    assert_eq!(
        read, 0,
        "the stream is over — the thread that would have sent more bytes is gone"
    );
}
