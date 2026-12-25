//! The pump of a pane has a **time budget**, so a flooded pane cannot keep the
//! window's tick (the socket's requests, the keys, the frame) waiting.

use crate::shell_ready;

use std::time::{Duration, Instant};

use emuterra_ui::session::Session;

/// A deadline that has passed reads nothing, and the bytes are still there for the next frame.
#[test]
fn an_expired_deadline_reads_nothing_and_loses_nothing() {
    let mut session = Session::spawn_local(80, 24).expect("a local shell");
    shell_ready::wait_for_shell_ready("the local pump-budget shell", || {
        let _ = session.pump();
        let grid = session.terminal().grid();
        (0..grid.rows()).any(|row| !grid.row_text(row).trim().is_empty())
    });
    session
        .write_input(b"echo pump-budget-marker\r\n")
        .expect("the shell takes the line");
    // Let the shell answer: the bytes wait in the transport's queue.
    std::thread::sleep(Duration::from_millis(1500));
    let past = Instant::now()
        .checked_sub(Duration::from_millis(5))
        .expect("the clock is past 5 ms");
    assert_eq!(
        session.pump_until(Some(past)).expect("a pump"),
        0,
        "a pump past its deadline read bytes"
    );
    assert!(
        session.pump().expect("a pump") > 0,
        "the bytes were lost by the expired pump"
    );
}

/// A flood (`yes`) is read in slices of the budget, not all at once: one pump with a 5 ms budget
/// returns in well under what the old byte bound (a megabyte per pane) cost in a debug build.
#[cfg(unix)]
#[test]
fn a_flooded_pane_is_pumped_within_its_budget() {
    let mut session = Session::spawn_local(80, 24).expect("a local shell");
    shell_ready::wait_for_shell_ready("the local pump-budget shell", || {
        let _ = session.pump();
        let grid = session.terminal().grid();
        (0..grid.rows()).any(|row| !grid.row_text(row).trim().is_empty())
    });
    session.write_input(b"yes\n").expect("the flood starts");
    std::thread::sleep(Duration::from_millis(1500));
    let mut worst = Duration::ZERO;
    let mut read = 0;
    for _ in 0..20 {
        let started = Instant::now();
        read += session
            .pump_until(Some(started + Duration::from_millis(5)))
            .expect("a pump");
        worst = worst.max(started.elapsed());
    }
    assert!(read > 0, "the flood was not read at all");
    assert!(
        worst < Duration::from_millis(100),
        "one pump with a 5 ms budget took {worst:?}"
    );
    session.write_input(b"\x03").ok();
}
