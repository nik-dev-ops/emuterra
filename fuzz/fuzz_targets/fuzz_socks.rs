//! The goal is not "to pass". The goal is to **fail on something we did not
//! predict**, and therefore every panic here is a finding, not a tester
//! error. A crash the fuzzer finds becomes a test in
//! `crates/emuterra-tunnels/tests/socks.rs` **first** — the corpus is a
//! by-product of the work, not the work itself.
//!
//! ## Three input points, because the length byte hides the payload
//!
//! 1. **The whole buffer**, given to each of the three parsers — the
//!    greeting, the request and the RFC 1929 sub-negotiation. This is the
//!    point that finds the **length**: a message that declares more than it
//!    sent must be *"need more bytes"* and not a read out of bounds.
//! 2. **The same bytes read off a stream** — the parser is asked again and
//!    again over the bytes that are left, and the answer it gives must
//!    always consume **no more than what it was given**. This is the point
//!    that finds a parser that reads past its input.
//! 3. **The whole buffer as a payload with a length that fits it** — the
//!    bytes are framed so that the length byte says the truth, and the
//!    **field parsers** are reached with bytes the fuzzer chose: the user
//!    name, the password and the domain.
//!
//! ## What the codec must never do
//!
//! It must not panic, it must not read past the end of what it was given,
//! and it must not loop for ever. A truncated message is *"need more
//! bytes"*; a wrong version, a wrong address type and a wrong command are
//! **refusals** that name their field.

#![no_main]

use libfuzzer_sys::fuzz_target;
use emuterra_tunnels::socks::{parse_auth, parse_greeting, parse_request};

/// The largest a length byte can say — RFC 1928 and RFC 1929 both use one
/// octet for the length of the field that follows it.
const MAX_LEN: usize = 255;

fuzz_target!(|data: &[u8]| {
    // 1. The whole buffer, to each of the three parsers.
    let _ = parse_greeting(data);
    let _ = parse_auth(data);
    let _ = parse_request(data);

    // 2. The same bytes read off a stream: the answer must never consume
    //    more than what it was given, and the walk must end.
    {
        let mut offset = 0usize;
        while offset < data.len() {
            let tail = &data[offset..];
            let consumed = match parse_greeting(tail) {
                Ok(Some((_, used))) => used,
                _ => break,
            };
            assert!(consumed > 0, "a parsed value consumed nothing");
            assert!(
                consumed <= tail.len(),
                "the parser read past what it was given"
            );
            offset += consumed;
        }
    }

    // 3. The whole buffer as a payload with a length that fits it: the
    //    field parsers are reached with bytes the fuzzer chose.
    if !data.is_empty() {
        let len = data.len().min(MAX_LEN);

        // The RFC 1929 sub-negotiation: `VER(1) ULEN(1) UNAME(ULEN)
        // PLEN(1) PASSWD(PLEN)` — both fields carry the fuzzer's bytes.
        let mut framed = Vec::with_capacity(3 + 2 * len);
        framed.push(0x01);
        framed.push(len as u8);
        framed.extend_from_slice(&data[..len]);
        framed.push(len as u8);
        framed.extend_from_slice(&data[..len]);
        let _ = parse_auth(&framed);

        // A request for a domain: `VER(1) CMD(1) RSV(1) ATYP(1) LEN(1)
        // NAME(LEN) DST.PORT(2)`.
        let mut framed = Vec::with_capacity(7 + len);
        framed.extend_from_slice(&[0x05, 0x01, 0x00, 0x03]);
        framed.push(len as u8);
        framed.extend_from_slice(&data[..len]);
        framed.extend_from_slice(&[0x00, 0x50]);
        let _ = parse_request(&framed);
    }
});
