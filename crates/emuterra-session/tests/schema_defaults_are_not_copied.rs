//! The design's "the default value lives in one place", checked on the **source**.
//!
//! ## What is wrong with the code this replaces
//!
//! A fallback written beside a read — `s.get_num("ui.tree_row_height").unwrap_or(20.0)` —
//! is a **second copy** of a value whose only home is
//! `crates/emuterra-session/src/defaults/`. It is written once, it is right on the day
//! it is written, and it is wrong the day somebody changes the default. Nothing reports
//! that, because the two places are not connected by anything.
//!
//! It is not a hypothetical. When this test was written, **nine** such copies had already
//! drifted, and the largest was four pixels per band:
//!
//! ```text
//! crates/emuterra-ui/src/chrome.rs  ui.menu_bar_height        -> 22.0   schema=24
//! crates/emuterra-ui/src/chrome.rs  ui.quick_connect_height   -> 22.0   schema=24
//! crates/emuterra-ui/src/chrome.rs  ui.tab_bar_height         -> 26.0   schema=28
//! crates/emuterra-ui/src/chrome.rs  ui.status_bar_height      -> 18.0   schema=20
//! ```
//!
//! Four bands, each two pixels short, in a window that therefore drew a **816 × 631**
//! content area where the schema says 816 × 639 — and every layout test passed, because
//! every layout test builds a `ChromeConfig` from the copies.
//!
//! ## Why a **test that reads the source**, and not a test that calls the code
//!
//! The alternative was a test that builds a `Settings` with no keys and compares the
//! resolved values with the schema. It cannot work, and the reason is the whole design
//! of this repository: `Settings::default()` returns **every key filled with its schema
//! default**, so a "missing key" is not something a caller can construct, and a
//! behavioural test therefore never reaches the fallback at all. The copy is invisible to
//! every call-based test — that is why nine of them had drifted.
//!
//! So the check has to look at the text. That is a real cost and it is paid on purpose:
//! a test that cannot see the defect is not a cheaper test, it is a test of something
//! else.
//!
//! ## Why this form and not "no `DEFAULT_*` constant may equal a schema default"
//!
//! That rule was measured and rejected. It reports **every** constant whose number
//! coincides with *some* key's default — including `emuterra-session/src/design.rs`'s
//! `DEFAULT_ENABLED`, which is a copy of `ui.focus_ring` and should go, but also
//! `terminal.atlas_dim`'s `2048`, which is a texture size, and `96.0 / 72.0`, which is a
//! definition of a point. A rule that cannot tell a copy from a coincidence produces
//! findings that are argued away, and then the rule is switched off.
//!
//! The rule here is the one that can only fire on a copy: **a fallback beside a read of
//! a named key must equal that key's schema default.** Two shapes are recognised, and
//! both are read from the token rather than from a list of known helpers, so a new
//! closure called `read` or `px` is covered without editing this file:
//!
//! 1. `…get_num("some.key") … .unwrap_or(4.0)` — the method read.
//! 2. `px("some.key", 4.0)` — a **bare** call, i.e. a local closure or a free function
//!    (`num("ui.tree_row_height", 20.0)`). Anything with a receiver (`.get(..)`,
//!    `self.x(..)`) or a path (`Settings::get(..)`) is excluded: a receiver is what
//!    makes it a method, and a method with two arguments is `set(key, value)`.
//!
//! A fallback that is **not a literal** — a sentinel (`f64::MAX`), an expression
//! (`DEFAULT_ATLAS_DIM as f32`), or a call (`default_f64("…")`) — is counted and not
//! checked, because there is no number to compare. The count is printed so that a day
//! when every fallback becomes a constant makes the rule quietly useless is visible on
//! the run rather than in a future reading of this file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use emuterra_session::defaults::{spec_for, SPECS};

/// The repo root: `crates/emuterra-session` is two levels below it.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits in <repo>/crates/<name>, so the root is two levels up")
        .to_path_buf()
}

/// Every `crates/<name>/src/**/*.rs`, sorted, so a failure lists the same files twice.
///
/// `defaults.rs` is **left out**, and it is the only exclusion. It is not a
/// concession: that file **is** the place the defaults live, so a literal there is
/// the original and not a copy of one — `SPECS` is what this test compares against,
/// and a rule that reported `SPECS` as a violation of `SPECS` would be a rule with no
/// content. It is named rather than detected, so that a reader can see the exclusion
/// instead of having to prove that no path leads there.
fn source_files(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let Ok(crates) = std::fs::read_dir(root.join("crates")) else {
        return out;
    };
    for entry in crates.filter_map(Result::ok) {
        let src = entry.path().join("src");
        collect(&src, &mut out);
    }
    out.retain(|p| !is_defaults_file(p));
    out.sort();
    out
}

/// The schema's own source: `emuterra-session/src/defaults/`.
fn is_defaults_file(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str() == "defaults")
        && path
            .components()
            .any(|part| part.as_os_str() == "emuterra-session")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// A settings read, and the fallback written beside it.
#[derive(Debug)]
struct Fallback {
    /// 1-based line in the file.
    line: usize,
    /// The dotted key that was read.
    key: String,
    /// What was written as the fallback, trimmed.
    literal: String,
    /// Whether it was `.unwrap_or(..)` or a second argument of a bare call.
    shape: &'static str,
}

/// What precedes the **identifier** of the call whose `(` is at `open`.
///
/// Not the byte before the bracket: for `settings.get_num(..)` that byte is the `m`
/// of `get_num`, and a check that looked there would read every method as a bare
/// closure — which is how `Settings::get(key, value)` would come to look like a
/// closure with a default. So the identifier is walked back over first, and the
/// byte **before it** is what says whether there is a receiver.
fn receiver_before(t: &[u8], open: usize) -> Option<u8> {
    let mut i = open;
    while i > 0 && (t[i - 1].is_ascii_alphanumeric() || t[i - 1] == b'_') {
        i -= 1;
    }
    while i > 0 && (t[i - 1] == b' ' || t[i - 1] == b'\t') {
        i -= 1;
    }
    (i > 0).then_some(t[i - 1])
}

/// The index just past the closing quote of the string that starts at `i`.
fn skip_string(t: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < t.len() && t[i] != b'"' {
        i += if t[i] == b'\\' { 2 } else { 1 };
    }
    i + 1
}

/// The top-level comma-separated arguments of the call whose `(` is at `open`.
/// `None` when the call is not closed inside the file.
fn call_args(t: &[u8], open: usize) -> Option<Vec<String>> {
    if open >= t.len() || t[open] != b'(' {
        return None;
    }
    let mut depth = 1usize;
    let mut args: Vec<String> = Vec::new();
    let (mut i, mut start) = (open + 1, open + 1);
    while i < t.len() {
        match t[i] {
            b'"' => {
                i = skip_string(t, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    args.push(String::from_utf8_lossy(&t[start..i]).into_owned());
                    return Some(args);
                }
            }
            b',' if depth == 1 => {
                args.push(String::from_utf8_lossy(&t[start..i]).into_owned());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The end of the statement starting at `start`: the `;` outside every bracket, or the
/// closer that ends it. This is what makes `.unwrap_or(..)` findable across lines — the
/// chains in this tree are wrapped by `rustfmt`.
fn statement_end(t: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < t.len() {
        match t[i] {
            b'"' => {
                i = skip_string(t, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
            }
            b';' if depth == 0 => return i,
            _ => {}
        }
        i += 1;
    }
    t.len()
}

/// The source with every **comment** replaced by spaces of the same length.
///
/// ## Why, and what it costs
///
/// Two of the twelve findings this rule produced on the day it was written were
/// inside a **doc comment**: `settings.rs` carries a measured transcript of
/// `s.set("ui.toolbar_height", "0")` followed by `PROBE stored=Some(Integer(0))` as
/// the evidence for `get_num` existing at all. A rule that reported those would be
/// reporting the documentation of a fixed defect as a fresh one, and the response
/// would be to delete the evidence.
///
/// The masking is the same one `plan_consistency.rs::mask` uses for the same class of
/// problem, and for the same reason: **the byte length is preserved**, so a line number
/// and an offset computed on the masked copy are the line number and the offset in the
/// file. A shorter spelling would move everything after it and report the wrong line.
fn mask_comments(src: &str) -> Vec<u8> {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_char = false;
    while i < b.len() {
        let c = b[i];
        if in_string {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if in_char {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'\'' {
                in_char = false;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'\'' if i + 2 < b.len() && b[i + 1] == b'\\' => in_char = true,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    out[i] = b' ';
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = b[i + 2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(b.len(), |p| i + 2 + p + 2);
                for k in i..end {
                    if b[k] != b'\n' {
                        out[k] = b' ';
                    }
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The byte ranges covered by a `#[cfg(test)]` item — every unit test in this
/// workspace lives in one.
///
/// ## Why they are left out, and why they are not an exemption
///
/// A unit test **has** to write a value that is not the default: `mouse.rs` proves
/// `wheel_multiplier = 2.5` scales the wheel by reading it back, and
/// `crates/emuterra-ui/tests/capture_states.rs` sets `ui.theme = "dracula"` to prove the
/// window shows the value rather than the default. Those literals are the **assertion**, not
/// a copy of a default — reporting them would push an author to weaken a test, which is
/// exactly what `check-named-keys.py` refuses to do for the same reason in its own comment.
///
/// So the rule is not "skip tests" but "skip the code the test does not run". The ranges
/// are found by **brace matching** rather than by cutting the file at the first
/// `#[cfg(test)]`: most of these files put the module last, and a rule that assumed it
/// would stop checking the file for real code the moment a test module appeared — a
/// false negative in exchange for a cheaper implementation.
fn test_regions(t: &[u8]) -> Vec<(usize, usize)> {
    const MARKER: &str = "#[cfg(test)]";
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + MARKER.len() <= t.len() {
        if &t[i..i + MARKER.len()] != MARKER.as_bytes() {
            i += 1;
            continue;
        }
        let Some(open) = t[i..].iter().position(|&c| c == b'{').map(|p| i + p) else {
            break;
        };
        let mut depth = 0usize;
        let mut j = open;
        while j < t.len() {
            match t[j] {
                b'"' => {
                    j = skip_string(t, j);
                    continue;
                }
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        out.push((i, (j + 1).min(t.len())));
        i = j.max(i + 1);
    }
    out
}

/// What one file holds: how many settings **reads** the parser saw, and the fallbacks
/// written beside them.
///
/// `reads` is counted separately because it is the number that says the parser is still
/// looking at the tree. The number of literals goes **down** as the copies are removed —
/// which is the point — so a floor on it would eventually forbid the fix this rule exists
/// to enforce.
#[derive(Debug, Default)]
struct Scan {
    reads: usize,
    fallbacks: Vec<Fallback>,
}

/// The scan of one source file.
fn scan_src(src: &str) -> Scan {
    let masked = mask_comments(src);
    let t = &masked;
    let tests = test_regions(t);
    let mut out = Vec::new();
    let mut reads = 0usize;
    let mut i = 0usize;
    while i < t.len() {
        // The `(` of a call, wherever it is.
        if t[i] != b'(' {
            i += 1;
            continue;
        }
        let open = i;
        let mut j = i + 1;
        while j < t.len() && (t[j] == b' ' || t[j] == b'\n' || t[j] == b'\t' || t[j] == b'\r') {
            j += 1;
        }
        if j >= t.len() || t[j] != b'"' {
            i += 1;
            continue;
        }
        let Some(args) = call_args(t, open) else {
            i += 1;
            continue;
        };
        // The first argument must be a plain string, and it must be a schema key.
        let first = args.first().map(String::as_str).unwrap_or("").trim();
        let Some(key) = first.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
            i += 1;
            continue;
        };
        if spec_for(key).is_none() {
            i += 1;
            continue;
        }
        if tests.iter().any(|(a, b)| open >= *a && open < *b) {
            i += 1;
            continue;
        }
        reads += 1;
        let bare = receiver_before(t, open).is_none_or(|c| c != b'.' && c != b':');
        // Counted on the masked copy, which has the same line structure — that is
        // what "the same byte length" buys.
        let line = t[..open].iter().filter(|&&c| c == b'\n').count() + 1;

        let mut found: Option<(&'static str, String)> = None;
        if bare {
            if let Some(second) = args.get(1) {
                if !second.trim().is_empty() {
                    found = Some(("closure-argument", second.trim().to_string()));
                }
            }
        }
        if found.is_none() {
            let end = statement_end(t, open);
            let stmt = &t[open..end];
            if let Some(at) = find(stmt, b".unwrap_or(") {
                if let Some(args) = call_args(stmt, at + ".unwrap_or".len()) {
                    found = Some(("unwrap_or", args[0].trim().to_string()));
                }
            }
        }
        if let Some((shape, literal)) = found {
            out.push(Fallback {
                line,
                key: key.to_string(),
                literal,
                shape,
            });
        }
        i += 1;
    }
    Scan {
        reads,
        fallbacks: out,
    }
}

/// The fallbacks alone — the shape most assertions want.
fn fallbacks_in(src: &str) -> Vec<Fallback> {
    scan_src(src).fallbacks
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// A fallback's literal as a number, if it is one.
fn as_number(lit: &str) -> Option<f64> {
    let l = lit.trim();
    if l.is_empty() || !l.as_bytes()[0].is_ascii_digit() && !l.starts_with('-') {
        return None;
    }
    l.parse::<f64>().ok()
}

fn as_bool(lit: &str) -> Option<bool> {
    match lit.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn as_text(lit: &str) -> Option<&str> {
    let l = lit.trim();
    if l.starts_with('"') && l.ends_with('"') && l.len() >= 2 {
        Some(&l[1..l.len() - 1])
    } else {
        None
    }
}

/// What one literal says about the key's own default.
fn agrees(key: &str, lit: &str) -> Result<(), String> {
    let want = spec_for(key).expect("the caller filtered on this").default;
    if let Some(n) = as_number(lit) {
        let Ok(w) = want.parse::<f64>() else {
            return Err(format!("`{key}` is `{want}`, which is not a number"));
        };
        // `f32` is what the window draws with, and a default written as `4` for a float
        // key is the same number; the tolerance is one part in 1e9, far below any
        // difference a person could have meant.
        return if (n - w).abs() <= 1e-9 * w.abs().max(1.0) {
            Ok(())
        } else {
            Err(format!(
                "`{key}` is `{want}` in the schema, the fallback says `{lit}`"
            ))
        };
    }
    if let Some(b) = as_bool(lit) {
        return if want == b.to_string() {
            Ok(())
        } else {
            Err(format!(
                "`{key}` is `{want}` in the schema, the fallback says `{lit}`"
            ))
        };
    }
    if let Some(t) = as_text(lit) {
        return if t == want {
            Ok(())
        } else {
            Err(format!(
                "`{key}` is `{want}` in the schema, the fallback says `{t}`"
            ))
        };
    }
    Ok(())
}

/// The rule. Every literal fallback beside a read of a schema key must be that key's
/// default, read out of `SPECS` rather than compared with a list written here.
#[test]
fn no_fallback_beside_a_read_is_a_second_copy_of_a_default() {
    let root = repo_root();
    let files = source_files(&root);
    assert!(
        files.len() >= 60,
        "only {} source files were found under `crates/`; a scan that quietly reads \
         almost nothing is the class of defect this file exists to prevent",
        files.len()
    );

    let mut findings: Vec<String> = Vec::new();
    let mut reads = 0usize;
    let mut checked = 0usize;
    let mut unchecked = 0usize;
    for path in &files {
        let Ok(src) = std::fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let scan = scan_src(&src);
        reads += scan.reads;
        for f in scan.fallbacks {
            let is_literal = as_number(&f.literal).is_some()
                || as_bool(&f.literal).is_some()
                || as_text(&f.literal).is_some();
            if !is_literal {
                unchecked += 1;
                continue;
            }
            checked += 1;
            if let Err(why) = agrees(&f.key, &f.literal) {
                findings.push(format!(
                    "{rel}:{line} reads `{key}` and falls back to `{literal}` — {why}. \
                     The default value lives in one place. Read it with \
                     `Settings::num_or_default(\"{key}\")` (or `int_`/`bool_`/`str_`), which \
                     asks `SPECS`.",
                    line = f.line,
                    key = f.key,
                    literal = f.literal,
                ));
            }
        }
    }

    eprintln!(
        "settings defaults: {} reads, {} literal fallbacks checked, {} not a literal \
         (a sentinel, an expression or a call), {} findings",
        reads,
        checked,
        unchecked,
        findings.len()
    );

    // What proves the parser is still reading the tree is the number of **reads**, not
    // the number of literals: every copy that was removed took one with it, so a floor on
    // the literals would eventually forbid the fix this rule exists to enforce. The floor
    // is the count measured after the conversion, rounded well down.
    assert!(
        reads >= 90,
        "the parser found only {reads} settings reads across {} files, against a floor of 90 \
         — it is no longer reading the tree, so an empty finding list below means nothing",
        files.len()
    );

    assert!(
        findings.is_empty(),
        "{} fallback(s) beside a settings read is a second copy of a default \
         :\n\n{}",
        findings.len(),
        findings.join("\n\n")
    );
}

/// The rule can **fail** — proved through the same function, over a source that is
/// written to be wrong.
///
/// Three shapes, and each one is a way the rule could be a comment instead of a check:
///
/// 1. the method form — `.unwrap_or(4.0)` on a key whose default is not `4.0`;
/// 2. the closure form — a bare call whose **second argument** is the copy, which is
///    how `chrome.rs`'s band heights were written and which a rule that only looked for
///    `unwrap_or` would never have seen;
/// 3. a **receiver** — `.get_num("…")` on a `self` must not be read as a bare closure,
///    or the two forms would be one rule with a bug in it.
#[test]
fn the_fallback_rule_rejects_a_copy_and_accepts_the_schema() {
    let bad = r#"
        fn f(s: &Settings) -> f32 {
            let a = s.get_num("ui.tree_row_height").unwrap_or(20.5);
            let b = px("ui.menu_bar_height", 22.0);
            let c = s.get_bool("ui.home_tab").unwrap_or(false);
            let d = s.get_str("terminal.scrollbar").unwrap_or("never");
            let e = s.get_int("ui.split_min_cols").unwrap_or(19);
            (a + b) as i32 + c as i32 + d.len() as i32 + e
        }
    "#;
    let found = fallbacks_in(bad);
    let by_key: BTreeMap<&str, &str> = found
        .iter()
        .map(|f| (f.key.as_str(), f.literal.as_str()))
        .collect();
    for (key, why) in [
        ("ui.tree_row_height", "the number does not match the schema"),
        (
            "ui.menu_bar_height",
            "the closure's second argument is the copy",
        ),
        ("ui.home_tab", "a boolean flipped"),
        (
            "terminal.scrollbar",
            "an enum value the schema does not allow as a default",
        ),
        (
            "ui.split_min_cols",
            "an off-by-one, which is the easiest drift of all",
        ),
    ] {
        let lit = by_key
            .get(key)
            .unwrap_or_else(|| panic!("the parser missed `{key}` entirely: {found:#?}"));
        assert!(
            agrees(key, lit).is_err(),
            "`{key}` -> `{lit}` should be rejected ({why}), and it was not"
        );
    }
    // And the shape is reported, so the closure form is not checked by accident.
    assert_eq!(
        by_key.len(),
        5,
        "expected exactly the five reads: {by_key:?}"
    );
    assert_eq!(
        found
            .iter()
            .find(|f| f.key == "ui.menu_bar_height")
            .map(|f| f.shape),
        Some("closure-argument"),
        "the second shape must be recognised as a closure argument, not as `unwrap_or`"
    );

    // The same five reads, correct, pass. A rule that fails everything is not a rule.
    let good = r#"
        fn f(s: &Settings) -> f32 {
            let a = s.get_num("ui.tree_row_height").unwrap_or(20.0);
            let b = px("ui.menu_bar_height", 24.0);
            s.get_num("ui.ui_scale").unwrap_or(1.0) + a + b
        }
    "#;
    for f in fallbacks_in(good) {
        assert!(
            agrees(&f.key, &f.literal).is_ok(),
            "`{}` -> `{}` is the schema's own default and must pass",
            f.key,
            f.literal
        );
    }

    // A **receiver** is not a bare closure. Without this, `s.get(..)` — which takes two
    // arguments — would be read as a fallback and `Settings::get` would look like a
    // closure with a default.
    let receiver = r#"
        fn f(s: &Settings, k: &str) -> Option<f64> {
            s.get_num("ui.tree_row_height");
            let _ = settings.set("ui.tree_row_height", "20");
            crate::Settings::default().get_num("ui.tree_row_height")
        }
    "#;
    let shapes: BTreeSet<&str> = fallbacks_in(receiver).iter().map(|f| f.shape).collect();
    assert!(
        shapes.is_empty(),
        "a call with a receiver must not be read as a fallback: {shapes:?}"
    );
}

/// `SPECS` is the **only** source of the comparison, so a key whose default changes
/// changes what the rule accepts — with nothing edited in this file.
///
/// The other half is that the parser cannot answer about a key the schema does not
/// have, so a renamed key cannot produce a finding here: `check-named-keys.py` is what
/// catches that, and this test says so rather than pretending to cover it.
#[test]
fn the_comparison_comes_from_specs_and_only_from_specs() {
    // Every key the rule has an opinion about must be one `SPECS` knows.
    for spec in SPECS {
        assert!(
            agrees(spec.key, spec.default).is_ok(),
            "the schema's own default for `{}` (`{}`) is rejected by the comparison — \
             the rule and the schema disagree about how a value is spelled",
            spec.key,
            spec.default
        );
    }
    // A key that is not in the schema is not this test's business.
    assert!(
        spec_for("ui.no_such_key").is_none(),
        "`ui.no_such_key` unexpectedly exists; pick another name for the negative case"
    );
    assert!(
        !fallbacks_in("let x = s.get_num(\"ui.no_such_key\").unwrap_or(1.0);")
            .iter()
            .any(|f| f.key == "ui.no_such_key"),
        "a key outside the schema must not be judged here — `ci/check-named-keys.py` \
         reports it, and a second opinion about an unknown key can only be wrong"
    );
}

/// **The toolbar's label size is read from the schema, under its own name.**
///
/// The rule above is about a **copy of a default**; this is the other half of the same
/// defect. `Settings::default()` fills every key, so a painter that draws a literal `10.0`
/// is indistinguishable from one that reads `ui.toolbar_label_px` unless something
/// **changes** the key: `tests/icons.rs::the_label_size_is_ui_toolbar_label_px_and_moves_with_it`
/// is that something, and it is in the crate that draws.
///
/// What is left for this file is the source half — the key is named **once**, through the
/// config builder's schema read, so there is no second spelling of it to change. Comments
/// are masked, for the reason [`mask_comments`] gives: a doc comment naming a key is a
/// sentence about the key, not a read of it.
#[test]
fn the_toolbar_label_size_is_read_under_its_own_name() {
    let path = repo_root().join("crates/emuterra-ui/src/chrome/config.rs");
    let source = std::fs::read_to_string(&path).expect("the chrome's source is readable");
    let code = String::from_utf8(mask_comments(&source)).expect("masking preserves the text");
    let named = code.matches("\"ui.toolbar_label_px\"").count();
    assert_eq!(
        named, 1,
        "`ui.toolbar_label_px` is named {named} times in the chrome's code; one read is the \
         claim, and a second spelling of the same key is a second place to change"
    );
    assert!(
        code.contains("num(\"ui.toolbar_label_px\")"),
        "the toolbar's label size is named but not read through the config builder's \
         schema read (`num(..)`), so the value on screen and the value in the schema are \
         two numbers"
    );
}
