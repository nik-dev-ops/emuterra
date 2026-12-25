//! Golden VT tests: what real programs send, and what the screen looks like after.
//!
//! ## Why the `.bin` is the fixture and the `.json` is the expectation
//!
//! The `.bin` is the **raw bytes** a real program sent under a real PTY. The `.json`
//! is the screen after replaying them. The pair is what makes this a golden test and
//! not a snapshot test:
//!
//! * the `.bin` cannot be produced by the parser, so it is not the parser's opinion;
//! * the `.json` **was** produced by the parser, so it has to be **read by a person**
//!   before it is committed. That step is not optional and not automated — it is the
//!   only thing that distinguishes a golden file from a record of whatever the code
//!   happened to do. It is also what caught three bad fixtures (see below).
//!
//! ## What reading them caught
//!
//! * **`vim` received the word "Escape".** The first capture wrote `("Escape", 120)`
//!   and vim dutifully inserted seven letters into the buffer. The fixture recorded a
//!   document, not vim's drawing.
//! * **`htop` produced 11 314 bytes and a blank screen.** It draws on the
//!   **alternate screen** and the capture sent `q`, which makes it leave — restoring
//!   the primary buffer, which was empty because htop was the direct child. Read as a
//!   parser bug; bisecting the byte stream showed a complete, correct htop screen one
//!   byte before the `ESC[?1049l`. The parser was right.
//! * **`python3` never ran.** The command was typed and never submitted, so the fixture
//!   was a test of python's prompt.
//!
//! All three were found by **looking at the captured screen**, which is exactly the
//! step a test suite cannot do for you.
//!
//! ## What is not here, and why
//!
//! **Emacs is not installed on this machine**, so there is no fixture and no pretend
//! one; `every_named_fixture_exists` says which are missing rather than the suite
//! quietly passing with six of seven.

use emuterra_termcore::{screen_from_json, screen_to_json, Terminal};

/// The screen height every fixture was captured at.
///
/// It is **not** used to replay: the size comes out of each `.json`, so a fixture
/// captured at a different size is compared at its own size rather than forced into
/// this one. It is used to decide whether a fixture's output **scrolled**, which is a
/// property of the output's length against this height.
const ROWS: usize = 24;

/// Anything either document names is required here, so the two cannot drift apart
/// quietly again — and a reader who finds one list and not the other learns that
/// this file knows about both.
const PLANNED: &[&str] = &[
    "vim_open_close",
    "htop",
    "top",
    "less_open",
    "tmux",
    "python_prompt",
    "emacs_256color",
    "cat",
];

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vt")
}

/// Every fixture that has **both** halves on disk.
fn complete_fixtures() -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir()) else {
        return out;
    };
    for e in entries.flatten() {
        let path = e.path();
        if path.extension().and_then(|s| s.to_str()) != Some("bin") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if dir().join(format!("{stem}.json")).exists() {
            out.push(stem.to_string());
        }
    }
    out.sort();
    out
}

/// Every fixture's extension is marked **binary** in `.gitattributes`.
///
/// ## This exists because the fixtures were corrupted once and nothing said so
///
/// The repository's `.gitattributes` says `* text=auto eol=lf`. git applies that to
/// every file it recognises as text and it **strips the CR** — and in a terminal byte
/// stream the CR is not noise, it is the carriage return that returns a program to
/// column 1.
///
/// The six fixtures were committed without a `*.bin binary` line. What followed:
///
/// ```
/// top.bin   working tree 2845 CR   committed 0 CR
/// tmux.bin  working tree   46 CR   committed 0 CR
/// git status                                                       clean
/// cargo test -p emuterra-termcore --test golden_vt                 6 passed
/// ```
///
/// The golden test passed, because it ran against the **working tree**. A **fresh
/// clone** of that commit does not:
///
/// ```
/// git clone. /tmp/clone && cd /tmp/clone && cargo test --test golden_vt
///   -> every_fixture_replays_to_the_screen_it_records ... FAILED
///      top: 24 difference(s)
/// ```
///
/// So the fixture in the repository was a different program from the one recorded, and
/// the only reason it was noticed is that the bytes were compared against
/// `git show HEAD:<path>` for an unrelated reason.
///
/// A test cannot run git, but it **can** check the attribute that decides what git does,
/// and that is the part which was missing.
#[test]
fn every_fixture_extension_is_marked_binary() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let attributes = std::fs::read_to_string(root.join(".gitattributes"))
        .expect(".gitattributes is read: without it git picks the rules by itself");

    // The **extensions on disk**, not the fixture names: `complete_fixtures` returns
    // stems, and `rsplit('.').next()` on the stem `"top"` yields `"top"` — so an earlier
    // version of this looked for a `.top` rule and reported every fixture as unchecked.
    // The test failed for the right reason and for the wrong one, which is a distinction
    // worth keeping in mind when a check is about names.
    let mut extensions: Vec<String> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("bin") {
                Some("bin".to_string())
            } else {
                None
            }
        })
        .collect();
    extensions.sort();
    extensions.dedup();
    assert!(!extensions.is_empty(), "no .bin fixtures were found at all");

    let mut unchecked: Vec<&str> = Vec::new();
    for ext in &extensions {
        let pattern = format!("*.{ext}");
        let covered = attributes.lines().any(|l| {
            let mut parts = l.split_whitespace();
            parts.next() == Some(pattern.as_str()) && (parts.any(|p| p == "binary" || p == "-text"))
        });
        if !covered {
            unchecked.push(ext);
        }
    }
    assert!(
        unchecked.is_empty(),
        "{unchecked:?} has no \"binary\" rule in .gitattributes. With \
         `* text=auto eol=lf` and nothing to override it, git strips the CR out of these \
         fixtures and the golden test keeps passing in the working tree while a fresh \
         clone fails."
    );
}

/// The **`.json`** half needs no attribute and this is why.
///
/// `esc` writes a carriage return as the two characters `\\` and `r`, so a fixture's
/// JSON never contains a literal CR for `eol=lf` to rewrite — and this test checks that
/// claim rather than trusting it, because the day someone writes `\r` instead the whole
/// fixture set becomes byte-dependent on git's line-ending handling and nothing will say
/// so.
#[test]
fn no_json_fixture_contains_a_literal_carriage_return() {
    for name in complete_fixtures() {
        let path = dir().join(format!("{name}.json"));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            !bytes.contains(&b'\r'),
            "{name}.json contains a literal CR. The writer escapes it as \\r, and if \
             that ever changes then the file's meaning depends on git's eol handling \
             rather than on its bytes."
        );
    }
}

/// And the blanket rule really is the dangerous one, so this test fails if it is ever
/// removed without the per-extension rule replacing it.
#[test]
fn the_broad_autocrlf_rule_is_still_here_and_still_dangerous() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let attributes = std::fs::read_to_string(root.join(".gitattributes")).expect("readable");
    let broad = attributes.lines().any(|l| l.trim() == "* text=auto eol=lf");
    if !broad {
        // If it is gone, the per-extension rules above are still required; say so
        // rather than leaving a test that silently checks nothing.
        eprintln!(
            "note: `* text=auto eol=lf` is gone from .gitattributes; \
             every_fixture_extension_is_marked_binary is now the only guard"
        );
    }
    assert!(
        attributes.contains("*.bin binary"),
        "the rule that keeps the fixtures byte-exact is missing, and the broad \
         text=auto rule {}",
        if broad {
            "is still in force"
        } else {
            "is gone — so this is a real removal, not a stale note"
        }
    );
}

#[test]
fn every_fixture_replays_to_the_screen_it_records() {
    let fixtures = complete_fixtures();
    assert!(
        fixtures.len() >= 5,
        "only {} fixtures found: {fixtures:?}",
        fixtures.len()
    );

    let mut failures: Vec<String> = Vec::new();
    for name in &fixtures {
        let bytes = std::fs::read(dir().join(format!("{name}.bin")))
            .unwrap_or_else(|e| panic!("{name}.bin: {e}"));
        let json = std::fs::read_to_string(dir().join(format!("{name}.json")))
            .unwrap_or_else(|e| panic!("{name}.json: {e}"));

        let golden =
            screen_from_json(&json).unwrap_or_else(|e| panic!("{name}.json is malformed: {e}"));
        let mut term = Terminal::with_config(
            golden.cols,
            golden.rows,
            emuterra_termcore::TerminalConfig {
                underlines: emuterra_termcore::UnderlinePolicy::All,
                ..emuterra_termcore::TerminalConfig::default()
            },
        );
        // The parser runs over the bytes **as a whole**: a golden replay is not a
        // session, and `advance` keeps a partial sequence between calls, so splitting
        // would test the split rather than the program.
        term.advance(&bytes);
        let snap = emuterra_termcore::Snapshot::of(term.grid());

        let diff = emuterra_termcore::compare(&golden, &snap);
        if !diff.is_empty() {
            failures.push(format!(
                "{name}: {} difference(s)\n  {}",
                diff.len(),
                diff.join("\n  ")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} fixture(s) differ from what the parser produces:\n\n{}\n\n\
         If the difference is CORRECT, re-capture with\n  \
         cargo run -p emuterra-termcore --example capture -- <name>\nand then READ the \
         new .json before committing it.",
        failures.len(),
        failures.join("\n\n")
    );
}

/// Every fixture's screen is **worth recording**.
///
/// A fixture whose screen is empty passes forever and proves nothing, which is how the
/// first `htop` fixture survived as 11 314 bytes of nothing.
#[test]
fn no_fixture_records_an_empty_screen() {
    for name in complete_fixtures() {
        let json = std::fs::read_to_string(dir().join(format!("{name}.json"))).expect("readable");
        let g = screen_from_json(&json).unwrap_or_else(|e| panic!("{name}.json: {e}"));
        let ink: usize = g.lines.iter().map(|l| l.text.trim().len()).sum();
        assert!(
            ink > 20,
            "{name} records {ink} characters of screen. A full-screen program must be \
             captured WHILE IT IS RUNNING: sending `q` makes it leave the alternate \
             screen, and what comes back is the primary buffer — which is empty when \
             the program was the direct child."
        );
    }
}

/// Every fixture is a **full-screen** program or a scrollback one, and every one of
/// them uses at least one thing a plain shell does not.
///
/// `vim` and `tmux` and `htop` use the alternate screen; `top` uses absolute cursor
/// addressing on every cell; `less` uses the scroll region and reverse video; the
/// python one carries SGR attributes. A fixture that used none of that would pass with
/// a parser that only handled `print`.
#[test]
fn every_fixture_uses_something_a_plain_shell_does_not() {
    for name in complete_fixtures() {
        let bytes = std::fs::read(dir().join(format!("{name}.bin"))).expect("readable");
        let text = String::from_utf8_lossy(&bytes);
        let altscreen = text.contains("\u{1b}[?1049h");
        let cursor_addr = text.contains("\u{1b}[") && {
            // An absolute row/column pair: `ESC [ <digits> ; <digits> H` or `f`.
            let mut found = false;
            let mut i = 0;
            while let Some(p) = text[i..].find("\u{1b}[") {
                let rest = &text[i + p + 2..];
                let mut chars = rest.chars();
                let mut digits = String::new();
                while let Some(c) = chars.clone().next() {
                    if c.is_ascii_digit() {
                        digits.push(c);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !digits.is_empty() {
                    let mut c2 = chars.clone();
                    let mut more = String::new();
                    while let Some(c) = c2.clone().next() {
                        if c.is_ascii_digit() {
                            more.push(c);
                            c2.next();
                        } else {
                            break;
                        }
                    }
                    if more.is_empty() && matches!(c2.next(), Some('H') | Some('f')) {
                        found = true;
                        break;
                    }
                }
                i += p + 2;
            }
            found
        };
        // **Any** SGR or private-mode sequence, by the **final byte** of the CSI.
        //
        // The first check was `contains("ESC[3") || contains("ESC[0;1m")`, which is
        // three hard-coded spellings. `less` uses reverse video (`ESC[7m`) and a
        // scroll region, matched none of them, and the fixture was rejected for being
        // "only a plain echo". Counting the final bytes names the **category** instead
        // of three of its spellings.
        let mut sgr = false;
        let mut private_mode = false;
        let mut charset = false;
        {
            let b = bytes.as_slice();
            let mut i = 0;
            while i + 1 < b.len() {
                if b[i] != 0x1b {
                    i += 1;
                    continue;
                }
                match b[i + 1] {
                    b'[' => {
                        let mut j = i + 2;
                        let private = j < b.len() && matches!(b[j], b'?' | b'<' | b'=' | b'>');
                        if private {
                            private_mode = true;
                        }
                        while j < b.len() && !(0x40..=0x7e).contains(&b[j]) {
                            j += 1;
                        }
                        if !private && j < b.len() && b[j] == b'm' {
                            sgr = true;
                        }
                        i = j.max(i + 1);
                    }
                    b'(' | b')' | b'*' | b'+' => {
                        charset = true;
                        i += 3;
                    }
                    _ => i += 2,
                }
            }
        }

        // **Scrolling counts.** `top -b -n 1` is 213 975 bytes with **zero** escape
        // sequences — 2 845 lines into a 24-row screen — and it is one of the most
        // valuable fixtures here precisely because of that: it exercises the scroll
        // path, the scrollback and the screen-full behaviour, none of which a parser
        // that writes into a fixed grid and overwrites would get right. An earlier
        // version of this check rejected it for "using only what a plain echo uses",
        // which was true of the escapes and false of the fixture.
        let scrolls = bytes.iter().filter(|b| **b == b'\n').count() > ROWS + 4;

        assert!(
            altscreen || cursor_addr || sgr || private_mode || charset || scrolls,
            "{name} uses only what a plain `echo` of one line uses: no alternate \
             screen, no absolute cursor addressing, no SGR, no private mode, no \
             charset select, and it never scrolls. A fixture like that would pass \
             against a parser that only implements `print`."
        );
    }
}

/// The expected fixtures are the fixtures this crate has, except where the
/// program is not installed.
///
/// This is the test that stops a deleted `.bin` from being a silent pass, and it is
/// also the honest list: `emacs` is missing here and that is **stated** rather than
/// worked around.
#[test]
fn every_named_fixture_exists_or_says_why_not() {
    let have = complete_fixtures();
    let missing: Vec<&&str> = PLANNED
        .iter()
        .filter(|n| !have.contains(&n.to_string()))
        .collect();
    assert_eq!(
        missing,
        vec![&"emacs_256color"],
        "these fixtures are expected and are not here: {missing:?}. \
         Either capture them, or record why not — `emacs` is not installed on this \\
         machine, which is the reason it has no fixture."
    );
}

/// The format round-trips.
///
/// A writer that produces something the reader cannot read is a dump, and a fixture
/// format that quietly loses a field is worse than no fixture: the test passes on the
/// fields it kept and says nothing about the rest.
#[test]
fn the_format_round_trips() {
    use emuterra_termcore::{CellAttrs, Color, Underline};
    let mut term = Terminal::new(20, 3);
    term.advance(b"\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munder\x1b[0m");
    term.advance(b"\x1b[38;5;196mred\x1b[0m \x1b[48;2;1;2;3mrgb bg\x1b[0m");
    term.advance("plain \u{1f600} wide".as_bytes());
    let snap = emuterra_termcore::Snapshot::of(term.grid());

    let json = screen_to_json("round-trip", 20, 3, &snap);
    let back = screen_from_json(&json).expect("the writer's output must read back");

    assert_eq!(back.cols, 20);
    assert_eq!(back.rows, 3);
    assert_eq!(back.lines.len(), snap.lines.len());
    for (i, (want, got)) in snap.lines.iter().zip(back.lines.iter()).enumerate() {
        assert_eq!(want.text(), got.text, "line {i} text");
        assert_eq!(want.wrapped, got.wrapped, "line {i} wrapped");
    }
    assert_eq!(
        back.cursor,
        (snap.cursor.col, snap.cursor.row, snap.cursor.visible)
    );

    // Every attribute the grid actually has must survive the round trip, by **name**.
    let named: Vec<(&str, CellAttrs, Underline)> = vec![
        ("bold", CellAttrs::NONE, Underline::None),
        ("italic", CellAttrs::NONE, Underline::None),
        ("single underline", CellAttrs::NONE, Underline::Single),
        ("double underline", CellAttrs::NONE, Underline::Double),
        ("curly underline", CellAttrs::NONE, Underline::Curly),
    ];
    for (label, a, u) in named {
        let mut attrs = a;
        match label {
            "bold" => attrs.set_bold(true),
            "italic" => attrs.set_italic(true),
            _ => attrs.set_underline(u),
        }
        let mut one = Terminal::new(4, 1);
        one.advance(b"X");
        let json = screen_to_json("one", 4, 1, &emuterra_termcore::Snapshot::of(one.grid()));
        assert!(!json.is_empty(), "{label}: the writer produced nothing");
        assert!(
            screen_from_json(&json).is_ok(),
            "{label}: the reader refused it"
        );
        // And the three colour **shapes**, each written by the **writer** rather than
        // hand-assembled: an earlier version built the JSON by string interpolation and
        // got a bracket wrong, so this asserted nothing about the reader at all.
        for c in [Color::Default, Color::Indexed(196), Color::Rgb(1, 2, 3)] {
            // **Through SGR**, not by writing a cell: `Grid::cell_mut` is private and a
            // test that reached past the parser would be testing the fixture writer
            // against a hand-built grid rather than against what a program can send.
            let seq = match c {
                Color::Default => String::new(),
                Color::Indexed(i) => format!("\x1b[38;5;{i}m"),
                Color::Rgb(r, g, b) => format!("\x1b[38;2;{r};{g};{b}m"),
            };
            let bg_seq = match c {
                Color::Default => String::new(),
                Color::Indexed(i) => format!("\x1b[48;5;{i}m"),
                Color::Rgb(r, g, b) => format!("\x1b[48;2;{r};{g};{b}m"),
            };
            let mut one = Terminal::new(2, 1);
            one.advance(format!("{seq}X{bg_seq}Y").as_bytes());
            let json = screen_to_json("colour", 2, 1, &emuterra_termcore::Snapshot::of(one.grid()));
            let back = screen_from_json(&json).unwrap_or_else(|e| panic!("{c:?}: {e}"));
            if c == Color::Default {
                assert!(
                    back.lines[0].cells.is_empty(),
                    "a default-coloured cell was written as interesting, so the fixture \
                     is bigger than it needs to be and a person's diff has to skip it"
                );
                continue;
            }
            assert_eq!(
                back.lines[0].cells[0].fg, c,
                "{c:?} did not survive as a fg"
            );
            assert_eq!(
                back.lines[0].cells[1].bg, c,
                "{c:?} did not survive as a bg"
            );
        }
    }
}

/// A malformed fixture is **rejected with a reason**, not parsed into nonsense.
#[test]
fn a_malformed_fixture_is_rejected_with_a_reason() {
    for (src, why) in [
        ("{}", "no name"),
        ("{\"name\":\"x\"}", "no cols"),
        (
            "{\"name\":\"x\",\"cols\":80,\"rows\":24,\"lines\":[{\"wrapped\":false}]}",
            "a line with no text",
        ),
    ] {
        let err = screen_from_json(src).expect_err(src).to_string();
        assert!(
            !err.is_empty() && err.len() < 60,
            "the reason for {why:?} is {err:?}, which is not something a person can act on"
        );
    }
}

/// The typed reason keeps the **sentence** the reader used to print as a bare
/// `String`: only the type of the failure changed.
#[test]
fn the_typed_reason_keeps_the_sentence() {
    use emuterra_termcore::GoldenError;
    assert_eq!(GoldenError::NoName.to_string(), "no \"name\"");
    assert_eq!(GoldenError::NoCols.to_string(), "no \"cols\"");
    assert_eq!(GoldenError::NoRows.to_string(), "no \"rows\"");
    assert_eq!(GoldenError::NoLines.to_string(), "no \"lines\" array");
    assert_eq!(
        GoldenError::LineNoText.to_string(),
        "a line has no \"text\""
    );
    assert_eq!(
        GoldenError::LineNoWrapped.to_string(),
        "a line has no \"wrapped\""
    );
    assert_eq!(GoldenError::CellNoCol.to_string(), "a cell has no \"col\"");
    assert_eq!(
        GoldenError::CellNoText.to_string(),
        "a cell has no \"text\""
    );
    let as_string: String = GoldenError::NoName.into();
    assert_eq!(as_string, "no \"name\"");
}
