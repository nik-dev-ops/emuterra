//! Text that came from the **other side** (a server's prompt, a file name, a
//! banner, an error string) is never written to the user's terminal as it is:
//! an escape sequence in it could move the cursor to overwrite earlier lines,
//! retitle the window, write the clipboard (OSC 52) or plant a hyperlink in
//! the terminal that runs the CLI.
//!
//! [`display_safe`] replaces every C0 control (except `\n` and `\t`, and a
//! `\r` that is part of `\r\n`), DEL, every C1 control, the Unicode line and
//! paragraph separators and the bidirectional overrides with U+FFFD, and
//! [`display_name`] does the same for a single-line field (a file name), where
//! a newline would forge a second entry.

/// The longest banner / message this module lets through, in characters.
pub const MAX_TEXT_CHARS: usize = 8192;

fn is_unsafe(c: char, keep_layout: bool) -> bool {
    match c {
        '\n' | '\t' => !keep_layout,
        '\r' => true,
        c if (c as u32) < 0x20 || c == '\u{7f}' => true,
        c if (0x80..=0x9f).contains(&(c as u32)) => true,
        '\u{2028}' | '\u{2029}' => true,
        // Bidirectional embedding / override / isolate controls (Trojan Source).
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' => true,
        _ => false,
    }
}

fn clean(text: &str, keep_layout: bool, cap: Option<usize>) -> String {
    let mut out = String::with_capacity(text.len().min(cap.unwrap_or(MAX_TEXT_CHARS)));
    let mut chars = text.chars().peekable();
    let mut count = 0usize;
    while let Some(c) = chars.next() {
        if cap.is_some_and(|cap| count >= cap) {
            out.push('…');
            break;
        }
        count += 1;
        if c == '\r' && keep_layout && chars.peek() == Some(&'\n') {
            out.push('\r');
        } else if is_unsafe(c, keep_layout) {
            out.push('\u{fffd}');
        } else {
            out.push(c);
        }
    }
    out
}

/// Server-controlled multi-line text, safe to print: controls are replaced,
/// `\n`, `\t` and `\r\n` are kept, no length cap (use [`display_capped`]).
pub fn display_safe(text: &str) -> String {
    clean(text, true, None)
}

/// [`display_safe`] and the text is cut at [`MAX_TEXT_CHARS`] (a banner, a
/// server message: unbounded in the protocol).
pub fn display_capped(text: &str) -> String {
    clean(text, true, Some(MAX_TEXT_CHARS))
}

/// One field (a file name, a prompt): like [`display_safe`], and newlines and
/// tabs are replaced too.
pub fn display_name(text: &str) -> String {
    clean(text, false, Some(MAX_TEXT_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_sequences_are_defused() {
        let hostile = "ok\x1b[2K\x1b]52;c;AAAA\x07\x1b]0;title\x07\u{9b}31m done";
        let safe = display_safe(hostile);
        assert!(!safe.contains('\x1b') && !safe.contains('\x07') && !safe.contains('\u{9b}'));
        assert!(safe.starts_with("ok") && safe.ends_with("done"));
    }

    #[test]
    fn layout_is_kept_for_text_and_not_for_names() {
        assert_eq!(display_safe("a\nb\tc\r\nd"), "a\nb\tc\r\nd");
        assert_eq!(display_safe("a\rb"), "a\u{fffd}b");
        assert_eq!(display_name("a\nb\tc"), "a\u{fffd}b\u{fffd}c");
    }

    #[test]
    fn bidi_overrides_and_length_are_bounded() {
        assert!(!display_safe("a\u{202e}b").contains('\u{202e}'));
        assert!(display_capped(&"x".repeat(100_000)).chars().count() <= MAX_TEXT_CHARS + 1);
        assert_eq!(display_safe(&"x".repeat(100_000)).chars().count(), 100_000);
    }

    #[test]
    fn ordinary_unicode_is_untouched() {
        assert_eq!(
            display_name("датотека-日本語-é.txt"),
            "датотека-日本語-é.txt"
        );
    }
}
