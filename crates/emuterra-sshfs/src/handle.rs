//! An SFTP **handle** is **opaque bytes** — and this module is why.
//!
//! SFTP v3 says a handle is *"an opaque variable-length string"* whose
//! *"contents are entirely up to the server"* and that *"the client should
//! not modify or attempt to interpret the file handle strings"*. The draft
//! also bounds it: *"The file handle strings MUST NOT be longer than 256
//! bytes."*
//!
//! ## What went wrong before
//!
//! The codec read a handle with `String::from_utf8_lossy` and the client
//! sent the **string's bytes** back to the server. A server whose handle
//! held the byte `FF` therefore received `EF BF BD` — the UTF-8 encoding of
//! the replacement character — and the server no longer knew which file the
//! request was about. Two **different** handles could also collapse into
//! **one** text, because every invalid byte becomes the same `U+FFFD`.
//!
//! ## The rule here
//!
//! A handle is [`Handle`]: the bytes the server sent, unchanged. It is
//! never decoded into text on the way in, and it is never re-encoded on the
//! way out — the bytes that come back are the bytes that went out.
//!
//! The only place a handle becomes text is a **human message**: a sentence
//! somebody reads. That conversion is [`Handle::to_lossy_string`], it is
//! lossy **on purpose**, and it is called from nowhere else.

use std::fmt;

/// The protocol's own bound on a handle: 256 bytes.
///
/// The bound is **the protocol's**, and it is here so that it is checked
/// against the draft and not against a number somebody chose.
pub const MAX_HANDLE_BYTES: usize = 256;

/// An SFTP handle: the **bytes** the server sent, kept as they are.
///
/// The type is deliberately dull: it holds bytes, it gives them back, and
/// it says nothing else about them. There is no `Deref<Target = str>` and
/// no `Display`, because a handle that can be read as text is a handle that
/// can be **changed** by accident — which is exactly what the protocol
/// forbids.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Handle(Vec<u8>);

impl Handle {
    /// A handle from the bytes the server sent.
    ///
    /// The bytes are kept **exactly**: a `NUL`, a byte that is not UTF-8
    /// and two handles that differ in one invalid byte stay three
    /// different things.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// A handle from the bytes of a string — for a server that answers in
    /// text, and for the tests that build one by hand.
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

    /// Whether the handle holds nothing.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many bytes the handle holds.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the handle is within the protocol's bound.
    ///
    /// The draft says a handle string **must not** be longer than 256
    /// bytes. A handle that is longer is a server that broke the rule, and
    /// this is the question the codec asks about it.
    pub fn is_within_bound(&self) -> bool {
        self.0.len() <= MAX_HANDLE_BYTES
    }

    /// The handle as text — **lossy**, and only for a human message.
    ///
    /// This is the **only** lossy conversion of a handle in the crate, and
    /// it exists so that a sentence somebody reads can name a handle. It
    /// is **not** used on the wire: the wire carries [`Handle::as_bytes`].
    pub fn to_lossy_string(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

impl From<Vec<u8>> for Handle {
    fn from(bytes: Vec<u8>) -> Self {
        Self::from_bytes(bytes)
    }
}

impl From<&str> for Handle {
    fn from(text: &str) -> Self {
        Self::from_text(text)
    }
}

impl From<String> for Handle {
    fn from(text: String) -> Self {
        Self::from_bytes(text.into_bytes())
    }
}

impl fmt::Debug for Handle {
    /// The bytes as they are — **not** as text.
    ///
    /// A handle in a log must not be a text that two different handles
    /// share, so the debug form is the byte list.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Handle({:?})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Handle, MAX_HANDLE_BYTES};

    #[test]
    fn the_bytes_are_kept_exactly() {
        let handle = Handle::from_bytes(vec![0xFF, 0x00, 0x80]);
        assert_eq!(handle.as_bytes(), &[0xFF, 0x00, 0x80]);
        assert_eq!(handle.len(), 3);
    }

    #[test]
    fn two_handles_that_would_be_one_text_stay_two_handles() {
        let first = Handle::from_bytes(vec![0x80]);
        let second = Handle::from_bytes(vec![0x81]);
        assert_ne!(first, second);
        // The lossy form is the same — which is exactly why it is not used
        // on the wire.
        assert_eq!(first.to_lossy_string(), second.to_lossy_string());
    }

    #[test]
    fn the_protocol_bound_is_two_hundred_and_fifty_six_bytes() {
        assert_eq!(MAX_HANDLE_BYTES, 256);
        let handle = Handle::from_bytes(vec![0u8; MAX_HANDLE_BYTES]);
        assert!(handle.is_within_bound());
        let too_long = Handle::from_bytes(vec![0u8; MAX_HANDLE_BYTES + 1]);
        assert!(!too_long.is_within_bound());
    }
}
