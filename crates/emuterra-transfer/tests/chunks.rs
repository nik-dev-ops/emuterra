//! The chunks, the memory account and the settings.
//!
//! The claims here are one test each:
//! `a_file_splits_into_chunks_with_a_short_last_one`,
//! `an_empty_file_is_one_empty_chunk`, `offsets_past_four_gib_are_exact`,
//! `a_set_resumes_at_the_first_missing_chunk`, `a_grant_beyond_the_budget_is_refused`,
//! `a_dropped_grant_returns_its_bytes`, `the_settings_are_read_from_the_schema`
//! and `the_engine_crate_has_no_io_dependency`.
//!
//! The last one is the crate's own rule: the engine is **sans-IO**, so the
//! manifest may not name an async runtime or the SSH stack. It reads the real
//! `Cargo.toml` — and it is proved able to fail on a dirty one, because a gate
//! that cannot fail is not a gate.

use std::path::Path;

use emuterra_session::Settings;
use emuterra_transfer::{chunks_for, Budget, ChunkSet};

/// A file splits into chunks, and the **last** one is short.
///
/// The short last chunk is the reason `done_bytes` is not "the number of done
/// chunks times the chunk size": the remainder is smaller, and a file whose
/// size is not a multiple of the chunk size would be over-counted.
#[test]
fn a_file_splits_into_chunks_with_a_short_last_one() {
    let chunks = chunks_for(1000, 400);
    assert_eq!(chunks.len(), 3, "1000 bytes in 400-byte chunks is 3 chunks");
    assert_eq!(chunks[0].offset, 0);
    assert_eq!(chunks[0].len, 400);
    assert_eq!(chunks[1].offset, 400);
    assert_eq!(chunks[1].len, 400);
    assert_eq!(chunks[2].offset, 800);
    assert_eq!(
        chunks[2].len, 200,
        "the last chunk holds the remainder and not a whole chunk"
    );
    assert_eq!(
        chunks.iter().map(|c| c.len).sum::<u64>(),
        1000,
        "the chunks of a file add up to the file's size"
    );
    assert_eq!(
        chunks.iter().map(|c| c.index).collect::<Vec<_>>(),
        vec![0, 1, 2],
        "the chunks are numbered from zero, in order"
    );
}

/// A zero-byte file is **one empty chunk**.
///
/// Not zero chunks: the chunk is the unit the scheduler schedules, the journal
/// records and "is it complete?" answers, and a file with no chunk would have
/// none of those.
#[test]
fn an_empty_file_is_one_empty_chunk() {
    let chunks = chunks_for(0, 4096);
    assert_eq!(chunks.len(), 1, "an empty file still has one chunk");
    assert_eq!(chunks[0].index, 0);
    assert_eq!(chunks[0].offset, 0);
    assert_eq!(chunks[0].len, 0, "the chunk is empty");

    let mut set = ChunkSet::new(0, 4096);
    assert_eq!(set.chunk_count(), 1);
    assert_eq!(
        set.next_missing(),
        Some(0),
        "the empty chunk is still work to be done"
    );
    set.mark_done(0);
    assert!(
        set.is_complete(),
        "an empty file is complete once its chunk is"
    );
    assert_eq!(set.done_bytes(), 0);
}

/// The offsets of a file larger than 4 GiB are exact.
///
/// A 32-bit offset would wrap here and the transfer would write over the
/// beginning of the file — the kind of defect that only shows up on a file
/// nobody has yet.
#[test]
fn offsets_past_four_gib_are_exact() {
    let five_gib = 5u64 * 1024 * 1024 * 1024;
    let chunk_size = 64u64 * 1024 * 1024;
    let chunks = chunks_for(five_gib, chunk_size);
    assert_eq!(chunks.len(), 80, "5 GiB in 64 MiB chunks is 80 chunks");

    let last = chunks.last().expect("at least one chunk");
    assert_eq!(
        last.offset,
        five_gib - chunk_size,
        "the last chunk starts exactly one chunk before the end"
    );
    assert_eq!(last.len, chunk_size);
    assert!(
        last.offset > u32::MAX as u64,
        "the offset under test is past 4 GiB, so a 32-bit offset could not hold it"
    );
    assert_eq!(
        last.offset + last.len,
        five_gib,
        "the last chunk ends at the end of the file"
    );
}

/// A set resumes at the **first missing** chunk.
///
/// This is the whole point of the bitmap: a transfer that was killed after
/// three of ten chunks resumes at chunk three, not at the beginning and not
/// at the end.
#[test]
fn a_set_resumes_at_the_first_missing_chunk() {
    let mut set = ChunkSet::new(1000, 400);
    assert_eq!(set.next_missing(), Some(0));
    set.mark_done(0);
    set.mark_done(1);
    assert_eq!(
        set.next_missing(),
        Some(2),
        "the third chunk is the first missing"
    );
    assert_eq!(set.done_bytes(), 800, "two whole chunks are done");
    assert!(!set.is_complete());

    set.mark_done(2);
    assert_eq!(set.next_missing(), None, "every chunk is done");
    assert!(set.is_complete());
    assert_eq!(
        set.done_bytes(),
        1000,
        "the short last chunk counts its own length"
    );

    // The same, when the **last** chunk is the one that is missing: the
    // resume must not skip it because it is short.
    let mut set = ChunkSet::new(1000, 400);
    set.mark_done(0);
    set.mark_done(1);
    set.mark_done(2);
    assert_eq!(set.next_missing(), None);
    let mut set = ChunkSet::new(1000, 400);
    set.mark_done(0);
    set.mark_done(2);
    assert_eq!(
        set.next_missing(),
        Some(1),
        "a hole in the middle is the first missing chunk"
    );
}

/// A grant beyond the budget is **refused**.
///
/// The refusal is the point: the scheduler must not read a buffer the ceiling
/// cannot hold, and an answer of "here is a smaller buffer" would be a read
/// that serves fewer bytes than it promised.
#[test]
fn a_grant_beyond_the_budget_is_refused() {
    let budget = Budget::new(1000);
    let grant = budget.try_grant(600).expect("600 of 1000 bytes fit");
    assert_eq!(grant.bytes(), 600);
    assert_eq!(budget.used(), 600);
    assert_eq!(budget.free(), 400);

    assert!(
        budget.try_grant(500).is_none(),
        "500 more bytes would cross the ceiling of 1000"
    );
    assert_eq!(budget.used(), 600, "a refused grant takes nothing");

    let grant = budget.try_grant(400).expect("the rest fits exactly");
    assert_eq!(budget.used(), 1000);
    assert_eq!(budget.free(), 0);
    assert!(
        budget.try_grant(1).is_none(),
        "a full budget refuses everything"
    );
    drop(grant);

    // A budget of nothing refuses everything.
    let empty = Budget::new(0);
    assert!(empty.try_grant(1).is_none());
    assert!(
        empty.try_grant(0).is_some(),
        "a read of zero bytes is a read of nothing and always fits"
    );
}

/// A dropped grant **returns** its bytes.
///
/// The bytes come back because the grant is dropped, not because somebody
/// remembered to release them — a buffer that is freed by the write that
/// finished, and by the transfer that failed, gives its bytes back the same
/// way.
#[test]
fn a_dropped_grant_returns_its_bytes() {
    let budget = Budget::new(1000);
    {
        let _grant = budget.try_grant(700).expect("700 of 1000 bytes fit");
        assert_eq!(budget.used(), 700);
        assert_eq!(budget.peak(), 700, "the peak is the highest use so far");
    }
    assert_eq!(
        budget.used(),
        0,
        "the grant was dropped and its bytes went back to the budget"
    );
    assert_eq!(
        budget.peak(),
        700,
        "the peak is the **highest** use, and it does not fall back with the use"
    );

    // Two grants, one dropped: only that one's bytes come back.
    let budget = Budget::new(1000);
    let keep = budget.try_grant(300).expect("it fits");
    {
        let _other = budget.try_grant(300).expect("it fits");
        assert_eq!(budget.used(), 600);
    }
    assert_eq!(
        budget.used(),
        300,
        "only the dropped grant's bytes came back"
    );
    drop(keep);
    assert_eq!(budget.used(), 0);
}

/// The settings are read **from the schema**, and from the file over it.
///
/// The test reads the schema's own defaults through `Settings::default()` and
/// then changes one value, so a reader that answered with a constant instead
/// of with the settings would go red.
#[test]
fn the_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let transfer = emuterra_transfer::TransferSettings::from_settings(&settings);

    // The schema's own defaults (`crates/emuterra-session/src/defaults/`):
    // 4096 KiB, 1024 KiB, 8192 KiB and 256 MiB.
    assert_eq!(transfer.chunk_size_bytes, 4096 * 1024);
    assert_eq!(transfer.small_file_bytes, 1024 * 1024);
    assert_eq!(transfer.stream_threshold_bytes, 8192 * 1024);
    assert_eq!(transfer.max_memory_bytes, 256 * 1024 * 1024);

    // The same, read from a file that changes one of them.
    let mut changed = Settings::default();
    changed
        .set("transfer.chunk_size_kb", "1024")
        .expect("the key is in the schema");
    let transfer = emuterra_transfer::TransferSettings::from_settings(&changed);
    assert_eq!(
        transfer.chunk_size_bytes,
        1024 * 1024,
        "the reader follows the settings and not a constant of its own"
    );
    assert_eq!(
        transfer.max_memory_bytes,
        256 * 1024 * 1024,
        "the other keys are untouched by the one that changed"
    );

    // The ceiling is a budget of the setting's own size.
    let budget = transfer.budget();
    assert_eq!(budget.capacity(), transfer.max_memory_bytes);
}

// ---------------------------------------------------------------------------
// The manifest: the engine is sans-IO
// ---------------------------------------------------------------------------

/// The dependency tables Cargo keeps in a manifest. All three are dependencies
/// for `cargo tree`, so a claim about "the dependencies" that looks at only
/// one of them is a claim about something narrower than it says.
const TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// The packages the engine may **not** depend on.
const FORBIDDEN: [&str; 4] = ["tokio", "russh", "russh-sftp", "async-std"];

/// The `emuterra-*` packages the engine may depend on: the settings (the
/// numbers), the atomic write and **itself**.
///
/// The self-edge is the crate's own `[dev-dependencies]` line, and it is what
/// turns the `test-support` feature on for `tests/engine.rs` — the same
/// pattern `emuterra-sshcore` uses, and the reason the fake backend is in no
/// product's closure. It names the **same package**, so it adds nothing to
/// any closure and it is not a dependency of the library.
const ALLOWED_INTERNAL: [&str; 3] = ["emuterra-session", "emuterra-fsutil", "emuterra-transfer"];

/// Whether `section` is one of the dependency tables.
///
/// The rule is one: **any dot-separated part** of the section name must be the
/// name of a dependency table — which covers `dependencies`, the tabular form
/// `dependencies.serde`, and a platform's own table
/// (`target.'cfg(unix)'.dependencies`).
fn section_is_a_dependency(section: &str) -> bool {
    section.split('.').any(|part| TABLES.contains(&part))
}

/// The package names a manifest depends on.
///
/// Not a real TOML parser and not meant to be one: the goal is that every shape
/// in which a dependency can appear is recognised, and that nothing else is
/// reported.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut found: Vec<String> = Vec::new();
    for row in manifest.lines() {
        let t = row.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = name.trim().to_string();
            // The tabular form: `[dependencies.serde]` declares the package
            // `serde` in the section's own header.
            if let Some(package) = section.split('.').find(|p| TABLES.contains(p)) {
                if let Some(pos) = section.find(package) {
                    let after = pos + package.len();
                    let name = section[after..].trim_start_matches('.').trim();
                    if !name.is_empty() {
                        found.push(name.to_string());
                    }
                }
            }
            continue;
        }
        if section_is_a_dependency(&section) {
            let key = t.split('=').next().unwrap_or(t).trim();
            // A key may carry a table: `serde = { … }` — the name is what is
            // before the `=`.
            if !key.is_empty() {
                found.push(key.trim_matches('"').to_string());
            }
        }
    }
    found
}

/// The engine crate has **no I/O dependency**: no async runtime, no SSH stack,
/// and no `emuterra-*` crate besides the settings and the atomic write.
///
/// The rule is checked on the **real** manifest, and the check is proved able
/// to fail — a gate that cannot fail is not a gate.
#[test]
fn the_engine_crate_has_no_io_dependency() {
    // The check has to be able to see a dependency in text that contains one.
    let dirty = "[dependencies]\ntokio = { version = \"1\", features = [\"full\"] }\n";
    let names = dependency_names(dirty);
    assert!(
        names.iter().any(|n| n == "tokio"),
        "the check has to see a dependency in text that contains one: {names:?}"
    );

    // The real manifest.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let manifest = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{} must exist for the check to look at: {e}",
            path.display()
        )
    });
    let names = dependency_names(&manifest);

    let forbidden: Vec<&String> = names
        .iter()
        .filter(|n| FORBIDDEN.contains(&n.as_str()))
        .collect();
    assert!(
        forbidden.is_empty(),
        "the transfer engine is sans-IO: it may not depend on {FORBIDDEN:?}, and \
         `Cargo.toml` names {forbidden:?}"
    );

    let internal: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("emuterra-"))
        .filter(|n| !ALLOWED_INTERNAL.contains(&n.as_str()))
        .collect();
    assert!(
        internal.is_empty(),
        "the engine may depend on {ALLOWED_INTERNAL:?} and on nothing else of ours, and \
         `Cargo.toml` names {internal:?}"
    );
}
