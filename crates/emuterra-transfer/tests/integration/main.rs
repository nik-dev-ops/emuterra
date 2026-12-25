// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../adaptive.rs"]
mod adaptive;
#[path = "../chunks.rs"]
mod chunks;
#[path = "../compare.rs"]
mod compare;
#[path = "../dircache.rs"]
mod dircache;
#[path = "../engine.rs"]
mod engine;
#[path = "../journal.rs"]
mod journal;
#[path = "../restore.rs"]
mod restore;
#[path = "../retry_rate.rs"]
mod retry_rate;
#[path = "../sweep.rs"]
mod sweep;
#[path = "../textdiff.rs"]
mod textdiff;
#[path = "../verify.rs"]
mod verify;
#[path = "../verify_wire.rs"]
mod verify_wire;
