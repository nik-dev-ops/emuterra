//! Programming ligatures: the **runs** of a row and the glyphs that span them.
//!
//! ## What this module is
//!
//! A ligature is not a character — it is **one glyph that stands for two or
//! three characters** (`->`, `==`, `=>`), and it only exists once the
//! characters are shaped **together**, with the context the font's `GSUB`
//! table asks for.
//!
//! So the work is in three steps, and this module owns the two that are not
//! the shaping itself:
//!
//! 1. the renderer groups the cells of a row into **runs** — neighbouring cells
//!    that look the same (the same colours, the same attributes, the same
//!    face) and are not interrupted by the cursor;
//! 2. a **shaper** shapes the run's text and says which glyphs cover more
//!    than one cell;
//! 3. the renderer draws those glyphs **over the cells they cover**, and draws
//!    every other cell exactly as it did before.
//!
//! ## Why the run breaks where it breaks
//!
//! A ligature is **one glyph with one colour**, so a run may only join cells
//! that would have been drawn the same way. The run therefore breaks at:
//!
//! - a **colour edge** (a different foreground or background),
//! - an **attribute edge** (bold, italic, underline, reverse),
//! - a **face edge** (the regular face and the real bold face are different
//!   fonts and a ligature cannot span both),
//! - the **cursor** — the caret sits between two cells, and a glyph drawn over
//!   the cell the caret is on hides it. Windows Terminal, WezTerm and kitty all
//!   break the run at the cursor, and so does this.
//!
//! Everything else — a word, a path, an operator — is one run, and the font
//! decides whether it becomes a ligature.
//!
//! ## The shaping is in [`crate::shaper`]
//!
//! The step between (1) and (3) — the OpenType shaping itself — lives in
//! [`crate::shaper`], which shapes a run with `harfrust`. The note this module
//! used to carry, that the Rust HarfBuzz ports do not apply the chained-context
//! substitutions (`GSUB` lookup type 6) of the programming-ligature faces, was
//! re-measured and found **wrong**: `->` in JetBrains Mono shapes to the
//! `hyphen_greater.liga` contextual alternate, in `harfrust` and `rustybuzz`
//! alike.
//!
//! These faces use `calt` contextual alternates that replace **each** character
//! with a ligature *part*, so the glyph count does not drop — [`spans`] (which
//! counts a ligature as one glyph over many cells) cannot see them, and
//! [`shaped_row`] is the drawing plan they need: every shaped glyph is anchored
//! at its own cluster's cell and drawn with its own metrics, the `.liga` part
//! reaching left over the space cell through its negative left bearing.
//!
//! The interface stays deliberately small: a shaper turns a run's text into
//! glyphs, and this module turns those glyphs into the per-cell drawing plan.

/// What makes two neighbouring cells belong to the **same run**.
///
/// Two cells with the same key are drawn the same way, so a ligature may
/// cover both. Everything that would make the two cells look different is in
/// here.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RunKey {
    /// The resolved foreground, as RGBA in `0..=1`.
    pub fg: [f32; 4],
    /// The resolved background, as RGBA in `0..=1`.
    pub bg: [f32; 4],
    /// The cell's attributes, as [`emuterra_termcore::CellAttrs::bits`].
    pub attrs: u16,
    /// Which face draws the cell — `0` is the terminal's regular face.
    pub face: u32,
}

/// One cell, as the ligature pass sees it.
#[derive(Clone, Copy, Debug)]
pub struct LigCell<'a> {
    /// The cell's text — usually one character, sometimes a whole grapheme
    /// cluster.
    pub text: &'a str,
    /// The cell's run key.
    pub key: RunKey,
}

/// A ligature: **one glyph** drawn over the cells `start..=end`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LigSpan {
    /// The first cell of the span (inclusive).
    pub start: usize,
    /// The last cell of the span (inclusive).
    pub end: usize,
    /// The glyph's index **in the font** — the number
    /// `fontdue::rasterize_indexed` takes.
    pub gid: u16,
}

/// One shaped glyph.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShapedGlyph {
    /// The glyph's index in the font.
    pub gid: u16,
    /// The index of the **first character** of the glyph's cluster in the text
    /// that was shaped.
    pub cluster: u32,
}

/// The runs of `cells`: the maximal stretches of cells that look the same.
///
/// A run breaks at a colour, attribute or face edge, and at the cursor.
pub fn runs(cells: &[LigCell<'_>], cursor: Option<usize>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < cells.len() {
        let mut end = start;
        while end + 1 < cells.len()
            && cells[end + 1].key == cells[start].key
            && cursor != Some(end + 1)
        {
            end += 1;
        }
        out.push((start, end));
        start = end + 1;
    }
    out
}

/// The ligatures of one run, from the run's shaped glyphs.
///
/// `owner` says which cell every character of the run's text belongs to, and
/// `glyphs` are the shaped glyphs of that text. A glyph that covers more than
/// one cell is a ligature; the others are the characters the font drew on
/// their own, and the renderer draws those the way it always did.
pub fn run_spans(owner: &[usize], glyphs: &[ShapedGlyph], end: usize) -> Vec<LigSpan> {
    let mut out = Vec::new();
    for (index, glyph) in glyphs.iter().enumerate() {
        let Some(&first) = owner.get(glyph.cluster as usize) else {
            continue;
        };
        // The last character of the glyph's cluster is the character before the
        // next glyph's cluster — the cluster of the next glyph is where this
        // one's run of characters ends.
        let next = glyphs
            .get(index + 1)
            .and_then(|next| owner.get(next.cluster as usize))
            .copied()
            .unwrap_or(end + 1);
        if next <= first + 1 {
            // One cell, or less: not a ligature.
            continue;
        }
        if glyph.gid == 0 {
            // `.notdef` is the font's "no such glyph", never a ligature.
            continue;
        }
        out.push(LigSpan {
            start: first,
            end: next - 1,
            gid: glyph.gid,
        });
    }
    out
}

/// The ligatures of a row: the runs the font joined into one glyph.
///
/// `cursor` is the column the caret is on, if it is on this row. A run never
/// spans it, so the caret is never hidden under a ligature.
///
/// `shape` is the shaper: it takes the run's text and returns the run's
/// glyphs. It is a parameter and not a trait object so a test can hand over a
/// fake shaper, and the renderer calls it once per run. This counts a ligature
/// as **one glyph over many cells**; the `calt` faces that replace each
/// character with a part use [`shaped_row`] instead.
pub fn spans<F>(cells: &[LigCell<'_>], cursor: Option<usize>, shape: F) -> Vec<LigSpan>
where
    F: Fn(&str) -> Vec<ShapedGlyph>,
{
    let mut out = Vec::new();
    for (start, end) in runs(cells, cursor) {
        let mut text = String::new();
        let mut owner: Vec<usize> = Vec::new();
        for (index, cell) in cells.iter().enumerate().take(end + 1).skip(start) {
            for c in cell.text.chars() {
                text.push(c);
                owner.push(index);
            }
        }
        let glyphs = shape(&text);
        // Nothing was joined: the font drew every character on its own.
        if glyphs.len() >= owner.len() {
            continue;
        }
        out.extend(run_spans(&owner, &glyphs, end));
    }
    out
}

/// One cell's ligature shaping: whether the cell is drawn from shaped glyphs
/// (rather than per character) and which shaped glyphs are **anchored** at it.
///
/// A glyph is anchored at the cell its cluster's first character belongs to.
/// For the `calt` faces (JetBrains Mono) every character keeps a glyph — the
/// first becomes a space, the last the `.liga` part whose ink reaches left over
/// the space — so each cell of a run is anchored by exactly one glyph. A face
/// that joins characters into a **single** wide glyph anchors it at the first
/// cell and leaves the rest with no glyph of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellShape {
    /// `true` when the cell is inside a shaped run: draw [`glyphs`](Self::glyphs)
    /// and **not** the cell's own characters. `false` leaves the cell to the
    /// per-character path, exactly as before.
    pub shaped: bool,
    /// The shaped glyphs anchored at this cell, in shaping order.
    pub glyphs: Vec<ShapedGlyph>,
}

/// Shape a row's runs and anchor every shaped glyph at its cluster's cell.
///
/// This is the drawing plan the `calt` ligature faces need: the glyph **count**
/// does not drop (each character is replaced by a ligature *part*), so the
/// span-counting [`spans`] cannot see them — but the glyph **ids** change, and
/// each shaped glyph is drawn at its own cluster's cell with its own metrics.
///
/// Only runs of **two or more** cells are shaped: a single cell has no
/// neighbour to join, so it stays on the per-character path. `cursor` breaks a
/// run exactly as in [`runs`], so the caret is never hidden under a ligature.
pub fn shaped_row<F>(cells: &[LigCell<'_>], cursor: Option<usize>, shape: F) -> Vec<CellShape>
where
    F: Fn(&str, u32) -> Vec<ShapedGlyph>,
{
    let mut out: Vec<CellShape> = (0..cells.len()).map(|_| CellShape::default()).collect();
    for (start, end) in runs(cells, cursor) {
        if start == end {
            continue;
        }
        let mut text = String::new();
        let mut owner: Vec<usize> = Vec::new();
        for (index, cell) in cells.iter().enumerate().take(end + 1).skip(start) {
            for c in cell.text.chars() {
                text.push(c);
                owner.push(index);
            }
        }
        let glyphs = shape(&text, cells[start].key.face);
        for cell in &mut out[start..=end] {
            cell.shaped = true;
        }
        for glyph in glyphs {
            if let Some(&cell) = owner.get(glyph.cluster as usize) {
                out[cell].glyphs.push(glyph);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> RunKey {
        RunKey {
            fg: [1.0, 1.0, 1.0, 1.0],
            bg: [0.0, 0.0, 0.0, 1.0],
            attrs: 0,
            face: 0,
        }
    }

    fn cells<'a>(texts: &[&'a str]) -> Vec<LigCell<'a>> {
        texts
            .iter()
            .map(|t| LigCell {
                text: t,
                key: key(),
            })
            .collect()
    }

    #[test]
    fn a_run_is_the_cells_that_look_the_same() {
        let row = cells(&["-", ">", "x"]);
        assert_eq!(runs(&row, None), vec![(0, 2)]);
    }

    #[test]
    fn a_colour_edge_breaks_the_run() {
        let mut row = cells(&["-", ">", "x"]);
        row[1].key.bg = [0.5, 0.0, 0.0, 1.0];
        assert_eq!(runs(&row, None), vec![(0, 0), (1, 1), (2, 2)]);
    }

    #[test]
    fn an_attribute_edge_breaks_the_run() {
        let mut row = cells(&["-", ">", "x"]);
        row[1].key.attrs = 1;
        assert_eq!(runs(&row, None), vec![(0, 0), (1, 1), (2, 2)]);
    }

    #[test]
    fn a_face_edge_breaks_the_run() {
        let mut row = cells(&["-", ">", "x"]);
        row[1].key.face = 1;
        assert_eq!(runs(&row, None), vec![(0, 0), (1, 1), (2, 2)]);
    }

    #[test]
    fn the_cursor_breaks_the_run() {
        let row = cells(&["-", ">", "x"]);
        assert_eq!(runs(&row, Some(1)), vec![(0, 0), (1, 2)]);
    }

    #[test]
    fn a_glyph_over_two_cells_is_a_ligature() {
        let row = cells(&["-", ">"]);
        // A shaper that joins "-" and ">" into one glyph.
        let spans = spans(&row, None, |text| {
            if text == "->" {
                vec![ShapedGlyph {
                    gid: 42,
                    cluster: 0,
                }]
            } else {
                text.chars()
                    .enumerate()
                    .map(|(i, _)| ShapedGlyph {
                        gid: 7,
                        cluster: i as u32,
                    })
                    .collect()
            }
        });
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].start, 0);
        assert_eq!(spans[0].end, 1);
        assert_eq!(spans[0].gid, 42);
    }

    #[test]
    fn a_shaper_that_joins_nothing_gives_no_span() {
        let row = cells(&["-", ">", "x"]);
        let spans = spans(&row, None, |text| {
            text.chars()
                .enumerate()
                .map(|(i, _)| ShapedGlyph {
                    gid: 7,
                    cluster: i as u32,
                })
                .collect()
        });
        assert!(spans.is_empty());
    }

    #[test]
    fn the_cursor_keeps_the_ligature_away() {
        let row = cells(&["-", ">"]);
        let spans = spans(&row, Some(1), |text| {
            if text == "->" {
                vec![ShapedGlyph {
                    gid: 42,
                    cluster: 0,
                }]
            } else {
                text.chars()
                    .enumerate()
                    .map(|(i, _)| ShapedGlyph {
                        gid: 7,
                        cluster: i as u32,
                    })
                    .collect()
            }
        });
        assert!(spans.is_empty(), "the caret's cell is not under a glyph");
    }
}
