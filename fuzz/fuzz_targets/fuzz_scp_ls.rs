//! `fuzz_scp_ls` — the `ls` parser and `sh_quote` must never
//! panic, and a quoted name must have no unescaped `'` inside.
#![no_main]

use libfuzzer_sys::fuzz_target;
use emuterra_core::scp::ls::{parse_ls, LsFlavour};
use emuterra_core::scp::sh_quote;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = parse_ls(&text, LsFlavour::GnuEpoch, 2026);
    let _ = parse_ls(&text, LsFlavour::Plain, 2026);
    if let Ok(q) = sh_quote(data) {
        assert!(q.starts_with('\'') && q.ends_with('\''));
        let inner = &q[1..q.len() - 1];
        // Every `'` in the inner part must be the middle of a `'\''` sequence.
        let stripped = inner.replace("'\\''", "");
        assert!(!stripped.contains('\''));
    }
});
