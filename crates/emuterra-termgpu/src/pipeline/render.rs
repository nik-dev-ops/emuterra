use super::*;

impl Renderer {
    /// One instanced batch on the glyph pipeline: one draw call, or none for an empty
    /// batch.
    ///
    /// Factored out of the frame's draw loop for the reason the loop was split at all:
    /// the icons have to go **between** two batches, and a three-way `for` cannot be cut
    /// in the middle without either a flag or three copies of six lines.
    ///
    /// ## It sets the pipeline and the atlas bind group **itself**, and that is the fix
    ///
    /// The frame's draw order is `bg` → **icons** → `text` → `cursor`, and the icon pass
    /// is a *different* pipeline with a *different* bind group per icon. A batch that ran
    /// after it inherited the image pipeline and the last icon's texture.
    ///
    /// An earlier version of this set the pipeline and the bind group **once**, before the
    /// loop, exactly as the code did when the loop held all three batches. With the icons
    /// inserted in the middle that is a bug, and it is a silent one: every glyph was
    /// sampled from a 32x32 icon texture instead of the atlas, so the grid drew
    /// **nothing** — and `ci/mouse-demo.sh` reported it as
    ///
    /// ```text
    /// the screen had no text on it before the zoom, so there is nothing to compare
    /// ```
    ///
    /// which is the honest sentence for "the window has no text in it". Every headless
    /// test passed throughout, because none of them renders a frame.
    pub(super) fn draw_batch(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        batch: &[Instance],
        draw_calls: &mut u32,
    ) {
        if batch.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        let buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("instances"),
                contents: bytemuck::cast_slice(batch),
                usage: wgpu::BufferUsages::VERTEX,
            });
        pass.set_vertex_buffer(0, buf.slice(..));
        pass.draw(0..6, 0..batch.len() as u32);
        *draw_calls += 1;
    }

    /// The chrome's icons, on the **image** pipeline and the **icon store**'s bind groups.
    ///
    /// One draw call each, for the reason `ImageStore`'s own doc gives: each icon has its
    /// own texture, and a single bind group cannot be bound per instance.
    ///
    /// ## The `expect`
    ///
    /// `build_chrome` filtered every quad through `icon_store.bind_group(..)`, and the
    /// store cannot change between there and here — the frame is built and submitted
    /// inside one call, with no `&mut Renderer` in between.
    pub(super) fn draw_icons(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        icons: &[IconDraw],
        draw_calls: &mut u32,
    ) {
        if icons.is_empty() {
            return;
        }
        let instances: Vec<Instance> = icons.iter().map(|i| i.instance).collect();
        let buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("icon instances"),
                contents: bytemuck::cast_slice(&instances),
                usage: wgpu::BufferUsages::VERTEX,
            });
        pass.set_pipeline(&self.image_pipeline);
        pass.set_vertex_buffer(0, buf.slice(..));
        for (slot, icon) in icons.iter().enumerate() {
            let bg = self
                .icon_store
                .bind_group(icon.id)
                .expect("filtered in build_chrome, and the store cannot change in between");
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..6, slot as u32..slot as u32 + 1);
            *draw_calls += 1;
        }
    }

    /// Render one frame of `snapshot` into `view`, drawing the whole grid.
    ///
    /// This is [`Renderer::render_damaged`] with `DamageRegion::Full`. The
    /// indirection exists so the region semantics have exactly one
    /// implementation; a second full-frame path would be a second place for the
    /// "a scroll moves every line" rule to be wrong in.
    pub fn render(&mut self, view: &wgpu::TextureView, snapshot: &Snapshot) -> RenderStats {
        let plain = Chrome::plain(
            self.metrics.background,
            self.metrics.cell_width,
            self.metrics.cell_height,
            snapshot.cols,
            snapshot.rows,
        );
        self.render_chrome_damaged(
            view,
            snapshot,
            &emuterra_termcore::DamageRegion::Full,
            &plain,
        )
    }

    /// Render the grid **and the window around it**.
    ///
    /// This is the path a real window uses; [`Renderer::render`] is the degenerate
    /// case of it with an empty [`Chrome`], and both go through
    /// [`Renderer::render_chrome_damaged`] so there is exactly one implementation
    /// of "turn a grid and a window into a frame".
    pub fn render_chrome(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        chrome: &Chrome,
    ) -> RenderStats {
        self.render_chrome_damaged(
            view,
            snapshot,
            &emuterra_termcore::DamageRegion::Full,
            chrome,
        )
    }

    /// Two grids and the chrome, at two origins.
    ///
    /// ## Why this is a **second argument and not a second pipeline**
    ///
    /// Because the origin is not a pipeline property. `build_grid(.., origin_px)`
    /// folds the origin into every instance's cell coordinates before they reach the
    /// vertex buffer, and the shader reads `pos_size.x * cell_width` — absolute
    /// pixels from the window's own top-left corner. So a second grid is a second
    /// call of the same loop with a different `origin_px`, and both grids end up in
    /// **one** instance buffer, drawn by one pass, in one frame.
    ///
    /// ## What is shared and what is not
    ///
    /// `chrome.origin` still decides where the **images** and the image placeholders
    /// land, because those belong to one session — the active one — and the window
    /// sets `chrome.origin` to that pane's grid. The clear colour, the chrome's
    /// rects, labels and icons are one frame's chrome whichever grid is where, which
    /// is why there is no second `Chrome` here.
    ///
    /// ## `cols`/`rows` in the uniforms
    ///
    /// The largest of the two, because the WGSL **does not read them**: `Globals`'s
    /// `cols` and `rows` are written and never sampled, and taking the largest keeps
    /// that fact harmless if a shader ever does start reading them.
    pub fn render_chrome_two_grids(
        &mut self,
        view: &wgpu::TextureView,
        first: &Snapshot,
        first_at: (f32, f32),
        second: &Snapshot,
        second_at: (f32, f32),
        chrome: &Chrome,
    ) -> RenderStats {
        self.render_chrome_grids(view, &[(first, first_at), (second, second_at)], chrome)
    }

    /// **Any number of grids** and the chrome, each at its own origin.
    ///
    /// ## Why the two-grid door was not enough
    ///
    /// A tab is a tree of panes, and a **2×2** quad is four grids. The window
    /// used to fall back to the one-grid door for three or four panes, so a quad
    /// drew **one** pane's cells and the other three were whichever frame was
    /// left on the surface. The renderer's inner loop was already a list —
    /// [`Self::render_grids_damaged`] walks `&[(&Snapshot, (f32, f32))]` — so
    /// this is the door it should have had, not a second implementation.
    ///
    /// The order of the list is the order the window's panes are drawn; every
    /// grid's instances append to **one** buffer that one pass draws, exactly as
    /// the two-grid call did.
    pub fn render_chrome_grids(
        &mut self,
        view: &wgpu::TextureView,
        grids: &[(&Snapshot, (f32, f32))],
        chrome: &Chrome,
    ) -> RenderStats {
        self.render_grids_damaged(view, grids, &emuterra_termcore::DamageRegion::Full, chrome)
    }

    /// [`Self::render`] with spans — the degenerate chrome, and the spelling a
    /// proof or a test wants.
    pub fn render_with_syntax(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        syntax: &[Vec<Span>],
    ) -> RenderStats {
        let plain = Chrome::plain(
            self.metrics.background,
            self.metrics.cell_width,
            self.metrics.cell_height,
            snapshot.cols,
            snapshot.rows,
        );
        self.syntax = vec![syntax.to_vec()];
        let out = self.render_chrome_damaged(
            view,
            snapshot,
            &emuterra_termcore::DamageRegion::Full,
            &plain,
        );
        self.syntax.clear();
        out
    }

    /// [`Self::render_with_syntax`] **and** cell overrides.
    ///
    /// The degenerate chrome and the spelling a test wants: the same frame the
    /// syntax tests read back, with the selection and the matches drawn over
    /// it.
    pub fn render_with_overlays(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        syntax: &[Vec<Span>],
        highlights: &[CellHighlight],
    ) -> RenderStats {
        let plain = Chrome::plain(
            self.metrics.background,
            self.metrics.cell_width,
            self.metrics.cell_height,
            snapshot.cols,
            snapshot.rows,
        );
        self.syntax = vec![syntax.to_vec()];
        self.highlights = vec![sorted_highlights(highlights)];
        let out = self.render_chrome_damaged(
            view,
            snapshot,
            &emuterra_termcore::DamageRegion::Full,
            &plain,
        );
        self.syntax.clear();
        self.highlights.clear();
        out
    }

    /// Render the grid with syntax spans **and** cell overrides.
    ///
    /// The overrides are handed to [`Self::build_grid`] and consumed there;
    /// nothing else in the frame knows they exist and the `Snapshot` is not
    /// modified — a selection is drawn **over** the grid, never into it, so
    /// copy, search and the scrollback keep reading what the program printed.
    ///
    /// The list is sorted by the renderer, so a caller may hand the overrides
    /// over in any order; the draw loop reads them with a forward cursor.
    pub fn render_chrome_with_overlays(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        chrome: &Chrome,
        syntax: &[Vec<Span>],
        highlights: &[CellHighlight],
    ) -> RenderStats {
        self.syntax = vec![syntax.to_vec()];
        self.highlights = vec![sorted_highlights(highlights)];
        let out = self.render_chrome(view, snapshot, chrome);
        // Cleared, not left behind: a renderer that kept them would colour the
        // *next* frame's grid from a screen that is no longer on it.
        self.syntax.clear();
        self.highlights.clear();
        out
    }

    /// Render terminal damage with syntax spans, preserving the front buffer's
    /// undamaged rows.
    pub fn render_chrome_damaged_with_syntax(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        damage: &emuterra_termcore::DamageRegion,
        chrome: &Chrome,
        syntax: &[Vec<Span>],
    ) -> RenderStats {
        self.syntax = vec![syntax.to_vec()];
        let out = self.render_chrome_damaged(view, snapshot, damage, chrome);
        self.syntax.clear();
        out
    }

    /// Render a damaged region with the syntax and selection overlays rebuilt
    /// inside the same clip. The caller widens damage to include every row
    /// affected by moving or changing an overlay.
    pub fn render_chrome_damaged_clipped_with_overlays(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        damage: DamageClip,
        chrome: &Chrome,
        syntax: &[Vec<Span>],
        highlights: &[CellHighlight],
    ) -> RenderStats {
        self.syntax = vec![syntax.to_vec()];
        self.highlights = vec![sorted_highlights(highlights)];
        let out = self.render_chrome_damaged_clipped(
            view,
            snapshot,
            &damage.region,
            chrome,
            Some(damage.scissor),
        );
        self.syntax.clear();
        self.highlights.clear();
        out
    }

    /// The split's two-grid spelling of [`Self::render_chrome_with_overlays`],
    /// with each grid's spans **and** overrides carried beside that grid in a
    /// [`GridDraw`].
    pub fn render_chrome_two_grids_with_overlays(
        &mut self,
        view: &wgpu::TextureView,
        first: GridDraw<'_>,
        second: GridDraw<'_>,
        chrome: &Chrome,
    ) -> RenderStats {
        self.render_chrome_grids_with_overlays(view, &[first, second], chrome)
    }

    /// [`Self::render_chrome_grids`] with each grid's spans **and** overrides
    /// carried beside it in a [`GridDraw`] — the quad's spelling of the two-grid
    /// doors.
    ///
    /// A caller that transposed two panes' spans would paint one pane in the
    /// other's colours; carrying them beside the grid is what makes that
    /// transposition impossible to write down.
    pub fn render_chrome_grids_with_overlays(
        &mut self,
        view: &wgpu::TextureView,
        draws: &[GridDraw<'_>],
        chrome: &Chrome,
    ) -> RenderStats {
        self.syntax = draws.iter().map(|d| d.syntax.to_vec()).collect();
        self.highlights = draws
            .iter()
            .map(|d| sorted_highlights(d.highlights))
            .collect();
        let grids: Vec<(&Snapshot, (f32, f32))> =
            draws.iter().map(|d| (d.snapshot, d.at)).collect();
        let out = self.render_chrome_grids(view, &grids, chrome);
        self.syntax.clear();
        self.highlights.clear();
        out
    }

    /// Render the grid with syntax spans as a **colour override** (Decision 5).
    ///
    /// The spans are handed to [`Self::build_grid`] and consumed there.
    ///
    /// `syntax` is one vector per **row**, and a short one is not an error: rows
    /// beyond it are drawn unhighlighted, so a caller that stops early because a
    /// row changed cannot make the renderer read past the end.
    pub fn render_chrome_with_syntax(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        chrome: &Chrome,
        syntax: &[Vec<Span>],
    ) -> RenderStats {
        self.syntax = vec![syntax.to_vec()];
        let out = self.render_chrome(view, snapshot, chrome);
        // Cleared, not left behind: a renderer that kept the spans would colour
        // the *next* frame's grid from a screen that is no longer on it.
        self.syntax.clear();
        out
    }

    /// The split's two-grid spelling of [`Self::render_chrome_with_syntax`], with
    /// each grid's spans carried beside that grid in a [`GridDraw`].
    pub fn render_chrome_two_grids_with_syntax(
        &mut self,
        view: &wgpu::TextureView,
        first: GridDraw<'_>,
        second: GridDraw<'_>,
        chrome: &Chrome,
    ) -> RenderStats {
        self.render_chrome_grids_with_syntax(view, &[first, second], chrome)
    }

    /// [`Self::render_chrome_grids`] with each grid's spans carried beside it.
    ///
    /// The quad's syntax path: a frame with no selection and no match has no
    /// overrides to pass, and one empty list per pane is what the two-grid call
    /// used to spell with two fields.
    pub fn render_chrome_grids_with_syntax(
        &mut self,
        view: &wgpu::TextureView,
        draws: &[GridDraw<'_>],
        chrome: &Chrome,
    ) -> RenderStats {
        self.syntax = draws.iter().map(|d| d.syntax.to_vec()).collect();
        let grids: Vec<(&Snapshot, (f32, f32))> =
            draws.iter().map(|d| (d.snapshot, d.at)).collect();
        let out = self.render_chrome_grids(view, &grids, chrome);
        self.syntax.clear();
        out
    }

    /// Render only what `damage` says changed.
    ///
    /// ## Status: consumed by the GPU window through a persistent front texture
    ///
    /// The region logic is verified by `tests/damage.rs` (mutation-checked: the
    /// `None` case, the column range and the scroll case each have a test that
    /// fails when the corresponding behaviour is removed).
    ///
    /// A **swapchain** cannot keep pixels between frames: its contents are
    /// undefined after `present`, wgpu 30 has no buffer-age query, and the GL
    /// surface offers `RENDER_ATTACHMENT` only (no `COPY_SRC`/`COPY_DST`). So the
    /// window draws every frame into [`crate::front::FrontBuffer`] — a full
    /// frame clears it, a partial frame (scissor, `LoadOp::Load`, and the
    /// window's background drawn first inside the scissor, because a cell that
    /// lost its glyph draws no quad of its own) draws inside it — and presenting
    /// is one full-screen draw of that texture into the swapchain image. The
    /// contract is `tests/front_buffer.rs`: N random partial updates plus the
    /// blit are byte-identical to a full redraw of the final state, on
    /// `WGPU_BACKEND=gl` and `vulkan`. The only partial frame the application
    /// asks for is the caret's (and the clock's strip); every other frame is
    /// still `Full`.
    ///
    /// ## The cases that must not be narrowed
    ///
    /// * `Lines` — a scroll moves **every** line's content. Drawing only the
    ///   reported span leaves the old text behind, which is a corrupted screen
    ///   rather than a slow one, so this is treated as a full frame.
    /// * `Rect` — drawn as given, then clipped to the grid. After a resize the
    ///   tracked coordinates can name rows the snapshot no longer has, and
    ///   reading past the end of a line panics.
    pub fn render_damaged(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        damage: &emuterra_termcore::DamageRegion,
    ) -> RenderStats {
        let plain = Chrome::plain(
            self.metrics.background,
            self.metrics.cell_width,
            self.metrics.cell_height,
            snapshot.cols,
            snapshot.rows,
        );
        self.render_chrome_damaged(view, snapshot, damage, &plain)
    }

    /// Builds the grid's instances for a damage region, **without drawing**.
    ///
    /// The **CPU half** of a frame, and the reason it is a public door: the
    /// budget row `render_200x100_cells` is about this work, and it could
    /// not be measured while the only way into it was a private method. The
    /// row's own note says so: "a benchmark in `benches/` cannot reach the
    /// CPU half of a frame without exposing it".
    ///
    /// It builds the **whole** grid (`DamageRegion::Full`), because that is
    /// what the row measures, and it returns what it built so that the
    /// caller can see the shape of the work without counting the instances.
    ///
    /// It needs a **device**, because the renderer's atlas is where the
    /// glyphs are rasterised — there is no CPU-only spelling of "build the
    /// glyphs of this cell" in this crate.
    pub fn build_damaged(&mut self, snapshot: &Snapshot) -> Built {
        self.clear_grid_instances();
        let damage = emuterra_termcore::DamageRegion::Full;
        self.build_grid(snapshot, &damage, (0.0, 0.0), None, None);
        Built {
            background: self.bg.len(),
            glyphs: self.text.len(),
            cursor: self.cursor.len(),
            cells: snapshot.cols as usize * snapshot.rows as usize,
        }
    }

    /// The one path: the grid, the chrome, the clear colour and the three batches.
    pub fn render_chrome_damaged(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        damage: &emuterra_termcore::DamageRegion,
        chrome: &Chrome,
    ) -> RenderStats {
        self.render_chrome_damaged_clipped(view, snapshot, damage, chrome, None)
    }

    /// A **partial** frame: the damage's cells, and a **scissor** on top.
    ///
    /// ## Why the scissor and the damage are two things
    ///
    /// The **damage** says which *cells* the grid builds its instances for,
    /// and the **scissor** says which *pixels* the pass may write. A frame
    /// that changes one cell has both: one cell of instances, and one cell
    /// of pixels.
    ///
    /// ## Why the surface is **loaded** and not cleared
    ///
    /// Because a partial frame leaves everything outside its scissor as it
    /// was, and clearing the attachment would wipe it. So the pass loads the
    /// surface instead of clearing it, and the scissor keeps the pass inside
    /// the region that changed.
    pub fn render_chrome_damaged_clipped(
        &mut self,
        view: &wgpu::TextureView,
        snapshot: &Snapshot,
        damage: &emuterra_termcore::DamageRegion,
        chrome: &Chrome,
        scissor: Option<(f32, f32, f32, f32)>,
    ) -> RenderStats {
        // The caller's **scissor** becomes the frame's clip — and a caller
        // with no scissor leaves the frame's own clip **alone**.
        //
        // ## Why it is not overwritten
        //
        // Because the clip is the **frame's**: the window sets it before the
        // frame is drawn, and the door that draws the frame must not throw it
        // away. A door that has a scissor of its own says so; a door that has
        // none says nothing, and the frame's clip stands.
        if let Some((x, y, w, h)) = scissor {
            self.frame_clip = Some(FrameClip {
                cells: *damage,
                pixels: vec![ClipRect {
                    x0: x.floor() as i64,
                    y0: y.floor() as i64,
                    x1: (x + w).ceil() as i64,
                    y1: (y + h).ceil() as i64,
                }],
            });
        }
        let origin = if self.metrics.cell_width > 0.0 && self.metrics.cell_height > 0.0 {
            chrome.origin
        } else {
            (0.0, 0.0)
        };
        self.render_grids_damaged(view, &[(snapshot, origin)], damage, chrome)
    }

    /// The one frame: **a list of grids**, the chrome, the clear colour and the three
    /// batches.
    ///
    /// One list rather than one grid because a split is two and a second entry point
    /// for it would be a second copy of the eighty lines below — which is the copy
    /// that decides the clear colour, the uniform writes and the order of the four
    /// batches. `render_chrome_damaged` is the one-grid spelling and
    /// [`Self::render_chrome_two_grids`] the two-grid one; both come here.
    pub(super) fn render_grids_damaged(
        &mut self,
        view: &wgpu::TextureView,
        grids: &[(&Snapshot, (f32, f32))],
        damage: &emuterra_termcore::DamageRegion,
        chrome: &Chrome,
    ) -> RenderStats {
        // The **clip** of this frame, if it has one: the grid's cells and the
        // pixels the pass may write. A frame with no clip is the ordinary
        // frame, and the ordinary frame's damage is the one the caller gave.
        let clip = self.frame_clip.clone();
        let (damage, scissors): (&emuterra_termcore::DamageRegion, Vec<(f32, f32, f32, f32)>) =
            match &clip {
                Some(clip) => {
                    // One scissor **per rectangle** of the frame's pixels, never the
                    // union. A frame with two regions far apart (the caret's cell and
                    // the status strip's clock) used to get one scissor around both —
                    // the whole terminal from the caret's row down — and the pass
                    // cleared that rectangle but rebuilt only the caret's cell, so
                    // every second the cursor's row and everything under it went
                    // blank on the GPU path.
                    let pixels: Vec<(f32, f32, f32, f32)> = clip
                        .pixels
                        .iter()
                        .map(|r| {
                            let (x0, y0, x1, y1) =
                                (r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32);
                            (x0, y0, x1 - x0, y1 - y0)
                        })
                        .collect();
                    // The **damage**: the frame's clip names a restriction only
                    // when it is not `Full`. An ordinary frame's clip says "the
                    // whole grid", and the caller's damage is then the damage —
                    // a door that was told about a damaged grid must not have it
                    // widened by the frame.
                    let cells = if matches!(clip.cells, emuterra_termcore::DamageRegion::Full) {
                        damage
                    } else {
                        &clip.cells
                    };
                    (cells, pixels)
                }
                None => (damage, Vec::new()),
            };
        // **Nothing changed, so draw nothing.** Not "clear and draw nothing":
        // the pass clears its colour attachment, so a pass with no damage would
        // wipe whatever was there.
        //
        // A **partial** frame is the exception: its scissor says what
        // changed, so an empty grid damage with a scissor is a frame that
        // redraws the chrome inside the scissor and nothing else.
        if damage.is_empty() && scissors.is_empty() {
            return RenderStats {
                draw_calls: 0,
                glyphs: 0,
            };
        }
        let cw = self.metrics.cell_width;
        let chh = self.metrics.cell_height;
        // **Every grid's** instances go into the one buffer this pass draws, so the
        // three of them are cleared **once** here and each grid's loop below only
        // appends. Clearing per grid would erase the previous grid's glyphs.
        self.clear_grid_instances();
        // The spans are **taken out** of the field for the same reason the
        // instances are: the loop below needs `&mut self` and the slice it needs
        // borrows `self`, so a field read inside the loop is a borrow of all of
        // it. It goes back afterwards — and the public entry points that set it
        // clear it themselves, so nothing survives the frame.
        let syntax = std::mem::take(&mut self.syntax);
        // The same for the overrides: the loop below needs `&mut self` and the
        // slice it needs borrows `self`.
        let highlights = std::mem::take(&mut self.highlights);
        let mut cols = 0u16;
        let mut rows = 0u16;
        for (index, (grid, at)) in grids.iter().enumerate() {
            let origin_px = if cw > 0.0 && chh > 0.0 {
                // The grid's origin in **pixels**, handed down as it is. It used to be
                // converted to cells here, once, and multiplied per column — which is
                // correct arithmetic and the wrong place for it: `cell_origin` snaps the
                // sum to a whole pixel, and a sum that was already in cells cannot be
                // snapped afterwards.
                *at
            } else {
                (0.0, 0.0)
            };
            self.build_grid(
                grid,
                damage,
                origin_px,
                syntax.get(index).map(Vec::as_slice),
                highlights.get(index).map(Vec::as_slice),
            );
            cols = cols.max(grid.cols);
            rows = rows.max(grid.rows);
        }
        self.syntax = syntax;
        self.highlights = highlights;
        self.build_chrome(chrome);
        // A **partial** frame loads the surface and must first put the window's background
        // back inside its scissor: a cell that lost its glyph (shorter text over longer, a
        // caret that moved away) draws no quad of its own, so without this the old ink stays.
        // The software path does the same with `Framebuffer::clear_clip`. It is the first
        // quad of the first batch, so everything else of the frame is drawn over it.
        if cw > 0.0 && chh > 0.0 && chrome.background[3] > 0.0 {
            for &(sx, sy, sw, sh) in scissors.iter().rev() {
                self.bg.insert(
                    0,
                    Rect::solid(sx, sy, sw, sh, chrome.background).instance(cw, chh),
                );
            }
        }
        // The **images** belong to one session — the active pane's — so they are
        // placed from `chrome.origin`, which the window sets to that pane's grid and
        // not to the first grid in this list.
        let origin_px = if cw > 0.0 && chh > 0.0 {
            chrome.origin
        } else {
            (0.0, 0.0)
        };

        // The **window** size is what the shader turns pixels into NDC with, not
        // the grid size. See `Globals::view_w`.
        let globals = Globals {
            cell_width: cw,
            cell_height: chh,
            atlas_dim: self.metrics.atlas_dim as f32,
            cols: cols.max(1) as f32,
            rows: rows.max(1) as f32,
            view_w: if chrome.size.0 > 0.0 {
                chrome.size.0
            } else {
                cw * f32::from(cols.max(1))
            },
            view_h: if chrome.size.1 > 0.0 {
                chrome.size.1
            } else {
                chh * f32::from(rows.max(1))
            },
            italic_slant: self.metrics.italic_slant.max(0.0),
        };
        self.queue
            .write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));
        self.upload_atlas();

        let bg = chrome.background;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let mut draw_calls = 0u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("grid"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // A **partial** frame **loads** the surface: it changes
                        // what is inside its scissor and leaves the rest as it
                        // was, and clearing would wipe the rest.
                        load: match scissors.is_empty() {
                            false => wgpu::LoadOp::Load,
                            true => wgpu::LoadOp::Clear(wgpu::Color {
                                r: bg[0] as f64,
                                g: bg[1] as f64,
                                b: bg[2] as f64,
                                a: bg[3] as f64,
                            }),
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
                depth_stencil_attachment: None,
            });
            // The **scissors**: the pixels this frame may write, one rectangle
            // at a time. The whole sequence of batches is replayed once per
            // rectangle, each replay confined to its own scissor, so a frame
            // with the caret's cell and the status strip never touches the
            // pixels between them.
            let rounds: Vec<Option<(f32, f32, f32, f32)>> = if scissors.is_empty() {
                vec![None]
            } else {
                scissors.iter().copied().map(Some).collect()
            };
            for round in rounds {
                if let Some((rx, ry, rw, rh)) = round {
                    let x = rx.max(0.0).floor() as u32;
                    let y = ry.max(0.0).floor() as u32;
                    let w = (rw.max(0.0).ceil() as u32).max(1);
                    let h = (rh.max(0.0).ceil() as u32).max(1);
                    pass.set_scissor_rect(x, y, w, h);
                }
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);

                // The first batch is the **rects**, and the icons go in before the labels —
                // so the loop is split in two rather than the icon pass being appended at the
                // end. "After the rects and before the labels" is a real requirement and not a
                // preference: a toolbar button's hover plate is a rect, and an icon drawn
                // before it would be painted over by the very plate that was supposed to be
                // under it.
                //
                // The `set_pipeline`/`set_bind_group` above are **not** what puts each batch on
                // the right state — `draw_batch` does that itself, because `draw_icons` changes
                // both in the middle of the sequence.
                self.draw_batch(&mut pass, &self.bg, &mut draw_calls);
                self.draw_icons(&mut pass, &self.icons, &mut draw_calls);
                self.draw_batch(&mut pass, &self.text, &mut draw_calls);
                self.draw_batch(&mut pass, &self.cursor, &mut draw_calls);

                // One draw call per image, because each image has its own texture —
                // the reasoning and the two costs are in `ImageStore`. A quad whose
                // `ImageId` the store does not know is **skipped, not drawn as
                // white**: a stale handle would otherwise paint a filled cell-sized
                // rectangle where the image used to be, which is exactly the class
                // of defect this project has been bitten by twice.
                //
                // ## `+ origin`, and why only a screenshot found this
                //
                // A quad's `col`/`row` are cells **from the grid**, so they are
                // meaningless without the grid's offset in the window. The glyph pass
                // gets that offset from `build_damaged(.., origin)`; an earlier version
                // of this pass built its instances from the quad alone, so with a
                // sidebar every image was drawn at the **window's top-left** — over
                // the menu bar and the session tree.
                //
                // Ten headless tests passed throughout, because **every one of them
                // used `Chrome::plain`, whose `origin` is `(0.0, 0.0)`**. A test that
                // only ever places a thing where it was already going to be cannot see
                // a missing offset.
                let quads: Vec<ImageQuad> = chrome
                    .images
                    .iter()
                    .copied()
                    .filter(|q| self.images.bind_group(q.id).is_some())
                    .collect();
                if !quads.is_empty() {
                    // The image grid's origin in cells, snapped through the **same**
                    // helper as the text (`cell_origin(0, 0, …)`) so a placeholder drawn
                    // as a label and the image it stands for begin on the same pixel. Two
                    // conversions of one origin — one rounded, one not — is a
                    // placeholder that does not line up with its image.
                    let origin_cells = if cw > 0.0 && chh > 0.0 {
                        let at = crate::metrics::cell_origin(0, 0, &self.metrics, origin_px);
                        (at.0 / cw, at.1 / chh)
                    } else {
                        (0.0, 0.0)
                    };
                    let instances: Vec<Instance> = quads
                        .iter()
                        .map(|q| {
                            let mut i = q.instance();
                            i.x += origin_cells.0;
                            i.y += origin_cells.1;
                            i
                        })
                        .collect();
                    let buf = self
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("image instances"),
                            contents: bytemuck::cast_slice(&instances),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                    pass.set_pipeline(&self.image_pipeline);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    for (slot, q) in quads.iter().enumerate() {
                        // Filtered above, and the store cannot change in between.
                        let bg = self.images.bind_group(q.id).expect("filtered above");
                        pass.set_bind_group(0, bg, &[]);
                        pass.draw(0..6, slot as u32..slot as u32 + 1);
                        draw_calls += 1;
                    }
                }

                // The **overlay layers**, each one drawn completely — its rectangles,
                // then its icons, then its labels — before the next one starts.
                //
                // They come **after** everything the terminal owns — the grid's
                // glyphs, the caret and the inline images — so a panel's scrim
                // covers the terminal's text, the caret and the pictures in it: all
                // three are the terminal's, and a panel over the terminal is over
                // them.
                //
                // This is the whole point of the layers. The frame's own batches
                // above are the **base**: the grid's cells and the window's own
                // chrome. An overlay's rectangles are drawn after the base's
                // labels, so the words of the toolbar and the sidebar cannot come
                // back through the panel's plate — which is exactly what they did
                // when every rectangle of the frame was drawn before every label.
                for layer in &self.chrome_layers {
                    self.draw_batch(&mut pass, &layer.bg, &mut draw_calls);
                    self.draw_icons(&mut pass, &layer.icons, &mut draw_calls);
                    self.draw_batch(&mut pass, &layer.text, &mut draw_calls);
                }
            }
        }
        self.queue.submit([encoder.finish()]);

        RenderStats {
            draw_calls,
            // The overlay layers' glyphs are the frame's glyphs too: a count that
            // left them out would report a frame with a panel on it as smaller
            // than the same frame without one.
            glyphs: (self.text.len()
                + self
                    .chrome_layers
                    .iter()
                    .map(|layer| layer.text.len())
                    .sum::<usize>()) as u32,
        }
    }

    /// A [`Chrome`] that leaves the grid filling the window.
    ///
    /// For the paths that genuinely have no window around the grid — the leak
    /// test's empty frame, and the example that proves the renderer draws a
    /// string. Putting it here rather than in each caller is what keeps
    /// "the grid fills the window" one decision instead of three copies of the
    /// metrics arithmetic.
    pub fn plain_chrome(&self, cols: u16, rows: u16) -> Chrome {
        Chrome::plain(
            self.metrics.background,
            self.metrics.cell_width,
            self.metrics.cell_height,
            cols,
            rows,
        )
    }

    /// The target format this renderer draws into.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The design's images, for upload and for release.
    ///
    /// Public because the **decide-when** is the caller's: the terminal knows
    /// when a placement arrives, when the placement is overwritten
    /// (`OSC 1337 ; File=inline=0`) and when a session closes. A caller that
    /// holds no `&mut Renderer` during any of that can still hold the images.
    pub fn images(&self) -> &ImageStore {
        &self.images
    }

    pub fn images_mut(&mut self) -> &mut ImageStore {
        &mut self.images
    }
}
