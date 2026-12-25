//! **The scrollback's numbers are the same in both places** — and this is where
//! that is checked.
//!
//! ## Why there are two lists at all
//!
//! The scrollback's shape — how many lines the history keeps, how many of the
//! newest ones stay as plain rows, how many lines one compressed block holds
//! and how many lines stay in memory — is **data** in this crate
//! (`scrollback::DEFAULT_HOT_LINES` and the two beside it), and it is a
//! **setting** in `emuterra-session` (`terminal.scrollback_hot_lines` and the
//! two beside it).
//!
//! `emuterra-session` does **not** depend on this crate, and must not: the
//! edge would put `vte`, `regex`, `miniz_oxide` and `unicode-width` into the
//! **CLI's** closure, which `docs/budgets.md` budgets and measures. So the
//! schema's defaults are a written-out copy of this crate's constants — and a
//! written-out copy is exactly the thing that rots.
//!
//! ## The check
//!
//! It reads the **real** `defaults.rs` — not a copy of it — and asserts that
//! the four numbers there and the four constants here are the same. The same
//! arrangement as `tests/preset_names.rs`, for the same reason.
//!
//! ## What happens outside this repository
//!
//! `cargo package` unpacks **one** crate, so `crates/emuterra-session/` is not
//! there and this test has nothing to check. It says so and passes — a missing
//! neighbour is not a defect of this crate, and a panic would break somebody
//! else's `cargo test`.

use std::path::{Path, PathBuf};

use emuterra_termcore::{DEFAULT_BLOCK_LINES, DEFAULT_HOT_LINES, DEFAULT_MEMORY_LINES};

/// The repository root: `crates/emuterra-termcore` is two levels below it.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits in <repo>/crates/<name>, so the root is two levels up")
        .to_path_buf()
}

/// The session crate's `defaults.rs`, or `None` when this is not an Emuterra
/// check-out.
fn defaults_source() -> Option<String> {
    let p = repo_root().join("crates/emuterra-session/src/defaults");
    match read_session_defaults(&p) {
        Ok(text) => Some(text),
        Err(e) => {
            if repo_root().join("Cargo.toml").exists() {
                panic!(
                    "`{}` must exist for this test to have anything to check ({e})",
                    p.display()
                );
            }
            eprintln!(
                "skipping: `{}` is not here — this is not an Emuterra check-out",
                p.display()
            );
            None
        }
    }
}

/// The default the schema gives a key.
///
/// The source is parsed for the **call** that writes the key: the schema is a
/// table of `i("key", "default", …)` and `s("key", "default", …)` calls, and
/// the number is the second argument of the one whose first argument is the
/// key.
fn schema_default(source: &str, key: &str) -> Option<String> {
    // The key is written as the first argument of the call, and the default
    // is the second — with a line break and some spaces between them, so the
    // two are found by the key and not by the shape of the call.
    let needle = format!("\"{key}\",");
    let at = source.find(&needle)? + needle.len();
    let rest = source[at..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// The four numbers are the same in both places.
#[test]
fn the_scrollback_defaults_are_the_same_in_the_schema_and_in_the_engine() {
    let Some(source) = defaults_source() else {
        return;
    };
    for (key, engine) in [
        ("terminal.scrollback_hot_lines", DEFAULT_HOT_LINES),
        ("terminal.scrollback_block_lines", DEFAULT_BLOCK_LINES),
        ("terminal.scrollback_spill_lines", DEFAULT_MEMORY_LINES),
    ] {
        let schema =
            schema_default(&source, key).unwrap_or_else(|| panic!("the schema must carry `{key}`"));
        assert_eq!(
            schema.parse::<usize>().ok(),
            Some(engine),
            "`{key}` is {schema} in the schema and {engine} in the engine — the two \
             must be the same number, or the schema and the program disagree about \
             what a session does"
        );
    }
}

/// The schema **has** the three keys.
///
/// A key that is missing from the schema is a setting nobody can set, and the
/// engine's constant would then be the only place the number exists.
#[test]
fn the_schema_carries_the_three_keys_the_task_added() {
    let Some(source) = defaults_source() else {
        return;
    };
    for key in [
        "terminal.scrollback_hot_lines",
        "terminal.scrollback_block_lines",
        "terminal.scrollback_spill_dir",
    ] {
        assert!(
            source.contains(&format!("\"{key}\"")),
            "the schema must carry `{key}`"
        );
    }
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}
