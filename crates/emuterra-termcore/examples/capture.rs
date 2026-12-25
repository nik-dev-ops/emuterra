//! Records what a real program actually sends, so the parser can be tested against it.
//!
//! ## Why this is an example and not a test
//!
//! A golden fixture must come from **outside** the code under test. Generating
//! `.json` inside a test that also parses the `.bin` would compare the parser with
//! itself, and the fixture would be true by construction — which is the failure mode
//! golden tests exist to prevent.
//!
//! So the capture is a **separate program** the author runs by hand:
//!
//! ```text
//! cargo run -p emuterra-termcore --example capture -- <fixture-name>
//! ```
//!
//! It writes `crates/emuterra-termcore/tests/fixtures/vt/<name>.bin` — the **raw
//! bytes** the program sent — and `<name>.json`, the screen state after replaying them.
//! The `.json` is then **read and checked by a person** before it is committed: that
//! step is the only thing that makes the fixture a golden file rather than a snapshot
//! of whatever the code happened to do.
//!
//! It lives in `emuterra-termcore` rather than `emuterra-ptyx` because it needs both:
//! the PTY to run the program and the parser to describe what came back. `ptyx` does not
//! depend on `termcore` and this does not make it — `emuterra-ptyx` is a **dev**
//! dependency of this crate, for the example alone.
//!
//! ## The programs
//!
//! Seven of them; `emacs` is **not installed here**, so there is no `emacs` fixture and
//! that is recorded rather than faked. Each program is driven by a small script of keys
//! and a settle time, and the settle time is what makes the fixture about the program's
//! drawing rather than about how fast the machine is.

use std::io::Write;
use std::time::{Duration, Instant};

/// One fixture: what to run, what to type, and how long to wait.
struct Fixture {
    /// The name in `tests/fixtures/vt/`.
    name: &'static str,
    /// The program and its arguments.
    argv: &'static [&'static str],
    /// Keys written to the child, with a pause between them.
    keys: &'static [(&'static str, u64)],
    /// Milliseconds to wait after the last key before reading what is left.
    settle_ms: u64,
    /// Whether to send `q`/`Q` at the end so the program exits on its own.
    quit: bool,
    /// A file written into `/tmp` before the spawn, for a program that needs one.
    ///
    /// `cat` is the case: it reads a file, so a fixture of it needs content that
    /// does not change. Pointing it at a repository file would make the golden file
    /// depend on a document that is edited every day — the fixture would fail for a
    /// reason that has nothing to do with the terminal, which is the one thing a
    /// golden file must not do.
    pre: Option<(&'static str, &'static str)>,
}

const FIXTURES: &[Fixture] = &[
    Fixture {
        name: "cat",
        // The simplest program the milestone names, and the one that isolates
        // **scrolling plain text** from any program's own idea of the screen: no
        // cursor addressing, no alternate screen, no mouse reporting. If `cat`
        // scrolls wrong, the grid is wrong.
        argv: &["cat", "/tmp/emuterra-fixture-cat.txt"],
        keys: &[],
        // Long enough for the content to arrive, so the fixture ends on a scrolled
        // screen rather than mid-stream.
        settle_ms: 600,
        quit: false,
        // 40 numbered lines: more than the 24 the fixture is captured at, so the
        // scroll **has** to happen, and the content is boring on purpose — a golden
        // file must fail because the terminal is wrong, never because a word in a
        // document changed. It is a literal and not a generated string because
        // `FIXTURES` is a `const`.
        pre: Some((
            "/tmp/emuterra-fixture-cat.txt",
            concat!(
            "line 01  the quick brown fox jumps over the lazy dog\nline 02  the quick brown",
            " fox jumps over the lazy dog\nline 03  the quick brown fox jumps over the lazy dog\n",
            "line 04  the quick brown fox jumps over the lazy dog\nline 05  the quick brown",
            " fox jumps over the lazy dog\nline 06  the quick brown fox jumps over the lazy dog\n",
            "line 07  the quick brown fox jumps over the lazy dog\nline 08  the quick brown",
            " fox jumps over the lazy dog\nline 09  the quick brown fox jumps over the lazy dog\n",
            "line 10  the quick brown fox jumps over the lazy dog\nline 11  the quick brown",
            " fox jumps over the lazy dog\nline 12  the quick brown fox jumps over the lazy dog\n",
            "line 13  the quick brown fox jumps over the lazy dog\nline 14  the quick brown",
            " fox jumps over the lazy dog\nline 15  the quick brown fox jumps over the lazy dog\n",
            "line 16  the quick brown fox jumps over the lazy dog\nline 17  the quick brown",
            " fox jumps over the lazy dog\nline 18  the quick brown fox jumps over the lazy dog\n",
            "line 19  the quick brown fox jumps over the lazy dog\nline 20  the quick brown",
            " fox jumps over the lazy dog\nline 21  the quick brown fox jumps over the lazy dog\n",
            "line 22  the quick brown fox jumps over the lazy dog\nline 23  the quick brown",
            " fox jumps over the lazy dog\nline 24  the quick brown fox jumps over the lazy dog\n",
            "line 25  the quick brown fox jumps over the lazy dog\nline 26  the quick brown",
            " fox jumps over the lazy dog\nline 27  the quick brown fox jumps over the lazy dog\n",
            "line 28  the quick brown fox jumps over the lazy dog\nline 29  the quick brown",
            " fox jumps over the lazy dog\nline 30  the quick brown fox jumps over the lazy dog\n",
            "line 31  the quick brown fox jumps over the lazy dog\nline 32  the quick brown",
            " fox jumps over the lazy dog\nline 33  the quick brown fox jumps over the lazy dog\n",
            "line 34  the quick brown fox jumps over the lazy dog\nline 35  the quick brown",
            " fox jumps over the lazy dog\nline 36  the quick brown fox jumps over the lazy dog\n",
            "line 37  the quick brown fox jumps over the lazy dog\nline 38  the quick brown",
            " fox jumps over the lazy dog\nline 39  the quick brown fox jumps over the lazy dog\n",
            "line 40  the quick brown fox jumps over the lazy dog\n"
        ),
        )),
    },
    Fixture {
        name: "vim_open_close",
        // **`-n`: no swap file.** Without it vim writes `.swp` into the **current
        // directory**, and the capture runs from the repository root — so recording a
        // fixture left three 12 KB swap files in the working tree, visible in
        // `git status` and about to be committed. `-u NONE` and `-i NONE` keep the
        // config out of it; `-n` is the flag for the swap file.
        argv: &["vim", "-u", "NONE", "-N", "-n", "-i", "NONE"],
        // **Byte sequences, not words.** An earlier version of this wrote
        // `("Escape", 120)` and vim dutifully inserted the seven letters
        // `Escape` into the buffer, then `0`, then `G`, then `:q` as text — the
        // fixture recorded a document, not vim's drawing. Found by **reading** the
        // captured screen, which is the only reason a golden file is a golden file
        // and not a snapshot of whatever happened.
        keys: &[
            ("i", 150),
            ("hello from a golden fixture", 60),
            ("\x1b", 200),
            ("0", 150),
            ("G", 200),
        ],
        settle_ms: 800,
        quit: true,
        pre: None,
    },
    Fixture {
        name: "less_open",
        argv: &["less", "-F", "-X", "/etc/services"],
        keys: &[(" ", 250), ("/", 150), ("http", 250)],
        settle_ms: 800,
        quit: true,
        pre: None,
    },
    Fixture {
        name: "htop",
        // `-d 2` and a long first wait: htop does not draw its meters until it has
        // **one full sample**, and with `-d 5` the first capture produced a grid of
        // 24 empty lines. A golden file that records "nothing happened" is worse than
        // no golden file: it passes forever and proves nothing.
        argv: &["htop", "-d", "2"],
        keys: &[("", 3000)],
        settle_ms: 1500,
        // **Not** `quit`. htop draws on the **alternate screen** (`ESC[?1049h`) and
        // `q` makes it leave it (`ESC[?1049l`), which restores the **primary** buffer
        // — and the primary buffer is empty, because htop was the direct child and no
        // shell ever drew there. The first capture sent `q` and recorded a blank
        // screen.
        //
        // I read that as "the parser swallows htop's 11 314 bytes" and went looking for
        // a parser bug. Bisecting the byte stream showed a **complete, correct** htop
        // screen one byte before `ESC[?1049l` — CPU meters, memory, swap, load
        // average, uptime and the process table. The parser was right; the fixture
        // script was asking for the wrong moment.
        quit: false,
        pre: None,
    },
    Fixture {
        name: "top",
        // `-b -n 1` is batch mode: one screen, then it exits. Nothing to wait for and
        // nothing that changes between runs, which is what a golden file wants.
        argv: &["top", "-b", "-n", "1", "-d", "1"],
        keys: &[("", 300)],
        settle_ms: 600,
        quit: false,
        pre: None,
    },
    Fixture {
        name: "tmux",
        argv: &[
            "tmux",
            "new-session",
            "-s",
            "golden",
            "-x",
            "80",
            "-y",
            "24",
        ],
        keys: &[("", 600)],
        settle_ms: 900,
        quit: false,
        pre: None,
    },
    Fixture {
        name: "python_prompt",
        argv: &["python3", "-i", "-q"],
        // The **Return** is what runs it. Without it the capture recorded the echoed
        // command and an empty output line, which is a test of python's prompt and
        // nothing else.
        keys: &[(
            "print('\\033[1mbold\\033[0m and \\033[3mitalic\\033[0m and \\033[4munder\\033[0m')\r",
            300,
        )],
        settle_ms: 1200,
        quit: false,
        pre: None,
    },
];

const COLS: u16 = 80;
const ROWS: u16 = 24;

fn main() -> std::process::ExitCode {
    let want: Vec<String> = std::env::args().skip(1).collect();
    if want.is_empty() || want.iter().any(|w| w == "--list") {
        println!("fixtures:");
        for f in FIXTURES {
            println!("  {}", f.name);
        }
        println!("\ncapture one:  cargo run -p emuterra-termcore --example capture -- <name>");
        return std::process::ExitCode::SUCCESS;
    }

    let mut failed = false;
    for name in &want {
        match FIXTURES.iter().find(|f| f.name == name) {
            Some(f) => {
                if let Err(e) = capture(f) {
                    eprintln!("{name}: {e}");
                    failed = true;
                }
            }
            None => {
                eprintln!(
                    "{name}: no such fixture. Known: {:?}",
                    FIXTURES.iter().map(|f| f.name).collect::<Vec<_>>()
                );
                failed = true;
            }
        }
    }
    if failed {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vt")
}

fn capture(f: &Fixture) -> std::io::Result<()> {
    // `PtyCommand` has **no** `env` builder — the child inherits this process's
    // environment — so the variables are set here, before the spawn.
    //
    // That is a real gap worth naming rather than working around quietly: an SSH
    // session needs to put `TERM=xterm-256color` and `LANG` into the **remote**
    // environment, and a `PtyCommand` that cannot set a variable in the child's
    // environment cannot do that.
    //
    // `set_var` is `unsafe` from edition 2024 onwards; this crate is 2021, so it is a
    // plain call.
    std::env::set_var("TERM", "xterm-256color");
    std::env::set_var("LANG", "C.UTF-8");
    // Deterministic programs: no locale surprises, no first-run prompts.
    std::env::set_var("LC_ALL", "C.UTF-8");

    if let Some((path, content)) = f.pre {
        std::fs::write(path, content)
            .map_err(|e| std::io::Error::other(format!("pre {}: {e}", path)))?;
    }

    let cmd = emuterra_ptyx::PtyCommand::new(f.argv[0])
        .args(f.argv.iter().skip(1))
        .size(emuterra_ptyx::PtySize::new(COLS, ROWS));

    let mut pair =
        emuterra_ptyx::spawn(&cmd).map_err(|e| std::io::Error::other(format!("spawn: {e:?}")))?;
    pair.master
        .set_nonblocking(true)
        .map_err(|e| std::io::Error::other(format!("nonblocking: {e}")))?;

    let mut bytes: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    let start = Instant::now();
    let mut term = emuterra_termcore::Terminal::with_config(
        COLS,
        ROWS,
        emuterra_termcore::TerminalConfig {
            underlines: emuterra_termcore::UnderlinePolicy::All,
            ..emuterra_termcore::TerminalConfig::default()
        },
    );

    // The read loop is a copy of `emuterra-ui`'s `Session::pump`, and it has to be:
    // **the parser runs while the program is still talking to it**, and the replies go
    // straight back.
    //
    // An earlier version of this read the bytes and did nothing else, and `htop`
    // produced **9920 bytes and a completely blank screen**. `htop` sends `ESC[6n` —
    // "where is the cursor?" — and **waits for the answer** before it draws a single
    // meter. With nothing to answer it, it waits forever, and the empty screen looked
    // exactly like a parser that threw the output away.
    //
    // The application gets this right (`Session::flush_replies`, called on the data
    // *and* the idle path, with a comment about `cmd.exe` doing the same thing). The
    // capture tool did not, and the difference is this file's whole reason to exist
    // being honest.
    let mut pump = |pair: &mut emuterra_ptyx::PtyPair,
                    bytes: &mut Vec<u8>,
                    term: &mut emuterra_termcore::Terminal| {
        loop {
            match pair.master.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    term.advance(&buf[..n]);
                    for reply in term.take_replies() {
                        let _ = pair.master.write(&reply);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return true,
                Err(e) => {
                    eprintln!("  read: {e}");
                    return true;
                }
            }
        }
    };

    pump(&mut pair, &mut bytes, &mut term);

    for (keys, pause_ms) in f.keys {
        if !keys.is_empty() {
            let _ = pair.master.write(keys.as_bytes());
        }
        let until = Instant::now() + Duration::from_millis(*pause_ms);
        while Instant::now() < until {
            pump(&mut pair, &mut bytes, &mut term);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    if f.quit {
        let _ = pair.master.write(if f.name.starts_with("vim") {
            b":q\r"
        } else {
            b"q"
        });
    }

    let until = Instant::now() + Duration::from_millis(f.settle_ms);
    while Instant::now() < until {
        pump(&mut pair, &mut bytes, &mut term);
        std::thread::sleep(Duration::from_millis(10));
    }

    std::fs::create_dir_all(dir())?;
    let bin = dir().join(format!("{}.bin", f.name));
    std::fs::File::create(&bin)?.write_all(&bytes)?;

    // The screen state is the `term` that was fed **as the program talked**, not a
    // fresh replay: the two are the same when the program terminated, and differ when
    // it did not — and the difference (the trailing DSR, an unfinished sequence) is
    // part of what the fixture should record.
    let json = emuterra_termcore::screen_to_json(
        f.name,
        COLS,
        ROWS,
        &emuterra_termcore::Snapshot::of(term.grid()),
    );
    let json_path = dir().join(format!("{}.json", f.name));
    std::fs::write(&json_path, json)?;

    println!(
        "{}: {} bytes in {:.1}s -> {}",
        f.name,
        bytes.len(),
        start.elapsed().as_secs_f64(),
        bin.display()
    );
    Ok(())
}
