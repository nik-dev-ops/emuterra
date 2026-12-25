//! `emuterra-termgpu` — GPU drawing of the terminal grid.
//!
//! The crate that knows about `wgpu`, and nothing else: the window lives in
//! `emuterra-ui`, the grid and the colours live in `emuterra-termcore`.
//!
//! ## What it draws
//!
//! **Instanced quads, one draw call per batch**, not one call per cell: the
//! whole screen is background + text + cursor passes, so the draw call count is
//! a property of the screen, not of how much text it holds.
//!
//! ## What it does not contain
//!
//! No literal metric. The cell size, the atlas dimension and the colours come
//! from [`metrics::RenderMetrics`], which the caller fills from the settings
//! schema.

pub mod atlas;
pub mod coverage;
pub mod device;
pub mod device_lane;
pub mod fallback;
pub mod front;
pub mod image;
pub mod ink;
pub mod ligature;
pub mod metrics;
pub mod palette;
pub mod pipeline;
pub mod scale;
pub mod shaper;
pub mod software;
pub mod theme;

pub use fallback::Fallback;
pub use metrics::RenderMetrics;
// The scales, and the one place they multiply.
pub use scale::{effective_scale, RendererChoice};
// The CPU renderer, for a machine with no GPU adapter.
pub use software::{Framebuffer, SharedFaces, SoftwareFrame, SoftwareRenderer, WeakSharedFaces};
// `Faces` and `FaceId` are re-exported because a caller that builds a `Renderer`
// has to name them, and `emuterra_termgpu::pipeline::FaceId` in every call site
// would be the same import written six times.
pub use pipeline::{AtlasEntry, FaceId, Faces, RenderStats, Renderer};
// The rounded-box coverage function, re-exported for the same reason and with the
// same weight: `tests/rounded.rs` asks the shape questions on a machine with no
// adapter, so it must be able to reach the formula without knowing which module of
// this crate it lives in.
pub use pipeline::rounded_coverage;
