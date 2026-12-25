//! The counted status sentences **live in `emuterra-viewmodel`**: the tables of catalogue keys and the one selector that picks the
//! plural row. The window re-exports them, and the rest of `crate::app`
//! reaches them through this module exactly as before.

pub use emuterra_viewmodel::status::*;
