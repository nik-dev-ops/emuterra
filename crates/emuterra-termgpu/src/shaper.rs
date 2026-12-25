//! OpenType shaping for programming ligatures.
//!
//! ## What this is
//!
//! [`crate::ligature`] groups a row's cells into **runs** and turns shaped
//! glyphs into the spans a renderer draws; this module is the **shaper** that
//! step was waiting for. It shapes a run's text with `harfrust` (the maintained
//! HarfBuzz port) and returns the glyphs the font's `GSUB` table asks for.
//!
//! ## The measurement that landed it
//!
//! The note this crate used to carry — that the Rust HarfBuzz ports do not apply
//! the chained-context substitutions (`GSUB` lookup type 6) of the
//! programming-ligature faces — was re-measured and found wrong. Shaping `->` in
//! JetBrains Mono with the default features (`liga`+`calt`), script Latin,
//! direction LTR and the whole run as one buffer returns `hyphen_greater.liga`;
//! `==`, `=>`, `!=` return their `.liga` alternates too, in `harfrust` 0.1.2 and
//! `rustybuzz` 0.20.1 alike. With `-liga,-calt` the output is the per-character
//! glyphs again.
//!
//! ## How a JetBrains Mono ligature is drawn
//!
//! These faces use `calt` contextual alternates that replace **each** character
//! with a part of the ligature: the glyph **count stays the same** while the
//! glyph ids change. For `->` the `-` becomes a space (`SPC`) and the `>` becomes
//! `hyphen_greater.liga`, whose ink reaches left over the space cell. So the
//! renderer draws each shaped glyph at its **own cluster's cell** with the
//! glyph's own metrics — the `.liga` part's negative left bearing is what spans
//! the cells — and does not try to stretch one glyph over a run.
//!
//! ## Loaded only when asked
//!
//! A [`LigShaper`] parses the face's layout tables, so it is built only when
//! `terminal.font_ligatures` is on. A window that never asks for a ligature
//! never pays for the tables.

use crate::ligature::ShapedGlyph;

/// The shaper for one face.
///
/// Holds the face's bytes and the parsed layout tables ([`harfrust::ShaperData`]
/// is owned); a [`harfrust::Shaper`] borrows the bytes, so one is built per
/// [`shape`](Self::shape) call from the cached tables rather than stored.
pub struct LigShaper {
    bytes: Vec<u8>,
    data: harfrust::ShaperData,
}

impl LigShaper {
    /// Build a shaper from a face's bytes, or `None` if they are not a face.
    ///
    /// This is where the `GSUB`/`GPOS` tables are parsed — call it only when
    /// `terminal.font_ligatures` is on.
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        let font = harfrust::FontRef::from_index(&bytes, 0).ok()?;
        let data = harfrust::ShaperData::new(&font);
        Some(Self { bytes, data })
    }

    /// Shape `text` as one run: script and language guessed from the text,
    /// direction left-to-right (a terminal row), the default features on
    /// (`liga`+`calt` among them).
    ///
    /// The returned [`ShapedGlyph::cluster`] is a **character index** into
    /// `text`, the same coordinate [`crate::ligature::spans`] builds its owner
    /// array in.
    pub fn shape(&self, text: &str) -> Vec<ShapedGlyph> {
        let Ok(font) = harfrust::FontRef::from_index(&self.bytes, 0) else {
            return Vec::new();
        };
        let shaper = self.data.shaper(&font).instance(None).build();
        let mut buf = harfrust::UnicodeBuffer::new();
        buf.push_str(text);
        buf.set_direction(harfrust::Direction::LeftToRight);
        // The script is set, not guessed: a run that is only `->` or `==` is
        // all COMMON-script punctuation, and guessing would leave the script
        // unset, so the face's Latin `GSUB` rules would never fire. Programming
        // ligatures are Latin; a run that carries a real script keeps it.
        buf.set_script(harfrust::script::LATIN);
        buf.guess_segment_properties();
        let out = shaper.shape(buf, &[]);
        out.glyph_infos()
            .iter()
            .map(|g| ShapedGlyph {
                gid: g.glyph_id as u16,
                cluster: g.cluster,
            })
            .collect()
    }
}

/// The shapers a renderer draws ligatures with: the regular face's, and the real
/// bold face's when the family has one. Built only when
/// `terminal.font_ligatures` is on, so a window that never asks for a ligature
/// never parses the layout tables.
pub struct Ligatures {
    /// The regular terminal face's shaper.
    pub regular: LigShaper,
    /// The real bold face's shaper, when there is one. `None` keeps the regular
    /// shaper for bold runs, matching the synthetic-bold drawing.
    pub bold: Option<LigShaper>,
}

impl Ligatures {
    /// The shaper for a run's face: `0` is the regular face, `1` the real bold.
    /// A bold run with no real bold face shapes on the regular face, the same
    /// face the synthetic-bold drawing uses.
    pub fn for_face(&self, face: u32) -> &LigShaper {
        if face == 1 {
            self.bold.as_ref().unwrap_or(&self.regular)
        } else {
            &self.regular
        }
    }
}
