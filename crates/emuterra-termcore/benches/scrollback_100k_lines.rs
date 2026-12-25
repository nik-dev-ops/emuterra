//! The scrollback's **push throughput** — how fast a history fills.
//!
//! ## Why this benchmark exists
//!
//! Compression is not free, and a program that prints a million lines must not
//! pay a price nobody measured.
//!
//! ## What is timed
//!
//! The **push** of 100 000 lines into a real `Scrollback` — the encoding, the
//! block's closing and the compression — and nothing else. The corpus is built
//! **once**, outside the timed part, because building it is the other
//! benchmark's business.
//!
//! ## Why the number is not a budget row
//!
//! `docs/budgets.md` has no bound for this benchmark, so this is a
//! **measurement** and not a gate.

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use emuterra_termcore::{Line, Scrollback, ScrollbackConfig};

/// How many lines one iteration pushes.
const LINES: usize = 100_000;

/// The width of a row.
const COLS: usize = 120;

/// The corpus: rows of the kind of thing a terminal prints.
fn corpus() -> Vec<Line> {
    (0..256)
        .map(|i| {
            let mut line = Line::blank(COLS);
            let text = format!("[{i:>6}] service started: configuration loaded");
            for (col, ch) in text.chars().take(COLS).enumerate() {
                line.set_char(col as u16, ch);
            }
            line
        })
        .collect()
}

fn scrollback_push_100k_lines(c: &mut Criterion) {
    let rows = corpus();
    let mut group = c.benchmark_group("scrollback_100k_lines");
    group.throughput(Throughput::Elements(LINES as u64));
    group.bench_function("scrollback_100k_lines", |b| {
        b.iter(|| {
            let mut scrollback = Scrollback::new(ScrollbackConfig {
                limit: 0,
                hot_lines: 20_000,
                block_lines: 256,
                memory_lines: 0,
                spill_dir: None,
                codec: emuterra_termcore::Codec::Deflate,
            });
            for i in 0..LINES {
                scrollback.push(rows[i % rows.len()].clone());
            }
            assert_eq!(scrollback.len(), LINES);
        });
    });
    group.finish();
}

criterion_group!(benches, scrollback_push_100k_lines);
criterion_main!(benches);
