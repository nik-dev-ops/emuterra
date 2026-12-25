use super::*;

pub(super) const SHADER: &str = r#"
struct Globals {
    cell_width: f32,
    cell_height: f32,
    atlas_dim: f32,
    cols: f32,
    rows: f32,
    view_w: f32,
    view_h: f32,
    // How far a cell's top leans right for italic, in cells. 0 disables it.
    //
    // A **uniform**, not a per-instance number: it is a setting, every italic glyph in
    // the terminal slants by the same amount, and a per-instance copy would be sixteen
    // bytes per glyph for a value that never varies. The per-instance side carries
    // only the *flag* that says whether to slant at all.
    italic_slant: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) solid: f32,
    @location(3) local: vec2<f32>,
    // `flat` because both are the **same for every fragment of a quad** — the corner
    // radius and the border colour are properties of the instance, and interpolating
    // them across the quad would be a gradient between two identical values.
    @location(4) @interpolate(flat) shape: vec4<f32>,
    @location(5) @interpolate(flat) border_color: vec4<f32>,
};

// Two triangles over a unit quad: 0,1,2 and 2,1,3. Instance data arrives as
// five vec4 locations (wgpu 30 forbids a struct at the entry-point boundary).
@vertex
fn vs(
    @builtin(vertex_index) vi: u32,
    @location(0) pos_size: vec4<f32>,   // x, y, w, h in cells
    @location(1) uv_rect: vec4<f32>,    // u0, v0, u1, v1
    @location(2) color: vec4<f32>,      // linear RGBA
    @location(3) flags: vec4<f32>,      // bit 0 = italic slant
    @location(4) shape: vec4<f32>,      // radius px, border px, w px, h px
    @location(5) border_color: vec4<f32>,
) -> VOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    // The italic shear, about the cell's **middle** line.
    //
    // `c.y` is 0 at the top of the quad and 1 at the bottom, so `0.5 - c.y` runs from
    // +0.5 at the top to -0.5 at the bottom: the top leans right and the bottom leans
    // left by the same amount. Shearing about the top would slide the whole glyph
    // sideways instead of leaning it, and shearing about the baseline would make the
    // descenders of a `g` stick out further than its bowl.
    //
    // In **cells**, then scaled by the cell width in pixels, because a slant of "0.18
    // cells" is what the setting means and the shader only knows pixels.
    let slant = globals.italic_slant * select(0.0, 1.0, flags.x >= 1.0);
    let slant_cells = (0.5 - c.y) * slant;
    let px = (pos_size.x + c.x * pos_size.z) * globals.cell_width
        + slant_cells * globals.cell_width;
    let py = (pos_size.y + c.y * pos_size.w) * globals.cell_height;
    // The grid grows downwards, the framebuffer upwards: flip y once, here.
    //
    // Divided by the **window**, not by the grid. The two are the same while the
    // grid fills the window, which is why this was not obviously wrong before
    // the chrome existed; with a sidebar and a tab bar the grid is a fraction of
    // it, and dividing by the grid would stretch the terminal over everything
    // else.
    let ndc_x = px / globals.view_w * 2.0 - 1.0;
    let ndc_y = 1.0 - py / globals.view_h * 2.0;
    var out: VOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = mix(vec2<f32>(uv_rect.x, uv_rect.y), vec2<f32>(uv_rect.z, uv_rect.w), c);
    out.color = color;
    // A solid quad carries no atlas UVs at all: all four corners are zero.
    out.solid = select(0.0, 1.0, uv_rect.z == 0.0 && uv_rect.w == 0.0);
    // Where this fragment sits inside its own quad, in **physical pixels**, measured
    // from the top-left corner. The rounded-box distance below is a pixel distance, so
    // this is the one coordinate that must not be in cells: a 4 px radius expressed in
    // cells would be four cells wide on a 9 px grid and none at all on a 24 px one.
    out.local = c * shape.zw;
    out.shape = shape;
    out.border_color = border_color;
    return out;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    if (in.solid > 0.5) {
        // **The early return is the compatibility guarantee.** With no radius and no
        // border this is the quad every rect was before this branch existed, down to
        // the byte: no distance is computed, no colour is mixed, nothing is clamped.
        // `tests/rounded.rs::a_zero_radius_quad_writes_its_own_colour_byte_for_byte`
        // asserts exactly that, without a golden picture: every interior pixel of a
        // zero-radius quad reads back as the colour handed to the pipeline, and
        // `tests/rounded.rs::the_whole_picture_is_still_what_the_pre_rounded_code_drew`
        // compares the whole surface against a readback taken before this code
        // existed, to within one unit per channel. A formula that came out at 0.9 in
        // the alpha — `round(0.9 × 255) = 229` — fails both.
        if (in.shape.x <= 0.0 && in.shape.y <= 0.0) {
            return in.color;                          // today's quad, untouched
        }
        // The rounded-box signed distance, in pixels, negative inside.
        //
        // `p` is the distance from the point to the **inner** rectangle whose corners
        // are inset by the radius; `length(max(p, 0))` is the distance to that
        // rectangle and `min(max(p.x, p.y), 0)` is the distance to it for a point
        // inside it, which is what makes the two halves agree on the edge.
        let half = in.shape.zw * 0.5;
        let p = abs(in.local - half) - (half - vec2<f32>(in.shape.x));
        let d = length(max(p, vec2<f32>(0.0))) + min(max(p.x, p.y), 0.0) - in.shape.x;
        // `0.5 - d` is a **one-pixel** anti-aliased ramp: 1.0 half a pixel inside the
        // edge, 0.5 on it, 0.0 half a pixel outside. `clamp` holds the two flat parts.
        let outer = clamp(0.5 - d, 0.0, 1.0);
        // The same distance moved inward by the border's width: where it is above
        // zero the pixel is inside the border's inner edge, and that is where the fill
        // colour goes. `select` keeps the mix a no-op when there is no border at all.
        let inner = clamp(0.5 - (d + in.shape.y), 0.0, 1.0);
        let t = select(1.0, inner, in.shape.y > 0.0);
        let rgb = mix(in.border_color.rgb, in.color.rgb, t);
        let a = mix(in.border_color.a, in.color.a, t);
        return vec4<f32>(rgb, a * outer);
    }
    let coverage = textureSample(atlas, atlas_sampler, in.uv).r;
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}
"#;

/// Which of the renderer's faces a glyph is rasterised from.
///
/// The index into [`Renderer::faces`']s `Vec` and into the `font` half of every
/// [`GlyphKey`]. **One atlas serves all of them**, which is the point: a second
/// atlas per face would be a second texture, a second bind group and a second
/// draw path, for a typeface.
///
/// | Value | Face |
/// |-------|------|
/// | 0 | the terminal, regular |
/// | 1 | the terminal, bold — or the regular face again, with synthetic bold off |
/// | 2 | the chrome, regular |
/// | 3 | the chrome, strong |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FaceId(pub u32);

impl FaceId {
    /// Terminal text, regular weight.
    pub const TERMINAL: Self = Self(0);
    /// Terminal text, bold weight.
    pub const TERMINAL_BOLD: Self = Self(1);
    /// Chrome labels, regular weight.
    pub const UI: Self = Self(2);
    /// Chrome labels, strong weight (`ui.font_weights`).
    pub const UI_STRONG: Self = Self(3);
}

/// The four faces the renderer draws with.
///
/// Named slots rather than a `Vec` at the call site, because "the third one" is not
/// reviewable: a caller that passes `[regular, ui, ui_strong]` gets a compile
/// error instead of a window whose sidebar is drawn in a terminal face.
///
/// `Clone` because the UI crate's window helpers hold the faces in the `ApplicationHandler`
/// and copy them into each window they build.
#[derive(Clone)]
pub struct Faces {
    pub terminal: fontdue::Font,
    /// The **real** bold face, when the family has one.
    ///
    /// `None` is not an error: it is how a third-party family with no bold tells
    /// the renderer to keep `terminal.bold_offset_px`'s synthetic bold, which is
    /// what every terminal did before font files carried a weight.
    pub terminal_bold: Option<fontdue::Font>,
    pub ui: fontdue::Font,
    pub ui_strong: fontdue::Font,
    /// The terminal face's **bytes**, kept so the ligature shaper can parse the
    /// layout tables when `terminal.font_ligatures` is on. `fontdue::Font` does
    /// not hand them back, and shaping needs the `GSUB` table they carry. Empty
    /// for a face built without bytes (the tests' `single`), which never shapes.
    pub terminal_bytes: Vec<u8>,
    /// The real bold face's bytes, when there is one.
    pub terminal_bold_bytes: Option<Vec<u8>>,
    /// The faces a character the terminal face lacks is drawn from. Loaded
    /// lazily, the first time such a character is met.
    pub fallback: crate::fallback::Fallback,
}

impl Faces {
    /// One face in all four slots, and **no** real bold — so synthetic bold stays.
    ///
    /// This is what the tests and the examples build. They are written against
    /// `mono-test.ttf`'s glyph ids and its coverage, and giving them a second file
    /// would move every one of those assertions for a typeface no test looks at.
    pub fn single(font: fontdue::Font) -> Self {
        Faces {
            terminal: font.clone(),
            terminal_bold: None,
            ui: font.clone(),
            ui_strong: font,
            terminal_bytes: Vec::new(),
            terminal_bold_bytes: None,
            fallback: crate::fallback::Fallback::none(),
        }
    }

    /// The `Vec` the renderer indexes by [`FaceId`], and whether slot 1 is a real
    /// bold rather than a copy of slot 0.
    ///
    /// The two are decided together because they are the same fact: a missing bold
    /// face means slot 1 is a stand-in **and** that the cell must keep its
    /// synthetic weight.
    ///
    /// `pub(crate)` because the **software** renderer needs the same two answers:
    /// a CPU path that drew the bold face twice would be a second answer to
    /// "is there a real bold face".
    pub(crate) fn into_parts(self) -> (Vec<fontdue::Font>, bool, Vec<u8>, Option<Vec<u8>>) {
        let bold_face = self.terminal_bold.is_some();
        let terminal_bold = self.terminal_bold.unwrap_or_else(|| self.terminal.clone());
        let faces = vec![self.terminal, terminal_bold, self.ui, self.ui_strong];
        (
            faces,
            bold_face,
            self.terminal_bytes,
            self.terminal_bold_bytes,
        )
    }
}

/// The image pass's shader.
///
/// A **second** shader rather than the glyph one with a flag, and the reason is
/// the sampler: a glyph samples a one-channel coverage value out of the atlas
/// and multiplies it by its colour, while an image samples four channels and
/// uses them. Making that a branch on a per-instance flag would put the image
/// texture and the atlas texture behind one binding, which is two textures in
/// one bind group for every glyph on screen.
///
/// It also keeps `texture_2d` instead of `texture_2d_array`: one texture per
/// image, so there is no layer index in the instance data. The reasoning and the
/// two measured costs are in [`crate::image::ImageStore`].
pub(super) const IMAGE_SHADER: &str = r#"
struct Globals {
    cell_width: f32,
    cell_height: f32,
    atlas_dim: f32,
    cols: f32,
    rows: f32,
    view_w: f32,
    view_h: f32,
    italic_slant: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var image: texture_2d<f32>;
@group(0) @binding(2) var image_sampler: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs(
    @builtin(vertex_index) vi: u32,
    @location(0) pos_size: vec4<f32>,   // x, y, w, h in cells
    @location(1) uv_rect: vec4<f32>,    // u0, v0, u1, v1
    @location(2) color: vec4<f32>,      // linear RGBA tint and opacity
) -> VOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    // The grid grows downwards, the framebuffer upwards, and the divisor is the
    // **window** — the same three facts as the glyph shader, and for the same
    // reasons, which are written there.
    let px = (pos_size.x + c.x * pos_size.z) * globals.cell_width;
    let py = (pos_size.y + c.y * pos_size.w) * globals.cell_height;
    let ndc_x = px / globals.view_w * 2.0 - 1.0;
    let ndc_y = 1.0 - py / globals.view_h * 2.0;
    var out: VOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = mix(vec2<f32>(uv_rect.x, uv_rect.y), vec2<f32>(uv_rect.z, uv_rect.w), c);
    out.color = color;
    return out;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let texel = textureSample(image, image_sampler, in.uv);
    // Premultiplied by the tint **and** by the tint's alpha, so `color = white`
    // is a no-op and a half-transparent tint dims a transparent PNG instead of
    // making it opaque.
    return vec4<f32>(texel.rgb * in.color.rgb * in.color.a, texel.a * in.color.a);
}
"#;

/// One image to draw: where, how big, and which [`ImageId`].
///
/// In **cells**, like everything the grid draws, so the placement a server asked
/// for (`OSC 1337 ; width=40`) is the number that arrives here and the caller
/// does no arithmetic on the cell size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageQuad {
    /// The cell column of the image's left edge.
    pub col: f32,
    /// The cell row of the image's top edge, counted from the **viewport top**,
    /// exactly like [`Rect::y`] is from the chrome's origin.
    pub row: f32,
    pub cols: f32,
    pub rows: f32,
    pub id: ImageId,
    /// Linear RGBA, white and opaque unless the caller is fading or tinting.
    pub color: [f32; 4],
    /// The part of the texture drawn, `[u0, v0, u1, v1]`; the whole image unless the quad is
    /// clipped by the viewport (an image scrolled half off the top of the grid).
    pub uv: [f32; 4],
}

impl ImageQuad {
    /// A white, opaque quad for an image at `(col, row)` of `cols` × `rows` cells.
    pub fn new(col: f32, row: f32, cols: f32, rows: f32, id: ImageId) -> Self {
        ImageQuad {
            col,
            row,
            cols,
            rows,
            id,
            color: [1.0, 1.0, 1.0, 1.0],
            uv: [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// The quad clipped to the rows `0..grid_rows` of the viewport, its texture cropped to
    /// match; `None` when nothing of it is inside. The row may be negative (scrolled above).
    pub fn clipped_to_rows(&self, grid_rows: f32) -> Option<ImageQuad> {
        if self.rows <= 0.0 || self.row >= grid_rows || self.row + self.rows <= 0.0 {
            return None;
        }
        let top_cut = (-self.row).max(0.0);
        let bottom_cut = (self.row + self.rows - grid_rows).max(0.0);
        let mut q = *self;
        q.row = self.row + top_cut;
        q.rows = self.rows - top_cut - bottom_cut;
        let v0 = self.uv[1];
        let dv = self.uv[3] - self.uv[1];
        q.uv[1] = v0 + dv * (top_cut / self.rows);
        q.uv[3] = v0 + dv * ((self.rows - bottom_cut) / self.rows);
        Some(q)
    }

    pub(super) fn instance(&self) -> Instance {
        // `glyph` rather than a literal: this quad has **real** UVs (`u1`/`v1` are
        // 1, not 0), so the shader reads it as a sampler and not as a fill, and the
        // shape vectors stay zero because an image is not a rounded rectangle.
        Instance::glyph(
            self.col,
            self.row,
            self.cols,
            self.rows,
            self.uv,
            self.color,
            GlyphFlags::NONE,
        )
    }
}

/// An icon in **physical pixels** — the chrome's unit, unlike [`ImageQuad`], which is in
/// cells.
///
/// ## Why the coordinates are pixels and not cells
///
/// Because an icon is a fixed size on the screen. A 32 px toolbar icon is 32 px whether
/// the cell is 8 px wide or 11, and expressing it in cells would make the icon's size a
/// function of the terminal's font size. The conversion to cells happens once, in
/// `build_chrome`, beside the conversion every [`Rect`] gets.
///
/// ## Why a separate list and not a field on `Rect`
///
/// A rect is a **solid** quad: four UVs of zero, and the vertex stage takes the early
/// return that never samples the atlas. An icon has real UVs, so putting it in `rects`
/// would mean either giving `Rect` a UV it does not use or making the shader's "is this
/// solid" test depend on a field the fill painters never set. Two lists and one shared
/// image pass is the smaller change to the thing that already works.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconQuad {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub id: ImageId,
    /// Linear RGBA, multiplied into the texel by the image fragment stage.
    ///
    /// White and opaque for a normal icon: the tint was already applied to the **bytes**
    /// when the icon was rasterised, so applying it a second time here would tint it
    /// twice. It is a field because the one case that wants it — a caller fading an icon
    /// out — has to write somewhere.
    pub color: [f32; 4],
}

impl IconQuad {
    /// A white, opaque icon quad.
    pub fn new(x: f32, y: f32, w: f32, h: f32, id: ImageId) -> Self {
        IconQuad {
            x,
            y,
            w,
            h,
            id,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }

    /// The instance this quad draws, in cells.
    ///
    /// `Instance::glyph` for the same reason [`ImageQuad::instance`] uses it: real UVs,
    /// so the shader reads it as a sampler rather than a fill. **No origin offset** —
    /// unlike an `ImageQuad`, an `IconQuad` is already in window pixels, exactly like a
    /// `Rect`, and adding the grid's origin would put every icon on top of the menu bar.
    pub(super) fn instance(&self, cw: f32, ch: f32) -> Instance {
        Instance::glyph(
            self.x / cw,
            self.y / ch,
            self.w / cw,
            self.h / ch,
            [0.0, 0.0, 1.0, 1.0],
            self.color,
            GlyphFlags::NONE,
        )
    }
}
