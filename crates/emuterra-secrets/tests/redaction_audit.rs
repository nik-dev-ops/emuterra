//! `tests/no_leak.rs` proves the boundary **dynamically**: a real `Secret` goes
//! through a real subscriber and the captured output is checked for a marker.
//! That proof is exactly as wide as the values it is given — a call site that
//! prints a *different* secret, in a crate the test does not build a value for,
//! is invisible to it.
//!
//! This test is the other half: it reads every `tracing` macro call site under
//! `crates/**/src/**/*.rs` and fails when an argument **names** a value that is
//! secret-bearing by name (`secret`, `password`, `passphrase`, `token`,
//! `api_key`, `private_key`, `pin`, `pwd`, `credential`, and the plurals and
//! compounds of those) without a redacted form. It is a name-based scan, not a
//! type check: a `Secret` bound to `s` is invisible to it, and that is why the
//! dynamic test stays. What the scan adds is coverage of the whole tree with no
//! test data: a new call site in a crate nobody wrote a leak test for is a
//! finding on the next `cargo test`.
//!
//! ## What passes, deliberately
//!
//! The audit must not be a rule people route around; it must flag the leak and
//! leave the honest wins alone:
//!
//! * `secret = %secret.redacted()` — the redacted form;
//! * `«redacted»` in the format string;
//! * a **length** or a predicate — `password.len()`, `token_len`,
//!   `secret.is_empty()` — prints how much, not what;
//! * a message that merely **says** the word: this tree writes
//!   `tracing::warn!(key = %key.user, "the password store could not be read")`
//!   in five places, and a scan that flagged those would be a scan its readers
//!   would disable.
//!
//! `the_scan_finds_an_unsafe_call_and_not_a_safe_one` is the control fixture:
//! one source string holding calls that leak and calls that do not, with the
//! expected findings asserted by name. Without it, "no findings" in the tree
//! could mean "the scanner matches nothing".

use std::path::{Path, PathBuf};

/// The tracing macros that take fields. The span macros are here for the
/// reason `tests/no_leak.rs` gives: `info_span!(?session)` goes through the
/// same `Visit::record_debug` as an event, so a secret in a span field is the
/// same leak.
const MACROS: [&str; 11] = [
    "trace",
    "debug",
    "info",
    "warn",
    "error",
    "event",
    "trace_span",
    "debug_span",
    "info_span",
    "warn_span",
    "error_span",
];

/// The name segments that make a value secret-bearing. Whole segments only:
/// `pin` matches `pin` and `user_pin`, never `pinned` or `spin`.
const SENSITIVE: [&str; 12] = [
    "secret",
    "secrets",
    "password",
    "passwords",
    "passphrase",
    "passphrases",
    "token",
    "tokens",
    "pin",
    "pwd",
    "credential",
    "credentials",
];

/// Two-segment names whose second segment (`key`) is too common to be
/// sensitive on its own.
const SENSITIVE_COMPOUNDS: [&str; 4] = ["api_key", "apikey", "private_key", "secret_key"];

/// Suffixes that turn a secret-bearing name into a **quantity**: a length or a
/// predicate says how much, not what, so printing one is not a leak.
const QUANTITY_SUFFIXES: [&str; 5] = ["len", "length", "count", "size", "is_empty"];

/// One finding: where, which macro, which name, and the argument as written.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Finding {
    line: usize,
    column: usize,
    macro_name: String,
    name: String,
    argument: String,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}: tracing::{}! names `{}` in `{}`",
            self.line,
            self.column,
            self.macro_name,
            self.name,
            self.argument.replace('\n', " ")
        )
    }
}

/// One macro call site, with the body between its delimiters.
#[derive(Debug, Clone)]
struct Site {
    line: usize,
    column: usize,
    name: String,
    body: String,
}

// ---------------------------------------------------------------------------
// Lexing helpers: enough Rust to find macro bodies and not be fooled by text
// ---------------------------------------------------------------------------

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The source with **comments blanked**, byte for byte the same length, so an
/// offset in the result is an offset in the original.
///
/// Strings and char literals are copied: the format placeholders inside them
/// are part of what the audit reads. A `//` inside a string is not a comment,
/// which is why this is one lexer and not two `find`s.
fn blank_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    out[i] = b' ';
                    i += 1;
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                out[i] = b' ';
                out[i + 1] = b' ';
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                        out[i] = b' ';
                        out[i + 1] = b' ';
                        i += 2;
                        break;
                    }
                    if bytes[i] != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                }
            }
            b'"' => i = skip_string(bytes, i),
            b'r' if is_raw_string_start(bytes, i) => i = skip_raw_string(bytes, i),
            b'\'' => i = skip_char_or_lifetime(bytes, i),
            _ => i += 1,
        }
    }
    // The blanking only ever writes ASCII spaces into comment bytes, so the
    // valid UTF-8 of the input is preserved; the fallback is a belt for a
    // lexer bug that must not become a panic in the audit.
    String::from_utf8(out).unwrap_or_else(|_| source.to_owned())
}

/// `r` at a boundary, then zero or more `#`, then `"` — a raw string.
fn is_raw_string_start(bytes: &[u8], i: usize) -> bool {
    if bytes[i] != b'r' || (i > 0 && is_ident_byte(bytes[i - 1])) {
        return false;
    }
    let mut j = i + 1;
    while j < bytes.len() && bytes[j] == b'#' {
        j += 1;
    }
    j < bytes.len() && bytes[j] == b'"'
}

fn skip_raw_string(bytes: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    let mut hashes = 0;
    while j < bytes.len() && bytes[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j >= bytes.len() {
        return bytes.len();
    }
    j += 1; // the opening quote
    while j < bytes.len() {
        if bytes[j] == b'"' {
            let mut k = j + 1;
            let mut seen = 0;
            while seen < hashes && k < bytes.len() && bytes[k] == b'#' {
                seen += 1;
                k += 1;
            }
            if seen == hashes {
                return k;
            }
        }
        j += 1;
    }
    bytes.len()
}

fn skip_string(bytes: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 2,
            b'"' => return j + 1,
            _ => j += 1,
        }
    }
    bytes.len()
}

/// A char literal closes at `'` within a few bytes; a lifetime does not.
fn skip_char_or_lifetime(bytes: &[u8], i: usize) -> usize {
    if i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
        let mut j = i + 2;
        while j < bytes.len() && bytes[j] != b'\'' {
            j += 1;
        }
        return (j + 1).min(bytes.len());
    }
    if i + 2 < bytes.len() && bytes[i + 2] == b'\'' {
        return i + 3;
    }
    i + 1
}

/// The short forms a file imports from `tracing` (`use tracing::{debug, info}`,
/// `use tracing::warn`, `use tracing::*`), so a bare `debug!` is recognised
/// without guessing that every `foo!` is tracing.
fn imported_short_forms(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find("use tracing::") {
        let after = &rest[at + "use tracing::".len()..];
        let end = after.find(';').unwrap_or(after.len());
        let clause = after[..end].trim();
        if clause == "*" {
            names.extend(MACROS.iter().map(|m| (*m).to_owned()));
        } else {
            for part in clause
                .trim_matches(|c: char| c == '{' || c == '}')
                .split(',')
            {
                let name = part.split_whitespace().next().unwrap_or("");
                if MACROS.contains(&name) {
                    names.push(name.to_owned());
                }
            }
        }
        rest = &after[end..];
    }
    names
}

/// Every tracing macro call site in `source`, with balanced bodies.
fn call_sites(source: &str) -> Vec<Site> {
    let blanked = blank_comments(source);
    let bytes = blanked.as_bytes();
    let imported = imported_short_forms(&blanked);
    let mut sites = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'!' {
            i += 1;
            continue;
        }
        let mut b = i;
        while b > 0 && is_ident_byte(bytes[b - 1]) {
            b -= 1;
        }
        let name = &blanked[b..i];
        if name.is_empty() {
            i += 1;
            continue;
        }
        let full_path = b >= "tracing::".len() && &blanked[b - "tracing::".len()..b] == "tracing::";
        let is_tracing =
            (full_path && MACROS.contains(&name)) || imported.iter().any(|n| n == name);
        if !is_tracing {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || !matches!(bytes[j], b'(' | b'[' | b'{') {
            i += 1;
            continue;
        }
        let Some(end) = matching_delimiter(bytes, j) else {
            i += 1;
            continue;
        };
        let line = 1 + blanked[..b].matches('\n').count();
        let line_start = blanked[..b].rfind('\n').map_or(0, |p| p + 1);
        sites.push(Site {
            line,
            column: b - line_start + 1,
            name: name.to_owned(),
            body: blanked[j + 1..end].to_owned(),
        });
        i = end + 1;
    }
    sites
}

fn matching_delimiter(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'r' if is_raw_string_start(bytes, i) => {
                i = skip_raw_string(bytes, i);
                continue;
            }
            b'\'' => {
                i = skip_char_or_lifetime(bytes, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// The audit
// ---------------------------------------------------------------------------

/// The segment of a name that makes it secret-bearing, if it has one.
fn sensitive_segment(name: &str) -> Option<String> {
    let lowered = name.to_ascii_lowercase();
    if SENSITIVE_COMPOUNDS.iter().any(|c| lowered.contains(c)) {
        return Some(lowered);
    }
    lowered
        .split('_')
        .find(|segment| SENSITIVE.contains(segment))
        .map(str::to_owned)
}

/// A name that ends in a quantity is a length or a predicate: `token_len`,
/// `password_is_empty`, `secrets_count`. It prints how much, not what.
fn is_quantity(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    let segments: Vec<&str> = lowered.split('_').collect();
    let Some((last, rest)) = segments.split_last() else {
        return false;
    };
    QUANTITY_SUFFIXES.contains(last) && rest.iter().any(|s| SENSITIVE.contains(s))
}

/// The redacted forms that are **allowed**.
///
/// The list is short on purpose. A method name is not a licence:
/// `secret.expose()` deliberately returns the raw bytes, so it is a finding and
/// not a redaction.
fn is_redacted(argument: &str) -> bool {
    argument.contains("redacted")
        || argument.contains("«redacted»")
        || argument.contains(".len()")
        || argument.contains(".count()")
        || argument.contains(".is_empty()")
        || argument.contains(".is_some()")
        || argument.contains(".is_none()")
}

/// The identifiers inside a string literal's `{…}` placeholders, with the
/// `:?`/`:x` format-spec part removed. `{{` is an escaped brace and is skipped.
fn placeholders(literal: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = literal;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        if rest.starts_with('{') {
            rest = &rest[1..];
            continue;
        }
        let Some(close) = rest.find('}') else { break };
        let inner = &rest[..close];
        let expr = inner.split(':').next().unwrap_or(inner).trim();
        out.extend(identifier_tokens(expr));
        rest = &rest[close + 1..];
    }
    out
}

/// Identifier tokens, with a `.` treated as a separator so a method name is not
/// mistaken for the field name.
fn identifier_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|t| !t.is_empty() && !t.as_bytes()[0].is_ascii_digit())
        .map(str::to_owned)
        .collect()
}

/// Split the macro body on **top-level** commas, respecting strings and
/// nesting. A tracing call's trailing string is its message; a field is
/// `name = value`, `?value`, `%value` or a bare shorthand.
fn top_level_segments(body: &str) -> Vec<String> {
    let bytes = body.as_bytes();
    let mut segments = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'r' if is_raw_string_start(bytes, i) => {
                i = skip_raw_string(bytes, i);
                continue;
            }
            b'\'' => {
                i = skip_char_or_lifetime(bytes, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                segments.push(body[start..i].trim().to_owned());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = body[start..].trim();
    if !tail.is_empty() {
        segments.push(tail.to_owned());
    }
    segments
}

/// The findings in one macro body, one per argument.
fn findings_in_body(body: &str) -> Vec<(String, String)> {
    let mut findings = Vec::new();
    for segment in top_level_segments(body) {
        let code = strip_literals(&segment);
        let mut candidates = identifier_tokens(&code);
        for literal in string_literals(&segment) {
            candidates.extend(placeholders(&literal));
        }
        candidates.sort();
        candidates.dedup();
        if is_redacted(&segment) {
            continue;
        }
        if let Some(name) = candidates
            .into_iter()
            .find(|name| sensitive_segment(name).is_some() && !is_quantity(name))
        {
            findings.push((name, segment));
        }
    }
    findings
}

/// The segment with every string literal replaced by a space, so a message's
/// words are not read as identifiers.
fn strip_literals(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = String::with_capacity(segment.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                out.push(' ');
            }
            b'r' if is_raw_string_start(bytes, i) => {
                i = skip_raw_string(bytes, i);
                out.push(' ');
            }
            b'\'' => i = skip_char_or_lifetime(bytes, i),
            b if b.is_ascii() => {
                out.push(b as char);
                i += 1;
            }
            _ => {
                out.push(' ');
                i += 1;
            }
        }
    }
    out
}

/// Every string literal in the segment, contents only.
fn string_literals(segment: &str) -> Vec<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let end = skip_string(bytes, i);
                out.push(segment[i + 1..end.saturating_sub(1)].to_owned());
                i = end;
            }
            b'r' if is_raw_string_start(bytes, i) => {
                let end = skip_raw_string(bytes, i);
                let mut start = i + 1;
                while start < bytes.len() && bytes[start] == b'#' {
                    start += 1;
                }
                out.push(segment[start + 1..end.saturating_sub(1)].to_owned());
                i = end;
            }
            b'\'' => i = skip_char_or_lifetime(bytes, i),
            _ => i += 1,
        }
    }
    out
}

/// Every finding in `source`.
fn scan(source: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for site in call_sites(source) {
        for (name, argument) in findings_in_body(&site.body) {
            findings.push(Finding {
                line: site.line,
                column: site.column,
                macro_name: site.name.clone(),
                name,
                argument,
            });
        }
    }
    findings
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

#[test]
fn no_tracing_call_site_prints_a_secret_bearing_name() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = crate_dir
        .parent()
        .and_then(Path::parent)
        .expect("the workspace root is two levels above the crate");
    let mut files = Vec::new();
    collect_sources(&root.join("crates"), false, &mut files);
    files.sort();

    let mut findings = Vec::new();
    let mut sites_total = 0usize;
    for path in &files {
        let source = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        sites_total += call_sites(&source).len();
        for finding in scan(&source) {
            findings.push(format!("{}:{finding}", path.display()));
        }
    }

    // Printed so a reader can see the scan's width (`cargo test --
    // --nocapture`) rather than trusting a pass that could come from
    // reading nothing.
    println!(
        "REDACTION-AUDIT files={} tracing_call_sites={} findings={}",
        files.len(),
        sites_total,
        findings.len()
    );

    // A scan that reads no call site proves nothing, which is the same shape of
    // fault as a check that passes because it checked nothing.
    assert!(
        sites_total > 20,
        "the scan found only {sites_total} tracing call sites under crates/*/src — \
         either the tree is not what this test expects or the scanner is broken"
    );
    assert!(
        !files.is_empty(),
        "the scan read no .rs file under crates/*/src"
    );
    assert!(
        findings.is_empty(),
        "A tracing call site names a secret-bearing value. Print the redacted form \
         (`secret.redacted()`), a length, or the value's name rather than its value:\n\n{}",
        findings.join("\n")
    );
}

/// The **control fixture**: the same scanner over a string that holds calls
/// that leak and calls that must not be flagged. Without this test,
/// `no_tracing_call_site...` passing would be consistent with a scanner that
/// matches nothing at all.
#[test]
fn the_scan_finds_an_unsafe_call_and_not_a_safe_one() {
    let fixture = r#"
        use tracing::{debug, info};

        fn store(session: &Session, secret: Secret, password: &str, token: &str) {
            // Unsafe: the `Secret` itself through Debug.
            tracing::warn!(?secret, "the secret could not be stored");
            // Unsafe: a named `password` field.
            debug!(password = %password, "the password was rejected");
            // Unsafe: the format argument of the message.
            info!("the token {token} was refused");
            // Unsafe: a `Secret` built at the call site.
            tracing::error!(?Secret::new("hunter2"), "a value that must not appear");
            // Unsafe: raw bytes on purpose.
            tracing::debug!(bytes = secret.expose(), "the bytes");

            // Safe: the redacted form.
            tracing::warn!(secret = %secret.redacted(), "the secret could not be stored");
            // Safe: a length.
            info!(password_len = password.len(), "the password was too short");
            // Safe: a predicate.
            tracing::debug!(empty = secret.is_empty(), "the secret is empty");
            // Safe: a name that only contains the word.
            tracing::warn!(key = %session.key.user, "the password store could not be read");
            // Safe: the word in a message and nothing in the fields.
            tracing::warn!(alias = %session.alias, "the passphrase store could not be read");
        }
    "#;

    let sites = call_sites(fixture);
    assert_eq!(
        sites.len(),
        10,
        "the control fixture's call sites were not all found: {sites:#?}"
    );

    let findings = scan(fixture);
    let mut names: Vec<&str> = findings.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["Secret", "password", "secret", "secret", "token"],
        "the unsafe calls were not found exactly, or a safe call was flagged: {findings:#?}"
    );

    // Each finding is on the line it claims, and that line is one of the
    // deliberately unsafe ones — so a finding cannot be reported against a safe
    // call by a line arithmetic slip.
    let lines: Vec<&str> = fixture.lines().collect();
    for finding in &findings {
        let text = lines
            .get(finding.line - 1)
            .unwrap_or_else(|| panic!("a finding names line {} of {fixture}", finding.line));
        let unsafe_call = [
            "?secret",
            "password = %password",
            "{token}",
            "Secret::new",
            "expose()",
        ]
        .iter()
        .any(|marker| text.contains(marker));
        assert!(unsafe_call, "finding `{finding}` names a safe line: {text}");
    }

    // A bare short form is recognised only when `tracing` imports it: a macro
    // from another path is not this audit's business.
    let imported = "use tracing::info;\nfn f(secret: Secret) { info!(?secret, \"x\"); }";
    assert_eq!(scan(imported).len(), 1);
    let not_imported = "fn f(secret: Secret) { other::info!(?secret, \"x\"); }";
    assert!(
        scan(not_imported).is_empty(),
        "a macro from another path was treated as tracing"
    );
}

#[test]
fn the_scan_reads_the_imported_short_forms_and_the_span_macros() {
    // A span field is the same `record_debug` path as an event field
    // (`tests/no_leak.rs` says why), so a leak in one must be found.
    let fixture = r#"
        use tracing::info_span;
        use tracing::*;

        fn f(password: &str) {
            let _ = info_span!("connect", ?password);
            let _ = tracing::debug_span!("connect", password = %password);
        }
    "#;
    let findings = scan(fixture);
    assert_eq!(
        findings.len(),
        2,
        "a span field that names a secret was not found: {findings:#?}"
    );
}

/// Tests, examples and benches do not run on a user's log, and `target/` is
/// output.
fn collect_sources(dir: &Path, in_src: bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "target" {
                continue;
            }
            collect_sources(&path, in_src || name == "src", out);
        } else if in_src && path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}
