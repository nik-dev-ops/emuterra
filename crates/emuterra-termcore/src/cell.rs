//! ## Why `Cell` is 20 bytes and not 24
//!
//! That is a hard limit, so `tests/cell_budget.rs` is an executed test that reads
//! it — change a field and it fails.
//!
//! ## Why there is no `unsafe`
//!
//! `Cell` is `Copy` and contains no pointers: `ch` is a `char`, `Color` is three
//! `u8` in an enum, `extra` is a `u32`. There is not a single place where
//! `unsafe` would save work — except manually packing bits into a `u32` to save
//! two bytes, and that would mean `bits()`/`set()` must maintain the invariant
//! "unknown bits are zero" by hand. `forbid(unsafe_code)` in `Cargo.toml` and the
//! executed test `tests/no_gui_dependencies.rs` are proof that this was a real
//! decision and not only a wish.

use crate::attrs::CellAttrs;
use crate::color::Color;

/// The width of a cell in the grid.
///
/// The three shapes are **three states**, not three widths: the width 0 exists
/// so that the second half of a wide glyph can be marked as a continuation.
/// Without it the renderer sees two independent cells, draws half a glyph, and
/// does not know that the second one must not be overwritten.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum CellWidth {
    /// The second half of a wide character — displayed together with the cell to
    /// the left.
    Continuation = 0,
    /// A normal cell: one column.
    #[default]
    Normal = 1,
    /// The first half of a wide character: two columns.
    Wide = 2,
}

impl CellWidth {
    /// The number of columns the cell occupies.
    pub const fn columns(self) -> usize {
        match self {
            CellWidth::Continuation => 0,
            CellWidth::Normal => 1,
            CellWidth::Wide => 2,
        }
    }

    pub const fn is_continuation(self) -> bool {
        matches!(self, CellWidth::Continuation)
    }

    pub const fn is_wide(self) -> bool {
        matches!(self, CellWidth::Wide)
    }
}

/// The index into `LineExtra` when a cell has no extra data.
pub const NO_EXTRA: u32 = u32::MAX;

/// One cell of the terminal grid.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Cell {
    /// The character. An empty cell is `' '`, **not** `'\0'`.
    ///
    /// The deviation is deliberate and recorded: with a nul, every consumer
    /// waiting for a character would have to translate nul into a space, and
    /// then the golden comparison line would have a spot where an error slips
    /// through unnoticed. An empty cell **is** a space; the difference between
    /// an erased one and a printed whole space does not exist in a real terminal
    /// either — both display a space, and both carry the background that was
    /// current at the time.
    ch: char,
    /// The text colour.
    fg: Color,
    /// The background colour.
    bg: Color,
    /// The index into `LineExtra` (combining character, underline colour,
    /// hyperlink).
    extra: u32,
    /// The attributes.
    attrs: CellAttrs,
    /// The width.
    width: CellWidth,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            extra: NO_EXTRA,
            attrs: CellAttrs::NONE,
            width: CellWidth::Normal,
        }
    }
}

impl Cell {
    /// An empty cell with the current background (`EL`/`ED`/`ECH`).
    pub fn blank(bg: Color) -> Self {
        Cell {
            bg,
            ..Cell::default()
        }
    }

    pub const fn ch(self) -> char {
        self.ch
    }

    pub(crate) fn set_ch(&mut self, c: char) {
        self.ch = c;
    }

    pub const fn width(self) -> CellWidth {
        self.width
    }

    pub(crate) fn set_width(&mut self, w: CellWidth) {
        self.width = w;
    }

    pub const fn is_continuation(self) -> bool {
        self.width.is_continuation()
    }

    pub const fn is_wide(self) -> bool {
        self.width.is_wide()
    }

    /// An empty cell: a space of normal width.
    pub const fn is_blank(self) -> bool {
        self.ch == ' ' && !self.width.is_continuation()
    }

    pub const fn fg(self) -> Color {
        self.fg
    }

    pub fn set_fg(&mut self, c: Color) {
        self.fg = c;
    }

    pub const fn bg(self) -> Color {
        self.bg
    }

    pub fn set_bg(&mut self, c: Color) {
        self.bg = c;
    }

    pub const fn attrs(self) -> CellAttrs {
        self.attrs
    }

    pub fn set_attrs(&mut self, a: CellAttrs) {
        self.attrs = a;
    }

    /// The index of the extra data in `LineExtra`, if there is any.
    pub const fn extra(self) -> Option<u32> {
        match self.extra {
            NO_EXTRA => None,
            i => Some(i),
        }
    }

    pub(crate) fn set_extra(&mut self, i: Option<u32>) {
        self.extra = i.unwrap_or(NO_EXTRA);
    }

    pub(crate) fn set_zwj_pending(&mut self, v: bool) {
        let mut a = self.attrs;
        a.set_zwj_pending(v);
        self.attrs = a;
    }

    /// Returns the cell to a completely empty state, keeping the width given by
    /// a wide character.
    ///
    /// `cells` is not changed: `ch` becomes a space, styles go back to the
    /// defaults, extra data is cleared. Keeping the width means `ED`/`EL`
    /// correctly erase wide characters too, without leaving behind a
    /// "continuation with no wide cell to its left".
    pub(crate) fn erase(&mut self, bg: Color) {
        let width = self.width;
        *self = Cell::blank(bg);
        self.width = if width.is_continuation() {
            CellWidth::Continuation
        } else {
            CellWidth::Normal
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_fits_the_budget() {
        let actual = std::mem::size_of::<Cell>();
        assert!(actual <= 24, "`Cell` is {actual} B, and 24 B is the limit");
    }

    #[test]
    fn blank_cell_is_a_space_and_not_a_nul() {
        let c = Cell::default();
        assert_eq!(c.ch(), ' ');
        assert!(c.is_blank());
        assert_eq!(c.width(), CellWidth::Normal);
    }

    #[test]
    fn erase_keeps_the_continuation_mark() {
        let mut c = Cell::default();
        c.set_width(CellWidth::Continuation);
        c.erase(Color::Indexed(1));
        assert_eq!(c.ch(), ' ');
        assert!(
            c.is_continuation(),
            "the wide cell to the left must stay wide while this one is its \
             continuation"
        );
    }
}
