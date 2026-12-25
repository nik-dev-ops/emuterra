//! The atlas: a bounded glyph cache, a shelf allocator, and the rule that a
//! missing glyph is an error rather than a panic.

use emuterra_termgpu::atlas::{load_font, Atlas, AtlasError, GlyphKey};

fn a_test_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the test font is in assets/fonts");
    load_font(&bytes).expect("the test font loads")
}

/// fontdue 0.9.4: `lookup_glyph_index` (returns 0 when absent), `rasterize`
/// returns `(Metrics, Vec<u8>)`, and `Metrics` carries `xmin/ymin/width/height`.
fn raster(font: &fontdue::Font, c: char, px: f32) -> (u32, u32, Vec<u8>) {
    let (m, bitmap) = font.rasterize(c, px);
    (m.width as u32, m.height as u32, bitmap)
}

#[test]
fn a_glyph_goes_in_and_is_found_again() {
    let font = a_test_font();
    let mut atlas = Atlas::new(2048);
    let key = GlyphKey {
        font: 0,
        glyph: font.lookup_glyph_index('A'),
        subpixel: 0,
        size: 128,
        curve: 0,
    };
    let (w, h, bitmap) = raster(&font, 'A', 32.0);
    let rect = atlas
        .insert(&key, &bitmap, w, h)
        .expect("a 2048 atlas has room for one glyph");
    assert_eq!(atlas.get(&key), Some(rect));
    assert_eq!(rect.w, w);
    assert_eq!(rect.h, h);
}

#[test]
fn the_shelf_allocator_uses_rows_and_never_overflows() {
    let font = a_test_font();
    // Tiny, so 200 glyphs cannot possibly fit: the allocator must recycle or
    // report, never write past the edge.
    let mut atlas = Atlas::new(64);
    for i in 0..200u32 {
        let c = char::from_u32(0x41 + (i % 26)).unwrap();
        let key = GlyphKey {
            font: 0,
            glyph: font.lookup_glyph_index(c),
            subpixel: 0,
            size: 64,
            curve: 0,
        };
        let (w, h, bitmap) = raster(&font, c, 16.0);
        if let Ok(r) = atlas.insert(&key, &bitmap, w, h) {
            assert!(
                r.x + r.w <= 64 && r.y + r.h <= 64,
                "the rect runs past the atlas: {r:?}"
            );
        }
    }
}

#[test]
fn subpixel_variants_are_distinct_keys() {
    let font = a_test_font();
    let mut atlas = Atlas::new(512);
    let (_, _, bm) = raster(&font, 'M', 32.0);
    let g = font.lookup_glyph_index('M');
    let k0 = GlyphKey {
        font: 0,
        glyph: g,
        subpixel: 0,
        size: 128,
        curve: 0,
    };
    let k1 = GlyphKey {
        font: 0,
        glyph: g,
        subpixel: 4,
        size: 128,
        curve: 0,
    };
    atlas.insert(&k0, &bm, 8, 16).expect("fits");
    atlas.insert(&k1, &bm, 8, 16).expect("fits");
    assert_ne!(
        atlas.get(&k0),
        atlas.get(&k1),
        "the cache keyed on (font, glyph) and ignored the subpixel offset"
    );
}

#[test]
fn the_same_glyph_at_two_sizes_is_two_cache_entries() {
    let font = a_test_font();
    let mut atlas = Atlas::new(512);
    let g = font.lookup_glyph_index('M');
    // Two sizes of the same glyph, the key's only difference.
    let small = GlyphKey {
        font: 0,
        glyph: g,
        subpixel: 0,
        size: 52,
        curve: 0,
    };
    let large = GlyphKey {
        font: 0,
        glyph: g,
        subpixel: 0,
        size: 76,
        curve: 0,
    };
    let (_, _, bm_small) = raster(&font, 'M', 13.0);
    let (_, _, bm_large) = raster(&font, 'M', 19.0);
    atlas.insert(&small, &bm_small, 8, 13).expect("fits");
    atlas.insert(&large, &bm_large, 12, 19).expect("fits");
    assert_ne!(
        atlas.get(&small),
        atlas.get(&large),
        "the cache keyed on (face, glyph) and ignored the size, so a glyph rasterised \
         at one size is handed back for another and the vertex stage stretches it"
    );
    // The two entries are not merely different rectangles — each is its own, so
    // evicting one does not take the other with it.
    assert_eq!(atlas.len(), 2);
}

#[test]
fn the_same_glyph_in_two_faces_is_two_cache_entries() {
    let font = a_test_font();
    let mut atlas = Atlas::new(512);
    let g = font.lookup_glyph_index('M');
    // The same glyph id — deliberately. In a real window a bold face has its own
    // ids, and `FaceId` is what keeps them apart when it does not: the key must not
    // be able to return the terminal's `M` for the chrome's.
    let terminal = GlyphKey {
        font: 0,
        glyph: g,
        subpixel: 0,
        size: 52,
        curve: 0,
    };
    let ui = GlyphKey {
        font: 2,
        glyph: g,
        subpixel: 0,
        size: 52,
        curve: 0,
    };
    let (_, _, bm) = raster(&font, 'M', 13.0);
    atlas.insert(&terminal, &bm, 8, 13).expect("fits");
    atlas.insert(&ui, &bm, 9, 14).expect("fits");
    assert_ne!(
        atlas.get(&terminal),
        atlas.get(&ui),
        "the cache keyed on (glyph, size) and ignored the face, so one atlas serves \
         the terminal's glyphs and the chrome's out of one entry"
    );
    assert_eq!(atlas.len(), 2);
}

#[test]
fn a_glyph_the_font_does_not_have_is_a_typed_error() {
    let font = a_test_font();
    let mut atlas = Atlas::new(64);
    // fontdue uses glyph 0 for "no such glyph".
    let key = GlyphKey {
        font: 0,
        glyph: 0,
        subpixel: 0,
        size: 64,
        curve: 0,
    };
    let (w, h, bitmap) = raster(&font, '\u{10FFFD}', 16.0); // private use, absent
    let r = atlas.insert(&key, &bitmap, w, h);
    assert!(
        matches!(r, Err(AtlasError::GlyphMissing { .. })),
        "a missing glyph must be a typed error, got {r:?}"
    );
}

#[test]
fn the_font_loader_rejects_bytes_that_are_not_a_font() {
    let r = load_font(b"not a font at all");
    assert!(
        matches!(r, Err(AtlasError::NoFont)),
        "garbage bytes must be a typed error, got {r:?}"
    );
}

/// The **dirty band**: the rows that changed since the last upload.
///
/// The renderer uploads only these rows, so a band that is wrong is a
/// **corrupted glyph** and not a slow frame. The three cases are the three
/// that can go wrong: a fresh atlas has nothing to upload, an inserted glyph
/// marks **its own rows**, and a band is **taken** once — a band reported
/// twice would be uploaded twice.
#[test]
fn the_atlas_says_which_rows_changed() {
    let font = a_test_font();
    let mut atlas = Atlas::new(512);
    assert_eq!(
        atlas.take_dirty_band(),
        None,
        "a fresh atlas is all zeroes and its texture is zeroed too: there is \
         nothing to upload"
    );

    let key = GlyphKey {
        font: 0,
        glyph: font.lookup_glyph_index('A'),
        subpixel: 0,
        size: 64,
        curve: 0,
    };
    let (w, h, bitmap) = raster(&font, 'A', 32.0);
    let rect = atlas
        .insert(&key, &bitmap, w, h)
        .expect("a 512 atlas has room for one glyph");
    let band = atlas
        .take_dirty_band()
        .expect("the glyph changed rows, so the rows are named");
    assert_eq!(band.0, rect.y, "the band starts at the glyph's row");
    assert_eq!(band.1, rect.y + h, "and ends after its last row");
    assert_eq!(
        atlas.take_dirty_band(),
        None,
        "the band was taken: a second take would upload it twice"
    );

    // A second glyph **widens** the band rather than replacing it: the rows
    // between the two glyphs are still in the atlas and still need the copy.
    let key2 = GlyphKey {
        font: 0,
        glyph: font.lookup_glyph_index('B'),
        subpixel: 0,
        size: 64,
        curve: 0,
    };
    let (w2, h2, bitmap2) = raster(&font, 'B', 32.0);
    let rect2 = atlas
        .insert(&key2, &bitmap2, w2, h2)
        .expect("a 512 atlas has room for two glyphs");
    let band = atlas
        .take_dirty_band()
        .expect("the second glyph changed rows");
    assert_eq!(band.0, rect.y.min(rect2.y));
    assert_eq!(band.1, (rect.y + h).max(rect2.y + h2));
}

/// A glyph that is **already cached** changes nothing, so it marks nothing.
#[test]
fn a_cached_glyph_marks_no_rows() {
    let font = a_test_font();
    let mut atlas = Atlas::new(512);
    let key = GlyphKey {
        font: 0,
        glyph: font.lookup_glyph_index('A'),
        subpixel: 0,
        size: 64,
        curve: 0,
    };
    let (w, h, bitmap) = raster(&font, 'A', 32.0);
    atlas.insert(&key, &bitmap, w, h).expect("it fits");
    let _ = atlas.take_dirty_band();
    atlas.insert(&key, &bitmap, w, h).expect("it fits");
    assert_eq!(
        atlas.take_dirty_band(),
        None,
        "a glyph that was already there changed no row, so there is nothing to \
         upload — an idle window must upload nothing"
    );
}
