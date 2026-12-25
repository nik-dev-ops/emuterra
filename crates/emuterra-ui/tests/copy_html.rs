//! What is claimed here:
//!
//! 1. *Copy with colours* puts **both** on the clipboard: the HTML and the
//!    plain text — one copy with two flavours.
//! 2. *Copy as HTML* puts the **source** of the HTML as plain text, which is
//!    a different answer from the first.
//! 3. *Copy* puts the plain text and **nothing else**.
//! 4. The colours of the HTML are the ones **in force** in the pane.

use emuterra_termcore::palette::Palette;
use emuterra_termcore::selection::{Point, Selection, SelectionMode};
use emuterra_termcore::{Grid, LineId, Rgb, Terminal};
use emuterra_ui::clipboard::{
    copy_selection, Clipboard, CopyContent, CopyFlavour, MemoryClipboard,
};

/// The id of the line whose text is `text`, or `None` when there is none.
fn id_of(grid: &Grid, text: &str) -> Option<LineId> {
    let count = grid.scrollback_len() + grid.rows() as usize;
    (0..count).map(|i| grid.line_id_of(i)).find(|id| {
        grid.line(*id)
            .map(|l| l.text(l.visible(grid.cols())).trim_end().to_string())
            .unwrap_or_default()
            == text
    })
}

/// A terminal with one coloured line, and the selection of that line.
fn selection_of(text: &str) -> (Terminal, Selection) {
    let mut term = Terminal::with_scrollback(40, 3, 100);
    term.advance(b"\x1b[31mred\x1b[0m plain");
    let grid = term.grid();
    let id = id_of(grid, text).expect("the row");
    let len = grid
        .line(id)
        .map(|l| l.cells().len() as u16)
        .unwrap_or(grid.cols());
    let selection = Selection::of(
        grid,
        Point::new(id, 0),
        Point::new(id, len.saturating_sub(1)),
        SelectionMode::Stream,
    );
    (term, selection)
}

/// The content of a copy: the text and the HTML, built **once** by the
/// caller — the seam builds neither.
fn content_of(term: &Terminal, selection: &Selection) -> CopyContent {
    let text = selection.text_bounded(term.grid(), 0);
    let html =
        emuterra_termcore::html::selection_html_bounded(term.grid(), selection, term.palette(), 0);
    CopyContent {
        text: text.text,
        html: Some(html.html),
    }
}

#[test]
fn copy_with_colours_puts_html_and_text() {
    let (term, selection) = selection_of("red plain");
    let mut clipboard = MemoryClipboard::new();
    let content = content_of(&term, &selection);
    let note = copy_selection(
        CopyFlavour::WithColours,
        term.grid(),
        &selection,
        &content,
        &mut clipboard,
    )
    .expect("the copy succeeds");

    let html = clipboard.html().expect("the HTML flavour");
    assert!(
        html.starts_with("<pre>") && html.contains("<span style="),
        "the HTML flavour is a pre of spans: {html}"
    );
    assert!(
        html.contains(">red</span>"),
        "the HTML carries the text: {html}"
    );
    assert_eq!(
        clipboard.get_text().expect("the read succeeds"),
        "red plain",
        "the plain text is on the clipboard beside the HTML"
    );
    assert!(
        note.contains("colours"),
        "the note says what happened: {note}"
    );
}

#[test]
fn copy_as_html_puts_the_source_as_text() {
    let (term, selection) = selection_of("red plain");
    let mut clipboard = MemoryClipboard::new();
    let content = content_of(&term, &selection);
    copy_selection(
        CopyFlavour::AsHtml,
        term.grid(),
        &selection,
        &content,
        &mut clipboard,
    )
    .expect("the copy succeeds");

    let text = clipboard.get_text().expect("the read succeeds");
    assert!(
        text.starts_with("<pre>") && text.contains("<span style="),
        "the clipboard holds the HTML **source**: {text}"
    );
    assert_eq!(
        clipboard.html(),
        None,
        "the HTML flavour was not put on the clipboard: the source is text"
    );
}

#[test]
fn copy_puts_the_plain_text_and_nothing_else() {
    let (term, selection) = selection_of("red plain");
    let mut clipboard = MemoryClipboard::new();
    let content = content_of(&term, &selection);
    copy_selection(
        CopyFlavour::Plain,
        term.grid(),
        &selection,
        &content,
        &mut clipboard,
    )
    .expect("the copy succeeds");

    assert_eq!(
        clipboard.get_text().expect("the read succeeds"),
        "red plain",
        "the plain copy is the text"
    );
    assert_eq!(
        clipboard.html(),
        None,
        "the plain copy put no HTML on the clipboard"
    );
    assert_eq!(
        clipboard.html_writes(),
        0,
        "the HTML flavour was never written"
    );
}

#[test]
fn the_colours_of_the_copy_are_the_ones_in_force() {
    // The program changed the palette and the copy carries **the changed
    // colour** — the palette is data and the copy reads it.
    let mut term = Terminal::with_scrollback(40, 3, 100);
    term.advance(b"\x1b[31mred\x1b[0m plain");
    let grid = term.grid();
    let id = id_of(grid, "red plain").expect("the row");
    let len = grid
        .line(id)
        .map(|l| l.cells().len() as u16)
        .unwrap_or(grid.cols());
    let selection = Selection::of(
        grid,
        Point::new(id, 0),
        Point::new(id, len.saturating_sub(1)),
        SelectionMode::Stream,
    );

    let mut palette = Palette::default();
    palette.set(1, Rgb(0x12, 0x34, 0x56));

    let mut clipboard = MemoryClipboard::new();
    let html =
        emuterra_termcore::html::selection_html_bounded(term.grid(), &selection, &palette, 0);
    let content = CopyContent {
        text: selection.text_bounded(term.grid(), 0).text,
        html: Some(html.html),
    };
    copy_selection(
        CopyFlavour::WithColours,
        term.grid(),
        &selection,
        &content,
        &mut clipboard,
    )
    .expect("the copy succeeds");

    let html = clipboard.html().expect("the HTML flavour");
    assert!(
        html.contains("color:#123456"),
        "the colour in force is the colour of the copy: {html}"
    );
}

/// A selection that is **not valid** for the grid copies **nothing** and
/// leaves the clipboard **as it was**.
///
/// The seam used to write the **empty string** in this case, which took the
/// person's clipboard with it — and the window's own path happened to catch
/// it first, so no test saw it. The seam is the defect, so the seam is
/// where the test is.
#[test]
fn an_invalid_selection_leaves_the_clipboard_alone() {
    let (term, selection) = selection_of("red plain");
    // A selection taken under **another** epoch: the rows were re-laid, so
    // the ids name other text and the selection is not valid any more.
    let stale = Selection::new(
        selection.anchor,
        selection.head,
        selection.mode,
        term.grid().reflow_epoch().wrapping_add(1),
    );
    assert!(
        !stale.is_valid_for(term.grid()),
        "the fixture is not invalid, so the test proves nothing"
    );

    let mut clipboard = MemoryClipboard::holding("before");
    let content = CopyContent {
        text: "red plain".to_string(),
        html: Some("<pre>red plain</pre>".to_string()),
    };
    let answer = copy_selection(
        CopyFlavour::WithColours,
        term.grid(),
        &stale,
        &content,
        &mut clipboard,
    );

    assert!(
        answer.is_err(),
        "an invalid selection was copied: {answer:?}"
    );
    assert_eq!(
        clipboard.get_text().expect("the read succeeds"),
        "before",
        "the clipboard was written by a copy that had no text"
    );
    assert_eq!(
        clipboard.html(),
        None,
        "the HTML flavour was written by a copy that had no text"
    );
    assert_eq!(
        clipboard.writes(),
        0,
        "the clipboard was written at all by a refused copy"
    );
}
