//! One rule for "what colour is this hex", shared by every crate that draws.
//!
//! ## Why this is a module and not a function in `emuterra-ui`
//!
//! The three functions below used to live in `emuterra-ui::chrome`, and they were
//! reached from there by the chrome, by `icons.rs` and by fourteen tests.
//!
//! **One definition**. The schema lives in this crate, the colour values live in
//! this crate, and the conversion between a written colour and a value a vertex
//! buffer can hold lives here too.
//!
//! `emuterra-ui::chrome` re-exports all three under their old names, so every
//! caller is unchanged and there is still one implementation.
//!
//! ## What "linear" means here
//!
//! The surface picks the first **sRGB** format the adapter offers
//! (`emuterra-ui/src/window.rs`, `caps.formats.iter().find(|f| f.is_srgb())`),
//! and the renderer writes **linear** values into it. Everything the painter
//! sends to the GPU is therefore linear, and every hex in a theme, in
//! `defaults.rs` or in somebody's `settings.toml` is sRGB. [`srgb_to_linear`] is
//! the conversion, and it is not academic: a `#1e1e1e` written as
//! `0x1e / 255 = 0.118` linear is *displayed* as `0.118^(1/2.2) ≈ 0.38`, a
//! washed-out grey where a dark one was asked for. The swapchain reads back as
//! roughly 95/255 for it; **95 is the tell**.

/// One sRGB channel to linear.
///
/// The standard transfer function, and it is here because of a **measured**
/// defect, recorded in `chrome.rs`'s own copy of this comment before the
/// function moved: the surface picks the first **sRGB** format the adapter
/// offers, and the renderer writes linear values into it. So a `#2b2b2b`
/// written as `0x2b / 255 = 0.169` linear is displayed as `0.169^(1/2.2) ≈ 0.44`
/// — a washed-out grey where a dark one was asked for.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// One **linear** channel to an sRGB byte.
///
/// The inverse of [`srgb_to_linear`], and it exists for the icon pipeline: the
/// twenty theme roles are linear (a vertex buffer holds linear), and an icon's
/// bytes go into an `Rgba8Unorm` texture, which is sRGB by definition.
/// Converting once, here, is what stops `servers` from being drawn a third
/// darker than `icon_blue` says it is.
///
/// **Rounded, not truncated.** `32.6` becomes `33`: the tint's job is to put the
/// theme's colour into the texture, and a truncation takes half a step off every
/// channel, which on `icon_grey` — the flattest of the six — is visible as a
/// tint the role does not name. The clamp is what stops a floating-point
/// overshoot at `1.0` becoming `255` and at `0.0` wrapping to `255` as well.
pub fn linear_to_srgb(c: f32) -> u8 {
    let v = c.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The **256-entry table** that encodes a linear byte into its sRGB byte.
///
/// ## Why a table and not a call per pixel
///
/// A frame is `width × height` pixels with three channels each, so encoding a
/// frame with [`linear_to_srgb`] is three `powf` calls per pixel — two million
/// of them for one 1200×800 window, on the path that can least afford them. A
/// linear byte is one of 256 values, so the whole conversion is a 256-entry
/// table and a lookup.
///
/// ## Why it is **not** a second spelling of the transfer function
///
/// Every entry is [`linear_to_srgb`] applied to that byte, and the test in this
/// module pins that: the table and the function cannot drift apart.
///
/// ## What it is for
///
/// The framebuffer is **linear** and the surface that holds it is an **sRGB**
/// one. The GPU's surface encodes in hardware; the CPU path's does not, and
/// without the encoding every colour is shown — and photographed — as a colour
/// the theme never chose. Measured: the settings panel's `#262525` was
/// presented as `#050505`, the sidebar's `#1b1a1a` as `#030303`.
pub fn linear_byte_to_srgb_table() -> &'static [u8; 256] {
    static TABLE: std::sync::LazyLock<[u8; 256]> = std::sync::LazyLock::new(|| {
        let mut table = [0u8; 256];
        for (byte, slot) in table.iter_mut().enumerate() {
            *slot = linear_to_srgb(byte as f32 / 255.0);
        }
        table
    });
    &TABLE
}

/// One **linear** colour mixed `amount` of the way **toward white**.
///
/// ## Why this is colour arithmetic and not a theme role
///
/// The two lines of a bevel have to say "this surface is nearer the light than
/// its fill is". A role cannot say that: `surface_3` is the lightest plane in
/// the dark themes and the darkest one in the light theme, so a highlight taken
/// from it would be a raised edge in `emuterra-dark` and a sunken one in
/// `emuterra-light`. The two lines are therefore **derived from the fill they
/// sit on**, and the derivation lives here with the other colour arithmetic.
///
/// ## Linear, like everything the painter sends
///
/// The mix is on the **linear** channel values — the representation the tree
/// stores and the GPU presents (see [`srgb_to_linear`]). Mixing the sRGB bytes
/// instead would make the same `amount` a bigger step at the dark end than at
/// the light one, and the bevel would look deeper on a dark theme than on a
/// light one.
///
/// ## The alpha is not mixed
///
/// A bevel line inherits the alpha of the surface it is drawn on. Mixing the
/// alpha toward white's 1.0 would make a translucent surface's highlight
/// opaque, which is a second, invisible change to a colour the caller chose.
pub fn highlight(colour: [f32; 4], amount: f32) -> [f32; 4] {
    let a = amount.clamp(0.0, 1.0);
    [
        (colour[0] + (1.0 - colour[0]) * a).clamp(0.0, 1.0),
        (colour[1] + (1.0 - colour[1]) * a).clamp(0.0, 1.0),
        (colour[2] + (1.0 - colour[2]) * a).clamp(0.0, 1.0),
        colour[3],
    ]
}

/// One **linear** colour mixed `amount` of the way **toward black**.
///
/// The other half of a bevel, and [`highlight`]'s doc explains why the pair is
/// derived from the fill rather than read from a role, why the mix is linear,
/// and why the alpha is carried through.
///
/// ## The amount cannot do the same work at both ends of the range
///
/// A shadow has only as far to go as the fill's own distance from black, and a
/// highlight only as far as its distance from white. Measured on
/// `emuterra-dark`'s `surface_2` (`#2b2b2b`) at the shipped step of `0.25`, the
/// highlight lands on byte **141** and the shadow on byte **37**; on
/// `emuterra-light`'s `surface_2` (`#e2e2e8`) the highlight lands on **234** and
/// the shadow on **199**. So on a dark fill the light line carries the edge and
/// the dark line is a small, deliberate step; on a light fill it is the other
/// way round. That asymmetry is a property of mixing toward the two ends, not a
/// tuning error, and it is why the bevel needs **both** lines: each one carries
/// in the themes the other cannot reach.
pub fn shadow(colour: [f32; 4], amount: f32) -> [f32; 4] {
    let a = amount.clamp(0.0, 1.0);
    [
        (colour[0] * (1.0 - a)).clamp(0.0, 1.0),
        (colour[1] * (1.0 - a)).clamp(0.0, 1.0),
        (colour[2] * (1.0 - a)).clamp(0.0, 1.0),
        colour[3],
    ]
}

/// `#rrggbb` or `#rgb` to **linear** RGBA in 0..=1.
///
/// Linear, because that is what a vertex buffer holds and what the shader
/// multiplies; the sRGB encode happens in the surface. See [`srgb_to_linear`]
/// for why that distinction is not academic.
///
/// `None` for anything it cannot read without guessing — a missing `#`, an odd
/// digit count, a non-hex digit — because a colour that is **wrong** is worse
/// than a colour that is **absent**: every caller here has a fallback that is a
/// real colour from a theme.
pub fn hex_to_rgba(hex: &str) -> Option<[f32; 4]> {
    let digits: Vec<u32> = hex
        .trim()
        .strip_prefix('#')?
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16))
        .collect::<Option<Vec<u32>>>()?;
    // `digits` holds **one entry per character**, so `#2b2b2b` is
    // `[2, 11, 2, 11, 2, 11]` and not `[43, 43, 43]`. Reading indices 0, 1, 2 of
    // the six-digit form is the bug this comment exists for: it returns
    // `Some([2/255, 11/255, 2/255])` for a mid-grey, silently, and a window
    // painted in the wrong shade looks like a rendering fault.
    let rgb = match digits.len() {
        // `#rgb`: one digit per channel, doubled. 0xf -> 0xff.
        3 => [digits[0] * 17, digits[1] * 17, digits[2] * 17],
        // `#rrggbb`: two digits per channel, so the pairs are 0/1, 2/3, 4/5.
        6 => [
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
        ],
        // `#rgba` is a colour, but a terminal palette has no alpha, and guessing
        // which half is which would be worse than refusing.
        _ => return None,
    };
    Some([
        srgb_to_linear(rgb[0] as f32 / 255.0),
        srgb_to_linear(rgb[1] as f32 / 255.0),
        srgb_to_linear(rgb[2] as f32 / 255.0),
        1.0,
    ])
}

/// The **inventory** of the colour settings — the 22 schema keys whose value is
/// a hex colour, spelled out and not pattern-matched.
///
/// ## Why a list and not a pattern
///
/// The window used to answer "is this a colour row" with a ten-key list **plus**
/// the pattern `ui.*_bg` — and the pattern swept in four keys whose values no
/// painter reads. An explicit list is the one answer three readers ask: the row's
/// swatch, the picker's door, and the grammar that validates the value on write. A
/// key that is not here is not a colour, whatever its name looks like;
/// `terminal.palette` is the proof — it names colours but holds an **enum**, and it
/// is deliberately not in this list.
///
/// The four entries that used to have **no runtime reader** (`ui.quick_connect_bg`,
/// `ui.tab_bar_bg`, `ui.tab_inactive_bg`, `ui.status_bar_bg`) **stay** in the list:
/// the picker opens on them because the row shows a colour.
pub const COLOUR_KEYS: [&str; 22] = [
    "ui.chrome_bg",
    "ui.menu_bar_bg",
    "ui.toolbar_bg",
    "ui.quick_connect_bg",
    "ui.sidebar_bg",
    "ui.tab_bar_bg",
    "ui.tab_active_bg",
    "ui.tab_inactive_bg",
    "ui.status_bar_bg",
    "ui.status_date_bg",
    "ui.status_time_bg",
    "ui.status_path_bg",
    "ui.text_primary",
    "ui.text_muted",
    "ui.text_on_accent",
    "ui.accent",
    "terminal.foreground",
    "terminal.background",
    "terminal.cursor_color",
    "terminal.selection_color",
    "terminal.search_current",
    "terminal.search_match",
];

/// Whether `key` is one of [`COLOUR_KEYS`] — the **one** answer, read by the
/// window's row and the schema's `s_colour` alike.
pub fn is_colour_key(key: &str) -> bool {
    COLOUR_KEYS.contains(&key)
}

/// The rule a colour value must follow, as one sentence — the sibling of
/// [`crate::keybinds::SEQUENCE_RULE`], named in the schema dump and in the
/// refusal, and written **once** here.
///
/// The literals are in double quotes and not in backticks for the rule
/// `crates/emuterra-session/tests/schema_quoting.rs` enforces: a description
/// writes a literal in double quotes.
pub const COLOUR_RULE: &str = "a colour is a hex value: \"#rgb\" or \"#rrggbb\", \
                               or empty for the colour it inherits";

/// The colour **grammar**: `is_colour(value)` is what [`COLOUR_RULE`] states.
///
/// It is [`hex_to_rgba`]'s own answer plus the one spelling that grammar rule
/// allows besides a hex: the empty string, which *is* a value and not an
/// absent one — for `terminal.foreground`, `terminal.background` and
/// `terminal.cursor_color` it means the palette's own colour (the schema's
/// own words), and for a chrome role it falls back the same way because an
/// unreadable override yields the theme's role (`ChromeConfig`'s rule). The
/// picker writes lowercase `#rrggbb`; this accepts what the painters already
/// read — and refuses what silently did nothing (the settings-input design
/// `ui.accent = "zzz"` is now *refused*, not accepted-and-ignored).
pub fn is_colour(value: &str) -> bool {
    value.is_empty() || hex_to_rgba(value).is_some()
}

/// The hue–saturation–value form of an sRGB colour triple.
///
/// ## Why the maths is here, and in bytes, and not beside the painter
///
/// The Settings colour picker is a hue band over a saturation/value square, and
/// a second copy of the conversion in the window would be a second answer to
/// "what hue is this colour". The triple is **sRGB bytes** and not the linear
/// floats the vertex buffer holds: hue and saturation are *perceptual*
/// quantities, and computing them on linear light would put the picker's
/// colours out of step with what a person names in the hex field. `[f32; 3]` is
/// `[hue in 0.0..360.0, saturation in 0.0..=1.0, value in 0.0..=1.0]`.
///
/// A grey carries no hue; it is reported as **0**, and [`hsv_to_rgb`] does not
/// care — with saturation 0 the hue drops out of the arithmetic by definition.
pub fn rgb_to_hsv(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32];
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let hue = if hue < 0.0 { hue + 360.0 } else { hue };
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    [hue, saturation, max / 255.0]
}

/// The sRGB triple of a hue–saturation–value colour.
///
/// The inverse of [`rgb_to_hsv`] under the same convention: hue wraps at 360
/// (it is a circle, and a slider that reaches the end starts again at the
/// front), and saturation and value are clamped — a person who drags the
/// pointer off the square's edge gets the edge's colour and not a NaN or a
/// wrapped channel.
pub fn hsv_to_rgb(hsv: [f32; 3]) -> [u8; 3] {
    let [hue, saturation, value] = hsv;
    if !hue.is_finite() || !saturation.is_finite() || !value.is_finite() {
        return [0; 3];
    }
    let h = ((hue % 360.0) + 360.0) % 360.0;
    let s = saturation.clamp(0.0, 1.0);
    let v = value.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let [r, g, b] = match h as u32 {
        0..=59 => [c, x, 0.0],
        60..=119 => [x, c, 0.0],
        120..=179 => [0.0, c, x],
        180..=239 => [0.0, x, c],
        240..=299 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    [
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `#rrggbb` reads as its own channels, linearised.
    ///
    /// The trap this file's biggest comment describes is a hex parser that
    /// returns `[2/255, 11/255, 2/255]` for `#2b2b2b` — plausible, silent and
    /// wrong, so the assertion is on the **exact** value and not on a range.
    #[test]
    fn six_digits_are_read_as_two_per_channel() {
        let c = hex_to_rgba("#2b2b2b").expect("six hex digits read");
        for (i, channel) in c.iter().take(3).enumerate() {
            assert_eq!(
                *channel,
                srgb_to_linear(0x2b as f32 / 255.0),
                "channel {i} of #2b2b2b"
            );
        }
        assert_eq!(c[3], 1.0, "and a terminal palette has no alpha");
    }

    /// `#rgb` doubles each digit, and the three and six forms agree.
    #[test]
    fn three_digits_are_doubled_and_agree_with_the_six() {
        assert_eq!(
            hex_to_rgba("#abc"),
            hex_to_rgba("#aabbcc"),
            "#rgb is #rrggbb with every digit doubled"
        );
    }

    /// The table is the function, applied to every byte.
    ///
    /// A table that drifted from the function would be a second spelling of the
    /// transfer function, and the two would disagree in the dark end of the
    /// range — where the CPU path's colours live.
    #[test]
    fn the_table_is_the_function_applied_to_every_byte() {
        let table = linear_byte_to_srgb_table();
        for (byte, encoded) in table.iter().enumerate() {
            assert_eq!(
                *encoded,
                linear_to_srgb(byte as f32 / 255.0),
                "the table's entry {byte} is not the function's answer"
            );
        }
    }

    /// A mid grey encodes to the byte a person would write.
    ///
    /// `0x80` is a half in linear, and a half in linear is **188** in sRGB —
    /// the number the eye reads as "half". The CPU path presents this byte, so
    /// a window that painted it as `0x80` would show `128` where the display
    /// reads `188`.
    #[test]
    fn a_linear_half_is_an_srgb_half() {
        assert_eq!(linear_byte_to_srgb_table()[0x80], 188);
        assert_eq!(linear_byte_to_srgb_table()[0x00], 0);
        assert_eq!(linear_byte_to_srgb_table()[0xff], 255);
    }

    /// Anything it cannot read is refused, not guessed.
    ///
    /// A caller that got a wrong colour would paint a window in a shade nobody
    /// asked for; a caller that gets `None` paints the theme.
    ///
    /// **Whitespace is not one of the refusals**, and that is a rule rather than
    /// an accident: `#12 34 56` is the same six digits as `#123456`, and a theme
    /// written by a tool that groups the channels is still a colour. It is
    /// asserted here so that the list below and this one line cannot drift apart.
    #[test]
    fn an_unreadable_colour_is_refused() {
        for bad in [
            "2b2b2b", "#", "#12345", "#1234567", "#zzzzzz", "", "#12 34 5",
        ] {
            assert!(
                hex_to_rgba(bad).is_none(),
                "{bad:?} was read as a colour; a hex parser that guesses is a parser that \
                 paints the window a shade nobody chose"
            );
        }
        assert_eq!(
            hex_to_rgba("#12 34 56"),
            hex_to_rgba("#123456"),
            "whitespace between the channels is the same colour written with gaps"
        );
    }

    /// The round trip is the round trip: the inverse of the inverse is the byte.
    ///
    /// Not an identity — `srgb_to_linear`/`linear_to_srgb` are the standard
    /// transfer function and not each other's inverses at the very bottom of the
    /// range — so this is the assertion that the pair belongs to the same
    /// standard, at every byte.
    #[test]
    fn the_two_directions_are_one_standard() {
        for byte in 0..=255u8 {
            let back = linear_to_srgb(srgb_to_linear(byte as f32 / 255.0));
            assert_eq!(back, byte, "{byte} came back as {back}");
        }
    }

    /// `linear_to_srgb` clamps, because a float past the end wraps.
    #[test]
    fn a_value_past_the_end_clamps_and_does_not_wrap() {
        assert_eq!(linear_to_srgb(1.5), 255);
        assert_eq!(linear_to_srgb(-0.5), 0);
    }
}
