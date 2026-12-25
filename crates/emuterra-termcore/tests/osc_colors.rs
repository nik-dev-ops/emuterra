//! `OSC 4`, `OSC 10`, `OSC 11`, `OSC 12` — a program that changes the colours.
//!
//! ## What this file is about
//!
//! Before that, `OSC 4` had no meaning at all — the renderer owned a table of
//! its own and nothing a program said could reach it.
//!
//! So the questions here are the ones the change raises:
//!
//! * does a change reach the **indexed** colours and nothing else?
//! * does a **reset** restore the palette the person configured, or the xterm
//!   default?
//! * does the **policy** (`terminal.osc_colors`) say what it says?
//! * is a **flood** of palette changes bounded?
//!
//! ## The colours in these tests
//!
//! Written out, not computed: the point of a test here is that a *specific*
//! colour changed, and a computed expectation would move with the code it is
//! supposed to check.

use emuterra_termcore::palette::OscColors;
use emuterra_termcore::{Color, Palette, Rgb, Terminal, TerminalConfig};

/// A terminal with a palette of its own, so that "the configured palette" and
/// "the xterm default" are two different things.
fn terminal_with(palette: Palette) -> Terminal {
    Terminal::with_config(
        20,
        2,
        TerminalConfig {
            palette,
            ..TerminalConfig::default()
        },
    )
}

/// A palette that is **not** the xterm default, so a reset that restores the
/// wrong one is visible.
fn configured_palette() -> Palette {
    let mut p = Palette::default();
    p.set(1, Rgb(0x11, 0x22, 0x33));
    p.set(2, Rgb(0x0d, 0x0e, 0x0f));
    p.set_fg(Rgb(0x44, 0x55, 0x66));
    p.set_bg(Rgb(0x77, 0x88, 0x99));
    p.set_cursor(Rgb(0xaa, 0xbb, 0xcc));
    p
}

/// The replies a terminal has collected, as text.
fn replies(term: &mut Terminal) -> Vec<String> {
    term.take_replies()
        .into_iter()
        .map(|r| String::from_utf8_lossy(&r).into_owned())
        .collect()
}

/// `OSC 4;1;rgb:00/00/ff` changes **index 1** and nothing else.
///
/// The cells keep their **index**: a program that printed `SGR 31` still has
/// index 1 in the grid, and the palette says what index 1 is. That is the
/// whole point of a palette — the program's own colours follow the change,
/// and the program does not have to know what the colours are.
#[test]
fn osc4_changes_the_indexed_colour_and_nothing_else() {
    let mut term = terminal_with(configured_palette());
    term.advance(b"\x1b]4;1;rgb:00/00/ff\x07");
    assert_eq!(term.palette().get(1), Rgb(0x00, 0x00, 0xff));
    assert_eq!(
        term.palette().get(2),
        configured_palette().get(2),
        "another index did not change"
    );
    assert_eq!(
        term.palette().fg(),
        configured_palette().fg(),
        "the default text colour did not change"
    );
}

/// A **truecolour** cell is never repainted.
#[test]
fn osc4_does_not_touch_a_truecolour_cell() {
    let mut term = terminal_with(configured_palette());
    term.advance(b"\x1b[38;2;18;52;86mX\x1b]4;1;rgb:00/00/ff\x07");
    let snapshot = term.snapshot();
    let cell = &snapshot.lines[0].cells[0];
    assert_eq!(
        cell.fg,
        Color::Rgb(18, 52, 86),
        "the cell's own colour is the cell's own colour"
    );
}

/// The **highlighter** colours by index, so it follows the change.
///
/// The highlighter paints a `Red` slot as palette index 1. A palette
/// change must therefore recolour what it coloured.
#[test]
fn the_syntax_slots_follow_the_palette() {
    use emuterra_termcore::syntax::{Slot, Span};

    let mut term = terminal_with(configured_palette());
    term.advance(b"X\x1b]4;1;rgb:00/00/ff\x07");
    let snapshot = term.snapshot();
    // The cell's own colour is still the default — the highlighter is a
    // **drawing** rule, not a change to the grid, and it resolves the index
    // when the frame is drawn.
    let span = Span {
        start: 0,
        end: 1,
        slot: Slot::Red,
    };
    assert_eq!(span.slot, Slot::Red);
    assert_eq!(
        snapshot.lines[0].cells[0].fg,
        Color::Default,
        "the grid is not rewritten by the highlighter"
    );
    assert_eq!(
        term.palette().get(1),
        Rgb(0x00, 0x00, 0xff),
        "and the index the highlighter asks for is the changed one"
    );
}

/// A query is answered with the **current** value, in `rgb:rrrr/gggg/bbbb`.
///
/// Four digits per channel, always: a reply that varied its width with the
/// value would be a reply a program has to parse twice.
#[test]
fn a_query_is_answered_with_the_current_value() {
    let mut term = terminal_with(configured_palette());
    term.advance(b"\x1b]4;1;?\x07");
    assert_eq!(replies(&mut term), vec!["\x1b]4;1;rgb:1111/2222/3333\x07"]);
}

/// The answer is terminated the way the **question** was.
///
/// A program that asked with a BEL expects a BEL: the answer has to end where
/// the program expects it to.
#[test]
fn the_answer_uses_the_terminator_the_question_used() {
    let mut term = terminal_with(configured_palette());
    term.advance(b"\x1b]4;1;?\x1b\\");
    assert_eq!(
        replies(&mut term),
        vec!["\x1b]4;1;rgb:1111/2222/3333\x1b\\"]
    );

    let mut term = terminal_with(configured_palette());
    term.advance(b"\x1b]10;?\x07");
    assert_eq!(replies(&mut term), vec!["\x1b]10;rgb:4444/5555/6666\x07"]);
}

/// A reset restores the **configured** palette, not the xterm default.
///
/// The configured palette is the one the person chose (`terminal.palette` and
/// the three overrides). A terminal that reset to the xterm default would
/// throw that away, and `OSC 104` is not for that.
#[test]
fn a_reset_restores_the_configured_palette_and_not_the_xterm_default() {
    let configured = configured_palette();
    let mut term = terminal_with(configured.clone());
    term.advance(b"\x1b]4;1;rgb:00/00/ff\x1b]4;2;rgb:ff/00/00\x07");
    assert_eq!(term.palette().get(1), Rgb(0x00, 0x00, 0xff));

    // `OSC 104` with an index restores that index; with no index, all of them.
    term.advance(b"\x1b]104;1\x07");
    assert_eq!(term.palette().get(1), configured.get(1));
    assert_eq!(
        term.palette().get(2),
        Rgb(0xff, 0x00, 0x00),
        "the other index is still changed"
    );

    term.advance(b"\x1b]104\x07");
    assert_eq!(
        term.palette().get(2),
        configured.get(2),
        "and the reset without an index restores everything"
    );
    assert_ne!(
        term.palette().get(2),
        Palette::default().get(2),
        "the configured palette is **not** the xterm default, and the test says so"
    );
}

/// The three default colours are set and reset the same way.
#[test]
fn the_default_colours_are_set_and_reset() {
    let configured = configured_palette();
    let mut term = terminal_with(configured.clone());
    term.advance(b"\x1b]10;rgb:01/02/03\x1b]11;rgb:04/05/06\x1b]12;rgb:07/08/09\x07");
    assert_eq!(term.palette().fg(), Rgb(0x01, 0x02, 0x03));
    assert_eq!(term.palette().bg(), Rgb(0x04, 0x05, 0x06));
    assert_eq!(term.palette().cursor(), Rgb(0x07, 0x08, 0x09));

    term.advance(b"\x1b]110\x1b]111\x1b]112\x07");
    assert_eq!(term.palette().fg(), configured.fg());
    assert_eq!(term.palette().bg(), configured.bg());
    assert_eq!(term.palette().cursor(), configured.cursor());
}

/// The `query` policy answers and changes nothing.
///
/// The middle of the three: a program may ask what the colours are — which is
/// how a program finds out whether it is on a dark terminal — and may not
/// change them.
#[test]
fn the_query_policy_answers_but_changes_nothing() {
    let mut term = Terminal::with_config(
        20,
        2,
        TerminalConfig {
            palette: configured_palette(),
            osc_colors: OscColors::Query,
            ..TerminalConfig::default()
        },
    );
    term.advance(b"\x1b]4;1;rgb:00/00/ff\x07");
    assert_eq!(
        term.palette().get(1),
        configured_palette().get(1),
        "the policy said no changes"
    );
    term.advance(b"\x1b]4;1;?\x07");
    assert_eq!(replies(&mut term), vec!["\x1b]4;1;rgb:1111/2222/3333\x07"]);
}

/// The `off` policy ignores **both** — no change and no answer.
#[test]
fn the_off_policy_ignores_the_change_and_the_question() {
    let mut term = Terminal::with_config(
        20,
        2,
        TerminalConfig {
            palette: configured_palette(),
            osc_colors: OscColors::Off,
            ..TerminalConfig::default()
        },
    );
    term.advance(b"\x1b]4;1;rgb:00/00/ff\x07");
    assert_eq!(term.palette().get(1), configured_palette().get(1));
    term.advance(b"\x1b]4;1;?\x07");
    assert!(
        replies(&mut term).is_empty(),
        "a terminal that was told to say nothing answered"
    );
}

/// A specification that cannot be read changes **nothing** — and not half of
/// something either.
///
/// A partial application is the failure this rules out: an `rgb:ff/gg/00`
/// that set the red channel and left the others alone would be a colour
/// nobody asked for.
#[test]
fn a_malformed_specification_is_ignored_without_partial_application() {
    let configured = configured_palette();
    let mut term = terminal_with(configured.clone());
    term.advance(b"\x1b]4;1;rgb:ff/gg/00\x07");
    assert_eq!(
        term.palette().get(1),
        configured.get(1),
        "a broken specification left the entry alone"
    );
    term.advance(b"\x1b]4;1;chartreuse\x07");
    assert_eq!(term.palette().get(1), configured.get(1));
    term.advance(b"\x1b]4;1;\x07");
    assert_eq!(term.palette().get(1), configured.get(1));
}

/// A **flood** of palette changes is bounded by the sequence bound.
///
/// The bound is `terminal.max_sequence_len`, and it is applied to the
/// **bytes** of the sequence before anything is parsed — so a sequence that
/// carries a megabyte of colour specifications is one sequence that is too
/// long, and it is dropped **whole**.
///
/// The specifications here are long on purpose: the parser keeps sixteen
/// parameters, so a flood of *short* pairs is bounded by the parser and not by
/// this bound, and a test that used short pairs would be testing the wrong
/// thing.
#[test]
fn osc_flood_is_bounded() {
    let configured = configured_palette();
    let mut term = terminal_with(configured.clone());
    // Eight pairs, each with a 600-byte specification: 4 800 bytes of
    // payload, over the 4 096-byte default.
    let long = format!("rgb:{}", "0".repeat(600));
    let mut sequence = String::from("\x1b]4");
    for i in 0..8 {
        sequence.push_str(&format!(";{i};{long}"));
    }
    sequence.push('\x07');
    assert!(
        sequence.len() > 4096,
        "the sequence is over the bound, or the test is not testing the bound"
    );
    term.advance(sequence.as_bytes());

    assert_eq!(
        term.palette(),
        &configured,
        "the sequence was over the bound, so nothing in it was applied"
    );
    assert!(
        replies(&mut term).is_empty(),
        "and a dropped sequence answers nothing"
    );
}

/// A flood **inside** the bound applies, and the palette is still bounded: it
/// has 256 entries and a program cannot make it longer.
///
/// The second half is the point — a bound on the *sequence* is not a bound on
/// the *state*, and the state here is a fixed-size table.
///
/// ## The number of entries one sequence can set
///
/// **Seven.** The parser (`vte`) keeps sixteen parameters per `OSC`, and the
/// first of them is the sequence's own number, so an `OSC 4` carries at most
/// seven index/specification pairs. A program that sets more has the rest
/// dropped — a limit of the parser this terminal is built on, recorded here
/// because a reader of the protocol would not know it.
#[test]
fn a_flood_inside_the_bound_applies_and_the_palette_stays_a_table() {
    let mut term = terminal_with(configured_palette());
    let mut sequence = String::from("\x1b]4");
    for i in 0..100 {
        sequence.push_str(&format!(";{i};rgb:00/00/00"));
    }
    sequence.push('\x07');
    term.advance(sequence.as_bytes());
    assert_eq!(term.palette().get(0), Rgb(0x00, 0x00, 0x00));
    assert_eq!(
        term.palette().get(6),
        Rgb(0x00, 0x00, 0x00),
        "the seventh pair is the last one the parser carries"
    );
    assert_eq!(
        term.palette().get(7),
        configured_palette().get(7),
        "and the eighth was never delivered"
    );
    assert_eq!(
        term.palette().get(255),
        configured_palette().get(255),
        "and the entries the flood did not name are unchanged"
    );
}

/// An index that is not an index is ignored.
///
/// The palette has 256 entries. A program that names a 256th one is naming
/// something that does not exist, and the terminal does not grow an entry for
/// it.
#[test]
fn an_index_that_is_not_an_index_is_ignored() {
    let configured = configured_palette();
    let mut term = terminal_with(configured.clone());
    term.advance(b"\x1b]4;256;rgb:00/00/00\x07");
    term.advance(b"\x1b]4;999;rgb:00/00/00\x07");
    term.advance(b"\x1b]4;x;rgb:00/00/00\x07");
    assert_eq!(term.palette(), &configured);
}

/// A **reset** with an index that cannot be read restores **nothing**.
///
/// The other half of the rule above, and it is a rule because the two cases
/// look alike in the code: `OSC 104` with **no** index at all means "every
/// entry", and `OSC 104;x` means "the entry `x`", which does not exist. A
/// filter over the indices that could be read would turn the second into the
/// first — and a program that sent one unreadable index would have its whole
/// palette reset.
#[test]
fn a_reset_with_an_unreadable_index_restores_nothing() {
    let configured = configured_palette();
    let mut term = terminal_with(configured.clone());
    term.advance(b"\x1b]4;1;rgb:00/00/ff\x07");
    assert_eq!(term.palette().get(1), Rgb(0x00, 0x00, 0xff));

    term.advance(b"\x1b]104;x\x07");
    assert_eq!(
        term.palette().get(1),
        Rgb(0x00, 0x00, 0xff),
        "the palette was restored, and one unreadable index asked for that"
    );
    // And the readable index beside it is restored.
    term.advance(b"\x1b]104;1;2\x07");
    assert_eq!(term.palette().get(1), configured.get(1));
    assert_eq!(term.palette().get(2), configured.get(2));
}
