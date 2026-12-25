//! **`OSC 52` — the clipboard from the other end**.
//!
//! ## What the sequence is
//!
//! `OSC 52 ; <selection> ; <base64> ST` — a program asks the terminal to put
//! text on the clipboard — and `OSC 52 ; ? ST` (or `OSC 52 ; c ; ? ST`)
//! asks the terminal for the clipboard's text **back**.
//!
//! ## The rule this module exists for
//!
//! **The cap is applied to the ENCODED length, before any base64 decoding.**
//!
//! So the check is on the **encoded** bytes — the ones already in the
//! terminal's hands — and the decode happens **after** it.
//!
//! ## Why the engine holds the cap
//!
//! Because the engine is where the decoding is. A cap that lived only in the
//! window would be a cap the window checked **after** the engine had already
//! decoded. The number is data handed over from the schema
//! (`terminal.osc52_max_bytes`), the same way `terminal.hyperlink_table_max`
//! is, and the schema's default is checked against [`DEFAULT_MAX_BYTES`] by
//! `crates/emuterra-termcore/tests/osc52.rs`.
//!
//! ## The selections
//!
//! `c` is the clipboard and `p` is the primary selection (X11's middle-click
//! selection). **Any other name is ignored** — a program that asks for a
//! selection this terminal does not have gets nothing, and the window says
//! so.

/// How many `OSC 52` requests a terminal keeps waiting to be answered.
///
/// The requests come from the **remote end**, so the queue is bounded: a
/// server that sends a million of them must not be able to make the terminal
/// grow without a bound. It is a **constant and not a setting**, for the same
/// reason [`crate::cwd::MAX_CWD_PATH_BYTES`] is one — it is a limit on what is
/// taken from another program, and a person cannot configure it away.
pub const MAX_PENDING_REQUESTS: usize = 16;

/// The cap on the **encoded** payload, in bytes.
///
/// The schema's `terminal.osc52_max_bytes` default (100 KiB). It is a
/// **constant of the protocol's own scale**, and the schema's copy is checked
/// against this one by the test that reads `defaults.rs`.
pub const DEFAULT_MAX_BYTES: usize = 102_400;

/// Which selection a program asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Osc52Selection {
    /// `c` — the clipboard.
    Clipboard,
    /// `p` — the primary selection.
    Primary,
    /// `?` — a **read**: the program asks the terminal for the clipboard's
    /// text back.
    Read,
    /// Any other name. The request is ignored.
    Other,
}

impl Osc52Selection {
    /// The selection a name asks for, or [`Osc52Selection::Other`].
    ///
    /// The comparison is **case-insensitive**, because a program that writes
    /// `C` means the same thing as one that writes `c` and a refusal over the
    /// case of a letter is a refusal nobody can act on.
    pub fn of(name: &[u8]) -> Osc52Selection {
        match name {
            b"c" | b"C" => Osc52Selection::Clipboard,
            b"p" | b"P" => Osc52Selection::Primary,
            b"?" => Osc52Selection::Read,
            _ => Osc52Selection::Other,
        }
    }

    /// The name this selection is written back under.
    ///
    /// `c` for the clipboard and for a read (a read asks for the
    /// clipboard's text), `p` for the primary selection.
    pub fn name(self) -> &'static str {
        match self {
            Osc52Selection::Primary => "p",
            _ => "c",
        }
    }
}

/// A program's `OSC 52` request, as the terminal hands it over.
///
/// ## Why the decoded bytes are `None` sometimes
///
/// Because the cap is applied **before** the decoding: a payload over the cap
/// has no decoded bytes, and neither has a payload that is not base64. The
/// two are told apart by the **encoded length** — a request whose
/// `payload_len` is over the cap was refused for its size, and one that is
/// under it was refused because it was not base64.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Osc52Request {
    /// Which selection the program asked for.
    pub selection: Osc52Selection,
    /// The length of the **encoded** payload, in bytes.
    ///
    /// This is the number the cap is checked against, and the number the
    /// window's sentence about a refusal quotes.
    pub payload_len: usize,
    /// The **decoded** payload — `None` when it was not decoded.
    pub data: Option<Vec<u8>>,
}

impl Osc52Request {
    /// A request for a **read**: the program wants the clipboard's text back.
    pub fn read() -> Osc52Request {
        Osc52Request {
            selection: Osc52Selection::Read,
            payload_len: 0,
            data: None,
        }
    }
}

// The number of times an `OSC 52` payload has been **base64-decoded**.
//
// ## Why it is here
//
// Because the rule this module exists for — *the cap is applied to the
// encoded length, before any decoding* — cannot be checked by looking at the
// result. A payload that was over the cap has no decoded bytes either way,
// and the difference between "it was decoded and then thrown away" and "it
// was never decoded" is exactly the difference the rule is about.
//
// So the decoder counts itself, and the test reads the counter. It is a
// **counter and not an allocator** because an allocator would count every
// allocation in the process and the number would say nothing about this one
// decode.
//
// **Per thread**, not per process: the test harness runs the tests of one
// binary on several threads at once, and a process-wide counter let one
// test's decode land between another test's reset and its read — the
// "decoded once" test then read **2**. A test drives its terminal on its own
// thread, so the count it reads is its own.
thread_local! {
    static DECODE_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many `OSC 52` payloads have been base64-decoded **on this thread**.
pub fn decode_calls() -> u64 {
    DECODE_CALLS.with(std::cell::Cell::get)
}

/// Forgets this thread's count — for a test that wants to measure one decode.
pub fn reset_decode_calls() {
    DECODE_CALLS.with(|c| c.set(0));
}

/// Decodes an `OSC 52` payload, and **counts the call**.
///
/// The counting is the point: a test that proves the cap is checked *before*
/// the decode reads [`decode_calls`] and sees that it did not move.
pub fn decode_payload(text: &str) -> Option<Vec<u8>> {
    DECODE_CALLS.with(|c| c.set(c.get() + 1));
    crate::decode_base64(text).ok()
}

/// The decoded payload as text, or `None` when it is not text.
///
/// The clipboard holds **text**, so bytes that are not UTF-8 are not a
/// clipboard's contents. The lossy conversion is **not** used: a payload that
/// is not text is refused rather than quietly turned into replacement
/// characters.
pub fn as_text(data: &[u8]) -> Option<String> {
    String::from_utf8(data.to_vec()).ok()
}

/// Base64 **encoding**, the inverse of [`crate::decode_base64`].
///
/// It is here for the answer to a **read**: the terminal sends the clipboard's
/// text back to the program in the same encoding it received a write in, and
/// there is no encoder in the crate — the decoder lives in `image.rs` and its
/// encoder is a test's own helper.
///
/// Thirty lines, and no package enters `Cargo.lock`.
pub fn encode_base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3F] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3F] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(triple >> 6) as usize & 0x3F] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[triple as usize & 0x3F] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// The reply to a **read**: `OSC 52 ; c ; <base64> ST`.
///
/// The selection is the one the program asked for, and the terminator is the
/// **string** terminator (`ST`), which every terminal understands.
pub fn read_reply(selection: Osc52Selection, text: &str) -> Vec<u8> {
    format!(
        "\x1b]52;{};{}\x1b\\",
        selection.name(),
        encode_base64(text.as_bytes())
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_read_by_its_name() {
        assert_eq!(Osc52Selection::of(b"c"), Osc52Selection::Clipboard);
        assert_eq!(Osc52Selection::of(b"p"), Osc52Selection::Primary);
        assert_eq!(Osc52Selection::of(b"?"), Osc52Selection::Read);
        assert_eq!(Osc52Selection::of(b"q"), Osc52Selection::Other);
        assert_eq!(Osc52Selection::of(b""), Osc52Selection::Other);
    }

    #[test]
    fn the_encoder_is_the_decoders_inverse() {
        let plain: Vec<u8> = (0u8..=255).collect();
        let encoded = encode_base64(&plain);
        assert_eq!(
            crate::decode_base64(&encoded).expect("it decodes"),
            plain,
            "the encoder and the decoder disagree"
        );
    }

    #[test]
    fn the_encoder_pads_the_tail() {
        assert_eq!(encode_base64(b"a"), "YQ==");
        assert_eq!(encode_base64(b"ab"), "YWI=");
        assert_eq!(encode_base64(b"abc"), "YWJj");
    }

    #[test]
    fn a_read_reply_carries_the_selection_and_the_text() {
        let reply = read_reply(Osc52Selection::Clipboard, "hi");
        assert!(reply.starts_with(b"\x1b]52;c;"), "{reply:?}");
        assert!(reply.ends_with(b"\x1b\\"), "{reply:?}");
    }
}
