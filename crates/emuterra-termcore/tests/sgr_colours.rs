//! Setting one colour leaves the other two alone.
//!
//! The defect this file exists for: `set_fg` shifted the style's tuple, so
//! `SGR 39` (default foreground) moved the old foreground into the
//! **background**, and every `ESC[3xm … ESC[39m` left a coloured block on the
//! next character. htop sends that pair hundreds of times per screen. The
//! expected answers are xterm's (`ctlseqs`: SGR 39 / 49 reset one colour).

use emuterra_termcore::{Color, Terminal};

fn cells(bytes: &[u8]) -> Vec<(Color, Color)> {
    let mut t = Terminal::new(8, 1);
    t.advance(bytes);
    t.snapshot().lines[0]
        .cells
        .iter()
        .take(3)
        .map(|c| (c.fg, c.bg))
        .collect()
}

#[test]
fn default_foreground_does_not_touch_the_background() {
    let c = cells(b"\x1b[36mA\x1b[39mB");
    assert_eq!(c[0], (Color::Indexed(6), Color::Default));
    assert_eq!(
        c[1],
        (Color::Default, Color::Default),
        "SGR 39 coloured the background"
    );
}

#[test]
fn a_foreground_keeps_the_background_it_was_given() {
    let c = cells(b"\x1b[44m\x1b[31mA\x1b[39mB\x1b[49mC");
    assert_eq!(c[0], (Color::Indexed(1), Color::Indexed(4)));
    assert_eq!(c[1], (Color::Default, Color::Indexed(4)));
    assert_eq!(c[2], (Color::Default, Color::Default));
}

#[test]
fn a_background_keeps_the_foreground_it_was_given() {
    let c = cells(b"\x1b[32m\x1b[45mA\x1b[49mB");
    assert_eq!(c[0], (Color::Indexed(2), Color::Indexed(5)));
    assert_eq!(c[1], (Color::Indexed(2), Color::Default));
}

#[test]
fn sgr_two_is_dim_and_sgr_twenty_two_clears_dim_and_bold() {
    let mut terminal = Terminal::new(8, 1);
    terminal.advance(b"\x1b[1;2mA\x1b[22mB\x1b[0mC");
    let cells = &terminal.snapshot().lines[0].cells;
    assert!(cells[0].attrs.bold());
    assert!(cells[0].attrs.dim());
    assert!(!cells[1].attrs.bold());
    assert!(!cells[1].attrs.dim());
    assert!(!cells[2].attrs.bold());
    assert!(!cells[2].attrs.dim());
}

#[test]
fn bel_produces_one_event_per_two_hundred_milliseconds() {
    let mut terminal = emuterra_termcore::Terminal::new(8, 2);
    let start = std::time::Instant::now();
    terminal.advance(b"\x07\x07");
    assert!(terminal.take_bell_event(start));
    assert!(!terminal.take_bell_event(start + std::time::Duration::from_millis(199)));
    terminal.advance(b"\x07");
    assert!(terminal.take_bell_event(start + std::time::Duration::from_millis(200)));
}
