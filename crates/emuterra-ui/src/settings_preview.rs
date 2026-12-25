//! The **terminal preview** the Settings page's *Text* box carries.
//!
//! ## Why the preview is here
//!
//! A preview answers the question the controls raise ("what will this look
//! like?") with a picture instead of with another number, and it stands **in
//! the same box**, so the family, the size, the line height and the sample are
//! one reading.
//!
//! ## What the preview is made of
//!
//! The **pending** values, not the ones on disk: the preview is the answer to
//! "what will this look like **now**", and a preview that only ever showed the
//! saved values would answer a question nobody asked. `Cancel` drops the
//! pending values, and the preview is the saved ones again — the same rule the
//! page's own rows follow.
//!
//! The **terminal's own numbers**: the glyph size is the font size in points
//! times the same `terminal.px_per_pt` the renderer uses, and the line height
//! is the same `terminal.line_height` — so the preview is not a *picture of* a
//! terminal but the window's own arithmetic, read once more.
//!
//! The **terminal's own colours**: the palette's foreground and background,
//! with the two overrides applied — the same `configured` the grid is drawn
//! with, so the preview cannot be a different terminal from the one the
//! person is configuring.

use std::collections::BTreeMap;

use emuterra_session::Settings;

/// The sample the preview draws.
///
/// The lines are a **terminal's** own output, so they are not translated: a
/// Serbian window shows the same `ls` as an English one, because that is what
/// the remote program prints. The names are fictional and the addresses are
/// none.
pub const SAMPLE: &[&str] = &[
    "user@workstation:~$ ls -la",
    "total 24",
    "drwxr-xr-x  2 tester  staff  4096 Nov 14 09:12 .",
    "-rw-r--r--  1 tester  staff   512 Nov 14 09:12 report.txt",
];

/// What the preview draws, and the numbers it drew it from.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalPreview {
    /// The font size in **points** — the schema's own unit.
    pub font_pt: f32,
    /// The glyph size in **physical pixels**: the font size times the
    /// terminal's own `px_per_pt`.
    pub glyph_px: f32,
    /// The line height in pixels — the glyph size times the terminal's own
    /// `terminal.line_height`.
    pub line_px: f32,
    /// The text's colour, in the chrome's own sRGB.
    pub foreground: [f32; 4],
    /// The well's colour, in the chrome's own sRGB.
    pub background: [f32; 4],
    /// The sample lines.
    pub lines: &'static [&'static str],
}

impl TerminalPreview {
    /// How many of the sample lines stand in the well of `height` pixels.
    ///
    /// A **big** font size would push the sample out of the well, and a
    /// sample that is cut in half says nothing about the size — so the well
    /// keeps its height and the sample keeps fewer lines.
    pub fn lines_that_fit(&self, height: f32) -> usize {
        if self.line_px <= 0.0 {
            return 0;
        }
        let room = ((height - 2.0 * PREVIEW_PAD) / self.line_px)
            .floor()
            .max(1.0) as usize;
        room.min(self.lines.len())
    }
}

/// The padding inside the preview's well, in logical pixels.
pub const PREVIEW_PAD: f32 = 6.0;

/// The **largest** height the preview's well may take, in logical pixels.
///
/// The preview is a picture of a terminal, not the terminal: a 96-point font
/// would make it taller than the page it stands in, and a page that is taller
/// than its window is a page nobody can scroll to the end of.
pub const PREVIEW_MAX_H: f32 = 180.0;

/// The preview of the terminal the page is configuring.
///
/// The **pending** values are the page's own: they are applied to a copy of
/// the settings first, so the preview is the same arithmetic the window would
/// do with them — one rule, read twice, and not a second copy of the
/// "font size in pixels" arithmetic.
pub fn terminal_preview(
    settings: &Settings,
    pending: &BTreeMap<String, String>,
) -> TerminalPreview {
    let mut image = settings.clone();
    for (key, value) in pending {
        // A value the schema refuses leaves the saved one standing: the
        // preview shows what the page **would** write, and a value the page
        // cannot write is not written.
        let _ = image.set(key, value);
    }

    let font_pt = image.num_or_default("terminal.font_size");
    let px_per_pt = image.num_or_default("terminal.px_per_pt");
    let line_height = image.num_or_default("terminal.line_height");
    let glyph_px = (font_pt * px_per_pt).max(1.0);
    let line_px = (glyph_px * line_height).round().max(1.0);

    // The terminal's own colours — the palette with the two overrides — read
    // through the **same** function the grid is drawn with.
    let palette = emuterra_termgpu::palette::configured(&image);
    let (r, g, b) = palette.fg().channels();
    let foreground = [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        1.0,
    ];
    let (r, g, b) = palette.bg().channels();
    let background = [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        1.0,
    ];

    TerminalPreview {
        font_pt,
        glyph_px,
        line_px,
        foreground,
        background,
        lines: SAMPLE,
    }
}
