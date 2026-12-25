use super::*;

/// An inline image fixed to the text it arrived next to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ImageAnchor {
    /// The pane whose terminal received it; it is drawn only over that pane.
    pub(super) pane: crate::pane_tree::PaneId,
    /// The terminal's `image_epoch` when it arrived; a different one means `ED 2`/`ED 3`/`RIS`
    /// or an alt-screen switch happened since, and the image is gone.
    pub(super) epoch: u64,
    /// The absolute line (`scrolled_total + row`) of its top edge.
    pub(super) line: u64,
    pub(super) col: u16,
    pub(super) cols: f32,
    pub(super) rows: f32,
    pub(super) id: emuterra_termgpu::image::ImageId,
    /// The part of the texture shown (kitty's crop); the whole image unless one was asked for.
    pub(super) uv: [f32; 4],
    /// The pixel offset inside the first cell (kitty `X`/`Y`), in cells.
    pub(super) dx: f32,
    pub(super) dy: f32,
}

/// How many anchored images a window keeps; older ones are dropped.
pub(super) const MAX_ANCHORED_IMAGES: usize = 64;
impl TerminalApp {
    /// Turns the active pane's pending image placements into textures and quads.
    ///
    /// ## What it does, in order
    ///
    /// 1. **Takes** the placements from the active pane's terminal. Only the
    ///    active one: a background pane's images would have to be stored per pane
    ///    to be drawn later, and a single shared list would put the wrong
    ///    session's picture on this session's screen.
    /// 2. **Decides** each one with [`crate::images::TermImage::decide`] — the
    ///    pure function, tested without a GPU.
    /// 3. **Decodes** what may be drawn, and **uploads** it into the window's
    ///    store. Every failure path ends in a refusal with a sentence, never in a
    ///    panic and never in silence.
    /// 4. **Records** the quads for the next `frame_parts`, and the placeholders
    ///    for the status strip.
    pub fn drain_images(&mut self) -> bool {
        // An image that was **not** read because its protocol is switched off
        // (`images.protocols`) is said on the strip. The sentence is taken
        // **before** the pane is borrowed, because the strip is the window's
        // and the pane is the pane's.
        let refusal = {
            let index = self.active_pane_index();
            index
                .and_then(|index| self.panes.get_mut(index))
                .and_then(|pane| pane.session.terminal_mut().take_image_refusal())
        };
        let mut said = false;
        if let Some(reason) = refusal {
            self.note = reason;
            said = true;
        }
        let Some(pane) = self.active_pane_mut() else {
            self.image_quads.clear();
            self.image_placeholders.clear();
            return said;
        };
        let remote = pane.session.is_remote();
        let anchor_pane = pane.id;
        let anchor_epoch = pane.session.terminal().grid().image_epoch();
        let placements = pane.session.terminal_mut().take_images();
        if placements.is_empty() {
            // Nothing new. The quads stay: an image already on the screen is
            // still on the screen until new output replaces it, and clearing it
            // here would make every image blink once per frame.
            return said;
        }
        // A new placement **replaces** what was there. The store is emptied first
        // so a server that sends one image a second does not fill `max_concurrent`
        // with copies of the same picture. (An image is anchored to its text and
        // stays until it scrolls away or the screen is erased, so the old ones are kept.)
        self.image_placeholders.clear();
        let (cell, grid) = self.cell_and_grid();
        let limits = self.image_limits();
        let mut first_reason: Option<String> = None;
        // The **CPU path** has no image store: the images cannot be
        // uploaded, and the CPU path draws no textures at all.
        //
        // The question is asked **before** the window is borrowed mutably,
        // because the sentence below writes to `self` and a borrow of the
        // window is a borrow of all of it.
        if self.window.as_ref().is_some_and(|w| !w.has_image_store()) {
            self.image_quads.clear();
            self.image_anchors.clear();
            self.image_placeholders.clear();
            self.note = tr!("status.cpu-no-inline-images");
            return true;
        }
        let Some(window) = self.window.as_mut() else {
            // No window: no device, no textures. The placements are already
            // taken, so dropping them here is the honest outcome — and the status
            // strip says so rather than the window appearing empty for ever.
            self.note = tr!("status.image-dropped");
            return true;
        };
        let store = window.images_mut();
        for p in &placements {
            match crate::images::TermImage::decide(p, &self.image_config, remote) {
                crate::images::Outcome::Ignore | crate::images::Outcome::Reply => {}
                crate::images::Outcome::Refuse {
                    col,
                    row,
                    placeholder,
                    reason,
                } => {
                    self.image_placeholders.push((col, row, placeholder));
                    if first_reason.is_none() {
                        first_reason = Some(reason);
                    }
                }
                crate::images::Outcome::Draw {
                    col, row, payload, ..
                } => {
                    let Some(bytes) = payload else { continue };
                    let decoded = match emuterra_termgpu::image::decode(&bytes, &limits) {
                        Ok(d) => d,
                        Err(e) => {
                            self.image_placeholders.push((
                                col,
                                row,
                                self.image_config.placeholder.clone(),
                            ));
                            if first_reason.is_none() {
                                first_reason = Some(e.reason());
                            }
                            continue;
                        }
                    };
                    let geometry = crate::images::TermImage::geometry(
                        p,
                        &self.image_config,
                        (decoded.width, decoded.height),
                        cell,
                        grid.0,
                    );
                    let (c, r, cols, rows) =
                        (geometry.col, geometry.row, geometry.cols, geometry.rows);
                    match store.put(&decoded) {
                        Ok(id) => {
                            let line = p.line.unwrap_or(u64::from(r));
                            self.image_anchors.push(ImageAnchor {
                                pane: anchor_pane,
                                epoch: anchor_epoch,
                                line,
                                col: c,
                                cols,
                                rows,
                                id,
                                uv: geometry.uv,
                                dx: geometry.dx,
                                dy: geometry.dy,
                            });
                            if self.image_anchors.len() > MAX_ANCHORED_IMAGES {
                                self.image_anchors.remove(0);
                            }
                        }
                        Err(e) => {
                            self.image_placeholders.push((
                                c,
                                r,
                                self.image_config.placeholder.clone(),
                            ));
                            if first_reason.is_none() {
                                first_reason = Some(e.reason());
                            }
                        }
                    }
                }
            }
        }
        self.refresh_image_quads();
        if let Some(reason) = first_reason {
            // "The image is not rendered, the placeholder is shown and the reason
            // is reported". It is `note`, which the strip shows in place of the
            // path — so a refusal is visible for as long as the next frame has
            // it.
            self.note = reason;
        }
        // A placement arrived: the frame has an image (or its placeholder) to show.
        true
    }

    /// Rebuilds `image_quads` from the anchored images.
    ///
    /// Run every frame, because where an image is on the screen depends on how far the text
    /// has scrolled and on the viewport. An anchor whose pane is gone, or whose terminal has
    /// erased its screen since (`image_epoch`), is dropped for good. **Nothing is drawn while
    /// a page covers the terminal, in tiles, or on Home**: the images are the terminal's, and
    /// a page is above the terminal (the Settings category list used to be covered by one).
    /// Returns whether the quads changed.
    pub(super) fn refresh_image_quads(&mut self) -> bool {
        let before = std::mem::take(&mut self.image_quads);
        let panes = &self.panes;
        self.image_anchors.retain(|a| {
            panes
                .iter()
                .find(|p| p.id == a.pane)
                .is_some_and(|p| p.session.terminal().grid().image_epoch() == a.epoch)
        });
        let shown =
            !self.in_tiles() && self.active_session_tab().is_some() && self.page_behind().is_none();
        let mut quads = Vec::new();
        if shown {
            if let Some(pane) = self.active_pane() {
                let g = pane.session.terminal().grid();
                let top = g.scrolled_total() as i64 - g.viewport_top() as i64;
                let rows = f32::from(g.rows());
                for a in self.image_anchors.iter().filter(|a| a.pane == pane.id) {
                    let row = (a.line as i64 - top) as f32;
                    let mut q = emuterra_termgpu::pipeline::ImageQuad::new(
                        f32::from(a.col) + a.dx,
                        row + a.dy,
                        a.cols,
                        a.rows,
                        a.id,
                    );
                    q.uv = a.uv;
                    if let Some(q) = q.clipped_to_rows(rows) {
                        quads.push(q);
                    }
                }
            }
        }
        self.image_quads = quads;
        before != self.image_quads
    }

    /// Anchors an image to the active pane's `(col, line)` the way `drain_images` does after
    /// a decode, without a GPU; for the tests.
    #[doc(hidden)]
    pub fn anchor_image_for_test(
        &mut self,
        id: emuterra_termgpu::image::ImageId,
        col: u16,
        line: u64,
        cols: f32,
        rows: f32,
    ) {
        let Some(pane) = self.active_pane() else {
            return;
        };
        let anchor = ImageAnchor {
            pane: pane.id,
            epoch: pane.session.terminal().grid().image_epoch(),
            line,
            col,
            cols,
            rows,
            id,
            uv: [0.0, 0.0, 1.0, 1.0],
            dx: 0.0,
            dy: 0.0,
        };
        self.image_anchors.push(anchor);
    }

    /// The images the window would draw right now, as anchored cells; for the tests.
    #[doc(hidden)]
    pub fn image_quads_for_test(&mut self) -> Vec<emuterra_termgpu::pipeline::ImageQuad> {
        self.refresh_image_quads();
        self.image_quads.clone()
    }

    /// What the status strip says after `Enter` on a focused image.
    ///
    /// That is honest: it is exactly what the code does today, and it is deleted
    /// the day the menu is drawn.
    ///
    /// The sentence is the **catalogue's** (`image-menu.note`): the frame around
    /// the four names is a sentence of its own, and an English frame around
    /// Serbian names is a sentence in two languages.
    pub fn image_actions_note(&self) -> String {
        let items = crate::image_actions::menu_items(&self.image_config);
        crate::image_actions::note(items)
    }

    /// The images on the grid right now, as [`crate::image_actions::Placed`]s.
    ///
    /// The pixel size comes from `ImageStore::source_size` and **not** from the
    /// quad: a quad is in cells and a Zoom changes it, so reading the size from
    /// there would make "Copy PNG" and "Zoom" depend on how the image happens to
    /// be drawn. `unwrap_or((1, 1))` rather than `unwrap()` because a released
    /// image is a real state (the store is emptied when new output arrives) and a
    /// panicking accessor for it would be a fault in the window.
    pub fn placed_images(&self) -> Vec<crate::image_actions::Placed> {
        self.image_quads
            .iter()
            .map(|q| crate::image_actions::Placed {
                id: q.id,
                col: q.col,
                row: q.row,
                cols: q.cols,
                rows: q.rows,
                px: self
                    .window
                    .as_ref()
                    .and_then(|w| w.renderer_opt())
                    .and_then(|r| r.images().source_size(q.id))
                    .unwrap_or((1, 1)),
            })
            .collect()
    }
}
impl TerminalApp {
    /// Hit-tests a click against the images and focuses what it finds.
    ///
    /// A click that misses every image **clears** the focus, so `Enter`
    /// afterwards is a shell key again rather than an action for an image the user
    /// has moved away from.
    pub fn click_image_at(&mut self, x: f32, y: f32) -> bool {
        let hit = crate::image_actions::image_at(
            &self.placed_images(),
            self.grid_origin(),
            (
                self.metrics.cell_width.max(1.0),
                self.metrics.cell_height.max(1.0),
            ),
            x,
            y,
        );
        self.focused_image = hit;
        hit.is_some()
    }

    /// Places an image quad, for a test that needs one on the grid.
    ///
    /// **`#[doc(hidden)]` and not `pub`**, because the production path is
    /// [`TerminalApp::drain_images`] and a test that can reach a field a caller
    /// can also reach is a test that stops testing the production path. It writes
    /// the same `image_quads` the drain writes, so the focus rule under test is
    /// the real one.
    #[doc(hidden)]
    pub fn place_image_for_test(
        &mut self,
        id: emuterra_termgpu::image::ImageId,
        col: f32,
        row: f32,
        cols: f32,
        rows: f32,
        _px: (u32, u32),
    ) {
        self.image_quads
            .push(emuterra_termgpu::pipeline::ImageQuad::new(
                col, row, cols, rows, id,
            ));
    }

    /// Sets `images.actions`, for the `= "none"` test.
    #[doc(hidden)]
    pub fn set_image_actions_for_test(&mut self, on: bool) {
        self.image_config.actions = on;
    }

    /// The image limits, from the window's settings, read where they are needed rather
    /// than stored twice — so a write is in force for the next image.
    pub(super) fn image_limits(&self) -> emuterra_termgpu::image::ImageLimits {
        emuterra_termgpu::image::ImageLimits::from_settings(&self.settings)
    }
}
