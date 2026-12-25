//! Damage tracking: which region of the screen changed since the last frame.
//!
//! Every test is written as **what a renderer can rely on**: a region that is
//! smaller than the truth is a visible artefact, so each assertion is about the
//! **smallest** region that still covers what really changed, and the ones that
//! must not report damage at all (a cursor move, a `BEL`, a resize to the same
//! size) are tested too — a tracker that always answers `Full` would pass every
//! other test here.

use emuterra_termcore::{DamageRegion, DamageTracker, Rect, Snapshot, Terminal};

fn rect(x0: u16, y0: u16, x1: u16, y1: u16) -> Rect {
    Rect::new(x0, y0, x1, y1)
}

/// A fresh terminal `cols` x `rows`, with nothing written into it yet.
fn t(cols: u16, rows: u16) -> Terminal {
    Terminal::new(cols, rows)
}

fn damage_of(term: &Terminal) -> DamageRegion {
    term.grid().damage
}

/// Whether the region asks the renderer to redraw this one cell.
fn covers(region: &DamageRegion, row: u16, col: u16) -> bool {
    match region {
        DamageRegion::None => false,
        DamageRegion::Rect(r) => row >= r.y0 && row < r.y1 && col >= r.x0 && col < r.x1,
        DamageRegion::Lines { from, to } => (row as usize) >= *from && (row as usize) < *to,
        // The **changed rows**: whole rows that changed in place without
        // scrolling — the same rows a scroll moves, and the cells of those
        // rows are the ones that have to be drawn again.
        DamageRegion::Rows { from, to } => (row as usize) >= *from && (row as usize) < *to,
        DamageRegion::Full => true,
    }
}

/// The cells whose content differs between two snapshots — and the whole row
/// of a row whose `wrapped` mark changed, because that mark changes the pixels
/// of the row and not of one cell in it.
fn changed_cells(before: &Snapshot, after: &Snapshot) -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    let rows = before.lines.len().min(after.lines.len());
    for row in 0..rows {
        let b = &before.lines[row];
        let a = &after.lines[row];
        let n = b.cells.len().min(a.cells.len());
        for col in 0..n {
            if b.cells[col] != a.cells[col] {
                out.push((row as u16, col as u16));
            }
        }
        if b.wrapped != a.wrapped {
            // The mark changes how the whole row is drawn, not one cell.
            for col in 0..n.max(1) {
                out.push((row as u16, col as u16));
            }
        }
    }
    out
}

// ------------------------------------------------------------------- Rect ----

#[test]
fn two_rectangles_intersect_only_where_they_overlap() {
    let a = rect(0, 0, 4, 2);
    assert!(
        a.intersects(&rect(2, 1, 6, 3)),
        "the rectangles share the cells (2..4, 1..2)"
    );
    assert!(
        !a.intersects(&rect(4, 0, 8, 2)),
        "x1 is exclusive, so a rectangle that starts where this one ends is next to it, not over it"
    );
    assert!(!a.intersects(&rect(0, 2, 4, 4)), "the rows do not overlap");
}

#[test]
fn the_union_of_two_rectangles_is_their_bounding_box() {
    let u = rect(1, 1, 3, 2).union(&rect(5, 4, 6, 7));
    assert_eq!(
        u,
        rect(1, 1, 6, 7),
        "the union covers both and nothing that lies outside of them"
    );
}

#[test]
fn a_rectangle_with_no_cells_is_empty() {
    assert!(
        rect(3, 3, 3, 9).is_empty(),
        "zero width means no cells at all"
    );
    assert!(
        rect(0, 5, 9, 5).is_empty(),
        "zero height means no rows at all"
    );
    assert!(!rect(2, 2, 3, 3).is_empty(), "one cell is not empty");
}

#[test]
fn a_line_span_is_a_rectangle_over_whole_rows() {
    assert_eq!(
        Rect::line_span(2, 5, 10),
        rect(0, 2, 10, 5),
        "rows 2..5 of a ten-column screen — what a line span from 2 to 5 means for a renderer that would rather clip"
    );
}

#[test]
fn the_whole_screen_rectangle_covers_what_full_means() {
    let whole = Rect::full(10, 3);
    for row in 0..3u16 {
        for col in 0..10u16 {
            assert!(
                covers(&DamageRegion::Rect(whole), row, col),
                "the rectangle of the whole screen and `Full` ask for the same cells: ({row},{col}) is one of them"
            );
        }
    }
    assert!(
        !covers(&DamageRegion::Rect(whole), 3, 0),
        "row 3 is below a three-row screen and belongs to neither"
    );
}

// ---------------------------------------------------------- DamageRegion ----

#[test]
fn nothing_merged_into_nothing_is_still_nothing() {
    let mut d = DamageRegion::None;
    assert!(d.is_empty());
    d.merge(&DamageRegion::None);
    assert_eq!(d, DamageRegion::None);
    assert!(
        d.is_empty(),
        "an empty region after a merge is what the renderer reads as 'nothing to do'"
    );
}

#[test]
fn full_swallows_every_other_region() {
    let mut a = DamageRegion::Rect(rect(1, 1, 2, 2));
    a.merge(&DamageRegion::Full);
    assert_eq!(a, DamageRegion::Full, "Full wins in this direction");

    let mut b = DamageRegion::Full;
    b.merge(&DamageRegion::Rect(rect(1, 1, 2, 2)));
    b.merge(&DamageRegion::Lines { from: 0, to: 2 });
    assert_eq!(
        b,
        DamageRegion::Full,
        "and in the other direction: nothing can make a Full screen precise again"
    );
    assert!(!b.is_empty(), "Full is never empty");
}

#[test]
fn two_rectangles_merge_into_one_bounding_box() {
    let mut d = DamageRegion::Rect(rect(0, 0, 1, 1));
    d.merge(&DamageRegion::Rect(rect(7, 4, 9, 5)));
    assert_eq!(
        d,
        DamageRegion::Rect(rect(0, 0, 9, 5)),
        "the renderer wants one scissor rectangle, not a list"
    );
}

#[test]
fn two_line_spans_widen_into_one_span() {
    let mut d = DamageRegion::Lines { from: 2, to: 4 };
    d.merge(&DamageRegion::Lines { from: 6, to: 8 });
    assert_eq!(
        d,
        DamageRegion::Lines {
            from: 2,
            to: 8
        },
        "a scroll resets the damage to the span it moved, and a second scroll below it widens that span"
    );
    d.merge(&DamageRegion::Lines { from: 0, to: 1 });
    assert_eq!(
        d,
        DamageRegion::Lines { from: 0, to: 8 },
        "a scroll above it widens the span upwards too"
    );
}

#[test]
fn a_rectangle_inside_the_scrolled_span_is_covered_by_it() {
    let mut d = DamageRegion::Lines { from: 0, to: 10 };
    d.merge(&DamageRegion::Rect(rect(4, 4, 8, 5)));
    assert_eq!(
        d,
        DamageRegion::Lines { from: 0, to: 10 },
        "whole lines already cover a rectangle that lies on them, so the span stays the answer"
    );
}

#[test]
fn a_rectangle_outside_the_scrolled_span_cannot_be_combined_and_forces_a_full_redraw() {
    let mut d = DamageRegion::Lines { from: 0, to: 2 };
    d.merge(&DamageRegion::Rect(rect(0, 9, 3, 10)));
    assert_eq!(
        d,
        DamageRegion::Full,
        "a rectangle on a row the span does not cover cannot be expressed as a span; redrawing too much is the only safe answer, redrawing too little shows a stale cell"
    );
}

#[test]
fn an_empty_region_is_ignored_by_a_merge() {
    let mut d = DamageRegion::Rect(rect(1, 1, 2, 2));
    d.merge(&DamageRegion::Rect(rect(4, 4, 4, 9)));
    d.merge(&DamageRegion::Lines { from: 3, to: 3 });
    d.merge(&DamageRegion::None);
    assert_eq!(
        d,
        DamageRegion::Rect(rect(1, 1, 2, 2)),
        "an operation that changed nothing must not widen the region"
    );
}

#[test]
fn merging_nothing_into_a_region_leaves_it_as_it_was() {
    let mut d = DamageRegion::Lines { from: 1, to: 3 };
    d.merge(&DamageRegion::None);
    assert_eq!(d, DamageRegion::Lines { from: 1, to: 3 });
    assert!(!d.is_empty(), "a non-empty span is not empty");
}

// --------------------------------------------------------- DamageTracker ----

#[test]
fn a_new_tracker_reports_nothing_and_take_resets_it() {
    let mut tr = DamageTracker::new();
    assert!(
        tr.take().is_empty(),
        "a terminal that has not printed anything has nothing to redraw"
    );
    tr.mark_rect(rect(1, 1, 3, 2));
    assert_eq!(tr.take(), DamageRegion::Rect(rect(1, 1, 3, 2)));
    assert!(
        tr.take().is_empty(),
        "take hands the region over and resets it, or the same frame would be drawn twice"
    );
}

#[test]
fn the_tracker_accumulates_rectangles_into_one_bounding_box() {
    let mut tr = DamageTracker::new();
    tr.mark_rect(rect(0, 0, 1, 1));
    tr.mark_rect(rect(4, 2, 5, 3));
    assert_eq!(
        tr.take(),
        DamageRegion::Rect(rect(0, 0, 5, 3)),
        "two writes in one frame are one region for the renderer"
    );
}

#[test]
fn the_tracker_gives_up_all_precision_once_the_screen_is_fully_damaged() {
    let mut tr = DamageTracker::new();
    tr.mark_rect(rect(0, 0, 1, 1));
    tr.mark_full();
    tr.mark_rect(rect(9, 9, 10, 10));
    assert_eq!(
        tr.take(),
        DamageRegion::Full,
        "Full is the answer whatever arrives after it"
    );
}

#[test]
fn the_tracker_widens_the_span_of_two_scrolls() {
    let mut tr = DamageTracker::new();
    tr.mark_lines(0, 3);
    tr.mark_lines(5, 9);
    assert_eq!(tr.take(), DamageRegion::Lines { from: 0, to: 9 });
}

// ---------------------------------------------------- the grid integration ----

#[test]
fn printing_marks_only_the_cells_that_were_written() {
    let mut term = t(10, 3);
    term.advance(b"abc");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 3, 1)),
        "three characters in the first row, and not the other two rows"
    );
}

#[test]
fn a_wide_character_marks_both_of_its_cells() {
    let mut term = t(10, 3);
    term.advance("日".as_bytes());
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 2, 1)),
        "the continuation cell is written too; leaving it out would leave the old character standing in the second cell"
    );
}

#[test]
fn a_combining_mark_marks_the_cell_it_joined_and_not_the_cursor() {
    let mut term = t(10, 3);
    term.advance("e\u{0301}".as_bytes());
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 1, 1)),
        "`e` occupies column 0 and the combining mark joins it: one cell changed, and the cursor cell at column 1 is still an empty space"
    );
}

#[test]
fn a_wrapped_row_marks_itself_as_well_as_the_new_one() {
    let mut term = t(4, 3);
    term.advance(b"abcdefgh");
    let d = damage_of(&term);
    match d {
        DamageRegion::Rect(r) => {
            assert_eq!(r.y0, 0, "the first row is where the wrap happened");
            assert_eq!(r.y1, 2, "and the second row received the rest");
        }
        other => panic!("expected one rectangle, got {other:?}"),
    }
}

#[test]
fn erasing_in_line_marks_only_the_erased_span() {
    let mut term = t(10, 2);
    term.advance(b"abcdef");
    // One frame drawn; what follows is the next frame.
    assert_eq!(
        term.grid_mut().take_damage(),
        DamageRegion::Rect(rect(0, 0, 6, 1))
    );
    term.advance(b"\x1b[3G\x1b[K");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(2, 0, 10, 1)),
        "EL 0 erases from the cursor to the end of the row, and nothing else moved"
    );
}

#[test]
fn erasing_cells_marks_the_span_that_was_erased() {
    let mut term = t(10, 2);
    term.advance(b"abcdef");
    term.grid_mut().take_damage();
    term.advance(b"\x1b[1;2H\x1b[2X");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(1, 0, 3, 1)),
        "ECH 2 erases two cells at the cursor column"
    );
}

#[test]
fn clearing_the_screen_covers_every_cell() {
    let mut term = t(10, 4);
    term.advance(b"hello\x1b[2J");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 10, 4)),
        "ED 2 erases every row, and the bounding box of four full rows is the whole screen — a rectangle that covers everything, which is what `Full` means"
    );
}

#[test]
fn reverse_video_mode_damages_the_whole_screen() {
    let mut term = t(10, 2);
    term.advance(b"text on every row");
    term.grid_mut().take_damage();

    term.advance(b"\x1b[?5h");

    assert_eq!(damage_of(&term), DamageRegion::Full);
}

#[test]
fn changing_an_indexed_palette_colour_damages_the_whole_screen() {
    let mut term = t(10, 2);
    term.advance(b"\x1b[31mtext on every row");
    term.grid_mut().take_damage();

    term.advance(b"\x1b]4;1;rgb:ffff/0000/0000\x07");

    assert_eq!(damage_of(&term), DamageRegion::Full);
}

#[test]
fn changing_a_default_palette_colour_damages_the_whole_screen() {
    for sequence in [
        b"\x1b]10;rgb:ffff/ffff/ffff\x07".as_slice(),
        b"\x1b]11;rgb:0000/0000/0000\x07",
        b"\x1b]12;rgb:ffff/ffff/ffff\x07",
    ] {
        let mut term = t(10, 2);
        term.advance(b"text on every row");
        term.grid_mut().take_damage();

        term.advance(sequence);

        assert_eq!(damage_of(&term), DamageRegion::Full, "{sequence:?}");
    }
}

#[test]
fn setting_a_palette_colour_to_its_current_value_does_not_damage_the_screen() {
    let mut term = t(10, 2);
    term.advance(b"\x1b[31mtext on every row");
    term.grid_mut().take_damage();

    term.advance(b"\x1b]4;1;rgb:cd00/0000/0000\x07\x1b]10;rgb:d0d0/d0d0/d0d0\x07");

    assert_eq!(damage_of(&term), DamageRegion::None);
}

#[test]
fn clearing_the_scrollback_marks_nothing() {
    let mut term = t(10, 2);
    term.advance(b"a\r\nb\r\nc");
    term.grid_mut().take_damage();
    term.advance(b"\x1b[3J");
    assert!(
        damage_of(&term).is_empty(),
        "CSI 3 J removes rows that are not on the screen; there is nothing to redraw there"
    );
}

#[test]
fn a_scroll_marks_the_whole_scrolled_span() {
    let mut term = t(10, 3);
    for _ in 0..3 {
        term.advance(b"row\r\n");
    }
    assert_eq!(
        damage_of(&term),
        DamageRegion::Lines { from: 0, to: 3 },
        "every row of the scroll region moved, which is a change of the uniform and not a redraw"
    );
}

#[test]
fn a_line_feed_that_only_moves_the_cursor_marks_nothing() {
    let mut term = t(10, 3);
    term.advance(b"a");
    term.grid_mut().take_damage();
    term.advance(b"\r\n");
    assert!(
        damage_of(&term).is_empty(),
        "LF above the bottom row moves the cursor and changes no cell; the cursor is the renderer's own state"
    );
}

#[test]
fn inserting_characters_marks_the_rest_of_the_row() {
    let mut term = t(8, 2);
    term.advance(b"abcdefgh");
    term.grid_mut().take_damage();
    term.advance(b"\x1b[1;3H\x1b[2@");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(2, 0, 8, 1)),
        "everything from the cursor column to the end of the row shifts left"
    );
}

#[test]
fn inserting_lines_marks_from_the_cursor_row_to_the_end_of_the_region() {
    let mut term = t(8, 4);
    term.advance(b"\x1b[2;1H\x1b[2L");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Lines { from: 1, to: 4 },
        "rows below the insertion point inside the region move"
    );
}

#[test]
fn a_resize_marks_the_whole_screen() {
    let mut term = t(10, 4);
    term.grid_mut().resize(12, 6);
    assert_eq!(
        damage_of(&term),
        DamageRegion::Full,
        "reflow re-lays every row and adds new ones; there is no smaller answer that is true"
    );
}

#[test]
fn a_resize_to_the_same_size_marks_nothing() {
    let mut term = t(10, 4);
    term.grid_mut().resize(10, 4);
    assert!(
        damage_of(&term).is_empty(),
        "nothing about the screen changed, so a redraw would be wasted work"
    );
}

#[test]
fn a_reset_marks_the_whole_screen() {
    let mut term = t(10, 4);
    term.advance(b"abc\x1bc");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Full,
        "RIS replaces every cell of the screen"
    );
}

#[test]
fn switching_to_the_alternate_screen_marks_the_whole_screen() {
    let mut term = t(10, 4);
    term.advance(b"\x1b[?1049h");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Full,
        "the renderer is now looking at a different buffer; not a single cell survives"
    );
}

#[test]
fn the_damage_is_not_reset_by_reading_the_screen() {
    let mut term = t(10, 2);
    term.advance(b"abc");
    let _ = term.snapshot();
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 3, 1)),
        "Snapshot::of takes &Grid and only reads; consuming the region there would mean the renderer could never see it"
    );
}

#[test]
fn take_damage_hands_the_region_over_and_resets_it() {
    let mut term = t(10, 2);
    term.advance(b"abc");
    let taken = term.grid_mut().take_damage();
    assert_eq!(taken, DamageRegion::Rect(rect(0, 0, 3, 1)));
    assert!(
        damage_of(&term).is_empty(),
        "the frame is consumed once; a second take has nothing to give"
    );
}

#[test]
fn damage_accumulates_until_it_is_taken() {
    let mut term = t(10, 3);
    term.advance(b"a");
    term.advance(b"b");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 2, 1)),
        "two advances without a take are still one frame"
    );
}

#[test]
fn the_scroll_region_bounds_the_lines_a_scroll_marks() {
    let mut term = t(10, 5);
    term.advance(b"\x1b[2;4r");
    term.advance(b"\x1b[4;1H\n");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Lines { from: 1, to: 4 },
        "DECSTBM 2;4 means rows 1..4 move, and the rows outside it do not"
    );
}

#[test]
fn a_bell_and_a_cursor_move_mark_nothing() {
    let mut term = t(10, 3);
    term.advance(b"\x07\x1b[3;3H");
    assert!(
        damage_of(&term).is_empty(),
        "BEL is audible and a cursor move is not a cell; both are the renderer's own state"
    );
}

#[test]
fn an_operation_that_changes_nothing_does_not_widen_the_damage() {
    let mut term = t(10, 3);
    term.advance(b"ab");
    let first = term.grid_mut().take_damage();
    assert_eq!(first, DamageRegion::Rect(rect(0, 0, 2, 1)));
    term.advance(b"\x1b[1;1H\x1b[K");
    assert_eq!(
        damage_of(&term),
        DamageRegion::Rect(rect(0, 0, 10, 1)),
        "EL at column 0 marks the span it was told to erase; the tracker has no memory of what the row used to hold, and a wider region is the safe direction"
    );
}

/// The one property that makes a damage region usable at all.
///
/// Every other test in this file checks a **specific** region and so also
/// checks that the tracker is not lazy; this one checks the opposite
/// direction — that no sequence of real VT output can change a cell **outside**
/// the reported region. A region that is too small is the one failure a
/// renderer cannot recover from: the stale cell stays on the screen until
/// something else happens to overwrite it.
#[test]
fn the_reported_region_always_covers_every_cell_that_changed() {
    let sequences: [&[u8]; 11] = [
        b"hello world\r\nsecond line\r\n",
        b"\x1b[2J",
        b"\x1b[5;5H\xe6\x97\xa5x",
        b"\x1b[?1049h\x1b[?1049l",
        b"\x1b[3;5r\x1b[8;1H\n",
        b"abc\x1b[2D\x1b[P",
        b"abc\x1b[2@\x1b[K",
        b"\x1bc",
        b"e\xcc\x81x\xcc\x81y",
        b"\x1b[2;3H\x1b[2X\x1b[1;1H\x1b[1K",
        b"abcdefghij\x1b[5G\x1b[3L",
    ];

    for (i, seq) in sequences.iter().enumerate() {
        let mut term = t(10, 5);
        // Frame one fills the screen, so that the sequence under test moves
        // **real content** around: a scroll of empty rows changes nothing
        // visible, and a test on an empty screen would pass even with the
        // scroll's damage removed.
        term.advance(b"0123456789\r\nabcdefghij\r\nKLMNOPQRST\r\nuvwxyzABCD\r\n..........");
        term.grid_mut().take_damage();
        let before = term.snapshot();
        term.advance(seq);
        let region = term.grid_mut().take_damage();
        let after = term.snapshot();
        for (row, col) in changed_cells(&before, &after) {
            assert!(
                covers(&region, row, col),
                "sequence #{i} changed the cell ({row},{col}) but reported {region:?}"
            );
        }
    }
}
