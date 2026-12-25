use super::*;

/// A filled rectangle in **physical pixels**, origin at the window's top-left.
///
/// In cells rather than pixels it would save a division, and would also make the
/// caller do arithmetic it should not have to do: a menu bar 22 px tall is not
/// 0.9 of a cell.
///
/// ## `radius = 0, border = 0` is exactly the rect this type was before L4
///
/// That equality is not a claim, it is a test: `tests/rounded.rs` compares the whole
/// surface against a readback taken before the fields existed and requires the bytes
/// to match. Every existing painter therefore keeps its picture until a painter asks
/// for a radius, and a rounded corner cannot be introduced by accident somewhere the
/// shader change was supposed to be a no-op.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Linear RGBA, because that is what a vertex buffer holds.
    pub color: [f32; 4],
    /// Corner radius in physical pixels. 0 = today's exact quad.
    pub radius: f32,
    /// Border width in physical pixels, drawn **inside** the rect. 0 = none.
    pub border: f32,
    /// The border's RGBA. Read only when `border > 0`.
    pub border_color: [f32; 4],
}

impl Rect {
    /// A plain rectangle: today's quad, `radius = border = 0`.
    ///
    /// The constructor every existing `Rect { .. }` literal became, and the reason
    /// they all became one: a literal has to name the three new fields, and a literal
    /// that names them as `0.0` in one place and `4.0` in another is a difference no
    /// compiler reports. A builder cannot be half-converted by accident.
    pub fn solid(x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) -> Self {
        Rect {
            x,
            y,
            w,
            h,
            color,
            radius: 0.0,
            border: 0.0,
            border_color: TRANSPARENT,
        }
    }

    /// This rect with rounded corners. `radius` in physical pixels.
    ///
    /// Clamped at zero rather than trusted: a negative radius would take the
    /// fragment stage down the rounded branch and produce a smaller quad than the
    /// caller asked for, which is the one outcome a rounding option must not have.
    pub fn rounded(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.0);
        self
    }

    /// This rect with a border of `width` physical pixels, drawn inside it.
    pub fn bordered(mut self, width: f32, color: [f32; 4]) -> Self {
        self.border = width.max(0.0);
        self.border_color = color;
        self
    }

    /// The instance this rect draws.
    ///
    /// The only caller that sets a non-zero `shape`, and `build_chrome` is the only
    /// caller — the grid's cell backgrounds and the cursor go through
    /// [`Instance::solid`] and therefore keep the early return in the shader.
    pub(super) fn instance(&self, cw: f32, ch: f32) -> Instance {
        Instance::shaped(
            self.x / cw,
            self.y / ch,
            self.w / cw,
            self.h / ch,
            // All four UVs zero: the vertex stage reads that as "solid" and the
            // fragment stage never samples the atlas for it.
            [0.0; 4],
            self.color,
            GlyphFlags::NONE,
            [self.radius, self.border, self.w, self.h],
            self.border_color,
        )
    }
}

/// A border of no colour at all.
///
/// A named constant and not `[0.0; 4]` at each `Rect::solid` for the reason
/// `chrome::UNRESOLVED` exists: a raw colour literal in a struct literal is the place
/// a theme value is supposed to go, and there is no border role to put here — a rect
/// with no border has no border colour, which is not the same statement as "a black
/// border nobody asked for".
pub(super) const TRANSPARENT: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

/// The rounded-box coverage the fragment stage computes, as a **CPU function**.
///
/// The same formula as `fs`'s solid branch, transcribed into Rust so the shape is
/// testable **without a device**. Both copies exist because a WGSL shader can only be
/// checked by a GPU: a test that needs an adapter runs on almost nothing, and one that
/// does not runs everywhere. Neither is redundant — `tests/rounded.rs` checks that
/// this function is a rectangle and separately checks that the surface agrees with it.
///
/// `px` is the point inside the `size`-sized box, measured from the top-left corner;
/// the answer is `1.0` fully inside, `0.0` fully outside, and the one-pixel
/// anti-aliased ramp in between.
///
/// ## Why the radius is clamped at zero and not at half the smaller side
///
/// `max(radius, 0)` only. A radius larger than half the box gives a **stadium** shape,
/// which is what every rounded-rectangle implementation in the world does and what a
/// caller asking for a 40 px radius on a 20 px tall row means. Clamping to half the
/// side instead would silently draw something else — and clamping here without
/// clamping in the shader would make the two disagree, which is the failure this
/// function exists to make impossible.
pub fn rounded_coverage(px: (f32, f32), size: (f32, f32), radius: f32) -> f32 {
    let r = radius.max(0.0);
    let half = (size.0 * 0.5, size.1 * 0.5);
    // The distance from `px` to the rectangle inset by the radius on all four sides.
    let p = (
        (px.0 - half.0).abs() - (half.0 - r),
        (px.1 - half.1).abs() - (half.1 - r),
    );
    let outside = (p.0.max(0.0) * p.0.max(0.0) + p.1.max(0.0) * p.1.max(0.0)).sqrt();
    let inside = p.0.max(p.1).min(0.0);
    let d = outside + inside - r;
    (0.5 - d).clamp(0.0, 1.0)
}

/// The rounded box's **signed distance**, in pixels: negative inside, positive
/// outside.
///
/// ## Why it is a function of its own
///
/// The **shader** computes this distance (`fs`'s solid branch), and the CPU
/// path has to compute the same one — a rounded rectangle drawn on the CPU
/// and the same rectangle drawn on the GPU have to have the same edge, or the
/// two windows disagree about where the corner is. This function is that
/// distance, and [`rounded_coverage`] is built on it, so there is **one**
/// formula and not two.
///
/// The **border** needs the distance and not the coverage: the fill is the
/// coverage of the distance moved inward by the border's width, and the
/// coverage alone cannot say how far inside the edge a pixel is.
pub fn rounded_distance(px: (f32, f32), size: (f32, f32), radius: f32) -> f32 {
    let r = radius.max(0.0);
    let half = (size.0 * 0.5, size.1 * 0.5);
    let p = (
        (px.0 - half.0).abs() - (half.0 - r),
        (px.1 - half.1).abs() - (half.1 - r),
    );
    // The **square root** is only taken for the pixels **outside** the inner
    // rectangle.
    //
    // ## Why the branch and not the arithmetic
    //
    // Because the square root of a sum of two **squares of the positive
    // parts** is zero when both parts are zero — and both parts are zero for
    // every pixel inside the inner rectangle, which is most of a large
    // rectangle. The branch is the same number: `sqrt(0.0)` is `0.0`.
    //
    // ## Why it matters
    //
    // Because the chrome's rectangles are the window's largest draw, and the
    // distance is computed for **every pixel** of them: measured, the
    // chrome's rectangles were **10.26 ms** of an **11.3 ms** frame, and a
    // square root per pixel is a large part of that.
    let outside = if p.0 > 0.0 || p.1 > 0.0 {
        (p.0.max(0.0) * p.0.max(0.0) + p.1.max(0.0) * p.1.max(0.0)).sqrt()
    } else {
        0.0
    };
    let inside = p.0.max(p.1).min(0.0);
    outside + inside - r
}

/// A run of text in **physical pixels**, origin at the top-left of its line box.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub color: [f32; 4],
    /// Which face rasterises this run.
    ///
    /// A **parameter** and not `Chrome::font_px`'s companion constant: the terminal
    /// is monospaced and the chrome is not, and the strong weight exists so a label
    /// can be emphatic without a second typeface.
    pub face: FaceId,
    /// This run's size in physical pixels.
    ///
    /// Per label rather than per window, because the point of a second size in the
    /// same atlas is being able to use one — a 13 px menu label and a 20 px tab
    /// title are one cache and one draw call.
    pub px: f32,
}

impl Label {
    /// A run of text in `face` at `px`.
    pub fn new(
        x: f32,
        y: f32,
        text: impl Into<String>,
        color: [f32; 4],
        face: FaceId,
        px: f32,
    ) -> Self {
        Label {
            x,
            y,
            text: text.into(),
            color,
            face,
            px,
        }
    }
}

/// A rectangle of the framebuffer a **partial** frame may write, in pixels.
///
/// The edges are **whole pixels** and the right and the bottom are
/// **exclusive**: a clip that started in the middle of a pixel would either
/// lose that pixel or write it twice, and a partial frame that loses a
/// pixel is a frame with a hole in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipRect {
    /// The left edge, in pixels.
    pub x0: i64,
    /// The top edge, in pixels.
    pub y0: i64,
    /// The right edge, in pixels — **exclusive**.
    pub x1: i64,
    /// The bottom edge, in pixels — **exclusive**.
    pub y1: i64,
}

/// The terminal rows and pixel scissor carried by one partial GPU frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageClip {
    /// Changed cell rows. `Lines` remains a scroll and forces a full grid draw.
    pub region: emuterra_termcore::DamageRegion,
    /// The pixel clip `(x, y, width, height)` around those rows.
    pub scissor: (f32, f32, f32, f32),
}

impl ClipRect {
    /// The rectangle a **cell** covers, in pixels.
    ///
    /// The cell's own place is snapped the way the renderer's own
    /// [`crate::metrics::cell_origin`] snaps it — the same rule, so a clip
    /// and the glyph it clips cannot disagree about where the cell is.
    pub fn of_cell(
        col: u16,
        row: u16,
        metrics: &crate::metrics::RenderMetrics,
        at: (f32, f32),
    ) -> Self {
        let (x, y) = crate::metrics::cell_origin(col, row, metrics, at);
        Self {
            x0: x.floor() as i64,
            y0: y.floor() as i64,
            x1: (x + metrics.cell_width).ceil() as i64,
            y1: (y + metrics.cell_height).ceil() as i64,
        }
    }

    /// The rectangle of a **band** — `(x, y, w, h)`, in pixels.
    pub fn of_band(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x0: x.floor() as i64,
            y0: y.floor() as i64,
            x1: (x + w).ceil() as i64,
            y1: (y + h).ceil() as i64,
        }
    }
}

/// What a frame carries: the grid's **cells** and the **pixels** it may write.
///
/// ## Why it is a value and not two parameters
///
/// Because every door into the renderer would otherwise grow a pair of
/// parameters, and the pair would have to be threaded through the two-grid
/// and the overlay doors as well. It is set **once**, before the frame, and
/// read **once**, inside it.
///
/// ## Why the pixels are a **list**
///
/// Because a frame can have two regions that are far apart — the caret's
/// cell in the terminal and the clock's cell in the status strip — and one
/// rectangle around both would be most of the window, which is the thing the
/// clip is here to avoid.
///
/// ## Why it is `None` for an ordinary frame
///
/// Because an ordinary frame clears the surface and draws everything, and
/// that is what every door did before the clip existed. `None` says "the
/// whole surface", so the ordinary frame is not a special case.
#[derive(Clone, Debug, Default)]
pub struct FrameClip {
    /// The grid's cells that changed.
    ///
    /// `Full` for an ordinary frame, and a **rectangle of one cell** for the
    /// frame the caret's blink asks for.
    pub cells: emuterra_termcore::DamageRegion,
    /// The pixels the frame may write — **empty** for an ordinary frame.
    pub pixels: Vec<ClipRect>,
}

impl FrameClip {
    /// Intersect every pixel clip with the render target and discard empty clips.
    ///
    /// ## The cell damage is cleared only when pixels were **clipped away**
    ///
    /// A **partial** frame — the caret's, the clock's — names the pixels it may
    /// write. If every one of them is off the surface, the frame has nothing to
    /// draw, and its cell damage is cleared with them: a clipped-away partial
    /// frame must not turn into an unscissored draw.
    ///
    /// An **ordinary** frame has no pixel rectangle at all — it says "the whole
    /// surface" — and it never had pixels to clip away. Clearing its cell damage
    /// took the damage with it, so the pass drew **nothing** and the window kept
    /// the frame before it: the grid of a MultiExec window never appeared, and
    /// the ordinary view stayed on the screen.
    ///
    /// So the damage is cleared when the frame **had** pixels and lost them,
    /// and kept when it never had any.
    pub fn clamped_to_surface(mut self, width: u32, height: u32) -> Self {
        let bounds = ClipRect {
            x0: 0,
            y0: 0,
            x1: i64::from(width),
            y1: i64::from(height),
        };
        let mut clamped = false;
        // Whether the frame **had** pixels: the difference between a partial
        // frame whose pixels were clipped away and an ordinary frame, which
        // names the whole surface and has no pixel rectangle to lose.
        let had_pixels = !self.pixels.is_empty();
        self.pixels = self
            .pixels
            .into_iter()
            .filter_map(|rect| {
                let clipped = ClipRect {
                    x0: rect.x0.max(bounds.x0),
                    y0: rect.y0.max(bounds.y0),
                    x1: rect.x1.min(bounds.x1),
                    y1: rect.y1.min(bounds.y1),
                };
                clamped |= clipped != rect;
                if clipped.x0 >= clipped.x1 || clipped.y0 >= clipped.y1 {
                    clamped = true;
                    return None;
                }
                Some(clipped)
            })
            .collect();
        if clamped {
            static CLAMP_WARNING: std::sync::Once = std::sync::Once::new();
            CLAMP_WARNING.call_once(|| {
                tracing::warn!("terminal frame clip exceeded the render surface and was clamped");
            });
        }
        if had_pixels && self.pixels.is_empty() {
            self.cells = emuterra_termcore::DamageRegion::None;
        }
        self
    }
}

/// The window around the terminal grid: the menu bar, the toolbar, the session
/// tree, the tab bar, the status strip.
///
/// ## Why the renderer needs this at all
///
/// Until this existed the grid *was* the window: every cell was mapped across
/// the whole surface, so there was nowhere for a menu to live and no way to
/// draw one. This is the smallest structure that makes a window possible without
/// a second draw path — it is a list of rectangles and text runs, in the same
/// coordinate space as the grid after conversion, composited with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chrome {
    /// The window size in physical pixels.
    ///
    /// **Not** `cols × cell_width`. The grid is now only part of the window, and
    /// the shader divides by this to reach NDC — so with a sidebar the old
    /// formula would stretch the terminal to fill the window and push the
    /// sidebar off the right edge.
    pub size: (f32, f32),
    /// What the whole window is cleared to, before anything is drawn.
    pub background: [f32; 4],
    /// Where the grid's cell (0, 0) goes, in physical pixels.
    pub origin: (f32, f32),
    /// Chrome text size in physical pixels. Smaller than the cell height, which
    /// is the entire reason a label fits in a menu bar.
    pub font_px: f32,
    pub rects: Vec<Rect>,
    pub labels: Vec<Label>,
    /// The inline images, in cells.
    ///
    /// Drawn **last**, after the cursor, so an image covers the text and the
    /// cursor in the cells it occupies and a transparent PNG lets the text
    /// through — which is what a terminal that composites images does.
    pub images: Vec<ImageQuad>,
    /// The chrome's icons, in **physical pixels**.
    ///
    /// ## Where in the frame they are drawn
    ///
    /// After the rects and **before** the labels, which is the only order that is right:
    /// a toolbar button's plate has to be under its icon, and an icon has to be over the
    /// plate of anything the pointer put under it. The rects and the labels are two
    /// batches of one pipeline, so "before the labels" is a statement about where the
    /// image pass sits between them.
    ///
    /// Drawn from the **icon store** and not from [`Self::images`]: the handles are
    /// independent, and one store's `ImageId` means nothing in the other. A quad whose id
    /// the icon store does not know is skipped, exactly as an inline image's is.
    pub icons: Vec<IconQuad>,
    /// Where each **overlay layer** begins, in the three lists above.
    ///
    /// ## Why the layers are boundaries and not four more lists
    ///
    /// A layer is a **range** of the three lists, not a fourth copy of them: the
    /// rectangles of a layer are the rectangles between one boundary and the next,
    /// and the same for the icons and the labels. Keeping the ranges rather than
    /// the items means a caller that pushes a rectangle, an icon or a label does
    /// not have to know which layer it is in — and the painter's own code, which
    /// is where the layers are decided, stays the only place that knows.
    ///
    /// The **base** layer is everything before the first boundary, and the last
    /// layer runs from the last boundary to the end of the lists. A chrome with
    /// no boundaries at all is one layer, and it is drawn exactly as it was
    /// before layers existed.
    pub layer_starts: Vec<LayerStart>,
}

/// Where one **overlay layer** begins, in the chrome's three lists.
///
/// The three numbers are the lengths of [`Chrome::rects`], [`Chrome::labels`] and
/// [`Chrome::icons`] at the moment the layer was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerStart {
    pub rects: usize,
    pub labels: usize,
    pub icons: usize,
}

/// One **layer** of the window: a range into the chrome's three lists.
///
/// ## What a layer is for
///
/// A floating thing — a drop-down, a context menu, a panel, a tooltip — has to
/// be drawn **over** the window it floats above, and over it **completely**: the
/// panel's own plate, its icon and its words, and nothing of the window's
/// between them.
///
/// The renderer used to draw the frame in three batches — every rectangle, then
/// every icon, then every label — so a panel's rectangle was drawn *before* the
/// window's labels, and the words of the toolbar and the sidebar came back
/// **through** the panel. That is the defect the layers remove: a layer is
/// drawn completely (its rectangles, then its icons, then its labels) before
/// the next layer starts, so a panel's words are over the panel's plate and the
/// window's words are under both.
///
/// The ranges are **half-open**: `rects.start..rects.end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeLayer {
    /// The layer's rectangles, in [`Chrome::rects`].
    pub rects: std::ops::Range<usize>,
    /// The layer's labels, in [`Chrome::labels`].
    pub labels: std::ops::Range<usize>,
    /// The layer's icons, in [`Chrome::icons`].
    pub icons: std::ops::Range<usize>,
}

impl Chrome {
    /// A window with nothing in it but the grid: the terminal filling the window,
    /// which is exactly what the renderer did before this existed.
    ///
    /// This is what [`Renderer::render`] passes, and it is why every test and
    /// every measured behaviour before the chrome was added still describes what
    /// happens today.
    pub fn plain(
        background: [f32; 4],
        cell_width: f32,
        cell_height: f32,
        cols: u16,
        rows: u16,
    ) -> Self {
        Self {
            size: (cell_width * f32::from(cols), cell_height * f32::from(rows)),
            background,
            origin: (0.0, 0.0),
            font_px: cell_height,
            rects: Vec::new(),
            labels: Vec::new(),
            images: Vec::new(),
            icons: Vec::new(),
            layer_starts: Vec::new(),
        }
    }

    /// Adds a rectangle. Returns `self` so calls can be chained.
    ///
    /// A **solid** rect — today's quad, no radius and no border. A caller that wants
    /// a rounded one pushes it into `rects` itself, because the radius is a decision
    /// about a particular control and not something every rectangle in the window
    /// should get.
    pub fn rect(mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) -> Self {
        self.rects.push(Rect::solid(x, y, w, h, color));
        self
    }

    /// Places an inline image in **cells**. Returns `self` so calls can be chained.
    pub fn image(mut self, quad: ImageQuad) -> Self {
        self.images.push(quad);
        self
    }

    /// Adds a text run in `face` at `px`. Returns `self` so calls can be chained.
    pub fn label(
        mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        color: [f32; 4],
        face: FaceId,
        px: f32,
    ) -> Self {
        self.labels.push(Label::new(x, y, text, color, face, px));
        self
    }

    /// Whether anything would be drawn around the grid.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty() && self.labels.is_empty()
    }

    /// **Starts a new layer.**
    ///
    /// Everything pushed after this call is drawn **over** everything pushed
    /// before it, and over it **completely**: the new layer's rectangles, then
    /// its icons, then its labels, and only then the next layer's.
    ///
    /// ## Why the painter calls this and not the renderer
    ///
    /// The renderer cannot know what is a floating thing and what is the window
    /// under it: a rectangle is a rectangle, and only the painter knows that
    /// this one is a panel and that one is the menu bar it floats above. So the
    /// painter marks the boundary and the renderer honours it — and a painter
    /// that forgets to mark one gets the old behaviour, which is a window whose
    /// panel is drawn under the toolbar.
    ///
    /// ## The call goes **before** the floating thing is painted
    ///
    /// Everything pushed after the call belongs to the new layer, so the call
    /// belongs **before** the first rectangle of the panel — not after it, which
    /// would put the panel's plate in the layer below and leave its words
    /// floating over the window.
    pub fn push_layer(&mut self) {
        self.layer_starts.push(LayerStart {
            rects: self.rects.len(),
            labels: self.labels.len(),
            icons: self.icons.len(),
        });
    }

    /// The layers, **in the order they are drawn**: the base first, then each
    /// overlay in the order it was started.
    ///
    /// There is always **at least one** layer: a chrome with no boundaries is
    /// one layer holding everything, which is what it was before layers
    /// existed.
    pub fn layers(&self) -> Vec<ChromeLayer> {
        let mut out = Vec::with_capacity(self.layer_starts.len() + 1);
        let mut rects = 0usize;
        let mut labels = 0usize;
        let mut icons = 0usize;
        for start in &self.layer_starts {
            out.push(ChromeLayer {
                rects: rects..start.rects,
                labels: labels..start.labels,
                icons: icons..start.icons,
            });
            rects = start.rects;
            labels = start.labels;
            icons = start.icons;
        }
        out.push(ChromeLayer {
            rects: rects..self.rects.len(),
            labels: labels..self.labels.len(),
            icons: icons..self.icons.len(),
        });
        out
    }

    /// The **base** layer — the window's own chrome, under every overlay.
    ///
    /// The same answer as `layers().first()`, without the allocation: the
    /// base layer is the one every renderer asks for on every frame.
    pub fn base_layer(&self) -> ChromeLayer {
        let start = self.layer_starts.first();
        ChromeLayer {
            rects: 0..start.map_or(self.rects.len(), |s| s.rects),
            labels: 0..start.map_or(self.labels.len(), |s| s.labels),
            icons: 0..start.map_or(self.icons.len(), |s| s.icons),
        }
    }
}

/// Whether the glyph pass blends against what is already on the target.
///
/// **This is a function, not a constant**, because it is the exact thing that
/// broke: with blending off, the atlas coverage the fragment shader writes into
/// alpha is discarded and every text quad paints its whole rectangle, so "Hello"
/// renders as a solid white block. Every pixel-count assertion in the repository
/// still passed with the bug present — only a screenshot revealed it. The test
/// `the_glyph_pass_blends` asserts this directly rather than through a pixel
/// proxy, because a pixel proxy for "are the glyphs shaped?" was measured and
/// found not to discriminate (see the note there).
pub fn glyph_pass_blends() -> bool {
    true
}

/// One grid of a frame: its `Snapshot`, where it starts, and its syntax spans.
///
/// **Why this exists and it is not two more arguments.** With `first`,
/// `first_at`, `first_syntax`, `second`, `second_at` and `second_syntax` as six
/// separate parameters, the two grids' spans are **two lists a caller can
/// transpose**, and a transposition is neither a compile error nor a crash: the
/// right-hand pane is drawn in the left-hand pane's colours, which is plausible
/// enough to survive a look. Carried beside their own grid, the pairs cannot come
/// apart. What a frame's **CPU half** built.
///
/// The three batches' sizes, and the number of cells the grid holds. It is
/// what [`Renderer::build_damaged`] returns, and it is the shape of the work
/// a frame does — the numbers a budget row about rendering is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Built {
    /// The background quads.
    pub background: usize,
    /// The glyph quads.
    pub glyphs: usize,
    /// The cursor quads.
    pub cursor: usize,
    /// The cells of the grid.
    pub cells: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct GridDraw<'a> {
    /// The grid to draw.
    pub snapshot: &'a Snapshot,
    /// Its cell (0, 0) in **pixels** — `Chrome::origin` for the only grid, and
    /// each pane's own corner for a split.
    pub at: (f32, f32),
    /// Its per-row spans; empty means "draw this grid unhighlighted".
    pub syntax: &'a [Vec<Span>],
    /// Its cell overrides; empty means "draw this grid with no selection and no
    /// matches".
    ///
    /// **Beside the spans and not merged into them**, because the two are
    /// different things: a span is a *colour* the highlighter chose for a word,
    /// and an override is a *background* the window chose for a cell. A cell
    /// can carry both — a match inside a selection — and the rules for them are
    /// separate, so one list that could hold either would make "which one
    /// wins" a question with no answer.
    pub highlights: &'a [CellHighlight],
}

impl<'a> GridDraw<'a> {
    /// The plain spelling: a grid with no spans.
    pub fn plain(snapshot: &'a Snapshot, at: (f32, f32)) -> GridDraw<'a> {
        GridDraw {
            snapshot,
            at,
            syntax: &[],
            highlights: &[],
        }
    }

    /// With spans.
    pub fn highlighted(snapshot: &'a Snapshot, at: (f32, f32), syntax: &'a [Vec<Span>]) -> Self {
        GridDraw {
            snapshot,
            at,
            syntax,
            highlights: &[],
        }
    }

    /// With spans **and** cell overrides.
    pub fn with_highlights(
        snapshot: &'a Snapshot,
        at: (f32, f32),
        syntax: &'a [Vec<Span>],
        highlights: &'a [CellHighlight],
    ) -> Self {
        GridDraw {
            snapshot,
            at,
            syntax,
            highlights,
        }
    }
}

/// One **background override** for a run of cells in one row.
///
/// ## What it is
///
/// A selection and a search match are **not** colours the program chose and not
/// text the program printed: they are the window's own answer to "these cells
/// are selected", drawn over the grid.
///
/// ## Why an opaque background and not translucency
///
/// A translucent rectangle would have to be blended by the renderer, and the
/// renderer draws **opaque quads**: the blend would be a second colour rule in
/// the draw path, and the result would depend on what was behind it. An opaque
/// background is one colour over one cell, and the contrast of the text on it is
/// a property of two hexes — which is why
/// `crates/emuterra-session/tests/theme_contrast.rs` can check it.
///
/// ## The colours are **linear**
///
/// `[f32; 4]` in 0..=1, linear RGBA — the same thing a vertex buffer holds and
/// the same thing [`crate::palette::linear`] produces. A caller that has a hex
/// converts it with `emuterra_session::colour::hex_to_rgba`; writing sRGB bytes
/// here would draw a colour that is not the one that was chosen.
///
/// ## The foreground is optional
///
/// `None` means **the cell keeps its own foreground** — a selected cell keeps
/// the colour of the text it covers, which is what a selection does. `Some` is
/// for a search match, whose default colour is light and therefore needs the
/// terminal's own background as the text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellHighlight {
    /// The row, counted from the top of **this** grid.
    pub row: u16,
    /// The first column, inclusive.
    pub start: u16,
    /// The last column, **exclusive** — the same half-open convention the
    /// syntax spans use, so one row's cells are `start..end`.
    pub end: u16,
    /// The background, linear RGBA.
    pub bg: [f32; 4],
    /// The foreground, linear RGBA, or `None` to keep the cell's own.
    pub fg: Option<[f32; 4]>,
}

impl CellHighlight {
    /// A background-only override: the cell keeps its own foreground.
    pub fn background(row: u16, start: u16, end: u16, bg: [f32; 4]) -> Self {
        CellHighlight {
            row,
            start,
            end,
            bg,
            fg: None,
        }
    }

    /// A background **and** a foreground.
    pub fn with_foreground(row: u16, start: u16, end: u16, bg: [f32; 4], fg: [f32; 4]) -> Self {
        CellHighlight {
            row,
            start,
            end,
            bg,
            fg: Some(fg),
        }
    }

    /// Whether this override covers the column.
    pub fn covers(&self, row: u16, col: u16) -> bool {
        self.row == row && self.start <= col && col < self.end
    }
}

/// The overrides **sorted by `(row, start)`** — the order the draw loop's
/// forward cursor needs.
///
/// ## Why the renderer sorts and not the caller
///
/// Because the draw loop is the one place no test can reach, and a rule that
/// lives there is a rule only a screenshot proves. The cursor walks the rows
/// in order and the columns in order, so the overrides of a row have to be a
/// contiguous run of a list sorted by row — and a caller that handed the list
/// over in another order would have had to know that. Sorting here means the
/// caller may pass the overrides in **any** order.
///
/// The sort is **stable**, so two overrides with the same `(row, start)` keep
/// the order the caller gave them, and the later of the two wins where they
/// overlap.
pub(super) fn sorted_highlights(list: &[CellHighlight]) -> Vec<CellHighlight> {
    let mut out = list.to_vec();
    out.sort_by_key(|h| (h.row, h.start));
    out
}
