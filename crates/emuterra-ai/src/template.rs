//! The **`ai.toml` a person is given** — the template.
//!
//! The file is **data**, and it lives outside `src/` on purpose: the model id is in
//! the file and not in the program, so a new model is an edit of a file and never a
//! release. A grep of `src/` for a model id finds **nothing**, and
//! `crates/emuterra-ai/tests/profile.rs::the_default_profile_names_claude_opus_5_5`
//! says so.
//!
//! The file is written **only** when a person asks for it (`emt ai
//! init`) — never at start-up: "no `ai.toml` is written at start-up, and a
//! missing file is 'no profiles', not an error".

/// The template of `ai.toml` — the bytes, as they are written.
pub const DEFAULT_AI_TOML: &str = include_str!("../templates/ai.toml");
