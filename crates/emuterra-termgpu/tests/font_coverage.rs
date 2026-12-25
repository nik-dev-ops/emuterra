//! Coverage facts about the bundled terminal face, and what the atlas does with
//! a glyph the face lacks.
//!
//! A character the face has no glyph for gets glyph index **0** from `fontdue`;
//! `Atlas::insert` refuses index 0 as [`AtlasError::GlyphMissing`]. There is no
//! fallback face: no code looks for another font, bundled or on the system.
//!
//! Character *width* (a wide character takes two cells) is terminal correctness
//! and is tested in `emuterra-termcore`, independent of fonts.

use emuterra_termgpu::atlas::load_font;

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    load_font(&bytes).expect("the bundled font loads")
}

#[test]
fn the_atlas_refuses_glyph_index_zero_rather_than_drawing_nothing() {
    // The refusal is deliberate and it is what makes the gap *visible*: an
    // `insert` that accepted index 0 would store `.notdef` under it, every missing
    // character would share one key, and the blank cell would silently become a
    // box for whichever character was rasterised first.
    use emuterra_termgpu::atlas::{Atlas, AtlasError, GlyphKey};

    let mut atlas = Atlas::new(256);
    let key = GlyphKey {
        font: 0,
        glyph: 0,
        subpixel: 0,
        size: 64,
        curve: 0,
    };
    let result = atlas.insert(&key, &[0u8; 16], 4, 4);
    assert!(
        matches!(result, Err(AtlasError::GlyphMissing { .. })),
        "index 0 must be refused, got {result:?}"
    );
}

#[test]
fn ascii_is_fully_covered_so_the_gap_is_only_about_other_scripts() {
    let font = a_font();
    let missing: Vec<char> = (0x20u32..0x7F)
        .map(|c| char::from_u32(c).expect("ascii"))
        .filter(|c| font.lookup_glyph_index(*c) == 0)
        .collect();
    assert!(
        missing.is_empty(),
        "printable ASCII must be complete; missing: {missing:?}"
    );
}
