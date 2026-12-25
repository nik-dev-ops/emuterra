//! The palette: 256 indexed colours, the default text colours, and the rules
//! a program uses to change them (`OSC 4`, `OSC 10`, `OSC 11`, `OSC 12`).
//!
//! ## Why the palette is **data**
//!
//! `OSC 4` had no meaning at all. The table is now a **value** that lives here,
//! in the crate that owns the terminal, and the renderer reads it out of the
//! snapshot every frame.
//!
//! Three things follow from that, and each of them is a rule rather than a
//! consequence:
//!
//! * **The configured palette is the reset target.** `OSC 104` and
//!   `OSC 110`–`112` restore *the palette this session was built with* — the
//!   one the settings name — and not the xterm default. A terminal that reset
//!   to the xterm default would throw away the person's palette, and
//!   `termgpu`'s deleted table is exactly that default.
//! * **A truecolour cell is never repainted.** `OSC 4` changes the *indexed*
//!   colours; a cell that carries its own `Rgb` keeps it.
//! * **The chrome does not follow.** The window's own colours are the chrome
//!   theme's, and a program that repaints the terminal's palette does not
//!   repaint the menu bar.
//!
//! ## The two halves of the 256 entries
//!
//! Indices **16..=255** are the xterm cube and the grey ladder: they are
//! computed by formula, because a terminal that disagreed with them would
//! mis-colour every remote program's output.
//!
//! Indices **0..=15** are **not** a protocol constant. They are a palette — a
//! product decision — and they live in `emuterra-session`'s `themes.rs` with
//! their provenance and their contrast audit. This crate is told what they are;
//! it does not decide them.

use crate::color::Rgb;

/// The first 16 colours by the `xterm` values.
///
/// They are the **default** of a palette nobody configured, and the first
/// sixteen of the 256 for a terminal built without a palette. They are not
/// invented: a "blue" that is not `#0000ee` changes the look of every
/// application that uses it, and the change is not visible until someone
/// compares two terminals.
const ANSI: [Rgb; 16] = [
    Rgb(0x00, 0x00, 0x00),
    Rgb(0xcd, 0x00, 0x00),
    Rgb(0x00, 0xcd, 0x00),
    Rgb(0xcd, 0xcd, 0x00),
    Rgb(0x00, 0x00, 0xee),
    Rgb(0xcd, 0x00, 0xcd),
    Rgb(0x00, 0xcd, 0xcd),
    Rgb(0xe5, 0xe5, 0xe5),
    Rgb(0x7f, 0x7f, 0x7f),
    Rgb(0xff, 0x00, 0x00),
    Rgb(0x00, 0xff, 0x00),
    Rgb(0xff, 0xff, 0x00),
    Rgb(0x5c, 0x5c, 0xff),
    Rgb(0xff, 0x00, 0xff),
    Rgb(0x00, 0xff, 0xff),
    Rgb(0xff, 0xff, 0xff),
];

/// A level from the cube ladder: level 0 is 0, levels 1..5 are 55 + 40·level.
const fn level(n: usize) -> u8 {
    if n == 0 {
        0
    } else {
        55 + 40 * n as u8
    }
}

/// The whole default palette of 256 colours, computed in a `const` context.
///
/// It is computed by formula rather than transcribed as a table: a table of 256
/// rows in the source is 256 chances to get one row wrong, and the mistake is
/// not visible until some program prints `38;5;196` and gets orange instead of
/// red.
const fn default_palette() -> [Rgb; 256] {
    let mut p = [Rgb(0, 0, 0); 256];
    let mut i = 0;
    while i < 16 {
        p[i] = ANSI[i];
        i += 1;
    }
    // 16..=231: the 6×6×6 cube.
    while i < 232 {
        let n = i - 16;
        p[i] = Rgb(level(n / 36), level((n % 36) / 6), level(n % 6));
        i += 1;
    }
    // 232..=255: the grey ladder.
    while i < 256 {
        let v = (8 + 10 * (i - 232)) as u8;
        p[i] = Rgb(v, v, v);
        i += 1;
    }
    p
}

/// The terminal palette: 256 indexed colours and the default text colours.
///
/// ## Why it is **one** value and not three
///
/// A program that changes the palette changes it **for the session**, and the
/// renderer has to draw the changed colours on the next frame. Three separate
/// tables would be three things to change and three things to forget; one value
/// is what the snapshot carries and what the renderer reads.
///
/// ## Why it is **not** `Copy`
///
/// It is 771 bytes. A `Copy` palette is a palette that gets copied by accident
/// — into a local, into a return value, into a `#[derive(Clone, Copy)]` struct
/// that nobody thought about. It is `Clone` and nothing more, and a caller that
/// wants a copy says so.
#[derive(Clone, Debug)]
pub struct Palette {
    /// The 256 indexed colours, 0..=255.
    entries: [Rgb; 256],
    /// What `Color::Default` resolves to for text.
    fg: Rgb,
    /// The default background.
    bg: Rgb,
    /// The cursor colour.
    cursor: Rgb,
}

impl Default for Palette {
    /// The xterm defaults, for a terminal nobody configured.
    ///
    /// The sixteen are the xterm values and the 240 above them are the xterm cube — a
    /// terminal with no palette is an xterm terminal.
    fn default() -> Self {
        Palette {
            entries: default_palette(),
            fg: Rgb(0xd0, 0xd0, 0xd0),
            bg: Rgb(0x0c, 0x0c, 0x10),
            cursor: Rgb(0xd0, 0xd0, 0xd0),
        }
    }
}

impl PartialEq for Palette {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
            && self.fg == other.fg
            && self.bg == other.bg
            && self.cursor == other.cursor
    }
}

impl Eq for Palette {}

impl Palette {
    /// The colour at index `0..=255`.
    pub fn get(&self, index: u8) -> Rgb {
        self.entries[index as usize]
    }

    /// Changes the colour at the index (`OSC 4`).
    pub fn set(&mut self, index: u8, color: Rgb) {
        self.entries[index as usize] = color;
    }

    /// The default text colour — the value `Color::Default` resolves to.
    pub fn fg(&self) -> Rgb {
        self.fg
    }

    /// The default background colour.
    pub fn bg(&self) -> Rgb {
        self.bg
    }

    /// The cursor colour.
    pub fn cursor(&self) -> Rgb {
        self.cursor
    }

    /// Sets the default text colour (`OSC 10`).
    pub fn set_fg(&mut self, color: Rgb) {
        self.fg = color;
    }

    /// Sets the default background colour (`OSC 11`).
    pub fn set_bg(&mut self, color: Rgb) {
        self.bg = color;
    }

    /// Sets the cursor colour (`OSC 12`).
    pub fn set_cursor(&mut self, color: Rgb) {
        self.cursor = color;
    }

    /// A palette with the given sixteen ANSI colours, the xterm cube above them
    /// and the given default colours.
    ///
    /// ## Why the sixteen are an **argument** and not a table here
    ///
    /// Because the sixteen are a **product decision** and they live in
    /// `emuterra-session` with their contrast audit. This crate is a lower layer and
    /// must not depend on `session`, so the caller reads the schema and hands the
    /// values over — the same arrangement `Limits` uses for the bounds.
    pub fn with_ansi16(ansi: [Rgb; 16], fg: Rgb, bg: Rgb, cursor: Rgb) -> Self {
        let mut p = Palette {
            entries: default_palette(),
            fg,
            bg,
            cursor,
        };
        for (i, c) in ansi.iter().enumerate() {
            p.entries[i] = *c;
        }
        p
    }
}

/// What a program may do with the palette (`terminal.osc_colors`).
///
/// ## Why this is a **policy** and not a boolean
///
/// A program that can set the default background can make the text unreadable
/// on purpose, and a program that can *ask* for the colours cannot. The two
/// are separate decisions, and the middle one — answer the question, change
/// nothing — is the one a person who connects to somebody else's machine
/// wants. The key is an enum with three values for exactly that reason.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OscColors {
    /// Ignore every colour sequence: no change, and no answer.
    Off,
    /// Answer the questions and change nothing.
    Query,
    /// Answer the questions and apply the changes. The default.
    #[default]
    Set,
}

impl OscColors {
    /// Every value, in the order the schema lists them.
    pub const ALL: [OscColors; 3] = [OscColors::Off, OscColors::Query, OscColors::Set];

    /// The name of this value, as the schema spells it.
    pub const fn name(self) -> &'static str {
        match self {
            OscColors::Off => "off",
            OscColors::Query => "query",
            OscColors::Set => "set",
        }
    }

    /// The value a name means, or `None` for a name this build does not have.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "off" => Some(OscColors::Off),
            "query" => Some(OscColors::Query),
            "set" => Some(OscColors::Set),
            _ => None,
        }
    }

    /// Whether a program may **change** the palette.
    pub fn allows_set(self) -> bool {
        matches!(self, OscColors::Set)
    }

    /// Whether a program may **ask** about the palette.
    pub fn allows_query(self) -> bool {
        matches!(self, OscColors::Query | OscColors::Set)
    }
}

/// A colour specification, as a program writes it.
///
/// The three forms are the three xterm writes:
///
/// * `rgb:RRRR/GGGG/BBBB` — one to four hex digits per channel;
/// * `#RGB`, `#RRGGBB`, `#RRRGGGBBB`, `#RRRRGGGGBBBB` — the same digits with no
///   separators;
/// * a **name** — a short list of X11 names, written out in this file.
///
/// ## Why the list of names is short
///
/// X11 has hundreds of them and they disagree with each other (`green` is
/// `#00FF00` in X11 and `#008000` in CSS), so "support X11 names" is not a
/// rule — it is a wish. This file supports the eight basic names plus the two
/// greys, and a name it does not know is **ignored**, which is what a program
/// that asks for `burlywood` gets: no change, and no error.
pub fn parse_colour_spec(spec: &str) -> Option<Rgb> {
    let spec = spec.trim();
    if let Some(rest) = spec.strip_prefix("rgb:") {
        let mut parts = rest.split('/');
        let r = parse_channel(parts.next()?)?;
        let g = parse_channel(parts.next()?)?;
        let b = parse_channel(parts.next()?)?;
        if parts.next().is_some() {
            // A fourth channel: this is not a colour.
            return None;
        }
        return Some(Rgb(r, g, b));
    }
    if let Some(rest) = spec.strip_prefix('#') {
        return parse_hash(rest);
    }
    named(spec)
}

/// One channel of an `rgb:` specification.
///
/// The digits are a **fraction of the maximum for their width**: one digit is
/// `0..15` scaled to eight bits (so `f` is `0xFF`, and `8` is `0x88`), two
/// digits are the byte, three are scaled, and four are the top byte. That is
/// xterm's reading, and it is the reason `rgb:8/8/8` is a mid grey rather than
/// almost black.
fn parse_channel(text: &str) -> Option<u8> {
    if text.is_empty() || text.len() > 4 {
        return None;
    }
    if !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(text, 16).ok()?;
    Some(match text.len() {
        1 => (value * 17) as u8,
        2 => value as u8,
        3 => ((value * 255 + 2047) / 4095) as u8,
        _ => (value >> 8) as u8,
    })
}

/// The `#` form: 3, 6, 9 or 12 hex digits.
fn parse_hash(digits: &str) -> Option<Rgb> {
    let width = match digits.len() {
        3 => 1,
        6 => 2,
        9 => 3,
        12 => 4,
        _ => return None,
    };
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut channels = [0u8; 3];
    for (i, channel) in channels.iter_mut().enumerate() {
        let part = &digits[i * width..(i + 1) * width];
        *channel = parse_channel(part)?;
    }
    Some(Rgb(channels[0], channels[1], channels[2]))
}

/// The names this build supports.
///
/// Written out here rather than looked up in a table of 750: a name a program
/// uses that this list does not hold is **ignored**, and the list says which
/// ones are held. The values are X11's, not CSS's — `green` is `#00FF00` here,
/// which is what a terminal's user expects from the word.
const NAMES: [(&str, Rgb); 10] = [
    ("black", Rgb(0x00, 0x00, 0x00)),
    ("red", Rgb(0xff, 0x00, 0x00)),
    ("green", Rgb(0x00, 0xff, 0x00)),
    ("yellow", Rgb(0xff, 0xff, 0x00)),
    ("blue", Rgb(0x00, 0x00, 0xff)),
    ("magenta", Rgb(0xff, 0x00, 0xff)),
    ("cyan", Rgb(0x00, 0xff, 0xff)),
    ("white", Rgb(0xff, 0xff, 0xff)),
    ("gray", Rgb(0xbe, 0xbe, 0xbe)),
    ("grey", Rgb(0xbe, 0xbe, 0xbe)),
];

fn named(spec: &str) -> Option<Rgb> {
    let lower = spec.to_ascii_lowercase();
    NAMES
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, c)| *c)
}

/// The colour a palette entry is written as in a reply: `rgb:rrrr/gggg/bbbb`.
///
/// **Four digits per channel**, always — a reply that varied its width with
/// the value would be a reply a program has to parse twice.
pub fn format_colour_spec(colour: Rgb) -> String {
    let (r, g, b) = colour.channels();
    format!(
        "rgb:{:04x}/{:04x}/{:04x}",
        u16::from(r) * 257,
        u16::from(g) * 257,
        u16::from(b) * 257
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_palette_is_the_xterm_one() {
        let p = Palette::default();
        assert_eq!(p.get(0), Rgb(0, 0, 0));
        assert_eq!(p.get(15), Rgb(255, 255, 255));
        assert_eq!(p.get(196), Rgb(255, 0, 0));
        assert_eq!(p.get(21), Rgb(0, 0, 255));
        assert_eq!(p.get(232), Rgb(8, 8, 8));
        assert_eq!(p.get(255), Rgb(238, 238, 238));
    }

    #[test]
    fn the_sixteen_are_replaced_and_the_cube_is_not() {
        let ansi = [Rgb(1, 1, 1); 16];
        let p = Palette::with_ansi16(ansi, Rgb(2, 2, 2), Rgb(3, 3, 3), Rgb(4, 4, 4));
        assert_eq!(p.get(0), Rgb(1, 1, 1));
        assert_eq!(p.get(15), Rgb(1, 1, 1));
        assert_eq!(
            p.get(196),
            Palette::default().get(196),
            "the cube above the sixteen is the protocol's, not the palette's"
        );
        assert_eq!(p.fg(), Rgb(2, 2, 2));
        assert_eq!(p.bg(), Rgb(3, 3, 3));
        assert_eq!(p.cursor(), Rgb(4, 4, 4));
    }

    #[test]
    fn the_spec_forms_are_read() {
        assert_eq!(parse_colour_spec("rgb:ff/00/00"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_colour_spec("rgb:f/0/0"), Some(Rgb(255, 0, 0)));
        assert_eq!(
            parse_colour_spec("rgb:ffff/0000/0000"),
            Some(Rgb(255, 0, 0))
        );
        assert_eq!(
            parse_colour_spec("rgb:800/800/800"),
            Some(Rgb(128, 128, 128))
        );
        assert_eq!(parse_colour_spec("#f00"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_colour_spec("#ff0000"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_colour_spec("#fff000000"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_colour_spec("#ffff00000000"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_colour_spec("red"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_colour_spec("Red"), Some(Rgb(255, 0, 0)));
    }

    #[test]
    fn a_spec_that_is_not_a_colour_is_none() {
        for spec in [
            "",
            "rgb:",
            "rgb:gg/00/00",
            "rgb:1/2/3/4",
            "#ff",
            "#ff00",
            "#ff00000",
            "chartreuse",
            "rgb:12345/0/0",
        ] {
            assert_eq!(parse_colour_spec(spec), None, "{spec:?} is not a colour");
        }
    }

    #[test]
    fn a_colour_is_written_the_same_way_every_time() {
        assert_eq!(format_colour_spec(Rgb(255, 0, 0)), "rgb:ffff/0000/0000");
        assert_eq!(format_colour_spec(Rgb(0, 0, 0)), "rgb:0000/0000/0000");
        assert_eq!(
            format_colour_spec(Rgb(1, 2, 3)),
            "rgb:0101/0202/0303",
            "the byte is widened to four digits, not to two"
        );
    }

    #[test]
    fn the_policy_says_what_it_allows() {
        assert!(!OscColors::Off.allows_set());
        assert!(!OscColors::Off.allows_query());
        assert!(!OscColors::Query.allows_set());
        assert!(OscColors::Query.allows_query());
        assert!(OscColors::Set.allows_set());
        assert!(OscColors::Set.allows_query());
        assert_eq!(OscColors::parse("off"), Some(OscColors::Off));
        assert_eq!(OscColors::parse("nope"), None);
    }
}
