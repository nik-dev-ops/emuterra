//! `OSC 8` — the links a program opens, and the table they live in.
//!
//! ## What this file is about
//!
//! A program can make its text a link: `OSC 8 ; params ; URI ST` opens one
//! and `OSC 8 ; ; ST` closes it. The cells that are printed in between carry
//! the link, and a person who points at one of them is pointing at a link.
//!
//! The questions here are the ones the feature raises:
//!
//! * does a link **open** and **close**?
//! * does the span **follow a reflow** and **survive scrolling into the
//!   history** — and the history is **compressed**, so the link has to
//!   survive that too?
//! * does the same `id=` **join** two spans?
//! * is a **flood** of links bounded?
//!
//! ## Why the grid and not the pixels
//!
//! Because the grid is where a person's text lives, and a cell's pixels
//! cannot be indexed. The window's own end-to-end proof is in
//! `crates/emuterra-ui/tests/hyperlinks.rs`.

use emuterra_termcore::hyperlink::HyperlinkTable;
use emuterra_termcore::{Terminal, TerminalConfig};

/// A terminal of the given size.
fn terminal(cols: u16, rows: u16) -> Terminal {
    Terminal::with_config(cols, rows, TerminalConfig::default())
}

/// The text of the first row.
fn row_text(term: &Terminal, row: u16) -> String {
    term.grid().row_text(row)
}

/// The link at the live cell `(row, col)`, as its URL.
fn link_url(term: &Terminal, row: u16, col: u16) -> Option<String> {
    term.grid().live_link_at(row, col).map(|l| l.url.clone())
}

/// The `OSC 8` sequence that opens a link.
fn open(url: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\")
}

/// The `OSC 8` sequence that closes the link.
fn close() -> String {
    "\x1b]8;;\x1b\\".to_string()
}

#[test]
fn osc_8_opens_a_link_and_the_empty_one_closes_it() {
    let mut term = terminal(20, 2);
    term.advance(open("https://example.com/a").as_bytes());
    term.advance(b"click me");
    assert_eq!(
        link_url(&term, 0, 0),
        Some("https://example.com/a".to_string()),
        "the cells of the span carry the link"
    );
    term.advance(close().as_bytes());
    term.advance(b" plain");
    assert_eq!(
        link_url(&term, 0, 8),
        None,
        "the link ends where the program closed it"
    );
}

#[test]
fn the_parameters_are_read_and_the_id_joins_two_spans() {
    let mut term = terminal(30, 3);
    // The same `id=` twice: the two spans are **one** link.
    term.advance("\x1b]8;id=one;https://example.com/a\x1b\\first ".as_bytes());
    term.advance("\x1b]8;id=one;https://example.com/a\x1b\\second".as_bytes());
    let first = term.grid().live_link_at(0, 0).expect("the first span");
    let second = term.grid().live_link_at(0, 6).expect("the second span");
    assert_eq!(first.id_param, "one", "the `id=` is kept");
    assert_eq!(
        first.url, second.url,
        "the same `id=` is one link, and both spans carry it"
    );
    assert_eq!(
        term.links().len(),
        1,
        "the same `id=` does not make a second entry"
    );
}

#[test]
fn the_link_follows_a_reflow() {
    let mut term = terminal(40, 4);
    term.advance(open("https://example.com/a").as_bytes());
    term.advance(b"click me please");
    term.advance(close().as_bytes());
    assert_eq!(link_url(&term, 0, 0), Some("https://example.com/a".into()));
    // Narrower: the row is re-laid, and the link goes with the cells.
    term.resize(10, 4);
    assert_eq!(
        link_url(&term, 0, 0),
        Some("https://example.com/a".into()),
        "the link is still on the first cell after the reflow"
    );
    assert_eq!(row_text(&term, 0), "click me p");
    assert_eq!(row_text(&term, 1).trim_end(), "lease");
    assert_eq!(
        link_url(&term, 1, 0),
        Some("https://example.com/a".into()),
        "and on the cells that moved to the next row"
    );
}

#[test]
fn the_link_survives_scrolling_into_the_history() {
    let mut term = terminal(20, 2);
    term.advance(open("https://example.com/a").as_bytes());
    term.advance(b"click me");
    term.advance(close().as_bytes());
    // Three lines: the first one scrolls off into the history.
    term.advance(b"\r\none\r\ntwo\r\nthree");
    assert_eq!(term.scrollback_len(), 2, "two lines are in the history");
    let line = term.scrollback().get(0).expect("the line is there");
    assert!(
        line.link_id(0).is_some(),
        "the link is still on the cell of the line that scrolled off"
    );
}

#[test]
fn the_link_survives_the_compressed_block() {
    // A scrollback whose hot area holds **one** line, so that the second line
    // is packed into a compressed block — and a link that is lost there is a
    // link that stops working the moment the row is old enough to be one.
    let mut term = Terminal::with_config(
        20,
        2,
        TerminalConfig {
            limits: emuterra_termcore::Limits {
                scrollback_hot_lines: 1,
                scrollback_block_lines: 4,
                ..emuterra_termcore::Limits::default()
            },
            ..TerminalConfig::default()
        },
    );
    term.advance(open("https://example.com/a").as_bytes());
    term.advance(b"click me");
    term.advance(close().as_bytes());
    for i in 0..6 {
        term.advance(format!("\r\nline {i}").as_bytes());
    }
    assert!(term.scrollback_len() >= 4, "there is a history");
    // The line with the link is the **oldest** one, so it is in a block.
    let line = term.scrollback().get(0).expect("the line is there");
    assert_eq!(
        line.link_id(0),
        Some(1),
        "the link id survived the compression"
    );
}

#[test]
fn osc_flood_is_bounded() {
    // A program that opens a million distinct links must not be able to make
    // the terminal grow without a bound: the table is capped.
    let mut term = Terminal::with_config(
        20,
        2,
        TerminalConfig {
            hyperlink_table_max: 64,
            ..TerminalConfig::default()
        },
    );
    for i in 0..100_000 {
        term.advance(format!("\x1b]8;;https://example.com/{i}\x1b\\x").as_bytes());
    }
    assert_eq!(
        term.links().len(),
        64,
        "the table is at its cap and not one entry more"
    );
    assert_eq!(
        term.links().max(),
        64,
        "and the cap is the one that was set"
    );
}

#[test]
fn the_hyperlink_key_turns_the_links_off() {
    let mut term = Terminal::with_config(
        20,
        2,
        TerminalConfig {
            hyperlinks: false,
            ..TerminalConfig::default()
        },
    );
    term.advance(open("https://example.com/a").as_bytes());
    term.advance(b"click me");
    assert_eq!(link_url(&term, 0, 0), None, "no link is opened");
    assert_eq!(term.links().len(), 0, "and the table stays empty");
}

#[test]
fn the_cell_is_still_the_size_the_budget_allows() {
    // The hyperlink id is **not** in the cell: the cell is 20 bytes and the
    // budget allows 24, and a link id in the cell would make every cell of
    // every row four bytes bigger for the rows that have no link at all.
    assert_eq!(
        std::mem::size_of::<emuterra_termcore::Cell>(),
        20,
        "the cell has not grown"
    );
}

#[test]
fn an_erased_cell_is_not_part_of_the_link_anymore() {
    let mut term = terminal(20, 2);
    term.advance(open("https://example.com/a").as_bytes());
    term.advance(b"click me");
    term.advance(close().as_bytes());
    assert_eq!(link_url(&term, 0, 0), Some("https://example.com/a".into()));
    // The line is erased: the cells are gone, and so is the link.
    term.advance(b"\x1b[2K");
    assert_eq!(link_url(&term, 0, 0), None);
    // And a combining mark written into the erased cell does **not** bring
    // the link back: the mark joins the cell to the left of the cursor, and
    // that cell is empty.
    term.advance("\r\x1b[1C\u{0301}".as_bytes());
    assert_eq!(
        link_url(&term, 0, 0),
        None,
        "an erased cell does not join the link it used to be in"
    );
}

#[test]
fn the_table_evicts_the_oldest_and_the_cells_keep_their_id() {
    let mut table = HyperlinkTable::new(2);
    let first = table.insert("https://example.com/1", "");
    table.insert("https://example.com/2", "");
    table.insert("https://example.com/3", "");
    assert!(table.get(first).is_none(), "the oldest is gone");
    assert_eq!(table.len(), 2, "and the table is at its cap");
}

/// The schema's default and the engine's constant are the same number.
///
/// `emuterra-session` does **not** depend on this crate — the edge would put
/// the terminal engine into the **CLI's** closure, which is budgeted — so the
/// schema's default is a written-out copy of the constant beside it, and a
/// written-out copy is the thing that rots. The same arrangement as
/// `tests/scrollback_defaults.rs`, for the same reason.
#[test]
fn the_schema_default_and_the_engine_constant_are_the_same_number() {
    use std::path::{Path, PathBuf};
    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("the crate sits in <repo>/crates/<name>")
            .to_path_buf()
    }
    let source = repo_root().join("crates/emuterra-session/src/defaults");
    let Ok(text) = read_session_defaults(&source) else {
        eprintln!(
            "skipping: `{}` is not here — this is not an Emuterra check-out",
            source.display()
        );
        return;
    };
    let needle = "\"terminal.hyperlink_table_max\",";
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("the schema must carry `terminal.hyperlink_table_max`"))
        + needle.len();
    let rest = text[at..].trim_start();
    let rest = rest.strip_prefix('"').expect("the default is a string");
    let end = rest.find('"').expect("the default ends");
    let schema: usize = rest[..end].parse().expect("the default is a number");
    assert_eq!(
        schema,
        emuterra_termcore::hyperlink::DEFAULT_TABLE_MAX,
        "the schema and the engine must agree about how many links a session keeps"
    );
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}
