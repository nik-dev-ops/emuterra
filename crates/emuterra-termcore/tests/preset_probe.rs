//! The five presets against **what other clients was measured to do**.
//!
//! `fixtures/syntax/reference-probe.txt` is a 544-line probe; each of its word
//! lines reads `  w <T> w | x: <T> | <T uppercase> | a<T>b | <T>    end` — five
//! contexts for the token `T`.
//!
//! ## The pages of the capture
//!
//! The classifier's answer for such a row is the sentinel `-`.
//!
//! The committed tables are **one row per probe line** (544 rows), like the
//! `standard` table, and the separator rows were dropped when the tables were
//! written. The reader still drops them, and it **refuses** a blank row that
//! does not carry the `-` sentinel — so a table committed raw cannot smuggle a
//! colour claim past the comparison.
//!
//! ## What a comparison is
//!
//! This test runs our preset over the probe and compares the colour of the
//! **token's own cells** in every context. A cell's colour is a name
//! (`fg` for "not coloured"); a context's value is the **set** of names over
//! its non-blank cells. `mixed:` cells in the table are sets of several names
//! (the pixel classifier saw more than one colour in the span), and for those a
//! **non-empty proper subset** also passes: the classifier cannot say which of
//! the colours belongs to which character, and a token that is wholly one of
//! them is not a contradiction.
//!
//! Every remaining mismatch is in the preset's own **allow-list** with a
//! one-line reason, and the test fails in **both** directions: a new mismatch
//! fails it, and so does an allow-listed one that now passes (a stale excuse).

use std::collections::BTreeSet;
use std::path::Path;

use emuterra_termcore::syntax::presets::preset;
use emuterra_termcore::syntax::{Highlighter, Slot};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/syntax");

/// The probe: the same 544 lines for every preset.
const PROBE: &str = "reference-probe.txt";

/// One preset: its name, its measured table, and the mismatches that are
/// allowed in it.
struct Case {
    preset: &'static str,
    table: &'static str,
    /// `key` is `<token>@<context>`; the reason is one line.
    allowed: &'static [(&'static str, &'static str)],
}

/// The five presets, in the order the usual combo shows them.
const CASES: &[Case] = &[
    Case {
        preset: "standard",
        table: "reference-standard-observed.tsv",
        allowed: &[
            (
                "no ip address@value",
                "after `x: ` the expected colours are red `no` and plain `ip address`; this preset keeps the longer cyan phrase",
            ),
        ],
    },
    Case {
        preset: "unix-shell",
        table: "reference-unix-shell-observed.tsv",
        allowed: &[],
    },
    Case {
        preset: "cisco",
        table: "reference-cisco-observed.tsv",
        allowed: &[],
    },
    Case {
        preset: "perl",
        table: "reference-perl-observed.tsv",
        allowed: &[],
    },
    Case {
        preset: "sql",
        table: "reference-sql-observed.tsv",
        allowed: &[],
    },
];

fn name_of(slot: Slot) -> &'static str {
    match slot {
        Slot::Underline => "fg_U",
        Slot::Red => "red",
        Slot::Green => "green",
        Slot::Yellow => "yellow",
        Slot::Blue => "blue",
        Slot::Magenta => "magenta",
        Slot::Cyan => "cyan",
        Slot::Blinking => "blink",
    }
}

fn parse_set(value: &str) -> (BTreeSet<String>, bool) {
    let (body, mixed) = match value.strip_prefix("mixed:") {
        Some(rest) => (rest, true),
        None => (value, false),
    };
    let mut set = BTreeSet::new();
    let mut rest = body;
    'outer: while !rest.is_empty() {
        for tok in [
            "fg_U", "fg", "red", "green", "yellow", "blue", "magenta", "cyan",
        ] {
            if let Some(r) = rest.strip_prefix(tok) {
                set.insert(tok.to_string());
                rest = r;
                continue 'outer;
            }
        }
        panic!("unknown colour in {value:?}");
    }
    (set, mixed)
}

/// The colour names of the non-blank cells in `[from, to)` of an ASCII line.
fn colours(h: &Highlighter, line: &str, from: usize, to: usize) -> BTreeSet<String> {
    let spans = h.spans_for_text(line);
    let mut set = BTreeSet::new();
    for (i, b) in line.bytes().enumerate().take(to).skip(from) {
        if b == b' ' {
            continue;
        }
        let name = spans
            .iter()
            .find(|s| s.start <= i && i < s.end)
            .map_or("fg", |s| name_of(s.slot));
        set.insert(name.to_string());
    }
    set
}

/// The probe's lines, and the table's rows **without the capture's blank
/// separator rows**.
fn probe_and_rows(case: &Case) -> (Vec<String>, Vec<Vec<String>>) {
    let probe = std::fs::read_to_string(Path::new(FIXTURES).join(PROBE)).expect("probe");
    let observed =
        std::fs::read_to_string(Path::new(FIXTURES).join(case.table)).expect("observed table");
    let lines: Vec<String> = probe.lines().map(str::to_string).collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    for line in observed.lines() {
        let row: Vec<String> = line.split('\t').map(str::to_string).collect();
        // A blank row is a **page separator** of the capture, not a probe line:
        // the classifier had no character to look at, so its answer is `-`.
        if row[0].is_empty() {
            assert_eq!(
                row[1], "-",
                "a blank row of the capture carries no colour but the `-` sentinel"
            );
            continue;
        }
        rows.push(row);
    }
    assert_eq!(
        lines.len(),
        rows.len(),
        "one observed row per probe line for `{}`",
        case.preset
    );
    (lines, rows)
}

fn run(case: &Case) -> (usize, Vec<String>) {
    let (lines, rows) = probe_and_rows(case);

    let def = preset(case.preset).expect("the preset exists");
    let h = Highlighter::new(&def).expect("compiles");
    let mut compared = 0usize;
    let mut bad: Vec<String> = Vec::new();

    let mut check = |key: String, got: BTreeSet<String>, want: &str| {
        let (want_set, mixed) = parse_set(want);
        compared += 1;
        let pass = got == want_set || (mixed && !got.is_empty() && got.is_subset(&want_set));
        if !pass {
            bad.push(format!("{key}: ours {got:?} observed {want:?}"));
        }
    };

    for (line, row) in lines.iter().zip(&rows) {
        if row.len() == 2 {
            // A whole-row shape line: the colour of everything on it.
            let trimmed = line.trim_end();
            check(
                format!("{}@row", trimmed.trim()),
                colours(&h, line, 0, trimmed.len()),
                &row[1],
            );
            continue;
        }
        assert_eq!(row.len(), 6, "{line:?}");
        let parts: Vec<&str> = line.split(" | ").collect();
        assert_eq!(parts.len(), 5, "{line:?}");
        // Absolute start of each part.
        let mut at = Vec::new();
        let mut pos = 0usize;
        for p in &parts {
            at.push(pos);
            pos += p.len() + 3;
        }
        let token = parts[0]
            .strip_prefix("  w ")
            .unwrap()
            .strip_suffix(" w")
            .unwrap();
        let regions = [
            (at[0] + 4, at[0] + 4 + token.len()),
            (at[1] + 3, at[1] + 3 + token.len()),
            (at[2], at[2] + parts[2].len()),
            (at[3] + 1, at[3] + 1 + token.len()),
            (at[4], at[4] + token.len()),
        ];
        for (ctx, ((from, to), want)) in ["sentence", "value", "upper", "embedded", "column"]
            .iter()
            .zip(regions.iter().zip(&row[1..]))
        {
            check(
                format!("{token}@{ctx}"),
                colours(&h, line, *from, *to),
                want,
            );
        }
        assert_eq!(row[0], token, "the table's row order is the probe's");
    }
    (compared, bad)
}

/// The one assertion every preset's test makes: the mismatches that are left
/// are the ones the preset's allow-list names, and every name in the
/// allow-list is still a mismatch.
fn assert_only_allowed(case: &Case, compared: usize, bad: &[String]) {
    let allowed: BTreeSet<&str> = case.allowed.iter().map(|(k, _)| *k).collect();
    let keys: BTreeSet<String> = bad
        .iter()
        .map(|b| b.split(": ours").next().unwrap().to_string())
        .collect();
    let unexpected: Vec<&String> = bad
        .iter()
        .filter(|b| !allowed.contains(b.split(": ours").next().unwrap()))
        .collect();
    let stale: Vec<&&str> = allowed.iter().filter(|k| !keys.contains(**k)).collect();
    eprintln!(
        "{}: probe {compared} comparisons, {} mismatches, {} allow-listed",
        case.preset,
        bad.len(),
        case.allowed.len()
    );
    assert!(
        unexpected.is_empty(),
        "{}: {} unexpected mismatches (of {compared}):\n{}",
        case.preset,
        unexpected.len(),
        unexpected
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        stale.is_empty(),
        "{}: allow-listed but now passing: {stale:?}",
        case.preset
    );
}

#[test]
fn standard_reproduces_the_measured_probe_except_what_is_listed() {
    let case = &CASES[0];
    let (compared, bad) = run(case);
    assert_only_allowed(case, compared, &bad);
}

#[test]
fn unix_shell_reproduces_the_measured_probe_except_what_is_listed() {
    let case = &CASES[1];
    let (compared, bad) = run(case);
    assert_only_allowed(case, compared, &bad);
}

#[test]
fn cisco_reproduces_the_measured_probe_except_what_is_listed() {
    let case = &CASES[2];
    let (compared, bad) = run(case);
    assert_only_allowed(case, compared, &bad);
}

#[test]
fn perl_reproduces_the_measured_probe_except_what_is_listed() {
    let case = &CASES[3];
    let (compared, bad) = run(case);
    assert_only_allowed(case, compared, &bad);
}

#[test]
fn sql_reproduces_the_measured_probe_except_what_is_listed() {
    let case = &CASES[4];
    let (compared, bad) = run(case);
    assert_only_allowed(case, compared, &bad);
}
