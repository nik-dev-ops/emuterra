//! The **window queries** — a program asking the terminal how big it is.
//!
//! ## Why this matters
//!
//! A full-screen program draws a layout for the size it believes the terminal
//! has. `htop` asks (`CSI 18 t` and `CSI 14 t`), and a terminal that does not
//! answer makes the program fall back to its environment — so the layout is
//! drawn for a screen that is not this one, and the result is a TUI that does
//! not fit.
//!
//! The answers go back through the **same** channel as every other reply
//! (`Terminal::take_replies`), so the window writes them to the program
//! without knowing what they are.
//!
//! ## What is answered, and what is not
//!
//! | Query | Question | Answer |
//! |-------|----------|--------|
//! | `CSI 18 t` | the window's size **in characters** | `CSI 8 ; rows ; cols t` |
//! | `CSI 14 t` | the text area's size **in pixels** | `CSI 4 ; height ; width t` |
//!
//! `CSI 14 t` is answered **only** when the cell's size in pixels is known.
//! A made-up cell size would produce a made-up answer, and a program that
//! draws its gauges for the wrong number of pixels is worse off than a
//! program that is told nothing.

use emuterra_termcore::Terminal;

/// The replies the terminal owes the program, as text.
fn replies(t: &mut Terminal) -> Vec<String> {
    t.take_replies()
        .into_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect()
}

/// The answer to the window's size **in characters** carries the grid's size.
///
/// The grid is 120×40, so the answer is `CSI 8 ; 40 ; 120 t` — the rows
/// first, then the columns, which is the order xterm uses.
#[test]
fn the_answer_to_the_window_size_query_carries_the_grid_size() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[18t");
    assert_eq!(
        replies(&mut t),
        vec!["\x1b[8;40;120t".to_string()],
        "the answer to `CSI 18 t` did not carry the grid's 40 rows and 120 columns"
    );
}

/// The answer follows the grid when the grid is a different size.
///
/// A terminal that answered with a constant would be a terminal that lies to
/// every program but one.
#[test]
fn the_answer_follows_the_size_of_the_grid() {
    let mut t = Terminal::new(80, 24);
    t.advance(b"\x1b[18t");
    assert_eq!(replies(&mut t), vec!["\x1b[8;24;80t".to_string()]);
}

/// The text area's size **in pixels** is answered when the cell's size is
/// known.
///
/// 120 columns of 10 pixels and 40 rows of 20 pixels are 1200×800 pixels.
#[test]
fn the_text_area_size_is_answered_in_pixels_when_the_cell_size_is_known() {
    let mut t = Terminal::new(120, 40);
    t.set_cell_pixels(10, 20);
    t.advance(b"\x1b[14t");
    assert_eq!(
        replies(&mut t),
        vec!["\x1b[4;800;1200t".to_string()],
        "the answer to `CSI 14 t` did not carry the text area's size in pixels"
    );
}

/// And it is **not** answered when the cell's size is not known.
///
/// The engine has no face and cannot measure one, so the honest answer is
/// no answer: a program that asked for the pixel size falls back to the
/// character size, which it can ask for.
#[test]
fn the_text_area_size_is_not_answered_when_the_cell_size_is_unknown() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[14t");
    assert!(
        replies(&mut t).is_empty(),
        "the terminal answered a question it cannot answer: {:?}",
        replies(&mut t)
    );
}

/// A query this terminal does not implement is **ignored**.
///
/// "Unknown is ignored". The window manipulation sequences that *change*
/// something (xterm's title stack, `CSI 1 ; … t` and `CSI 2 ; … t`) are not
/// implemented, and a program that waits for an answer that never comes is a
/// program that waits for ever.
#[test]
fn a_query_the_terminal_does_not_implement_is_ignored() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[19t");
    t.advance(b"\x1b[22;0;0t");
    assert!(
        replies(&mut t).is_empty(),
        "the terminal answered a query it does not implement: {:?}",
        replies(&mut t)
    );
}

/// The **cursor position** query still works, and the size query did not
/// take its place.
///
/// `CSI 6 n` is the one every program asks, and it is the answer the `DSR`
/// block already had. A change that added the size query and broke this one
/// would be a change nobody notices until a program hangs.
#[test]
fn the_cursor_position_query_still_answers() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[5;7H\x1b[6n");
    assert_eq!(replies(&mut t), vec!["\x1b[5;7R".to_string()]);
}

/// The device status query is still answered too — the same block, the same
/// channel.
#[test]
fn the_device_status_query_still_answers() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[5n");
    assert_eq!(replies(&mut t), vec!["\x1b[0n".to_string()]);
}
