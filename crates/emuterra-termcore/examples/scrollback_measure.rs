//! The scrollback's **measurement** — how much a million lines cost.
//!
//! It is an **example** and not a benchmark because the question is not "how
//! long does it take" but "how many **bytes** does it hold", and a benchmark's
//! answer is a time. The number the budget row
//! (`docs/budgets.md`'s `gui_scrollback_1m_lines`) is about is the **memory**,
//! so the program prints the process's own RSS as well.
//!
//! ```text
//! cargo run --release --example scrollback_measure -p emuterra-termcore
//! ```
//!
//! The **shipped** number comes from the window itself
//! (`emuterra-gui --scrollback-proof`), because the row is about the product
//! and not about a program that only does the one thing.

use std::time::Instant;

use emuterra_termcore::{Codec, Line, Scrollback, ScrollbackConfig};

/// The corpus: the fixtures, in the order they are read.
const FIXTURES: [&str; 12] = [
    "dmesg.txt",
    "systemctl-status.txt",
    "ip-addr.txt",
    "apt-upgrade.txt",
    "ping.txt",
    "ssh-verbose.txt",
    "word-rule.txt",
    "shell-script.sh",
    "cisco-show-interfaces.txt",
    "cisco-show-running-config.txt",
    "psql-session.txt",
    "perl-script.pl",
];

/// How many lines the corpus is repeated to.
const LINES: usize = 1_000_000;

/// The width of the grid the lines are written at.
const COLS: usize = 120;

/// How many of the newest lines stay as plain rows.
const HOT: usize = 20_000;

/// The process's own RSS, in bytes — `None` where the platform cannot say.
fn rss() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}

/// The corpus, as lines.
fn corpus() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/syntax");
    let mut lines = Vec::new();
    for name in FIXTURES {
        let text = std::fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("{} must be readable: {e}", dir.join(name).display()));
        for line in text.lines() {
            lines.push(line.to_string());
        }
    }
    lines
}

/// The corpus as grid rows.
fn rows(lines: &[String]) -> Vec<Line> {
    lines
        .iter()
        .map(|text| {
            let mut line = Line::blank(COLS);
            for (i, ch) in text.chars().take(COLS).enumerate() {
                line.set_char(i as u16, ch);
            }
            line
        })
        .collect()
}

/// The bytes a plain `Vec<Line>` of the corpus would hold.
fn plain_bytes(rows: &[Line]) -> usize {
    rows.iter()
        .map(|line| std::mem::size_of_val(line.cells()))
        .sum()
}

/// Runs one shape and says what it cost.
fn measure(name: &str, rows: &[Line], codec: Codec, hot: usize, block: usize) {
    let before = rss();
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        limit: 0,
        hot_lines: hot,
        block_lines: block,
        memory_lines: 0,
        spill_dir: None,
        codec,
    });
    let started = Instant::now();
    for line in rows {
        scrollback.push(line.clone());
    }
    let elapsed = started.elapsed();
    let bytes = scrollback.memory_bytes();
    let after = rss();
    let delta = match (before, after) {
        (Some(b), Some(a)) => format!("{:>8.1} MiB", (a - b) as f64 / (1024.0 * 1024.0)),
        _ => format!("{:>8}", "-"),
    };
    println!(
        "{name:28} {:>10} lines  {:>12} B  {:>8.1} MiB  RSS {:>13}  {:>6.1} MiB/s",
        scrollback.len(),
        bytes,
        bytes as f64 / (1024.0 * 1024.0),
        delta,
        (scrollback.len() as f64 / 1_000_000.0) / elapsed.as_secs_f64(),
    );
}

fn main() {
    let lines = corpus();
    println!("corpus: {} lines of {} columns", lines.len(), COLS);
    let rows = rows(&lines);
    let repeated: Vec<Line> = (0..LINES).map(|i| rows[i % rows.len()].clone()).collect();
    println!(
        "plain rows would hold: {} B ({:.1} MiB) — the uncompressed layout",
        plain_bytes(&repeated),
        plain_bytes(&repeated) as f64 / (1024.0 * 1024.0)
    );
    measure("run-diff, no compression", &repeated, Codec::None, HOT, 256);
    measure("run-diff + deflate", &repeated, Codec::Deflate, HOT, 256);
    measure(
        "run-diff + deflate (16)",
        &repeated,
        Codec::Deflate,
        HOT,
        16,
    );
    measure(
        "run-diff + deflate (4096)",
        &repeated,
        Codec::Deflate,
        HOT,
        4096,
    );
    measure(
        "run-diff + deflate (hot 0)",
        &repeated,
        Codec::Deflate,
        0,
        256,
    );
}
