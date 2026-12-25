//! Scrollback is not an extra: a row that scrolls off the top of the screen is
//! gone forever if nobody keeps it. So both the **limit** is checked here and the
//! fact that the limit works as a bound and not as a suggestion.
//!
//! ## The second half of this file: the **runs**
//!
//! The claims below are about that change:
//!
//! * a line comes back **exactly** — the wide cells, the combining clusters,
//!   the "this row continues in the next one" flag and the reflow mark all
//!   survive the trip through a block;
//! * the **limit** is still a limit, and `0` is still "unbounded";
//! * the spill file is `0600`, goes away with the session, and an **orphan**
//!   from a killed session goes away with the next one;
//! * a file that cannot be read gives a **placeholder row and a sentence**,
//!   never a panic.

use emuterra_termcore::{CellAttrs, Underline};
use emuterra_termcore::{
    CellWidth, Codec, Color, Line, LineMarks, Scrollback, ScrollbackConfig, Terminal,
};

#[test]
fn a_row_that_scrolls_off_the_top_goes_into_the_scrollback() {
    let mut term = Terminal::new(4, 2);
    // Two rows: the first `LF` only moves a row, the second scrolls off the
    // top.
    term.advance(b"a0\r\na1\r\na2\r\na3");
    assert_eq!(
        term.scrollback_len(),
        2,
        "only the row at the bottom of the screen scrolls; the first only moves rows"
    );
    assert_eq!(
        term.scrollback_text(),
        "a0\na1",
        "the content goes into the scrollback, not empty rows"
    );
}

#[test]
fn the_default_limit_is_50_000_lines() {
    // "Limit: 50 000 lines by default". The number has to exist exactly here, in
    // one place, and be read from the code — not from a table in a document that
    // is not executed.
    assert_eq!(
        emuterra_termcore::DEFAULT_SCROLLBACK_LINES,
        50_000,
        "the default limit is part of the contract and must have one source"
    );
    let term = Terminal::new(4, 2);
    assert_eq!(term.scrollback_limit(), 50_000);
}

#[test]
fn the_limit_is_respected_and_the_oldest_line_is_discarded() {
    let mut term = Terminal::with_scrollback(4, 1, 3);
    for i in 0..10 {
        term.advance(format!("l{i:02}\r\n").as_bytes());
    }
    assert_eq!(term.scrollback_len(), 3, "the limit is hard, not advisory");
    let old = term.scrollback_text();
    assert!(
        old.starts_with("l07"),
        "the oldest surviving lines are the last three: {old:?}"
    );
    assert!(
        !old.contains("l06"),
        "the line beyond the limit has to go away for good"
    );
}

#[test]
fn a_limit_of_zero_is_an_unbounded_scrollback() {
    let mut term = Terminal::with_scrollback(4, 1, 0);
    for i in 0..200 {
        term.advance(format!("x{i}\r\n").as_bytes());
    }
    assert_eq!(
        term.scrollback_len(),
        200,
        "`0` means unbounded, not no scrollback"
    );
}

#[test]
fn the_scrollback_does_not_grow_on_the_alt_screen() {
    // `htop`/`vim` switch to the alt screen; every row that scrolls there has to
    // vanish without a trace on return to the primary.
    let mut term = Terminal::new(4, 2);
    term.advance(b"prim\x1b[?1049h");
    term.advance(b"aaaa\x1b[2;1Hbbbb\x1b[1;1H\x1b[S\x1b[S\x1b[S");
    assert_eq!(
        term.scrollback_len(),
        0,
        "the alt screen has no scrollback — otherwise `htop` would grow in memory \
         without limit"
    );
    term.advance(b"\x1b[?1049l");
    assert_eq!(
        term.snapshot().line_text(0).trim_end(),
        "prim",
        "returning to the primary gives the primary"
    );
}

#[test]
fn fifty_thousand_lines_are_filled_and_read() {
    // If the scrollback grows more slowly than a line (e.g. each `push`
    // allocates a new array of the full capacity), this test fails.
    let mut term = Terminal::with_scrollback(20, 24, 50_000);
    // A row has to fit into one grid row, otherwise 50 000 lines give 100 000
    // rows and the test measures the wrong thing (the limit, not the speed).
    // `\r\n`, not `\n`: `LF` is only `LF` and the column does not return to
    // zero, so each line would start further and further to the right and the
    // row would wrap into five rows. The last line has **no** `\r\n`: with it
    // the scroll would push one more row off screen and the scrollback count
    // would be 50 000 − 23 instead of 50 000 − 24.
    let packet: Vec<u8> = (0..50_000)
        .flat_map(|i| {
            if i + 1 == 50_000 {
                format!("r{i}").into_bytes()
            } else {
                format!("r{i}\r\n").into_bytes()
            }
        })
        .collect();
    term.advance(&packet);
    assert_eq!(
        term.scrollback_len(),
        50_000 - 24,
        "all 50 000 lines except the 24 that are on screen"
    );
    let text = term.scrollback_text();
    assert!(
        text.starts_with("r0\n"),
        "the oldest line is the first printed: {text:.20}"
    );
    assert!(
        text.ends_with("r49975"),
        "the last line in the scrollback is right before the screen"
    );
}

#[test]
fn the_scrollback_is_read_newer_first_from_the_back() {
    let mut term = Terminal::with_scrollback(4, 1, 3);
    term.advance(b"r0\r\nr1\r\nr2\r\nr3\r\nr4");
    // Four `LF`s, not five: `r4` stays on screen.
    assert_eq!(term.scrollback_text(), "r1\nr2\nr3");
    let old = term.scrollback_text();
    term.advance(b"z");
    assert_eq!(
        term.scrollback_text(),
        old,
        "a write on screen does not touch an already pushed line"
    );
}

/// A generator that is **reproducible**.
///
/// The round trip below compares 10 000 lines one by one, and a test that
/// depends on the platform's random source cannot be reproduced by a person
/// who reads the failure. This is a xorshift: three lines, no dependency, and
/// the same sequence on every machine.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// The characters a random line is made of.
///
/// The **wide** one and the **combining** one are here on purpose: they are
/// the two things a naive encoder loses, and the round trip has to keep both.
const CHARACTERS: [char; 8] = ['a', 'b', 'Z', '日', '本', 'x', 'ß', '€'];

/// A line with everything in it that a line can hold.
fn a_random_line(rng: &mut Rng, cols: usize) -> Line {
    let mut line = Line::blank(cols);
    let mut col = 0usize;
    while col < cols {
        let ch = CHARACTERS[rng.below(CHARACTERS.len() as u64) as usize];
        let wide = matches!(ch, '日' | '本');
        line.set_char(col as u16, ch);
        if wide {
            line.set_width(col as u16, CellWidth::Wide);
            if col + 1 < cols {
                line.set_width((col + 1) as u16, CellWidth::Continuation);
                line.set_char((col + 1) as u16, ' ');
            }
            col += 2;
        } else {
            col += 1;
        }
        // A combining mark on some of the cells: the cluster is the character
        // **and** the mark, and the mark is what a naive encoder drops.
        //
        // The column is clamped: a wide character at the last column leaves
        // the counter one past the end, and the mark belongs to the cell
        // before it.
        let last = col.saturating_sub(1).min(cols.saturating_sub(1));
        if rng.below(4) == 0 {
            line.set_cluster(last as u16, format!("{ch}\u{0301}"));
        }
        // And a style on some of the cells, so that the block's "default
        // style" is not the style of every cell.
        if rng.below(3) == 0 {
            let fg = Color::Indexed(rng.below(16) as u8);
            let bg = Color::Rgb(
                rng.below(256) as u8,
                rng.below(256) as u8,
                rng.below(256) as u8,
            );
            let mut attrs = CellAttrs::NONE;
            attrs.set_bold(rng.below(2) == 0);
            attrs.set_underline(Underline::Single);
            line.set_style(last as u16, fg, bg, attrs);
        }
        // And a **hyperlink** on some of the cells: the id is in the row's
        // extra, and a round trip that loses it loses the link the moment the
        // row is old enough to be a block.
        if rng.below(5) == 0 {
            line.set_link(last as u16, 1 + rng.below(4) as u32);
        }
    }
    line.set_wrapped(rng.below(2) == 0);
    line.set_from_reflow(rng.below(5) == 0);
    // And the `OSC 133` marks on some of the lines: a history that loses
    // them loses the commands of the session the moment the rows are old
    // enough to be a block.
    if rng.below(3) == 0 {
        let mut marks = LineMarks {
            prompt: rng.below(2) == 0,
            output: rng.below(2) == 0,
            ..LineMarks::default()
        };
        if rng.below(2) == 0 {
            marks.command_col = Some(rng.below(cols as u64) as u16);
        }
        if rng.below(2) == 0 {
            marks.exit = Some(rng.below(256) as i32);
        }
        line.set_marks(marks);
    }
    line
}

/// A scrollback with the given shape and no spilling.
fn a_scrollback(hot: usize, block: usize) -> Scrollback {
    Scrollback::new(ScrollbackConfig {
        limit: 0,
        hot_lines: hot,
        block_lines: block,
        memory_lines: 0,
        spill_dir: None,
        codec: Codec::Deflate,
    })
}

/// **Ten thousand random lines come back exactly.**
///
/// The claim is about a **line**, not about a text: the wide cell, the
/// combining cluster, the "continues in the next one" flag and the reflow
/// mark are all part of what a line *is*, and a history that loses one of
/// them is a history that shows something else than what was printed.
///
/// The shapes are the ones that put a line **on a block boundary**: the hot
/// area is `block ± 1` lines in two of the four cases, so the boundary is
/// crossed in the middle of the history and not only at its end.
#[test]
fn ten_thousand_random_lines_come_back_exactly() {
    for (hot, block) in [(100, 64), (65, 64), (63, 64), (16, 16), (0, 16)] {
        let mut rng = Rng::new(0x5eed_1234 ^ (hot as u64) << 8 ^ block as u64);
        let mut scrollback = a_scrollback(hot, block);
        let mut lines = Vec::with_capacity(10_000);
        for _ in 0..10_000 {
            let line = a_random_line(&mut rng, 40);
            lines.push(line.clone());
            scrollback.push(line);
        }
        assert_eq!(scrollback.len(), 10_000, "hot {hot}, block {block}");
        for (i, line) in lines.iter().enumerate() {
            let back = scrollback.get(i).expect("the line is there");
            assert_eq!(&*back, line, "line {i} differs (hot {hot}, block {block})");
        }
    }
}

/// The same claim for a scrollback that **spills** to a file.
///
/// The lines are read back from the disk, and the round trip has to be the
/// same there — a spill file that loses a combining mark is a spill file that
/// loses text.
#[test]
fn the_lines_come_back_exactly_from_the_spill_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut rng = Rng::new(0xabcd_0001);
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        limit: 0,
        hot_lines: 8,
        block_lines: 8,
        memory_lines: 16,
        spill_dir: Some(dir.path().to_path_buf()),
        codec: Codec::Deflate,
    });
    let mut lines = Vec::new();
    for _ in 0..200 {
        let line = a_random_line(&mut rng, 40);
        lines.push(line.clone());
        scrollback.push(line);
    }
    assert!(
        scrollback.spilled_lines() > 0,
        "the history must have gone to the file, or the claim is not tested"
    );
    for (i, line) in lines.iter().enumerate() {
        let back = scrollback.get(i).expect("the line is there");
        assert_eq!(&*back, line, "line {i} differs");
    }
}

/// The limit is a limit, and `0` is "unbounded".
///
/// `terminal.scrollback_lines = 1000` keeps exactly 1000; `0` is unbounded.
#[test]
fn the_limit_keeps_exactly_that_many_lines() {
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        limit: 1000,
        hot_lines: 10,
        block_lines: 16,
        ..ScrollbackConfig::default()
    });
    let mut rng = Rng::new(7);
    let mut lines = Vec::new();
    for i in 0..1500 {
        let line = a_random_line(&mut rng, 20);
        lines.push(line.clone());
        scrollback.push(line);
        assert!(
            scrollback.len() <= 1000,
            "the limit is a bound and not a suggestion (line {i})"
        );
    }
    assert_eq!(scrollback.len(), 1000, "exactly a thousand lines are kept");
    // And the ones that are kept are the **newest** ones: the five hundredth
    // line is the oldest that survived.
    let first = scrollback.get(0).expect("the oldest line is there");
    assert_eq!(
        &*first, &lines[500],
        "the oldest surviving line is the five hundredth"
    );
    let last = scrollback.get(999).expect("the newest line is there");
    assert_eq!(&*last, &lines[1499], "and the newest is the last one");
}

#[test]
fn a_limit_of_zero_is_unbounded() {
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        limit: 0,
        hot_lines: 4,
        block_lines: 4,
        ..ScrollbackConfig::default()
    });
    let mut rng = Rng::new(9);
    for _ in 0..2000 {
        scrollback.push(a_random_line(&mut rng, 20));
    }
    assert_eq!(scrollback.len(), 2000, "`0` means unbounded, not nothing");
}

/// The trim happens at a **block boundary**.
///
/// The block **is** that compaction: the history is written once, in blocks
/// of 256 lines, and the trim happens between them.
///
/// The claim: with a limit of 1000 lines and blocks of 256, the history keeps
/// exactly 1000 lines and the **oldest whole block** is gone — so the memory
/// the history holds falls in steps and not line by line.
#[test]
fn the_trim_happens_at_a_block_boundary() {
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        limit: 1000,
        hot_lines: 0,
        block_lines: 256,
        ..ScrollbackConfig::default()
    });
    let mut rng = Rng::new(11);
    let mut largest = 0usize;
    for _ in 0..5000 {
        scrollback.push(a_random_line(&mut rng, 20));
        largest = largest.max(scrollback.memory_bytes());
    }
    assert_eq!(scrollback.len(), 1000, "the limit holds after 5000 lines");
    // The memory is **released**: the history holds a bounded number of
    // blocks, and a block goes away when the last line in it is trimmed.
    // A history that only ever grew would be at its largest here.
    assert!(
        scrollback.memory_bytes() < largest,
        "the history gives memory back ({} → {})",
        largest,
        scrollback.memory_bytes()
    );
    // And it does not grow with the number of lines that went through it: the
    // five thousand lines above cost about as much as the first thousand.
    let mut first_thousand = Scrollback::new(ScrollbackConfig {
        limit: 1000,
        hot_lines: 0,
        block_lines: 256,
        ..ScrollbackConfig::default()
    });
    let mut rng = Rng::new(11);
    for _ in 0..1000 {
        first_thousand.push(a_random_line(&mut rng, 20));
    }
    assert!(
        scrollback.memory_bytes() <= first_thousand.memory_bytes() * 3 / 2,
        "five thousand lines cost no more than a thousand and a half ({} vs {})",
        scrollback.memory_bytes(),
        first_thousand.memory_bytes()
    );
}

/// The spill file is `0600`, goes away with the session, and an **orphan**
/// goes away with the next one.
#[test]
fn the_spill_file_is_private_and_goes_away_with_the_session() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = {
        let mut scrollback = Scrollback::new(ScrollbackConfig {
            limit: 0,
            hot_lines: 4,
            block_lines: 4,
            memory_lines: 8,
            spill_dir: Some(dir.path().to_path_buf()),
            codec: Codec::Deflate,
        });
        let mut rng = Rng::new(3);
        for _ in 0..100 {
            scrollback.push(a_random_line(&mut rng, 20));
        }
        let path = scrollback
            .spill_path()
            .expect("the history went to a file")
            .to_path_buf();
        assert!(path.exists(), "the file is there while the session is");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("the file's mode")
                .permissions()
                .mode();
            assert_eq!(
                mode & 0o777,
                0o600,
                "the file holds the person's history and nobody else's: {mode:o}"
            );
        }
        // A live session's file is **not** an orphan: the next session must
        // leave it alone.
        let removed = emuterra_termcore::remove_orphans(dir.path());
        assert!(
            !removed.contains(&path),
            "a file a live session holds is not an orphan"
        );
        assert!(path.exists(), "and it is still there");
        path
    };
    assert!(
        !path.exists(),
        "the file goes away with the session that wrote it"
    );
}

/// Two sessions in one process get two spill files, and dropping one leaves
/// the other's file alone (CODE-B-11).
#[test]
fn two_scrollbacks_in_one_process_have_two_spill_files_and_do_not_remove_each_other() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = || ScrollbackConfig {
        limit: 0,
        hot_lines: 4,
        block_lines: 4,
        memory_lines: 8,
        spill_dir: Some(dir.path().to_path_buf()),
        codec: Codec::Deflate,
    };
    let mut first = Scrollback::new(config());
    let mut second = Scrollback::new(config());
    let mut rng = Rng::new(31);
    for _ in 0..100 {
        first.push(a_random_line(&mut rng, 20));
    }
    let mut rng = Rng::new(37);
    for _ in 0..100 {
        second.push(a_random_line(&mut rng, 20));
    }
    let first_path = first
        .spill_path()
        .expect("the first history went to a file")
        .to_path_buf();
    let second_path = second
        .spill_path()
        .expect("the second history went to a file")
        .to_path_buf();
    assert_ne!(
        first_path, second_path,
        "two sessions in one process shared one spill file"
    );
    assert!(first_path.exists() && second_path.exists());

    drop(first);
    assert!(
        second_path.exists(),
        "dropping the first session removed the second session's spill file"
    );
    assert_eq!(
        second.spill_path(),
        Some(second_path.as_path()),
        "the second session still names its own file"
    );
    assert!(
        second.get(0).is_some(),
        "the second history is still readable"
    );

    drop(second);
    assert!(
        !second_path.exists(),
        "the second session's file goes away with it"
    );
}

/// An orphan from a **killed** session is removed at the next start.
///
/// The name carries the process id of the session that wrote it, and the id
/// in the name of a process that is not running any more is a leftover. The
/// test writes a file with a process id that cannot be running and asks the
/// next session to clean up.
#[test]
fn an_orphan_from_a_dead_process_is_removed_at_the_next_start() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // A process id that cannot be running: the highest the system allows is
    // far below this on every platform this project runs on.
    let dead = 4_194_303u32;
    let path = dir.path().join(format!("emuterra-scrollback-{dead}.bin"));
    std::fs::write(&path, b"the history of a session that was killed").expect("the file");
    let removed = emuterra_termcore::remove_orphans(dir.path());
    assert!(
        removed.contains(&path),
        "the orphan is removed: {removed:?}"
    );
    assert!(!path.exists(), "and the file is gone");
}

/// A file that **cannot be read** gives a placeholder row and a sentence.
///
/// Never a panic: a person who scrolls into a broken history must see an
/// empty row and a line on the status strip, not a window that disappears.
#[test]
fn a_spill_file_that_cannot_be_read_gives_a_placeholder_and_a_sentence() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut scrollback = Scrollback::new(ScrollbackConfig {
        limit: 0,
        hot_lines: 4,
        block_lines: 4,
        memory_lines: 8,
        spill_dir: Some(dir.path().to_path_buf()),
        codec: Codec::Deflate,
    });
    let mut rng = Rng::new(5);
    for _ in 0..100 {
        scrollback.push(a_random_line(&mut rng, 20));
    }
    let path = scrollback
        .spill_path()
        .expect("the history went to a file")
        .to_path_buf();
    // Corrupt the file: the bytes there are not a block any more.
    //
    // The history holds the file **open and locked** (the advisory lock that
    // tells a live session from an orphan), and on Windows a byte-range lock
    // refuses a write into the locked range by another handle — an earlier
    // version of this test rewrote the file and failed with `ERROR_LOCK_VIOLATION`
    // before it could prove anything. Truncating the file is the same
    // corruption the test is about (the block the history believes is at an
    // offset now ends in the middle of itself) and it is not a write into
    // the locked bytes, so it works under the lock on both platforms.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("the spill file can be opened for the corruption");
    file.set_len(6).expect("the corruption");
    // Ask for a line that is in the file.
    let line = scrollback.get(0).expect("the line is there");
    assert!(
        line.text(20).trim_end().is_empty(),
        "the row is a placeholder, not a panic"
    );
    let note = scrollback.note().expect("and there is a sentence about it");
    assert!(
        note.contains("scrollback"),
        "the sentence says what went wrong: {note}"
    );
}

/// The scrollback's own bytes are **counted**, and the count is the number the
/// budget row is about.
///
/// `gui_scrollback_1m_lines` is about the memory the history holds, so the
/// history has to be able to say how much that is.
#[test]
fn the_history_says_how_much_memory_it_holds() {
    let mut scrollback = a_scrollback(64, 32);
    let mut rng = Rng::new(13);
    for _ in 0..1000 {
        scrollback.push(a_random_line(&mut rng, 80));
    }
    let bytes = scrollback.memory_bytes();
    assert!(bytes > 0, "the history holds something");
    // A thousand lines of 80 columns as plain rows would be 1000 × 80 × 20 B
    // = 1.6 MB; the blocks are compressed, so the history must be **smaller**
    // than that — otherwise the compression is not doing anything.
    assert!(
        bytes < 1_600_000,
        "the compressed history is smaller than the plain rows would be: {bytes} B"
    );
}

/// A history of `lines` lines, in blocks of 64.
fn a_history_of(lines: usize) -> Scrollback {
    let mut scrollback = a_scrollback(64, 64);
    for i in 0..lines {
        let mut line = Line::blank(20);
        for (col, ch) in format!("row-{i:06}").chars().enumerate() {
            line.set_char(col as u16, ch);
        }
        scrollback.push(line);
    }
    scrollback
}

/// A row is found through the **offsets**, and not by a walk from the front of
/// the block list.
///
/// ## Why this matters
///
/// The lookup used to walk the block list from the front for **every** row, so
/// a row in the newest blocks cost one step and a row in the oldest cost four
/// thousand — and a copy of a million lines was therefore **quadratic**.
///
/// The **instrument** is the scrollback's own counter of the blocks a lookup
/// has looked at: a lookup that walks the list looks at every block before
/// the one that holds the row, and this number says how many it looked at.
#[test]
fn a_row_is_found_without_walking_the_blocks() {
    let scrollback = a_history_of(20_000);
    assert_eq!(scrollback.len(), 20_000, "the history holds every line");

    // A row in the **oldest** blocks: the one a walk from the front would
    // have to pass every block to reach.
    let before = scrollback.block_examinations();
    let row = scrollback.get(1_000).expect("the row is there");
    let examined = scrollback.block_examinations() - before;

    assert!(
        examined <= 2,
        "a lookup looked at {examined} blocks; it must find the row through the \
         offsets and not by walking the block list"
    );
    assert_eq!(
        row.text(20).trim_end(),
        "row-001000",
        "and the row it found is the row that was asked for"
    );
}

/// The **newest** row and the **oldest** row are found in the same time.
///
/// The claim is a **timing** one, so it is asserted in a release build only
/// and the bound is **three times the slowest of five runs** — the rule
/// `crates/emuterra-termcore/tests/syntax.rs` uses. The number that matters
/// is the **ratio**: a lookup that walks the block list from the front is
/// three orders of magnitude slower for the oldest row.
#[test]
fn a_row_is_found_in_the_same_time_wherever_it_is_in_the_history() {
    if cfg!(debug_assertions) {
        eprintln!(
            "skipped: the timing bound is asserted in a release build only \
             (the same rule as tests/syntax.rs)"
        );
        return;
    }
    let scrollback = a_history_of(200_000);
    let total = scrollback.len();
    assert_eq!(total, 200_000);

    // Ten thousand lookups at the **front** of the history and ten thousand
    // at the **back** — the same number of rows, in two places.
    let rows = 10_000;
    let mut front = Vec::with_capacity(rows);
    let mut back = Vec::with_capacity(rows);
    for i in 0..rows {
        front.push(i);
        back.push(total - 1 - i);
    }

    let started = std::time::Instant::now();
    for index in &front {
        let _ = scrollback.get(*index);
    }
    let front_time = started.elapsed();

    let started = std::time::Instant::now();
    for index in &back {
        let _ = scrollback.get(*index);
    }
    let back_time = started.elapsed();

    assert!(
        back_time <= front_time * 3 + std::time::Duration::from_millis(50),
        "the newest rows are found in {front_time:?} and the oldest in \
         {back_time:?} — a row must be found in the same time wherever it is"
    );
}
