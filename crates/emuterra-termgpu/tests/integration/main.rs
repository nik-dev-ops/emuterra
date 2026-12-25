// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../atlas.rs"]
mod atlas;
#[path = "../atlas_allocation.rs"]
mod atlas_allocation;
#[path = "../cell_background.rs"]
mod cell_background;
#[path = "../cell_metrics.rs"]
mod cell_metrics;
#[path = "../coverage.rs"]
mod coverage;
#[path = "../descenders.rs"]
mod descenders;
#[path = "../font_coverage.rs"]
mod font_coverage;
#[path = "../glyph_fallback.rs"]
mod glyph_fallback;
#[path = "../grids.rs"]
mod grids;
#[path = "../hidpi.rs"]
mod hidpi;
#[path = "../layers.rs"]
mod layers;
#[path = "../ligature_shaping.rs"]
mod ligature_shaping;
#[path = "../partial_frame.rs"]
mod partial_frame;
#[path = "../text_weight.rs"]
mod text_weight;
