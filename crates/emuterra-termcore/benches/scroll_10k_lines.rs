//! The design's `scroll_10k_lines`: **scrolling through 10 000 lines in under 1000
//! µs**. **Scrolling through 10 000 lines in under 1000 µs**.
//!
//! ## What is timed, in the units the row uses
//!
//! **Ten thousand one-line scrolls** — the shape a wheel, a `Page Up` held down or
//! `scroll_10k_lines`'s own name describes: the viewport travels ten thousand
//! lines, one notch at a time, and the benchmark reports **µs for the whole
//! journey**. `Throughput::Elements(LINES)` is on the group, so criterion also
//! prints the per-line cost beside it.
//!
//! ## Why the journey and not one jump
//!
//! An earlier version of this file timed `scroll_to_bottom()` followed by a single
//! `scroll_by(10_000)` and reported **0.42 ns** — a number under a nanosecond for
//! a row whose bound is a thousand microseconds, which is the shape of a
//! benchmark that is not measuring what its name says. The reason is arithmetic
//! and not a fault in the grid: `Grid::scroll_by` moves a **viewport index**
//! (`viewport_top.saturating_add(lines)` clamped to the history), so one call
//! across ten thousand lines and one call across ten cost the same, and the
//! row's "10 000 lines" bought the benchmark nothing. The claim the row makes —
//! *travelling a long history is cheap* — is only testable by travelling it.
//!
//! The index design stays the point of the number: ten thousand notches are ten
//! thousand index moves and nothing else, so the figure is **µs and not seconds**,
//! and a change that made a notch touch a cell would show as a five-order jump
//! here. What it does not measure is drawing — that is
//! `render_200x100_cells`'s half, and it is not here.
//!
//! ## The batch size is asserted, because a scroll can be a no-op and still print
//!
//! The journey's other failure mode is the quiet one: a loop that scrolls off the
//! end of the history moves nothing, does no work, and still reports a time. (The
//! first cut of this bench passed `-(LINES as i64)` from `0`, which is
//! `saturating_sub(10_000)` on zero — a no-op with a number under it.) So the
//! routine counts the notches that **moved** the viewport and the count is
//! asserted to be the whole batch, before the timing and inside it. A notch that
//! stops moving is now a failing benchmark and not a fast one.

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use emuterra_termcore::Terminal;

/// The number the plan and `docs/budgets.md` name — and the **batch** the
/// routine is asserted to travel.
const LINES: usize = 10_000;

/// The rows the terminal shows. The history has to be `LINES` deep **on top of**
/// these, or the last notches of the journey fall off the end of the history and
/// the batch is quietly shorter than its name.
const ROWS: u16 = 50;

/// A terminal whose scrollback holds at least `LINES` lines.
///
/// `LINES + ROWS` lines are fed so that the history below the live screen is
/// `LINES` deep: the journey then has somewhere to go.
fn a_terminal_with_l_lines_of_history() -> Terminal {
    let mut term = Terminal::new(120, ROWS);
    let mut input: Vec<u8> = Vec::with_capacity((LINES + 2 * ROWS as usize) * 38);
    for i in 0..LINES + 2 * ROWS as usize {
        input.extend_from_slice(format!("line {i:>6} the quick brown fox\n").as_bytes());
    }
    term.advance(&input);
    term
}

/// One journey through the history: home to the bottom, then **`LINES` one-line
/// notches**, and the number of them that actually moved the viewport.
///
/// The count is the batch size; the caller asserts it.
fn scroll_through_the_history(term: &mut Terminal) -> usize {
    let grid = term.grid_mut();
    grid.scroll_to_bottom();
    let mut moved = 0;
    for _ in 0..LINES {
        // **Positive scrolls back**: `viewport_top` counts the distance from the
        // live bottom, so `+1` moves into the history and `-1` towards the
        // bottom.
        if grid.scroll_by(1) {
            moved += 1;
        }
    }
    std::hint::black_box(moved)
}

fn scroll_10k_lines(c: &mut Criterion) {
    // Built **once**: filling the history is `parse_10mb`'s job, and timing it
    // here would measure `advance` — and `iter_batched`'s setup lands inside the
    // per-iteration figure, which is how this row once reported a third of a
    // millisecond for the whole setup.
    let mut term = a_terminal_with_l_lines_of_history();

    // The premise, twice: the history is deep enough, and one full journey
    // really does move by the whole batch. The second is the assertion that
    // keeps the timed loop honest.
    assert!(
        term.grid().scrollback_len() >= LINES,
        "only {} lines in the scrollback, so a 10 000-line scroll would be a shorter one \
         and the benchmark would pass for the wrong reason",
        term.grid().scrollback_len()
    );
    assert_eq!(
        scroll_through_the_history(&mut term),
        LINES,
        "the first journey did not travel the batch the row names"
    );

    let mut group = c.benchmark_group("scroll_10k_lines");
    group.throughput(Throughput::Elements(LINES as u64));
    group.bench_function("scroll_10k_lines", |b| {
        b.iter(|| {
            let moved = scroll_through_the_history(&mut term);
            // **Inside** the timed run: a batch that quietly stopped travelling
            // is a failing benchmark, not a fast one. The compare is two integers
            // against a loop of ten thousand, so it is not what this measures.
            assert_eq!(moved, LINES, "the scroll did not travel its 10 000 notches");
            moved
        });
    });
    group.finish();
}

criterion_group!(benches, scroll_10k_lines);
criterion_main!(benches);
