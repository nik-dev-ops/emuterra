//! The goal is not "to pass". The goal is to **fail on something we did not
//! predict**, and therefore every panic here is a finding, not a tester
//! error. A crash the fuzzer finds becomes a test in
//! `crates/emuterra-sshfs/tests/codec.rs` **first** — the corpus is a
//! by-product of the work, not the work itself.
//!
//! ## Three input points, because the length header hides the payload
//!
//! 1. **The whole buffer as one packet.** The first four bytes are the
//!    declared length, so this point mostly finds the *bound*: a length above
//!    `transfer.max_packet_kb` must be refused and not allocated.
//! 2. **The header as the length and the rest as the payload.** The same
//!    bytes, but the payload is reachable even when the length is nonsense.
//! 3. **The whole buffer as a payload**, with a length that fits it. This is
//!    the point that reaches the **field parsers** — the attributes, the
//!    names, the status codes — with bytes the fuzzer chose.
//!
//! ## What the codec must never do
//!
//! It must not panic, it must not allocate what it refused, and it must not
//! loop for ever. A packet that ends early is an error; a length above the
//! bound is a refusal; a name count the packet cannot hold is an error.

#![no_main]

use libfuzzer_sys::fuzz_target;
use emuterra_sshfs::codec::{read_packet, Packet};

/// The bound the fuzzer uses — the schema's own default
/// (`transfer.max_packet_kb`, 256 KiB).
const MAX: usize = 256 * 1024;

fuzz_target!(|data: &[u8]| {
    // 1. The whole buffer as one packet: the length header is the first
    //    four bytes, so this is the point that finds the bound.
    let _ = Packet::decode(data, MAX);

    // 2. The same bytes, read as a packet off a stream.
    if data.len() >= 4 {
        let mut reader = std::io::Cursor::new(data);
        let _ = read_packet(&mut reader, MAX);
    }

    // 3. The whole buffer as a **payload**, with a length that fits it: the
    //    field parsers are reachable here whatever the first four bytes are.
    if !data.is_empty() && data.len() <= MAX {
        let mut framed = Vec::with_capacity(4 + data.len());
        framed.extend_from_slice(&(data.len() as u32).to_be_bytes());
        framed.extend_from_slice(data);
        let _ = Packet::decode(&framed, MAX);
    }
});
