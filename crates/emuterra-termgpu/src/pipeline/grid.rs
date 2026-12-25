use super::*;

impl Renderer {
    /// Empties the three instance batches a grid is drawn from.
    pub(super) fn clear_grid_instances(&mut self) {
        self.bg.clear();
        self.text.clear();
        self.cursor.clear();
    }

    /// Appends one grid's cells to the instance batches. No GPU work, so a test can
    /// call it bare.
    ///
    /// `origin_px` is the grid's cell (0, 0) **in pixels** — `Chrome::origin`, which
    /// is the terminal band's own top-left corner, padding included. It is in pixels
    /// and not cells because L2's whole-pixel rule has to be applied to **this** sum:
    /// converting the origin to cells once and multiplying per cell is what let every
    /// second column land off the texel grid. Every position computed below is still
    /// in cells, because that is what the vertex shader's uniforms are in.
    ///
    /// **Appends and does not clear** — see [`Self::clear_grid_instances`]. That is
    /// the only difference from what this loop used to be called, and it is why a
    /// split costs one extra call rather than a second copy of this function.
    ///
    /// It is a **read-only override** applied to the cell that is being drawn:
    /// `cell.attrs` and `cell.fg` are never written, so the grid behind the
    /// `Snapshot` is exactly what the program printed.
    pub(super) fn build_grid(
        &mut self,
        snap: &Snapshot,
        damage: &emuterra_termcore::DamageRegion,
        origin_px: (f32, f32),
        syntax: Option<&[Vec<Span>]>,
        highlights: Option<&[CellHighlight]>,
    ) {
        let rows = snap.lines.len();
        // `x` is honoured per row so a rectangle narrower than the grid is not
        // widened; `None` means every column.
        let (rows_to_draw, cols_to_draw) = match damage {
            emuterra_termcore::DamageRegion::None => (0..0, None),
            emuterra_termcore::DamageRegion::Full
            | emuterra_termcore::DamageRegion::Lines { .. } => (0..rows, None),
            emuterra_termcore::DamageRegion::Rows { from, to } => {
                ((*from).min(rows)..(*to).min(rows), None)
            }
            emuterra_termcore::DamageRegion::Rect(r) => {
                let start = (r.y0 as usize).min(rows);
                let end = (r.y1 as usize).min(rows);
                let x0 = (r.x0 as usize).min(snap.cols as usize);
                let x1 = (r.x1 as usize).min(snap.cols as usize);
                (start..end.max(start), Some((x0, x1.max(x0))))
            }
        };

        let metrics = self.metrics;
        // The **session's** palette — the one the program may have changed with
        // `OSC 4`, `OSC 10` and `OSC 11` — and the default colours that go with
        // it.
        //
        // The metrics hold the *configured* colours (the well behind the grid,
        // the chrome's own background), and they are the same values until a
        // program changes one: the palette is where the change lands, and this
        // is where it is read.
        let palette = &snap.palette;
        // **`DECSCNM` (mode 5)**: the default foreground and the default
        // background are swapped. The swap is **here** and nowhere else:
        // the grid holds what the program printed, and a grid whose cells
        // were rewritten would give the copy buffer and the search the
        // swapped text.
        //
        // It is a swap of the **defaults** and not of the cells: a cell that
        // named its own colour keeps it, which is what the mode means. And
        // it happens **once**: `SGR 7` (inverse) swaps a cell's two colours
        // below, and a cell that is both inverted and in reverse video comes
        // out as it was — which is the rule every terminal follows.
        let (fg_default, bg_default) = if snap.reverse_video {
            (
                crate::palette::linear(palette.bg()),
                crate::palette::linear(palette.fg()),
            )
        } else {
            (
                crate::palette::linear(palette.fg()),
                crate::palette::linear(palette.bg()),
            )
        };
        // The cell in **pixels**, read once: every rule below is a pixel-valued
        // setting converted into cells, and doing the division per cell is a
        // division per cell.
        let cw = metrics.cell_width;
        let chh_px = metrics.cell_height;
        // The glyphs are drawn at the **glyph size**, which is shorter than the cell when the
        // face's whole line is taller than the size: the baseline is read at
        // that size and the room below it is the descender's.
        let glyph_px = metrics.glyph_px();

        // The grid's **phase**: the quantised fraction of its origin.
        //
        // The origin is the terminal band's top-left corner in pixels, and it is
        // the one number in the layout that is not necessarily a whole number of
        // pixels (a sidebar of `243.5` px puts the first column at `243.5`). The
        // whole-pixel rule rounds that away, which is right for the sampling and
        // wrong for the position — so the remainder is kept, quantised into
        // `terminal.subpixel_steps` buckets, and the glyph's ink is shifted by it
        // inside the bitmap.
        //
        // With one step the phase is `0` and every glyph key is byte-identical
        // to the one that existed before this feature.
        let phase = crate::scale::subpixel_phase(origin_px.0, metrics.subpixel_steps);

        // Where the baseline sits in a cell, in pixels from the cell's top edge.
        //
        // Read once per frame rather than per glyph: it is a property of the face
        // at the cell's height, so it is the same for every character on screen —
        // **except** for a bold cell drawn with the real bold face, whose face may
        // have a different ascent. Both are read, and the cell picks, because
        // silently placing a bold line on the regular face's baseline is a defect
        // no pixel-count test would see.
        let ascent_of = |r: &Renderer, id: FaceId| {
            r.face(id)
                .horizontal_line_metrics(glyph_px)
                .map(|m| m.ascent)
        };
        let ascent_regular = ascent_of(self, FaceId::TERMINAL);
        let ascent_bold = if self.bold_face {
            ascent_of(self, FaceId::TERMINAL_BOLD)
        } else {
            ascent_regular
        };

        // The list is sorted by `(row, start)` — the public doors sort what they
        // are given — so the overrides of one row are a contiguous run and the
        // cursor only ever moves forward, the same way the syntax cursor below
        // does. A search per cell would be a second data structure in the draw
        // loop, and this loop is the one place no test can reach.
        let highlights: &[CellHighlight] = highlights.unwrap_or(&[]);
        let mut hl_at = 0usize;
        // The overrides of the row being drawn that still cover the column being
        // drawn. Reused across the rows so the draw loop allocates nothing, and
        // **empty** in the common case — the window hands over no overrides at
        // all until it reads them.
        let mut hl_active: Vec<usize> = Vec::new();

        for (row, line) in snap.lines.iter().enumerate() {
            // Damage clipping. Both bounds are half-open and already clamped to
            // the grid above, so this loop cannot read past a line even when the
            // tracked region was computed for a larger grid (the resize case).
            if row < rows_to_draw.start || row >= rows_to_draw.end {
                continue;
            }
            // Past the rows above. A row that was skipped by the damage clip
            // does not need its own advance: this loop steps over **every**
            // override of every row below the one being drawn.
            while hl_at < highlights.len() && highlights[hl_at].row < row as u16 {
                hl_at += 1;
            }
            hl_active.clear();
            // The next override of **this** row, as an index into `highlights`.
            let mut hl_next = hl_at;
            // This row's spans, and a **cursor** into them.
            //
            // A cursor rather than a search per cell: the columns are walked in
            // order, so the cursor only ever moves forward, and a binary search
            // per cell would be a second data structure in the draw loop. The
            // spans are sorted by `start` (the highlighter's overlap rule ends
            // with a sorted sweep), and a span that ends at or before `col` is
            // stepped over exactly once — including the **wide** cell's second
            // column, which is a cell of its own and must not re-read a span that
            // has already ended.
            let row_spans: &[Span] = syntax
                .and_then(|all| all.get(row))
                .map_or(&[][..], Vec::as_slice);
            let mut span_at = 0usize;
            let col_range = match cols_to_draw {
                Some((x0, x1)) => x0..x1,
                None => 0..line.cells.len(),
            };
            // The ligature plan for this row — `None` when shaping is off, so
            // every cell below is drawn per character exactly as before.
            let row_ligatures = self.ligature_plan(
                snap, line, row, row_spans, highlights, hl_at, bg_default, fg_default, &metrics,
            );
            for (col, cell) in line.cells.iter().enumerate().skip(col_range.start) {
                if col >= col_range.end {
                    break;
                }
                // The cell's own top-left corner, snapped to a whole pixel, then
                // expressed in cells again because that is what the instance carries.
                // The two conversions are both needed and both are exact:
                // `cell_width` is a whole number of pixels, so a whole-pixel origin
                // divided by it lands back on a whole number of cells.
                //
                // `snap.cols` is a `u16`, so the index fits; `try_from` rather than a
                // cast, because a silent wrap here would put the right-hand column of
                // the grid at the left edge instead of raising a build error.
                let (x, y) = {
                    let px = crate::metrics::cell_origin(
                        u16::try_from(col).unwrap_or(u16::MAX),
                        u16::try_from(row).unwrap_or(u16::MAX),
                        &metrics,
                        origin_px,
                    );
                    (px.0 / cw, px.1 / chh_px)
                };
                let mut attrs = cell.attrs;
                let w = if cell.width == CellWidth::Wide {
                    2.0
                } else {
                    1.0
                };

                // The cell override, read from the frame's list and applied to
                // the cell being drawn.
                //
                // The **cell is not written to**, exactly as the syntax override
                // above is not: `cell` is a `&SnapshotCell` and the override
                // changes the two **locals** the cell is drawn with, so the grid
                // behind the snapshot still holds what the program printed.
                //
                // The overrides that cover this column are the **active** ones:
                // the ones of this row that have started and have not ended.
                // When two of them cover the same cell — a match inside a
                // selection — the one that **starts later** wins, because it is
                // the more specific answer, and the later of two with the same
                // start wins over the earlier.
                while hl_next < highlights.len()
                    && highlights[hl_next].row == row as u16
                    && highlights[hl_next].start <= col as u16
                {
                    hl_active.push(hl_next);
                    hl_next += 1;
                }
                if !hl_active.is_empty() {
                    hl_active.retain(|&i| highlights[i].end > col as u16);
                }
                let hl = hl_active.last().map(|&i| &highlights[i]);

                // The syntax override, read from the frame's spans and applied to
                // the cell being drawn.
                //
                // Two free functions in `theme.rs`, both pure, and the reason the
                // rules are not written here is that this loop is the one place no
                // test can reach: a rule written here is a rule only a screenshot
                // proves, and this repository keeps finding those.
                //
                // The **cell is not written to**. `cell` is a `&SnapshotCell` and
                // everything below is a local, so the grid behind the snapshot
                // still holds what the program printed.
                while span_at < row_spans.len() && row_spans[span_at].end <= col {
                    span_at += 1;
                }
                let slot = row_spans
                    .get(span_at)
                    .filter(|s| s.start <= col && col < s.end)
                    .map(|s| s.slot);
                // `Underline` and `Blinking` are attributes; the six colour slots
                // are not. Both halves are one free function each, so the rule
                // that a cell's own attributes are never *removed* lives beside
                // the rule that turns an index into a colour.
                attrs = theme::syntax_attribute(attrs, slot);

                // **SGR 7 (inverse) swaps the two colours**, so it has to be resolved
                // before either is used and it has to be resolved once: swapping after
                // the background was pushed would leave the cell's own background
                // showing through its glyph, which is the one thing inverse exists to
                // prevent. **SGR 1 on a palette colour uses the bright column**,
                // applied to the **foreground only** — SGR 1 has no effect on a
                // background in any terminal, and brightening the background would
                // change the colour a program chose for its own box. `bold_bright`
                // returns `Default` and `Rgb` untouched, so a program that set its own
                // colour keeps it.
                let mut bg = theme::resolve(cell.bg, bg_default, palette);
                let mut fg = theme::resolve(
                    theme::bold_bright(
                        theme::syntax_colour(cell.fg, slot),
                        attrs.bold() && metrics.bold_is_bright,
                    ),
                    fg_default,
                    palette,
                );
                if attrs.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                // **The override comes last**, so it wins over the cell's own
                // background and over `SGR 7`: a selected cell is drawn in the
                // selection's colour whatever the program asked for, which is
                // what a selection is for. A foreground is only replaced when
                // the override carries one — a selection keeps the text's own
                // colour, and a match carries the terminal's background as the
                // text colour because its own colour is light.
                if let Some(h) = hl {
                    bg = h.bg;
                    if let Some(f) = h.fg {
                        fg = f;
                    }
                }
                fg = theme::dim_foreground(
                    fg,
                    bg,
                    attrs.dim() && (!attrs.bold() || metrics.dim_bold),
                );
                // The **default** background is not drawn as a quad: the chrome
                // paints the well behind the grid, and a quad per cell would be
                // a full-screen fill of the same colour.
                //
                // In **reverse video** it is drawn: the default background is
                // then the *foreground* colour, and the well behind the grid is
                // not that colour — so the grid paints it itself, and the
                // screen really is the two default colours the other way round.
                let default_bg = cell.bg == emuterra_termcore::Color::Default;
                if bg != bg_default || (snap.reverse_video && default_bg) {
                    self.bg.push(Instance::solid(x, y, w, 1.0, bg));
                }
                // A continuation is the right half of a wide glyph: no glyph of
                // its own, exactly like `SnapshotLine::text` skips it.
                if cell.width == CellWidth::Continuation {
                    continue;
                }
                // **SGR 8 (invisible) draws no glyph at all.** The text is still in the
                // grid and still in the scrollback, so `cat` on a hidden file is
                // invisible and `less` on a prompt still scrolls; only the pixels are
                // withheld. Making the colour transparent instead would be the same
                // thing with a wider door: a glyph with `a == 0` still costs an
                // instance and still samples the atlas.
                if attrs.invisible() {
                    continue;
                }
                // The face this cell's glyphs come from: the real bold face when there is one,
                // otherwise the regular one — in which case the synthetic weight
                // below is what makes it bold.
                let face = if attrs.bold() && self.bold_face {
                    FaceId::TERMINAL_BOLD
                } else {
                    FaceId::TERMINAL
                };
                let ascent = if face == FaceId::TERMINAL_BOLD {
                    ascent_bold
                } else {
                    ascent_regular
                };
                // The ligature path draws the shaped glyphs anchored at this
                // cell (a `.liga` part reaches over the previous cell through its
                // own metrics); otherwise the cell is drawn per character, exactly
                // as before. Both place the glyph by the same baseline rule.
                // The coverage curve's **direction** for this run: light text
                // on a dark ground is thinned, dark text on a light ground is
                // thickened. The renderer knows both colours of the run it is
                // about to draw, and the atlas keeps the two curves apart.
                let curve = u8::from(!theme::is_lighter(fg, bg));
                let shaped = row_ligatures
                    .as_ref()
                    .filter(|plan| plan[col].shaped)
                    .map(|plan| &plan[col].glyphs);
                if let Some(glyphs) = shaped {
                    for sg in glyphs {
                        if let Some(p) = self.glyph_indexed(face, sg.gid, glyph_px, phase) {
                            self.push_text_glyph(x, y, &p, fg, attrs, cw, chh_px, ascent);
                        }
                    }
                } else {
                    for c in cell.text.chars() {
                        let key = self.glyph_key(
                            face,
                            c,
                            glyph_px,
                            phase,
                            curve,
                            cell.width == CellWidth::Wide,
                        );
                        if let Some(p) = self.glyph(face, &key, c) {
                            self.push_text_glyph(x, y, &p, fg, attrs, cw, chh_px, ascent);
                        }
                    }
                }

                // The drawn rules: underline, strike, overline.
                //
                // A **curly** underline is drawn as a single line, and that is recorded
                // rather than hidden: the glyph that would wave the line is a rotated
                // quad, and a straight line under it is closer to the truth than a
                // missing one.
                //
                // Drawn in the **foreground** colour, which is what makes an underline
                // on coloured text the same colour as the text — every terminal does
                // this and a rule in the background colour disappears on a coloured
                // cell.
                let thickness = metrics.decor_thickness / chh_px;
                let mut rule = |fy: f32, lines: usize| {
                    for n in 0..lines {
                        let top = fy + n as f32 * (metrics.decor_thickness + 1.0) / chh_px;
                        self.bg.push(Instance::solid(x, top, w, thickness, fg));
                    }
                };
                // The rule sits `underline_offset` px **above the cell's bottom**,
                // so it stays inside the cell it belongs to.
                //
                // It was `y + 1.0 + offset`, which is one whole cell **below** the
                // glyph: the underline appeared under the *next* line. The test caught
                // it and reported "the underline added no lit row", which was true and
                // unhelpful — so `rows_lit_of` now measures two cells, and a rule in
                // the wrong one shows up as a row at index ~21 instead of nowhere.
                let under_top =
                    y + 1.0 - (metrics.underline_offset + metrics.decor_thickness) / chh_px;
                match attrs.underline() {
                    emuterra_termcore::Underline::None => {}
                    // `Double` is two lines with a gap; `Curly` is one, see above.
                    emuterra_termcore::Underline::Single | emuterra_termcore::Underline::Curly => {
                        rule(under_top, 1);
                    }
                    emuterra_termcore::Underline::Double => {
                        rule(under_top, 2);
                    }
                }
                if attrs.strike() {
                    // Through the middle of the cell, which is where the font's own
                    // strike-through sits: the x-height, not the cap height.
                    rule(y + 0.5 - thickness * 0.5, 1);
                }
                if attrs.overline() {
                    rule(y + (1.0 - thickness) * 0.25, 1);
                }
            }
        }

        // The cursor: whatever rectangles the window handed over.
        //
        // Drawn **regardless of the damage region**, and deliberately: the grid
        // does not report a cursor move as damage, so clipping the cursor to the
        // region would leave it standing in the wrong cell until something else
        // happened to be damaged. Four quads is not worth a wrong cursor, and
        // this is the one instance that is not proportional to the grid.
        //
        // The rectangles are in **pixels relative to the cell**, because that is
        // what `emuterra_ui::cursor::cursor_rects` returns and what a bar `t` px
        // wide is; the instance wants cell units, so the division is here. A
        // `None` means the cursor is in its off blink phase, and an empty batch
        // is the whole of what a dark caret is.
        if snap.cursor.visible && (snap.cursor.row as usize) < rows {
            // Snapped like every other cell, for the same reason: a cursor drawn a
            // third of a pixel to the right of the character it covers is a cursor
            // that looks like it is one column further on than it is.
            let at =
                crate::metrics::cell_origin(snap.cursor.col, snap.cursor.row, &metrics, origin_px);
            for (rx, ry, rw, rh) in &self.cursor_rects {
                self.cursor.push(Instance::solid(
                    (at.0 + rx) / cw,
                    (at.1 + ry) / chh_px,
                    rw / cw,
                    rh / chh_px,
                    // The caret's colour is the **palette's** (`OSC 12` changes
                    // it), and not the metrics' — the metrics hold the colour
                    // the session was configured with.
                    crate::palette::linear(palette.cursor()),
                ));
            }
        }
    }

    /// Appends the window's chrome to the batches built for the grid.
    ///
    /// **After** the grid, deliberately. The two do not overlap — the layout puts
    /// the sidebar beside the grid and the status strip under it — and appending
    /// last means a chrome element that *does* overlap (a scrollbar over the
    /// text, a highlight over a tab) is on top, which is what a caller drawing
    /// that way means. Drawing it first would make an overlapping element
    /// invisible, which is the worse of the two surprises.
    ///
    /// Both conversions are pixel → cell, and both happen here rather than in the
    /// caller: the caller thinks in pixels because that is what a window size and
    /// a menu-bar height are, and a caller that had to divide by the cell size
    /// would get it subtly wrong for every rect.
    pub(super) fn build_chrome(&mut self, chrome: &Chrome) {
        let cw = self.metrics.cell_width;
        let chh = self.metrics.cell_height;
        // The icon instances are this frame's, not the last one's: a theme change or a
        // toolbar button disappearing must not leave a quad behind.
        self.icons.clear();
        // The overlay layers are this frame's too, for the same reason.
        self.chrome_layers.clear();
        if cw <= 0.0 || chh <= 0.0 {
            // A zero cell size would divide by zero for every rect and every
            // glyph. It means the metrics have not been filled in yet, and
            // drawing nothing is better than drawing at infinity.
            return;
        }

        // The three batches are **taken out** of the renderer for the length of
        // this function, because the label pass appends to whichever batch the
        // layer it is drawing belongs to, and two mutable borrows of the
        // renderer would not be one borrow.
        let mut bg = std::mem::take(&mut self.bg);
        let mut text = std::mem::take(&mut self.text);
        let mut icons = std::mem::take(&mut self.icons);

        for (index, layer) in chrome.layers().iter().enumerate() {
            // The **base** layer shares the frame's two batches with the grid: the
            // terminal's well is a chrome rectangle and it has to be under the
            // grid's glyphs. Every other layer is over the grid by definition,
            // so it has batches of its own.
            let mut batch = LayerBatch::default();
            let (rects_out, text_out, icons_out) = if index == 0 {
                (&mut bg, &mut text, &mut icons)
            } else {
                (&mut batch.bg, &mut batch.text, &mut batch.icons)
            };

            // The base layer's rects go **under** the grid's cell backgrounds,
            // which `build_grid` has already put in `bg`: the terminal's well is
            // one of these rects, and drawn after the cells it painted over every
            // background a program asked for (htop's header row, its tab labels
            // and its meters' coloured text disappeared — black text on a well
            // that had covered the green behind it).
            let mut under = Vec::new();
            for r in &chrome.rects[layer.rects.clone()] {
                if r.w <= 0.0 || r.h <= 0.0 {
                    continue;
                }
                // The **only** caller that asks for a rounded corner or a border: the
                // grid's cell backgrounds and the cursor go through `Instance::solid`,
                // which leaves `shape` at zero and takes the shader's early return, so
                // the terminal's own cells are untouched by this branch.
                if index == 0 {
                    under.push(r.instance(cw, chh));
                } else {
                    rects_out.push(r.instance(cw, chh));
                }
            }
            if index == 0 {
                rects_out.splice(0..0, under);
            }

            for label in &chrome.labels[layer.labels.clone()] {
                self.push_label_instances(label, chrome, cw, chh, text_out);
            }

            // The chrome's icons, **after** the rects and **before** the labels — the same
            // order they are drawn in, so the list order and the frame order cannot drift.
            //
            // Filtered here as well as in the draw path for the same reason inline images are
            // not: a fabricated or released `ImageId` must draw **nothing**, never a
            // cell-sized rectangle in the colour of the texture that used to be there.
            for q in &chrome.icons[layer.icons.clone()] {
                if q.w <= 0.0 || q.h <= 0.0 {
                    continue;
                }
                if self.icon_store.bind_group(q.id).is_none() {
                    continue;
                }
                icons_out.push(IconDraw {
                    instance: q.instance(cw, chh),
                    id: q.id,
                });
            }

            if index > 0 {
                self.chrome_layers.push(batch);
            }
        }

        self.bg = bg;
        self.text = text;
        self.icons = icons;
    }

    /// Rasterises one label and appends its glyph instances to `out`.
    ///
    /// ## Why it is a function and not a loop in `build_chrome`
    ///
    /// Because a label belongs to a **layer**, and the layer decides which batch
    /// the glyphs go into: the base layer's labels go into the frame's text
    /// batch and an overlay layer's labels go into that layer's own. The
    /// rasterising is the same in both cases, so it is written once and the
    /// caller says where the result goes.
    pub(super) fn push_label_instances(
        &mut self,
        label: &Label,
        chrome: &Chrome,
        cw: f32,
        chh: f32,
        out: &mut Vec<Instance>,
    ) {
        let dim = self.atlas.dim() as f32;
        // The label's **own** size and face, not the window's: `Chrome::font_px`
        // is the default a label falls back on, and a label that names a
        // different size gets the face whose ascent belongs to that size.
        let px = if label.px > 0.0 {
            label.px
        } else {
            chrome.font_px
        };
        let ascent = self
            .face(label.face)
            .horizontal_line_metrics(px)
            .map_or(px * 0.8, |m| m.ascent);
        let mut pen = label.x;
        let mut prev: Option<char> = None;
        for c in label.text.chars() {
            // The kerning between this character and the one before it, taken
            // from the face and added to the pen **before** the glyph. This is
            // the same call `chrome::Measurer::kern` makes on the same face, and
            // it has to be: a layout that measures a label with kerning and
            // draws it without is a label wider than the room it was given, by
            // exactly the kern total — a fraction of a pixel per character pair,
            // invisible in a screenshot and wrong in every right-aligned column.
            //
            // The terminal grid below does **not** do this, and must not: a cell
            // is a cell, and a program's output does not get proportional
            // spacing whatever the shell's own font kerns.
            let kern = prev.map_or(0.0, |p| {
                self.face(label.face)
                    .horizontal_kern(p, c, px)
                    .unwrap_or(0.0)
            });
            prev = Some(c);
            // A chrome label is drawn in the chrome face, whose curve is the chrome own.
            let key = self.glyph_key(label.face, c, px, 0, 0, false);
            // The borrow ends here on purpose: `glyph_sized` needs `&mut self`
            // for the atlas, and the instance pushed after it must not hold
            // that borrow.
            let Some(placed) = self.glyph_sized(label.face, &key, c, px) else {
                continue;
            };
            let advance = placed.advance;
            if placed.rect.w != 0 {
                // …and **snapped to a whole pixel**, which is the same rule the
                // grid path applies below and the reason it has to apply there.
                //
                // The atlas packs glyphs **edge to edge**: two neighbours on a
                // shelf are adjacent texels with nothing between them, so a quad
                // that reads half a texel outside its own rectangle reads a
                // *different letter*. The fragment shader samples with a linear
                // filter, and a screen pixel's centre lands on a texel's centre
                // only when the quad's own top-left corner is a whole pixel — so
                // an unrounded quad blurs itself and grows strokes out of the
                // glyphs beside it.
                //
                // A chrome label's pen is unrounded **by construction**: an advance
                // is a fraction of a pixel, `ascent` is a fraction of a pixel, and
                // so is `label.y` (it centres the line box). Every glyph of every
                // label was therefore sampled off the texel centres — measured at
                // a constant **0.625 px** vertically and at the pen's own fraction
                // horizontally — and the sidebar's `PROD (38)` came out as
                // `PRQD (38)`, the `O` wearing the shelf below it as a tail.
                // Rounding moves each glyph by at most half a pixel and keeps the
                // **baseline** whole, because `ascent` is the same number for
                // every glyph of a face: it is a shift of the line, not a wobble
                // of the letters within it.
                //
                // The pen itself stays unrounded — `pen` below advances by the
                // face's own `advance_width`, and rounding it would accumulate a
                // whole pixel of error over a long label.
                let (left, top) = (
                    (pen + placed.xmin as f32).round(),
                    (label.y + ascent - (placed.ymin + placed.height) as f32).round(),
                );
                out.push(Instance::glyph(
                    left / cw,
                    top / chh,
                    placed.rect.w as f32 / cw,
                    placed.rect.h as f32 / chh,
                    [
                        placed.rect.x as f32 / dim,
                        placed.rect.y as f32 / dim,
                        (placed.rect.x + placed.rect.w) as f32 / dim,
                        (placed.rect.y + placed.rect.h) as f32 / dim,
                    ],
                    label.color,
                    // Chrome labels are never italic: they are the window's own
                    // text, not a program's, and a menu bar that leans would be a
                    // window nobody trusts.
                    GlyphFlags::NONE,
                ));
            }
            pen += kern + advance;
        }
    }
}
