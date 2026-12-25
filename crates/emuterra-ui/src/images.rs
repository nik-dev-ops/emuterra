//! The design's **decision** about an inline image, with no GPU and no window.
//!
//! ## Why the decision is separated from the effect
//!
//! The three things that decide what happens to an image are a placement (from
//! `termcore`), four settings (from `session`) and whether the session is
//! remote. None of them is a pixel, and all three are testable without a device:
//! `TermImage::decide` is a pure function over them. The effect — upload a
//! texture, place a quad, print a line in the status strip — is three lines in
//! `app.rs` that call this.
//!
//! ## The four answers
//!
//! | answer | when |
//! |---|---|
//! | [`Outcome::Draw`] | the image may be shown, and the payload is returned decoded-from-base64 |
//! | [`Outcome::Refuse`] | it may not, and there is a **sentence** for the status strip |
//! | [`Outcome::Ignore`] | it was not for the grid at all (a capability query, `a=q`) |
//! | [`Outcome::Reply`] | the session expects an answer on the transport (`a=q`) |

use emuterra_termcore::{decode_base64, ImageAction, ImagePayload, ImagePlacement};

/// What the design's `[images]` block says, read once from the schema.
///
/// A struct rather than a `&Settings` in every signature so a test can state
/// "with `remote_enabled = false`" in one line, and so the four keys this
/// module reads are visible in one place instead of scattered across `get_*`
/// calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageConfig {
    pub enabled: bool,
    pub remote_enabled: bool,
    pub max_width_cols: u32,
    pub placeholder: String,
    /// `images.actions` — `click` or `none`. Whether the actions menu exists is
    /// decided here so a caller never has to know it.
    pub actions: bool,
}

impl ImageConfig {
    /// The four keys plus `actions`, read through the schema.
    pub fn from_settings(s: &emuterra_session::Settings) -> Self {
        let str_of = |k: &str| s.str_or_default(k).to_string();
        ImageConfig {
            enabled: s.bool_or_default("images.enabled"),
            remote_enabled: s.bool_or_default("images.remote_enabled"),
            max_width_cols: s.int_or_default("images.max_width_cols").max(0) as u32,
            placeholder: str_of("images.placeholder"),
            actions: str_of("images.actions") == "click",
        }
    }
}

/// What to do with one placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Upload these bytes and place them at these cells.
    Draw {
        col: u16,
        row: u16,
        cols: u16,
        rows: u16,
        /// The payload's bytes, base64 already decoded. `None` for a chunk that
        /// is part of a larger image, where there is nothing to draw yet.
        payload: Option<Vec<u8>>,
        /// The caller's `i=` handle, so `a=p` can place an image that arrived
        /// earlier.
        id: Option<u32>,
    },
    /// Do not show it. `reason` goes in the status strip and `placeholder` is
    /// drawn where the image would have been.
    Refuse {
        col: u16,
        row: u16,
        placeholder: String,
        reason: String,
    },
    /// Not for the grid. A capability query that the grid has already answered.
    Ignore,
    /// Answer the session on the transport. the design's "detection" line:
    /// `a=q` is how a client asks, and the answer travels back over the SSH
    /// channel. `a=q` is how a client asks, and the answer travels back over
    /// the SSH channel.
    Reply,
}

impl Outcome {
    /// The cells to write the placeholder or the image into, when there are any.
    pub fn cells(&self) -> Option<(u16, u16)> {
        match self {
            Outcome::Draw { col, row, .. } | Outcome::Refuse { col, row, .. } => Some((*col, *row)),
            Outcome::Ignore | Outcome::Reply => None,
        }
    }
}

/// Where and how an image is drawn (see [`TermImage::geometry`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageGeometry {
    pub col: u16,
    pub row: u16,
    pub cols: f32,
    pub rows: f32,
    /// The part of the texture shown, `[u0, v0, u1, v1]`.
    pub uv: [f32; 4],
    /// The offset inside the first cell, in cells (0 up to just under 1).
    pub dx: f32,
    pub dy: f32,
}

/// Decided without the image's own size.
///
/// Every outcome is `None` here and `Some` only after a decode, because
/// [`ImagePlacement::cells`] says the same thing and it is a fact about the
/// protocol that a test can read.
pub struct TermImage;

impl TermImage {
    /// What to do with `p`, given the settings and whether the session is remote.
    ///
    /// The order of the checks is the order of what a user would change:
    /// `images.enabled` first (a switch that turns the whole feature off), then
    /// `remote_enabled` (the security recommendation for an unknown host), then
    /// the payload itself. Nothing is decoded here — this function cannot fail on
    /// bad bytes, because it does not look at any.
    pub fn decide(p: &ImagePlacement, cfg: &ImageConfig, remote: bool) -> Outcome {
        if p.action == ImageAction::Query {
            return Outcome::Reply;
        }
        // The **position**, read from the placement directly rather than through
        // `ImagePlacement::cells`. That method answers "where and how big", and it
        // answers `None` when the size is unknowable — which is exactly the case
        // for a **refusal**, where there is no image and therefore no size to
        // know. Going through it put a placeholder at (0, 0) whenever the server
        // had sent `c=`/`r=` but no `c=`/`r=` size, which is a test that caught it.
        let at = || (p.col.unwrap_or(0), p.row.unwrap_or(0));
        if !cfg.enabled {
            let (col, row) = at();
            return Outcome::Refuse {
                col,
                row,
                placeholder: cfg.placeholder.clone(),
                reason: emuterra_session::tr!("image-menu.images-off"),
            };
        }
        if remote && !cfg.remote_enabled {
            let (col, row) = at();
            return Outcome::Refuse {
                col,
                row,
                placeholder: cfg.placeholder.clone(),
                reason: emuterra_session::tr!("image-menu.remote-images-off"),
            };
        }
        // The bytes, with base64 undone. A base64 that does not decode is a
        // refusal **here**, so the caller never sees a payload it cannot draw.
        let payload = match &p.payload {
            ImagePayload::Raw(bytes) => Some(bytes.clone()),
            ImagePayload::Base64 { text, .. } => match decode_base64(text) {
                Ok(bytes) => Some(bytes),
                Err(e) => {
                    let (col, row) = at();
                    return Outcome::Refuse {
                        col,
                        row,
                        placeholder: cfg.placeholder.clone(),
                        reason: emuterra_session::tr!("image-menu.bad-base64", "error" => &e.to_string()),
                    };
                }
            },
        };
        match payload {
            Some(bytes) => Outcome::Draw {
                col: p.col.unwrap_or(0),
                row: p.row.unwrap_or(0),
                cols: p.width.unwrap_or(0),
                rows: p.height.unwrap_or(0),
                payload: Some(bytes),
                id: p.id,
            },
            // A chunk (`t=d` with a fragment) is part of a larger image: there is
            // nothing to draw yet and nothing is wrong.
            None => Outcome::Ignore,
        }
    }

    /// The size an image is drawn at, in **cells** (fractional), and where it is anchored.
    ///
    /// iTerm2/kitty semantics: `width` is a count of cells and the height follows from the
    /// image's aspect ratio and the **cell's pixel shape** — the old rule ("one cell per
    /// pixel for the axis that was not given") turned an 80-pixel-tall image into 80 rows
    /// and, clamped to the grid, into a 160×360 px smear. With both given the image is
    /// fitted **inside** the box keeping its aspect (`preserveAspectRatio=1`, the default);
    /// with neither it has its natural pixel size. Both axes are then scaled together to fit
    /// the grid's remaining width and `images.max_width_cols`.
    ///
    /// Returns `(col, row, cols, rows)`; the row is the anchor's screen row when it arrived
    /// and is **not** clamped to the grid: an image taller than the screen is clipped by the
    /// viewport, not squashed.
    pub fn quad_cells(
        p: &ImagePlacement,
        cfg: &ImageConfig,
        image_px: (u32, u32),
        cell: (f32, f32),
        grid_cols: u16,
    ) -> (u16, u16, f32, f32) {
        let col = p.col.unwrap_or(0);
        let row = p.row.unwrap_or(0);
        let (iw, ih) = (image_px.0.max(1) as f32, image_px.1.max(1) as f32);
        let (cw, ch) = (cell.0.max(1.0), cell.1.max(1.0));
        // The image's own shape in cells.
        let aspect = (ih / ch) / (iw / cw);
        let (mut cols, mut rows) = match (p.width, p.height) {
            // `preserveAspectRatio=0`: stretched to the whole box.
            (Some(w), Some(h)) if !p.preserve_aspect => (f32::from(w), f32::from(h)),
            (Some(w), Some(h)) => {
                let (w, h) = (f32::from(w), f32::from(h));
                if h / w > aspect {
                    (w, w * aspect)
                } else {
                    (h / aspect, h)
                }
            }
            (Some(w), None) => (f32::from(w), f32::from(w) * aspect),
            (None, Some(h)) => (f32::from(h) / aspect, f32::from(h)),
            (None, None) => (iw / cw, ih / ch),
        };
        let mut limit = f32::from(grid_cols.saturating_sub(col).max(1));
        if cfg.max_width_cols > 0 {
            limit = limit.min(cfg.max_width_cols as f32);
        }
        if cols > limit {
            rows *= limit / cols;
            cols = limit;
        }
        (col, row, cols.max(0.5), rows.max(0.5))
    }

    /// Everything the window needs to place a decoded image: the quad's cells, the **part of the
    /// texture** that is shown (kitty's `x,y,w,h` crop) and the **pixel offset** inside the
    /// first cell (kitty's `X`,`Y`), as fractions of a cell.
    ///
    /// The crop is clamped to the image, and the size in cells follows the **cropped**
    /// rectangle's shape: a crop of one half of a picture is a picture half as wide. An offset
    /// is clamped to less than one cell.
    pub fn geometry(
        p: &ImagePlacement,
        cfg: &ImageConfig,
        image_px: (u32, u32),
        cell: (f32, f32),
        grid_cols: u16,
    ) -> ImageGeometry {
        let (iw, ih) = (image_px.0.max(1), image_px.1.max(1));
        let (uv, shown_px) = match p.crop {
            Some((x, y, w, h)) => {
                let x = x.min(iw - 1);
                let y = y.min(ih - 1);
                // A zero width or height is kitty's "to the edge".
                let w = if w == 0 { iw - x } else { w.min(iw - x) };
                let h = if h == 0 { ih - y } else { h.min(ih - y) };
                (
                    [
                        x as f32 / iw as f32,
                        y as f32 / ih as f32,
                        (x + w) as f32 / iw as f32,
                        (y + h) as f32 / ih as f32,
                    ],
                    (w, h),
                )
            }
            None => ([0.0, 0.0, 1.0, 1.0], (iw, ih)),
        };
        let (col, row, cols, rows) = Self::quad_cells(p, cfg, shown_px, cell, grid_cols);
        let (cw, ch) = (cell.0.max(1.0), cell.1.max(1.0));
        let (dx, dy) = match p.cell_offset {
            Some((x, y)) => (
                (x as f32).min(cw - 1.0).max(0.0) / cw,
                (y as f32).min(ch - 1.0).max(0.0) / ch,
            ),
            None => (0.0, 0.0),
        };
        ImageGeometry {
            col,
            row,
            cols,
            rows,
            uv,
            dx,
            dy,
        }
    }

    /// The cells an image is drawn in, once its pixel size is known.
    ///
    /// [`ImagePlacement::cells`] asks the same question, and the answer here is
    /// that one **clamped to `max_width_cols` and to the grid**: a server may ask
    /// for 400 columns on an 80-column terminal, and the alternative is a quad
    /// that runs off the right edge and is clipped at an arbitrary point.
    ///
    /// `grid` is `(cols, rows)`; an image taller than the grid is drawn at the
    /// grid's height rather than refused, because the user can scroll it and a
    /// refusal for "too tall" would be a refusal for "the window is small".
    pub fn draw_cells(
        p: &ImagePlacement,
        cfg: &ImageConfig,
        image_px: (u32, u32),
        cell: (f32, f32),
        grid: (u16, u16),
    ) -> (u16, u16, u16, u16) {
        let col = p.col.unwrap_or(0);
        let row = p.row.unwrap_or(0);
        // **u32 inside, u16 out.** The limit is a `u32` (it is read from a
        // `toml` integer) and the protocol's sizes are `u16`, and mixing the two
        // in one expression is how `cols > cfg.max_width_cols` stops compiling
        // for no reason a reader can see.
        let mut cols = u32::from(p.cells(Some(image_px)).map(|(_, _, w, _)| w).unwrap_or(1));
        let mut rows = u32::from(p.cells(Some(image_px)).map(|(_, _, _, h)| h).unwrap_or(1));
        // The cell size is not used here. It is **not** dropped: a caller passes
        // the metrics it has, and a signature that does not take them cannot grow
        // a per-cell rounding rule without changing every caller.
        let _ = cell;
        // `max_width_cols = 0` means "no limit".
        if cfg.max_width_cols > 0 && cols > cfg.max_width_cols {
            // Both axes by the same factor: an image squeezed horizontally and
            // stretched vertically is the ugliest thing a terminal can draw.
            rows = ((f64::from(rows) * f64::from(cfg.max_width_cols) / f64::from(cols)).round())
                .max(1.0) as u32;
            cols = cfg.max_width_cols;
        }
        // Never off the right or bottom edge: a server may ask for 400 columns on
        // an 80-column terminal, and a quad that runs off the edge is clipped at
        // an arbitrary point rather than at a cell boundary.
        cols = cols.clamp(1, u32::from(grid.0.saturating_sub(col)).max(1));
        rows = rows.clamp(1, u32::from(grid.1.saturating_sub(row)).max(1));
        (
            col,
            row,
            cols.min(u32::from(u16::MAX)) as u16,
            rows.min(u32::from(u16::MAX)) as u16,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> ImageConfig {
        ImageConfig::from_settings(&emuterra_session::Settings::default())
    }

    /// Bytes with a PNG's magic number at the front.
    ///
    /// **Written out, not encoded by the `image` crate.** `decide` does not
    /// decode anything — that is [`emuterra_termgpu::image::decode`]'s job — so
    /// a test here has no reason to own an encoder, and pulling `image` into
    /// `emuterra-ui` for a test would put a dependency in the library's build
    /// graph that the library does not use.
    fn png_bytes(w: u32, h: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.extend(std::iter::repeat_n(b'x', (w * h) as usize));
        v
    }

    #[test]
    fn the_config_is_the_four_image_keys() {
        let c = cfg();
        assert!(c.enabled);
        assert!(c.remote_enabled, "remote images are on by default");
        assert_eq!(c.max_width_cols, 200);
        assert_eq!(c.placeholder, "image");
        assert!(c.actions, "the default is actions = click");
    }

    #[test]
    fn a_plain_iterm2_image_is_drawn_where_it_asked() {
        let p = ImagePlacement {
            col: Some(3),
            row: Some(2),
            width: Some(20),
            height: Some(10),
            payload: ImagePayload::Raw(png_bytes(4, 4)),
            ..Default::default()
        };
        match TermImage::decide(&p, &cfg(), false) {
            Outcome::Draw {
                col,
                row,
                cols,
                rows,
                payload,
                ..
            } => {
                assert_eq!((col, row, cols, rows), (3, 2, 20, 10));
                assert_eq!(payload.unwrap().len(), png_bytes(4, 4).len());
            }
            other => panic!("expected a draw, got {other:?}"),
        }
    }

    #[test]
    fn a_capability_query_is_a_reply_and_not_a_refusal() {
        // A terminal that answers "no" is **working**; a terminal that draws a
        // placeholder where the question was is not.
        let p = ImagePlacement {
            action: ImageAction::Query,
            ..Default::default()
        };
        assert_eq!(TermImage::decide(&p, &cfg(), false), Outcome::Reply);
        let mut off = cfg();
        off.enabled = false;
        assert_eq!(
            TermImage::decide(&p, &off, true),
            Outcome::Reply,
            "the answer to a question does not depend on whether images are on"
        );
    }

    #[test]
    fn images_enabled_false_refuses_every_image_and_says_which_key() {
        let p = ImagePlacement {
            col: Some(1),
            row: Some(4),
            payload: ImagePayload::Raw(png_bytes(2, 2)),
            ..Default::default()
        };
        let mut off = cfg();
        off.enabled = false;
        match TermImage::decide(&p, &off, false) {
            Outcome::Refuse {
                col,
                row,
                placeholder,
                reason,
            } => {
                assert_eq!(
                    (col, row),
                    (1, 4),
                    "the placeholder goes where the image would be"
                );
                assert_eq!(placeholder, "image");
                assert!(reason.contains("images.enabled"), "{reason}");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn remote_enabled_false_refuses_a_remote_session_and_not_a_local_one() {
        let p = ImagePlacement {
            payload: ImagePayload::Raw(png_bytes(2, 2)),
            ..Default::default()
        };
        let mut locked = cfg();
        locked.remote_enabled = false;
        let refused = TermImage::decide(&p, &locked, true);
        assert!(
            matches!(&refused, Outcome::Refuse { reason, .. } if reason.contains("images.remote_enabled")),
            "{refused:?}"
        );
        // Refusing it too would turn `imgcat` in the user's own terminal off as a
        // side effect of a key whose sentence never mentions local sessions.
        assert!(
            matches!(TermImage::decide(&p, &locked, false), Outcome::Draw { .. }),
            "a local shell must not be treated as a remote host"
        );
    }

    #[test]
    fn base64_that_does_not_decode_is_refused_with_the_reason_and_not_panicked_on() {
        let p = ImagePlacement {
            payload: ImagePayload::Base64 {
                format: 100,
                text: "not base64 at all!!!".to_string(),
            },
            ..Default::default()
        };
        match TermImage::decide(&p, &cfg(), false) {
            Outcome::Refuse { reason, .. } => assert!(reason.contains("base64"), "{reason}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn base64_that_decodes_is_handed_over_as_bytes() {
        // `termcore` has its own base64 tests; what is checked here is that the
        // **wiring** undoes it before the GPU sees it, so the raster's
        // `guess_format` has the PNG's magic bytes and not the text's.
        let raw = png_bytes(3, 3);
        let p = ImagePlacement {
            payload: ImagePayload::Base64 {
                format: 100,
                text: {
                    // The crate's own alphabet, written out by hand for the test so a
                    // change in termcore's encoder cannot silently change what this
                    // asserts.
                    const A: &[u8] =
                        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                    let mut s = String::new();
                    for c in raw.chunks(3) {
                        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
                        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
                        s.push(A[(n >> 18) as usize & 63] as char);
                        s.push(A[(n >> 12) as usize & 63] as char);
                        s.push(if c.len() > 1 {
                            A[(n >> 6) as usize & 63] as char
                        } else {
                            '='
                        });
                        s.push(if c.len() > 2 {
                            A[n as usize & 63] as char
                        } else {
                            '='
                        });
                    }
                    s
                },
            },
            ..Default::default()
        };
        match TermImage::decide(&p, &cfg(), false) {
            Outcome::Draw { payload, .. } => {
                let bytes = payload.expect("a base64 payload decodes to bytes");
                assert_eq!(bytes.len(), raw.len());
                assert_eq!(&bytes[..4], b"\x89PNG");
            }
            other => panic!("expected a draw, got {other:?}"),
        }
    }

    #[test]
    fn width_20_of_a_120_by_80_image_is_20_cells_wide_and_height_follows_the_aspect() {
        let p = ImagePlacement {
            width: Some(20),
            ..Default::default()
        };
        let (_, _, cols, rows) = TermImage::quad_cells(&p, &cfg(), (120, 80), (8.0, 16.0), 80);
        assert_eq!(cols, 20.0);
        // 20 cells are 160 px, the height is 160 * 80 / 120 = 106.7 px = 6.67 rows of 16 px.
        assert!((rows - 160.0 * 80.0 / 120.0 / 16.0).abs() < 0.01, "{rows}");
        // Natural size when neither axis is given.
        let (_, _, cols, rows) = TermImage::quad_cells(
            &ImagePlacement::default(),
            &cfg(),
            (120, 80),
            (8.0, 16.0),
            80,
        );
        assert_eq!((cols, rows), (15.0, 5.0));
        // Both given: fitted inside the box, aspect kept.
        let both = ImagePlacement {
            width: Some(20),
            height: Some(2),
            ..Default::default()
        };
        let (_, _, cols, rows) = TermImage::quad_cells(&both, &cfg(), (120, 80), (8.0, 16.0), 80);
        assert_eq!(rows, 2.0);
        assert!(
            (cols - 2.0 * 16.0 * 120.0 / 80.0 / 8.0).abs() < 0.01,
            "{cols}"
        );
        // `preserveAspectRatio=0`: the whole box.
        let stretched = ImagePlacement {
            preserve_aspect: false,
            ..both.clone()
        };
        let (_, _, cols, rows) =
            TermImage::quad_cells(&stretched, &cfg(), (120, 80), (8.0, 16.0), 80);
        assert_eq!((cols, rows), (20.0, 2.0));
        // Too wide for what is left of the row: both axes shrink together.
        let at = ImagePlacement {
            col: Some(70),
            width: Some(20),
            ..Default::default()
        };
        let (_, _, cols, rows) = TermImage::quad_cells(&at, &cfg(), (120, 80), (8.0, 16.0), 80);
        assert_eq!(cols, 10.0);
        assert!((rows - 10.0 * 8.0 * 80.0 / 120.0 / 16.0).abs() < 0.01);
    }

    #[test]
    fn the_width_limit_scales_both_axes_and_zero_means_no_limit() {
        let p = ImagePlacement {
            width: Some(400),
            height: Some(200),
            ..Default::default()
        };
        let mut c = cfg();
        c.max_width_cols = 100;
        let (_, _, cols, rows) = TermImage::draw_cells(&p, &c, (400, 200), (8.0, 16.0), (500, 500));
        assert_eq!((cols, rows), (100, 50), "the aspect ratio is kept");
        c.max_width_cols = 0;
        let (_, _, cols, rows) = TermImage::draw_cells(&p, &c, (400, 200), (8.0, 16.0), (500, 500));
        assert_eq!(
            (cols, rows),
            (400, 200),
            "0 = no limit, so nothing is clamped"
        );
    }

    #[test]
    fn an_image_is_clamped_to_the_grid_and_never_to_zero() {
        let p = ImagePlacement {
            col: Some(78),
            row: Some(23),
            width: Some(40),
            height: Some(10),
            ..Default::default()
        };
        let c = cfg();
        let (col, row, cols, rows) = TermImage::draw_cells(&p, &c, (40, 10), (8.0, 16.0), (80, 24));
        assert_eq!((col, row), (78, 23));
        assert_eq!(cols, 2, "two columns are left on an 80-column grid");
        assert_eq!(rows, 1, "one row is left on a 24-row grid");
        // And an image that is off the grid entirely still gets one cell: a
        // zero-sized quad is invisible, and invisible looks like a bug.
        let (_, _, cols, rows) = TermImage::draw_cells(&p, &c, (40, 10), (8.0, 16.0), (10, 4));
        assert_eq!((cols, rows), (1, 1));
    }

    #[test]
    fn a_placement_with_no_cells_at_all_still_produces_a_placeholder_position() {
        // The protocols both allow omitting the position. `0, 0` is where the
        // image would have gone, and putting the refusal there is what a user
        // needs to see.
        let p = ImagePlacement {
            payload: ImagePayload::Raw(vec![0x89, b'P', b'N', b'G']),
            ..Default::default()
        };
        let mut broken = cfg();
        broken.enabled = false;
        assert_eq!(TermImage::decide(&p, &broken, false).cells(), Some((0, 0)));
        assert_eq!(TermImage::decide(&p, &cfg(), false).cells(), Some((0, 0)));
        assert_eq!(Outcome::Ignore.cells(), None);
        assert_eq!(Outcome::Reply.cells(), None);
    }
}
