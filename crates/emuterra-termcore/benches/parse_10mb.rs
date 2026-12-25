//! The design's `parse_10mb`: **10 MB of VT output parsed in under 500 ms**. **10
//! MB of VT output parsed in under 500 ms**.
//!
//! ## Why the input is generated and not a fixture
//!
//! A golden fixture (`tests/fixtures/vt/`) records what a real program sent. A
//! benchmark needs the opposite property: an input that is **the same every run**,
//! so the number means "this parser on this input" and not "whichever machine
//! generated it". A 10 MB fixture would also be 10 MB in git for one measurement.
//!
//! So the bytes are built here, deterministically, from the escape sequences a
//! busy session actually emits — SGR colour changes, relative cursor moves,
//! erases, text and newlines — and **nothing** from a recorded program. The mix
//! matters: a benchmark fed only printable text measures the fast path and would
//! pass for a parser that drops every escape sequence on the floor.
//!
//! ## What it is not
//!
//! It does not measure the renderer. `render_200x100_cells` is that, and it needs
//! a GPU device.

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use emuterra_termcore::Terminal;

/// The number the plan and `docs/budgets.md` name: 10 MB.
const TARGET_BYTES: usize = 10 * 1024 * 1024;

/// Built once, outside the timed function, so what is measured is parsing and
/// not `Vec::push`.
fn input() -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(TARGET_BYTES + 4096);
    let mut i = 0usize;
    while out.len() < TARGET_BYTES {
        i += 1;
        // A line the way a build log or a `ls --color` prints one: a bold header,
        // coloured text, a cursor-forward, an erase, a newline.
        out.extend_from_slice(format!("\x1b[1;34m{:>6}\x1b[0m ", i).as_bytes());
        out.extend_from_slice(b"\x1b[32mok\x1b[0m src/module");
        out.extend_from_slice(format!("_{}.rs\x1b[K\r\n", i % 97).as_bytes());
        out.extend_from_slice(b"\x1b[2C\x1b[1A\x1b[33m--\x1b[0m\r\n");
    }
    out.truncate(TARGET_BYTES);
    out
}

/// One pass, so criterion's own sampling measures a parse and not 100 of them.
fn parse_10mb(c: &mut Criterion) {
    let bytes = input();
    assert_eq!(
        bytes.len(),
        TARGET_BYTES,
        "the input must be exactly {TARGET_BYTES} B or the row's name lies"
    );
    assert!(
        bytes.windows(2).any(|w| w == b"\x1b["),
        "the input must contain escape sequences: a printable-only benchmark \\
         would pass for a parser that drops them"
    );

    let mut group = c.benchmark_group("parse_10mb");
    group.throughput(Throughput::Bytes(bytes.len() as u64));
    group.bench_function("parse_10mb", |b| {
        b.iter(|| {
            let mut term = Terminal::new(200, 50);
            term.advance(&bytes);
        });
    });
    group.finish();
}

criterion_group!(benches, parse_10mb);
criterion_main!(benches);
