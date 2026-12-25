//! The **real** `htop` output, replayed into the grid.
//!
//! ## Why a capture and not a hand-written sequence
//!
//! Because the defect is in the **combination**: `htop` enters the alternate
//! screen, sets a scroll region that is *not* the whole screen, and then
//! scrolls that region down with `CSI n T`. A hand-written sequence proves
//! one of those; the capture proves that a real program sends them and that
//! the result is the screen `htop` meant to draw.
//!
//! The fixture is `tests/fixtures/htop/htop-120x40.bin` — the first 110 706
//! bytes of `htop 3.4.1`'s own output on a 120×40 pty. Its README says how
//! it was captured and trimmed.
//!
//! ## What it used to do
//!
//! It **panicked the grid**:
//!
//! ```text
//! thread 'main' panicked at crates/emuterra-termcore/src/grid.rs:2118:19:
//! removal index (is 38) should be < len (is 38)
//! ```
//!
//! The panic is in the grid, so it took the whole session's output with it.

use emuterra_termcore::Terminal;

/// The fixture's bytes.
fn capture() -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/htop/htop-120x40.bin");
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The text of every visible row, with the trailing spaces cut.
fn screen(t: &Terminal) -> Vec<String> {
    (0..t.grid().rows())
        .map(|r| t.grid().row_text(r).trim_end().to_string())
        .collect()
}

/// The fixture **reaches** the sequence that used to panic.
///
/// Without this the test below would still pass with a fixture that had been
/// trimmed one byte too early — and the defect it exists for would be gone
/// from the proof without anybody noticing.
#[test]
fn the_capture_reaches_the_scroll_that_used_to_panic() {
    let bytes = capture();
    let sd = bytes
        .windows(4)
        .position(|w| w == b"\x1b[4T")
        .expect("the capture holds the `CSI 4 T` (`SD`) that used to panic the grid");
    // The region it scrolls is **not** the whole screen — that is what made
    // the old code run off the end of the vector.
    let region = &bytes[sd.saturating_sub(32)..sd];
    assert!(
        region.windows(8).any(|w| w == b"\x1b[23;39r"),
        "the region in force before the `SD` is not the one the capture had: {:?}",
        String::from_utf8_lossy(region)
    );
}

/// The capture does not panic, and the screen it leaves behind is **htop's**.
///
/// The expectations are written out by hand from what `htop` draws:
///
/// * row 1 is empty (its top margin),
/// * rows 2 to 9 hold the **CPU meters** — one per core, each a bar in
///   brackets and a percentage,
/// * row 10 holds the **memory** bar and the task count,
/// * row 11 the **swap** bar and the load average,
/// * row 12 the uptime,
/// * row 14 the panel's tabs (`[Main] [I/O]`),
/// * row 15 the **process table's** header (`PID USER … Command`),
/// * rows 16 to 39 hold the processes, and
/// * row 40 — the **last** row — holds the `F1 … F10` footer.
#[test]
fn the_captured_htop_output_draws_the_layout_htop_intended() {
    let mut t = Terminal::new(120, 40);
    t.advance(&capture());

    let rows = screen(&t);

    assert_eq!(rows[0], "", "htop's top margin is gone: {:?}", rows[0]);

    // The CPU meters: one per core, each a bar in brackets and a percentage.
    for (i, row) in rows[1..9].iter().enumerate() {
        let core = i.to_string();
        assert!(
            row.contains(&format!("{core}[")),
            "the CPU meter of core {core} is not on row {}: {row:?}",
            i + 2
        );
        assert!(
            row.contains('%'),
            "the CPU meter of core {core} has no percentage: {row:?}"
        );
    }

    // The memory bar and the task count.
    assert!(
        rows[9].starts_with("  Mem["),
        "the memory bar is not on row 10: {:?}",
        rows[9]
    );
    assert!(
        rows[9].contains("Tasks:"),
        "the task count is not on row 10: {:?}",
        rows[9]
    );

    // The swap bar and the load average.
    assert!(
        rows[10].starts_with("  Swp["),
        "the swap bar is not on row 11: {:?}",
        rows[10]
    );
    assert!(
        rows[10].contains("Load average:"),
        "the load average is not on row 11: {:?}",
        rows[10]
    );

    assert!(
        rows[11].contains("Uptime:"),
        "the uptime is not on row 12: {:?}",
        rows[11]
    );

    // The panel's tabs.
    assert_eq!(
        rows[13].trim(),
        "[Main] [I/O]",
        "htop's panel tabs are not on row 14: {:?}",
        rows[13]
    );

    // The process table's header.
    assert!(
        rows[14].starts_with("    PID USER"),
        "the process table's header is not on row 15: {:?}",
        rows[14]
    );
    assert!(
        rows[14].contains("Command"),
        "the process table's header has no `Command` column: {:?}",
        rows[14]
    );

    // The processes themselves.
    assert!(
        rows[15..39].iter().any(|r| !r.is_empty()),
        "the process table is empty: {:?}",
        &rows[15..39]
    );

    // The footer, on the **last** row.
    assert!(
        rows[39].starts_with("F1Help"),
        "htop's footer is not on the last row: {:?}",
        rows[39]
    );
    for key in [
        "F2Setup", "F3Search", "F4Filter", "F5Tree", "F6SortBy", "F9Kill", "F10Quit",
    ] {
        assert!(
            rows[39].contains(key),
            "the footer's `{key}` is missing from the last row: {:?}",
            rows[39]
        );
    }
}

/// The capture **is** the alternate screen, and the primary screen is not
/// touched by it.
///
/// `htop` draws on the alternate screen, so what is on the screen while it
/// runs is **its** screen — and the shell's own screen is still there when
/// it leaves.
#[test]
fn the_capture_is_drawn_on_the_alternate_screen() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"the shell's own line\r\n");
    t.advance(&capture());

    let rows = screen(&t);
    assert!(
        rows[1].contains('['),
        "the capture did not reach the screen: {:?}",
        rows[1]
    );

    t.advance(b"\x1b[?1049l");
    let rows = screen(&t);
    assert!(
        rows[0].starts_with("the shell's own line"),
        "the shell's own screen was not restored: {:?}",
        rows[0]
    );
}
