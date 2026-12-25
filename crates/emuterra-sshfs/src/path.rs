//! A remote name is **bytes**.
//!
//! SFTP v3 says a file name is a string, and in practice that string is UTF-8.
//!
//! > we keep them as `Vec<u8>` with an escape display (`\xNN`), we do **not**
//! > destroy them.
//!
//! So a name is [`RemotePath`]: the bytes, unchanged, plus a display that
//! escapes the bytes that are not valid UTF-8. The bytes that go back to the
//! server are the bytes that came from it — a name is never re-encoded, never
//! normalised and never mangled into a different name.
//!
//! ## Why the display escapes rather than replaces
//!
//! A display that printed `U+FFFD` for every bad byte would show two
//! different names as the same text, and a person reading a listing could not
//! tell them apart. `\xNN` is unambiguous: the escaped byte is written out and
//! the name stays **one** name.

use std::fmt;
use std::path::{Path, PathBuf};

/// A remote path or file name, as **bytes**.
///
/// The bytes are kept exactly as the server sent them; the only thing this
/// type adds is a display that escapes what is not valid UTF-8.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct RemotePath(Vec<u8>);

impl RemotePath {
    /// A path from bytes.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// A path from a `&str` — the bytes of the string, unchanged.
    pub fn from_text(text: &str) -> Self {
        Self(text.as_bytes().to_vec())
    }

    /// The bytes, exactly as they are.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The bytes, for a caller that has to build one.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// Whether the name is valid UTF-8.
    ///
    /// A name that is not is **not** an error here: it is a name, and the
    /// codec carries it. Whether it can be a **local** name is a different
    /// question, and it is asked when the file is downloaded, not here.
    pub fn is_utf8(&self) -> bool {
        std::str::from_utf8(&self.0).is_ok()
    }

    /// The name as text, when it is valid UTF-8.
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }
}

impl From<Vec<u8>> for RemotePath {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl From<&str> for RemotePath {
    fn from(text: &str) -> Self {
        Self::from_text(text)
    }
}

/// The **real** path of the file the engine is writing to, on the server.
///
/// The engine's path is a **string** and a remote name is **bytes**: the
/// engine names the part file `<name>.emuterra-part-<id>` and the display
/// form of the name escapes the bytes that are not valid UTF-8. The
/// **suffix** the engine chose is therefore taken off the display and put on
/// the **bytes** — so the two agree on the name without either of them
/// inventing one.
///
/// `engine_display` is the path the **engine** knows the file by — the
/// escaped form — and `action_path` is the path of one of its actions, which
/// is that display with a suffix (the part file's name) or without one.
///
/// A path that is not this file's path is **refused**: a name that is
/// another task's path is a bug, and a bug that renames the wrong file is
/// worse than a bug that stops.
pub fn remote_write_path(
    remote: &RemotePath,
    engine_display: &str,
    action_path: &str,
) -> Result<RemotePath, String> {
    if action_path == engine_display {
        return Ok(remote.clone());
    }
    match action_path.strip_prefix(engine_display) {
        Some(suffix) => {
            let mut bytes = remote.as_bytes().to_vec();
            bytes.extend_from_slice(suffix.as_bytes());
            Ok(RemotePath::new(bytes))
        }
        None => Err(format!("the path '{action_path}' is not this task's path")),
    }
}

/// The **real** path of the file the engine is writing to, on this machine.
///
/// The same rule as [`remote_write_path`]: the engine's path is a **string**
/// and a local name may hold bytes that are not text, so the **suffix** the
/// engine chose is taken and put on the real file name — and the bytes of
/// the name are the ones that were registered.
pub fn local_write_path(local: &Path, engine_display: &str, action_path: &str) -> PathBuf {
    if action_path == engine_display {
        return local.to_path_buf();
    }
    match action_path.strip_prefix(engine_display) {
        Some(suffix) => {
            let mut name = local
                .file_name()
                .map(|name| name.to_os_string())
                .unwrap_or_default();
            name.push(suffix);
            local.with_file_name(name)
        }
        None => PathBuf::from(action_path),
    }
}

impl fmt::Display for RemotePath {
    /// The name, with every byte that is not valid UTF-8 written as `\xNN`.
    ///
    /// The valid parts are printed **as they are** — a name that is mostly
    /// text with one bad byte keeps its text, and only the bad byte is
    /// escaped. Escaping the whole name would make every non-ASCII name
    /// unreadable in a listing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = &self.0;
        let mut rest: &[u8] = bytes;
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(text) => {
                    f.write_str(text)?;
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    // `valid_up_to` is the number of bytes that are valid
                    // UTF-8 at the front; they are written as they are.
                    if valid > 0 {
                        // The slice is valid UTF-8 by construction: `from_utf8`
                        // said so about exactly these bytes.
                        let text = std::str::from_utf8(&rest[..valid])
                            .expect("the valid prefix of a UTF-8 error is valid UTF-8");
                        f.write_str(text)?;
                    }
                    // `error_len` is `None` when the rest of the input is an
                    // incomplete sequence at its end; the rest is then one
                    // byte at a time.
                    let bad = error.error_len().unwrap_or(rest.len() - valid);
                    for byte in &rest[valid..valid + bad] {
                        write!(f, "\\x{byte:02X}")?;
                    }
                    rest = &rest[valid + bad..];
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::RemotePath;

    #[test]
    fn a_text_name_is_printed_as_it_is() {
        let path = RemotePath::from_text("web-1");
        assert_eq!(path.to_string(), "web-1");
        assert!(path.is_utf8());
        assert_eq!(path.as_str(), Some("web-1"));
    }

    #[test]
    fn a_bad_byte_is_escaped_and_the_rest_is_kept() {
        let mut bytes = b"caf".to_vec();
        bytes.push(0xFF);
        bytes.extend_from_slice(b"-1");
        let path = RemotePath::new(bytes);
        assert_eq!(path.to_string(), "caf\\xFF-1");
        assert!(!path.is_utf8());
        assert_eq!(path.as_str(), None);
    }
}
