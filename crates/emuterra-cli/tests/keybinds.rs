//! `emt keybinds list` — the table of rebindable actions, from the shell.
//!
//! ## What is proved here
//!
//! Three claims, all of them about **bytes**:
//!
//! 1. the listing holds **every** action of the table — a binding that is
//!    missing from the listing is a binding nobody can find;
//! 2. the JSON carries the five fields a script needs — the action, the
//!    sequence in force, the default, the context and the source;
//! 3. a binding the person **moved** says so — the sequence in force is the
//!    moved one and the source is `settings`, not `default`.
//!
//! ## How the command is tested
//!
//! Through its **output**: `cmd_keybinds::output` computes the text and the
//! exit code and hands them back, and `list` prints them. A Rust test cannot
//! capture a process's stdout, and a claim about the output cannot be checked
//! by a test that cannot see it — so the command computes first and prints
//! second, and the test reads the first.
//!
//! The last test runs the **binary**, because "the command exists" is a
//! claim about the program and not about the library.

use std::path::Path;

use emuterra_cli::{cmd_keybinds, Ctx};
use emuterra_session::keybinds::KEYBINDINGS;

/// A context whose settings file is in a temporary directory.
fn a_ctx(dir: &Path) -> Ctx {
    Ctx {
        json: false,
        ssh_config: None,
        settings_path: Some(dir.join("settings.toml")),
        bookmarks_path: Some(dir.join("bookmarks.toml")),
        vault_path: Some(dir.join("vault.dat")),
        ..Default::default()
    }
}

#[test]
fn keybinds_list_prints_every_action() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = cmd_keybinds::output(&a_ctx(dir.path()));

    assert_eq!(
        out.code, 0,
        "listing the table is not a failure: {}",
        out.stderr
    );
    assert!(
        out.stderr.is_empty(),
        "there is nothing to warn about: {}",
        out.stderr
    );

    for row in KEYBINDINGS {
        assert!(
            out.stdout.contains(row.action),
            "the listing does not name the action `{}`:\n{}",
            row.action,
            out.stdout
        );
        assert!(
            out.stdout.contains(row.key),
            "the listing does not name the key `{}`:\n{}",
            row.key,
            out.stdout
        );
        assert!(
            out.stdout.contains(row.context.as_str()),
            "the listing does not name the context `{}`:\n{}",
            row.context.as_str(),
            out.stdout
        );
    }
    assert_eq!(
        out.stdout.lines().count(),
        KEYBINDINGS.len() + 1,
        "a header and one row per action:\n{}",
        out.stdout
    );
}

#[test]
fn keybinds_list_json_has_action_sequence_default_context_source() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut ctx = a_ctx(dir.path());
    ctx.json = true;
    let out = cmd_keybinds::output(&ctx);

    assert_eq!(
        out.code, 0,
        "listing the table is not a failure: {}",
        out.stderr
    );
    let json: serde_json::Value = serde_json::from_str(&out.stdout).expect("the output is JSON");
    let bindings = json["bindings"]
        .as_array()
        .expect("the JSON has a `bindings` array");
    assert_eq!(bindings.len(), KEYBINDINGS.len(), "one row per action");

    for row in bindings {
        for field in ["action", "sequence", "default", "context", "source"] {
            assert!(row.get(field).is_some(), "a row has no `{field}`: {row}");
        }
        let source = row["source"].as_str().expect("the source is a string");
        assert!(
            source == "default" || source == "settings",
            "the source is `default` or `settings`, not `{source}`"
        );
        let context = row["context"].as_str().expect("the context is a string");
        assert!(
            ["global", "window", "pane", "dialog", "files"].contains(&context),
            "the context is one of the four base ones or `files`, \
             not `{context}`"
        );
    }
}

#[test]
fn a_moved_binding_shows_source_settings() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    // The value has to be one the schema **allows**: every `*_key` is a
    // constrained enum, so a sequence outside the list is refused and the
    // default is used instead.
    std::fs::write(&path, "[ui]\nsession_browser_key = \"ctrl+shift+k\"\n")
        .expect("the file is written");

    let out = cmd_keybinds::output(&a_ctx(dir.path()));
    assert_eq!(
        out.code, 0,
        "listing the table is not a failure: {}",
        out.stderr
    );

    let moved = out
        .stdout
        .lines()
        .find(|l| l.contains("session_browser"))
        .expect("the session browser is in the listing");
    assert!(
        moved.contains("ctrl+shift+k"),
        "the sequence in force is the person's own: {moved}"
    );
    assert!(
        moved.contains("ctrl+shift+s"),
        "and the default is beside it: {moved}"
    );
    assert!(
        moved.contains("settings"),
        "and the source says where it came from: {moved}"
    );

    // Every other row is still the default.
    for line in out.stdout.lines() {
        if line.contains("session_browser") || line.starts_with("ACTION") {
            continue;
        }
        assert!(
            line.trim_end().ends_with("default"),
            "a binding that was not written down is the default: {line}"
        );
    }
}

#[test]
fn the_command_exists_in_the_binary() {
    // The library half is proved above; this is the claim that the **program**
    // has the command `keybinds list` and the alias `ls` beside
    // it.
    let out = crate::test_profile::cli()
        .args(["keybinds", "list", "--help"])
        .output()
        .expect("the binary runs");
    assert!(
        out.status.success(),
        "`emt keybinds list --help` has to exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("list"), "the help names the command: {text}");

    let out = crate::test_profile::cli()
        .args(["keybinds", "ls", "--help"])
        .output()
        .expect("the binary runs");
    assert!(
        out.status.success(),
        "`emt keybinds ls` is an alias and has to work: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// -- the export and the import ----------------------------

/// The export and the import **round trip**: what is exported is imported
/// back, and the bindings are the same.
///
/// The claim is about the **values in force**, not about the bytes: the file
/// the import writes holds the values, and the table reads them back.
#[test]
fn export_then_import_round_trips_the_bindings() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    // A person who moved two bindings.
    std::fs::write(
        &path,
        "[terminal]\nquit_key = \"ctrl+shift+q\"\n\n[ui]\nhelp_key = \"ctrl+alt+h\"\n",
    )
    .expect("the file is written");

    let exported = dir.path().join("bindings.toml");
    let out = cmd_keybinds::export_output(&a_ctx(dir.path()), Some(&exported));
    assert_eq!(out.code, 0, "the export works: {}", out.stderr);
    let text = std::fs::read_to_string(&exported).expect("the exported file");
    assert!(
        text.contains("ctrl+shift+q"),
        "the export holds the sequence in force: {text}"
    );
    assert!(
        text.contains("[terminal]"),
        "the export is in settings.toml's shape: {text}"
    );
    // **The binding keys only**: no other key of the schema is in the file.
    assert!(
        !text.contains("font_family"),
        "the export holds the binding keys only: {text}"
    );

    // The import, into a **different** settings file.
    let other = tempfile::tempdir().expect("a temp dir");
    let out = cmd_keybinds::import_output(&a_ctx(other.path()), &exported);
    assert_eq!(out.code, 0, "the import works: {}", out.stderr);

    let before = cmd_keybinds::rows(&a_ctx(dir.path())).expect("the rows of the first file");
    let after = cmd_keybinds::rows(&a_ctx(other.path())).expect("the rows of the second file");
    assert_eq!(before.len(), after.len(), "both files hold the same table");
    for (a, b) in before.iter().zip(after.iter()) {
        assert_eq!(
            a.sequence, b.sequence,
            "the binding of `{}` did not round trip",
            a.action
        );
    }
}

/// An import with **one bad sequence** writes **nothing**.
///
/// A half-written set of bindings is worse than none: the person's `Ctrl+Q`
/// would be the new one and their `Ctrl+Shift+T` would still be the old one,
/// and nothing would say so.
#[test]
fn an_import_with_one_bad_sequence_writes_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    let bad = dir.path().join("bad.toml");
    std::fs::write(
        &bad,
        "[terminal]\nquit_key = \"ctrl+shift+q\"\n\n[ui]\nhelp_key = \"not a sequence\"\n",
    )
    .expect("the file is written");

    let out = cmd_keybinds::import_output(&a_ctx(dir.path()), &bad);
    assert_ne!(out.code, 0, "the import is refused: {}", out.stdout);
    assert!(
        out.stderr.contains("not a sequence"),
        "and it says why: {}",
        out.stderr
    );
    assert!(
        !path.exists(),
        "and nothing was written: {}",
        path.display()
    );
}

/// An import with a key that is **not a binding** is refused.
#[test]
fn an_import_with_a_non_binding_key_is_refused() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    let bad = dir.path().join("bad.toml");
    std::fs::write(&bad, "[terminal]\nfont_family = \"Inter\"\n").expect("the file is written");

    let out = cmd_keybinds::import_output(&a_ctx(dir.path()), &bad);
    assert_ne!(out.code, 0, "the import is refused: {}", out.stdout);
    assert!(
        out.stderr.contains("not a binding key"),
        "and it says why: {}",
        out.stderr
    );
    assert!(
        !path.exists(),
        "and nothing was written: {}",
        path.display()
    );
}
