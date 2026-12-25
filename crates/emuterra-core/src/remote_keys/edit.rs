//! Planning an edit of an `authorized_keys` file — **pure**, no I/O.
//!
//! An edit is an operation on exactly the lines the person picked, never a
//! rewrite from a dialog's state: [`plan_remove`] drops the lines whose key is
//! one of the chosen fingerprints and [`plan_add`] appends one line. Every
//! other line keeps its bytes, its terminator and its place. The result is
//! checked by [`Edit::verify`] against the file it was computed from, so a bug
//! in the planner is caught before anything is written.

use crate::remote_keys::parse::{AuthorizedKeysFile, KeyEntry, LineContent};

/// The longest public key line this program accepts as input.
const MAX_INPUT_BYTES: usize = 16 * 1024;

/// Why the text offered as a key is not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyInputError {
    /// Nothing but whitespace.
    Empty,
    /// More than one line: one key at a time.
    MultipleLines,
    /// A private key. It is never sent and never accepted.
    PrivateKey,
    /// Not a public key line (type, base64 blob, optional comment).
    NotAPublicKey,
    /// The line is longer than the limit.
    TooLong,
}

impl std::fmt::Display for KeyInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            KeyInputError::Empty => "no key was given",
            KeyInputError::MultipleLines => "give one public key line at a time",
            KeyInputError::PrivateKey => {
                "this is a private key; only a public key (ssh-ed25519 AAAA...) is accepted"
            }
            KeyInputError::NotAPublicKey => "this is not an OpenSSH public key line",
            KeyInputError::TooLong => "the key line is too long",
        })
    }
}

impl std::error::Error for KeyInputError {}

/// A validated public key line, ready to be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKeyLine {
    line: String,
    entry: KeyEntry,
}

impl PublicKeyLine {
    /// Validates `input`: one line, a public key, never a private key.
    pub fn parse(input: &str) -> Result<Self, KeyInputError> {
        if input.contains("PRIVATE KEY") {
            return Err(KeyInputError::PrivateKey);
        }
        if input.len() > MAX_INPUT_BYTES {
            return Err(KeyInputError::TooLong);
        }
        let line = input.trim();
        if line.is_empty() {
            return Err(KeyInputError::Empty);
        }
        if line.contains(['\n', '\r']) {
            return Err(KeyInputError::MultipleLines);
        }
        if line.chars().any(char::is_control) {
            return Err(KeyInputError::NotAPublicKey);
        }
        let file =
            AuthorizedKeysFile::parse(line.as_bytes()).map_err(|_| KeyInputError::TooLong)?;
        match file.lines().first().map(|l| &l.content) {
            Some(LineContent::Key(entry)) => Ok(Self {
                line: line.to_string(),
                entry: entry.clone(),
            }),
            _ => Err(KeyInputError::NotAPublicKey),
        }
    }

    /// The same key with `options` in front (`from="192.0.2.0/24"`). The
    /// options are validated by parsing the combined line again.
    pub fn with_options(&self, options: &str) -> Result<Self, KeyInputError> {
        let options = options.trim();
        if options.is_empty() {
            return Ok(self.clone());
        }
        if self.entry.options.is_empty() {
            let combined = format!("{options} {}", self.line);
            let parsed = Self::parse(&combined)?;
            if parsed.entry.options != options || parsed.entry.blob != self.entry.blob {
                return Err(KeyInputError::NotAPublicKey);
            }
            Ok(parsed)
        } else {
            Err(KeyInputError::NotAPublicKey)
        }
    }

    /// The line, without a terminator.
    pub fn line(&self) -> &str {
        &self.line
    }

    /// The parsed entry.
    pub fn entry(&self) -> &KeyEntry {
        &self.entry
    }

    /// The key's fingerprint.
    pub fn fingerprint(&self) -> &str {
        &self.entry.fingerprint
    }
}

/// A line an edit removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovedLine {
    /// 1-based line number in the file the edit was planned on.
    pub line_number: usize,
    /// The key's fingerprint.
    pub fingerprint: String,
    /// The key's comment (server text: sanitise before showing).
    pub comment: String,
}

/// Why an edit cannot be planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// Nothing was selected.
    NothingSelected,
    /// A selected fingerprint is not in the file (it was removed meanwhile).
    NotPresent(String),
    /// The key to add is already in the file.
    AlreadyPresent(String),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::NothingSelected => f.write_str("no key was selected"),
            EditError::NotPresent(fp) => write!(f, "the key {fp} is not in the file"),
            EditError::AlreadyPresent(fp) => write!(f, "the key {fp} is already in the file"),
        }
    }
}

impl std::error::Error for EditError {}

/// A computed edit: the new bytes and exactly what changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The complete new content.
    pub new_bytes: Vec<u8>,
    /// The lines removed (every duplicate of a selected key).
    pub removed: Vec<RemovedLine>,
    /// The line appended, if any.
    pub added: Option<PublicKeyLine>,
}

/// Drops every line whose key is one of `fingerprints`.
pub fn plan_remove(file: &AuthorizedKeysFile, fingerprints: &[String]) -> Result<Edit, EditError> {
    if fingerprints.is_empty() {
        return Err(EditError::NothingSelected);
    }
    for wanted in fingerprints {
        if !file.keys().any(|(_, k)| &k.fingerprint == wanted) {
            return Err(EditError::NotPresent(wanted.clone()));
        }
    }
    let mut new_bytes = Vec::new();
    let mut removed = Vec::new();
    for (index, line) in file.lines().iter().enumerate() {
        match &line.content {
            LineContent::Key(k) if fingerprints.contains(&k.fingerprint) => {
                removed.push(RemovedLine {
                    line_number: index + 1,
                    fingerprint: k.fingerprint.clone(),
                    comment: k.comment.clone(),
                })
            }
            _ => new_bytes.extend_from_slice(&line.raw),
        }
    }
    Ok(Edit {
        new_bytes,
        removed,
        added: None,
    })
}

/// Appends `key`. A file without a final newline gets one first, in the file's
/// own line ending; the key line ends with the same ending.
pub fn plan_add(file: &AuthorizedKeysFile, key: &PublicKeyLine) -> Result<Edit, EditError> {
    if file
        .keys()
        .any(|(_, k)| k.fingerprint == key.entry.fingerprint)
    {
        return Err(EditError::AlreadyPresent(key.entry.fingerprint.clone()));
    }
    let ending = file.line_ending();
    let mut new_bytes = file.to_bytes();
    if !file.ends_with_newline() {
        new_bytes.extend_from_slice(ending);
    }
    new_bytes.extend_from_slice(key.line.as_bytes());
    new_bytes.extend_from_slice(ending);
    Ok(Edit {
        new_bytes,
        removed: Vec::new(),
        added: Some(key.clone()),
    })
}

impl Edit {
    /// The keys that remain after the edit, in order.
    pub fn remaining_fingerprints(&self) -> Vec<String> {
        AuthorizedKeysFile::parse(&self.new_bytes)
            .map(|f| f.fingerprints())
            .unwrap_or_default()
    }

    /// Checks `new == old - removed + added`, line by line: the lines the edit
    /// kept are the old lines in the old order, byte for byte.
    pub fn verify(&self, old: &AuthorizedKeysFile) -> bool {
        let Ok(new) = AuthorizedKeysFile::parse(&self.new_bytes) else {
            return false;
        };
        let removed: Vec<usize> = self.removed.iter().map(|r| r.line_number).collect();
        let mut expected: Vec<Vec<u8>> = old
            .lines()
            .iter()
            .enumerate()
            .filter(|(i, _)| !removed.contains(&(i + 1)))
            .map(|(_, l)| l.raw.clone())
            .collect();
        if let Some(added) = &self.added {
            let ending = old.line_ending();
            if !old.ends_with_newline() {
                if let Some(last) = expected.last_mut() {
                    last.extend_from_slice(ending);
                }
            }
            let mut line = added.line.as_bytes().to_vec();
            line.extend_from_slice(ending);
            expected.push(line);
        }
        let actual: Vec<Vec<u8>> = new.lines().iter().map(|l| l.raw.clone()).collect();
        actual == expected && removed.len() == self.removed.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;

    fn line(seed: u8, comment: &str) -> String {
        let mut raw = Vec::new();
        raw.extend_from_slice(&11u32.to_be_bytes());
        raw.extend_from_slice(b"ssh-ed25519");
        raw.extend_from_slice(&32u32.to_be_bytes());
        raw.extend_from_slice(&[seed; 32]);
        format!("ssh-ed25519 {} {comment}", STANDARD.encode(raw))
    }

    fn fixture() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"# managed by hand\r\n");
        b.extend_from_slice(format!("{}\r\n", line(1, "one")).as_bytes());
        b.extend_from_slice(
            format!("from=\"192.0.2.1,192.0.2.2\",no-pty {}\r\n", line(2, "two")).as_bytes(),
        );
        b.extend_from_slice(b"garbage line\r\n");
        b.extend_from_slice(format!("{}\r\n", line(1, "one duplicate")).as_bytes());
        b.extend_from_slice(line(3, "three").as_bytes());
        b
    }

    fn fp(file: &AuthorizedKeysFile, comment: &str) -> String {
        file.keys()
            .find(|(_, k)| k.comment == comment)
            .unwrap()
            .1
            .fingerprint
            .clone()
    }

    #[test]
    fn remove_drops_only_the_chosen_key_and_all_its_duplicates() {
        let old = fixture();
        let file = AuthorizedKeysFile::parse(&old).unwrap();
        let edit = plan_remove(&file, &[fp(&file, "one")]).unwrap();
        assert_eq!(
            edit.removed
                .iter()
                .map(|r| r.line_number)
                .collect::<Vec<_>>(),
            vec![2, 5]
        );
        let mut expected = Vec::new();
        expected.extend_from_slice(b"# managed by hand\r\n");
        expected.extend_from_slice(
            format!("from=\"192.0.2.1,192.0.2.2\",no-pty {}\r\n", line(2, "two")).as_bytes(),
        );
        expected.extend_from_slice(b"garbage line\r\n");
        expected.extend_from_slice(line(3, "three").as_bytes());
        assert_eq!(edit.new_bytes, expected);
        assert!(edit.verify(&file));
    }

    #[test]
    fn removing_the_last_unterminated_line_keeps_the_others_byte_identical() {
        let file = AuthorizedKeysFile::parse(&fixture()).unwrap();
        let edit = plan_remove(&file, &[fp(&file, "three")]).unwrap();
        assert!(fixture().starts_with(&edit.new_bytes));
        assert!(edit.verify(&file));
    }

    #[test]
    fn remove_of_an_absent_key_or_nothing_is_an_error() {
        let file = AuthorizedKeysFile::parse(&fixture()).unwrap();
        assert_eq!(plan_remove(&file, &[]), Err(EditError::NothingSelected));
        assert_eq!(
            plan_remove(&file, &["SHA256:nope".into()]),
            Err(EditError::NotPresent("SHA256:nope".into()))
        );
    }

    #[test]
    fn add_appends_in_the_files_own_line_ending_after_adding_the_missing_newline() {
        let file = AuthorizedKeysFile::parse(&fixture()).unwrap();
        let key = PublicKeyLine::parse(&line(9, "new")).unwrap();
        let edit = plan_add(&file, &key).unwrap();
        let mut expected = fixture();
        expected.extend_from_slice(b"\r\n");
        expected.extend_from_slice(line(9, "new").as_bytes());
        expected.extend_from_slice(b"\r\n");
        assert_eq!(edit.new_bytes, expected);
        assert!(edit.verify(&file));
    }

    #[test]
    fn add_to_an_empty_file_and_to_a_terminated_file() {
        let key = PublicKeyLine::parse(&line(9, "new")).unwrap();
        let empty = AuthorizedKeysFile::parse(b"").unwrap();
        assert_eq!(
            plan_add(&empty, &key).unwrap().new_bytes,
            format!("{}\n", line(9, "new")).into_bytes()
        );
        let one = AuthorizedKeysFile::parse(format!("{}\n", line(1, "a")).as_bytes()).unwrap();
        let edit = plan_add(&one, &key).unwrap();
        assert_eq!(
            edit.new_bytes,
            format!("{}\n{}\n", line(1, "a"), line(9, "new")).into_bytes()
        );
        assert!(edit.verify(&one));
    }

    #[test]
    fn add_of_a_present_key_is_refused_even_with_another_comment() {
        let file = AuthorizedKeysFile::parse(&fixture()).unwrap();
        let key = PublicKeyLine::parse(&line(2, "renamed")).unwrap();
        assert!(matches!(
            plan_add(&file, &key),
            Err(EditError::AlreadyPresent(_))
        ));
    }

    #[test]
    fn a_private_key_or_garbage_or_two_lines_is_not_accepted() {
        assert_eq!(
            PublicKeyLine::parse("-----BEGIN OPENSSH PRIVATE KEY-----\nabc"),
            Err(KeyInputError::PrivateKey)
        );
        assert_eq!(PublicKeyLine::parse("  "), Err(KeyInputError::Empty));
        assert_eq!(
            PublicKeyLine::parse("hello world"),
            Err(KeyInputError::NotAPublicKey)
        );
        let two = format!("{}\n{}", line(1, "a"), line(2, "b"));
        assert_eq!(
            PublicKeyLine::parse(&two),
            Err(KeyInputError::MultipleLines)
        );
    }

    #[test]
    fn options_are_prepended_only_when_they_parse() {
        let key = PublicKeyLine::parse(&line(1, "a")).unwrap();
        let with = key.with_options("from=\"192.0.2.0/24\",no-pty").unwrap();
        assert!(with
            .line()
            .starts_with("from=\"192.0.2.0/24\",no-pty ssh-ed25519 "));
        assert_eq!(with.fingerprint(), key.fingerprint());
        assert!(key.with_options("from=\"unclosed").is_err());
        assert!(key.with_options("a b c").is_err());
    }

    #[test]
    fn verify_rejects_a_tampered_edit() {
        let file = AuthorizedKeysFile::parse(&fixture()).unwrap();
        let mut edit = plan_remove(&file, &[fp(&file, "two")]).unwrap();
        edit.new_bytes.extend_from_slice(b"# sneaked in\n");
        assert!(!edit.verify(&file));
    }
}
