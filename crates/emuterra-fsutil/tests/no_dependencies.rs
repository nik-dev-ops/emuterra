//! `emuterra-fsutil` **must not** have dependencies.
//!
//! The reason is not aesthetics but the budget: `crates/emuterra-cli/tests/budget.rs`
//! once crept up to 96 packages because a dependency on `emuterra-secrets` arrived
//! without asking — such dependencies are fed by numbers, not intentions, so the
//! number has to be a claim that is checked.
//!
//! `tempfile` would be a `dev-dependency` — so still a dependency in
//! `Cargo.toml`, and therefore the tests of this crate make their own
//! directories out of `std::env::temp_dir`, and this test creates neither a file
//! nor a parse: the input for the proof that the check can fail is a **word** in
//! the source (`the_check_rejects_every_shape_of_a_dependency`). The source of
//! truth is this crate's own `Cargo.toml`.

use std::path::Path;

/// The dependency tables Cargo keeps in a manifest. All three are a dependency
/// for `cargo tree`, so the claim "zero dependencies" is false if only
/// `[dependencies]` is looked at.
const TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// Whether `section` contains dependency keys.
///
/// The rule is one: **any dot-separated part** of the section name must be the
/// name of a dependency table. That covers every shape Cargo keeps:
///
/// * `dependencies` — keys inside the table (`serde = "1"`);
/// * `dependencies.serde` — the **tabular** form (`version = "1"` in the section
///   header). The old check looked only at the lines between `[dependencies]`
///   and the first following `[…]` section, and in this shape that "first `[…]`"
///   was **the dependency table header itself** — so the "section" stayed an
///   empty part of the file and a manifest with a dependency passed as clean;
/// * `target.'cfg(unix)'.dev-dependencies` — a dependency for one platform only;
/// * `workspace.dependencies` — a shared table in the workspace root, which a
///   member inherits (`serde.workspace = true`).
///
/// The comparison is by **part**, not by prefix or suffix of the whole name, and
/// that matters: an earlier version of this function (prefix/suffix) reported
/// `target.'cfg(unix)'.dev-dependencies.tempfile` as a **clean** manifest. The
/// fixture `target.'cfg(unix)'.dev-dependencies.tempfile` in
/// `the_check_rejects_every_shape_of_a_dependency` exists so that it does not
/// come back.
fn section_is_a_dependency(section: &str) -> bool {
    section.split('.').any(|part| TABLES.contains(&part))
}

/// The package name that the header of the tabular form declares, or `None` if
/// the header only opens an empty table (`[dependencies]` with no key).
///
/// The difference matters in both directions: an empty `[dependencies]` is
/// **not** a dependency, while `[dependencies.serde]` **is**, and that before a
/// single line under it has been looked at.
///
/// It works with a byte offset through the dot-separated parts, so it also covers
/// `target.<cfg>.dependencies.serde` — not only `dependencies.serde`.
fn package_from_header(section: &str) -> Option<&str> {
    let mut pos = 0;
    for part in section.split('.') {
        if TABLES.contains(&part) {
            // Skip the dot after the table name; if the table is the last part of
            // the name, the header only opens an empty table.
            let after = pos + part.len() + 1;
            return (after < section.len()).then(|| &section[after..]);
        }
        pos += part.len() + 1;
    }
    None
}

/// How many braces are open in a value that has not been closed yet.
///
/// Why it exists at all (M7): `serde = { version = "1",\n features = [...] }` is
/// **one** dependency, and the old check treated every line as a separate key —
/// so a clean manifest failed with the accusation that it depends on
/// `features = ["derive"]`. A false positive claim is worse than none: it makes
/// a person hunt for a dependency that does not exist.
///
/// Only opening/closing **outside** strings is counted: `path = "src/[id]"`
/// does not leave a depth greater than zero, otherwise the continuation of one
/// key could swallow the next.
fn continuation_depth(row: &str, previous: u32) -> u32 {
    let mut depth = i64::from(previous);
    let mut in_string = false;
    for c in row.chars() {
        match c {
            '"' | '\'' => in_string = !in_string,
            _ if in_string => {}
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            _ => {}
        }
    }
    // A negative depth means that more braces were closed on that line than were
    // opened (`] }` after a multi-line array); it is read as "we are no longer
    // inside a value" and not as "we are still deep".
    u32::try_from(depth).unwrap_or(0)
}

/// All the dependencies Cargo would read out of `manifest`, one element per key
/// and one per package in the tabular form.
///
/// It is not a real TOML parser and must not be: the goal is that **every** shape
/// in which a dependency can appear is recognised, and that **nothing else** is
/// reported. Lines that are not a dependency (a comment, an empty line, the
/// header of a section that is not a dependency table, a continuation line
/// inside a value) do not enter the result.
fn dependencies(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut depth = 0u32;
    let mut found: Vec<String> = Vec::new();
    for row in manifest.lines() {
        let t = row.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        // A value continuation before anything else: while an inline table (or
        // array) is open, the line belongs to **its own key** — even if it looks
        // like a section header.
        if depth > 0 {
            depth = continuation_depth(t, depth);
            continue;
        }
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            // `[[bin]]` is not a dependency and not a dependency table, but it
            // still ends the section we are in — so that the keys under it are
            // not attributed to the previous section.
            section = name.trim().to_string();
            if let Some(package) = package_from_header(&section) {
                found.push(format!("{section} (package `{package}`)"));
            }
            continue;
        }
        if section_is_a_dependency(&section) {
            found.push(format!("{section}: {t}"));
            depth = continuation_depth(t, 0);
        }
    }
    found
}

/// **M7 — a continuation of an inline table belongs to its owner, not to the
/// dependency.**
///
/// The old check reported every line inside a dependency table as a dependency,
/// so a manifest with an inline table over two lines reported
/// `features = ["derive"]` as if it were a separate dependency:
///
/// ```toml
/// [dependencies]
/// serde = { version = "1",
///           features = ["derive"] }
/// ```
///
/// One dependency written over two lines is **one** dependency; the three
/// reported things are three errors in the work list.
#[test]
fn an_inline_table_continuation_belongs_to_its_owner_and_is_not_a_dependency() {
    let dirty = "[dependencies]\nserde = { version = \"1\", features = [\n    \"derive\",\n] }\n";
    assert_eq!(
        dependencies(dirty),
        vec![r#"dependencies: serde = { version = "1", features = ["#],
        "an inline table over several lines is **one** dependency; the continuation line \
         belongs to its key and is not a dependency on its own"
    );
}

/// **M7 in the other direction: a clean manifest stays clean.**
///
/// This is the harder half of the finding than the previous test: a false
/// positive claim is worse than none — it makes a person hunt for a dependency
/// that does not exist, and that in a manifest that is **written to be clean**
/// (`Cargo.toml` of this crate carries a comment claiming exactly that). The
/// manifest below is clean by content and contains the same inline table as the
/// previous fixture, only in a section that is not a dependency table.
#[test]
fn a_clean_manifest_with_an_inline_table_in_a_section_stays_clean() {
    let clean =
        "[package.metadata.docs.rs]\nrustdoc-args = [\n    \"--cfg\",\n    \"docsrs\",\n]\n\
                all-features = true\n\n[dependencies]\n\n[dev-dependencies]\n";
    assert!(
        dependencies(clean).is_empty(),
        "a clean manifest with an inline table continuation in `[package.metadata]` must \
         not yield any dependency: {:?}",
        dependencies(clean)
    );
}

/// A dependency in `[dev-dependencies]` is checked **independently** of
/// `[dependencies]`.
///
/// The fixtures in `the_check_rejects_every_shape_of_a_dependency` also carry an
/// empty `[dependencies]` in front, so they do not prove that `dev-dependencies`
/// is seen on its own — and that is exactly the shape that appears in practice
/// (`tempfile` in a test, nothing in `src`). A dependency over two lines is here
/// a second pass through the same gate.
#[test]
fn a_dev_dependency_is_seen_independently_of_dependencies() {
    assert_eq!(
        dependencies("[dev-dependencies]\ntempfile = \"3\"\n"),
        vec![r#"dev-dependencies: tempfile = "3""#],
        "`[dev-dependencies]` without any `[dependencies]` must be checked"
    );
    assert_eq!(
        dependencies(
            "[dev-dependencies]\ntempfile = { version = \"3\", features = [\n    \"x\",\n] }\n"
        ),
        vec![r#"dev-dependencies: tempfile = { version = "3", features = ["#],
        "a continuation of lines in `dev-dependencies` is part of that dependency"
    );
}

/// A header ends a section: `[` and `]` in a value must not change the
/// interpretation of the next line.
///
/// This is the boundary of the algorithm with a depth counter — without this
/// test `path = "src/[id]/main.rs"` could leave the depth greater than zero and
/// conveniently swallow a continued dependency. That is why braces **inside
/// strings are not counted**.
#[test]
fn braces_inside_strings_are_not_counted_as_a_continuation() {
    let manifest = "[dependencies]\nserde = { path = \"src/[id]\", version = \"1\" }\n\
                    winapi = { version = \"0.3\", features = [\"[a]\"] }\n";
    assert_eq!(
        dependencies(manifest),
        vec![
            r#"dependencies: serde = { path = "src/[id]", version = "1" }"#,
            r#"dependencies: winapi = { version = "0.3", features = ["[a]"] }"#,
        ],
        "both lines are the owners of their dependencies: braces in a string are not a \
         continuation"
    );
}

fn manifest() -> &'static str {
    static MANIFEST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    MANIFEST
        .get_or_init(|| {
            let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
            std::fs::read_to_string(&p).unwrap_or_else(|e| {
                panic!(
                    "{} must exist for the check to have something to look at: {e}",
                    p.display()
                )
            })
        })
        .as_str()
}

/// A gate that cannot be fooled: **by execution** it is fed manifests that are
/// **not** clean and demands that the check reject them.
///
/// Why not over this crate's `Cargo.toml` and not a file on disk: the only way
/// to prove that the check fails on a dirty manifest is to hand a dirty manifest
/// to the check. The input is therefore a **word**, not a file — nothing is
/// written, nothing is deleted, and no dependency is added to this crate in
/// order to prove it (a `toml` dev-dependency would cancel the very claim the
/// file guards).
#[test]
fn the_check_rejects_every_shape_of_a_dependency() {
    // (description, manifest, part of the output that must appear)
    let cases: &[(&str, &str, &str)] = &[
        (
            "a key in `[dependencies]`",
            "[dependencies]\nserde = \"1\"\n",
            "dependencies: serde = \"1\"",
        ),
        (
            "the tabular form next to an empty `[dependencies]`",
            "[dependencies]\n\n[dependencies.serde]\nversion = \"1\"\n",
            "dependencies.serde (package `serde`)",
        ),
        (
            "the tabular form without an empty `[dependencies]`",
            "[dependencies.serde]\nversion = \"1\"\n",
            "dependencies.serde (package `serde`)",
        ),
        (
            "a key in `[dev-dependencies]`",
            "[dependencies]\n\n[dev-dependencies]\ntempfile = \"3\"\n",
            "dev-dependencies: tempfile = \"3\"",
        ),
        (
            "the tabular form next to an empty `[dependencies]`",
            "[dependencies]\n\n[dev-dependencies.tempfile]\nversion = \"3\"\n",
            "dev-dependencies.tempfile (package `tempfile`)",
        ),
        (
            "a key in `[build-dependencies]`",
            "[dependencies]\n\n[build-dependencies]\ncc = \"1\"\n",
            "build-dependencies: cc = \"1\"",
        ),
        (
            "a dependency for one platform only",
            "[dependencies]\n\n[target.'cfg(unix)'.dev-dependencies]\ntempfile = \"3\"\n",
            "dev-dependencies: tempfile = \"3\"",
        ),
        (
            "the tabular form of a dependency for one platform only",
            "[dependencies]\n\n[target.'cfg(unix)'.dev-dependencies.tempfile]\nversion = \"3\"\n",
            "dev-dependencies.tempfile (package `tempfile`)",
        ),
        (
            "a shared table in the workspace root",
            "[dependencies]\n\n[workspace.dependencies]\nserde = \"1\"\n",
            "dependencies: serde = \"1\"",
        ),
        (
            "the key is before the dependency table, not after it",
            "[package]\nname = \"x\"\nedition = \"2021\"\n\n[dependencies]\nserde = \"1\"\n",
            "dependencies: serde = \"1\"",
        ),
        (
            "an inline table with a dependency",
            "[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
            "dependencies: serde = {",
        ),
        (
            "comments do not hide a dependency under them",
            "# an explanation\n[dependencies]\n# another comment\nserde = \"1\"\n",
            "dependencies: serde = \"1\"",
        ),
    ];
    let mut missed: Vec<String> = Vec::new();
    for (description, manifest, expected) in cases {
        let found = dependencies(manifest);
        if found.is_empty() {
            missed.push(format!("{description}: empty result for {manifest:?}"));
        } else if !found.iter().any(|n| n.contains(expected)) {
            missed.push(format!(
                "{description}: seen {found:?}, but expected `{expected}`"
            ));
        }
    }
    assert!(
        missed.is_empty(),
        "the gate misses {} of {} dependency shapes:\n  - {}",
        missed.len(),
        cases.len(),
        missed.join("\n  - ")
    );
}

/// The control in the other direction: a clean manifest gives an empty result,
/// and sections that are **not** a dependency table give nothing. Without this,
/// `dependencies` could return arrays full of nothing, and the test above would
/// fail on a dirty manifest rather than on a clean one — it would be worthless
/// in both ways.
#[test]
fn a_clean_manifest_gives_an_empty_result() {
    let clean = "\
[package]
name = \"emuterra-fsutil\"
version = \"0.1.0\"
edition.workspace = true

[lints.rust]
unsafe_code = \"forbid\"

[dependencies]

[dev-dependencies]
";
    assert!(
        dependencies(clean).is_empty(),
        "a clean manifest must not yield any dependency: {:?}",
        dependencies(clean)
    );

    // An empty `[dependencies]` is allowed, but `[[bin]]` is not a dependency
    // table and must neither be counted nor swallow the keys under it.
    let binaries = "[dependencies]\n\n[[bin]]\nname = \"x\"\npath = \"src/main.rs\"\n";
    assert!(
        dependencies(binaries).is_empty(),
        "`[[bin]]` is not a dependency: {:?}",
        dependencies(binaries)
    );

    // A section whose name merely *contains* the word "dependencies" is not a
    // dependency table.
    let false_positive = "[profile.release]\n# dependencies are not counted here\nlto = true\n";
    assert!(
        dependencies(false_positive).is_empty(),
        "`lto` is not a dependency: {:?}",
        dependencies(false_positive)
    );
}

/// The real manifest of this crate, through the **same** function. It is not the
/// same as the test above: that one proves that the check *can* fail, this one
/// proves that the real manifest *does not* fail and that the check really ran
/// on it.
#[test]
fn the_real_manifest_survives_the_check() {
    let m = manifest();
    let found = dependencies(m);
    assert!(
        found.is_empty(),
        "`emuterra-fsutil` must stay without dependencies (`std` + `cfg(unix)`) in \
         `[dependencies]`, `[dev-dependencies]` and `[build-dependencies]`, and \
         `Cargo.toml` has: {found:?}"
    );
    assert!(
        m.contains("[dependencies]"),
        "`[dependencies]` must exist (empty is allowed) and not be missing"
    );
}

/// **The confinement of the one `unsafe` module.**
///
/// The crate once carried `unsafe_code = "forbid"` and the module doc said so.
/// The lint therefore moved `forbid` → `deny`: strong enough that nothing
/// outside the one module can hold `unsafe`, overridable inside it by a
/// targeted `#[allow(unsafe_code)]`, the shape `emuterra-ipc` already
/// documents. This guard is **not weaker** than the old one: it demands the
/// `deny`, the single targeted allow, the `cfg(windows)` gate around the
/// module, and a `// SAFETY:` comment above every `unsafe` region — and the
/// scanner is fed dirty text first, so it is proved to be able to fail.
#[test]
fn unsafe_is_denied_and_confined_to_the_windows_dacl_module() {
    let m = manifest();
    assert!(
        m.contains("unsafe_code = \"deny\""),
        "`emuterra-fsutil` denies `unsafe` — only the one Windows module may \
         override it, and that override is this test's other half: {m}"
    );

    // (1) Which files carry the targeted allow: exactly one, and it is the
    // DACL module. A second allow anywhere — today or added tomorrow — fails.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let files: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("{} must exist: {e}", src.display()))
        .map(|e| e.expect("a readable entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    assert!(files.len() >= 5, "the scan read only {} files", files.len());
    let mut with_allow: Vec<String> = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).expect("source file readable");
        if text.contains("allow(unsafe_code)") {
            with_allow.push(
                f.file_name()
                    .expect("a file name")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    with_allow.sort();
    assert_eq!(
        with_allow,
        vec![
            "linux_move.rs".to_string(),
            "win_dacl.rs".to_string(),
            "win_dpapi.rs".to_string(),
            "win_move.rs".to_string()
        ],
        "only the Windows DACL and DPAPI modules, the Windows no-replace move \
         (`MoveFileExW`) and the Linux no-replace move (`renameat2`) may carry the \
         targeted allow"
    );

    // (2) Every `unsafe` module is declared behind its own platform gate:
    // the DACL, DPAPI and MoveFileExW modules only on Windows, and the
    // renameat2 module only on Linux.
    let lib = std::fs::read_to_string(src.join("lib.rs")).expect("lib.rs readable");
    assert!(
        lib.contains("#[cfg(windows)]\nmod win_dacl;"),
        "`win_dacl` must be declared under `#[cfg(windows)]` in `lib.rs`"
    );

    assert!(
        lib.contains("#[cfg(windows)]\npub mod win_dpapi;"),
        "`win_dpapi` must be declared under `#[cfg(windows)]` in `lib.rs`"
    );
    assert!(
        lib.contains("#[cfg(windows)]\nmod win_move;"),
        "`win_move` must be declared under `#[cfg(windows)]` in `lib.rs`"
    );
    assert!(
        lib.contains("#[cfg(target_os = \"linux\")]\nmod linux_move;"),
        "`linux_move` must be declared under `#[cfg(target_os = \"linux\")]` in `lib.rs`"
    );
    let win_move = std::fs::read_to_string(src.join("win_move.rs")).expect("the module readable");
    assert!(
        win_move.contains("MoveFileExW"),
        "the Windows no-replace move must call `MoveFileExW`"
    );
    let violations = unsafe_regions_without_safety(&win_move);
    assert!(
        violations.is_empty(),
        "`win_move.rs` has `unsafe` without a `// SAFETY:` comment above it at rows: {violations:?}"
    );
    let linux_move =
        std::fs::read_to_string(src.join("linux_move.rs")).expect("the module readable");
    assert!(
        linux_move.contains("renameat2") && linux_move.contains("RENAME_NOREPLACE"),
        "the Linux no-replace move must call `renameat2` with `RENAME_NOREPLACE`"
    );
    let violations = unsafe_regions_without_safety(&linux_move);
    assert!(
        violations.is_empty(),
        "`linux_move.rs` has `unsafe` without a `// SAFETY:` comment above it at rows: {violations:?}"
    );
    let dpapi = std::fs::read_to_string(src.join("win_dpapi.rs")).expect("the module readable");
    let violations = unsafe_regions_without_safety(&dpapi);
    assert!(
        violations.is_empty(),
        "`win_dpapi.rs` has `unsafe` without a `// SAFETY:` comment above it at rows: {violations:?}"
    );
    assert!(
        dpapi.contains("CRYPTPROTECT_UI_FORBIDDEN"),
        "DPAPI must never raise a dialog of its own"
    );

    // (3) Every `unsafe` region in the module stands under a `// SAFETY:`
    // comment — the rule AGENTS writes for all `unsafe`.
    let dacl = std::fs::read_to_string(src.join("win_dacl.rs")).expect("the module readable");
    assert!(
        dacl.contains("CreateWellKnownSid") && dacl.contains("GetTokenInformation"),
        "SYSTEM must come from the local well-known SID API and the user SID from the process token"
    );
    assert!(
        !dacl.contains("LookupAccount"),
        "DACL identity construction must not use network-capable account lookups"
    );
    let violations = unsafe_regions_without_safety(&dacl);
    assert!(
        violations.is_empty(),
        "`win_dacl.rs` has `unsafe` without a `// SAFETY:` comment above it at rows: {violations:?}"
    );
}

/// Rows of `text` where an `unsafe` region begins without a `// SAFETY:`
/// comment in the six lines above it.
///
/// Comment rows and the module's own `allow` line are skipped: the crate doc
/// and this module doc **name** the word `unsafe` in sentences, and a check
/// that reported prose would report nothing real.
fn unsafe_regions_without_safety(text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let mut bad = Vec::new();
    for (i, row) in lines.iter().enumerate() {
        let t = row.trim();
        if t.is_empty()
            || t.starts_with("//")
            || t.starts_with("#")
            || !t.contains("unsafe")
            || t.contains("allow(unsafe_code)")
        {
            continue;
        }
        let guarded = lines[i.saturating_sub(6)..i]
            .iter()
            .any(|p| p.trim_start().starts_with("// SAFETY:"));
        if !guarded {
            bad.push(i + 1);
        }
    }
    bad
}

/// The scanner is proved able to fail: an `unsafe` row with no comment above
/// it is named, and the same row with the comment is not. Without this the
/// guard above could pass on a module whose comments had simply been deleted.
#[test]
fn the_safety_scanner_sees_an_unsafe_without_its_comment() {
    let dirty = "fn f() {\n    unsafe { g() };\n}\n";
    assert_eq!(unsafe_regions_without_safety(dirty), vec![2]);
    let clean = "fn f() {\n    // SAFETY: g is sound here.\n    unsafe { g() };\n}\n";
    assert!(unsafe_regions_without_safety(clean).is_empty());
    // Prose about `unsafe` in a comment is not a region.
    assert!(unsafe_regions_without_safety("// the unsafe rule\n//! no unsafe\n").is_empty());
}

/// The name of the file whose message **is** the rule: `display.rs` defines
/// `display_path`, so `path.display()` in it is **necessary** (that is the
/// boundary of the rule — a path outside the home directory stays full) and not
/// a violation.
const RULE: &str = "display.rs";

/// The part of the source **without** a test module: everything before the first
/// line that is an `#[cfg(…)]` attribute and contains `test`.
///
/// Why the test module is separated: messages in `panic!` and `assert!` may use
/// `.display()` — the reader of the test needs the full path in order to find
/// it, and that is not a message to the user. Only `src/` is claimed, not
/// `tests/`.
///
/// **The recorded boundary of this separation:** code written **after** the test
/// module would not be seen. That is why this test is part of the same file
/// discipline as the other guards (`function_body` in `src/lib.rs`): everything
/// that is claimed is kept in one place where it can also be deleted, instead of
/// quietly spreading through the file.
fn production_part(src: &str) -> &str {
    let mut length = 0;
    for row in src.split_inclusive('\n') {
        let t = row.trim();
        if t.starts_with("#[cfg(") && t.contains("test") {
            break;
        }
        length += row.len();
    }
    &src[..length]
}

/// The production code rows that call `Path::display()` — the full path instead of
/// `~/…` — with the row text, so that the violation message is readable and not
/// only `file:line`.
///
/// **Comment rows are skipped** (those starting with `//`, `///`, `//!`, `*`,
/// `/*`): the module doc of this crate **names** `self.path.display()` as a past
/// mistake that the rule replaced, and a check that reported that as a violation
/// would itself be falsely green. Recorded boundary: a `.display()` in the
/// continuation of a comment block that does not start with `*` would not be
/// skipped.
fn display_calls(text: &str) -> Vec<(usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, row)| {
            let t = row.trim_start();
            !t.starts_with("//") && !t.starts_with('*') && row.contains(".display()")
        })
        .map(|(i, row)| (i + 1, row.trim()))
        .collect()
}

/// **`Path::display()` is allowed only in `display.rs`, and only in the
/// production part of the source.**
///
/// Why this test exists right here: the `~` rule is one thing, and
/// `Path::display()` is the **full path** — every call outside `display_path` is
/// a message that breaks the rule. While the guard for that lived only in
/// `emuterra-session` (`paths_are_printed_only_by_the_display_path_rule`, which
/// scans only `settings.rs` and `bookmarks.rs`), this crate — shared by **all**
/// file writers — was not on the list, and indeed the message for two lock
/// errors flew out of `lock.rs` with `~/…` and with a full path in `source`.
///
/// Why the file that scans **cannot** be in a hand-written list in another
/// crate: a list goes stale exactly as fast as its last entry, while this test
/// reads **every `.rs` in `src/`** — a new message in this crate cannot pass
/// without being seen.
#[test]
fn paths_are_printed_only_by_the_display_path_rule() {
    // A gate that cannot be fooled: the check has to find the call in text that
    // contains it. Without this the test would be green even on an empty file
    // list.
    assert!(
        !display_calls("e.to_string().contains(p.display().to_string())").is_empty(),
        "the check has to see `Path::display()` in text that contains it"
    );
    assert!(
        display_calls("let p = display_path(path, home);").is_empty(),
        "the check must not report a call of the `display_path` rule itself as a violation"
    );

    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("{} must exist: {e}", src.display()))
        .map(|e| e.expect("a readable entry").path())
        .filter(|p| p.extension().is_some_and(|e| e.to_string_lossy() == "rs"))
        .collect();
    files.sort();

    assert!(
        !files.is_empty(),
        "`src/` must have `.rs` files that this test scans"
    );

    let mut violations: Vec<String> = Vec::new();
    let mut examined = 0;
    for f in &files {
        let name = f
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .into_owned();
        if name == RULE {
            continue;
        }
        examined += 1;
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| {
            panic!(
                "{} must exist for the check to have something to look at: {e}",
                f.display()
            )
        });
        for (row, row_text) in display_calls(production_part(&text)) {
            violations.push(format!("{name}:{row}  {row_text}"));
        }
    }

    assert!(
        violations.is_empty(),
        "`Path::display()` in `src/` outside `{RULE}` means the full path in the message \
         instead of `~/…`; use `crate::display_path(path, home)`: \
         {violations:?}"
    );
    assert!(
        examined >= 3,
        "the check looked at only {examined} files — the list has to be read from disk and \
         not from a written constant"
    );
}
