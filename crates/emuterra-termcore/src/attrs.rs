//! BOLD ITALIC UNDERLINE(2b) BLINK INVERSE INVISIBLE STRIKE DBOX UNDERLINE_DOUBLE
//! CURLY OVERLINE").
//!
//! A single `u16` holds everything: 12 visible bits, one for `DECSCA` protection
//! and one **internal** for ZWJ joining of an emoji cluster.
//!
//! ## Why `underline` takes two bits
//!
//! SGR 4, SGR 4:2 and SGR 4:3 are three states of the **same** attribute
//! (single, double, curly). If those were three independent bits, `ESC[4m` would
//! have to cancel double and curly underlining, and `ESC[24m` would have to
//! erase all three — and `ESC[4:2m` could not "restore" double without writing
//! `ESC[24m;4:2m`. One number with two bits expresses exactly what SGR expresses.

/// Cell underlining.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Underline {
    /// No underlining (SGR 24).
    #[default]
    None,
    /// Single (SGR 4).
    Single,
    /// Double (SGR 4:2).
    Double,
    /// Curly/dripping (SGR 4:3).
    Curly,
}

impl Underline {
    const fn from_bits(v: u16) -> Self {
        match (v >> UNDERLINE_SHIFT) & 0b11 {
            0 => Underline::None,
            1 => Underline::Single,
            2 => Underline::Double,
            _ => Underline::Curly,
        }
    }

    fn to_bits(self) -> u16 {
        match self {
            Underline::None => 0,
            Underline::Single => 1,
            Underline::Double => 2,
            Underline::Curly => 3,
        }
    }
}

const BOLD: u16 = 1 << 0;
const ITALIC: u16 = 1 << 1;
const UNDERLINE_SHIFT: u16 = 2;
const UNDERLINE_MASK: u16 = 0b11 << UNDERLINE_SHIFT;
const BLINK: u16 = 1 << 4;
const INVERSE: u16 = 1 << 5;
const INVISIBLE: u16 = 1 << 6;
const STRIKE: u16 = 1 << 7;
const DBOX: u16 = 1 << 8;
const OVERLINE: u16 = 1 << 9;
const DIM: u16 = 1 << 10;
/// `DECSCA` — the cell is not erased by selective erase.
pub(crate) const PROTECTED: u16 = 1 << 11;
/// The internal bit: the next wide character is joined into this cell
/// (`👨‍👩‍👦`).
pub(crate) const ZWJ_PENDING: u16 = 1 << 12;

/// Everything publicly visible, including `PROTECTED` but **not** the ZWJ bit.
const VISIBLE: u16 = 0x0fff;

/// The attribute set of one cell.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CellAttrs(u16);

impl Default for CellAttrs {
    fn default() -> Self {
        CellAttrs::NONE
    }
}

impl CellAttrs {
    /// No attributes: `ESC[m` and `ESC[0m` produce exactly this.
    pub const NONE: CellAttrs = CellAttrs(0);

    pub const fn empty() -> Self {
        CellAttrs::NONE
    }

    /// Bold (SGR 1).
    pub const fn bold(self) -> bool {
        self.0 & BOLD != 0
    }
    pub fn set_bold(&mut self, v: bool) {
        self.0 = set(self.0, BOLD, v);
    }

    /// Dim/faint (SGR 2).
    pub const fn dim(self) -> bool {
        self.0 & DIM != 0
    }
    pub fn set_dim(&mut self, v: bool) {
        self.0 = set(self.0, DIM, v);
    }

    /// Italic (SGR 3).
    pub const fn italic(self) -> bool {
        self.0 & ITALIC != 0
    }
    pub fn set_italic(&mut self, v: bool) {
        self.0 = set(self.0, ITALIC, v);
    }

    /// Underlining: none, single, double or curly.
    pub const fn underline(self) -> Underline {
        Underline::from_bits(self.0)
    }
    pub fn set_underline(&mut self, v: Underline) {
        self.0 = (self.0 & !UNDERLINE_MASK) | (v.to_bits() << UNDERLINE_SHIFT);
    }

    /// Blinking (SGR 5).
    pub const fn blink(self) -> bool {
        self.0 & BLINK != 0
    }
    pub fn set_blink(&mut self, v: bool) {
        self.0 = set(self.0, BLINK, v);
    }

    /// Inverse colours (SGR 7).
    pub const fn inverse(self) -> bool {
        self.0 & INVERSE != 0
    }
    pub fn set_inverse(&mut self, v: bool) {
        self.0 = set(self.0, INVERSE, v);
    }

    /// Invisible text (SGR 8).
    pub const fn invisible(self) -> bool {
        self.0 & INVISIBLE != 0
    }
    pub fn set_invisible(&mut self, v: bool) {
        self.0 = set(self.0, INVISIBLE, v);
    }

    /// Strikethrough (SGR 9).
    pub const fn strike(self) -> bool {
        self.0 & STRIKE != 0
    }
    pub fn set_strike(&mut self, v: bool) {
        self.0 = set(self.0, STRIKE, v);
    }

    /// Double border (SGR 21).
    pub const fn double_box(self) -> bool {
        self.0 & DBOX != 0
    }
    pub fn set_double_box(&mut self, v: bool) {
        self.0 = set(self.0, DBOX, v);
    }

    /// Overline (SGR 53).
    pub const fn overline(self) -> bool {
        self.0 & OVERLINE != 0
    }
    pub fn set_overline(&mut self, v: bool) {
        self.0 = set(self.0, OVERLINE, v);
    }

    /// `DECSCA` protection — selective erase skips this cell.
    pub const fn protected(self) -> bool {
        self.0 & PROTECTED != 0
    }
    pub fn set_protected(&mut self, v: bool) {
        self.0 = set(self.0, PROTECTED, v);
    }

    /// The internal ZWJ joining state. **Not** part of `bits()`.
    pub(crate) const fn zwj_pending(self) -> bool {
        self.0 & ZWJ_PENDING != 0
    }
    pub(crate) fn set_zwj_pending(&mut self, v: bool) {
        self.0 = set(self.0, ZWJ_PENDING, v);
    }

    /// The publicly visible bits. The ZWJ bit is deliberately off.
    ///
    /// `tests/style.rs::visible_bits_do_not_contain_the_internal_zwj_bit` holds
    /// that boundary: without it the internal parser state would leak into the
    /// golden `.json` file and every later test would have to ignore it.
    pub const fn bits(self) -> u16 {
        self.0 & VISIBLE
    }

    /// Reconstructs from the public bits (the mask deliberately rejects ZWJ).
    pub const fn from_bits(bits: u16) -> Self {
        CellAttrs(bits & VISIBLE)
    }
}

const fn set(bits: u16, mask: u16, v: bool) -> u16 {
    if v {
        bits | mask
    } else {
        bits & !mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underline_doubling_is_one_piece_of_data_not_three_bits() {
        let mut a = CellAttrs::NONE;
        a.set_underline(Underline::Double);
        a.set_underline(Underline::Curly);
        assert_eq!(a.underline(), Underline::Curly);
        assert_eq!(
            a.bits().count_ones(),
            2,
            "underlining takes two bits, not three"
        );
    }

    #[test]
    fn from_bits_does_not_return_zwj() {
        assert_eq!(CellAttrs::from_bits(ZWJ_PENDING).bits(), 0);
    }

    #[test]
    fn all_marked_attributes_fit_into_one_u16() {
        let mut a = CellAttrs::NONE;
        a.set_bold(true);
        a.set_italic(true);
        a.set_underline(Underline::Single);
        a.set_blink(true);
        a.set_inverse(true);
        a.set_invisible(true);
        a.set_strike(true);
        a.set_double_box(true);
        a.set_overline(true);
        a.set_dim(true);
        assert_eq!(
            std::mem::size_of::<CellAttrs>(),
            2,
            "the attributes must fit into a `u16`"
        );
        assert_eq!(
            a.bits().count_ones(),
            10,
            "10 visible bits: underlining counts as 2"
        );
    }

    #[test]
    fn dim_is_a_visible_attribute_and_round_trips() {
        let mut attrs = CellAttrs::NONE;
        attrs.set_dim(true);
        assert!(attrs.dim());
        assert!(CellAttrs::from_bits(attrs.bits()).dim());
        attrs.set_dim(false);
        assert!(!attrs.dim());
    }
}
