//! The session's palette, as **data** the terminal can be built with.
//!
//! ## Why this module exists
//!
//! The table is gone; the palette is a value now, and this is where the value
//! comes from.
//!
//! ## Why it is here and not in `emuterra-session`
//!
//! Because it needs **two** crates: the schema (`emuterra-session`, which owns
//! the palette's hexes and the three overrides) and the terminal engine
//! (`emuterra-termcore`, which owns the type the terminal holds). This crate
//! depends on both, and neither depends on it — so the rule "one place
//! computes the palette" holds without a new edge anywhere.
//!
//! The alternative — `emuterra-session` depending on `emuterra-termcore` —
//! would drag the whole terminal engine (and `vte`) into every consumer of the
//! settings, and `emuterra-session`'s own documentation says why it does not
//! depend on the engine: it is the crate the fast CLI reads its settings with.

use emuterra_session::Settings;
use emuterra_termcore::palette::Palette;
use emuterra_termcore::Rgb;

/// The palette this session draws with, read from the schema.
///
/// ## What it reads
///
/// * `terminal.palette` — the sixteen ANSI colours, the default text colour,
///   the background and the cursor, from the palette table in
///   `emuterra-session`'s `themes.rs`;
/// * `terminal.foreground`, `terminal.background` and `terminal.cursor_color` —
///   the three **overrides**, empty by default.
///
/// ## What it does **not** read
///
/// The 240 colours above the sixteen. They are the xterm cube and the grey
/// ladder: a protocol constant, computed by formula in `emuterra-termcore`, and
/// a terminal that disagreed with them would mis-colour every remote
/// program's output.
///
/// ## The two answers to a bad value
///
/// A palette **name** nothing defines falls back to the default palette and
/// says so in the log — `themes::resolve_palette` writes the sentence. A
/// **hex** that will not parse keeps the xterm default for that one entry and
/// says so too: a palette that is three of somebody's colours and thirteen of
/// xterm's would draw as though it were one, and a silent half-palette is
/// worse than a loud one.
pub fn configured(settings: &Settings) -> Palette {
    let resolved =
        emuterra_session::themes::resolve_palette(settings.str_or_default("terminal.palette"));
    if let Some(problem) = &resolved.problem {
        tracing::warn!(
            "{problem}. This session's terminal colours are `{}`. `terminal.palette` \
             accepts {}.",
            resolved.palette.name,
            emuterra_session::themes::ALL_PALETTE_NAMES.join(", ")
        );
    }
    let p = resolved.palette;
    let fallback = Palette::default();

    let mut ansi = [Rgb(0, 0, 0); 16];
    for (i, slot) in ansi.iter_mut().enumerate() {
        let hex = p.hex_at(i as u8);
        *slot = match hex_to_rgb(hex) {
            Some(c) => c,
            None => {
                tracing::warn!(
                    "palette `{}` holds the colour `{hex}`, which this build cannot read, so \
                     index {i} is drawn in the xterm default",
                    p.name
                );
                fallback.get(i as u8)
            }
        };
    }

    let fg = override_or(settings, "terminal.foreground", p.fg, fallback.fg());
    let bg = override_or(settings, "terminal.background", p.bg, fallback.bg());
    let cursor = override_or(
        settings,
        "terminal.cursor_color",
        p.cursor,
        fallback.cursor(),
    );

    Palette::with_ansi16(ansi, fg, bg, cursor)
}

/// The override for one of the three colours, or the palette's own value.
fn override_or(settings: &Settings, key: &str, from_palette: &str, fallback: Rgb) -> Rgb {
    match settings.get_str(key) {
        Some(hex) if !hex.trim().is_empty() => match hex_to_rgb(hex) {
            Some(c) => c,
            None => {
                tracing::warn!(
                    "`{key}` holds `{hex}`, which this build cannot read, so the palette's \
                     own colour is drawn"
                );
                hex_to_rgb(from_palette).unwrap_or(fallback)
            }
        },
        _ => hex_to_rgb(from_palette).unwrap_or(fallback),
    }
}

/// One sRGB colour as the three bytes a palette entry holds.
///
/// Through the session's own hex reader and back, which is exact: the pair
/// `srgb_to_linear` / `linear_to_srgb` is the same standard in both
/// directions, and `emuterra-session`'s own test says so for every one of the
/// 256 bytes. A **second** hex parser here would be a second answer to "what
/// colour is this hex" — the defect `emuterra-session::colour` exists to end.
pub fn hex_to_rgb(hex: &str) -> Option<Rgb> {
    let c = emuterra_session::colour::hex_to_rgba(hex)?;
    Some(Rgb(
        emuterra_session::colour::linear_to_srgb(c[0]),
        emuterra_session::colour::linear_to_srgb(c[1]),
        emuterra_session::colour::linear_to_srgb(c[2]),
    ))
}

/// One palette colour as **linear** RGBA, the form a vertex buffer holds.
///
/// The palette holds sRGB bytes — that is what a program writes and what a
/// `settings.toml` says — and the renderer writes linear values into an sRGB
/// surface. The conversion happens here, once, and nowhere else.
pub fn linear(colour: Rgb) -> [f32; 4] {
    let (r, g, b) = colour.channels();
    [
        emuterra_session::colour::srgb_to_linear(f32::from(r) / 255.0),
        emuterra_session::colour::srgb_to_linear(f32::from(g) / 255.0),
        emuterra_session::colour::srgb_to_linear(f32::from(b) / 255.0),
        1.0,
    ]
}

/// What a program may do with the palette (`terminal.osc_colors`).
///
/// The schema holds the three names; this is where they become the terminal's
/// own policy. A name the schema does not have cannot arrive here (the schema
/// refuses it), and a name it has but this build does not is the default —
/// the safest of the three, because the default is "the program may set
/// colours", which is what a terminal has always done.
pub fn osc_colors(settings: &Settings) -> emuterra_termcore::palette::OscColors {
    let name = settings.str_or_default("terminal.osc_colors");
    emuterra_termcore::palette::OscColors::parse(name).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sixteen_come_from_the_palette_table() {
        let p = configured(&Settings::default());
        let table = emuterra_session::themes::resolve_palette("classic-dark").palette;
        assert_eq!(p.get(1), hex_to_rgb(table.hex_at(1)).expect("a hex"));
        assert_eq!(p.get(15), hex_to_rgb(table.hex_at(15)).expect("a hex"));
        assert_eq!(
            p.get(196),
            Palette::default().get(196),
            "the cube above the sixteen is the protocol's"
        );
    }

    #[test]
    fn the_three_overrides_win() {
        let mut s = Settings::default();
        s.set("terminal.foreground", "#ff8800").unwrap();
        s.set("terminal.background", "#001122").unwrap();
        s.set("terminal.cursor_color", "#334455").unwrap();
        let p = configured(&s);
        assert_eq!(p.fg(), hex_to_rgb("#ff8800").unwrap());
        assert_eq!(p.bg(), hex_to_rgb("#001122").unwrap());
        assert_eq!(p.cursor(), hex_to_rgb("#334455").unwrap());
    }

    #[test]
    fn an_empty_override_is_the_palettes_own_colour() {
        let p = configured(&Settings::default());
        let table = emuterra_session::themes::resolve_palette("classic-dark").palette;
        assert_eq!(p.fg(), hex_to_rgb(table.fg).unwrap());
        assert_eq!(p.bg(), hex_to_rgb(table.bg).unwrap());
        assert_eq!(p.cursor(), hex_to_rgb(table.cursor).unwrap());
    }

    #[test]
    fn the_policy_is_read_from_the_schema() {
        let mut s = Settings::default();
        assert_eq!(osc_colors(&s), emuterra_termcore::palette::OscColors::Set);
        s.set("terminal.osc_colors", "query").unwrap();
        assert_eq!(osc_colors(&s), emuterra_termcore::palette::OscColors::Query);
        s.set("terminal.osc_colors", "off").unwrap();
        assert_eq!(osc_colors(&s), emuterra_termcore::palette::OscColors::Off);
    }
}
