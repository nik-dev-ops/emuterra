//! Colour resolution: a cell's colour as specified, to RGBA in 0..=1.
//!
//! `Default` resolves to the palette's default text colour.
//!
//! ## The table that used to be here
//!
//! This file used to carry `ANSI_16_DEFAULT` and `xterm256_cube`: the
//! renderer's **own** copy of the palette, which nothing a program said could
//! change. `OSC 4` needs a per-session palette, and a palette the renderer
//! owns is a palette the program cannot change.
//!
//! What replaced them is [`emuterra_termcore::palette::Palette`] — 256 entries
//! plus the default text colours — read out of the snapshot every frame. The
//! xterm cube above the sixteen is **not** lost with the table: it is computed
//! by formula in `emuterra-termcore`, where the protocol's colours belong.
//!
//! ## What is a protocol constant here and what is not
//!
//! Indices **16..=255** are the xterm cube and the grey ladder, and they are
//! computed by formula because they are fixed by the protocol: a terminal that
//! disagreed with them would mis-colour every remote program's output.
//!
//! Indices 0..=15 are **not** a protocol constant. They are a palette, a
//! product decision, and it lives in `emuterra-session`'s `themes.rs` with its
//! licence-adjacent provenance and its WCAG audit. The renderer reads them out
//! of the palette the session was built with.

use emuterra_termcore::syntax::Slot;
use emuterra_termcore::{CellAttrs, Color, Underline};

/// **SGR 1 on a palette colour uses the bright column**.
///
/// ## What it touches, and what it must not
///
/// Only [`Color::Indexed`] in 0..=7. Everything else is returned unchanged, and
/// each exclusion is a rule rather than an omission:
///
/// * **Index 8..=15** is already bright. Adding 8 again would walk out of the
///   palette and into the xterm cube at index 17, which is a *different colour* —
///   a bold bright red would turn into `#0000d7`'s neighbour. It is bounded by
///   `< 8` rather than by a modulo, so it cannot walk off at all.
/// * **`Color::Default`** is not an index. Brightening it would turn "the
///   terminal's text colour" into "index 8", which is a fixed colour that ignores
///   both the palette's `fg` and `terminal.foreground`.
/// * **`Color::Rgb`** is a program's own truecolour.
///
/// The **background** is never passed here: SGR 1 has no effect on a background in
/// any terminal, and "bold text on a red background" brightening that background
/// would change the colour a program chose for its own box.
pub fn bold_bright(c: Color, enabled: bool) -> Color {
    if !enabled {
        return c;
    }
    match c {
        Color::Indexed(i) if i < 8 => Color::Indexed(i + 8),
        other => other,
    }
}

/// The relative luminance of a colour, in the **linear** values the renderer
/// works in.
///
/// The three coefficients are the sRGB ones (`0.2126`, `0.7152`, `0.0722`), and
/// the values are already linear, so this is the luminance and not a gamma
/// correction of one.
pub fn luminance(colour: [f32; 4]) -> f32 {
    0.2126 * colour[0] + 0.7152 * colour[1] + 0.0722 * colour[2]
}

/// Whether the text is **lighter** than the ground it is drawn on.
///
/// ## Why the coverage curve needs to know
///
/// The coverage curve's direction depends on which half of the sRGB curve the
/// text and its ground sit in: light text on a dark ground is thinned, dark
/// text on a light ground is **thickened**, because the two are blended in
/// opposite halves of the curve and a hinting rasterizer corrects for
/// both.
///
/// So the renderer answers this per **glyph run** — it knows the foreground
/// and the background of every run it draws — and the curve follows.
pub fn is_lighter(fg: [f32; 4], bg: [f32; 4]) -> bool {
    luminance(fg) > luminance(bg)
}

/// Blends dim text halfway toward the resolved cell background.
pub fn dim_foreground(fg: [f32; 4], bg: [f32; 4], enabled: bool) -> [f32; 4] {
    if !enabled {
        return fg;
    }
    [
        (fg[0] + bg[0]) * 0.5,
        (fg[1] + bg[1]) * 0.5,
        (fg[2] + bg[2]) * 0.5,
        fg[3],
    ]
}

/// The colour syntax highlighter draws a slot in.
///
/// ## Why **indices** and not hex values
///
/// Indices are resolved by [`Colors::at`], which is the one place a palette colour
/// becomes pixels.
///
/// ## Why a **free function** and not a field on `Colors`
///
/// For the same reason [`bold_bright`] is one: the rule is about a **cell** and
/// a **slot**, it holds no state, and a method on the palette would be able to
/// be called with the wrong palette. Two arguments, no receiver.
///
/// ## What it does *not* do
///
/// * **`Not the background`.** A highlight replaces the foreground.
/// * **`Not Rgb on the way in`.** `cell_fg` is returned untouched whenever the
///   slot does not name a colour — `Underline` and `Blinking` change attributes,
///   not hue — which is the same boundary [`bold_bright`] draws.
/// * **`Not the attributes`.** Underline and Blink are answered by
///   [`syntax_attribute`] beside this, because they are not colours and a
///   `Color` cannot carry them.
pub fn syntax_colour(cell_fg: Color, slot: Option<Slot>) -> Color {
    match slot {
        Some(Slot::Red) => Color::Indexed(1),
        Some(Slot::Green) => Color::Indexed(2),
        Some(Slot::Yellow) => Color::Indexed(3),
        Some(Slot::Blue) => Color::Indexed(4),
        Some(Slot::Magenta) => Color::Indexed(5),
        Some(Slot::Cyan) => Color::Indexed(6),
        // `Underline` and `Blinking` are attributes, not colours; so is no slot
        // at all. All three leave the cell's own foreground exactly as it was.
        Some(Slot::Underline) | Some(Slot::Blinking) | None => cell_fg,
    }
}

/// The **attribute** half of [`syntax_colour`]: what the Underline and Blinking
/// slots do, which is a rule drawn under the glyph and nothing else.
///
/// ## Why Blinking underlines, and why that is recorded rather than hidden
///
/// The grid's `CellAttrs` **has** a blink bit (SGR 5) and this renderer **does
/// not animate it**: a blink needs a clock, and the only clock in `emuterra-ui`
/// is the caret's ([`crate::cursor::blink_on`]), which is why the grid's blink is
/// drawn as nothing at all today. So `Blinking` cannot blink.
///
/// The honest alternative would be to draw nothing for it. Underlining is the nearest thing
/// the pipeline can already draw, it is what the slot *looks* like in the program, and it
/// is reversible by the person who wrote the definition. When `CellAttrs::blink` is drawn,
/// this arm changes and its test changes with it.
///
/// ## What it does *not* do
///
/// It **does not take the cell's attributes away**.
pub fn syntax_attribute(cell_attrs: CellAttrs, slot: Option<Slot>) -> CellAttrs {
    let mut attrs = cell_attrs;
    if matches!(slot, Some(Slot::Underline) | Some(Slot::Blinking))
        && attrs.underline() == Underline::None
    {
        attrs.set_underline(Underline::Single);
    }
    attrs
}

/// Resolve a colour to linear RGBA (0..=1).
///
/// `default` is the colour a `Color::Default` resolves to, and **the caller chooses
/// which one it is** — the foreground for text, the background for a cell fill.
/// That is why there is no `fg: bool` parameter here: the same enum value means two
/// different things, and encoding that in *which colour you pass* is clearer than in
/// a flag beside it.
///
/// ## The palette is the **session's**
///
/// An indexed colour is looked up in the palette the snapshot carries — the one
/// the session was built with, changed by whatever the program has said since.
/// That is what makes `OSC 4` reach the pixels, and it is why the renderer's
/// own table is gone: a table the renderer owns is a table no program can
/// change.
///
/// A **truecolour** cell is returned untouched.
pub fn resolve(
    c: Color,
    default: [f32; 4],
    palette: &emuterra_termcore::palette::Palette,
) -> [f32; 4] {
    match c {
        Color::Default => default,
        Color::Rgb(r, g, b) => [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0],
        Color::Indexed(i) => crate::palette::linear(palette.get(i)),
    }
}
