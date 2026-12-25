//! The **URL rules**, in one place.
//!
//! ## Why this module exists
//!
//! Two features need to agree about what a URL is, and they were written by two
//! different tasks:
//!
//! * the **highlighter**'s `Url` matcher, which underlines a URL, and
//! * the **window**, which opens a URL when a person `Ctrl`+clicks it.
//!
//! A highlighter that underlines `http://example.com/a` and an opener that
//! opens `http://example.com` are two answers to one question, and the second
//! one is the one a person notices: the underlined text is not the text that
//! opens. So the rule lives here, and both sides call it.
//!
//! ## The rules
//!
//! 1. **A scheme, then `://`.** `http`, `https`, `ftp` and `file` — the four
//!    the `Url` matcher has always accepted. The scheme must **start a word**:
//!    `xhttp://a` is not a URL.
//! 2. **To the next whitespace, and no further.** The URL is **not**
//!    punctuation-aware: the closing bracket and the full stop of the sentence it sits
//!    in are **part of it**.
//! 3. **The scheme allow-list is separate** from the detection. A URL is
//!    *detected* by the rules above and *opened* only when its scheme is one
//!    the operating system is allowed to be asked about — see
//!    [`scheme_is_allowed`].
//!
//! ## A URL that wraps across two rows
//!
//! The highlighter matches **one row at a time**, so a URL that a program printed
//! across the end of a row is matched in the first row only. A person who clicks the
//! tail of it wants the **whole** URL opened, and [`at_visual_cell`] joins the rows a
//! wrap continues across before it looks for the URL — so the string that is opened
//! and the string that is underlined are the same one.

use std::sync::OnceLock;

use regex::Regex;
use unicode_width::UnicodeWidthChar;

use crate::grid::Grid;
use crate::hyperlink::Link;

/// The schemes a URL may have.
///
/// **The list, in one place**: the `Url` matcher's pattern, the allow-list the
/// opener checks and the documentation all name these four, and a fifth has to
/// be added here first.
pub const SCHEMES: [&str; 4] = ["http", "https", "ftp", "file"];

/// The pattern the `Url` matcher uses.
///
/// `(?i)` because a scheme is case-insensitive (`HTTP://a` is a URL), and the
/// character class stops at **whitespace** — and nowhere else.
///
/// ## Why the punctuation is **not** trimmed
///
/// An earlier version of this matcher stopped at the end of the URL **and** dropped a
/// trailing run of `).,;:'"`, on the reasoning that a URL in a sentence does not include
/// the sentence's punctuation.
///
/// ```text
/// see http://example.com/x).
/// ```
///
/// Underlines `http://example.com/x).` — the closing bracket and the full stop
/// **included**.
///
/// ## Only `http` and `https` are **underlined**
///
/// [`SCHEMES`] is the *opener's* allow-list, a different question; a scheme that is not
/// underlined cannot be clicked.
pub const URL_PATTERN: &str = r#"(?i)https?://[^\s]+"#;

/// The same pattern **case-sensitively**: the scheme must be written in lower
/// case.
///
/// The other four match the scheme whatever its case, so the rule is a **per-definition** one
/// and the two patterns are two constants rather than one pattern with a flag.
pub const URL_PATTERN_CASE_SENSITIVE: &str = r#"https?://[^\s]+"#;

/// The compiled pattern, once.
///
/// A [`OnceLock`] rather than a `LazyLock` because `std` is enough and the
/// crate's MSRV is pinned: `LazyLock` arrived in 1.80 and the toolchain file
/// says 1.99, so either would do — `OnceLock` is the one the rest of the
/// repository uses.
fn url_regex(case_sensitive: bool) -> &'static Regex {
    static INSENSITIVE: OnceLock<Regex> = OnceLock::new();
    static SENSITIVE: OnceLock<Regex> = OnceLock::new();
    if case_sensitive {
        SENSITIVE.get_or_init(|| {
            Regex::new(URL_PATTERN_CASE_SENSITIVE)
                .expect("the URL pattern is a constant and it compiles")
        })
    } else {
        INSENSITIVE.get_or_init(|| {
            Regex::new(URL_PATTERN).expect("the URL pattern is a constant and it compiles")
        })
    }
}

/// The byte ranges of the URLs in `text`.
///
/// The same rule the `Url` matcher applies, in the same place: the matcher
/// calls this function, so the underlined text and the opened text cannot be
/// two different answers.
///
/// The ranges are **byte** ranges, because that is what the caller has (a
/// `&str` is indexed by bytes) and what [`crate::syntax::Span`] is built from.
pub fn ranges(text: &str) -> Vec<(usize, usize)> {
    ranges_with(text, false)
}

/// The byte ranges of the URLs in `text`, **with the definition's case rule**.
pub fn ranges_with(text: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for m in url_regex(case_sensitive).find_iter(text) {
        let s = m.start();
        // `xhttp://a` is not a URL: the scheme must start a word.
        if s > 0 && is_scheme_continuation(text.as_bytes()[s - 1]) {
            continue;
        }
        out.push((s, m.end()));
    }
    out
}

/// The scheme of a URL, **as it was written** — `http`, `https`, `ftp` or
/// `file`.
///
/// `None` when the text does not start with a scheme and `://`. The **whole**
/// scheme is read, so `httpx://a` is `httpx` and not `http` with a suffix.
/// The case is left as it was, because a scheme is compared case-insensitively
/// where it matters and a borrowed slice costs no allocation.
pub fn scheme(url: &str) -> Option<&str> {
    let (scheme, _) = url.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    if !scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-')
    {
        return None;
    }
    Some(scheme)
}

/// May this URL be handed to the operating system?
///
/// **The allow-list is `http`, `https`, `ftp` and `file`** — and nothing else.
/// A terminal prints what a program printed, and a program prints whatever it
/// was told to print: `javascript:`, `data:` and `ms-msdt:` are all things a
/// hostile log line can carry, and an operating system's URL handler is not a
/// place to be handed one of those.
///
/// **`file` is on the list only when the person opted in** (`terminal.url_allow_file`,
/// default off, [`set_file_links_allowed`]): a link in remote output that launches a
/// local file is one click from local code execution, and for an SSH tab its path
/// means a *local* path.
pub fn scheme_is_allowed(url: &str) -> bool {
    match scheme(url) {
        Some(s) if s.eq_ignore_ascii_case("file") => file_links_allowed(),
        Some(s) => SCHEMES.iter().any(|a| s.eq_ignore_ascii_case(a)),
        None => false,
    }
}

static FILE_LINKS_ALLOWED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Sets the process-wide `terminal.url_allow_file` opt-in (default off).
pub fn set_file_links_allowed(allowed: bool) {
    FILE_LINKS_ALLOWED.store(allowed, std::sync::atomic::Ordering::Relaxed);
}

/// Whether `file:` links may be opened (the opt-in).
pub fn file_links_allowed() -> bool {
    FILE_LINKS_ALLOWED.load(std::sync::atomic::Ordering::Relaxed)
}

/// What may not stand directly in front of a URL's scheme: a letter, a digit,
/// `/`, `.` or `-`, so `xhttp://a` and `1.//a` are not URLs.
pub(crate) fn is_scheme_continuation(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-')
}

/// The URL under the cell `(row, col)` of the **visible** screen.
///
/// ## What "the visible screen" means
///
/// The row is a **viewport** row, not a live-screen row: the person is looking
/// at the history, and a URL that is on the screen is the one that must open.
/// The rows are read through the viewport, exactly as the painter reads them.
///
/// ## The wrapped case
///
/// The rows a wrap continues across are **joined** before the URL is looked
/// for, and the pointer's cell is mapped into the joined text. So a URL that
/// the program printed across the end of a row is found whole, and the string
/// that is opened is the whole URL — the same string the highlighter
/// underlines in the first row.
///
/// ## Why the join is a plain concatenation
///
/// A wrapped row is **full** — that is what a wrap means — so the rows of a
/// group carry no padding and no separator is needed. A URL cannot contain a
/// space anyway, so nothing is lost by not inserting one.
pub fn at_visual_cell(grid: &Grid, row: u16, col: u16) -> Option<String> {
    let rows = grid.rows();
    if row >= rows {
        return None;
    }
    let row = row as usize;
    // The **group** of rows the pointer's row belongs to: the rows before it
    // that a wrap continues across, and the rows after it that they continue
    // into.
    let mut first = row;
    while first > 0 && grid.viewport_row_is_wrapped((first - 1) as u16) {
        first -= 1;
    }
    let mut last = row;
    while (last as u16) + 1 < rows && grid.viewport_row_is_wrapped(last as u16) {
        last += 1;
    }

    let mut joined = String::new();
    let mut at = None;
    for r in first..=last {
        let text = grid.viewport_row_text(r as u16);
        if r == row {
            at = Some(joined.len() + byte_offset_of_column(&text, col as usize)?);
        }
        joined.push_str(&text);
    }
    let at = at?;
    let (s, e) = ranges(&joined)
        .into_iter()
        .find(|(s, e)| *s <= at && at < *e)?;
    Some(joined[s..e].to_string())
}

/// The scheme a text names, even when the text is **not** a URL.
///
/// `javascript:alert(1)` has no `://` and is therefore not a URL — and it is
/// exactly the shape that must not be handed to the operating system. This
/// reads the part before the `:` when it looks like a scheme, so that a
/// refusal can **name** it instead of saying "this is not a URL".
pub fn scheme_prefix(text: &str) -> Option<&str> {
    let (prefix, _) = text.split_once(':')?;
    if prefix.is_empty() {
        return None;
    }
    if !prefix
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-')
    {
        return None;
    }
    Some(prefix)
}

/// The byte offset of the cell **column** `col` in `text`.
///
/// The text of a row is the row's characters, and a wide character occupies
/// **two** columns and one character — which is why the walk counts *widths*
/// and not characters. The grid skips the continuation cell of a wide
/// character when it builds the row's text, so the widths and the columns
/// agree.
fn byte_offset_of_column(text: &str, col: usize) -> Option<usize> {
    let mut width = 0usize;
    for (i, c) in text.char_indices() {
        if width >= col {
            return Some(i);
        }
        width += UnicodeWidthChar::width(c).unwrap_or(0);
    }
    if width >= col {
        Some(text.len())
    } else {
        None
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// The links of `OSC 8`
// ─────────────────────────────────────────────────────────────────────────────

/// What is under the pointer: a URL found in the text, or a link a program
/// opened.
///
/// ## Why there is one type and not two questions
///
/// A program may print `https://example.com/a` as ordinary text **and** open a
/// link over it (`OSC 8`). The two are the same string with two different
/// meanings: the text is what a person reads, the link is what a `Ctrl`+click
/// opens. Asking about them separately is how a window ends up with two
/// answers to "what is under the pointer" — and the second one is the one
/// that opens something.
///
/// So there is **one** function ([`target_at_visual_cell`]) and one type, and
/// a link **wins** over the text it covers: a cell inside an `OSC 8` span is
/// **one** target and not two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A URL found in the text, by the rules above.
    Url(String),
    /// A link a program opened (`OSC 8`).
    Link {
        /// The link itself: the target and the `id=` the program gave it.
        link: Link,
        /// The text the person sees — the whole span, across a wrap.
        text: String,
    },
}

impl Target {
    /// The URL this target points at.
    pub fn url(&self) -> &str {
        match self {
            Target::Url(url) => url,
            Target::Link { link, .. } => &link.url,
        }
    }

    /// The text the person sees, if the target is a link.
    pub fn visible_text(&self) -> Option<&str> {
        match self {
            Target::Url(_) => None,
            Target::Link { text, .. } => Some(text),
        }
    }
}

/// What is under the pointer at the **visible** cell `(row, col)`.
///
/// A **link wins** over the text it covers: the cell is one target and not
/// two, and the link is the one that says what a click would open.
pub fn target_at_visual_cell(grid: &Grid, row: u16, col: u16) -> Option<Target> {
    if let Some((link, text)) = grid.link_at_with_text(row, col) {
        return Some(Target::Link {
            link: link.clone(),
            text,
        });
    }
    at_visual_cell(grid, row, col).map(Target::Url)
}

/// The host a URL names, if it names one.
///
/// The authority of the URL: everything between `://` and the path, without
/// the userinfo and without the port. `None` when the URL has no host — a
/// `file:///var/log` has none, and there is nothing to compare.
pub fn host_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = match authority.rsplit_once('@') {
        Some((_user, host)) => host,
        None => authority,
    };
    // The port is not part of the host.
    let host = match host.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
        _ => host,
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

/// The host a piece of **visible text** names, if it names one.
///
/// The text of a link is whatever the program printed, and it may be a URL
/// (`https://bank.example/login`), a bare host (`bank.example`) or a word
/// (`Log in`). Only the first two name a host; a word names none, and a
/// phrase with a space in it names none either.
pub fn visible_host(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return None;
    }
    if text.contains("://") {
        return host_of(text);
    }
    // A bare host: it has a dot, and every character of it may be in a host
    // name. `Log in` has a space and is out already; `not a host.` has a dot
    // and ends in a full stop, and a full stop is not in a host name.
    if !text.contains('.') {
        return None;
    }
    let ok = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_');
    if !ok {
        return None;
    }
    Some(text.to_ascii_lowercase())
}

/// The two hosts, when the visible text of a link names **another** machine
/// than the link points at.
///
/// `None` when they are the same, when the text names no host at all
/// (`Log in`) or when the target has no host (`file:///var/log`).
///
/// ## Why this is a question and not a rule
///
/// The text of an `OSC 8` link is **whatever the program printed**. A program
/// that prints `https://bank.example` and points the link at
/// `https://evil.example` is the phishing shape, and the only thing that
/// catches it is the person reading **both**. So the answer is the pair of
/// hosts, and the caller shows them.
pub fn link_text_mismatch(visible: &str, target: &str) -> Option<(String, String)> {
    let visible = visible_host(visible)?;
    let target = host_of(target)?;
    if visible.eq_ignore_ascii_case(&target) {
        None
    } else {
        Some((visible, target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_is_found_and_the_sentences_punctuation_is_part_of_it() {
        // The URL runs to the next whitespace and stops there.
        let text = "see http://example.com/x).";
        let r = ranges(text);
        assert_eq!(r.len(), 1);
        assert_eq!(&text[r[0].0..r[0].1], "http://example.com/x).");
    }

    #[test]
    fn the_scheme_must_start_a_word() {
        assert!(ranges("xhttp://example.com").is_empty());
        assert_eq!(ranges(" http://example.com").len(), 1);
    }

    /// **Observed in other clients**: the *Unix shell script* template does not
    /// underline an upper-case URL, and the other four templates do. The rule is
    /// therefore the **definition's**, and this is the function that carries it.
    #[test]
    fn the_case_rule_is_the_definitions() {
        assert_eq!(ranges("HTTP://example.com").len(), 1);
        assert!(
            ranges_with("HTTP://example.com", true).is_empty(),
            "a case-sensitive definition does not match an upper-case scheme"
        );
        assert_eq!(
            ranges_with("http://example.com", true).len(),
            1,
            "and it does match a lower-case one"
        );
        // The **rest** of the URL is not case-sensitive: only the scheme is
        // written out in the pattern.
        assert_eq!(
            ranges_with("http://EXAMPLE.com/x", true).len(),
            1,
            "the path is not the scheme"
        );
    }

    #[test]
    fn the_url_stops_at_the_next_whitespace() {
        let text = "see http://example.com/a and more";
        let r = ranges(text);
        assert_eq!(&text[r[0].0..r[0].1], "http://example.com/a");
    }

    #[test]
    fn the_scheme_is_read_whole() {
        assert_eq!(scheme("https://example.com"), Some("https"));
        assert_eq!(scheme("HTTPS://example.com"), Some("HTTPS"));
        assert_eq!(scheme("httpx://example.com"), Some("httpx"));
        assert_eq!(scheme("example.com"), None);
        assert_eq!(scheme("://example.com"), None);
    }

    #[test]
    fn only_the_web_schemes_may_be_opened_by_default() {
        assert!(scheme_is_allowed("http://example.com"));
        assert!(scheme_is_allowed("https://example.com"));
        assert!(scheme_is_allowed("ftp://example.com"));
        assert!(!scheme_is_allowed("file:///tmp/a"), "file: is opt-in");
        assert!(scheme_is_allowed("HTTP://example.com"));
        assert!(!scheme_is_allowed("javascript:alert(1)"));
        assert!(!scheme_is_allowed("data:text/html,<b>x</b>"));
        assert!(!scheme_is_allowed("ms-msdt:/id"));
        assert!(!scheme_is_allowed("example.com"));
    }
}
