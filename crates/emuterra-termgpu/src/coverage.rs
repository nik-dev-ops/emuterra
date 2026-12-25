//! ## The problem it solves, and why it is not a per-frame cost
//!
//! The surface is **sRGB** (`window.rs`, the first `is_srgb()` format the adapter
//! offers) and the glyph pass blends coverage as **linear alpha**. A glyph's
//! anti-aliased edge is then a blend between the foreground and the background in
//! the wrong space, and on light-on-dark text it comes out thinner and greyer than
//! the face drew it — the "washed" look of a capture. Fixing it per fragment would
//! cost a `pow` on every pixel of every glyph on screen.
//!
//! So it is applied **once**, to the bitmap, on the way into the atlas. A glyph is
//! rasterised once and then cached; after that the curve costs nothing at all, and
//! the render path is unchanged.
//!
//! ## The shape, and what each term is for
//!
//! ```text
//! g = a^(1/gamma)                      gamma moves every partial coverage: above
//!                                      1 it thickens (towards full), below 1 it
//!                                      thins (towards none), and it cannot move
//!                                      0 or 1
//! c = g + contrast · g · (1 - g)        contrast lifts the middle only: g·(1-g) is
//!                                      0 at both ends and 0.25 at the middle, so a
//!                                      stem's core and its untouched neighbour are
//!                                      untouched while the anti-aliased edge between
//!                                      them is lifted
//! ```
//!
//! Gamma is what a person reaches for and contrast is what they reach for when gamma
//! made the text look **bolder** rather than **heavier**.
//!
//! ## The identity is exact
//!
//! `gamma = 1.0, contrast = 0.0` returns the byte it was given, for **every** byte,
//! and the two ends are returned before any arithmetic. So the default ships a
//! curve that changes no pixel, and a person who does not want one has to ask for
//! it. `tests/coverage.rs` asserts all of it, and
//! `the_stem_peak_before_any_curve_exists_is_the_before` prints the figure the
//! defaults were chosen from.
//!
//! ## Why a gamma **below** one is honoured
//!
//! The curve used to clamp a gamma below 1 to 1, and the reason it gave was that
//! `a^(1/0.5)` *thins* every stem — "the opposite of what a key called gamma is for".
//! The **measurement** of the terminal text weight is what settled it, and it settled
//! it the other way:
//!
//! * the terminal's stems are **unhinted** — `fontdue` puts no stem on the
//!   pixel grid — while hinted rasterizers put them there;
//! * an unhinted stem spreads its ink over **three** columns where a hinted one
//!   puts it in two, and a stem spread over three columns reads **heavier** than
//!   the same ink in two, even though the two carry the same ink;
//! * so the only way to make the stems read as thin as hinted ones is to
//!   take the **fringe** off them, which is exactly what a gamma below 1 does.
//!
//! The clamp is gone, the schema's range reaches below 1, and the **default** is
//! still the value the measurement chose — see the evidence page for the numbers.

/// The smallest gamma the curve honours.
///
/// A gamma of 0.5 squares the coverage (`a^(1/0.5) = a²`), which is the
/// strongest thinning the schema offers. Below it the curve would throw away
/// almost all of the anti-aliasing and leave a staircase.
pub const MIN_GAMMA: f32 = 0.1;

/// The largest gamma the curve honours.
///
/// A gamma of 3 raises every partial coverage towards full (`a^(1/3)`), which
/// is the strongest thickening the schema offers.
pub const MAX_GAMMA: f32 = 3.0;

/// One coverage byte through the curve.
///
/// `gamma = 1.0, contrast = 0.0` is the identity, byte for byte.
///
/// * `gamma` is clamped to `MIN_GAMMA ..= MAX_GAMMA` rather than trusted: a
///   gamma of zero is a division by zero, and a gamma of a hundred is a curve
///   that turns every anti-aliased pixel into a solid one. Clamping rather
///   than trusting the caller keeps a hand-built `RenderMetrics` from inverting
///   the curve or exploding it.
/// * `contrast` is clamped to `0.0 ..= 1.0` for the same reason, and because a
///   value above 1 pushes the middle of the curve past 1 and the result would
///   have to be clamped back — which is a rounding artefact, not a curve.
/// * `0` and `255` are returned **before** any arithmetic. Lifting `0` paints ink
///   where the face drew none, which is a speck of colour in the middle of white
///   space; and both of them are the values a monotone curve has to fix anyway.
pub fn coverage(alpha: u8, gamma: f32, contrast: f32) -> u8 {
    if alpha == 0 || alpha == 255 {
        return alpha;
    }
    let a = f32::from(alpha) / 255.0;
    let g = a.powf(1.0 / gamma.clamp(MIN_GAMMA, MAX_GAMMA));
    let c = g + contrast.clamp(0.0, 1.0) * g * (1.0 - g);
    (c.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Whether a character is a **rule**: a box-drawing or block-element glyph.
///
/// ## Why the curve must not touch a rule
///
/// A rule is a line that meets another line. A `│` beside a `─` is **one**
/// line, and the join is a hairline of shared pixels: the vertical bar's last
/// column and the horizontal bar's last row. Thinning the coverage of either
/// takes ink out of that hairline, and a hairline with a hole in it is a seam
/// a person sees — a box drawn around a table, with a break in every corner.
///
/// So the curve is not applied to a rule at all: a rule is drawn with the
/// coverage the face gave it, and the text around it is drawn with the
/// curve. The two are different pictures on purpose.
pub fn is_rule(ch: char) -> bool {
    matches!(ch as u32, 0x2500..=0x259F)
}

/// The curve over a whole glyph bitmap, in place.
///
/// One pass, no allocation, and the length is not checked: this runs on a buffer
/// `fontdue` has just produced, so a length mismatch would be a bug in this crate
/// and would be caught by every test in `tests/coverage.rs`.
///
/// ## Why `&mut [u8]` and not a new `Vec<u8>`
///
/// The caller already owns the bitmap and is about to hand it to the atlas. A
/// function that returned a new buffer would mean allocating one more per glyph
/// and then dropping the original, for a transform that is two arithmetic
/// operations per byte.
pub fn apply(bitmap: &mut [u8], gamma: f32, contrast: f32) {
    // The identity is the default, and it is the common case: a window nobody has
    // tuned must not pay for a `powf` per texel of every glyph.
    if gamma == 1.0 && contrast == 0.0 {
        return;
    }
    for byte in bitmap.iter_mut() {
        *byte = coverage(*byte, gamma, contrast);
    }
}
