//! Colour: 16 basic, 256 indexed and truecolor.
//!
//! That is why `Color` is not made as `Option<(u8, u8, u8)>` (that is 8 B) but
//! as an enum with three shapes.
//!
//! `Default` is the **fourth** shape and is not the same as `Indexed(0)`. That
//! is the only mistake that is silently made in this file: an implementation
//! that resolves `Default` into index 0 turns `ESC[0m` into "reset to white",
//! and `reset` must restore the terminal's default theme, not index 0.
//! `tests/style.rs::default_color_resolves_to_the_background_not_to_the_palette`
//! holds that boundary.

/// The colour of one cell.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Color {
    /// The default terminal colour — from `Palette::fg()`/`Palette::bg()`.
    #[default]
    Default,
    /// From the 256-indexed palette (SGR `30..37`, `90..97`, `38;5;n`).
    Indexed(u8),
    /// Truecolor (SGR `38;2;r;g;b`).
    Rgb(u8, u8, u8),
}

impl Color {
    /// Whether this is the default colour (not an indexed one).
    pub fn is_default(self) -> bool {
        matches!(self, Color::Default)
    }

    /// Resolves the colour into concrete channels via the palette.
    ///
    /// The caller must have a palette: without one `Indexed` has nothing to
    /// mean, and `Default` has no theme to return.
    pub fn resolve(self, palette: &crate::palette::Palette) -> Rgb {
        match self {
            Color::Default => palette.fg(),
            Color::Indexed(i) => palette.get(i),
            Color::Rgb(r, g, b) => Rgb(r, g, b),
        }
    }
}

/// RGB without `Color`, for the places that **do not** have a default value
/// (palette, `OSC 4`, theme).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// The channels in order: red, green, blue.
    pub fn channels(self) -> (u8, u8, u8) {
        (self.0, self.1, self.2)
    }
}

/// The first 16 colours by the `xterm` values moved to [`crate::palette`] with
/// the palette they belong to — a colour and a palette are one subject, and the
/// palette is the one a program can now change.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_takes_four_bytes() {
        // This is the size claim that `tests/cell_budget.rs` checks on the whole
        // cell; here it is the cause that claim rests on.
        assert_eq!(std::mem::size_of::<Color>(), 4);
        assert_eq!(std::mem::size_of::<Rgb>(), 3);
    }
}
