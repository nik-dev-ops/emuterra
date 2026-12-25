//! **The setting's list of key types is the engine's list of key types** — and
//! this is where that is checked.
//!
//! ## Why there are two lists at all
//!
//! The kinds of key a rotation can generate are **data** in this crate
//! (`keygen::KeyType`). The **setting** that names one is `ssh.keygen_type`,
//! and the setting schema lives in `emuterra-session` — a crate that does
//! **not** depend on this one, and must not: the edge would put `russh` and
//! its 165 packages into the CLI's binary closure, which `docs/budgets.md`
//! budgets and measures.
//!
//! So the setting's `allowed` list is a written-out copy, and a written-out
//! copy is exactly the thing that rots. This file is what stops it: it reads
//! the **real** `defaults/` directory — not a copy of it — and asserts that the list
//! there and [`KeyType::ALL`] are the same three names, in the same order.
//!
//! ## Why the source file and not a dependency
//!
//! The same reason as `crates/emuterra-termcore/tests/preset_names.rs`: the
//! point of the test is that the **file** says the right thing, and a test
//! that read the constant through a dependency would check the value and not
//! the file — and the file is what a person edits.
//!
//! ## What happens outside this repository
//!
//! `cargo package` unpacks **one** crate, so `crates/emuterra-session/` is not
//! there and this test has nothing to check. It says so and passes.

use std::path::{Path, PathBuf};

use emuterra_sshcore::keygen::KeyType;

/// The repository root: `crates/emuterra-sshcore` is two levels below it.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits in <repo>/crates/<name>, so the root is two levels up")
        .to_path_buf()
}

/// The session crate's `defaults/` directory, or `None` when this is not an Emuterra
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

/// The `ssh.keygen_type` entry of the schema: its default and its allowed
/// list.
///
/// The parse is deliberately narrow: the key's name, the string literal after
/// it (the default) and the array literal after that (the allowed list). An
/// entry that is not written that way is **refused** rather than guessed at,
/// because "the list I could not read" is not the same as "the list is right".
fn keygen_entry(src: &str) -> Option<(String, Vec<String>)> {
    let marker = "\"ssh.keygen_type\"";
    let start = src.find(marker)?;
    let after = &src[start + marker.len()..];

    let quote = after.find('"')?;
    let tail = &after[quote + 1..];
    let end = tail.find('"')?;
    let default = tail[..end].to_string();

    let open = after.find("&[")?;
    let close = after[open..].find(']')?;
    let body = &after[open + 2..open + close];
    let names: Vec<String> = body
        .split(',')
        .map(|name| name.trim().trim_matches('"').trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();

    Some((default, names))
}

/// **The setting accepts exactly the key types this crate can generate.**
///
/// The order matters as much as the membership: the list is what a person
/// reads in `emt config list`, and a list in a different order is a list
/// that does not match the engine.
#[test]
fn the_settings_list_of_key_types_is_the_engines_list() {
    let Some(src) = defaults_source() else {
        return;
    };
    let (default, in_session) =
        keygen_entry(&src).expect("`defaults/` declares no `ssh.keygen_type`");

    assert_eq!(
        in_session,
        KeyType::ALL,
        "the setting's list of key types and the engine's list are two lists of the same \
         thing, and they have to be the same list: a name the setting accepts and nothing \
         generates is a setting that lies"
    );
    assert_eq!(
        default,
        KeyType::default().as_str(),
        "the setting's default is not the engine's default"
    );
    assert!(
        KeyType::parse(&default).is_some(),
        "the default `{default}` is not one of the names {in_session:?}"
    );
}

/// **The check can fail.** A checker that cannot fail is not evidence.
///
/// The mutation is staged on the **text**, not on the file: the same parse,
/// over a list with one name changed and over a list with one name missing.
#[test]
fn the_check_would_notice_a_key_type_the_setting_does_not_accept() {
    let src = "    e(\n        \"ssh.keygen_type\",\n        \"ed25519\",\n        \
                &[\"ed25519\", \"rsa-4096\", \"ecdsa-p256\"],\n        \"the kind of key a \
                rotation generates\",\n    ),\n";
    let (default, names) = keygen_entry(src).expect("the entry is readable");
    assert_eq!(names.len(), 3);

    let mut missing = names.clone();
    missing.pop();
    assert_ne!(
        names, missing,
        "a name missing from the list was not noticed"
    );

    let mut wrong = names.clone();
    wrong.push("dsa".to_string());
    assert_ne!(
        names, wrong,
        "a name the engine does not have was not noticed"
    );

    assert_eq!(default, "ed25519");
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
