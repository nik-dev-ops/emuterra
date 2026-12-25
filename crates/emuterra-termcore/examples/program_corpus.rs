//! The **real-program corpus**: three programs, run under a real PTY, and what
//! the terminal makes of the bytes they print.
//!
//! ## Why a program and not a fixture
//!
//! The parser's tests feed it byte strings a person wrote down. This asks the
//! other question: **does a program that exists on this machine produce the
//! bytes the feature is about?**
//!
//! Each program runs in its own PTY and its output is fed to a
//! [`emuterra_termcore::Terminal`] **while it is still talking**, the way
//! [`crate::capture`] records the golden fixtures — the requests the programs
//! make are answers the terminal has to give, and a replay after the process
//! ended would miss the round trip a program waits for.
//!
//! ## What it prints
//!
//! For each program: the command, the bytes it sent, and the state the
//! terminal reached — the links the table holds, the palette entry `OSC 4`
//! changed, and the `OSC 52` request it queued. A section that does not hold
//! its expectation makes the program exit `1`; a run that prints `ok` is a run
//! that could have failed and did not.
//!
//! ```text
//! cargo run -p emuterra-termcore --example program_corpus
//! ```
//!
//! `ci/pty-corpus.sh` runs it under a private UTS namespace with the hostname
//! `corpus-host`, so the `file://` URLs `ls` prints name an example host and
//! not the machine the proof ran on.

use std::time::{Duration, Instant};

const COLS: u16 = 80;
const ROWS: u16 = 24;
/// How long one program may take before the corpus gives up on it. Every wait
/// is bounded: a program that never exits is a failed run and not a hang.
const SETTLE: Duration = Duration::from_secs(4);

fn main() -> std::process::ExitCode {
    let mut failed = false;
    failed |= !links().unwrap_or_else(|e| fail(&e));
    failed |= !palette().unwrap_or_else(|e| fail(&e));
    failed |= !clipboard().unwrap_or_else(|e| fail(&e));
    if failed {
        eprintln!("\nthe corpus did not hold every expectation");
        std::process::ExitCode::FAILURE
    } else {
        println!("\nevery expectation held");
        std::process::ExitCode::SUCCESS
    }
}

fn fail(e: &str) -> bool {
    eprintln!("FAIL: {e}");
    false
}

/// What one program left the terminal holding.
struct Run {
    bytes: usize,
    term: emuterra_termcore::Terminal,
}

/// Runs `program` under a PTY and feeds everything it prints into a fresh
/// terminal, answering the questions it asks, until it exits or `SETTLE`
/// passes.
fn run(command: &str) -> Result<Run, String> {
    std::env::set_var("TERM", "xterm-256color");
    std::env::set_var("LANG", "C.UTF-8");
    std::env::set_var("LC_ALL", "C.UTF-8");

    let cmd = emuterra_ptyx::PtyCommand::new("sh")
        .args(["-c", command])
        .size(emuterra_ptyx::PtySize::new(COLS, ROWS));
    let mut pair = emuterra_ptyx::spawn(&cmd).map_err(|e| format!("spawn: {e:?}"))?;
    pair.master
        .set_nonblocking(true)
        .map_err(|e| format!("nonblocking: {e}"))?;

    let mut term = emuterra_termcore::Terminal::new(COLS, ROWS);
    let mut bytes = 0usize;
    let mut buf = [0u8; 8192];
    let deadline = Instant::now() + SETTLE;
    loop {
        let mut read_any = false;
        loop {
            match pair.master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    read_any = true;
                    bytes += n;
                    term.advance(&buf[..n]);
                    for reply in term.take_replies() {
                        let _ = pair.master.write(&reply);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(format!("read: {e}")),
            }
        }
        let exited = pair
            .child
            .try_wait()
            .map_err(|e| format!("wait: {e}"))?
            .is_some();
        if exited && !read_any {
            break;
        }
        if Instant::now() >= deadline {
            // The pair's `Drop` sends `SIGHUP`, then `SIGKILL`, and reaps the
            // child's process group — a program that never exits must not
            // outlive the corpus run.
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(Run { bytes, term })
}

/// `ls --hyperlink=auto` — the links a real program makes.
fn links() -> Result<bool, String> {
    // A directory of the corpus's own, made on every run so a stale name
    // cannot be the thing the picture is of.
    let dir = std::env::temp_dir().join("emuterra-program-corpus");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for name in ["a.txt", "b.txt"] {
        std::fs::write(dir.join(name), b"")
            .map_err(|e| format!("{}/{name}: {e}", dir.display()))?;
    }
    let command = format!("ls --hyperlink=auto {}", dir.display());
    println!("== {command}");
    let run = run(&command)?;
    println!("   {} bytes from the program", run.bytes);

    // Every visible cell that carries a link id, once per id.
    let mut seen = Vec::new();
    for row in 0..ROWS {
        for col in 0..COLS {
            let Some(id) = run.term.grid().link_id_at(row, col) else {
                continue;
            };
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if let Some((link, text)) = run.term.grid().link_at_with_text(row, col) {
                println!("   link {id}: {} <- {text:?}", link.url);
            }
        }
    }
    println!("   links in the table: {}", run.term.grid().links().len());
    let urls: Vec<String> = seen
        .iter()
        .filter_map(|id| run.term.grid().links().get(*id).map(|l| l.url.clone()))
        .collect();
    if urls.len() < 2 {
        return Err(format!("expected two links, found {}", urls.len()));
    }
    if !urls.iter().all(|u| u.starts_with("file://")) {
        return Err(format!("a link is not a file URL: {urls:?}"));
    }
    println!("   ok: {} links, every one a file:// URL", urls.len());
    Ok(true)
}

/// `OSC 4;1;rgb:ff/00/00` — a program recolours an index.
fn palette() -> Result<bool, String> {
    let before = emuterra_termcore::Palette::default().get(1);
    let command = "printf '\\033]4;1;rgb:ff/00/00\\007'";
    println!("== {command}");
    let run = run(command)?;
    let after = run.term.grid().palette().get(1);
    println!("   {before:?} -> {after:?}");
    if after != emuterra_termcore::Rgb(0xff, 0x00, 0x00) {
        return Err(format!("index 1 is {after:?} and not ff0000"));
    }
    println!("   ok: index 1 is now ff0000");
    Ok(true)
}

/// `OSC 52;c;<base64>` — a program asks the terminal to set the clipboard.
fn clipboard() -> Result<bool, String> {
    let command = "printf '\\033]52;c;cmV2ZWFs\\007'";
    println!("== {command}");
    let mut run = run(command)?;
    let requests = run.term.take_osc52_requests();
    for request in &requests {
        println!(
            "   request: selection={:?} payload_len={} data={:?}",
            request.selection,
            request.payload_len,
            request.data.as_deref().map(String::from_utf8_lossy)
        );
    }
    if requests.len() != 1 {
        return Err(format!("expected one request, found {}", requests.len()));
    }
    let request = &requests[0];
    if request.data.as_deref() != Some(&b"reveal"[..]) {
        return Err(format!(
            "the request's data is {:?} and not the encoded `reveal`",
            request.data
        ));
    }
    println!("   ok: one write request, decoded to `reveal`");
    Ok(true)
}
