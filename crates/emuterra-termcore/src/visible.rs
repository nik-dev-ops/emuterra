//! **Text a person must be able to see before allowing it** (SEC-B-2).
//!
//! A confirmation panel that draws the agent's text raw can be deceived: a
//! carriage return is invisible on the row but acts as Enter in the shell,
//! ESC and bidi overrides are drawn as a missing glyph or not at all, and a
//! zero-width character can hide the difference between two commands. The
//! rule here is the panel's half of "the text shown is the text sent": the
//! panel shows **every** control as a visible mark, and the transport still
//! sends the original bytes (this function never changes what is sent).
//!
//! * `\r` → `␍` (U+240D)
//! * `\n` → `␊` (U+240A) followed by a real line break
//! * `\t` → `␉` (U+2409)
//! * ESC → `␛` (U+241B)
//! * every other C0/C1 control and DEL → `<U+XXXX>`
//! * bidi controls U+202A–U+202E and U+2066–U+2069 → `<U+XXXX>`
//! * zero-width U+200B–U+200F, U+2060 and U+FEFF → `<U+XXXX>`
//! * the Unicode line and paragraph separators U+2028/U+2029 → `<U+XXXX>`
//!
//! Ordinary text, including non-ASCII letters, is untouched.

/// Renders `text` **visibly**: every control character that a panel could
/// hide becomes a visible mark or a `<U+XXXX>` name, while ordinary text and
/// the real line breaks after a visible `␊` stay readable.
///
/// The function is **idempotent**: rendering text that is already rendered
/// adds no second marker to an already-marked line break, so a panel that
/// renders on both sides of an IPC hop still shows one `␊` per newline.
pub fn render_visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\r' => out.push('\u{240D}'),
            '\t' => out.push('\u{2409}'),
            '\u{1b}' => out.push('\u{241B}'),
            // `␊` (U+240A) followed by the real line break. Rendering already
            // rendered text keeps one marker per newline.
            '\n' => {
                if out.ends_with('\u{240A}') {
                    out.push('\n');
                } else {
                    out.push('\u{240A}');
                    out.push('\n');
                }
            }
            c if (c as u32) < 0x20 || c == '\u{7f}' || (0x80..=0x9f).contains(&(c as u32)) => {
                out.push_str(&format!("<U+{:04X}>", c as u32));
            }
            '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2060}'
            | '\u{FEFF}'
            | '\u{2028}'
            | '\u{2029}' => {
                out.push_str(&format!("<U+{:04X}>", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::render_visible;

    #[test]
    fn carriage_return_tab_and_escape_have_visible_marks() {
        assert_eq!(render_visible("a\rb"), "a\u{240D}b");
        assert_eq!(render_visible("a\tb"), "a\u{2409}b");
        assert_eq!(render_visible("a\x1bb"), "a\u{241B}b");
    }

    #[test]
    fn a_newline_is_marked_before_the_real_line_break() {
        assert_eq!(render_visible("a\nb"), "a\u{240A}\nb");
        assert_eq!(render_visible("a\r\nb"), "a\u{240D}\u{240A}\nb");
    }

    #[test]
    fn other_c0_and_c1_controls_are_named() {
        assert_eq!(render_visible("a\x07b"), "a<U+0007>b");
        assert_eq!(render_visible("a\u{009B}b"), "a<U+009B>b");
        assert_eq!(render_visible("a\x7fb"), "a<U+007F>b");
    }

    #[test]
    fn bidi_and_zero_width_characters_are_named() {
        for c in [
            '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
            '\u{2068}', '\u{2069}', '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}',
            '\u{2060}', '\u{FEFF}',
        ] {
            let rendered = render_visible(&format!("a{c}b"));
            assert_eq!(rendered, format!("a<U+{:04X}>b", c as u32), "char {c:?}");
        }
    }

    #[test]
    fn ordinary_text_is_untouched_and_rendering_is_idempotent() {
        assert_eq!(render_visible("echo ok"), "echo ok");
        assert_eq!(render_visible("датотека-日本語-é"), "датотека-日本語-é");
        let once = render_visible("a\r\nb\x1bc\u{202E}d");
        assert_eq!(render_visible(&once), once, "rendering twice adds nothing");
    }
}
