//! The **redaction** — the credentials masked before anything leaves the
//! machine.
//!
//! **The redaction masks credentials, not addresses**. Masking every address
//! would make the assistant useless for a terminal product (every error
//! message names a host) and would not reduce a leak: **an address is not a
//! secret**.
//!
//! ## The credentials that are masked
//!
//! | Rule | What it is |
//! |------|------------|
//! | `sk-…` | an OpenAI-style key |
//! | `AKIA…` | an AWS access key id |
//! | `password=`, `passwd=`, `token=`, `api_key=` | an assignment |
//! | `Bearer …` | an HTTP authorization header |
//! | a JSON web token | three base64url segments and two dots |
//! | a PEM private-key block | `-----BEGIN … PRIVATE KEY-----` |
//!
//! ## What is **not** masked
//!
//! - **An address** — an IP, a host name, a port.
//! - **A path, a command, a log line** — the **context** is the point of the
//!   feature: the command, the file and the log are what go to the server.
//! - **The word "password" in prose** — a rule that cries wolf is switched
//!   off within a week, so a rule needs the credential and not the word.
//!
//! ## The marker's shape
//!
//! The marker is **`«redacted»`** — the same shape `emuterra-secrets`'s
//! `Secret` prints in its `Debug` and its `Display`, because a secret is
//! never printed in this program and a reader (and a test) recognises the
//! one shape.
//!
//! ## The rules of this module
//!
//! - **It is a pure function.** No clock, no thread, no socket, no I/O, so
//!   every rule is a test with nothing else running.
//! - **An ordinary text is unchanged.** The redactor that mangles ordinary
//!   text is a redactor people turn off.
//! - **The switch is `ai.redact`**, and the default is **on**. The switch is
//!   read out of the schema — this module holds **no copy** of a default.

use emuterra_session::settings::Settings;

/// The marker that replaces a credential.
///
/// The same shape `emuterra-secrets`'s `Secret` prints, because a secret is
/// never printed in this program and one shape is one thing a reader and a
/// test recognise.
pub const MARKER: &str = "«redacted»";

/// The **redactor** — the switch and the rules.
///
/// The switch is `ai.redact`; there are six rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Redactor {
    enabled: bool,
}

impl Redactor {
    /// A redactor that is **on** or **off**, without the settings.
    ///
    /// The tests use it, and a caller that already knows the answer uses it.
    pub fn new(enabled: bool) -> Redactor {
        Redactor { enabled }
    }

    /// **Reads the switch out of the settings.**
    ///
    /// `ai.redact` is the schema's own key and this is its **first
    /// reader**. A key that is absent falls back to the schema's own
    /// default, so this module holds no second copy of it.
    pub fn from_settings(settings: &Settings) -> Redactor {
        Redactor {
            enabled: settings.bool_or_default("ai.redact"),
        }
    }

    /// Whether the redaction is **on**.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// **Masks the credentials** of a text.
    ///
    /// The text comes back **unchanged** when the switch is off — a person
    /// who turned the redaction off gets the text they asked for and not a
    /// surprise.
    pub fn redact(&self, text: &str) -> String {
        if self.enabled {
            redact(text)
        } else {
            text.to_string()
        }
    }
}

/// **Masks the credentials of a text** — the rules, with the switch on.
///
/// This is the free function of the module: it is the answer to "what does
/// the redaction do to this text", with nothing else in it.
pub fn redact(text: &str) -> String {
    let text = mask_pem_blocks(text);
    let text = mask_json_web_tokens(&text);
    let text = mask_openai_keys(&text);
    let text = mask_aws_access_key_ids(&text);
    let text = mask_provider_tokens(&text);
    let text = mask_bearer_headers(&text);
    mask_assignments(&text)
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// A **PEM private-key block** — from `-----BEGIN` to the matching `-----END`.
///
/// The whole block goes, body and markers: a private key in halves is still a
/// private key.
fn mask_pem_blocks(text: &str) -> String {
    let mut ranges = Vec::new();
    let mut from = 0usize;
    while let Some(begin) = text[from..].find("-----BEGIN ") {
        let start = from + begin;
        // The header names the kind of the block; only a **private** key is
        // one.
        let Some(key_end) = text[start..].find("PRIVATE KEY-----") else {
            break;
        };
        let body_end = start + key_end + "PRIVATE KEY-----".len();
        let Some(end_marker) = text[body_end..].find("-----END ") else {
            break;
        };
        let end_start = body_end + end_marker;
        let Some(end_key) = text[end_start..].find("PRIVATE KEY-----") else {
            break;
        };
        let end = end_start + end_key + "PRIVATE KEY-----".len();
        ranges.push((start, end));
        from = end;
    }
    mask_ranges(text, ranges)
}

/// A **JSON web token** — three base64url segments and two dots.
///
/// The header of a JWT is the base64url of a JSON object, so it begins with
/// `eyJ`. A dotted word that does not begin that way is a dotted word — a
/// file name, a host name — and an ordinary text is not to be mangled.
fn mask_json_web_tokens(text: &str) -> String {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !is_token_byte(bytes[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && is_token_byte(bytes[i]) {
            i += 1;
        }
        let candidate = &text[start..i];
        if is_json_web_token(candidate) {
            ranges.push((start, i));
        }
    }
    mask_ranges(text, ranges)
}

/// Whether a dotted word is a **JSON web token**.
fn is_json_web_token(candidate: &str) -> bool {
    let parts: Vec<&str> = candidate.split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    if !parts
        .iter()
        .all(|part| part.len() >= 8 && part.bytes().all(is_base64url))
    {
        return false;
    }
    // The header is a JSON object, so it is base64url of `{"…` — `eyJ`.
    parts[0].starts_with("eyJ")
}

/// An **OpenAI-style key** — `sk-` and a long tail.
///
/// The tail is at least sixteen characters, so the word "sk-" in a sentence
/// and a short identifier are not credentials.
fn mask_openai_keys(text: &str) -> String {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while let Some(found) = text[i..].find("sk-") {
        let start = i + found;
        let preceded_by_word = start > 0 && is_word_byte(bytes[start - 1]);
        let tail_start = start + 3;
        let mut end = tail_start;
        while end < bytes.len() && is_base64url(bytes[end]) {
            end += 1;
        }
        if !preceded_by_word && end - tail_start >= 16 {
            ranges.push((start, end));
            i = end;
        } else {
            i = start + 3;
        }
    }
    mask_ranges(text, ranges)
}

/// An **AWS access key id** — `AKIA` and sixteen upper-case characters.
fn mask_aws_access_key_ids(text: &str) -> String {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while let Some(found) = text[i..].find("AKIA") {
        let start = i + found;
        let preceded_by_word = start > 0 && is_word_byte(bytes[start - 1]);
        let tail_start = start + 4;
        let mut end = tail_start;
        while end < bytes.len() && is_upper_alnum(bytes[end]) {
            end += 1;
        }
        if !preceded_by_word && end - tail_start == 16 {
            ranges.push((start, end));
            i = end;
        } else {
            i = start + 4;
        }
    }
    mask_ranges(text, ranges)
}

/// **Provider tokens** by their fixed prefix: GitHub (`ghp_`,
/// `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`), Slack (`xox?-`), Google API
/// keys (`AIza`) and Stripe (`sk_live_`, `rk_live_`, `sk_test_`).
///
/// Each needs a long tail of token characters, so the bare prefix in prose is
/// left alone.
fn mask_provider_tokens(text: &str) -> String {
    // (prefix, the shortest tail that makes it a credential)
    const PREFIXES: &[(&str, usize)] = &[
        ("github_pat_", 20),
        ("ghp_", 30),
        ("gho_", 30),
        ("ghu_", 30),
        ("ghs_", 30),
        ("ghr_", 30),
        ("xoxb-", 12),
        ("xoxa-", 12),
        ("xoxp-", 12),
        ("xoxr-", 12),
        ("xoxs-", 12),
        ("AIza", 30),
        ("sk_live_", 16),
        ("rk_live_", 16),
        ("sk_test_", 16),
    ];
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let hit = PREFIXES
            .iter()
            .find(|(prefix, _)| bytes[i..].starts_with(prefix.as_bytes()));
        let Some((prefix, min_tail)) = hit else {
            i += 1;
            continue;
        };
        let preceded_by_word = i > 0 && is_word_byte(bytes[i - 1]);
        let tail_start = i + prefix.len();
        let mut end = tail_start;
        while end < bytes.len() && is_base64url(bytes[end]) {
            end += 1;
        }
        if !preceded_by_word && end - tail_start >= *min_tail {
            ranges.push((i, end));
            i = end;
        } else {
            i += prefix.len();
        }
    }
    mask_ranges(text, ranges)
}

/// A **`Bearer` header** — the token after the word.
///
/// The word itself stays: the reader of a redacted log still sees that a
/// header was there.
fn mask_bearer_headers(text: &str) -> String {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(word) = find_word(text, i, "Bearer") else {
            i += 1;
            continue;
        };
        let mut j = word + "Bearer".len();
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        let mut end = j;
        while end < bytes.len() && is_bearer_byte(bytes[end]) {
            end += 1;
        }
        if end > j && end - j >= 8 && !text[j..end].starts_with(MARKER) {
            ranges.push((j, end));
            i = end;
        } else {
            i = word + 1;
        }
    }
    mask_ranges(text, ranges)
}

/// An **assignment** — `password=`, `passwd=`, `token=`, `api_key=`.
///
/// The key and the `=` stay: the reader of a redacted log still sees **what**
/// was there and not only that something was.
fn mask_assignments(text: &str) -> String {
    const KEYS: &[&str] = &[
        "password",
        "passwd",
        "passphrase",
        "secret_access_key",
        "secret",
        "token",
        "api_key",
        "api-key",
        "apikey",
    ];
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        // `DB_PASSWORD=` and `GITHUB_TOKEN=` are credentials: an underscore or a
        // hyphen before the key is a separator. `mypassword=` is one word.
        let preceded_by_word = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
        let mut matched = None;
        for key in KEYS {
            if starts_with_ignore_case(text, i, key) {
                matched = Some(*key);
                break;
            }
        }
        let Some(key) = matched else {
            i += 1;
            continue;
        };
        let mut j = i + key.len();
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'=' {
            i += 1;
            continue;
        }
        j += 1;
        // The value follows the `=` **directly**: `token= is not a value` is
        // a sentence and not an assignment, and a rule that masks prose is a
        // rule that cries wolf.
        // A quoted value runs to the closing quote (it may hold spaces).
        let quote = bytes.get(j).copied().filter(|b| matches!(b, b'"' | b'\''));
        if quote.is_some() {
            j += 1;
        }
        let value_start = j;
        if let Some(quote) = quote {
            while j < bytes.len() && bytes[j] != quote && bytes[j] != b'\n' {
                j += 1;
            }
        } else {
            while j < bytes.len() && is_value_byte(bytes[j]) {
                j += 1;
            }
        }
        if preceded_by_word || j == value_start {
            i += 1;
            continue;
        }
        ranges.push((value_start, j));
        i = j;
    }
    mask_ranges(text, ranges)
}

// ---------------------------------------------------------------------------
// The helpers
// ---------------------------------------------------------------------------

/// **Replaces the ranges** with the marker — the ranges in order, the
/// overlaps skipped.
fn mask_ranges(text: &str, mut ranges: Vec<(usize, usize)>) -> String {
    if ranges.is_empty() {
        return text.to_string();
    }
    ranges.sort_by_key(|(start, _)| *start);
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for (start, end) in ranges {
        if start < last || end > text.len() || start >= end {
            continue;
        }
        out.push_str(&text[last..start]);
        out.push_str(MARKER);
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

/// Finds the word `word` at `from`, on a **word boundary**.
///
/// The scan is over **bytes**: the text may hold the marker (which is not
/// ASCII), and a byte-wise walk that lands inside a character would panic.
fn find_word(text: &str, from: usize, word: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let needle = word.as_bytes();
    let mut i = from;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !is_word_byte(bytes[i - 1]);
            let after = i + needle.len();
            let after_ok = after >= bytes.len() || !is_word_byte(bytes[after]);
            if before_ok && after_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Whether `text` holds `word` at `at`, ignoring the case.
///
/// Over **bytes**, for the same reason as [`find_word`].
fn starts_with_ignore_case(text: &str, at: usize, word: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = word.as_bytes();
    at + needle.len() <= bytes.len() && bytes[at..at + needle.len()].eq_ignore_ascii_case(needle)
}

/// A byte of a **word** — a letter, a digit or an underscore.
///
/// The hyphen is **not** one: `--password=…` is an option and not a word
/// inside another word.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// A byte of a **base64url** token.
fn is_base64url(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// A byte of a **dotted token** — base64url and the dot.
fn is_token_byte(byte: u8) -> bool {
    is_base64url(byte) || byte == b'.'
}

/// A byte of a **bearer token**.
fn is_bearer_byte(byte: u8) -> bool {
    is_base64url(byte) || matches!(byte, b'.' | b'+' | b'/' | b'=' | b'~')
}

/// A byte of an **upper-case alphanumeric** run.
fn is_upper_alnum(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit()
}

/// A byte of an **assignment's value**.
fn is_value_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'_' | b'.' | b'~' | b'+' | b'/' | b'=' | b':' | b'%' | b'@'
        )
}
