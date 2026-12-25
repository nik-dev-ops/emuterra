//! The `authorized_keys` file as a list of raw lines (`sshd(8)`, "AUTHORIZED_KEYS
//! FILE FORMAT"), parsed for display and **never** re-serialised.
//!
//! ## The rule the module exists for
//!
//! Every line keeps its **raw bytes**, line terminator included. A line the
//! parser understands is a [`KeyEntry`]; a comment, a blank line, a line with a
//! quote that never closes, a key type this program does not know and bytes
//! that are not UTF-8 are all [`LineContent::Other`] and are written back
//! unchanged. The file is rebuilt only by concatenating raw lines
//! ([`crate::remote_keys::edit`]), so a line nobody understood can never be
//! damaged by an edit of another line.
//!
//! ## No dependency on the SSH engine
//!
//! A key is recognised by its type name and the type name **inside** the base64
//! blob, and its fingerprint is the SHA-256 of the decoded blob in base64
//! without padding — the form `ssh-keygen -lf` prints. A test compares it to
//! the engine's own fingerprint, so the two cannot drift.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;
use sha2::{Digest, Sha256};

/// The key types `sshd(8)` accepts in `authorized_keys`.
///
/// A type that is not in this list makes the line [`LineContent::Other`]: it is
/// shown as "not understood" and kept as it is.
const KEY_TYPES: &[&str] = &[
    "ssh-ed25519",
    "ssh-rsa",
    "ssh-dss",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];

/// The longest line this parser looks into. A longer line is kept as it is and
/// is [`LineContent::Other`]: the file comes from a server and has limits.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// The most lines of one file this program reads.
pub const MAX_LINES: usize = 100_000;

/// The SHA-256 of `bytes`, as lowercase hex — the version of a file.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// What a line holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineContent {
    /// A public key (with options and comment).
    Key(KeyEntry),
    /// A blank line.
    Blank,
    /// A comment line (`#`).
    Comment,
    /// Anything else. Kept byte for byte, never shown as a key.
    Unparsed,
}

/// One line of the file: its raw bytes and what they mean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The raw bytes, **including** the terminator (`\n` or `\r\n`), if any.
    pub raw: Vec<u8>,
    /// What the line holds.
    pub content: LineContent,
}

/// A key line of `authorized_keys`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEntry {
    /// The options field, verbatim (`from="192.0.2.0/24",no-pty`), or empty.
    pub options: String,
    /// The key type: `ssh-ed25519`, `ssh-rsa`, `sk-ssh-ed25519@openssh.com`, ...
    pub key_type: String,
    /// The base64 blob, verbatim.
    pub blob: String,
    /// The comment: everything after the blob, trimmed.
    pub comment: String,
    /// `SHA256:` + the base64 (no padding) of the SHA-256 of the decoded blob.
    pub fingerprint: String,
    /// The size in bits where the key has one (RSA, DSA, ECDSA, Ed25519).
    pub bits: Option<u32>,
}

/// A fact about a key worth a person's attention (NIST IR 7966). Only facts
/// that are on the line; nothing is guessed from a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyFlag {
    /// DSA keys are obsolete and disabled by default in OpenSSH.
    Dsa,
    /// An RSA key shorter than 3072 bits.
    RsaShort(u32),
    /// ECDSA on P-256 (informational).
    EcdsaP256,
    /// `expiry-time` is in the past.
    Expired,
}

impl KeyFlag {
    /// A stable machine name, for `--json`.
    pub fn as_str(&self) -> &'static str {
        match self {
            KeyFlag::Dsa => "dsa",
            KeyFlag::RsaShort(_) => "rsa-short",
            KeyFlag::EcdsaP256 => "ecdsa-p256",
            KeyFlag::Expired => "expired",
        }
    }
}

impl KeyEntry {
    /// The option names in the options field, in order, without values.
    ///
    /// Commas inside a quoted value do not split the field.
    pub fn option_names(&self) -> Vec<String> {
        split_options(&self.options)
            .into_iter()
            .map(|option| {
                option
                    .split('=')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase()
            })
            .collect()
    }

    /// The value of the option `name` (quotes removed), if it has one.
    pub fn option_value(&self, name: &str) -> Option<String> {
        split_options(&self.options).into_iter().find_map(|option| {
            let (key, value) = option.split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().trim_matches('"').to_string())
        })
    }

    /// Whether the line is a **certificate authority** (`cert-authority`): it
    /// trusts the certificates this key signs, and is not a user key.
    pub fn is_cert_authority(&self) -> bool {
        self.option_names()
            .iter()
            .any(|name| name == "cert-authority")
    }

    /// The facts worth a badge. `now_unix` is the current time in seconds.
    pub fn flags(&self, now_unix: i64) -> Vec<KeyFlag> {
        let mut flags = Vec::new();
        match self.key_type.as_str() {
            "ssh-dss" => flags.push(KeyFlag::Dsa),
            "ssh-rsa" => {
                if let Some(bits) = self.bits.filter(|bits| *bits < 3072) {
                    flags.push(KeyFlag::RsaShort(bits));
                }
            }
            "ecdsa-sha2-nistp256" => flags.push(KeyFlag::EcdsaP256),
            _ => {}
        }
        if let Some(expiry) = self.option_value("expiry-time") {
            if expiry_unix(&expiry).is_some_and(|at| at <= now_unix) {
                flags.push(KeyFlag::Expired);
            }
        }
        flags
    }
}

/// The parsed file: the lines, and what its end looks like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizedKeysFile {
    lines: Vec<Line>,
}

/// Why a file could not be parsed at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The file has more lines than [`MAX_LINES`].
    TooManyLines,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::TooManyLines => write!(f, "the file has more than {MAX_LINES} lines"),
        }
    }
}

impl std::error::Error for ParseError {}

impl AuthorizedKeysFile {
    /// Parses `bytes`. Every byte ends up in exactly one line.
    pub fn parse(bytes: &[u8]) -> Result<Self, ParseError> {
        let mut lines = Vec::new();
        for raw in bytes.split_inclusive(|byte| *byte == b'\n') {
            if lines.len() >= MAX_LINES {
                return Err(ParseError::TooManyLines);
            }
            lines.push(Line {
                raw: raw.to_vec(),
                content: classify(raw),
            });
        }
        Ok(Self { lines })
    }

    /// The lines, in file order.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The file's bytes: the raw lines, concatenated.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.lines
            .iter()
            .flat_map(|l| l.raw.iter().copied())
            .collect()
    }

    /// The key lines with their 1-based line numbers.
    pub fn keys(&self) -> impl Iterator<Item = (usize, &KeyEntry)> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| match &line.content {
                LineContent::Key(entry) => Some((i + 1, entry)),
                _ => None,
            })
    }

    /// The 1-based numbers of the lines that are neither keys, comments nor
    /// blank: what the dialog counts as "not understood".
    pub fn unparsed_lines(&self) -> Vec<usize> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.content == LineContent::Unparsed)
            .map(|(i, _)| i + 1)
            .collect()
    }

    /// Whether the file ends with a line terminator (an empty file does).
    pub fn ends_with_newline(&self) -> bool {
        self.lines.last().is_none_or(|l| l.raw.ends_with(b"\n"))
    }

    /// The terminator the file uses: `\r\n` when its last terminated line does.
    pub fn line_ending(&self) -> &'static [u8] {
        match self.lines.iter().rev().find(|l| l.raw.ends_with(b"\n")) {
            Some(line) if line.raw.ends_with(b"\r\n") => b"\r\n",
            _ => b"\n",
        }
    }

    /// The fingerprints of every key line, in file order (duplicates kept).
    pub fn fingerprints(&self) -> Vec<String> {
        self.keys().map(|(_, k)| k.fingerprint.clone()).collect()
    }
}

/// What one raw line is.
fn classify(raw: &[u8]) -> LineContent {
    if raw.len() > MAX_LINE_BYTES {
        return LineContent::Unparsed;
    }
    let Ok(text) = std::str::from_utf8(raw) else {
        return LineContent::Unparsed;
    };
    let text = text.trim_end_matches(['\n', '\r']);
    let trimmed = text.trim_start();
    if trimmed.trim().is_empty() {
        return LineContent::Blank;
    }
    if trimmed.starts_with('#') {
        return LineContent::Comment;
    }
    match parse_key_line(trimmed) {
        Some(entry) => LineContent::Key(entry),
        None => LineContent::Unparsed,
    }
}

/// The first three fields of a line: whitespace separates them, except that
/// the **first** field may hold double-quoted text (options such as
/// `command="echo a b"`); a `\"` inside quotes does not close them. The rest of
/// the line is the comment and has no quoting rules. `None` when a quote in
/// the first field is never closed.
fn fields(text: &str) -> Option<Vec<(usize, &str)>> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_quotes = false;
            }
            continue;
        }
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, &text[s..i]));
                if out.len() == 3 {
                    return Some(out);
                }
            }
        } else {
            if start.is_none() {
                start = Some(i);
            }
            // Quotes are special only in the first field, the options.
            if c == '"' && out.is_empty() {
                in_quotes = true;
            }
        }
    }
    if in_quotes {
        return None;
    }
    if let Some(s) = start {
        out.push((s, &text[s..]));
    }
    Some(out)
}

/// The key a line holds: optional options, a type, a blob, a comment.
///
/// As in OpenSSH, the options are **one** field, so the type is the first or
/// the second field; the blob must decode and carry the same type name.
fn parse_key_line(text: &str) -> Option<KeyEntry> {
    let parts = fields(text)?;
    for index in 0..parts.len().min(2) {
        let (_, key_type) = parts[index];
        if !KEY_TYPES.contains(&key_type) {
            continue;
        }
        let (blob_at, blob) = *parts.get(index + 1)?;
        let raw = STANDARD.decode(blob).ok()?;
        let (inner, rest) = read_string(&raw)?;
        if inner != key_type.as_bytes() {
            return None;
        }
        let options = if index == 1 {
            parts[0].1.to_string()
        } else {
            String::new()
        };
        let comment = text[blob_at + blob.len()..].trim().to_string();
        return Some(KeyEntry {
            options,
            key_type: key_type.to_string(),
            blob: blob.to_string(),
            comment,
            fingerprint: format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(&raw))),
            bits: bits_of(key_type, rest),
        });
    }
    None
}

/// An SSH `string`: a big-endian `u32` length and that many bytes.
fn read_string(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
    let end = 4usize.checked_add(length)?;
    Some((data.get(4..end)?, data.get(end..)?))
}

/// The size of a key in bits, from the blob after its type name.
fn bits_of(key_type: &str, rest: &[u8]) -> Option<u32> {
    let mpint_bits = |bytes: &[u8]| {
        let digits = bytes.iter().skip_while(|b| **b == 0).collect::<Vec<_>>();
        let first = **digits.first()?;
        u32::try_from((digits.len() - 1) * 8 + (8 - first.leading_zeros() as usize)).ok()
    };
    match key_type {
        "ssh-ed25519" | "sk-ssh-ed25519@openssh.com" => Some(256),
        "ecdsa-sha2-nistp256" | "sk-ecdsa-sha2-nistp256@openssh.com" => Some(256),
        "ecdsa-sha2-nistp384" => Some(384),
        "ecdsa-sha2-nistp521" => Some(521),
        // RSA: e, then n. DSA: p, then q, g, y.
        "ssh-rsa" => {
            let (_, rest) = read_string(rest)?;
            mpint_bits(read_string(rest)?.0)
        }
        "ssh-dss" => mpint_bits(read_string(rest)?.0),
        _ => None,
    }
}

/// The options split on commas outside quotes.
fn split_options(options: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, c) in options.char_indices() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_quotes = false;
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            out.push(&options[start..i]);
            start = i + 1;
        }
    }
    if start < options.len() {
        out.push(&options[start..]);
    }
    out.into_iter().filter(|o| !o.trim().is_empty()).collect()
}

/// `expiry-time` (`YYYYMMDD`, `YYYYMMDDHHMM`, `YYYYMMDDHHMMSS`, optional `Z`)
/// as unix seconds, read as UTC.
fn expiry_unix(value: &str) -> Option<i64> {
    let digits = value.strip_suffix(['Z', 'z']).unwrap_or(value);
    if !digits.bytes().all(|b| b.is_ascii_digit()) || !matches!(digits.len(), 8 | 12 | 14) {
        return None;
    }
    let number = |range: std::ops::Range<usize>| digits.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(4..6)?, number(6..8)?);
    let hour = if digits.len() >= 12 {
        number(8..10)?
    } else {
        0
    };
    let minute = if digits.len() >= 12 {
        number(10..12)?
    } else {
        0
    };
    let second = if digits.len() == 14 {
        number(12..14)?
    } else {
        0
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Hinnant's algorithm).
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A date and time (UTC) from unix seconds: `(year, month, day, h, m, s)`.
pub(crate) fn civil_from_unix(unix: i64) -> (i64, i64, i64, i64, i64, i64) {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, secs / 3600, secs % 3600 / 60, secs % 60)
}

/// Text that came from a server, made safe to **show**: control characters,
/// bidirectional overrides and isolates, and line separators become `?`, and
/// the result is cut at `max_chars` characters with an ellipsis.
///
/// The result is only ever displayed. It is never a path, a link or part of a
/// command.
pub fn sanitise_for_display(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (count, c) in text.chars().enumerate() {
        if count >= max_chars {
            out.push('\u{2026}');
            break;
        }
        let unsafe_char = c.is_control()
            || matches!(
                c,
                '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}'
            )
            || ('\u{202A}'..='\u{202E}').contains(&c)
            || ('\u{2066}'..='\u{2069}').contains(&c)
            || c == '\u{FEFF}';
        out.push(if unsafe_char { '?' } else { c });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed Ed25519 blob: type string + 32 bytes.
    fn ed25519_blob(seed: u8) -> String {
        let mut raw = Vec::new();
        raw.extend_from_slice(&11u32.to_be_bytes());
        raw.extend_from_slice(b"ssh-ed25519");
        raw.extend_from_slice(&32u32.to_be_bytes());
        raw.extend_from_slice(&[seed; 32]);
        STANDARD.encode(raw)
    }

    fn key_line(seed: u8, comment: &str) -> String {
        format!("ssh-ed25519 {} {comment}", ed25519_blob(seed))
    }

    #[test]
    fn a_plain_key_line_is_a_key() {
        let file =
            AuthorizedKeysFile::parse(format!("{}\n", key_line(1, "laptop@example")).as_bytes())
                .unwrap();
        let (number, entry) = file.keys().next().unwrap();
        assert_eq!(number, 1);
        assert_eq!(entry.key_type, "ssh-ed25519");
        assert_eq!(entry.comment, "laptop@example");
        assert_eq!(entry.options, "");
        assert_eq!(entry.bits, Some(256));
        assert!(entry.fingerprint.starts_with("SHA256:"));
    }

    #[test]
    fn options_with_quoted_commas_and_spaces_stay_one_field() {
        let line = format!(
            "from=\"192.0.2.0/24,198.51.100.7\",command=\"echo a, b\",no-pty {}",
            key_line(2, "ci runner")
        );
        let file = AuthorizedKeysFile::parse(line.as_bytes()).unwrap();
        let (_, entry) = file.keys().next().unwrap();
        assert_eq!(
            entry.options,
            "from=\"192.0.2.0/24,198.51.100.7\",command=\"echo a, b\",no-pty"
        );
        assert_eq!(entry.option_names(), ["from", "command", "no-pty"]);
        assert_eq!(entry.option_value("command").as_deref(), Some("echo a, b"));
        assert_eq!(entry.comment, "ci runner");
    }

    #[test]
    fn a_cert_authority_line_is_marked() {
        let line = format!("cert-authority,principals=\"ops\" {}", key_line(3, "ca"));
        let file = AuthorizedKeysFile::parse(line.as_bytes()).unwrap();
        assert!(file.keys().next().unwrap().1.is_cert_authority());
    }

    #[test]
    fn a_round_trip_is_byte_identical_for_every_kind_of_line() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"# a comment\r\n");
        bytes.extend_from_slice(format!("{}\r\n", key_line(1, "one")).as_bytes());
        bytes.extend_from_slice(b"\r\n");
        bytes.extend_from_slice(b"   \t \n");
        bytes.extend_from_slice(b"this is not a key\n");
        bytes.extend_from_slice(b"from=\"unterminated ssh-ed25519 AAAA\n");
        bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
        bytes.extend_from_slice(format!("{}\n", key_line(1, "one again")).as_bytes());
        bytes.extend_from_slice(key_line(4, "no final newline").as_bytes());
        let file = AuthorizedKeysFile::parse(&bytes).unwrap();
        assert_eq!(file.to_bytes(), bytes);
        assert!(!file.ends_with_newline());
        assert_eq!(file.keys().count(), 3);
        assert_eq!(file.unparsed_lines(), vec![5, 6, 7]);
    }

    #[test]
    fn a_blob_whose_inner_type_differs_is_not_a_key() {
        let line = format!("ssh-rsa {}", ed25519_blob(1));
        let file = AuthorizedKeysFile::parse(line.as_bytes()).unwrap();
        assert_eq!(file.keys().count(), 0);
        assert_eq!(file.unparsed_lines(), vec![1]);
    }

    #[test]
    fn a_private_key_header_is_not_a_key() {
        let file = AuthorizedKeysFile::parse(b"-----BEGIN OPENSSH PRIVATE KEY-----\n").unwrap();
        assert_eq!(file.keys().count(), 0);
    }

    #[test]
    fn crlf_is_the_files_line_ending() {
        let file =
            AuthorizedKeysFile::parse(format!("{}\r\n", key_line(1, "a")).as_bytes()).unwrap();
        assert_eq!(file.line_ending(), b"\r\n");
        let file = AuthorizedKeysFile::parse(b"").unwrap();
        assert_eq!(file.line_ending(), b"\n");
        assert!(file.ends_with_newline());
    }

    #[test]
    fn the_fingerprint_is_what_the_ssh_engine_computes() {
        let dir = std::env::temp_dir().join(format!("emuterra-rk-fp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let generated = emuterra_sshcore::keygen::generate(
            &dir,
            "fp_probe",
            emuterra_sshcore::keygen::KeyType::Ed25519,
            None,
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let file =
            AuthorizedKeysFile::parse(format!("{}\n", generated.public_line).as_bytes()).unwrap();
        assert_eq!(
            file.keys().next().unwrap().1.fingerprint,
            generated.fingerprint_sha256
        );
    }

    #[test]
    fn an_rsa_blob_reports_its_size() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&7u32.to_be_bytes());
        raw.extend_from_slice(b"ssh-rsa");
        raw.extend_from_slice(&3u32.to_be_bytes());
        raw.extend_from_slice(&[1, 0, 1]);
        // 2048 bits: a leading zero byte then 256 bytes with the top bit set.
        raw.extend_from_slice(&257u32.to_be_bytes());
        raw.push(0);
        raw.extend_from_slice(&[0x80; 256]);
        let line = format!("ssh-rsa {} old", STANDARD.encode(raw));
        let file = AuthorizedKeysFile::parse(line.as_bytes()).unwrap();
        let (_, entry) = file.keys().next().unwrap();
        assert_eq!(entry.bits, Some(2048));
        assert_eq!(entry.flags(0), vec![KeyFlag::RsaShort(2048)]);
    }

    #[test]
    fn an_expiry_in_the_past_is_flagged_and_one_in_the_future_is_not() {
        let past = format!("expiry-time=\"20200101\" {}", key_line(5, "a"));
        let future = format!("expiry-time=\"20990101Z\" {}", key_line(6, "b"));
        let now = 1_800_000_000; // 2027
        let file = AuthorizedKeysFile::parse(format!("{past}\n{future}\n").as_bytes()).unwrap();
        let flags: Vec<_> = file.keys().map(|(_, k)| k.flags(now)).collect();
        assert_eq!(flags, vec![vec![KeyFlag::Expired], vec![]]);
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_unix(1_800_000_000), (2027, 1, 15, 8, 0, 0));
        assert_eq!(
            days_from_civil(2027, 1, 15) * 86_400 + 8 * 3600,
            1_800_000_000
        );
    }

    #[test]
    fn server_text_is_made_safe_to_show() {
        let shown = sanitise_for_display("a\u{202E}b\x1b[31mc\nd\u{2066}", 100);
        assert_eq!(shown, "a?b?[31mc?d?");
        let long = sanitise_for_display(&"x".repeat(50), 10);
        assert_eq!(long.chars().count(), 11);
        assert!(long.ends_with('\u{2026}'));
    }
}
