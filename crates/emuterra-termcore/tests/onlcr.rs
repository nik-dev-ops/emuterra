//! `onlcr` — the pty's translation of a line feed, and why the terminal needs
//! it spelled out.
//!
//! ## The rule
//!
//! A program writes a line feed. The **pty** in between turns it into a
//! carriage return and a line feed (`ONLCR`), and the terminal receives that.
//! A line feed on its own moves the cursor **down** and leaves the column
//! where it was — so a text of several lines, written into the grid without the
//! translation, draws every line where the previous one ended.
//!
//! ## Why it is a **function** and not a habit at the call site
//!
//! Because the text a program prints reaches the grid through the pty, and
//! text that is put into the grid **directly** has to arrive the same way. Two
//! spellings of the same rule are two places for it to be wrong in.

use emuterra_termcore::onlcr;

#[test]
fn a_line_feed_becomes_a_carriage_return_and_a_line_feed() {
    assert_eq!(onlcr("a\nb"), "a\r\nb");
}

#[test]
fn a_text_that_already_has_carriage_returns_is_left_alone() {
    assert_eq!(
        onlcr("a\r\nb"),
        "a\r\nb",
        "the translation is of a **line feed**, and this text has been through it"
    );
}

#[test]
fn a_text_without_a_line_feed_is_unchanged() {
    assert_eq!(onlcr("one line"), "one line");
    assert_eq!(onlcr(""), "");
}

#[test]
fn a_carriage_return_alone_is_left_alone() {
    // A carriage return on its own is a cursor movement, not a line ending,
    // and the pty does not touch it either.
    assert_eq!(onlcr("a\rb"), "a\rb");
}

#[test]
fn a_line_feed_at_the_end_gets_its_carriage_return() {
    assert_eq!(onlcr("a\n"), "a\r\n");
}
