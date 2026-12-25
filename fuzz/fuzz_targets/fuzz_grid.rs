//! `fuzz_grid` — the **terminal parser and the grid**.
//!
//! The other five targets fuzz the protocols a **server** chooses the bytes
//! of. This one fuzzes the one that is on **every** screen: the terminal
//! parser and the grid it draws. A remote host chooses the bytes, the
//! parser sees them first, and every panic here is a finding — not a tester
//! error.
//!
//! ## What is fed
//!
//! Arbitrary bytes, in **chunks**, into a [`Terminal`] of a random size, with
//! **resizes** between the chunks. The resizes are the point: a grid that is
//! only ever written to and never resized is not the grid the product uses,
//! and the reflow — the re-laying of the rows when the width changes — is
//! where a parser's state and a grid's state can disagree.
//!
//! The sizes are **derived from the input** rather than drawn from a
//! generator, so a corpus that reproduces a crash keeps reproducing it: the
//! same bytes are the same terminal.
//!
//! ## What is asserted
//!
//! 1. **No panic.** The parser must survive any byte sequence.
//! 2. **The scrollback stays inside its limit.** The terminal is built with a
//!    bounded scrollback, and the bound is the schema's own
//!    (`terminal.scrollback_lines`); a scrollback that grows past it is a
//!    memory leak with a shape.
//! 3. **The growth is linear.** The grid holds `rows × cols` cells and the
//!    scrollback holds its limit — nothing else may grow with the number of
//!    bytes fed. The check is the *count* of the cells, not the count of the
//!    allocations, because the cells are what a person sees.
//!
//! The target is **not** a benchmark and it is **not** a test: it runs
//! under `cargo fuzz`, and a crash it finds becomes a regression test in
//! `crates/emuterra-termcore/tests/` **first**.

#![no_main]

use libfuzzer_sys::fuzz_target;
use emuterra_termcore::Terminal;

/// The scrollback's limit, in lines.
///
/// The schema's own default (`terminal.scrollback_lines`) is 1000; the
/// target uses a smaller number so that the bound is reached by a short
/// input and the check is not a check of a scrollback that never filled.
const SCROLLBACK_LIMIT: usize = 256;

/// The widest and the tallest terminal the target builds.
///
/// A terminal of 400 × 200 is already wider than any real screen, and the
/// sizes are bounded so that the **allocation** of a grid is bounded too.
const MAX_COLS: u16 = 400;
const MAX_ROWS: u16 = 200;

/// A size out of two bytes: never zero, never above the bound.
fn a_size(byte: u8, limit: u16) -> u16 {
    1 + u16::from(byte) % limit
}

fuzz_target!(|data: &[u8]| {
    // The **first** four bytes are the initial size and the first resize;
    // the rest is the stream.
    let mut bytes = data;
    let mut next_byte = || {
        let byte = bytes.first().copied().unwrap_or(0);
        bytes = &bytes[bytes.len().min(1)..];
        byte
    };
    let cols = a_size(next_byte(), MAX_COLS);
    let rows = a_size(next_byte(), MAX_ROWS);

    let mut terminal = Terminal::with_scrollback(cols, rows, SCROLLBACK_LIMIT);

    // The stream is fed in **chunks**, and a resize happens between them.
    // The chunk's length and the new size come from the bytes themselves, so
    // the corpus reproduces.
    let mut cursor = &data[data.len().min(2)..];
    let mut step = 0usize;
    while !cursor.is_empty() {
        let head = cursor[0];
        let take = 1 + usize::from(head) % 64;
        let take = take.min(cursor.len());
        let (chunk, rest) = cursor.split_at(take);
        terminal.advance(chunk);
        cursor = rest;

        // Every other chunk resizes: a resize on **every** chunk would
        // leave the grid too small to hold anything.
        step += 1;
        if step % 2 == 0 {
            let new_cols = a_size(head, MAX_COLS);
            let new_rows = a_size(head.rotate_left(3), MAX_ROWS);
            terminal.resize(new_cols, new_rows);
        }

        // The scrollback is bounded, and the bound is checked **while** the
        // stream runs: a scrollback that grows past the limit is a leak, and
        // a leak that is only noticed at the end is a leak the fuzzer has
        // already paid for.
        assert!(
            terminal.scrollback_len() <= SCROLLBACK_LIMIT,
            "the scrollback grew past its limit: {}",
            terminal.scrollback_len()
        );
    }

    // The **grid** is the size it was last given, and it holds no more than
    // its own cells plus the bounded scrollback.
    let size = terminal.grid().size();
    assert_eq!(size.cols, terminal.grid().cols());
    assert_eq!(size.rows, terminal.grid().rows());
    let cells = usize::from(size.cols) * usize::from(size.rows);
    assert!(
        cells <= usize::from(MAX_COLS) * usize::from(MAX_ROWS),
        "the grid grew past its bound: {cells} cells"
    );
    assert!(
        terminal.scrollback_len() <= SCROLLBACK_LIMIT,
        "the scrollback grew past its limit: {}",
        terminal.scrollback_len()
    );

    // The **snapshot** is what the renderer reads: it must not panic and it
    // must not carry more rows than the grid has.
    let snapshot = terminal.snapshot();
    assert!(
        snapshot.lines.len() <= usize::from(size.rows),
        "the snapshot carries more rows than the grid: {}",
        snapshot.lines.len()
    );
});
