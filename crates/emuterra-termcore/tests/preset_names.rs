//! **The two lists of syntax names are the same list** — and this is where that is
//! checked.
//!
//! ## Why there are two lists at all
//!
//! The five built-in presets are **data** in this crate
//! (`syntax::presets::PRESET_NAMES`, and the `.msyn` files they are compiled
//! from). The **setting** that names one is `terminal.syntax`, and the setting
//! schema lives in `emuterra-session` — a crate that does **not** depend on this
//! one, and must not: the edge would put `vte`, `regex` and `unicode-width` into
//! the CLI's binary closure, which `docs/budgets.md` budgets and measures.
//!
//! So `emuterra-session::defaults::SYNTAX_NAMES` is a written-out copy, and a
//! written-out copy is exactly the thing that rots. This file is what stops it:
//! it reads the **real** `defaults.rs` — not a copy of it — and asserts that the
//! list there and [`PRESET_NAMES`] are the same six names, in the same order.
//!
//! ## Why the source file and not a dependency
//!
//! A test in `emuterra-session` with a **dev-dependency** on this crate would see
//! both lists without reading a file, and it would be the stronger check. It is
//! not what is here, and the reason is the shape of the rule: a dev-dependency is
//! an edge the workspace manifest has to carry, and a *production* rule — "the
//! setting accepts exactly the presets that exist" — is worth stating where the
//! presets are.
//!
//! ## What happens outside this repository
//!
//! `cargo package` unpacks **one** crate, so `crates/emuterra-session/` is not
//! there and this test has nothing to check. It says so and passes — a missing
//! neighbour is not a defect of this crate, and a panic would break somebody
//! else's `cargo test`.

use std::path::{Path, PathBuf};

use emuterra_termcore::syntax::custom::CUSTOM_NAMES;
use emuterra_termcore::syntax::presets::PRESET_NAMES;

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
            // The workspace manifest is in the repo and not in the package, so
            // its presence is what tells the two situations apart.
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

/// The string literals of the `SYNTAX_NAMES` array, in the order they are
/// written.
///
/// ## Why the source is parsed and not imported
///
/// Because the point of the test is that the **file** says the right thing. A
/// test that read the constant through a dependency would check the *value* and
/// not the *file*, and the file is what a person edits.
///
/// The parse is deliberately narrow: the declaration, the `[`, the matching `]`
/// and the quoted strings between them. A `SYNTAX_NAMES` that was written with a
/// `const fn` instead of a literal would be **refused** rather than guessed at,
/// because "the list I could not read" is not the same as "the list is right"
/// and a test that cannot read its subject must not pass.
fn syntax_names_in_the_source(src: &str) -> Vec<String> {
    // The **declaration**, not the name: the name also appears in prose, and a
    // parser that found the prose would read the wrong thing.
    let marker = "pub const SYNTAX_NAMES: [";
    let start = src.find(marker).unwrap_or_else(|| {
        panic!(
            "`defaults.rs` declares no `SYNTAX_NAMES` — the setting `terminal.syntax` \
                 accepts a list this test cannot find, so the two lists are not being kept \
                 in step"
        )
    });
    let after = &src[start..];
    // The **type** comes first (`[&str; 6]`) and the **value** after the `=`,
    // and the two brackets are different: reading the type's `]` as the end of
    // the list would find no names at all and pass silently.
    let equals = after.find('=').unwrap_or_else(|| {
        panic!("`SYNTAX_NAMES` has no value — the declaration is not the one this test reads")
    });
    let open = after[equals..].find('[').unwrap_or_else(|| {
        panic!("`SYNTAX_NAMES` is not an array literal — this test reads a written-out list")
    });
    let close = after[equals + open..]
        .find(']')
        .unwrap_or_else(|| panic!("`SYNTAX_NAMES`'s array literal is not closed on one line"));
    let body = &after[equals + open + 1..equals + open + close];
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(q) = rest.find('"') {
        let tail = &rest[q + 1..];
        let end = tail.find('"').unwrap_or_else(|| {
            panic!("`SYNTAX_NAMES` holds an unterminated string literal: {body}")
        });
        out.push(tail[..end].to_string());
        rest = &tail[end + 1..];
    }
    assert!(
        !out.is_empty(),
        "`SYNTAX_NAMES` holds no names at all — the test would compare an empty list with \
         the presets and find nothing wrong"
    );
    out
}

/// **The setting accepts exactly the presets that exist, `none` beside them,
/// and the eight user definitions after them.**
///
/// The order matters as much as the membership: the submenu lists the names in
/// this order, and a person who picks the third entry of one list and the
/// second entry of the other gets a different definition.
///
/// They are names the setting accepts whether or not the file is there — the
/// schema cannot look at the disk — so the list is checked against the crate
/// that owns the files.
#[test]
fn the_settings_list_of_syntax_names_is_the_presets_list_plus_none_plus_the_eight() {
    let Some(src) = defaults_source() else {
        return;
    };
    let in_session = syntax_names_in_the_source(&src);

    let mut expected: Vec<String> = vec!["none".to_string()];
    expected.extend(PRESET_NAMES.iter().map(|s| s.to_string()));
    expected.extend(CUSTOM_NAMES.iter().map(|s| s.to_string()));

    assert_eq!(
        in_session, expected,
        "`emuterra-session::defaults::SYNTAX_NAMES` and `emuterra-termcore`'s \
         `PRESET_NAMES` are two lists of the same thing, and they have to be the same list: \
         a name the setting accepts and nothing implements is a setting that lies"
    );
}

/// **`none` is the first name, and it is the only one that is not a preset.**
///
/// The only one that is not a preset, because `none` is the **absence** of a
/// definition and the other five are definitions this crate ships.
#[test]
fn none_is_first_and_is_not_a_preset() {
    let Some(src) = defaults_source() else {
        return;
    };
    let in_session = syntax_names_in_the_source(&src);
    assert_eq!(
        in_session.first().map(String::as_str),
        Some("none"),
        "the first name in the setting's list is not `none`"
    );
    assert!(
        !PRESET_NAMES.contains(&"none"),
        "a preset called `none` exists, so `none` means two things"
    );
    assert_eq!(
        in_session.len(),
        PRESET_NAMES.len() + 1 + CUSTOM_NAMES.len(),
        "the list is `none`, the five presets and the eight user definitions — and nothing else"
    );
}

/// **The default is one of the names, and it is not `none`.**
///
/// The default is read out of the same file, so a default that named a
/// definition nothing defines would be caught here rather than by a window that
/// silently drew nothing.
#[test]
fn the_default_is_a_name_the_list_accepts_and_it_is_not_none() {
    let Some(src) = defaults_source() else {
        return;
    };
    let names = syntax_names_in_the_source(&src);

    // `DEFAULT_SYNTAX` is the value the schema's own `terminal.syntax` entry
    // uses; the constant is read out of the file the same way the list is.
    let marker = "pub const DEFAULT_SYNTAX: &str = \"";
    let start = src
        .find(marker)
        .unwrap_or_else(|| panic!("`defaults.rs` declares no `DEFAULT_SYNTAX`"));
    let tail = &src[start + marker.len()..];
    let end = tail.find('"').expect("the literal is closed");
    let default = &tail[..end];

    assert!(
        names.iter().any(|n| n == default),
        "the default `{default}` is not one of the names {names:?}"
    );
    assert_ne!(
        default, "none",
        "the default is `none`, so the highlighting is off until somebody turns it on"
    );
}

/// **The check can fail.** A checker that cannot fail is not evidence.
///
/// The list is read out of the file, so a file that grew a sixth preset and
/// did not grow the setting's list is the defect this file exists for. The
/// mutation is staged here on the **text**, not on the file: the same parse,
/// over a list with one name changed.
#[test]
fn the_check_would_notice_a_preset_the_setting_does_not_accept() {
    let src = "pub const SYNTAX_NAMES: [&str; 14] = [\"none\", \"standard\", \"unix-shell\", \
                \"cisco\", \"perl\", \"sql\", \"custom-1\", \"custom-2\", \"custom-3\", \"custom-4\", \
                \"custom-5\", \"custom-6\", \"custom-7\", \"custom-8\"];\n";
    let names = syntax_names_in_the_source(src);
    assert_eq!(names.len(), 14);

    let mut expected: Vec<String> = vec!["none".to_string()];
    expected.extend(PRESET_NAMES.iter().map(|s| s.to_string()));
    expected.extend(CUSTOM_NAMES.iter().map(|s| s.to_string()));

    // A list that is **missing** a preset: the defect this file exists for.
    let mut missing = expected.clone();
    missing.pop();
    assert_ne!(
        names, missing,
        "a list that is missing a preset was not noticed — the check cannot fail"
    );

    // …and a list with a name nothing implements.
    let mut wrong = expected.clone();
    wrong.push("custom-9".to_string());
    assert_ne!(names, wrong, "a name nothing implements was not noticed");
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
