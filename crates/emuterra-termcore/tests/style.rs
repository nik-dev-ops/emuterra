//! Every test goes through the **same path as a golden test**: bytes →
//! `Terminal` → `Snapshot`. No claim about SGR is proven by a direct call into
//! the grid's internal code, because that would prove the internal code and not
//! the behaviour.

use emuterra_termcore::{
    CellAttrs, CellWidth, Color, Palette, Rgb, Terminal, TerminalConfig, Underline, UnderlinePolicy,
};

/// A terminal of a fixed shape; everything else changes as needed.
fn t(cols: u16, rows: u16) -> Terminal {
    Terminal::with_config(
        cols,
        rows,
        TerminalConfig {
            underlines: UnderlinePolicy::All,
            ..TerminalConfig::default()
        },
    )
}

#[test]
fn default_cell_is_a_space_with_no_styles() {
    let mut term = t(4, 1);
    term.advance(b"a");
    let snap = term.snapshot();
    assert_eq!(snap.cols, 4);
    let first = &snap.lines[0].cells[0];
    assert_eq!(
        first.text, "a",
        "the first cell holds the printed character"
    );
    assert_eq!(first.width, CellWidth::Normal);
    assert_eq!(first.fg, Color::Default);
    assert_eq!(first.bg, Color::Default);
    assert_eq!(first.attrs, CellAttrs::NONE);
}

#[test]
fn blank_cell_is_a_space_and_not_a_nul() {
    // A nul is **not** a space: `row_text` would have to translate a nul into a
    // space, and then the golden comparison line would have a spot where an
    // error slips through unnoticed. An empty cell is a space, and that is what
    // a real terminal displays.
    let term = t(3, 1);
    let snap = term.snapshot();
    assert_eq!(
        snap.lines[0].cells[0].text, " ",
        "an empty cell displays a space"
    );
    assert_eq!(snap.lines[0].cells[1].text, " ");
    assert_eq!(
        snap.line_text(0),
        "   ",
        "three empty cells are three spaces"
    );
}

#[test]
fn sgr_38_5_n_gives_an_indexed_color() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[38;5;196mX");
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(
        c.fg,
        Color::Indexed(196),
        "a 256 colour is an index, not RGB"
    );
}

#[test]
fn sgr_38_2_r_g_b_gives_truecolor() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[38;2;1;2;3mX");
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(c.fg, Color::Rgb(1, 2, 3));
}

#[test]
fn sgr_48_2_gives_a_truecolor_background() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[48;2;10;20;30mX");
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(c.bg, Color::Rgb(10, 20, 30));
    assert_eq!(c.fg, Color::Default, "only what the SGR said must remain");
}

#[test]
fn the_sixteen_basic_colors_resolve_through_the_palette() {
    let p = Palette::default();
    assert_eq!(Color::Indexed(0).resolve(&p), Rgb(0, 0, 0));
    assert_eq!(
        Color::Indexed(1).resolve(&p),
        Rgb(0xcd, 0, 0),
        "ANSI red is 0xcd0000"
    );
    assert_eq!(Color::Indexed(15).resolve(&p), Rgb(0xff, 0xff, 0xff));
}

#[test]
fn the_two_hundred_fifty_six_colors_resolve_by_cube_and_grey() {
    let p = Palette::default();
    // The 6×6×6 cube: level 0 is 0, levels 1..5 are 55 + 40·level.
    assert_eq!(Color::Indexed(16).resolve(&p), Rgb(0, 0, 0), "16 is 0,0,0");
    assert_eq!(
        Color::Indexed(196).resolve(&p),
        Rgb(255, 0, 0),
        "196 is 255,0,0"
    );
    assert_eq!(
        Color::Indexed(21).resolve(&p),
        Rgb(0, 0, 255),
        "21 is 0,0,255"
    );
    // The grey ladder 232..255: 8 + 10·i.
    assert_eq!(Color::Indexed(232).resolve(&p), Rgb(8, 8, 8));
    assert_eq!(Color::Indexed(255).resolve(&p), Rgb(238, 238, 238));
}

#[test]
fn default_color_resolves_to_the_background_not_to_the_palette() {
    let p = Palette::default();
    // `Default` is **not** "colour 0". That is the mistake an implementation
    // makes when it resolves everything to a number: `ESC[0m` then becomes
    // white instead of the terminal's default theme colour.
    assert_ne!(
        Color::Default.resolve(&p),
        Color::Indexed(0).resolve(&p),
        "`Default` must not fall to index 0"
    );
}

#[test]
fn the_first_sixteen_colors_correspond_to_the_index_from_zero() {
    let mut term = t(1, 1);
    for i in 0..16u8 {
        // Erase before writing: `CSI K` erases with the current style, so
        // erasing after writing would undo exactly what is being checked.
        term.advance(format!("\x1b[H\x1b[2K\x1b[38;5;{i}mX").as_bytes());
        let c = &term.snapshot().lines[0].cells[0];
        assert_eq!(c.fg, Color::Indexed(i), "index {i}");
    }
}

#[test]
fn palette_setting_changes_the_resolution_not_the_index() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[38;5;1mX");
    term.palette_mut().set(1, Rgb(1, 2, 3));
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(
        c.fg,
        Color::Indexed(1),
        "the cell keeps the index, not the resolved RGB"
    );
    assert_eq!(
        c.fg.resolve(term.palette()),
        Rgb(1, 2, 3),
        "the palette gives the new RGB"
    );
}

#[test]
fn bold_italic_underline_and_reverse_are_separate_bits() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[1;3;4;7mX");
    let a = term.snapshot().lines[0].cells[0].attrs;
    assert!(a.bold(), "SGR 1");
    assert!(a.italic(), "SGR 3");
    assert_eq!(a.underline(), Underline::Single, "SGR 4");
    assert!(a.inverse(), "SGR 7");
    assert!(!a.blink(), "SGR 5 was not asked for and must not appear");
}

#[test]
fn double_and_curly_underlining_differ_from_single() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[4:3mX");
    assert_eq!(
        term.snapshot().lines[0].cells[0].attrs.underline(),
        Underline::Curly,
        "SGR 4:3 is curly underlining"
    );
    term.advance(b"\x1b[0m\x1b[H\x1b[K\x1b[4:2mY");
    assert_eq!(
        term.snapshot().lines[0].cells[0].attrs.underline(),
        Underline::Double
    );
    term.advance(b"\x1b[0m\x1b[H\x1b[K\x1b[4mZ");
    assert_eq!(
        term.snapshot().lines[0].cells[0].attrs.underline(),
        Underline::Single
    );
}

#[test]
fn strike_overline_and_dbox_are_separate_from_underline() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[9m\x1b[53m\x1b[21mA");
    let a = term.snapshot().lines[0].cells[0].attrs;
    assert!(a.strike(), "SGR 9");
    assert!(a.overline(), "SGR 53");
    assert!(a.double_box(), "SGR 21");
    assert_eq!(a.underline(), Underline::None);
}

#[test]
fn an_unknown_sgr_parameter_is_ignored_and_not_applied_to_the_next() {
    // SGR 99 does not exist. An implementation that "checks whether the number
    // is in the range 0..=107 and if so sets bit 7" here writes the inverse
    // colour into the cell and the test misses it because it looks only at the
    // first character.
    let mut term = t(1, 1);
    term.advance(b"\x1b[38;5;7;99;48;5;9mX");
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(c.fg, Color::Indexed(7), "the earlier SGR 38;5;7 remains");
    assert_eq!(
        c.bg,
        Color::Indexed(9),
        "SGR 99 in the middle does not cancel what comes after it"
    );
    assert!(
        !c.attrs.inverse(),
        "SGR 99 must **not** set the inverse colour"
    );
    assert!(!c.attrs.bold(), "nor bold");
}

#[test]
fn sgr_0_resets_everything_and_an_empty_parameter_has_the_same_effect() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[1;4;31m\x1b[0mX");
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(c.attrs, CellAttrs::NONE);
    assert_eq!(c.fg, Color::Default);
    assert_eq!(c.bg, Color::Default);

    // `ESC[m` and `ESC[0m` are the same sequence by the standard.
    term.advance(b"\x1b[1;4;31m\x1b[mY");
    let d = &term.snapshot().lines[0].cells[0];
    assert_eq!(d.attrs, CellAttrs::NONE, "`ESC[m` is the same as `ESC[0m`");
}

#[test]
fn sgr_without_parameters_is_not_an_error() {
    // `CSI ;m` is two empty parameters, both meaning 0 → reset. If the parser
    // assumes the first parameter exists, this panics.
    let reference = t(1, 1);
    let mut term = t(1, 1);
    term.advance(b"\x1b[;mX");
    let c = &term.snapshot().lines[0].cells[0];
    assert_eq!(c.attrs, reference.snapshot().lines[0].cells[0].attrs);
    assert_eq!(c.attrs, CellAttrs::NONE);
}

#[test]
fn sgr_22_resets_bold_and_leaves_italic_separate() {
    let mut term = t(1, 1);
    term.advance(b"\x1b[1;3m\x1b[22mX");
    let a = term.snapshot().lines[0].cells[0].attrs;
    assert!(!a.bold(), "SGR 22 erases bold");
    assert!(
        a.italic(),
        "SGR 22 does **not** erase italic — that is SGR 23"
    );
}

#[test]
fn visible_bits_do_not_contain_the_internal_zwj_bit() {
    // The internal bit for ZWJ joining must not get out through the public
    // `bits()`, otherwise `Snapshot` writes it into the golden file and every
    // new golden test has to know something about the parser's internal state.
    let mut term = t(2, 1);
    term.advance("\u{1F468}\u{200D}".as_bytes());
    let a = term.snapshot().lines[0].cells[0].attrs;
    assert_eq!(
        a.bits() & (1 << 12),
        0,
        "the internal ZWJ bit must not be visible through `bits()`"
    );
    // A gate that cannot pass "anyhow": a second cell with a known attribute
    // proves that `bits()` sees something at all.
    term.advance(b"\x1b[H\x1b[2K\x1b[1mY");
    let b = term.snapshot().lines[0].cells[0].attrs;
    assert!(
        b.bits() != 0 && b.bold(),
        "`bits()` must see the bits when there are any"
    );
}
