//! An image sequence is **network input**: the bytes are chosen by the server,
//! not by the terminal, and the parser is the first thing that sees them. The
//! goal is not "to pass". The goal is to **fail on something we did not
//! predict**, and therefore every panic here is a finding, not a tester error.
//! A crash the fuzzer finds becomes a test in
//! `crates/emuterra-termcore/tests/images.rs` **first** — the corpus is a
//! by-product of the work, not the work itself.
//!
//! ## Three input points, because the framing hides the payload
//!
//! 1. **The raw bytes as a kitty APC body.** `parse_kitty` expects the body
//!    *after* `ESC _`, i.e. the leading `G`. Feeding the bytes bare is the
//!    point that finds the **prefix check**: anything that does not start with
//!    `G` must be `NotAnImage` and not a panic.
//! 2. **The same bytes with the `G` put back**, which is what the terminal's
//!    parser hands over. This is the point that reaches the header parser and
//!    the payload bound: `a=`, `f=`, `i=`, `z=` and a payload the fuzzer chose.
//! 3. **The iTerm2 parameter form.** `vte` splits an OSC on `;` before
//!    `parse_iterm2` sees it, so the split is done here the same way. The
//!    payload detection (a `name=value` element versus base64 padding) is the
//!    part this point exercises.
//!
//! ## What the parser must never do
//!
//! It must not panic, it must not allocate what it refused (a payload over the
//! bound is a refusal, not a `Vec::with_capacity` of the declared size), and it
//! must not loop for ever. The bound is the schema's own
//! `images.max_decode_bytes` default — 16 MiB per image — and it is a
//! **constant** here because a fuzz target has no settings tree.

#![no_main]

use libfuzzer_sys::fuzz_target;
// The crate root re-exports the parser (`crates/emuterra-termcore/src/lib.rs`);
// the `image` module itself is private, so this is the public path.
use emuterra_termcore::{parse_iterm2, parse_kitty};

/// `images.max_decode_bytes` — the schema's default, 16 MiB per image.
const MAX: usize = 16 * 1024 * 1024;

fuzz_target!(|data: &[u8]| {
    // 1. The raw bytes as the body: the prefix check is reachable, the header
    //    is not. Cheap, and it is the point that proves "not a G" is a refusal.
    let _ = parse_kitty(data, MAX);

    // 2. The same bytes as a kitty body (`G` + the fuzzer's bytes). The
    //    `G` is put back rather than fuzzed so the header parser is reachable
    //    on every input instead of on the one in 256 that starts with `G`.
    {
        let mut framed = Vec::with_capacity(1 + data.len());
        framed.push(b'G');
        framed.extend_from_slice(data);
        let _ = parse_kitty(&framed, MAX);
    }

    // 3. The iTerm2 form: `vte` has already split the params on `;`.
    {
        let params: Vec<&[u8]> = data.split(|&b| b == b';').collect();
        let _ = parse_iterm2(&params, MAX);
    }
});
