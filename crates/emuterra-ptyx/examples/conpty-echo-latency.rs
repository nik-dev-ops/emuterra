//! **The console host's own echo round trip**, measured with this crate.
//!
//! ## Why this program exists
//!
//! The key-to-glyph latency is the sum of three legs: the
//! synthetic key event's way in, the **shell's echo** coming back
//! through the pseudoconsole, and the terminal's own paint. The second leg is
//! the one that is not the program's own, and this program measures it with
//! the crate the product uses.
//!
//! So the number it prints is the console host's own answer time: the time
//! from the byte written into the pseudoconsole to the byte the console host
//! echoed back. Everything above that (the input path and the renderer)
//! is the program's own and is measured elsewhere.
//!
//! ## The one thing the shell needs first
//!
//! `cmd.exe` asks for the cursor position (`CSI 6 n`) while it starts and
//! waits for the answer — the terminal answers it, and so does this program,
//! because a shell that waits for an answer that never comes says nothing
//! at all and every sample would be a miss.
//!
//! ## Running it
//!
//! ```text
//! cargo run --release -p emuterra-ptyx --features conpty \
//!   --example conpty-echo-latency -- 50
//! ```
//!
//! The program prints one JSON line with the count, the median, the p95 and
//! the p99 of the echo round trip in milliseconds.
// The program measures the **Windows** pseudoconsole's echo, and the
// pseudoconsole is the Windows half of the crate: the console host it asks
// does not exist on Unix. The file is therefore Windows-only, item by item,
// and the Unix build of the workspace gets a `main` that says so — an example
// with no `main` at all does not build, and the Linux clippy of the release
// gate builds every example.
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use emuterra_ptyx::{PtyCommand, PtySize};

/// The cursor-position report the shell asks for while it starts.
#[cfg(windows)]
const DSR_ASCII: &[u8] = b"\x1b[6n";
#[cfg(windows)]
const DSR_UTF16: &[u8] = b"\x1b\x00[\x006\x00n\x00";
/// The answer: the cursor is at the first row and the first column.
#[cfg(windows)]
const CPR: &[u8] = b"\x1b[1;1R";

#[cfg(windows)]
fn percentile(values: &[f64], q: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// Answers the shell's cursor-position question, if it asked one.
#[cfg(windows)]
fn answer_cursor_question(master: &mut Box<dyn emuterra_ptyx::Pty>, buffer: &[u8]) -> bool {
    let asked = buffer
        .windows(DSR_ASCII.len())
        .any(|window| window == DSR_ASCII)
        || buffer
            .windows(DSR_UTF16.len())
            .any(|window| window == DSR_UTF16);
    if asked {
        let _ = master.write(CPR);
    }
    asked
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let samples: usize = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(50);
    let debug = std::env::var("ECHO_PERF_DEBUG").is_ok();
    let command = PtyCommand::new("cmd.exe").size(PtySize::new(120, 40));
    let mut pair = emuterra_ptyx::spawn(&command)?;
    pair.master.set_nonblocking(true)?;

    let mut buffer = [0u8; 4096];
    // The shell's own start-up output is not part of a sample.
    let startup = Instant::now() + Duration::from_secs(10);
    let mut seen = 0usize;
    while Instant::now() < startup {
        match pair.master.read(&mut buffer) {
            Ok(count) if count > 0 => {
                seen += count;
                answer_cursor_question(&mut pair.master, &buffer[..count]);
                if debug {
                    println!(
                        "startup read {count} bytes: {:02x?}",
                        &buffer[..count.min(64)]
                    );
                }
                break;
            }
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    // The prompt and the answer to the cursor question.
    let settle = Instant::now() + Duration::from_secs(5);
    while Instant::now() < settle {
        if let Ok(count) = pair.master.read(&mut buffer) {
            if count > 0 {
                answer_cursor_question(&mut pair.master, &buffer[..count]);
                if debug {
                    println!(
                        "settle read {count} bytes: {:02x?}",
                        &buffer[..count.min(64)]
                    );
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if debug {
        println!("startup bytes: {seen}, child: {:?}", pair.child.try_wait());
    }

    let mut latencies = Vec::new();
    let mut misses = 0usize;
    for index in 0..samples {
        let byte = b'a' + (index % 26) as u8;
        let started = Instant::now();
        pair.master.write(&[byte])?;
        let deadline = started + Duration::from_secs(5);
        let mut echoed = false;
        while Instant::now() < deadline {
            if let Ok(count) = pair.master.read(&mut buffer) {
                answer_cursor_question(&mut pair.master, &buffer[..count]);
                // The console answers in the code page's own bytes (ASCII
                // here), and a Unicode console would answer in UTF-16 — the
                // echoed byte is then a code unit: the byte and the zero
                // byte after it.
                let echoed_ascii = buffer[..count].contains(&byte);
                let echoed_utf16 = count >= 2
                    && buffer[..count]
                        .windows(2)
                        .any(|pair| pair[0] == byte && pair[1] == 0);
                if echoed_ascii || echoed_utf16 {
                    echoed = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        if echoed {
            latencies.push(started.elapsed().as_secs_f64() * 1000.0);
        } else {
            misses += 1;
        }
        // The character is erased again, so the shell's line stays one long.
        let _ = pair.master.write(&[0x08]);
        std::thread::sleep(Duration::from_millis(20));
    }

    println!(
        "{{\"shell\": \"cmd.exe\", \"samples\": {}, \"misses\": {}, \"p50_ms\": {:.3}, \"p95_ms\": {:.3}, \"p99_ms\": {:.3}}}",
        latencies.len(),
        misses,
        percentile(&latencies, 0.5),
        percentile(&latencies, 0.95),
        percentile(&latencies, 0.99),
    );
    Ok(())
}

/// The Unix build of this example: there is no console host here, and the
/// program says so rather than measuring nothing.
#[cfg(not(windows))]
fn main() {
    eprintln!(
        "conpty-echo-latency measures the Windows pseudoconsole's own echo; \
         this is not Windows."
    );
}
