//! The golden result: a value that can be compared.
//!
//! ## Why this exists as a separate type
//!
//! If `&[Line]` and `Cell` were compared directly, the message on failure would
//! be `cell 7 differs` — the reader does not see what happened. `Snapshot` is
//! an arbitrarily comparable type with a `Debug` print, so a failure looks like
//! this:
//!
//! ```text
//! assertion failed: `(left == right)`
//!   left: SnapshotLine { text: "abc", cells: [SnapshotCell { text: "a", … }] }
//!  right: SnapshotLine { text: "abd", cells: [SnapshotCell { text: "d", … }] }
//! ```
//!
//! Every field that `Snapshot` does **not** contain cannot appear in the golden
//! file and cannot change silently. That is why `Snapshot` has no `link`, no
//! timestamp and nothing that depends on how the grid was obtained — only what
//! the terminal **displays**.

use crate::attrs::CellAttrs;
use crate::cell::CellWidth;
use crate::color::Color;
use crate::grid::Grid;
use crate::palette::Palette;

/// The complete screen state at the moment of the snapshot.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snapshot {
    pub cols: u16,
    pub rows: u16,
    pub lines: Vec<SnapshotLine>,
    pub cursor: SnapshotCursor,
    /// The palette **as it is now** — the one a program may have changed.
    ///
    /// ## Why the snapshot carries it
    ///
    /// Because the renderer has to draw what the program asked for, and the
    /// only place that knows the current colours is the terminal.
    ///
    /// ## Why it is the **live** palette and not the configured one
    ///
    /// A snapshot that carried the configured palette would draw the colours
    /// the person chose and ignore the ones the program asked for — which is
    /// the defect the mutation check in `tests/osc_colors.rs` exists to catch.
    pub palette: Palette,
    /// Whether the **default** colours are swapped (`DECSCNM`, mode `5`).
    ///
    /// ## Why the snapshot carries it and the cells do not
    ///
    /// `DECSCNM` swaps the terminal's **default** foreground and background —
    /// the two colours a cell uses when the program named neither. A cell that
    /// named its own colours is not touched, and a cell with **SGR 7**
    /// (inverse) is swapped by that rule and not by this one.
    ///
    /// The swap is therefore **not** a change to the cells: the grid holds
    /// what the program printed, and a grid that had its cells rewritten would
    /// give the copy buffer and the search the swapped text. So the flag
    /// travels with the snapshot and the **renderer** does the swap, once,
    /// where the default colours are resolved.
    pub reverse_video: bool,
}

/// One visible row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SnapshotLine {
    pub cells: Vec<SnapshotCell>,
    /// The row continues in the next one (a width wrap, not a `\n`).
    pub wrapped: bool,
}

impl SnapshotLine {
    /// The whole text of the row, with combining characters.
    ///
    /// A cell marked as a **continuation** contributes no character: it is the
    /// second half of a glyph from the cell to the left. Including it would make
    /// a row with one CJK character give "日 x" instead of "日x" — a space that
    /// exists in no character and that every golden test would compare as part
    /// of the content.
    pub fn text(&self) -> String {
        self.cells
            .iter()
            .filter(|c| c.width != CellWidth::Continuation)
            .map(|c| c.text.as_str())
            .collect()
    }
}

/// One cell, in a form that is readable and comparable.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SnapshotCell {
    /// The cell text: the whole grapheme cluster if it has one.
    pub text: String,
    /// The glyph's thickness in the grid.
    pub width: CellWidth,
    /// The colour **as it was specified**, not resolved to RGB.
    ///
    /// A resolved value would depend on the palette, which is a setting and not
    /// content; a golden file that keeps `Color::Indexed(196)` stays true when
    /// the theme changes, while one that keeps `(255,0,0)` becomes false as soon
    /// as the theme changes.
    pub fg: Color,
    /// The background colour, same as `fg`.
    pub bg: Color,
    /// The attributes, with public bits only.
    pub attrs: CellAttrs,
}

/// The cursor state.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SnapshotCursor {
    /// The 0-based column.
    pub col: u16,
    /// The 0-based row.
    pub row: u16,
    /// `DECTCEM`.
    pub visible: bool,
    /// The deferred wrap (`DECAWM`): the cursor is in the last column and the
    /// next character moves to the next row.
    pub pending_wrap: bool,
}

impl Snapshot {
    /// A snapshot of a grid, for a renderer in another crate.
    ///
    /// The public door to `from_grid`, which stays `pub(crate)`: the renderer
    /// lives in `emuterra-termgpu` and needs the screen, but the layout of a
    /// `Grid` is termcore's business.
    pub fn of(g: &Grid) -> Snapshot {
        Self::from_grid(g)
    }

    pub(crate) fn from_grid(g: &Grid) -> Snapshot {
        let cols = g.cols();
        // **Through the viewport**, not `rows_visible()`.
        //
        // A wheel that moved the viewport and a painter that ignored it would look like a
        // wheel that did nothing — and the symptom is "nothing moved on screen" rather than
        // a wrong number anywhere, so nothing but a screenshot would catch it.
        //
        // By **index**, not by iterating `rows_visible()`: the live screen is not the viewport
        // once you have scrolled back, and iterating the slice would draw **fewer rows the
        // further back you scrolled** — a window whose text shrinks as you read it. It also
        // clones nothing, because `Snapshot` copies out the cells anyway and a `Vec<Line>` per
        // frame is an allocation inside the frame.
        let out: Vec<SnapshotLine> = (0..g.rows() as usize)
            .map(|row| {
                // A row that does not exist is **empty**, not missing: the snapshot's rows
                // are the grid's rows, and a row past the end must be blank rather than a
                // short image. `row_text` already answers `""` for a row that is not there,
                // so it is the same rule said in one place.
                let line = g.line_at_viewport(row);
                let visible_count = line.as_ref().map_or(0, |l| l.visible(cols));
                let cells = (0..visible_count)
                    .map(|i| {
                        let l = line.as_ref().expect("visible_count > 0 implies a line");
                        let c = l.cell(i as u16);
                        SnapshotCell {
                            text: l.text_of(i as u16),
                            width: c.width(),
                            fg: c.fg(),
                            bg: c.bg(),
                            attrs: c.attrs(),
                        }
                    })
                    .collect();
                SnapshotLine {
                    cells,
                    wrapped: line.is_some_and(|l| l.wrapped),
                }
            })
            .collect();
        Snapshot {
            cols,
            rows: g.rows(),
            lines: out,
            cursor: SnapshotCursor {
                col: g.cursor().col,
                row: g.cursor().row,
                // **Hidden while the viewport is scrolled back.** The cursor belongs to the
                // live screen; drawing it on top of history is how a person ends up typing at
                // a prompt that is not there. Every terminal hides it, and a terminal that
                // does not is not a terminal.
                visible: g.modes().cursor_visible && !g.is_scrolled_back(),
                pending_wrap: g.pending_wrap(),
            },
            // The **live** palette, not the configured one: a program that changed
            // a colour must see that change in the next frame.
            palette: g.palette().clone(),
            // `DECSCNM` (mode 5): the default colours are swapped.
            reverse_video: g.modes().reverse_video,
        }
    }

    /// The text of one row.
    pub fn line_text(&self, row: usize) -> String {
        self.lines
            .get(row)
            .map(SnapshotLine::text)
            .unwrap_or_default()
    }

    /// A snapshot the renderer may draw into a **smaller** rectangle.
    ///
    /// ## Why the renderer needs one
    ///
    /// The renderer clips to the grid it is handed: it walks `lines` and, per
    /// line, `cells`. A pane that is narrower than its program's grid — a split
    /// whose divider is being dragged, where the programs are deliberately not
    /// resized until the release — therefore paints the columns past its band
    /// **over its neighbour**. Handing it a snapshot that holds only the columns
    /// and rows that fit makes the renderer's existing bound the pane's bound,
    /// without a scissor or a second clip rule in the pipeline.
    ///
    /// ## What is clipped with the cells
    ///
    /// * every line is cut to `cols` cells and only `rows` lines are kept;
    /// * a **wide** glyph that would be the last kept cell is dropped, because
    ///   its second column is outside the band — keeping it would paint two
    ///   cells from one;
    /// * the **cursor** is hidden when it falls outside the kept rectangle, so
    ///   no caret is drawn in the neighbour. The selection, the search matches
    ///   and the copy-mode cursor are per-cell `CellHighlight`s: the renderer
    ///   applies them only to cells it actually walks, so they are bounded by
    ///   the same cut;
    /// * the live palette and `DECSCNM` travel unchanged — they describe the
    ///   colours of the cells that **are** drawn.
    ///
    /// `cols` and `rows` larger than the snapshot's own are not a request to
    /// invent blank cells: the result never grows, which is what makes a pane
    /// that was dragged **outwards** draw its grid and leave the new area empty
    /// until the release resizes the program.
    pub fn clipped(&self, cols: u16, rows: u16) -> Snapshot {
        let cols = cols.min(self.cols);
        let rows = rows.min(self.rows);
        let lines = self
            .lines
            .iter()
            .take(rows as usize)
            .map(|line| {
                let mut cells: Vec<SnapshotCell> =
                    line.cells.iter().take(cols as usize).cloned().collect();
                // The second column of a wide glyph is its continuation cell; a
                // glyph whose first column is the last one kept would paint
                // across the edge, so it is not kept at all.
                if matches!(
                    cells.last(),
                    Some(cell) if cell.width == CellWidth::Wide
                ) {
                    cells.pop();
                }
                SnapshotLine {
                    cells,
                    wrapped: line.wrapped,
                }
            })
            .collect();
        Snapshot {
            cols,
            rows,
            lines,
            cursor: SnapshotCursor {
                col: self.cursor.col,
                row: self.cursor.row,
                visible: self.cursor.visible && self.cursor.col < cols && self.cursor.row < rows,
                pending_wrap: self.cursor.pending_wrap,
            },
            palette: self.palette.clone(),
            reverse_video: self.reverse_video,
        }
    }

    /// The whole screen, rows joined with `\n`.
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(SnapshotLine::text)
            .collect::<Vec<_>>()
            .join("\n")
    }
}
