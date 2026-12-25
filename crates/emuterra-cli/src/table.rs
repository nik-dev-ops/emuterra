//! Table cells padded by **display width**, not by `char` count.
//!
//! `format!("{:<28}", name)` pads to 28 *chars*, so a name with an emoji (two
//! columns wide) or a combining mark pushed the rest of its row out of line.

use unicode_width::UnicodeWidthStr;

/// `text` padded on the right with spaces to `width` terminal columns.
///
/// A text that is already wider is returned as it is (never cut): a table
/// prefers a ragged row to a lost name.
pub fn pad(text: &str, width: usize) -> String {
    let shown = UnicodeWidthStr::width(text);
    let mut out = String::with_capacity(text.len() + width.saturating_sub(shown));
    out.push_str(text);
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(shown)));
    out
}

/// The display width of `text` in terminal columns.
pub fn width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}
