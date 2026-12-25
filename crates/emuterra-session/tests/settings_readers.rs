//! Every schema key has a reader — **a grep, not a key count**.
//!
//! ## The defect this exists for
//!
//! The Settings page renders a control for **every** key of the schema, and a
//! key that no product code reads is a control that lies: the person moves it,
//! the value is validated, stored, described in the reference — and nothing
//! changes. F-04 wired or removed thirteen such keys/11, the colour plan kept
//! four more with the honest sentence "This build does not read the value", and
//! the count pin proved only that the schema and the generated page had the
//! same number of rows. A key count cannot see a dead key; this grep can.
//!
//! ## What counts as a reader
//!
//! The key's literal — `"<key>"` — in any `crates/*/src/**/*.rs`, **after**
//! comments are stripped, and **outside** the files whose only job is to name
//! keys rather than to read their values:
//!
//! * `emuterra-session/src/defaults/` — the schema itself, which holds every
//!   literal by construction;
//! * `emuterra-session/src/sections.rs` and `emuterra-ui/src/setting_labels.rs`
//!   — the filing tables, which **place** a key in a section and a box;
//! * `emuterra-session/src/colour.rs` — the colour inventory, which lists the
//!   keys the picker opens on and reads none of their values.
//!
//! Those are the same four exclusions `docs/guide/gen-settings-reference.py`
//! documents for its "named in the sources" column; this test simply refuses
//! to let a comment or a filing table pass as a reader, which is what the
//! reference's own doc calls "an upper bound on read, not a proof of it".
//!
//! ## The open list
//!
//! A key with no reader is named in `OPEN_WITHOUT_A_READER`. The list is
//! **not** a waiver: a key on it gets a reader or is retired. The open list is
//! empty; a newly dead key fails this check. The list may only ever **shrink**.

use std::path::{Path, PathBuf};

/// All sixteen keys from the audit now have readers or have been retired.
/// This stays empty so any newly dead settings key fails the gate.
const OPEN_WITHOUT_A_READER: &[&str] = &[];

/// The files that **name** keys as their whole job; a literal only inside them
/// is not a reader. The same four the generated reference excludes, for the
/// same reasons, and `defaults.rs` because the schema holds every key (the
/// session crate's `defaults/` directory is skipped whole in `collect`).
const DECLARATION_FILES: &[&str] = &[
    "defaults.rs",
    "sections.rs",
    "setting_labels.rs",
    "colour.rs",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .to_path_buf()
}

/// Removes `//` and `/* … */` (nested) comments, keeps string literals.
///
/// The scanner walks bytes with three states — code, line comment, block
/// comment — and inside code it skips over character and string literals so a
/// `//` inside `"https://…"` is not read as a comment. Raw strings (`r"…"`,
/// `r#"…"#`) are handled with their delimiter count. Doc comments are
/// comments: a key named in a doc comment is not read by anybody.
fn strip_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < b.len() {
        if depth > 0 {
            if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
                depth += 1;
                i += 2;
                continue;
            }
            if b[i] == b'*' && i + 1 < b.len() && b[i + 1] == b'/' {
                depth -= 1;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        match b[i] {
            b'/' if i + 1 < b.len() && b[i + 1] == b'/' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < b.len() && b[i + 1] == b'*' => {
                depth += 1;
                i += 2;
            }
            b'"' => {
                // A normal string: copy it out verbatim, ends at the closing
                // quote that is not escaped.
                out.push('"');
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        out.push('\\');
                        if i + 1 < b.len() {
                            out.push(b[i + 1] as char);
                        }
                        i += 2;
                        continue;
                    }
                    if b[i] == b'"' {
                        out.push('"');
                        i += 1;
                        break;
                    }
                    out.push(b[i] as char);
                    i += 1;
                }
            }
            b'r' if i + 1 < b.len() && (b[i + 1] == b'"' || b[i + 1] == b'#') => {
                // A raw string: `r"…"`, `r#"…"#`, `r##"…"##` … — the number of
                // hashes is the terminator to look for.
                let mut hashes = 0usize;
                let mut j = i + 1;
                while j < b.len() && b[j] == b'#' {
                    hashes += 1;
                    j += 1;
                }
                if j >= b.len() || b[j] != b'"' {
                    out.push('r');
                    i += 1;
                    continue;
                }
                j += 1;
                let mut end = j;
                loop {
                    if end >= b.len() {
                        break;
                    }
                    if b[end] == b'"' {
                        let mut k = 0usize;
                        while k < hashes && end + 1 + k < b.len() && b[end + 1 + k] == b'#' {
                            k += 1;
                        }
                        if k == hashes {
                            end += 1 + hashes;
                            break;
                        }
                    }
                    end += 1;
                }
                out.push_str(&src[i..end]);
                i = end;
            }
            b'\'' => {
                // A char literal is `'x'` or `'\x'` — and a bare `'` is
                // usually a **lifetime**, `'static` being the commonest. So
                // the quote is consumed as a literal only when it really
                // closes: one character (or an escape) and then `'`.
                let is_char_lit = |j: usize| -> Option<usize> {
                    // Returns the index just past the closing quote.
                    if j + 1 >= b.len() {
                        return None;
                    }
                    if b[j + 1] == b'\\' {
                        // `'\n'`, `'\''`, `'\\'`, `'\u{…}'` — walk the escape.
                        let mut k = j + 2;
                        if k < b.len() && b[k] == b'u' {
                            while k < b.len() && b[k] != b'\'' {
                                k += 1;
                            }
                        } else {
                            k += 1;
                        }
                        if k < b.len() && b[k] == b'\'' {
                            return Some(k + 1);
                        }
                        return None;
                    }
                    if j + 2 < b.len() && b[j + 2] == b'\'' {
                        return Some(j + 3);
                    }
                    None
                };
                match is_char_lit(i) {
                    Some(end) => {
                        out.push_str(&src[i..end]);
                        i = end;
                    }
                    None => {
                        out.push('\'');
                        i += 1;
                    }
                }
            }
            c => {
                out.push(c as char);
                i += 1;
            }
        }
    }
    out
}

/// Every `crates/*/src/**/*.rs` that is not a declaration file, comments
/// already stripped.
fn product_sources() -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let crates = repo_root().join("crates");
    for crate_dir in std::fs::read_dir(&crates)
        .unwrap_or_else(|e| panic!("the workspace's crates directory is readable: {e}"))
    {
        let crate_dir = crate_dir.expect("a crate entry").path();
        let src = crate_dir.join("src");
        if !src.is_dir() {
            continue;
        }
        collect(&src, &mut files);
    }
    files
}

fn collect(dir: &Path, files: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).expect("a source directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            // The schema is a directory since the split: it holds
            // every key, so like the old `defaults.rs` it is not a reader.
            let is_schema_dir = path.file_name().is_some_and(|n| n == "defaults")
                && path
                    .components()
                    .any(|c| c.as_os_str() == "emuterra-session");
            if !is_schema_dir {
                collect(&path, files);
            }
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if DECLARATION_FILES.contains(&name) {
                continue;
            }
        }
        let text = std::fs::read_to_string(&path).expect("a Rust source is UTF-8");
        files.push((path.clone(), strip_comments(&text)));
    }
}

/// A gate: a schema key is either read by
/// product code or **named here as an open defect** — and a key that gains a
/// reader while staying on the open list fails too, so the list can only
/// shrink.
#[test]
fn every_schema_key_has_a_reader_or_a_named_defect() {
    let sources = product_sources();
    assert!(
        sources.len() > 300,
        "the grep found {} source files — it is reading the workspace, not one crate",
        sources.len()
    );
    let mut read = 0usize;
    let mut open = 0usize;
    let mut newly_dead: Vec<String> = Vec::new();
    for spec in emuterra_session::defaults::SPECS {
        let needle = format!("\"{}\"", spec.key);
        let hits: Vec<&PathBuf> = sources
            .iter()
            .filter(|(_, body)| body.contains(&needle))
            .map(|(path, _)| path)
            .collect();
        if !hits.is_empty() {
            read += 1;
            assert!(
                !OPEN_WITHOUT_A_READER.contains(&spec.key),
                "`{}` has a reader ({}), and is still on the open list: the list only shrinks",
                spec.key,
                hits[0].display(),
            );
        } else if OPEN_WITHOUT_A_READER.contains(&spec.key) {
            open += 1;
        } else {
            newly_dead.push(spec.key.to_string());
        }
    }
    assert!(
        newly_dead.is_empty(),
        "these settings are shown as controls and read by **nothing**: {}\n\
         a new dead key is a control that lies — wire it or retire it, so that \
         the open list shrinks rather than grows",
        newly_dead.join(", "),
    );
    // Every name on the open list is a real schema key: the list cannot
    // outlive the thing it names.
    for key in OPEN_WITHOUT_A_READER {
        assert!(
            emuterra_session::defaults::spec_for(key).is_some(),
            "`{key}` is on the open list and is not in the schema any more",
        );
    }
    assert_eq!(
        read + open,
        emuterra_session::defaults::SPECS.len(),
        "the two arms must cover every key of the schema",
    );
}

/// The scanner is the test, so the scanner is proved here: a key named only
/// in a comment is **not** read, and a key inside a string with `//` in it is
/// not a comment in disguise. The fakes wear the section `zz`, which the
/// named-keys gate does not know and does not claim: they are scanner input,
/// not settings.
#[test]
fn the_scanner_sees_comments_and_not_strings() {
    // A doc comment, a line comment and a block comment — the quoted key
    // inside each of them must not survive the strip.
    let src = "// \"zz.dead_bg\"\n/// \"zz.dead_bg2\"\n/* \"zz.dead_bg3\" */\n";
    let kept = strip_comments(src);
    for key in ["zz.dead_bg", "zz.dead_bg2", "zz.dead_bg3"] {
        assert!(
            !kept.contains(&format!("\"{key}\"")),
            "a comment naming `{key}` survived as code",
        );
    }
    // A URL in a string is not a comment: the text after `//` stays.
    let src = "let u = \"https://example.com/a\"; // \"zz.dead_bg\"\n";
    let kept = strip_comments(src);
    assert!(
        kept.contains("https://example.com/a"),
        "the scanner read a URL's slashes as a comment and ate the string"
    );
    assert!(
        !kept.contains("\"zz.dead_bg\""),
        "a trailing comment still reached the strip"
    );
    // A real call survives.
    let src = "s.get_str(\"ui.theme\") // \"ui.theme\" again\n";
    let kept = strip_comments(src);
    assert!(
        kept.contains("\"ui.theme\""),
        "the code's own literal did not survive"
    );
    // Nested block comments and the raw-string form. The raw string is
    // `r#"…"#`: its content survives whole, the block comment around the
    // fake key does not.
    let src = "/* a /* nested */ still a comment \"zz.dead_bg4\" */\nlet r = r#\"raw \"zz.notdead\" \"# text\n";
    let kept = strip_comments(src);
    assert!(
        !kept.contains("zz.dead_bg4"),
        "a key inside a nested block comment survived"
    );
    assert!(
        kept.contains("r#\"raw \"zz.notdead\" \"#"),
        "the raw string was not copied out whole: {kept:?}"
    );
}
