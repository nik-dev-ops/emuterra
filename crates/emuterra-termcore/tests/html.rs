//! The copy **as HTML**.
//!
//! What is claimed here:
//!
//! 1. A run of one colour is **one** `<span>`, not one per cell.
//! 2. The colours come from the **palette in force**, so a program that
//!    changed the palette with `OSC 4` gets its own colours in the copy.
//! 3. The text is **escaped**: the text of a terminal cannot become markup
//!    of the page that receives it.
//! 4. The HTML says the **same thing** as the plain text: a wrapped row is
//!    one line, the trailing blanks are dropped and a wide character is
//!    copied once.
//!
//! The tests are written against the **product's** grid (the same
//! [`emuterra_termcore::Terminal`] the window drives), because every claim
//! here is about text a person reads.

use emuterra_termcore::html::selection_html;
use emuterra_termcore::palette::Palette;
use emuterra_termcore::selection::{Point, Selection, SelectionMode};
use emuterra_termcore::{Grid, LineId, Rgb, Terminal};

/// The text of the line with that id, without its trailing blanks.
fn text_of(grid: &Grid, id: LineId) -> String {
    grid.line(id)
        .map(|l| l.text(l.visible(grid.cols())).trim_end().to_string())
        .unwrap_or_default()
}

/// The id of the line whose text is `text`, or `None` when there is none.
fn id_of(grid: &Grid, text: &str) -> Option<LineId> {
    let count = grid.scrollback_len() + grid.rows() as usize;
    (0..count)
        .map(|i| grid.line_id_of(i))
        .find(|id| text_of(grid, *id) == text)
}

/// The selection of a whole line, in the stream mode.
fn select_line(grid: &Grid, id: LineId) -> Selection {
    let len = grid
        .line(id)
        .map(|l| l.cells().len() as u16)
        .unwrap_or(grid.cols());
    Selection::of(
        grid,
        Point::new(id, 0),
        Point::new(id, len.saturating_sub(1)),
        SelectionMode::Stream,
    )
}

/// How many `<span>`s the HTML holds.
fn count_spans(html: &str) -> usize {
    html.matches("<span ").count()
}

/// The text of the HTML, with the markup taken off and the entities read back.
///
/// It is the **plain text** the HTML carries, so it can be compared with
/// [`Selection::text`] — the two must say the same thing.
fn text_of_html(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in html.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

#[test]
fn a_run_of_one_colour_is_one_span() {
    // Three cells in red and four in the default colour: **two** spans, not
    // seven.
    let mut term = Terminal::with_scrollback(40, 3, 100);
    term.advance(b"\x1b[31mred\x1b[0m plain");
    let grid = term.grid();

    let id = id_of(grid, "red plain").expect("the row");
    let selection = select_line(grid, id);
    let html = selection_html(grid, &selection, &Palette::default());

    assert_eq!(
        count_spans(&html),
        2,
        "one run of red and one of the default colour are two spans: {html}"
    );
    assert!(
        html.starts_with("<pre>") && html.ends_with("</pre>"),
        "the HTML is a <pre>: {html}"
    );
    assert!(
        html.contains(">red</span>"),
        "the red run is one span: {html}"
    );
    assert!(
        html.contains("> plain</span>"),
        "the default run is one span: {html}"
    );
}

#[test]
fn the_palette_in_force_is_used() {
    // The program changed the palette (`OSC 4` is the terminal's own way of
    // saying it) and the copy carries **the changed colour**, not the
    // table's.
    let mut term = Terminal::with_scrollback(40, 3, 100);
    term.advance(b"\x1b[31mred\x1b[0m");
    let grid = term.grid();

    let mut palette = Palette::default();
    palette.set(1, Rgb(0x12, 0x34, 0x56));

    let id = id_of(grid, "red").expect("the row");
    let selection = select_line(grid, id);
    let html = selection_html(grid, &selection, &palette);

    assert!(
        html.contains("color:#123456"),
        "the colour of the palette in force is the colour of the copy: {html}"
    );
    assert!(
        !html.contains("color:#cd0000"),
        "the old colour of the table is still in the copy: {html}"
    );
}

#[test]
fn markup_in_the_text_is_escaped() {
    // The text of a terminal is not trusted to be text: a program that
    // printed `<script>` must not put a script into the page that receives
    // the copy.
    let mut term = Terminal::with_scrollback(60, 3, 100);
    term.advance(b"<script>alert(\"x\")</script> & more");
    let grid = term.grid();

    let id = id_of(grid, "<script>alert(\"x\")</script> & more").expect("the row");
    let selection = select_line(grid, id);
    let html = selection_html(grid, &selection, &Palette::default());

    assert!(
        html.contains("&lt;script&gt;"),
        "the angle brackets are escaped: {html}"
    );
    assert!(!html.contains("<script>"), "the text became markup: {html}");
    assert!(html.contains("&quot;"), "the quote is escaped: {html}");
    assert!(html.contains("&amp;"), "the ampersand is escaped: {html}");
}

#[test]
fn the_html_and_the_plain_text_say_the_same_thing() {
    // The plain text is the selection's own; the HTML is the same text with
    // the colours around it. A copy that says one thing as text and another
    // as HTML is a copy nobody can trust.
    let mut term = Terminal::with_scrollback(40, 3, 100);
    term.advance(b"\x1b[31mred\x1b[0m plain\r\nsecond line");
    let grid = term.grid();

    let first = id_of(grid, "red plain").expect("the first row");
    let second = id_of(grid, "second line").expect("the second row");
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(second, 10),
        SelectionMode::Stream,
    );
    let html = selection_html(grid, &selection, &Palette::default());

    assert_eq!(
        text_of_html(&html),
        selection.text(grid),
        "the HTML says the same thing as the plain text"
    );
    assert_eq!(
        selection.text(grid),
        "red plain\nsecond line",
        "the plain text is the two lines"
    );
}

#[test]
fn a_wrapped_line_is_one_line_in_the_html() {
    // Ten columns: "abcdefghij" fills the first row and the wrap puts "klm"
    // on the next one. The two rows are **one** line of text.
    let mut term = Terminal::with_scrollback(10, 4, 100);
    term.advance(b"abcdefghijklm");
    let grid = term.grid();

    let first = id_of(grid, "abcdefghij").expect("the first row");
    let second = id_of(grid, "klm").expect("the second row");
    let selection = Selection::of(
        grid,
        Point::new(first, 0),
        Point::new(second, 2),
        SelectionMode::Stream,
    );
    let html = selection_html(grid, &selection, &Palette::default());

    assert_eq!(
        text_of_html(&html),
        "abcdefghijklm",
        "a wrapped line is one line of text in the HTML too"
    );
    assert!(!html.contains('\n'), "the wrap is not a line break: {html}");
}

#[test]
fn a_wide_character_is_copied_once() {
    // A wide character is two cells and one character; the second cell is a
    // continuation and not a character of its own.
    let mut term = Terminal::with_scrollback(20, 3, 100);
    term.advance("ab日cd".as_bytes());
    let grid = term.grid();

    let id = id_of(grid, "ab日cd").expect("the row");
    let selection = select_line(grid, id);
    let html = selection_html(grid, &selection, &Palette::default());

    assert_eq!(
        text_of_html(&html),
        "ab日cd",
        "the wide character is copied once: {html}"
    );
}

#[test]
fn a_selection_whose_text_is_gone_copies_nothing() {
    // The lines are gone, so the copy is empty — and not the text of some
    // other line.
    let mut term = Terminal::with_scrollback(40, 3, 100);
    term.advance(b"first line");
    let grid = term.grid();

    let id = id_of(grid, "first line").expect("the row");
    let selection = select_line(grid, id);
    assert_eq!(
        selection_html(grid, &selection, &Palette::default()),
        "<pre><span style=\"color:#d0d0d0;background-color:#0c0c10\">first line</span></pre>",
        "the HTML of a valid selection is a pre of one span"
    );

    // A selection taken under another epoch is not valid for this grid.
    let stale = Selection::new(
        selection.anchor,
        selection.head,
        selection.mode,
        selection.epoch.wrapping_add(1),
    );
    assert_eq!(
        selection_html(grid, &stale, &Palette::default()),
        "",
        "a selection whose rows were re-laid copies nothing"
    );
}
