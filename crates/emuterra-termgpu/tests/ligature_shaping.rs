//! The ligature shaping pass (`shaper.rs` + `ligature::shaped_row`).
//!
//! The claim these tests retire: the Rust HarfBuzz ports were once recorded as
//! unable to apply the chained-context substitutions of the programming-ligature
//! faces. Re-measured, `harfrust` shapes `->` in JetBrains Mono to the
//! `hyphen_greater.liga` contextual alternate. These tests pin that: with
//! ligatures **on** the shaped glyph ids differ from the per-character ids; the
//! per-character path itself is untouched, so **off** is identical to before.

use emuterra_termgpu::ligature::{shaped_row, LigCell, RunKey, ShapedGlyph};
use emuterra_termgpu::shaper::LigShaper;

fn jetbrains_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/JetBrainsMono-Regular.ttf"
    ))
    .expect("JetBrains Mono is in assets/fonts")
}

fn key() -> RunKey {
    RunKey {
        fg: [1.0, 1.0, 1.0, 1.0],
        bg: [0.0, 0.0, 0.0, 1.0],
        attrs: 0,
        face: 0,
    }
}

fn cells<'a>(texts: &[&'a str]) -> Vec<LigCell<'a>> {
    texts
        .iter()
        .map(|t| LigCell {
            text: t,
            key: key(),
        })
        .collect()
}

#[test]
fn shaping_a_ligature_run_changes_the_glyph_ids() {
    let shaper = LigShaper::new(jetbrains_bytes()).expect("JetBrains Mono shapes");

    // Per character: the ids the renderer draws when ligatures are off.
    let hyphen = shaper.shape("-");
    let greater = shaper.shape(">");
    assert_eq!(hyphen.len(), 1);
    assert_eq!(greater.len(), 1);

    // The run, shaped as one buffer: the ids change.
    let run = shaper.shape("->");
    assert_eq!(run.len(), 2, "calt keeps one glyph per character");
    assert_eq!(run[0].cluster, 0);
    assert_eq!(run[1].cluster, 1);
    assert_ne!(
        run[0].gid, hyphen[0].gid,
        "the '-' becomes a ligature part, not the plain hyphen"
    );
    assert_ne!(
        run[1].gid, greater[0].gid,
        "the '>' becomes the .liga part, not the plain greater"
    );
}

#[test]
fn a_run_with_no_ligature_keeps_the_per_character_ids() {
    let shaper = LigShaper::new(jetbrains_bytes()).expect("JetBrains Mono shapes");
    let a = shaper.shape("a");
    let b = shaper.shape("b");
    let run = shaper.shape("ab");
    assert_eq!(run.len(), 2);
    assert_eq!(run[0].gid, a[0].gid);
    assert_eq!(run[1].gid, b[0].gid);
}

#[test]
fn shaped_row_anchors_each_ligature_part_at_its_own_cell() {
    let shaper = LigShaper::new(jetbrains_bytes()).expect("JetBrains Mono shapes");
    let row = cells(&["-", ">"]);
    let plan = shaped_row(&row, None, |text, _face| shaper.shape(text));

    assert_eq!(plan.len(), 2);
    assert!(plan[0].shaped, "the '-' cell is drawn from shaping");
    assert!(plan[1].shaped, "the '>' cell is drawn from shaping");
    assert_eq!(plan[0].glyphs.len(), 1);
    assert_eq!(plan[1].glyphs.len(), 1);
    // The first cell's part is not the plain hyphen; the second cell's part is
    // the .liga glyph, and it is a different id from the plain greater.
    let hyphen = shaper.shape("-")[0].gid;
    let greater = shaper.shape(">")[0].gid;
    assert_ne!(plan[0].glyphs[0].gid, hyphen);
    assert_ne!(plan[1].glyphs[0].gid, greater);
}

#[test]
fn a_single_cell_is_left_to_the_per_character_path() {
    let shaper = LigShaper::new(jetbrains_bytes()).expect("JetBrains Mono shapes");
    let row = cells(&["-"]);
    let plan = shaped_row(&row, None, |text, _face| shaper.shape(text));
    assert_eq!(plan.len(), 1);
    assert!(!plan[0].shaped, "a lone cell has no neighbour to join");
    assert!(plan[0].glyphs.is_empty());
}

#[test]
fn the_cursor_breaks_the_run_so_the_caret_is_never_hidden() {
    let shaper = LigShaper::new(jetbrains_bytes()).expect("JetBrains Mono shapes");
    let row = cells(&["-", ">"]);
    // The caret on the '>' cell breaks the run into two single cells.
    let plan = shaped_row(&row, Some(1), |text, _face| shaper.shape(text));
    assert!(!plan[0].shaped);
    assert!(!plan[1].shaped);
}

#[test]
fn a_colour_edge_breaks_the_run() {
    let shaper = LigShaper::new(jetbrains_bytes()).expect("JetBrains Mono shapes");
    let mut row = cells(&["-", ">"]);
    row[1].key.fg = [1.0, 0.0, 0.0, 1.0];
    let plan = shaped_row(&row, None, |text, _face| shaper.shape(text));
    assert!(!plan[0].shaped);
    assert!(!plan[1].shaped);
}

#[test]
fn a_shaper_that_joins_nothing_leaves_the_ids_alone() {
    // A fake shaper that returns one glyph per character (the "off" shape):
    // shaped_row still marks the run, but the ids are the per-character ones.
    let row = cells(&["-", ">"]);
    let plan = shaped_row(&row, None, |text, _face| {
        text.chars()
            .enumerate()
            .map(|(i, _)| ShapedGlyph {
                gid: 7,
                cluster: i as u32,
            })
            .collect()
    });
    assert!(plan[0].shaped);
    assert!(plan[1].shaped);
    assert_eq!(plan[0].glyphs[0].gid, 7);
    assert_eq!(plan[1].glyphs[0].gid, 7);
}
