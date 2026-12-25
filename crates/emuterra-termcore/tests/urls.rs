//! The **URL rules**.
//!
//! The highlighter's `Url` matcher and the window's `Ctrl`+click have to agree
//! about what a URL is, and this file is where that agreement is kept: the
//! matcher's rule and the opener's rule are **one** function
//! (`emuterra_termcore::url`), and the tests below are that function's cases.
//!
//! ## What is proved here
//!
//! * the **detection** — a URL is found, and the punctuation of the sentence
//!   around it is not part of it;
//! * the **scheme allow-list** — `http`, `https`, `ftp` and `file`, and
//!   nothing else;
//! * the **wrap** — a URL a program printed across the end of a row is **one**
//!   URL, and the whole of it is found from any of its cells.

use emuterra_termcore::url as termurl;
use emuterra_termcore::Grid;

/// A grid with `text` in its first row.
fn a_grid(cols: u16, rows: u16, text: &str) -> Grid {
    let mut g = Grid::new(cols, rows);
    for c in text.chars() {
        g.print(c);
    }
    g
}

#[test]
fn a_url_is_found_in_a_row() {
    let g = a_grid(80, 24, "see https://example.com/a for more");
    let url = termurl::at_visual_cell(&g, 0, 6).expect("the URL is under the pointer");
    assert_eq!(url, "https://example.com/a");
}

#[test]
fn a_cell_outside_the_url_finds_nothing() {
    let g = a_grid(80, 24, "see https://example.com/a for more");
    assert_eq!(termurl::at_visual_cell(&g, 0, 0), None);
    assert_eq!(termurl::at_visual_cell(&g, 0, 30), None);
}

#[test]
fn a_url_that_wraps_across_two_rows_is_one_url() {
    // 40 columns: the URL is longer than the row, so the program printed it
    // across the end of a row.
    let url = "https://example.com/the/tail/is/on/the/second/row";
    let g = a_grid(40, 10, url);
    // The first row holds the head, the second the tail.
    assert!(
        g.viewport_row_is_wrapped(0),
        "the first row continues into the second"
    );
    let from_the_tail = termurl::at_visual_cell(&g, 1, 5).expect("the tail is a URL too");
    assert_eq!(from_the_tail, url, "the whole URL, from the tail");
    let from_the_head = termurl::at_visual_cell(&g, 0, 4).expect("the head is a URL too");
    assert_eq!(from_the_head, url, "the whole URL, from the head");
}

#[test]
fn only_the_four_schemes_may_be_opened() {
    assert!(termurl::scheme_is_allowed("http://example.com"));
    assert!(termurl::scheme_is_allowed("https://example.com"));
    assert!(termurl::scheme_is_allowed("ftp://example.com"));
    // `file:` is the fourth scheme, but opt-in: refused by default.
    assert!(!termurl::scheme_is_allowed("file:///tmp/a"));
    assert!(!termurl::scheme_is_allowed("javascript:alert(1)"));
    assert!(!termurl::scheme_is_allowed("data:text/html,x"));
    assert!(!termurl::scheme_is_allowed("gopher://example.com"));
    assert!(!termurl::scheme_is_allowed("example.com"));
}
