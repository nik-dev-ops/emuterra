//! The text diff, bounded.
//!
//! The claims here are one test each:
//! `equal_texts_have_no_hunk`, `one_changed_line_is_one_hunk`,
//! `the_unified_output_matches_gnu_diff`,
//! `a_file_above_the_limit_is_refused_with_its_size` and
//! `a_binary_file_is_not_diffed_as_text`.
//!
//! Three more are here because the module makes claims the plan does not
//! name: that the **bound is read from the schema**, that a file **without a
//! final newline** says so the way GNU says it, and that two changes close
//! enough to share their context are **one** hunk.
//!
//! `two_dissimilar_files_at_the_bound_do_not_abort_the_process` — before the
//! walk was bounded, two dissimilar files of 138 KB **aborted the process**
//! (the memory allocation failed); the walk is now bounded in its distance
//! **and** in its memory, and the pair is **refused with a sentence** that
//! names the bound. The other two are
//! `a_pair_whose_edit_distance_exceeds_the_bound_is_refused_with_a_sentence`
//! and `a_small_pair_is_still_diffed_exactly` — the GNU comparison stays
//! green for the pairs that are inside the bound.
//!
//! The comparison with GNU is a comparison and not a restatement: the
//! fixtures in `tests/fixtures/textdiff/` were produced by the real `diff`
//! on this machine and the command is written in each fixture's header.
//!
//! **Nothing here waits and nothing here touches the disk.** The diff is a
//! pure function over two texts, and the fixtures are read from the
//! repository, not written to it.

use std::path::PathBuf;

use emuterra_session::Settings;
use emuterra_transfer::{
    binary_note, diff_bytes, diff_lines, is_binary, too_different_note, too_large_note, unified,
    DiffOutcome, DiffSettings, DiffSide, Hunk, LineKind, MAX_EDIT_DISTANCE,
};

/// The directory the fixtures live in.
fn fixture_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("textdiff")
        .join(name)
}

/// A fixture's expected output, with its header comment lines removed.
///
/// The header is the command that produced the file, and it is **part of the
/// fixture**: a comparison against a file that does not say how it was made
/// is a comparison against a claim.
fn expected_output(name: &str) -> String {
    let path = fixture_dir(name).join("expected.txt");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} cannot be read: {error}", path.display()));
    let body: String = raw
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect();
    body
}

/// A fixture's two files.
fn fixture_pair(name: &str) -> (String, String) {
    let dir = fixture_dir(name);
    let a = std::fs::read_to_string(dir.join("a.txt"))
        .unwrap_or_else(|error| panic!("a.txt cannot be read: {error}"));
    let b = std::fs::read_to_string(dir.join("b.txt"))
        .unwrap_or_else(|error| panic!("b.txt cannot be read: {error}"));
    (a, b)
}

/// The hunks of two texts that are **inside** the bound.
///
/// The pairs in these tests are small and are well inside the edit-distance
/// bound, so a refusal here is a defect and not an answer.
fn hunks_of(a: &str, b: &str) -> Vec<Hunk> {
    diff_lines(a, b).expect("the pair is inside the edit-distance bound")
}

/// Two texts that are the same produce **no** hunk at all.
///
/// Not "one empty hunk" and not "one hunk with no lines": **no** hunk, so a
/// caller can ask "are these equal" by asking whether the list is empty.
#[test]
fn equal_texts_have_no_hunk() {
    let hunks = hunks_of("alpha\nbravo\n", "alpha\nbravo\n");
    assert!(
        hunks.is_empty(),
        "two texts that are the same have no hunk, got {hunks:?}"
    );
    assert_eq!(
        unified("a.txt", "b.txt", &hunks, 3),
        "",
        "GNU prints nothing at all for two files that are the same"
    );
}

/// One changed line is **one** hunk.
///
/// The hunk covers the changed line and the context around it, and it says
/// where it is in both files: the old file's line 2 and the new file's line 2.
#[test]
fn one_changed_line_is_one_hunk() {
    let hunks = hunks_of("alpha\nbravo\ncharlie\n", "alpha\nBRAVO\ncharlie\n");
    assert_eq!(hunks.len(), 1, "one changed line is one hunk");
    let hunk = &hunks[0];
    assert_eq!(hunk.a_start(), 1, "the hunk starts at the first line");
    assert_eq!(hunk.b_start(), 1, "and at the first line of the new file");
    assert_eq!(hunk.a_len, 3, "the hunk covers three old lines");
    assert_eq!(hunk.b_len, 3, "and three new lines");

    let kinds: Vec<LineKind> = hunk.lines.iter().map(|line| line.kind).collect();
    assert_eq!(
        kinds,
        vec![
            LineKind::Context,
            LineKind::Removed,
            LineKind::Added,
            LineKind::Context
        ],
        "the hunk is the context, the old line, the new line and the context"
    );
    assert_eq!(hunk.lines[1].text, "bravo");
    assert_eq!(hunk.lines[2].text, "BRAVO");
}

/// The unified output is **GNU `diff -u`'s output**, byte for byte.
///
/// The three fixtures were produced by the real `diff` on this machine and
/// each one names the command in its header. This is the test that says the
/// implementation is GNU's and not "like GNU's".
#[test]
fn the_unified_output_matches_gnu_diff() {
    for name in ["simple", "two_hunks", "no_final_newline"] {
        let (a, b) = fixture_pair(name);
        let hunks = hunks_of(&a, &b);
        let produced = unified("a.txt", "b.txt", &hunks, 3);
        let expected = expected_output(name);
        assert_eq!(
            produced, expected,
            "the unified output of the fixture {name} is not GNU's"
        );
    }
}

/// A file **above the limit** is refused, and the refusal carries its size.
///
/// The limit is `sftp.diff_text_max_kb` and the size is the offending
/// file's — a refusal that does not say how big the file was sends the
/// reader to the setting instead of to the file.
#[test]
fn a_file_above_the_limit_is_refused_with_its_size() {
    let settings = DiffSettings { max_text_bytes: 16 };
    let small = b"one line\n";
    let big = vec![b'x'; 17];

    let outcome = diff_bytes(small, &big, &settings);
    match outcome {
        DiffOutcome::TooLarge { side, size, limit } => {
            assert_eq!(side, DiffSide::Right, "the second file is the big one");
            assert_eq!(size, 17, "the refusal carries the size");
            assert_eq!(limit, 16, "and the limit it is above");
        }
        other => panic!("the big file was not refused: {other:?}"),
    }

    let note = too_large_note(17, 16);
    assert!(
        note.contains("17") && note.contains("16"),
        "the sentence carries both numbers: {note}"
    );
}

/// A **binary** file is not diffed as text.
///
/// A `NUL` byte in the first block makes a file binary — GNU's own rule — and
/// the answer is the sentence GNU prints, not a diff of the "lines" a byte
/// stream happens to have.
#[test]
fn a_binary_file_is_not_diffed_as_text() {
    let settings = DiffSettings {
        max_text_bytes: 1024,
    };
    let binary = b"PK\x03\x04\x00\x00binary";
    let text = b"PK\x03\x04 plain text";

    assert!(is_binary(binary), "the NUL byte makes it binary");
    assert!(!is_binary(text), "text without a NUL byte is not binary");

    let outcome = diff_bytes(binary, text, &settings);
    assert_eq!(outcome, DiffOutcome::Binary, "the pair is binary");
    assert_eq!(
        binary_note("a.bin", "b.bin"),
        "Binary files a.bin and b.bin differ",
        "the sentence is GNU's"
    );
}

/// The bound is read **from the schema**, and not held here as well.
///
/// The key is `sftp.diff_text_max_kb` and its **first product reader** is
/// this module.
#[test]
fn the_bound_is_read_from_the_schema() {
    let settings = Settings::default();
    let from_schema = DiffSettings::from_settings(&settings);
    assert_eq!(
        from_schema.max_text_bytes,
        1024 * 1024,
        "the schema's own default of `sftp.diff_text_max_kb` is 1024 KiB"
    );

    let mut changed = Settings::default();
    changed
        .set("sftp.diff_text_max_kb", "64")
        .expect("the key is in the schema");
    assert_eq!(
        DiffSettings::from_settings(&changed).max_text_bytes,
        64 * 1024,
        "the key is read, not the default that happens to be there"
    );
}

/// A file **without a final newline** says so, and the two are not equal.
///
/// "b\n" and "b" are different lines as far as GNU `diff` is concerned: the
/// files differ in their last byte, and a diff that called them equal would
/// claim that two files with different bytes are the same.
#[test]
fn a_file_without_a_final_newline_says_so() {
    let hunks = hunks_of("first\nsecond\nthird", "first\nsecond\nthird\nfourth");
    assert_eq!(hunks.len(), 1, "the pair differs");

    let marker = hunks[0]
        .lines
        .iter()
        .find(|line| line.no_newline)
        .expect("a line without a newline is marked");
    assert_eq!(marker.text, "third", "the old file's last line is the one");

    let output = unified("a.txt", "b.txt", &hunks, 3);
    assert!(
        output.contains("\\ No newline at end of file"),
        "the marker is GNU's: {output}"
    );
    assert_eq!(
        output.matches("\\ No newline at end of file").count(),
        2,
        "the marker is under the old line that has no newline and under the \
         new file's last line, which has none either: {output}"
    );
}

/// Two changes that share their context are **one** hunk.
///
/// This is GNU's rule: two changes with at most `2 × context` equal lines
/// between them are printed together, because their contexts would touch.
#[test]
fn two_changes_close_together_are_one_hunk() {
    let mut a = String::new();
    for index in 1..=20 {
        a.push_str(&format!("line {index}\n"));
    }

    // Six equal lines between the changes (4..9): at most `2 × 3`.
    let mut near = a.clone();
    near = near.replace("line 3\n", "line 3 changed\n");
    near = near.replace("line 10\n", "line 10 changed\n");

    let near_hunks = hunks_of(&a, &near);
    assert_eq!(near_hunks.len(), 1, "the two changes share their context");

    // A third change, eight equal lines further on: its context no longer
    // touches the second change's.
    let mut far = near.clone();
    far = far.replace("line 18\n", "line 18 changed\n");
    let far_hunks = hunks_of(&a, &far);
    assert_eq!(far_hunks.len(), 2, "the third change is a hunk of its own");
    assert_eq!(
        far_hunks[0].a_start(),
        1,
        "the first hunk starts at the top"
    );
    assert_eq!(
        far_hunks[1].a_start(),
        15,
        "the second hunk starts three lines before its change"
    );
}

/// The context is **shown**, and it can be shown less of.
///
/// Dropping the context lines makes the
/// comparison with GNU fail.
#[test]
fn the_context_is_shown_and_can_be_shortened() {
    let (a, b) = fixture_pair("two_hunks");
    let hunks = hunks_of(&a, &b);
    let with_context = unified("a.txt", "b.txt", &hunks, 3);
    assert!(
        with_context.contains(" line 1\n"),
        "the first hunk carries its context: {with_context}"
    );

    let without = unified("a.txt", "b.txt", &hunks, 0);
    assert!(
        !without.contains(" line 1\n"),
        "without the context the hunk holds only its changes: {without}"
    );
    assert!(
        without.contains("-line 3"),
        "the change itself is still there: {without}"
    );
    assert_ne!(
        without, with_context,
        "the context is the difference between the two"
    );
}

/// Bytes that are **not UTF-8** are not diffed as text either.
///
/// A file of Latin-1 text is not a text file for this program, and a diff of
/// its "lines" would be a diff of bytes that happen to be separated by a
/// newline.
#[test]
fn bytes_that_are_not_utf8_are_not_diffed_as_text() {
    let settings = DiffSettings {
        max_text_bytes: 1024,
    };
    let latin1 = b"caf\xe9\n";
    let outcome = diff_bytes(latin1, b"cafe\n", &settings);
    assert_eq!(outcome, DiffOutcome::Binary, "the pair is not text");
}

/// Every hunk **reconstructs** both files.
///
/// This is the claim that the diff is not merely plausible but **right**: the
/// old side of a hunk is the old file's lines and the new side is the new
/// file's lines, and the two agree with the files themselves. A diff that
/// lost a line or moved one would fail here.
///
/// The cases include an **ambiguous** one — the same line twice on each
/// side, where several minimal diffs exist and the implementation picks one
/// of them. The diff is minimal either way, and it is **correct** either way.
#[test]
fn every_hunk_reconstructs_both_files() {
    let cases = [
        ("alpha\nbravo\ncharlie\n", "alpha\nBRAVO\ncharlie\n"),
        ("", "one\ntwo\n"),
        ("one\ntwo\n", ""),
        ("a\nb\nc\nd\ne\nf\ng\n", "a\nb\nc\nd\nX\ne\nf\ng\n"),
        (
            "line 3\nline 3\nline 0\nline 3\nline 4\nline 4\nline 1\n",
            "line 3\nline 3\nline 0\nother 4\nother 1\nline 4\nline 1\n",
        ),
        ("first\nsecond\nthird", "first\nsecond\nthird\nfourth"),
    ];

    for (a, b) in cases {
        let hunks = hunks_of(a, b);
        for hunk in &hunks {
            let old_side: Vec<&str> = hunk
                .lines
                .iter()
                .filter(|line| line.kind != LineKind::Added)
                .map(|line| line.text.as_str())
                .collect();
            let new_side: Vec<&str> = hunk
                .lines
                .iter()
                .filter(|line| line.kind != LineKind::Removed)
                .map(|line| line.text.as_str())
                .collect();
            let old_expected: Vec<&str> = a.lines().skip(hunk.a_before).take(hunk.a_len).collect();
            let new_expected: Vec<&str> = b.lines().skip(hunk.b_before).take(hunk.b_len).collect();
            assert_eq!(
                old_side, old_expected,
                "the old side of a hunk is the old file's lines"
            );
            assert_eq!(
                new_side, new_expected,
                "the new side of a hunk is the new file's lines"
            );
        }
    }
}

/// The size of the two files in the defect report.
///
/// Two **dissimilar** files of 138 KB **aborted the process** before the walk
/// was bounded: the walk kept a copy of its whole vector for every step of
/// the search, so the memory it asked for grew as `d × (N + M)` and the
/// allocation failed. The size is a **named constant** so the test says what
/// it is and does not carry a number that only means something today.
const DISSIMILAR_BYTES: usize = 138 * 1024;

/// Two texts of about [`DISSIMILAR_BYTES`] bytes whose lines are **all**
/// different — the shape of the pair that aborted the process.
fn dissimilar_pair() -> (String, String) {
    let mut a = String::new();
    let mut b = String::new();
    let mut index = 0usize;
    while a.len() < DISSIMILAR_BYTES {
        a.push_str(&format!("old line {index:06}\n"));
        b.push_str(&format!("new line {index:06}\n"));
        index += 1;
    }
    (a, b)
}

/// Two dissimilar files at the bound **do not abort the process**.
///
/// This is the claim the defect was about: the walk is now bounded in its
/// distance **and** in its memory, so the pair is **refused with a sentence**
/// instead of the process dying with a failed allocation. A diff is a tool a
/// person runs on two files they are not sure about, and the tool that dies
/// on them is the tool nobody trusts.
#[test]
fn two_dissimilar_files_at_the_bound_do_not_abort_the_process() {
    let (a, b) = dissimilar_pair();
    assert!(
        a.len() >= DISSIMILAR_BYTES,
        "the pair is the size the defect report names: {} bytes",
        a.len()
    );

    let settings = DiffSettings {
        max_text_bytes: (DISSIMILAR_BYTES as u64) * 4,
    };
    let outcome = diff_bytes(a.as_bytes(), b.as_bytes(), &settings);
    match outcome {
        DiffOutcome::TooDifferent { cap } => {
            assert_eq!(
                cap, MAX_EDIT_DISTANCE,
                "the refusal names the bound the walk gave up at"
            );
        }
        DiffOutcome::Text(hunks) => panic!(
            "the pair was diffed instead of refused: {} hunks",
            hunks.len()
        ),
        other => panic!("the pair was not refused: {other:?}"),
    }
}

/// A pair whose edit distance is **above the bound** is refused, and the
/// refusal carries the **number**.
///
/// "The two files are too different to compare" and "the process died" are
/// different facts, and only the first one can be acted on — so the sentence
/// says which bound it gave up at.
#[test]
fn a_pair_whose_edit_distance_exceeds_the_bound_is_refused_with_a_sentence() {
    // Six hundred replaced lines on each side are 1200 **edits** — a
    // replacement costs two, one removal and one addition — and that is
    // above the 1000 the walk allows.
    let mut a = String::new();
    let mut b = String::new();
    for index in 0..600 {
        a.push_str(&format!("old {index}\n"));
        b.push_str(&format!("new {index}\n"));
    }

    let settings = DiffSettings {
        max_text_bytes: 1024 * 1024,
    };
    let outcome = diff_bytes(a.as_bytes(), b.as_bytes(), &settings);
    match outcome {
        DiffOutcome::TooDifferent { cap } => {
            assert_eq!(cap, MAX_EDIT_DISTANCE, "the refusal carries the bound");
        }
        other => panic!("the pair was not refused: {other:?}"),
    }

    let note = too_different_note(MAX_EDIT_DISTANCE);
    assert!(
        note.contains("too different"),
        "the sentence says what happened: {note}"
    );
    assert!(
        note.contains(&MAX_EDIT_DISTANCE.to_string()),
        "and it carries the number: {note}"
    );
}

/// A small pair is still diffed **exactly**.
///
/// The bound is a bound and not a change of behaviour: a pair inside it is
/// diffed as before, and the GNU comparison stays green.
#[test]
fn a_small_pair_is_still_diffed_exactly() {
    let hunks = hunks_of("alpha\nbravo\ncharlie\n", "alpha\nBRAVO\ncharlie\n");
    assert_eq!(hunks.len(), 1, "one changed line is one hunk");
    assert_eq!(hunks[0].lines[1].text, "bravo", "the old line is there");
    assert_eq!(hunks[0].lines[2].text, "BRAVO", "and the new one");

    let output = unified("a.txt", "b.txt", &hunks, 3);
    assert_eq!(
        output, "--- a.txt\n+++ b.txt\n@@ -1,3 +1,3 @@\n alpha\n-bravo\n+BRAVO\n charlie\n",
        "the output is GNU's, byte for byte"
    );
}

/// The walk is a **minimal** diff.
///
/// The number of changes the walk produces is compared against a brute-force
/// computation of the edit distance (the longest common subsequence, found
/// by the dynamic program) over a few hundred random pairs. A walk that
/// found a *shorter* edit script than the shortest one would be wrong, and a
/// walk that found a *longer* one would be a worse diff than it could be.
///
/// The random pairs are generated by a small linear congruential generator,
/// so the test is the same on every run and on every machine.
#[test]
fn the_walk_is_a_minimal_diff() {
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };

    // The shapes that are not random: an empty file, a single line, a file
    // of one line repeated, and two files whose lines are all the same.
    for (a, b) in [
        ("", ""),
        ("", "one\n"),
        ("one\n", ""),
        ("same\nsame\nsame\n", "same\nsame\n"),
        ("same\nsame\n", "same\nsame\nsame\n"),
        ("a\nb\na\nb\n", "a\nb\nb\na\n"),
    ] {
        let hunks = hunks_of(a, b);
        let changes: usize = hunks.iter().flat_map(|hunk| hunk.changes()).count();
        assert_eq!(
            changes,
            edit_distance(a, b),
            "the diff of {a:?} and {b:?} is not minimal"
        );
    }

    for round in 0..1000 {
        let a_len = next() % 40;
        let b_len = next() % 40;
        let mut a = String::new();
        let mut b = String::new();
        for _index in 0..a_len {
            // A small alphabet, so the two files share lines and the walk
            // has to make real choices.
            a.push_str(&format!("line {}\n", next() % 6));
        }
        for index in 0..b_len {
            let _ = index;
            b.push_str(&format!("line {}\n", next() % 6));
        }

        let hunks = hunks_of(&a, &b);
        let changes: usize = hunks.iter().flat_map(|hunk| hunk.changes()).count();
        let expected = edit_distance(&a, &b);
        assert_eq!(
            changes, expected,
            "the diff of round {round} is not minimal: {changes} changes against \
             the shortest {expected}"
        );
    }
}

/// The edit distance of two texts, computed the slow and obvious way.
///
/// The longest common subsequence of the two files' lines, found by the
/// dynamic program, and the distance `n + m − 2 × lcs` — Myers' own
/// definition of the edit distance.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<&str> = a.lines().collect();
    let b: Vec<&str> = b.lines().collect();
    let mut table = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            table[i][j] = if a[i - 1] == b[j - 1] {
                table[i - 1][j - 1] + 1
            } else {
                table[i - 1][j].max(table[i][j - 1])
            };
        }
    }
    let common = table[a.len()][b.len()];
    a.len() + b.len() - 2 * common
}

/// The refusal quotes the bound **in the unit it means**.
///
/// The bound is on the **edit distance** — a deletion costs one and an
/// insertion costs one, so a **replaced** line costs **two** — and the
/// sentence used to say "the limit is 1000 changed lines", which told a
/// reader that the tolerance was twice what it is for a replacement and
/// half of what it is for a file that was rewritten from scratch.
///
/// The table has the three shapes that say different things:
///
/// * **pure insertions** — the distance is the number of changed lines, so
///   the two units agree;
/// * **pure replacements** — the distance is **twice** the number of
///   changed lines, and the sentence must still quote the distance;
/// * **an odd difference in length** — the two D-path searches meet one
///   edit lower, so the walk gave up at **999** and the sentence must not
///   say 1000.
///
/// The expected sentences are **written out**, because a test that only
/// says "the sentence mentions a limit" cannot catch a unit that is twice
/// wrong.
#[test]
fn the_refusal_quotes_the_bound_in_the_unit_it_means() {
    struct Case {
        name: &'static str,
        a: String,
        b: String,
        /// The number of **changed lines** — the unit the sentence must
        /// *not* quote.
        changed_lines: usize,
        /// The bound the walk actually applied.
        expected_cap: usize,
        expected_note: &'static str,
    }

    /// A file of `count` lines, each of them `prefix {index}`.
    fn lines(prefix: &str, count: usize) -> String {
        let mut text = String::new();
        for index in 0..count {
            text.push_str(&format!("{prefix} {index}\n"));
        }
        text
    }

    let cases = vec![
        Case {
            name: "pure insertions — the distance is the number of changed lines",
            a: lines("old", 1),
            b: lines("new", 1003),
            changed_lines: 1004,
            expected_cap: 1000,
            expected_note: "the two files are too different to compare (the limit is 1000 edit steps; a replaced line counts as two)",
        },
        Case {
            name: "pure replacements — the distance is twice the number of changed lines",
            a: lines("old", 501),
            b: lines("new", 501),
            changed_lines: 501,
            expected_cap: 1000,
            expected_note: "the two files are too different to compare (the limit is 1000 edit steps; a replaced line counts as two)",
        },
        Case {
            name: "an odd difference in length — the walk gives up one edit lower",
            a: lines("old", 501),
            b: lines("new", 502),
            changed_lines: 501,
            expected_cap: 999,
            expected_note: "the two files are too different to compare (the limit is 999 edit steps; a replaced line counts as two)",
        },
    ];

    for case in cases {
        let refusal = diff_lines(&case.a, &case.b).expect_err(&format!(
            "{}: the pair was diffed instead of refused",
            case.name
        ));
        assert_eq!(
            refusal.cap, case.expected_cap,
            "{}: the refusal names the bound the walk gave up at",
            case.name
        );
        assert_eq!(
            too_different_note(refusal.cap),
            case.expected_note,
            "{}: the sentence is the one that was written down",
            case.name
        );
        assert!(
            !too_different_note(refusal.cap).contains(&case.changed_lines.to_string()),
            "{}: the sentence quotes the number of changed lines ({}) and not \
             the distance — the two are different units",
            case.name,
            case.changed_lines
        );
    }
}

/// The walk's bound is the **distance** it can reach, and not the constant.
///
/// The two D-path searches meet at a forward depth of `d` and a reverse
/// depth of `d - 1` when the two sides differ in length by an odd number,
/// so the walk gives up at **999** there and at **1000** otherwise. The
/// refusal carries the number the walk **applied**, so a pair of an odd
/// difference in length is not told that the limit was 1000.
#[test]
fn the_bound_the_walk_applies_is_the_one_the_refusal_names() {
    // Even difference in length: 501 replaced lines are 1002 edits.
    let even = diff_lines(&lines_of("old", 501), &lines_of("new", 501));
    // Odd difference in length: the walk reaches one edit less.
    let odd = diff_lines(&lines_of("old", 501), &lines_of("new", 502));

    let even_cap = even.expect_err("the pair is above the bound").cap;
    let odd_cap = odd.expect_err("the pair is above the bound").cap;

    assert_eq!(
        even_cap, MAX_EDIT_DISTANCE,
        "an even difference in length reaches the whole bound"
    );
    assert_eq!(
        odd_cap,
        MAX_EDIT_DISTANCE - 1,
        "an odd difference in length reaches one edit less"
    );
}

/// A file of `count` lines, each of them `prefix {index}`.
fn lines_of(prefix: &str, count: usize) -> String {
    let mut text = String::new();
    for index in 0..count {
        text.push_str(&format!("{prefix} {index}\n"));
    }
    text
}

/// Every call site of the diff in the tree **handles** the refusal.
///
/// The refusal is a new variant of the answer (`DiffOutcome::TooDifferent`)
/// and a new error of `diff_lines` (`TooDifferent`). A call site that
/// discards the new error — a `let _ =` binding of the diff's result — is a
/// defect: the walk would give up and the caller would never hear about it,
/// which is the whole failure the bound was added for.
///
/// The rule is checked on the **code** and not on a hand-written list of
/// call sites, because a list is a list that rots.
#[test]
fn every_call_site_of_the_diff_handles_the_refusal() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root is there");

    let mut sources = Vec::new();
    collect_sources(&root, &mut sources);
    assert!(
        !sources.is_empty(),
        "the scan found no sources at all, so it would pass without looking"
    );

    let mut call_sites = 0usize;
    for path in sources {
        let text = std::fs::read_to_string(&path).expect("the source is readable");
        let calls_diff = CALLS.iter().any(|call| text.contains(&call_call(call)));
        if !calls_diff {
            continue;
        }
        call_sites += 1;
        let name = path.display().to_string();
        assert!(
            text.contains("TooDifferent"),
            "{name}: the diff is called here and the refusal is never named — a \
             caller that cannot see it cannot handle it"
        );
        for call in CALLS {
            // The needle is built at run time, so that this file's own text
            // does not hold the pattern it looks for.
            let discarded = format!("let _ = {call}(");
            assert!(
                !text.contains(&discarded),
                "{name}: the result of `{call}` is discarded — the walk can give \
                 up and this caller would never hear about it"
            );
        }
    }
    assert!(
        call_sites > 0,
        "no call site of the diff was found, so the rule was not checked"
    );
}

/// The two doors of the diff — the texts and the files.
const CALLS: [&str; 2] = ["diff_lines", "diff_bytes"];

/// The text of a call of `name`.
fn call_call(name: &str) -> String {
    format!("{name}(")
}

/// Every `.rs` file under `dir`, recursively.
fn collect_sources(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if matches!(
                name.as_ref(),
                "target" | ".git" | ".tasks" | "docs" | "fuzz"
            ) {
                continue;
            }
            collect_sources(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}
