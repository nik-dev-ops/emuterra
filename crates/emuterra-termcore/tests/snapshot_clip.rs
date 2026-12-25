//! **The renderer's rectangle can be smaller than the grid** — the snapshot half
//! of the split-clipping defect.
//!
//! *"ako je prostor priclicno uzak desava se da text sa jednog splita prelazi na
//! drugi split"*. A split's programs are deliberately not resized while the
//! divider is dragged, so each pane's grid keeps the old column count and the
//! renderer — which clips to the grid — paints the extra columns over the
//! neighbour. [`Snapshot::clipped`] is the smaller grid the renderer is handed.
//!
//! These tests are about the snapshot alone, where the cells, the wide glyphs
//! and the cursor can be asked directly. `crates/emuterra-ui/tests/split_clip.rs`
//! asks the same question through the window's own drawing path.

use emuterra_termcore::{CellWidth, Snapshot, Terminal};

/// A terminal `cols × rows` with `text` written from the top-left corner.
fn a_terminal(cols: u16, rows: u16, text: &[u8]) -> Terminal {
    let mut t = Terminal::new(cols, rows);
    t.advance(text);
    t
}

#[test]
fn a_clipped_snapshot_keeps_only_the_cells_inside_its_rectangle() {
    let t = a_terminal(20, 5, b"abcdefghijklmnopqrst\r\nsecond row here");
    let full = Snapshot::of(t.grid());
    let clipped = full.clipped(10, 2);

    assert_eq!((clipped.cols, clipped.rows), (10, 2), "the grid is smaller");
    assert_eq!(clipped.lines.len(), 2, "and it has two rows");
    assert_eq!(clipped.line_text(0), "abcdefghij");
    assert_eq!(clipped.line_text(1), "second row");
    for (row, line) in clipped.lines.iter().enumerate() {
        assert_eq!(
            line.cells.len(),
            10,
            "row {row} kept {} cells of 20",
            line.cells.len()
        );
    }
    // The full snapshot is not modified: clipping is a view, and the grid's own
    // cells are what copy and search read.
    assert_eq!(full.cols, 20);
    assert_eq!(full.line_text(0), "abcdefghijklmnopqrst");
}

#[test]
fn a_clipped_snapshot_does_not_grow_when_asked_for_more() {
    let t = a_terminal(8, 2, b"abc");
    let clipped = Snapshot::of(t.grid()).clipped(40, 40);
    assert_eq!((clipped.cols, clipped.rows), (8, 2));
    assert_eq!(clipped.lines.len(), 2, "no invented rows");
    assert_eq!(clipped.line_text(0).trim_end(), "abc");
    for line in &clipped.lines {
        assert!(
            line.cells.len() <= 8,
            "a wider rectangle must not invent cells: {} cells",
            line.cells.len()
        );
    }
}

#[test]
fn a_wide_glyph_on_the_edge_is_dropped_rather_than_painted_across_it() {
    // Column 2 is `日`, a two-column glyph, in a six-column grid.
    let t = a_terminal(6, 1, "ab日cd".as_bytes());
    let full = Snapshot::of(t.grid());
    assert_eq!(
        full.lines[0].cells[2].width,
        CellWidth::Wide,
        "the fixture puts a wide glyph at column 2: {:?}",
        full.lines[0].cells
    );

    // Keep columns 0, 1 and 2: column 3 is the continuation cell, and a glyph
    // whose first half ends at the last column would draw into the neighbour.
    let clipped = full.clipped(3, 1);
    assert!(
        clipped.lines[0].cells.len() < 3,
        "the wide glyph at the edge must be dropped: {:?}",
        clipped.lines[0].cells
    );
    assert!(
        clipped.lines[0]
            .cells
            .iter()
            .all(|cell| cell.width != CellWidth::Wide),
        "no kept cell is wide enough to cross the edge"
    );

    // Keeping one more column keeps the glyph and its continuation together.
    let wider = full.clipped(4, 1);
    assert_eq!(wider.lines[0].cells[2].width, CellWidth::Wide);
}

#[test]
fn the_cursor_is_hidden_when_it_falls_outside_the_clipped_rectangle() {
    // The cursor is at column 15 of a 20-column grid.
    let t = a_terminal(20, 3, b"0123456789abcde");
    let full = Snapshot::of(t.grid());
    assert_eq!((full.cursor.col, full.cursor.row), (15, 0));
    assert!(full.cursor.visible, "the fixture's cursor is visible");

    let narrow = full.clipped(10, 3);
    assert!(
        !narrow.cursor.visible,
        "a cursor past the last kept column must not be drawn in the neighbour"
    );

    // A cursor inside the rectangle is kept, with its position.
    let tall = full.clipped(20, 1);
    assert!(tall.cursor.visible);
    assert_eq!(tall.cursor.col, 15);

    // And a cursor below the last kept row is hidden too.
    let t = a_terminal(5, 4, b"x\r\ny\r\nz\x1b[4;2H>");
    let full = Snapshot::of(t.grid());
    assert_eq!(full.cursor.row, 3, "the cursor is on the last row");
    assert!(!full.clipped(5, 2).cursor.visible);
    assert!(full.clipped(5, 4).cursor.visible);
}

#[test]
fn the_palette_and_reverse_video_travel_with_the_clipped_cells() {
    // `OSC 4` changes a palette entry, and `DECSCNM` swaps the defaults.
    let mut t = a_terminal(12, 2, b"\x1b]4;1;#ff0000\x07\x1b[?5hred");
    t.advance(b"\x1b[?5h");
    let full = Snapshot::of(t.grid());
    let clipped = full.clipped(4, 1);
    assert_eq!(
        clipped.palette.get(1),
        full.palette.get(1),
        "the program's palette is the one the drawn cells use"
    );
    assert_eq!(clipped.reverse_video, full.reverse_video);
}
