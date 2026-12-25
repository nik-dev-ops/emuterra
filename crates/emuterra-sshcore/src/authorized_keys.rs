//! The `authorized_keys` line format — the one file a key rotation edits.
//!
//! ## Why this is a module and not a function in the rotation
//!
//! Two things have to read the format, and they must agree:
//!
//! * the **rotation** removes one exact line — the old key's — and must not
//!   touch a comment that mentions the key, a line that carries options
//!   (`from="192.0.2.0/24"`), a duplicate of the same key or a different key
//!   whose body starts with the same characters;
//! * the **fixture server** has to decide, **on every attempt**, whether the
//!   key it was offered is in the file — because the rotation's step 2 writes
//!   the file and step 3 has to see the result.
//!
//! Two implementations of "is this line this key" would be two answers to one
//! question, and the second one would be the wrong one.
//!
//! ## The rule
//!
//! A line is an entry when it holds a **public key**: a key type and the base64
//! body of the key. The fields before them are the options, the fields after
//! them are the comment. The two together are the key's **identity**, and two
//! lines hold the same key when both fields are equal — a comparison of the
//! whole body, never a prefix of it and never a pattern.
//!
//! ## How the type is found
//!
//! Not from a table of algorithm names: the parser asks `ssh-key` whether the
//! two fields **are** a public key, and the first adjacent pair that parses is
//! the entry. A table would have to be a second list of the protocol's
//! algorithm names, and a name it does not hold would make a line invisible.

use crate::PublicKey;

/// The two fields that identify a key: its type and its base64 body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyIdentity {
    /// The key type: `ssh-ed25519`, `ssh-rsa`, `ecdsa-sha2-nistp256`, …
    pub key_type: String,
    /// The base64 body of the key.
    pub base64: String,
}

impl KeyIdentity {
    /// The `authorized_keys` line of this key: `<type> <base64>`.
    pub fn line(&self) -> String {
        format!("{} {}", self.key_type, self.base64)
    }
}

/// The identity of a public key: its type and its base64 body.
///
/// `None` when the key cannot be written in OpenSSH's form, which is a fault
/// of the key and not of the caller.
pub fn identity(key: &PublicKey) -> Option<KeyIdentity> {
    let text = key.to_openssh().ok()?;
    let mut fields = text.split_whitespace();
    let key_type = fields.next()?;
    let base64 = fields.next()?;
    Some(KeyIdentity {
        key_type: key_type.to_string(),
        base64: base64.to_string(),
    })
}

/// The `authorized_keys` line of a public key: `<type> <base64>`.
///
/// Without the comment: the line goes into a file that is compared line by
/// line, and a comment would make two lines for the same key differ.
pub fn line_of(key: &PublicKey) -> Option<String> {
    identity(key).map(|id| id.line())
}

/// The entry a line holds.
///
/// `None` for a blank line, for a comment and for a line that is not an entry
/// — a line the parser does not understand is **left alone** by everything that
/// uses this, because a line nobody can read is a line nobody may remove.
pub fn parse_line(line: &str) -> Option<KeyIdentity> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    // The first adjacent pair that **is** a public key is the entry; the
    // fields before it are the options and the fields after it are the
    // comment.
    for pair in fields.windows(2) {
        let (key_type, base64) = (pair[0], pair[1]);
        if is_public_key(key_type, base64) {
            return Some(KeyIdentity {
                key_type: key_type.to_string(),
                base64: base64.to_string(),
            });
        }
    }
    None
}

/// Whether the line holds **exactly** this key.
///
/// The comparison is of the whole identity — the type **and** the whole base64
/// body. A body that merely **starts** with the old key's body is a different
/// key, and a line with the same body under a different type is a different
/// key too.
pub fn line_is_key(line: &str, key: &PublicKey) -> bool {
    match (parse_line(line), identity(key)) {
        (Some(line), Some(key)) => line == key,
        _ => false,
    }
}

/// Whether the two fields are a public key.
///
/// The question is asked of `ssh-key` and not of a table of algorithm names:
/// the parser that reads the key is the one that knows what a key is, and it
/// also checks that the type in the text is the type inside the body.
fn is_public_key(key_type: &str, base64: &str) -> bool {
    let mut text = String::with_capacity(key_type.len() + base64.len() + 1);
    text.push_str(key_type);
    text.push(' ');
    text.push_str(base64);
    PublicKey::from_openssh(&text).is_ok()
}

/// The content of an `authorized_keys` file with `line` **appended**.
///
/// ## Idempotent by not writing
///
/// When the key is already in the file the content comes back **unchanged**,
/// byte for byte. That is what makes the second run of a rotation leave the
/// file exactly as the first one left it — the step writes nothing, so the
/// file's modification time and its bytes are the ones the first run left.
///
/// ## The other lines are not touched
///
/// A comment, a blank line and every other key keep their bytes and their
/// order: the content is a **file**, and a file a person edited by hand is
/// not this program's to reformat.
pub fn append(content: &str, line: &str) -> String {
    let Some(want) = parse_line(line) else {
        // A line that is not a key cannot be appended: the content is left as
        // it is, because a file with a line nobody can read is not one this
        // function may improve.
        return content.to_string();
    };
    if content
        .lines()
        .any(|existing| parse_line(existing).as_ref() == Some(&want))
    {
        return content.to_string();
    }
    let mut out = String::with_capacity(content.len() + line.len() + 2);
    out.push_str(content);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(line);
    out.push('\n');
    out
}

/// The content of an `authorized_keys` file with **every** line that holds
/// exactly this key removed.
///
/// ## Every line, not the first one
///
/// A file that holds the same key **twice** holds it twice, and a rotation
/// that removed one of the two would leave a key that still authenticates —
/// the old key would still open the server after the step that is supposed to
/// close it. The two lines are the same key, so both go.
///
/// The lines that are **not** this key keep their bytes and their order.
pub fn remove(content: &str, key: &PublicKey) -> String {
    let mut out = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        if !line_is_key(text, key) {
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of the fixture's own making: `russh`'s generator, through the
    /// crate's own helper.
    fn a_key() -> PublicKey {
        let mut rng = russh::keys::key::safe_rng();
        russh::keys::PrivateKey::random(&mut rng, russh::keys::Algorithm::Ed25519)
            .expect("the key is generated")
            .public_key()
            .clone()
    }

    #[test]
    fn a_line_is_the_type_and_the_body() {
        let key = a_key();
        let line = line_of(&key).expect("the line of a key");
        let id = parse_line(&line).expect("the line is an entry");
        assert_eq!(id.key_type, "ssh-ed25519");
        assert_eq!(id, identity(&key).expect("the identity of a key"));
    }

    #[test]
    fn a_comment_is_not_an_entry() {
        assert_eq!(parse_line("# ssh-ed25519 AAAA not a key"), None);
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("   "), None);
    }

    #[test]
    fn a_line_with_options_is_the_key_it_carries() {
        let key = a_key();
        let line = line_of(&key).expect("the line of a key");
        let with_options = format!("from=\"192.0.2.0/24\",no-pty {line}");
        let id = parse_line(&with_options).expect("the line is an entry");
        assert_eq!(id, identity(&key).expect("the identity of a key"));
    }

    #[test]
    fn a_comment_after_the_key_is_not_the_comment_of_the_line() {
        let key = a_key();
        let line = line_of(&key).expect("the line of a key");
        let with_comment = format!("{line} a comment about the key");
        assert!(line_is_key(&with_comment, &key));
    }

    #[test]
    fn a_body_that_starts_with_another_body_is_a_different_key() {
        let key = a_key();
        let id = identity(&key).expect("the identity of a key");
        // The same type, a body that **starts** with the old one.
        let longer = format!("{}-cert-v01@openssh.com {}", id.key_type, id.base64);
        assert!(
            !line_is_key(&longer, &key),
            "a body that starts with the old one is not the old key"
        );
        assert!(
            parse_line(&longer).is_none(),
            "and it is not even an entry, because it is not a key"
        );
    }

    #[test]
    fn another_key_is_not_this_key() {
        let key = a_key();
        let other = a_key();
        let line = line_of(&other).expect("the line of a key");
        assert!(!line_is_key(&line, &key));
        assert!(line_is_key(&line, &other));
    }

    #[test]
    fn the_same_key_in_two_lines_is_one_key() {
        let key = a_key();
        let line = line_of(&key).expect("the line of a key");
        assert!(line_is_key(&line, &key));
        assert!(line_is_key(&format!("{line} one"), &key));
        assert!(line_is_key(&format!("no-pty {line}"), &key));
    }

    #[test]
    fn a_line_that_is_not_a_key_is_not_an_entry() {
        assert_eq!(parse_line("this is a sentence"), None);
        assert_eq!(parse_line("ssh-ed25519 not-base64-at-all"), None);
    }

    #[test]
    fn appending_a_key_that_is_there_changes_nothing() {
        let key = a_key();
        let line = line_of(&key).expect("the line of a key");
        let content = format!("{line}\n");
        assert_eq!(
            append(&content, &line),
            content,
            "the second run of a rotation leaves the file byte for byte what it was"
        );
    }

    #[test]
    fn appending_keeps_the_other_lines() {
        let key = a_key();
        let other = a_key();
        let line = line_of(&key).expect("the line of a key");
        let other_line = line_of(&other).expect("the line of a key");
        let content = format!("# a comment\n\n{other_line} someone@example\n");
        let out = append(&content, &line);
        assert_eq!(
            out,
            format!("# a comment\n\n{other_line} someone@example\n{line}\n"),
            "the comment, the blank line and the other key keep their bytes and their order"
        );
    }

    #[test]
    fn appending_to_a_file_without_a_final_newline_makes_one() {
        let key = a_key();
        let line = line_of(&key).expect("the line of a key");
        assert_eq!(
            append("ssh-rsa AAAA", &line),
            "ssh-rsa AAAA\n".to_string() + &line + "\n"
        );
    }

    #[test]
    fn removing_a_key_takes_every_line_of_it_and_nothing_else() {
        let key = a_key();
        let other = a_key();
        let line = line_of(&key).expect("the line of a key");
        let other_line = line_of(&other).expect("the line of a key");
        let content = format!(
            "# the old key\n{line}\n{other_line} someone@example\n{line}\nfrom=\"192.0.2.0/24\" {line}\n"
        );
        let out = remove(&content, &key);
        assert_eq!(
            out,
            format!("# the old key\n{other_line} someone@example\n"),
            "every line of the old key goes — a duplicate and a line with options included — \
             and the comment and the other key stay"
        );
    }

    #[test]
    fn removing_a_key_that_is_not_there_changes_nothing() {
        let key = a_key();
        let other = a_key();
        let line = line_of(&other).expect("the line of a key");
        let content = format!("# a comment\n{line}\n");
        assert_eq!(remove(&content, &key), content);
    }
}
