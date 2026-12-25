//! The numbers the renderer draws with — and the reason none of them is a
//! literal here.
//!
//! `emuterra-session/src/defaults/`, reachable through the settings schema. A
//! renderer that carries its own `const CELL_WIDTH` would be a second place, and
//! the two would drift the first time somebody changes the font size in
//! `settings.toml` and wonders why the terminal did not follow.
//!
//! So this struct is data with no defaults. [`RenderMetrics::from_settings`]
//! fills it from the schema; the only constructor with literals in it is
//! [`RenderMetrics::for_test`], which exists so a test can state "an 8×17 cell
//! on a 64-pixel atlas" in one line and mean it.

/// Everything the renderer needs that a person is allowed to change.
///
/// Cell sizes are in **physical pixels** (already multiplied by the DPI
/// scale), because that is the space the vertex shader works in and doing the
/// multiplication twice is how a HiDPI terminal ends up with a 2× cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderMetrics {
    /// The edge of the glyph-atlas texture, in pixels.
    pub atlas_dim: u32,
    /// One cell, in physical pixels.
    pub cell_width: f32,
    /// One cell, in physical pixels.
    ///
    /// When the face is known ([`RenderMetrics::from_settings_and_font`]) this is tall enough
    /// for the face's **whole line** (ascent, descent and line gap) at the size the glyphs are
    /// drawn at, rounded up — so `g y p q` are never clipped by the next row or by a
    /// reverse-video background. Without a face it is the old
    /// `font_px × terminal.line_height`.
    pub cell_height: f32,
    /// The size the terminal's glyphs are rasterised at, in physical pixels; `0.0` means "the
    /// cell's height" (a metrics built without a face, and every test that sets `cell_height`
    /// by hand). Read it through [`RenderMetrics::glyph_px`].
    pub glyph_px: f32,
    /// The face's whole line as a multiple of the size it is drawn at
    /// (`(ascent − descent + line gap) / px`); `1.0` when no face was measured.
    pub line_em: f32,
    /// How wide a character is, **as a fraction of the font size** — the face's
    /// advance of `'0'` divided by the size it was measured at.
    ///
    /// ## Why a ratio and not a second number
    ///
    /// The width used to be `font_pt × px_per_pt × cell_aspect_ratio` — one unit
    /// wide per unit of font *height* — so every cell was as wide as the font is
    /// tall, and a `Cascadia Mono` (which advances `0.586 em`) sat in a cell with
    /// 41 % of nothing on its right.
    ///
    /// A ratio is exactly what [`RenderMetrics::with_font_pt`] needs, because
    /// `fontdue` scales an advance **linearly** (`px / units_per_em`, no
    /// rounding): the same ratio at 8 pt and at 47 pt is the same ratio to the
    /// last bit, so a zoom keeps the cell as wide as the glyph instead of
    /// bringing the old defect back one notch later. `terminal.fallback_advance_em`
    /// is what a renderer with no face to measure holds in its place.
    pub advance_em: f32,
    /// The screen scale, kept for the atlas (it rasterises at the physical
    /// size, and the scale is what tells it which).
    pub dpi_scale: f32,
    /// The **effective** scale everything is drawn at: the window's scale factor
    /// multiplied by `ui.ui_scale`, or `ui.ui_scale` alone when `ui.dpi_aware`
    /// is off.
    ///
    /// ## Why it is a field and not a parameter of every call
    ///
    /// The scale is **one** number for the whole window, and the cell size, the
    /// chrome's metrics and the icon raster size are all derived from it. Three
    /// copies of the multiplication is three places for the two to disagree, and
    /// a window whose text is at 1.0 and whose chrome is at 2.0 looks like a
    /// layout fault rather than two numbers.
    ///
    /// It comes from [`crate::scale::effective_scale`] and from nowhere else —
    /// that function is the only place the two scales are multiplied.
    pub scale: f32,
    /// How many horizontal phases the grid uses for subpixel positioning.
    ///
    /// From `terminal.subpixel_steps`. `1` is the behaviour that existed before
    /// the key did: every glyph is drawn on a whole pixel and every glyph key
    /// is byte-identical to the one before it.
    pub subpixel_steps: u32,
    /// The font size in points, as the schema holds it.
    ///
    /// A `with_font_pt` that guessed the other three would silently change `line_height` or
    /// the aspect ratio along with the size — a zoom that also made the cells wider.
    pub font_pt: f32,
    /// Device pixels per point, from `terminal.px_per_pt`.
    pub px_per_pt: f32,
    /// From `terminal.line_height`.
    pub line_height: f32,
    /// From `terminal.cell_aspect_ratio`.
    pub cell_aspect: f32,
    /// The terminal's **background**, from the session's palette.
    ///
    /// From `terminal.palette` and the `terminal.background` override, through
    /// [`crate::palette::configured`] — the one place the palette is computed.
    ///
    /// **The well behind the grid is drawn with this value**, and it is the
    /// *configured* one: a program's `OSC 11` changes the **cells'** default
    /// background, which is the palette's, and the padding around the grid keeps
    /// the colour the person chose.
    pub background: [f32; 4],
    /// The terminal's **configured** default text colour. See
    /// [`RenderMetrics::background`].
    ///
    /// **The configured one, and not the one the grid draws.** This field is the
    /// schema's answer, and the palette is the session's.
    pub foreground: [f32; 4],
    /// The caret's **configured** colour, from `terminal.cursor_color` or the
    /// palette's.
    ///
    /// As with [`RenderMetrics::foreground`], the drawn caret takes the
    /// **palette's** colour, so that `OSC 12` reaches it; this is the schema's
    /// answer and the two agree until a program changes one.
    pub cursor_color: [f32; 4],
    /// From `terminal.selection_color`.
    ///
    /// It is read here rather than left for later because F3 names it as one of
    /// the four keys that were compile-time constants or unread, and the schema
    /// has carried it since M0.
    pub selection_color: [f32; 4],
    /// From `terminal.search_match` — the colour of the matches that are **not** the
    /// one the view is on.
    ///
    /// The text over the match is the terminal's own **background**, and not its
    /// foreground: the two match colours are light, and the text on them has to be
    /// readable.
    pub search_match_color: [f32; 4],
    /// From `terminal.search_current` — the colour of the match the view is on.
    ///
    /// The same text colour as [`Self::search_match_color`], and for the same reason.
    pub search_current_color: [f32; 4],
    /// How far a cell's **top** is sheared sideways for italic, in cells.
    ///
    /// The top leans right and the bottom leans left by the same amount, so the slant
    /// is about the cell's middle — a shear about the top or the bottom reads as a
    /// leaning block rather than as italics.
    pub italic_slant: f32,
    /// How far a bold glyph is drawn a second time to the right, in **pixels**.
    ///
    /// Pixels, not cells: the whole point of the second pass is that it is a fraction
    /// of a pixel, and rounding it to a fraction of a cell makes it a whole cell on a
    /// small font.
    pub bold_offset: f32,
    /// How far below a cell's bottom an underline sits, in pixels.
    pub underline_offset: f32,
    /// How thick a drawn rule is, in pixels.
    pub decor_thickness: f32,
    /// From `terminal.text_gamma`, for the **terminal's** glyphs.
    ///
    /// The surface is sRGB and coverage is blended as linear alpha, so a light
    /// glyph on a dark background arrives thinner and greyer than the face drew
    /// it. This is the curve that puts the weight back, applied **once** when a
    /// glyph is uploaded to the atlas, so it costs nothing per frame.
    pub text_gamma: f32,
    /// From `terminal.text_gamma_2x`, for the terminal's glyphs at **twice**
    /// the schema's size.
    ///
    /// The coverage curve's gamma **falls** as the size grows, because the
    /// correction it makes is bigger the bigger the glyph is: the
    /// stems are unhinted, so a stem that is wider than a pixel is spread
    /// over three columns where a hinted stem sits in two, and
    /// the wider the stem the more ink that spread carries. The two
    /// measured numbers are the curve's ends — the one at the schema's own
    /// size and the one at twice it — and
    /// [`RenderMetrics::text_gamma_at`] reads the value between them.
    pub text_gamma_2x: f32,
    /// From `terminal.text_gamma_inverted`, for **dark text on a light
    /// background**.
    ///
    /// The other end of the same correction. The curve's direction depends on
    /// whether the text is lighter or darker than what it is drawn on, the
    /// way a rasterizer's own contrast correction does: light text on a dark
    /// ground is thinned, dark text on a light ground is **thickened**, because
    /// the two are blended in different halves of the sRGB curve.
    ///
    /// The curve is **per glyph run**, not per terminal: the renderer knows the
    /// foreground and the background of every run it draws, and a terminal can
    /// hold a light run and a dark run side by side.
    pub text_gamma_inverted: f32,
    /// From `terminal.text_gamma_inverted_2x`: the inverted curve's gamma at
    /// twice the schema's size.
    pub text_gamma_inverted_2x: f32,
    /// From `terminal.text_contrast`, for the terminal's glyphs.
    ///
    /// Gamma moves the curve; contrast lifts the middle of it without touching
    /// either end. It exists because a gamma alone cannot separate a glyph's core
    /// from its anti-aliased edge — both move together.
    pub text_contrast: f32,
    /// From `ui.text_gamma`, for the **chrome's** labels.
    ///
    /// The same curve, and a separate key, for the reason the faces are separate:
    /// a menu bar is small text on a flat background and a terminal is large text
    /// on a busy one, and the value that suits one does not suit the other.
    pub ui_text_gamma: f32,
    /// From `terminal.bold_is_bright`: SGR 1 on index 0..=7 uses index 8..=15.
    ///
    /// Read here so the pipeline does not read the schema — the same arrangement
    /// every other field on this struct follows, and the reason a
    /// `RenderMetrics::for_test` cannot quietly disagree with the application.
    pub bold_is_bright: bool,
    /// Whether SGR 2 still dims a cell that also has SGR 1.
    pub dim_bold: bool,
}

impl RenderMetrics {
    /// Read every metric from the settings schema.
    ///
    /// A missing key falls back to the value in
    /// `emuterra-session/src/defaults/` — the single source — never to a
    /// literal written here. A key that is present but unparseable is also a
    /// default, because a renderer that refuses to draw over a bad config is a
    /// worse failure than one that draws at the default size.
    ///
    /// ## The cell width here is the **fallback**, not the face's
    ///
    /// With no face to measure, the width comes from
    /// `terminal.fallback_advance_em` — and it is the *same rule* the measured
    /// path uses, so a `with_font_pt` on metrics built here cannot change the
    /// cell width behind the caller's back. A caller that has a face should call
    /// [`RenderMetrics::from_settings_and_font`]; this constructor is what a
    /// `for_test`, an embedding application or a test without a font uses, and it
    /// says so by producing a width nobody measured.
    pub fn from_settings(s: &emuterra_session::Settings) -> Self {
        // `get_num`, **not** `get(..).as_float()`: `toml`'s `as_float` returns
        // `None` for an `Integer`, which meant `terminal.font_size = 20` in a
        // config file was silently ignored and the terminal drew at 13 pt. See
        // `Settings::get_num` for the measurement.
        let num = |key: &str| s.num_or_default(key);
        // The four colours, from the schema, with the **theme** behind them
        // (F3: "read from the schema, and from the active theme when the key is
        // unset"). `Option` rather than a colour, so the fallback is at the call
        // site and each of the four says which role stands in for it.
        let num_colour = |key: &str| -> Option<[f32; 4]> {
            s.get_str(key)
                .and_then(emuterra_session::colour::hex_to_rgba)
        };
        let theme = active_theme(s);
        // **One place computes it.** `crate::palette::configured` reads the
        // palette's name, the sixteen hexes and the three overrides, and this
        // function reads nothing but the result — so the colours the well is
        // painted with and the colours the grid is drawn with cannot be two
        // answers to one question. A palette name nothing defines falls back to
        // the default palette **and says so** (in the log), and a hex that will
        // not parse keeps the xterm default for that one entry, also with a
        // line in the log.
        let palette = crate::palette::configured(s);
        // px_per_pt converts the schema's pt-based font size into the physical
        // pixels the vertex shader works in (96/72 at 100% scale).
        let px_per_pt = num("terminal.px_per_pt");
        let font_pt = num("terminal.font_size");
        let line_height = num("terminal.line_height");
        let aspect = num("terminal.cell_aspect_ratio");
        let base = font_pt * px_per_pt;
        let fallback_em = num("terminal.fallback_advance_em");
        let (advance_em, cell_width) = cell_width_from_advance(None, base, aspect, fallback_em);

        Self {
            atlas_dim: num("terminal.atlas_dim") as u32,
            cell_width,
            cell_height: (base * line_height).round().max(1.0),
            glyph_px: 0.0,
            line_em: 1.0,
            advance_em,
            dpi_scale: px_per_pt / DEFAULT_PX_PER_PT,
            // The effective scale is **1** here: the window's own factor is not
            // known when the metrics are built from the settings, and it is
            // applied by `with_scale` — the one function that multiplies it.
            scale: 1.0,
            subpixel_steps: subpixel_steps(s),
            // The terminal's own well, its text and the caret. The palette owns
            // all three (the two colour keys are **overrides** of it, and the
            // override is applied inside `configured`), so the well and the
            // grid's own default colours are one value and not two.
            background: crate::palette::linear(palette.bg()),
            foreground: crate::palette::linear(palette.fg()),
            cursor_color: crate::palette::linear(palette.cursor()),
            selection_color: num_colour("terminal.selection_color")
                .unwrap_or(role(theme, emuterra_session::themes::Role::AccentMuted)),
            // The two match colours. The fallback is the theme's **warning** role,
            // so a window whose settings do not carry the keys still draws the
            // matches in a colour that is not the text's.
            search_match_color: num_colour("terminal.search_match")
                .unwrap_or(role(theme, emuterra_session::themes::Role::Warning)),
            search_current_color: num_colour("terminal.search_current")
                .unwrap_or(role(theme, emuterra_session::themes::Role::Warning)),
            font_pt,
            px_per_pt,
            line_height,
            cell_aspect: aspect,
            italic_slant: num("terminal.italic_slant"),
            bold_offset: num("terminal.bold_offset_px"),
            underline_offset: num("terminal.underline_offset_px"),
            decor_thickness: num("terminal.decor_thickness_px"),
            text_gamma: num("terminal.text_gamma"),
            text_gamma_2x: num("terminal.text_gamma_2x"),
            text_gamma_inverted: num("terminal.text_gamma_inverted"),
            text_gamma_inverted_2x: num("terminal.text_gamma_inverted_2x"),
            text_contrast: num("terminal.text_contrast"),
            ui_text_gamma: num("ui.text_gamma"),
            bold_is_bright: s.bool_or_default("terminal.bold_is_bright"),
            dim_bold: s.bool_or_default("terminal.dim_bold"),
        }
    }

    /// As [`RenderMetrics::from_settings`], with the cell width **measured** from
    /// the face instead of taken from the schema's fallback.
    ///
    /// ## Why this exists at all
    ///
    /// A terminal cell is as wide as the character in it. The character in it is
    /// as wide as the face advances, and the face is a file — so the width is
    /// something a person installs (`terminal.font_family`) rather than something
    /// the schema can state. Reading the advance here is the whole difference
    /// between a window whose text has room around it and one where every glyph
    /// floats in a cell wider than itself.
    ///
    /// The **fallback is not silent**: when the face has no `'0'` to measure, the
    /// width is the schema's own and a `tracing::warn!` names the face that could
    /// not be measured. A cell width that came from a fallback and looked like a
    /// measurement is exactly the class of fault the project keeps writing down.
    pub fn from_settings_and_font(s: &emuterra_session::Settings, font: &fontdue::Font) -> Self {
        let mut m = Self::from_settings(s);
        let base = m.font_px();
        let advance = crate::atlas::advance_px(font, '0', base);
        if advance.is_none() {
            tracing::warn!(
                "the terminal face `{}` has no `0` to measure at {base:.2} px, so the \
                 cell width comes from terminal.fallback_advance_em ({}) instead of \
                 the face's own advance",
                font.name().unwrap_or("unnamed"),
                m.advance_em
            );
        }
        let (advance_em, cell_width) =
            cell_width_from_advance(advance, base, m.cell_aspect, m.advance_em);
        m.advance_em = advance_em;
        m.cell_width = cell_width;
        // The face's whole line, measured at a size large enough to be exact (fontdue scales
        // linearly). A face with no line metrics keeps the old arithmetic.
        if let Some(line) = font.horizontal_line_metrics(1000.0) {
            let em = (line.ascent - line.descent + line.line_gap) / 1000.0;
            if em.is_finite() && em > 1.0 {
                m.line_em = em;
                m.glyph_px = m.cell_height;
                m.cell_height = Self::whole_line(m.glyph_px, em);
            }
        }
        m
    }

    /// The glyphs' rasterisation size: the cell's height unless the face made the cell taller.
    pub fn glyph_px(&self) -> f32 {
        if self.glyph_px > 0.0 {
            self.glyph_px
        } else {
            self.cell_height
        }
    }

    /// The glyphs' rasterisation size **before** the scale.
    ///
    /// The glyphs are rasterised at the font's size **times** the line height
    /// (a cell holds the face's whole line), so the size a glyph is drawn at
    /// is not the font's size — and the coverage curve's size rule is about
    /// the size a glyph is **drawn** at.
    pub fn glyph_px_unscaled(&self) -> f32 {
        crate::scale::cell_px(self.font_px_unscaled() * self.line_height, 1.0)
    }

    /// The height of a cell that holds a face's whole line at `glyph_px` — rounded **up**.
    fn whole_line(glyph_px: f32, line_em: f32) -> f32 {
        // A hair under the product keeps `ceil` from adding a row of pixels to a product that
        // is a whole number plus floating-point dust.
        (glyph_px * line_em - 1e-3).ceil().max(glyph_px.max(1.0))
    }

    /// The glyph size and the cell height for a font size and scale, from the same inputs
    /// `from_settings_and_font` used.
    fn rows_for(&self, base_px: f32, scale: f32) -> (f32, f32) {
        let glyph = crate::scale::cell_px(base_px * self.line_height, scale);
        if self.line_em > 1.0 {
            (glyph, Self::whole_line(glyph, self.line_em))
        } else {
            (0.0, glyph)
        }
    }

    /// The same metrics at a different font size.
    ///
    /// Only the size changes: the atlas edge, the colours, the slant, the offsets and the
    /// device scale all stay, because a zoom is not a reconfiguration. The cell size is
    /// recomputed from the **same** `px_per_pt`, `line_height`, `cell_aspect` and
    /// `advance_em` the original was built from — which is why they are fields and not
    /// locals.
    ///
    /// ## Why the width keeps the **ratio** and does not re-measure
    ///
    /// The width used to be `base × cell_aspect`, which is one cell per unit of
    /// font *height*: a zoom that made the text bigger also made the empty space
    /// beside it bigger, and the old defect returned at the first notch. The face
    /// advances proportionally — `px / units_per_em`, no rounding — so
    /// `advance_em` **is** the face at every size, and the width that comes out of
    /// it is the measured one to the last bit.
    ///
    /// Zero and negative sizes are refused by **clamping to one pixel**, not by returning
    /// `None`: a cell of zero height produces NaN in the vertex shader's NDC divisor, and NaN
    /// on some drivers takes the whole frame with it. One pixel is ugly and it is finite.
    pub fn with_font_pt(&self, pt: f32) -> RenderMetrics {
        let pt = if pt.is_finite() && pt > 0.0 { pt } else { 1.0 };
        let base = pt * self.px_per_pt;
        let (glyph_px, cell_height) = self.rows_for(base, self.scale);
        RenderMetrics {
            font_pt: pt,
            cell_width: crate::scale::cell_px(
                base * self.advance_em * self.cell_aspect,
                self.scale,
            ),
            cell_height,
            glyph_px,
            ..*self
        }
    }

    /// The same metrics at a different **scale**.
    ///
    /// ## What a scale changes
    ///
    /// The **cell** — its width and its height — and nothing else. The face is
    /// the same face at the same ratio (`advance_em` is a ratio and stays one),
    /// the colours are the same colours, and the atlas is re-rasterised at the
    /// new cell height by the caller.
    ///
    /// ## Why the scale is applied here and not at the drawing site
    ///
    /// The scale is multiplied into the cell **once**, here, and everything
    /// downstream — the grid's column count, the chrome's bands, the icon raster
    /// size — reads the cell it gets. A drawing site that multiplied the scale
    /// again would draw a 2× cell on a 2× surface, and the symptom would be a
    /// window that is half the size it should be with everything inside it in
    /// the right proportion.
    ///
    /// ## Why it is idempotent
    ///
    /// The cell is recomputed from `font_pt`, `px_per_pt`, `advance_em` and
    /// `line_height` — the **inputs** — and not from the current cell size. So
    /// `with_scale(2.0).with_scale(1.0)` is `with_scale(1.0)`, and a scale
    /// change that arrives after a zoom does not undo the zoom.
    pub fn with_scale(&self, scale: f32) -> RenderMetrics {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let base = self.font_px_unscaled();
        let (glyph_px, cell_height) = self.rows_for(base, scale);
        RenderMetrics {
            scale,
            cell_width: crate::scale::cell_px(base * self.advance_em * self.cell_aspect, scale),
            cell_height,
            glyph_px,
            ..*self
        }
    }

    /// The text size in **pixels**, which is what the chrome draws at.
    ///
    /// The one answer to "how big is the font", because the chrome's `font_px` and the
    /// renderer's cell size were two computations of it, and a zoom that changed one and not
    /// the other draws the chrome at one size and the terminal at another.
    ///
    /// The **scale** is part of it, because the text is rasterised in physical
    /// pixels: a 13 pt face on a 2× display is 35 physical pixels tall, and a
    /// `font_px` that said 17 would rasterise the glyphs at half the size the
    /// cell is and draw them small in a big cell.
    pub fn font_px(&self) -> f32 {
        self.font_px_unscaled() * self.scale
    }

    /// The text size in pixels **before** the scale.
    ///
    /// The two answers, and the reason they are two: `font_px` is what the
    /// glyphs are rasterised at, and `font_px_unscaled` is what the cell is
    /// computed from — a cell is `base × line_height × scale`, so the base is
    /// what has to be scaled.
    fn font_px_unscaled(&self) -> f32 {
        self.font_pt * self.px_per_pt
    }

    /// The coverage curve's gamma for a glyph rasterised at `px`.
    ///
    /// ## The rule
    ///
    /// The two measured ends — the gamma at the schema's own size
    /// ([`Self::text_gamma`]) and the gamma at twice it
    /// ([`Self::text_gamma_2x`]) — and a **power law in the size** between
    /// them: the gamma falls as the size grows, because the correction the
    /// curve makes grows with the size (a stem that is wider than a pixel is
    /// spread over more columns when it is unhinted, and the more columns it
    /// is spread over the more ink the spread carries).
    ///
    /// The shape is `base + (far - base) · (1 - r⁻²) / 0.75`, where `r` is
    /// the size over the schema's size. With the shipped pair (`0.6` and
    /// `0.15`) that is exactly `0.6 · r⁻²`, and the numbers the first round
    /// measured do not move.
    ///
    /// Below the schema's size the base gamma is held, and above twice it the
    /// far gamma is held: the curve is measured at two sizes and **interpolated**
    /// between them, not extrapolated past them.
    ///
    /// ## Why the curve is the same for every colour
    ///
    /// The curve is applied when a glyph is uploaded to the atlas, and the
    /// atlas holds **coverage**, not colour — so a curve that depended on the
    /// colours would have to be applied per colour, which the atlas cannot do.
    /// That is why the correction is a curve on the coverage and not a change
    /// to the blend: the blend happens at draw time, in the surface's own
    /// bytes, and the curve is what the atlas can carry.
    pub fn text_gamma_at(&self, px: f32) -> f32 {
        self.text_gamma_at_curve(px, self.text_gamma, self.text_gamma_2x)
    }

    /// The coverage curve's gamma for a glyph rasterised at `px`, on the
    /// **inverted** curve — the one for dark text on a light background.
    ///
    /// The same rule as [`Self::text_gamma_at`], on the other pair of
    /// measured ends.
    pub fn text_gamma_inverted_at(&self, px: f32) -> f32 {
        self.text_gamma_at_curve(px, self.text_gamma_inverted, self.text_gamma_inverted_2x)
    }

    /// One curve's gamma at `px`: the power law between its two ends.
    fn text_gamma_at_curve(&self, px: f32, base: f32, far: f32) -> f32 {
        let size_base = self.glyph_px_unscaled();
        let base_ok = size_base > 0.0 && size_base.is_finite();
        let px_ok = px > 0.0 && px.is_finite();
        if !base_ok || !px_ok {
            return base;
        }
        let ratio = px / size_base;
        if ratio <= 1.0 {
            return base;
        }
        if ratio >= 2.0 {
            return far;
        }
        let ends_ok = base.is_finite() && far.is_finite();
        if !ends_ok {
            return base;
        }
        // `base + (far - base) · (1 - r⁻²) / 0.75`: the power law in the size
        // that passes through the base at the schema's size and the far value
        // at twice it.
        let falloff = 1.0 - ratio.powi(-2);
        base + (far - base) * falloff / 0.75
    }

    /// Fixed small metrics for a test that draws one word and asserts pixels.
    ///
    /// The one place in the crate where a metric is a literal, and it is named
    /// `for_test` for the reason above.
    pub fn for_test() -> Self {
        // The attribute and curve numbers are read from the schema like every other, so
        // this fixture cannot drift from what the application draws. The four that stay
        // literal (`font_pt`, `px_per_pt`, `line_height`, `cell_aspect`) are **not**
        // defaults: they are the square-cell values a pixel test needs, and the doc
        // above this function says so.
        let s = emuterra_session::Settings::default();
        let num = |key: &str| s.num_or_default(key);
        Self {
            atlas_dim: 64,
            cell_width: 8.0,
            cell_height: 16.0,
            glyph_px: 0.0,
            line_em: 1.0,
            dpi_scale: 1.0,
            // The same scale the application draws at, and the same number of
            // phases: a test fixture that used different values would measure
            // numbers nobody chose.
            scale: 1.0,
            subpixel_steps: subpixel_steps(&s),
            // Chosen so that `cell_width = font_pt * px_per_pt * advance_em * cell_aspect` and
            // `cell_height = font_pt * px_per_pt * line_height` reproduce the cell sizes above
            // **exactly**: 8 x 16 from 13 pt at 96/72 would be 13.78 x 19.13, and a
            // `with_font_pt` in a test that did not reproduce its own fields would be a test
            // of the wrong arithmetic. So `for_test` states the inputs that give the size it
            // wants, and a test that asks for a different size gets a consistent one.
            //
            // `advance_em: 1.0` is the **square** cell a pixel test wants — one unit
            // wide per unit of font height — and not a claim about any real face.
            font_pt: 8.0,
            px_per_pt: 1.0,
            line_height: 2.0,
            cell_aspect: 1.0,
            advance_em: 1.0,
            background: [0.0, 0.0, 0.0, 1.0],
            foreground: [1.0, 1.0, 1.0, 1.0],
            // The **same white** as the foreground, and for a stated reason: every
            // pixel test in this crate says "the cursor is a filled cell" and
            // `lit()` asks whether a pixel differs from the background. A cursor
            // in another colour here would still be `lit`, but a `for_test` whose
            // caret is a different colour from the application's is a number
            // nobody chose — and `cell_metrics.rs`'s
            // `the_terminal_colours_come_from_the_schema_and_not_a_constant` is
            // where the real colours are checked.
            cursor_color: [1.0, 1.0, 1.0, 1.0],
            // Nothing draws a selection yet, so this field is here only so that
            // **every** construction of the struct has one and the compiler says
            // so. The foreground's white for the reason above.
            selection_color: [1.0, 1.0, 1.0, 1.0],
            // The two match colours, and the foreground's white for the reason
            // above: a pixel test that asks "is this cell the match's colour"
            // asks a question about the override, not about the palette.
            search_match_color: [1.0, 1.0, 1.0, 1.0],
            search_current_color: [1.0, 1.0, 1.0, 1.0],
            // The same numbers as the application, **not** scaled: a test that wants a
            // different slant or a different bold offset sets the field itself, and a
            // `for_test` that quietly used different values would make every pixel
            // assertion here a statement about numbers nobody chose.
            italic_slant: num("terminal.italic_slant"),
            bold_offset: num("terminal.bold_offset_px"),
            underline_offset: num("terminal.underline_offset_px"),
            decor_thickness: num("terminal.decor_thickness_px"),
            // The **identity** curve, so a pixel test in this crate measures the
            // renderer it is testing and not the curve. The chosen defaults are in
            // `defaults.rs`; the fallbacks below mirror them and are the only
            // numbers here that could drift, which is what the unit test at the
            // bottom of this file is for.
            text_gamma: num("terminal.text_gamma"),
            text_gamma_2x: num("terminal.text_gamma_2x"),
            text_gamma_inverted: num("terminal.text_gamma_inverted"),
            text_gamma_inverted_2x: num("terminal.text_gamma_inverted_2x"),
            text_contrast: num("terminal.text_contrast"),
            ui_text_gamma: num("ui.text_gamma"),
            bold_is_bright: s.bool_or_default("terminal.bold_is_bright"),
            dim_bold: s.bool_or_default("terminal.dim_bold"),
        }
    }
}

/// The cell width a face's advance gives, and the advance ratio it was read at.
///
/// Returns `(advance_em, cell_width_px)`.
///
/// ## Why this is a free function and not a line inside a constructor
///
/// It is the **only** place that decides how an advance becomes a cell width, and
/// there are three callers that must not disagree: [`RenderMetrics::from_settings`]
/// (no face, so the fallback), [`RenderMetrics::from_settings_and_font`] (the
/// face's own), and the schema's fallback factor itself. Three copies of
/// `round(a * aspect).max(1.0)` is three places for the rounding to differ, and a
/// cell width that is whole from one path and fractional from another is a window
/// whose text blurs in one half of itself.
///
/// ## Why the width is **rounded**
///
/// `cell_width` is multiplied by the column index in the vertex shader, so a width
/// of `9.6` puts cell 1 at `9.6`, cell 2 at `19.2`, and every second column across
/// a texel boundary — where the `Linear` sampler blends it with its neighbour.
///
/// `advance` is `None` — or zero, or not finite, which the caller cannot tell from
/// `None` without a comparison — when the face has nothing usable to measure, and
/// then both answers are the schema's `fallback_em`. One rule, two ways in.
pub fn cell_width_from_advance(
    advance: Option<f32>,
    base: f32,
    aspect: f32,
    fallback_em: f32,
) -> (f32, f32) {
    let usable = advance.filter(|a| a.is_finite() && *a > 0.0 && base.is_finite() && base > 0.0);
    match usable {
        Some(a) => (a / base, (a * aspect).round().max(1.0)),
        None => (fallback_em, (base * fallback_em * aspect).round().max(1.0)),
    }
}

/// Where the cell at `(col, row)` begins, in **physical pixels**, on a whole pixel.
///
/// ## Why the origin has to be snapped and not the glyph
///
/// Every glyph in the terminal is sampled through a `Linear` filter, and a filter
/// only reproduces the bitmap it was given when the texels it reads land on texel
/// centres. A glyph whose origin is `x.33` is sampled across the boundary of two
/// texels and comes out smeared over both — the "soft" look that reads as a font
/// nobody chose. So the **cell origin** is rounded here, and the glyph's own
/// placement inside its cell is rounded beside it (see `build_damaged`).
///
/// Rounding where a bitmap was drawn is not the same as rounding where it is
/// placed, and only the second one smears.
///
/// ## Why it is a free function rather than a line in the pipeline
///
/// It is the same decision the renderer makes for every cell of every frame, and a
/// test cannot ask the renderer for it without a device. One function, called from
/// both, is what makes `every_cell_origin_is_on_a_whole_pixel` a statement about
/// the code that draws rather than about a second implementation of it.
///
/// `origin_px` is the grid's cell `(0, 0)` **in pixels** — `Chrome::origin`, which
/// is the terminal band's own top-left corner and therefore already carries
/// `terminal.padding_px`.
pub fn cell_origin(
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    origin_px: (f32, f32),
) -> (f32, f32) {
    (
        (origin_px.0 + f32::from(col) * metrics.cell_width).round(),
        (origin_px.1 + f32::from(row) * metrics.cell_height).round(),
    )
}

/// How many horizontal phases the grid uses, from `terminal.subpixel_steps`.
///
/// ## Why the range is clamped and not refused
///
/// The key's own range is `1..=8` and the schema enforces it, so a value
/// outside it can only arrive from a caller that did not go through the
/// schema. `1` is the safe answer: it is the behaviour that existed before the
/// key did, and a renderer that drew a hundred phases would hold a hundred
/// copies of every glyph in the atlas.
fn subpixel_steps(s: &emuterra_session::Settings) -> u32 {
    let n = s.num_or_default("terminal.subpixel_steps").round() as i64;
    if n < 1 {
        1
    } else {
        n.min(8) as u32
    }
}

/// The theme a colour key falls back to when it is missing or unreadable.///
/// `ui.theme` decides it, and `themes::resolve` answers with the fallback theme
/// and the reason in `Resolved::problem` for a name it does not know — so this
/// cannot be a wrong theme, only a surprising one. The renderer has nowhere to
/// put a problem string (it is not the window, and `tracing` is not a status
/// strip), so it takes the theme and says nothing; the window resolves the same
/// name for its own chrome and **does** say something, and the two agree because
/// both call this one function.
fn active_theme(s: &emuterra_session::Settings) -> &'static emuterra_session::themes::Theme {
    s.get_str("ui.theme")
        .map(|name| emuterra_session::themes::resolve(name).theme)
        .unwrap_or_else(emuterra_session::themes::fallback)
}

/// One theme role as linear RGBA, or the theme's `surface-0` if the role's own
/// hex cannot be read.
///
/// The last step is a **colour** and not a constant, for the reason
/// `ChromeConfig::from_settings`'s `role` closure gives: a role that resolved to
/// black produced a black window with dark text on it. Only a built-in theme
/// table whose hex `hex_to_rgba` cannot parse reaches it, and
/// `emuterra_session::themes::audit` is the test that would say so.
fn role(
    theme: &'static emuterra_session::themes::Theme,
    r: emuterra_session::themes::Role,
) -> [f32; 4] {
    emuterra_session::colour::hex_to_rgba(theme.hex_of(r))
        .or_else(|| {
            emuterra_session::colour::hex_to_rgba(
                theme.hex_of(emuterra_session::themes::Role::Surface0),
            )
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0])
}

/// The CSS reference of 96 px to the inch. This is **not** a default and is not a copy of
/// one, which is why it is the only constant of its kind left in this file.
///
/// Every other `DEFAULT_*` this module used to carry — `DEFAULT_FONT_PT`,
/// `DEFAULT_LINE_HEIGHT`, `DEFAULT_ASPECT`, `DEFAULT_ATLAS_DIM`, `DEFAULT_ITALIC_SLANT`,
/// the two offsets, the decor thickness, the three curve numbers and
/// `DEFAULT_FALLBACK_ADVANCE_EM` — was the second copy of a value in
/// `crates/emuterra-session/src/defaults/`, and each came with a paragraph explaining
/// why a `const` could not ask the schema. It could: the enclosing function holds a
/// `&Settings`, and `Settings::num_or_default` answers out of `SPECS`. Fifteen constants
/// are now four calls, and `the_fallbacks_are_the_schema_values` is gone with them —
/// a test that compared a copy against its original could only ever say they agree.
///
/// This one stays because it is a different kind of number. `dpi_scale` is
/// `px_per_pt / (96/72)`: a font size in points against **the reference** the point is
/// defined against, not against this project's default. Substituting the schema's default
/// would make `dpi_scale` the ratio of a number with itself — 1.0 by construction, and
/// silent about whether the reading was right.
const DEFAULT_PX_PER_PT: f32 = 96.0 / 72.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// The schema's default for `key`, as the `f32` `RenderMetrics` holds.
    ///
    /// Written here rather than imported, because a helper that asked the schema is the
    /// whole point: the eight constants this file used to compare against it are gone.
    fn schema_default(key: &str) -> f32 {
        emuterra_session::defaults::default_f64(key) as f32
    }

    /// The defaults are the **schema's**, because there is nothing else for them to be.
    ///
    /// This test used to be `the_fallbacks_are_the_schema_values`, and it existed for a
    /// real reason: `metrics.rs` carried eight `DEFAULT_*` constants that repeated eight
    /// `defaults.rs` values, and the only thing standing between the two copies was this
    /// comparison. It also admitted, in its own comment, that the comparison was a poor
    /// guard — "the mutation that changed a constant from 0.6 to 0.9 passed it", because
    /// it compared the constants with the settings rather than with `from_settings`.
    ///
    /// The constants are gone: `RenderMetrics::from_settings` asks
    /// `Settings::num_or_default`, so there is no second copy left to compare and a test that
    /// compared a copy against its original could only ever report that they agreed. What
    /// replaced it is `crates/emuterra-session/tests/schema_defaults_are_not_copied.rs`,
    /// which reads the **source** and reports any literal beside a settings read — a guard
    /// that still has a subject, because the thing it forbids is a spelling and not a value.
    ///
    /// The test below it is kept, because its subject survives: a key that is present and
    /// different must change the number.
    #[test]
    fn from_settings_follows_the_key_and_not_the_fallback() {
        let mut s = emuterra_session::Settings::default();
        s.set("terminal.bold_offset_px", "3.5")
            .expect("the key is a number");
        s.set("terminal.text_gamma", "1.8")
            .expect("the key is a number");
        s.set("terminal.text_gamma_2x", "0.4")
            .expect("the key is a number");
        s.set("ui.text_gamma", "2.0").expect("the key is a number");
        s.set("terminal.fallback_advance_em", "0.75")
            .expect("the key is a number");
        let m = RenderMetrics::from_settings(&s);
        assert_eq!(m.bold_offset, 3.5);
        assert_eq!(m.text_gamma, 1.8);
        assert_eq!(m.text_gamma_2x, 0.4);
        assert_eq!(m.ui_text_gamma, 2.0);
        assert_eq!(
            m.advance_em, 0.75,
            "and the fallback advance is read like every other key"
        );
        let d = RenderMetrics::from_settings(&emuterra_session::Settings::default());
        assert_eq!(d.bold_offset, schema_default("terminal.bold_offset_px"));
        assert_eq!(
            d.text_gamma,
            schema_default("terminal.text_gamma"),
            "and with nothing overridden the number is the schema's own, read through \
             `spec_for` rather than through a constant that used to stand here"
        );
    }

    /// `with_font_pt` at the size it was built from gives the **same cell**.
    ///
    /// The zoom is not a reconfiguration, and this is the assertion that says so:
    /// `with_font_pt(m.font_pt)` must reproduce `m` cell for cell. Before L2 the
    /// width was recomputed from `base × cell_aspect` while `from_settings`
    /// produced something else for the same size, and the first wheel notch after
    /// start-up was a visible re-layout.
    #[test]
    fn a_zoom_back_to_the_same_size_changes_nothing() {
        let m = RenderMetrics::from_settings(&emuterra_session::Settings::default());
        let back = m.with_font_pt(m.font_pt);
        assert_eq!(back.cell_width, m.cell_width, "the cell width");
        assert_eq!(back.cell_height, m.cell_height, "the cell height");
    }
}
