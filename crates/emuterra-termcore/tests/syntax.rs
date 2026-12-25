//! The syntax highlighter engine.
//!
//! ## Why this file is separate from `syntax.rs`'s own unit tests
//!
//! Everything asserted here is a **claim about a person reading a terminal**:
//! an error word is red, `ls --color`'s green is still green, `vim` is not
//! repainted, a wide glyph does not shift the columns a keyword starts in.
//! Those are statements about `Snapshot`, `Terminal` and the rows a real program
//! produced — a unit test inside `syntax.rs` can be handed a hand-written
//! string and would pass with a `Snapshot` that no grid ever produced.
//!
//! | Focus | Claim | Test |
//! |---|---|---|
//! | 1 | a program's own colours are never repainted by default | `a_program_s_own_colour_is_not_repainted` |
//! | 2 | the alternate screen is not highlighted by default | `the_alternate_screen_is_not_highlighted` |
//! | 3 | the grid is never modified | `highlight_changes_nothing_in_the_snapshot` |
//! | 4 | a 100 000-character row and 10 MB do not stall | `a_hundred_thousand_character_row_stays_inside_its_bound`, `ten_megabytes_of_log_text_stays_inside_its_bound` |
//! | 5 | the word rule, exactly | `the_word_rule_is_letters_underscore_and_dash_but_not_digits` |

use emuterra_termcore::syntax::{
    highlight, HighlightOptions, Highlighter, RowCache, Slot, Span, SyntaxDef,
};
use emuterra_termcore::{Color, Terminal};

/// The small definition: Red `error,failed,could not`, Green
/// `ok,success`. Plain mode, case-insensitive (the `SyntaxDef` default).
fn plain_def() -> SyntaxDef {
    let mut d = SyntaxDef::new("plain");
    d.add(Slot::Red, "error");
    d.add(Slot::Red, "failed");
    d.add(Slot::Red, "could not");
    d.add(Slot::Green, "ok");
    d.add(Slot::Green, "success");
    d
}

fn hl(def: &SyntaxDef) -> Highlighter {
    Highlighter::new(def).expect("the test definition compiles")
}

fn plain() -> Highlighter {
    hl(&plain_def())
}

/// Options with nothing switched on, so every rule is asked about on its own.
fn all_rules_off() -> HighlightOptions {
    HighlightOptions {
        on_alt_screen: false,
        overrides_colors: false,
        skip_first_line: false,
    }
}

/// A terminal of the given size with `bytes` fed to it, as a `Snapshot`.
fn snap(cols: u16, rows: u16, bytes: &[u8]) -> emuterra_termcore::Snapshot {
    let mut t = Terminal::new(cols, rows);
    t.advance(bytes);
    t.snapshot()
}

/// Every line below is one case that a "substring search" gets wrong in a
/// different direction. `errors` and `terrors` and `token` must find nothing;
/// `error2` must find the keyword, because `2` is not a word character and so
/// the word really is `error` there.
/// One row of the word rule's table: the text, why, the slot it must land in
/// (`None` = "must not match at all") and the columns the span must cover.
type WordCase = (
    &'static str,
    &'static str,
    Option<Slot>,
    Option<(usize, usize)>,
);

#[test]
fn the_word_rule_is_letters_underscore_and_dash_but_not_digits() {
    let h = plain();
    let cases: &[WordCase] = &[
        (
            "error",
            "a bare word matches",
            Some(Slot::Red),
            Some((0, 5)),
        ),
        ("errors", "the word is `errors`, not `error`", None, None),
        ("terrors", "`error` is inside a longer word", None, None),
        ("token", "`ok` is inside `token`", None, None),
        (
            "ok",
            "the word itself matches",
            Some(Slot::Green),
            Some((0, 2)),
        ),
        (
            "re-error",
            "`-` is a word character, so this is one word",
            None,
            None,
        ),
        ("error_code", "`_` is a word character", None, None),
        (
            "error2",
            "a digit is NOT a word character",
            Some(Slot::Red),
            Some((0, 5)),
        ),
        (
            "2error",
            "…on the left either",
            Some(Slot::Red),
            Some((1, 6)),
        ),
        (
            "error!",
            "punctuation ends a word",
            Some(Slot::Red),
            Some((0, 5)),
        ),
    ];
    for (text, why, want, cols) in cases {
        let got = h.spans_for_text(text);
        assert_eq!(
            got.first().map(|s| s.slot),
            *want,
            "{text:?} — {why}; got {got:?}"
        );
        match (want, cols) {
            (Some(_), Some(cols)) => {
                assert_eq!(got.len(), 1, "{text:?} matched more than once: {got:?}");
                assert_eq!(
                    (got[0].start, got[0].end),
                    *cols,
                    "{text:?} — the word is coloured, not part of it or the text after it"
                );
            }
            _ => assert!(got.is_empty(), "{text:?} — {why}; got {got:?}"),
        }
    }
}

/// **Documented consequence of the same rule**: a multi-digit suffix is a run of
/// digits, and every digit ends the word. `error2024` colours exactly `error`.
#[test]
fn a_digit_run_ends_the_word_and_only_the_word_is_coloured() {
    let h = plain();
    let spans = h.spans_for_text("error2024");
    assert_eq!(
        spans,
        vec![Span {
            start: 0,
            end: 5,
            slot: Slot::Red
        }],
        "the span is the word, not the number after it"
    );
}

/// Case-insensitivity is the **default**; `case_sensitive` switches it off.
#[test]
fn case_sensitivity_is_a_switch_and_the_default_is_off() {
    let mut d = plain_def();
    d.case_sensitive = true;
    let strict = hl(&d);
    assert!(
        strict.spans_for_text("ERROR").is_empty(),
        "a case-sensitive definition must not match a differently cased word"
    );
    assert_eq!(
        strict.spans_for_text("error").len(),
        1,
        "…but still its own"
    );

    assert_eq!(
        plain().spans_for_text("ERROR").len(),
        1,
        "and the default matches it"
    );
    assert_eq!(plain().spans_for_text("Error").len(), 1);
}

/// A multi-word entry matches with **single spaces** between its words — twice
/// over: the entry's own runs of whitespace collapse to one space, and the text
/// has to have exactly one space there.
#[test]
fn a_multi_word_entry_matches_with_single_spaces() {
    let h = plain();
    let red = |t: &str| h.spans_for_text(t);
    assert_eq!(red("could not connect").len(), 1, "one span for the phrase");
    assert_eq!(
        red("could not connect")[0].end,
        9,
        "`could not` is nine columns"
    );
    assert!(
        red("could  not connect").is_empty(),
        "two spaces are not one space"
    );
    assert!(
        red("couldnot connect").is_empty(),
        "and no space is not one space"
    );

    // The entry's own spacing collapses.
    let mut d = SyntaxDef::new("spaced");
    d.add(Slot::Yellow, "core   dump");
    assert_eq!(
        hl(&d).spans_for_text("core dump").len(),
        1,
        "the entry's runs of whitespace are one space"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The overlap rule
// ─────────────────────────────────────────────────────────────────────────────

/// **The rule, in one test**: earlier start wins, then the longer match, then
/// the lower slot index.
#[test]
fn overlapping_matches_resolve_by_start_then_length_then_slot() {
    // (a) Same start, different length → the longer one.
    let mut longer = SyntaxDef::new("longer");
    longer.add(Slot::Red, "error");
    longer.add(Slot::Yellow, "error code");
    let got = hl(&longer).spans_for_text("error code here");
    assert_eq!(
        got,
        vec![Span {
            start: 0,
            end: 10,
            slot: Slot::Yellow
        }],
        "same start, longer match, so `error code` beats `error`"
    );

    // (b) Same start, same length, two slots → the lower slot index.
    let mut twice = SyntaxDef::new("twice");
    twice.add(Slot::Green, "ok");
    twice.add(Slot::Red, "ok");
    assert_eq!(
        hl(&twice).spans_for_text("ok").first().map(|s| s.slot),
        Some(Slot::Red),
        "`Red` is index 1 and `Green` is index 2, so `Red` wins the tie"
    );

    // (c) Different starts, overlapping → the earlier start.
    let mut shifted = SyntaxDef::new("shifted");
    shifted.add(Slot::Red, "error");
    shifted.add(Slot::Green, "code error");
    assert_eq!(
        hl(&shifted).spans_for_text("error code error"),
        vec![
            Span {
                start: 0,
                end: 5,
                slot: Slot::Red
            },
            Span {
                start: 6,
                end: 16,
                slot: Slot::Green
            },
        ],
        "the later `error` at 11 overlaps the phrase and is dropped"
    );
}

/// The rule is about **overlap**, not about adjacency: two spans that only touch
/// are both kept. Dropping one would leave an uncoloured gap in a line that is
/// entirely made of matched words, and a gap is the one artefact a reader cannot
/// explain away.
#[test]
fn adjacent_matches_are_both_kept() {
    let mut d = SyntaxDef::new("adjacent");
    d.add(Slot::Red, "error");
    d.add(Slot::Green, "failed");
    let spans = hl(&d).spans_for_text("error failed");
    assert_eq!(
        spans,
        vec![
            Span {
                start: 0,
                end: 5,
                slot: Slot::Red
            },
            Span {
                start: 6,
                end: 12,
                slot: Slot::Green
            },
        ],
        "the second span starts exactly where the first ends"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Regex mode
// ─────────────────────────────────────────────────────────────────────────────

/// Regex mode is a **second definition**, not a switch on the first: an entry is
/// a pattern and the whole match is coloured.
#[test]
fn regex_mode_colours_the_whole_match() {
    let mut d = SyntaxDef::new("ipv4");
    d.regex = true;
    d.add(
        Slot::Magenta,
        r"\b(?:(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])\.){3}(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])\b",
    );
    let h = hl(&d);
    let spans = h.spans_for_text("from 192.0.2.82:22 refused");
    assert_eq!(
        spans,
        vec![Span {
            start: 5,
            end: 15,
            slot: Slot::Magenta
        }],
        "the whole address is one span, in cell columns"
    );
}

/// A **bad pattern is an error, not a panic**, and the error names the slot and
/// the entry — because the alternative (a definition that silently matches
/// nothing) is invisible.
#[test]
fn a_bad_regex_is_an_error_naming_the_slot_and_the_entry() {
    let mut d = SyntaxDef::new("broken");
    d.regex = true;
    d.add(Slot::Magenta, r"([0-9]+");
    let err = Highlighter::new(&d).expect_err("an unbalanced group is not a pattern");
    let text = err.to_string();
    assert!(text.contains("Magenta"), "the slot is named: {text}");
    assert!(text.contains("([0-9]+"), "the entry is quoted: {text}");

    // And it is a `std::error::Error`, so a caller can propagate it.
    let _: &dyn std::error::Error = &err;
}

/// An empty pattern in regex mode would match **everywhere**, including the
/// empty match at every position — so it is refused with the same error type
/// rather than silently colouring a whole row.
#[test]
fn an_empty_regex_entry_is_refused() {
    let mut d = SyntaxDef::new("empty");
    d.regex = true;
    d.add(Slot::Red, "");
    assert!(Highlighter::new(&d).is_err(), "an empty pattern is refused");
}

// ─────────────────────────────────────────────────────────────────────────────
// Columns, not bytes
// ─────────────────────────────────────────────────────────────────────────────

/// A wide glyph occupies **two columns**, so a keyword after it starts two
/// columns later — not six bytes later, and not two characters later.
#[test]
fn a_wide_glyph_occupies_two_columns_and_the_columns_are_what_is_returned() {
    let h = plain();
    let spans = h.spans_for_text("日本 error");
    assert_eq!(
        spans,
        vec![Span {
            start: 5,
            end: 10,
            slot: Slot::Red
        }],
        "`日本` is 6 bytes and 2 characters but **4 columns**, plus the space"
    );

    // …and the same answer through a real `Snapshot`, where the wide glyph is
    // two cells and its cells are followed by the rest of the row.
    let s = snap(10, 3, "日本 error\r\n".as_bytes());
    assert_eq!(s.lines[0].text().trim_end(), "日本 error", "5 characters…");
    assert_eq!(
        s.lines[0].cells.len(),
        10,
        "…and ten columns: two per wide glyph plus the space and `error`"
    );
    assert_eq!(
        s.lines[0].cells[0].width,
        emuterra_termcore::CellWidth::Wide
    );
    assert_eq!(
        s.lines[0].cells[1].width,
        emuterra_termcore::CellWidth::Continuation,
        "the second half of a wide glyph; its `text` is a space, which is how the \
         padding of `SnapshotLine::text` is built"
    );
    let mut cache = RowCache::new();
    let out = highlight(&s, false, &plain(), &all_rules_off(), &mut cache);
    assert_eq!(out[0], spans, "the same span from the real grid");
}

/// A combining mark has **width zero** and belongs to its base's cell, so it
/// must not shift the column of what follows it.
#[test]
fn a_combining_mark_does_not_advance_the_column() {
    let h = plain();
    // `e` + U+0301 (combining acute): one column, two chars, three bytes.
    let spans = h.spans_for_text("é error");
    assert_eq!(
        spans,
        vec![Span {
            start: 2,
            end: 7,
            slot: Slot::Red
        }],
        "the mark has width 0, so `error` starts at column 2"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// `highlight`'s rules
// ─────────────────────────────────────────────────────────────────────────────

/// `ls --color` chose green; the highlighter must not repaint it. The second
/// half is the switch: with `overrides_colors` the same cell *is* repainted,
/// which is what makes the first half a decision.
#[test]
fn a_programs_own_colour_is_not_repainted() {
    //            default fg      green (SGR 32)   default fg
    let s = snap(40, 3, "error \x1b[32merror\x1b[0m ok\r\n".as_bytes());
    assert_eq!(
        s.lines[0].cells[0].fg,
        Color::Default,
        "the first cell is the program's default foreground"
    );
    assert_eq!(
        s.lines[0].cells[6].fg,
        Color::Indexed(2),
        "the second one is the program's own green"
    );

    let h = plain();
    let mut cache = RowCache::new();
    let out = highlight(&s, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(
        out[0],
        vec![
            Span {
                start: 0,
                end: 5,
                slot: Slot::Red
            },
            Span {
                start: 12,
                end: 14,
                slot: Slot::Green
            },
        ],
        "the green `error` is dropped, the two default-coloured ones are kept"
    );

    // The switch, on the very same snapshot.
    let mut cache = RowCache::new();
    let forced = highlight(
        &s,
        false,
        &h,
        &HighlightOptions {
            overrides_colors: true,
            ..all_rules_off()
        },
        &mut cache,
    );
    assert_eq!(
        forced[0],
        vec![
            Span {
                start: 0,
                end: 5,
                slot: Slot::Red
            },
            Span {
                start: 6,
                end: 11,
                slot: Slot::Red
            },
            Span {
                start: 12,
                end: 14,
                slot: Slot::Green
            },
        ],
        "with `overrides_colors` the program's green is repainted too"
    );
}

/// A span that **crosses** a coloured cell is **split**, not dropped whole. A
/// word whose middle word is coloured still gets its uncoloured parts coloured,
/// which is the only behaviour that makes the sentence "a program's own colours
/// always win" true rather than "a coloured cell cancels the highlight".
#[test]
fn a_span_crossing_a_coloured_cell_is_split_not_dropped() {
    // A three-word phrase with its **middle** word in the program's own colour:
    // `could` default, `not` green, ` be` default.
    let mut d = SyntaxDef::new("phrase");
    d.add(Slot::Red, "could not be");
    let h = hl(&d);
    let s = snap(40, 3, "could \x1b[32mnot\x1b[0m be fine\r\n".as_bytes());
    assert_eq!(s.lines[0].text().trim_end(), "could not be fine");
    assert_eq!(s.lines[0].cells[6].fg, Color::Indexed(2));
    assert_eq!(
        s.lines[0].cells[10].fg,
        Color::Default,
        "`be` is the program's again"
    );

    let mut cache = RowCache::new();
    let out = highlight(&s, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(
        out[0],
        vec![
            Span {
                start: 0,
                end: 6,
                slot: Slot::Red
            },
            Span {
                start: 9,
                end: 12,
                slot: Slot::Red
            },
        ],
        "the phrase is 0..12 and `not` at 6..9 is the program's: two spans, not none"
    );

    // …and **not** dropped whole, which is the failure mode this test exists
    // for: a version that discarded any span touching a coloured cell would
    // return nothing here and would look defensible.
    let mut cache = RowCache::new();
    let whole = highlight(
        &s,
        false,
        &h,
        &HighlightOptions {
            overrides_colors: true,
            ..all_rules_off()
        },
        &mut cache,
    );
    assert_eq!(
        whole[0],
        vec![Span {
            start: 0,
            end: 12,
            slot: Slot::Red
        }],
        "with the switch the phrase is one span again"
    );
}

/// `vim`, `htop` and `less` draw the alternate screen and are not repainted —
/// the default. The switch is the other half of the test.
#[test]
fn the_alternate_screen_is_not_highlighted() {
    let s = snap(40, 3, "error error\r\n".as_bytes());
    let mut cache = RowCache::new();

    let off = highlight(&s, true, &plain(), &all_rules_off(), &mut cache);
    assert!(
        off.iter().all(|row| row.is_empty()),
        "vim is left alone: {off:?}"
    );

    let mut cache = RowCache::new();
    let on = highlight(
        &s,
        true,
        &plain(),
        &HighlightOptions {
            on_alt_screen: true,
            ..all_rules_off()
        },
        &mut cache,
    );
    assert_eq!(on[0].len(), 2, "…unless the switch says otherwise: {on:?}");
}

/// `skip_first_line` drops **row 0's** spans and nothing else.
#[test]
fn skip_first_line_drops_row_zero_and_nothing_else() {
    // Four rows so that the third `\r\n` has a row to land in and the text does
    // not scroll up: after a scroll, row 2 would be blank and the assertion
    // below would pass for the wrong reason.
    let s = snap(40, 4, "error\r\nerror\r\nerror\r\n".as_bytes());
    assert_eq!(s.lines[0].text().trim_end(), "error");
    assert_eq!(s.lines[2].text().trim_end(), "error");
    let mut cache = RowCache::new();
    let out = highlight(
        &s,
        false,
        &plain(),
        &HighlightOptions {
            skip_first_line: true,
            ..all_rules_off()
        },
        &mut cache,
    );
    assert!(out[0].is_empty(), "row 0: {:?}", out[0]);
    assert_eq!(out[1].len(), 1, "row 1: {:?}", out[1]);
    assert_eq!(out[2].len(), 1, "row 2: {:?}", out[2]);
    assert!(out[3].is_empty(), "row 3 is blank: {:?}", out[3]);
}

/// **Never across a wrapped line**: each row is matched **alone**, so a word
/// split by the wrap is not a word and neither half is coloured.
#[test]
fn a_word_split_by_a_wrap_is_matched_in_neither_row() {
    // Ten columns, twelve characters. Deferred wrap puts `p r e f i x ␠ e r r` on
    // row 0 and `o r` on row 1, so `error` is cut in half by the boundary.
    let mut t = Terminal::new(10, 3);
    t.advance(b"prefix error");
    let s = t.snapshot();
    assert!(s.lines[0].wrapped, "row 0 wraps");
    assert_eq!(s.lines[0].text().trim_end(), "prefix err");
    assert_eq!(s.lines[1].text().trim_end(), "or");

    let mut cache = RowCache::new();
    let out = highlight(&s, false, &plain(), &all_rules_off(), &mut cache);
    assert!(out[0].is_empty(), "row 0 holds no whole word: {:?}", out[0]);
    assert!(
        out[1].is_empty(),
        "`r` is not the word `error`; a span must not cross the wrap: {:?}",
        out[1]
    );
}

/// `highlight` takes `&Snapshot` and returns spans; it *cannot* write to the
/// grid, and this test is the proof that it did not manage it anyway — including
/// the case where `overrides_colors` is on, which is the one a future
/// implementation would be tempted to "apply" by editing cells.
#[test]
fn highlight_changes_nothing_in_the_snapshot() {
    let bytes = "error \x1b[32mok\x1b[0m 日本 failed\r\n\x1b[34minfo\x1b[0m\r\n";
    let s = snap(40, 3, bytes.as_bytes());
    let before = s.clone();

    let h = plain();
    let mut cache = RowCache::new();
    let _ = highlight(&s, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(s, before, "the default path changed the snapshot");

    let mut cache = RowCache::new();
    let _ = highlight(
        &s,
        false,
        &h,
        &HighlightOptions {
            overrides_colors: true,
            ..all_rules_off()
        },
        &mut cache,
    );
    assert_eq!(
        s, before,
        "**not even** with `overrides_colors`: the override is the renderer's, not the grid's"
    );
    // And the real grid behind it, not a copy.
    let mut t = Terminal::new(40, 3);
    t.advance(bytes.as_bytes());
    let grid_before = format!("{:?}", t.snapshot());
    let mut cache = RowCache::new();
    let out = highlight(&t.snapshot(), false, &h, &all_rules_off(), &mut cache);
    assert!(!out.is_empty());
    assert_eq!(format!("{:?}", t.snapshot()), grid_before);
}

// ─────────────────────────────────────────────────────────────────────────────
// The cache
// ─────────────────────────────────────────────────────────────────────────────

/// The cache is **damage invalidation**: a row whose text has not changed keeps
/// its spans and is not recomputed, a row whose text has changed is.
#[test]
fn an_unchanged_row_is_not_recomputed_and_a_changed_one_is() {
    let h = plain();
    let mut cache = RowCache::new();

    // Two rows with text and two blank ones: the cache counts rows it had
    // something to match, and a blank row is nothing to match.
    let first = snap(40, 4, "error ok\r\nfailed ok\r\n".as_bytes());
    let out = highlight(&first, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(cache.stats().computed, 2, "two rows with text, two without");
    assert_eq!(cache.stats().reused, 0);

    // The very same screen again: nothing is recomputed and the answer is the
    // same one.
    let out2 = highlight(&first, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(out, out2);
    assert_eq!(
        cache.stats().computed,
        2,
        "an unchanged frame recomputes nothing"
    );
    assert_eq!(cache.stats().reused, 2);

    // A prompt rewrites **row 1** and nothing else — `CSI 2;1 H` is row 2 in the
    // 1-based numbering the escape uses. Rewriting the last row instead would
    // make two rows change and the test would pass without the cache ever being
    // asked the question this is for.
    let mut t = Terminal::new(40, 4);
    t.advance(b"error ok\r\nfailed ok\r\n");
    t.advance(b"\x1b[2;1H\x1b[Kfailed! ok");
    let second = t.snapshot();
    let computed_before = cache.stats().computed;
    let reused_before = cache.stats().reused;
    let out3 = highlight(&second, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(
        cache.stats().computed,
        computed_before + 1,
        "one row changed, one row recomputed"
    );
    assert_eq!(cache.stats().reused, reused_before + 1, "row 0 was reused");
    assert_eq!(
        out3[1],
        vec![
            Span {
                start: 0,
                end: 6,
                slot: Slot::Red
            },
            Span {
                start: 8,
                end: 10,
                slot: Slot::Green
            },
        ],
        "`failed!` still contains the word `failed`; `!` is not part of it"
    );
}

/// The cached spans are the ones **before** the colour filter, so a program that
/// repaints the *same text* in a colour is answered correctly and not from a
/// cache of a different question.
#[test]
fn repainting_the_same_text_in_a_colour_is_not_answered_from_the_cache() {
    let h = plain();
    let mut cache = RowCache::new();

    let plain_row = snap(20, 2, "error\r\n".as_bytes());
    let out = highlight(&plain_row, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(out[0].len(), 1, "default foreground: highlighted");
    let computed = cache.stats().computed;

    // Same text, now the program's own green.
    let coloured = snap(20, 2, "\x1b[32merror\r\n".as_bytes());
    let out = highlight(&coloured, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(
        cache.stats().computed,
        computed,
        "the row's *text* did not change, so nothing was recomputed"
    );
    assert!(
        out[0].is_empty(),
        "…but the answer is still about the cells, and it changed: {out:?}"
    );
}

/// A cache that has outlived the screen it was built for must not grow without
/// bound and must not answer for a row that is no longer there.
#[test]
fn a_shrinking_screen_drops_the_rows_that_are_gone() {
    let h = plain();
    let mut cache = RowCache::new();
    let big = snap(20, 40, b"error\r\nerror\r\nerror\r\nerror\r\nerror\r\n");
    let _ = highlight(&big, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(cache.len(), 5, "only the five rows that have text");

    let small = snap(20, 2, b"error\r\nerror\r\n");
    let out = highlight(&small, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(cache.len(), 2, "a resize does not leave rows behind");
    assert_eq!(out.len(), 2, "one entry per row of the screen, always");
}

/// `clear` exists for the caller that reuses a cache across a **new pane**, and
/// it resets the counters too — a counter that survives the thing it counted is
/// a number nobody can read.
#[test]
fn clear_forgets_the_rows_and_the_counters() {
    let h = plain();
    let mut cache = RowCache::new();
    let s = snap(20, 3, b"error\r\nerror\r\n");
    let _ = highlight(&s, false, &h, &all_rules_off(), &mut cache);
    assert_eq!(cache.stats().computed, 2, "two rows have text");
    assert_eq!(cache.len(), 2);
    cache.clear();
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.stats(), Default::default());
}

/// One 100 000-character row, in `release`, must stay under
/// [`LONG_ROW_BOUND_MS`].
///
/// The bound and its measurement are both written down at the constant. The
/// bound is only asserted in an **optimized** build: `ci/test.sh` runs `cargo
/// test` in the `dev` profile, where every one of these crates is built with
/// `opt-level = 0`, and a debug number is not the product's number — holding a
/// release bound against it would mean deleting the assertion rather than raising
/// it. In a debug build the measurement is still printed.
#[test]
fn a_hundred_thousand_character_row_stays_inside_its_bound() {
    let h = plain();
    // A 100 000-character row: 11 000 repetitions of `error ok ` and then the
    // tail, which is what makes it "over" the figure in the name rather than a
    // number chosen to make the bound easy.
    let mut row: String = std::iter::repeat_n("error ok ", 11_100).collect();
    while row.chars().count() < 100_000 {
        row.push('x');
    }
    assert!(
        row.chars().count() >= 100_000,
        "{} chars",
        row.chars().count()
    );

    let started = std::time::Instant::now();
    let spans = h.spans_for_text(&row);
    let elapsed = started.elapsed();

    assert_eq!(
        spans.len(),
        22_200,
        "every `error` and every `ok` — two per repetition"
    );
    eprintln!("100 000-character row: {elapsed:?} (bound {LONG_ROW_BOUND_MS} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            elapsed.as_millis() < LONG_ROW_BOUND_MS,
            "{elapsed:?} over a {}-character row is over the {LONG_ROW_BOUND_MS} ms bound",
            row.chars().count()
        );
    }
}

/// Bound and its measurement are in [`TEN_MB_BOUND_MS`]'s doc — same rule, same
/// profile rule.
#[test]
fn ten_megabytes_of_log_text_stays_inside_its_bound() {
    let h = plain();
    // 10 MB of mixed text: matched words, unmatched prose, and numbers.
    let mut log = String::with_capacity(11 * 1024 * 1024);
    while log.len() < 10 * 1024 * 1024 {
        log.push_str(
            "2026-10-19 14:10:40 host sshd[21104]: error: could not resolve 192.0.2.82\r\n\
             2026-10-19 14:10:41 host kernel: [12345.678] usb 1-3: new device, ok\r\n\
             2026-10-19 14:10:42 host cron[2201]: (root) CMD (/usr/local/bin/nightly-run)\r\n",
        );
    }

    let started = std::time::Instant::now();
    let total: usize = log
        .split_inclusive('\n')
        .map(|row| h.spans_for_text(row).len())
        .sum();
    let elapsed = started.elapsed();

    assert!(
        total > 100_000,
        "the corpus really does match: {total} spans"
    );
    eprintln!("10 MB of log text: {elapsed:?} (bound {TEN_MB_BOUND_MS} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            elapsed.as_millis() < TEN_MB_BOUND_MS,
            "{elapsed:?} over 10 MB is over the {TEN_MB_BOUND_MS} ms bound"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// The slot table
// ─────────────────────────────────────────────────────────────────────────────

/// The eight slots are **fixed and in order**, and `ALL` is the one
/// list of them: a preset written against a hand-written index order is a preset
/// whose colours land in the wrong slots.
#[test]
fn the_slots_are_the_specs_eight_in_order() {
    assert_eq!(Slot::ALL.len(), 8);
    assert_eq!(
        Slot::ALL.map(|s| s.name()),
        [
            "Underline",
            "Red",
            "Green",
            "Yellow",
            "Blue",
            "Magenta",
            "Cyan",
            "Blinking"
        ]
    );
    for (i, s) in Slot::ALL.iter().enumerate() {
        assert_eq!(s.index(), i);
        assert_eq!(Slot::from_index(i), Some(*s));
        assert_eq!(Slot::parse(s.name()), Some(*s), "round trip by name");
        assert_eq!(Slot::parse(&s.name().to_lowercase()), Some(*s));
    }
    assert_eq!(Slot::from_index(8), None);
    assert_eq!(Slot::parse("Chartreuse"), None);
}

// ─────────────────────────────────────────────────────────────────────────────
// The performance bounds — one table, next to the measurements
// ─────────────────────────────────────────────────────────────────────────────

/// Bound for [`a_hundred_thousand_character_row_stays_inside_its_bound`],
/// milliseconds, `release`.
///
/// `2.008 / 2.212 / 1.841 / 1.864 / 2.882 ms`. The bound is **3× the slowest of
/// the five**, `2.882 × 3 = 8.65`, rounded up to **9 ms**.
///
/// It is a `const` here rather than a row of `docs/budgets.md` because that
/// table's `rule` column admits only the gate's five rules (`criterion`, `rss`,
/// `fd`, `startup`, `binary`) and `-` for rows the gate does **not** check — the
/// format carries no test-time bound, so a row added for this would be a number
/// in a machine-readable contract that nothing reads, which is the exact defect
/// `docs/budgets.md` was written to end.
const LONG_ROW_BOUND_MS: u128 = 9;

/// Bound for [`ten_megabytes_of_log_text_stays_inside_its_bound`], milliseconds,
/// `release`. `122.9 / 78.4 / 66.5 / 77.7 / 167.2 ms`. **3× the slowest**,
/// `167.2 × 3 = 501.6`, rounded up to **502 ms**. Same rule and same reasoning
/// as [`LONG_ROW_BOUND_MS`].
///
/// The spread is the honest part of the measurement: 66 ms to 167 ms on one idle
/// machine, so a bound set from the *mean* would have been one scheduling hiccup
/// from a red run.
const TEN_MB_BOUND_MS: u128 = 502;
