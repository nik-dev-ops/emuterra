//! The measurement of the search: **today's** row list against the new engine.
//!
//! ## Why this file is here
//!
//! The question: *how long does a search of a
//! million lines take today, and after the engine's reverse iterator?* The
//! answer is a number, and a number is only worth what the command behind it
//! is worth — so both measurements are made here, on the **same** terminal, in
//! the same process, and printed.
//!
//! ## What is measured
//!
//! * **Today** — the window's own search: `searchable_rows` builds **every**
//!   row of the history as a `String` (a million of them), and
//!   `matches_in_back` scans the newest `cap` of them.
//! * **The engine** — the same pattern, read over the same text in slices of
//!   `ui.search_block_rows` (1000) rows, with nothing built but the text of
//!   the rows being read.
//!
//! The two are not the same question, and the difference is the point: today's
//! search pays for the **whole** history before it answers anything, and the
//! engine pays for the rows it reads.
//!
//! ## The bound
//!
//! The bound is asserted **in a release build only** — `ci/test.sh` builds the
//! workspace's own crates at `opt-level = 0`, and holding a release bound
//! against a debug build means deleting the assertion rather than raising it.
//! In a debug build the measurement is still printed.

use std::time::{Duration, Instant};

use emuterra_termcore::{onlcr, SearchQuery, Searcher, Terminal};

// The row-level path is **gone from the product** — the window reads the history
// through the engine now — but the measurement needs it, because the measurement
// is the comparison between the two. So the old implementation lives **here**,
// in the test that measures it, and nowhere else.
//
// The two functions are the code as it was, unchanged: a copy that was
// "improved" would not measure what the window used to do.
// ---------------------------------------------------------------------------

/// Every row a search may read, in one list: the scrollback's lines **oldest
/// first**, then the live screen's rows.
///
/// The old implementation, verbatim.
pub fn searchable_rows(grid: &emuterra_termcore::Grid) -> Vec<String> {
    let mut rows = Vec::with_capacity(grid.scrollback_len() + usize::from(grid.rows()));
    if grid.scrollback_len() > 0 {
        rows.extend(
            grid.scrollback_text()
                .split('\n')
                .map(|line| line.trim_end().to_string()),
        );
    }
    for row in 0..grid.rows() {
        rows.push(grid.row_text(row).trim_end().to_string());
    }
    rows
}

/// The rows that hold `needle`, **newest first**, reading no more than `cap` rows.
///
/// The old implementation, verbatim.
pub fn matches_in_back(rows: &[String], needle: &str, cap: usize) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    let needle = needle.to_lowercase();
    rows.iter()
        .rev()
        .take(cap)
        .enumerate()
        .filter(|(_, row)| row.to_lowercase().contains(&needle))
        .map(|(from_end, _)| rows.len() - 1 - from_end)
        .collect()
}

/// The needle: one of the corpus' twelve templates holds it.
const NEEDLE: &str = "error";

/// How many rows one step reads — the schema's `ui.search_block_rows`.
///
/// The number is written out here because **this crate cannot read the
/// schema**: `emuterra-ui`'s tests do not depend on `emuterra-session`, and
/// the value is fixed here. The window itself reads the setting; this
/// file measures the engine.
const BLOCK_ROWS: usize = 1000;

/// How many lines the history holds.
///
/// A million in a release build, a hundred thousand in a debug one: the
/// measurement is the same measurement, and a debug build would spend minutes
/// on a number nobody reads.
fn corpus_lines() -> usize {
    if cfg!(debug_assertions) {
        100_000
    } else {
        1_000_000
    }
}

/// The bound on the slowest single step, in milliseconds.
///
/// **Measured, not chosen**: the slowest step was 3.24 ms over five runs of a
/// million lines (4.68 ms on a cold first run), and the bound is 15 ms.
const SLOWEST_STEP_BOUND_MS: u128 = 15;

/// A terminal with `count` lines of the corpus in its history.
fn terminal_with(count: usize) -> Terminal {
    let mut term = Terminal::with_scrollback(120, 24, count + 1000);
    let corpus = onlcr(&emuterra_ui::session::scrollback_corpus(0, count));
    term.advance(corpus.as_bytes());
    term
}

/// Today's search: the whole row list, then the capped scan.
fn today(grid: &emuterra_termcore::Grid, cap: usize) -> (Duration, usize) {
    let started = Instant::now();
    let rows = searchable_rows(grid);
    let found = matches_in_back(&rows, NEEDLE, cap).len();
    (started.elapsed(), found)
}

/// The engine: the same text, read in slices.
fn engine(grid: &emuterra_termcore::Grid, cap: usize) -> (Duration, Duration, usize) {
    let compiled = SearchQuery {
        pattern: NEEDLE.to_string(),
        ..SearchQuery::default()
    }
    .compile()
    .expect("the pattern compiles");
    let mut searcher = Searcher::new(grid, compiled, cap);
    let started = Instant::now();
    let mut slowest = Duration::ZERO;
    loop {
        let step = Instant::now();
        let progress = searcher.step(grid, BLOCK_ROWS);
        let took = step.elapsed();
        if took > slowest {
            slowest = took;
        }
        if progress.done {
            break;
        }
    }
    (started.elapsed(), slowest, searcher.matches().len())
}

#[test]
fn a_million_lines_are_searched_inside_its_bound() {
    let count = corpus_lines();
    let term = terminal_with(count);
    let grid = term.grid();

    let (today_time, today_found) = today(grid, count);
    let (engine_time, slowest, engine_found) = engine(grid, count);

    eprintln!(
        "{count} lines — today: {today_time:?} ({today_found} rows), \
         the engine: {engine_time:?} ({engine_found} matches), \
         the slowest step: {slowest:?}"
    );

    assert!(
        engine_found >= today_found,
        "the engine finds every occurrence ({engine_found}) and today's \
         row-level search finds one per row ({today_found})"
    );
    assert!(
        engine_found > 0,
        "the corpus really does hold the needle: {engine_found} matches"
    );

    if !cfg!(debug_assertions) {
        assert!(
            slowest.as_millis() <= SLOWEST_STEP_BOUND_MS,
            "the slowest step took {slowest:?}, and a step has to fit in a frame \
             "
        );
    }
}

#[test]
fn the_scan_stops_at_the_cap_so_a_huge_scrollback_cannot_stall_the_window() {
    // The cap is what keeps that from being possible, and it counts from the **newest**
    // end, which is where a person's match is.
    let many: Vec<String> = (0..500)
        .map(|i| {
            if i == 0 {
                "hit".to_string()
            } else {
                format!("row {i}")
            }
        })
        .collect();
    assert!(
        matches_in_back(&many, "hit", 10).is_empty(),
        "a match further back than the cap is not found — and saying so is the cap's job"
    );
    let newest: Vec<String> = (0..500)
        .map(|i| {
            if i == 499 {
                "hit".to_string()
            } else {
                format!("row {i}")
            }
        })
        .collect();
    assert_eq!(
        matches_in_back(&newest, "hit", 10),
        vec![499],
        "and the newest rows are read, because that is where the search starts"
    );
    // Never more than `cap` answers, however many rows match.
    let all: Vec<String> = vec!["hit".to_string(); 500];
    assert_eq!(
        matches_in_back(&all, "hit", 7).len(),
        7,
        "the answer is bounded by the cap even when every row matches"
    );
    // A cap of zero reads nothing at all, which is a legal answer rather than an
    // accidental "no limit".
    assert!(matches_in_back(&all, "hit", 0).is_empty());
}

#[test]
fn the_rows_a_search_reads_are_the_history_and_the_screen_in_one_list() {
    let mut terminal = emuterra_termcore::Terminal::new(20, 3);
    for i in 0..5 {
        terminal.advance(format!("row {i}\r\n").as_bytes());
    }
    let grid = terminal.grid();
    let rows = searchable_rows(grid);

    assert_eq!(
        rows.len(),
        grid.scrollback_len() + usize::from(grid.rows()),
        "the list is the history and then the screen, oldest first"
    );
    assert_eq!(rows[0], "row 0", "the oldest line is the first entry");
    assert_eq!(
        rows[grid.scrollback_len()],
        grid.row_text(0).trim_end(),
        "and the entry after the history is the screen's first row"
    );
    // The whole point of the list: the search reaches **into the history**, which is
    // what a scrollback search is for.
    assert_eq!(matches_in_back(&rows, "row 0", 100), vec![0]);
}

/// The default search covers the **whole** scrollback, and the scrollback's
/// default is 50 000 lines. This reads all of it, the way the window does
/// (`usize::MAX`), and holds every step to the frame.
#[test]
fn a_full_default_scrollback_is_read_in_steps_that_fit_a_frame() {
    let term = terminal_with(50_000);
    let grid = term.grid();
    let (total, slowest, found) = engine(grid, usize::MAX);
    eprintln!("50 000 lines, the whole scrollback: {total:?} in all, slowest step {slowest:?}, {found} matches");
    assert!(found > 0, "the corpus holds the needle");
    if !cfg!(debug_assertions) {
        assert!(
            slowest.as_millis() <= SLOWEST_STEP_BOUND_MS,
            "the slowest step took {slowest:?}"
        );
    }
}
