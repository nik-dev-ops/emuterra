//! The hot tier's **measurement**: what a pane filled by `seq 1 50000` holds.
//!
//! ```text
//! cargo run --release --example scrollback_hot_measure -p emuterra-termcore
//! ```
//!
//! It prints the bytes the history holds for several hot-line counts, the
//! bytes one hot `Line` costs (the slope between two counts), the size of a
//! `Cell` and the number of cells in a hot line of an 80-column grid.

use emuterra_termcore::{Cell, Limits, Terminal};

/// The history's bytes after `seq 1 50000` at 80x24 with `hot` hot lines.
fn filled(hot: usize) -> (usize, usize, usize) {
    let mut term = Terminal::with_limits(
        80,
        24,
        Limits {
            scrollback: 50_000,
            scrollback_hot_lines: hot,
            ..Limits::default()
        },
    );
    let packet: String = (1..=50_000).map(|i| format!("{i}\r\n")).collect();
    term.advance(packet.as_bytes());
    let sb = term.scrollback();
    let cells = sb
        .get(sb.len() - 1)
        .map(|l| l.cells().len())
        .unwrap_or_default();
    (sb.memory_bytes(), sb.len(), cells)
}

fn main() {
    println!("size_of::<Cell>() = {}", std::mem::size_of::<Cell>());
    let (low, _, _) = filled(1);
    for hot in [1, 1_000, 2_000, 5_000, 20_000] {
        let (bytes, lines, cells) = filled(hot);
        println!(
            "hot_lines={hot:>6}  lines={lines}  scrollback_bytes={bytes}  ({:.2} MiB)  cells/hot line={cells}",
            bytes as f64 / 1048576.0
        );
    }
    let (big, _, _) = filled(20_000);
    println!(
        "bytes per hot line = {:.1}; blocks only (hot=1) = {low} bytes",
        (big - low) as f64 / 19_999.0
    );
}
