//! The test support module, which now lives in the library behind the
//! `test-support` feature so that `emuterra-core`'s tests can use the same server
//! without a copy (`src/test_support.rs` says why).
//!
//! `mod support;` in this crate's tests keeps reading as it did before the move.

pub use emuterra_sshcore::test_support::*;
