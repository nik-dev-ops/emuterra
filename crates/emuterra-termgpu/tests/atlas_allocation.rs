//! The shelf allocator must not hand two glyphs the same pixels.
//!
//! ## Why this file exists
//!
//! A real session rendered `-`, `.`, `:` and `|` as **filled cell-sized blocks**
//! while letters looked merely slightly wide. The first four explanations — a
//! font without the glyphs, two characters sharing one atlas key, the atlas
//! running out of room, the fault being SSH-specific — were each measured and
//! each disproved.
//!
//! The cause was in the render path, not the atlas, and the way it was *found*
//! is the reason for this test: the atlas was cleared of suspicion only by
//! filling it the way the application fills it and checking every rectangle.
//! That check is cheap and permanent, and it is what a future allocator change
//! must not break — two glyphs sharing pixels would render one character as
//! another, which no count-based test can see.
//!
//! The `debug_assert` in the allocator aside, this is the same property stated as
//! a test: **every glyph gets a rectangle of exactly its own size, and no two
//! rectangles overlap.**

use emuterra_termgpu::atlas::{load_font, Atlas, GlyphKey};

/// The cell height the application rasterises at (`RenderMetrics::from_settings`
/// with the default font size).
const CELL_HEIGHT: f32 = 20.8;

/// The real atlas dimension (`terminal.atlas_dim`'s default), so this is the same
/// pressure the application puts on the allocator rather than a toy one.
const DIM: u32 = 2048;

/// The characters a session actually shows: letters, digits and the punctuation
/// that was broken. Kept in one place so the set can be widened when a new
/// defect shows a new victim.
const SAMPLE: &str =
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-.:;|/\\+=*()[]{}<>?!@#$%^&_~`,";

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    load_font(&bytes).expect("the bundled font loads")
}

#[test]
fn every_glyph_gets_its_own_pixels() {
    let font = a_font();
    let mut atlas = Atlas::new(DIM);

    let mut placed: Vec<(char, u32, u32, u32, u32)> = Vec::new();
    let mut skipped = 0usize;

    for c in SAMPLE.chars() {
        let index = font.lookup_glyph_index(c);
        if index == 0 {
            // No such glyph in this font; the fallback chain owns it.
            skipped += 1;
            continue;
        }
        let key = GlyphKey {
            font: 0,
            glyph: index,
            subpixel: 0,
            size: (CELL_HEIGHT * 4.0).round() as u16,
            curve: 0,
        };
        let (metrics, bitmap) = font.rasterize(c, CELL_HEIGHT);
        let (w, h) = (metrics.width as u32, metrics.height as u32);

        let rect = atlas
            .insert(&key, &bitmap, w, h)
            .unwrap_or_else(|e| panic!("{c:?} could not be placed: {e}"));

        assert_eq!(
            (rect.w, rect.h),
            (w, h),
            "{c:?} was placed as {rect:?} but rasterises {w}x{h}: a rectangle of the \\
             wrong size makes the vertex stage stretch or crop the glyph"
        );
        placed.push((c, rect.x, rect.y, rect.w, rect.h));
    }

    assert!(
        placed.len() > 80,
        "only {} glyphs were placed ({} skipped): the sample is meant to fill a \\
         real atlas, and a sample this small would not test the shelf logic",
        placed.len(),
        skipped
    );

    let mut overlaps = Vec::new();
    for i in 0..placed.len() {
        for j in (i + 1)..placed.len() {
            let (a, ax, ay, aw, ah) = placed[i];
            let (b, bx, by, bw, bh) = placed[j];
            if ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah {
                overlaps.push(format!(
                    "{a:?} {ax},{ay},{aw},{ah} with {b:?} {bx},{by},{bw},{bh}"
                ));
            }
        }
    }
    assert!(
        overlaps.is_empty(),
        "two glyphs share pixels, so one would be drawn as the other: {:?}",
        overlaps
    );
}

#[test]
fn a_glyph_reinserted_keeps_its_place() {
    // The hot path calls `get` first and only inserts on a miss, but the allocator
    // also has to be idempotent: a second insert of the same key must not move it,
    // or a re-used rect would be blitted twice and drift.
    let font = a_font();
    let mut atlas = Atlas::new(DIM);
    let c = 'm';
    let key = GlyphKey {
        font: 0,
        glyph: font.lookup_glyph_index(c),
        subpixel: 0,
        size: (CELL_HEIGHT * 4.0).round() as u16,
        curve: 0,
    };
    let (metrics, bitmap) = font.rasterize(c, CELL_HEIGHT);

    let first = atlas
        .insert(&key, &bitmap, metrics.width as u32, metrics.height as u32)
        .expect("first insert");
    let second = atlas
        .insert(&key, &bitmap, metrics.width as u32, metrics.height as u32)
        .expect("second insert");
    assert_eq!(
        (first.x, first.y, first.w, first.h),
        (second.x, second.y, second.w, second.h),
        "re-inserting moved the glyph"
    );
}
