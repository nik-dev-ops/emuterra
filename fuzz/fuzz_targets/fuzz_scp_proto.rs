//! `fuzz_scp_proto` — the sans-IO decoder must never panic, must
//! never yield a header with an unsafe name, and must never yield more data
//! than a header declared, however the bytes are split.
#![no_main]

use libfuzzer_sys::fuzz_target;
use emuterra_sshfs::scp_proto::{Decoder, Event};

fn run(mut decoder: Decoder, data: &[u8], step: usize) {
    let mut declared: Option<u64> = None;
    let mut seen: u64 = 0;
    for piece in data.chunks(step.max(1)) {
        decoder.feed(piece);
        loop {
            match decoder.next_event() {
                Ok(Some(Event::FileHeader { size, name, .. })) => {
                    assert!(!name.is_empty() && name != "." && name != ".." && !name.contains('/'));
                    declared = Some(size);
                    seen = 0;
                }
                Ok(Some(Event::Data(chunk))) => {
                    seen += chunk.len() as u64;
                    assert!(declared.is_some_and(|d| seen <= d));
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => return,
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    for step in [1, 7, usize::MAX] {
        run(Decoder::source(), data, step);
        run(Decoder::replies(), data, step);
    }
});
