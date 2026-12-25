//! The cell budget.
//!
//! The number that stands in the table is not a claim that gets checked when
//! someone changes `Cell` — it stays true until it is changed. That is why there
//! is an executed test here that **reads the real `size_of`**: change a field in
//! `cell.rs` and the test fails, with the name of the field in the message.

use std::mem::size_of;

use emuterra_termcore::{Cell, Color};

#[test]
fn the_cell_fits_in_24_bytes() {
    let actual = size_of::<Cell>();
    assert!(
        actual <= 24,
        "`Cell` is {actual} B, and 24 B is the limit; the fields that moved \
         into `LineExtra` to keep this number exact: combining characters, the \
         underline colour (SGR 58) and the `OSC 8` hyperlink"
    );
}

#[test]
fn the_cell_is_not_an_empty_box() {
    // The lower bound: if someone replaces `Cell` with `()`, the size test would
    // still pass (0 ≤ 24) and the claim would be meaningless.
    assert!(
        size_of::<Cell>() >= 16,
        "`Cell` must carry a character and a style; 0 B means a field has vanished"
    );
}

#[test]
fn three_colors_take_one_register_each() {
    // `Color` is four bytes (discriminant + payload), so three colours in a cell
    // cost 12 B. If `Color` grows to 8 B (e.g. `Option<(u16,u16,u16)>`), `Cell`
    // immediately leaves the budget — that is why it is measured here and not in
    // a comment.
    assert_eq!(size_of::<Color>(), 4, "`Color` must stay four bytes");
}
