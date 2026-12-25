use crate::diagnostics::Diagnostic;
use std::path::{Path, PathBuf};

/// One lexical token. `Eq` exists so that `Port = 22` and `Port=22` do not have
/// different paths through the parser (see `parser::parse`, which additionally
/// splits the first `Word` at the first `=` when there are no spaces).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Word(String),
    /// A word that was written **in quotes**: its text is exactly what was
    /// between the quotes, spaces included.
    ///
    /// The difference matters for the value of a directive: `ssh_config(5)`
    /// and the real `ssh` use the quoted text as it was written, so
    /// `IdentityFile "C:\keys\id "` names a file whose name ends with a
    /// space. A word that was not quoted cannot carry a space at its edge at
    /// all — the lexer splits on whitespace — so the two are told apart here
    /// and the parser trims only the whitespace that was **outside** the
    /// quotes.
    Quoted(String),
    Eq,
    /// The comment text **without** the `#`, with the whitespace trimmed. It is
    /// carried because `#username`/`#password` inside a `Host` block carry user
    /// data (a hint).
    Comment(String),
    Eol,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexedLine {
    /// The 1-based number of the physical line on which the logical row begins.
    pub no: u32,
    pub tokens: Vec<Token>,
    /// The row began with whitespace → it belongs to the inside of a block, not to
    /// the file.
    pub indented: bool,
}

#[derive(Debug, Default)]
pub struct Lexed {
    pub lines: Vec<LexedLine>,
    pub diagnostics: Vec<Diagnostic>,
}

enum Frag {
    Word(String),
    /// A word that carried a quoted part.
    Quoted(String),
    Eq,
    Comment(String),
}

/// Lexes the whole input into logical rows. It never panics: an unterminated
/// quote, control characters and U+FFFD merely produce a token or a diagnostic.
///
/// The rows ending in `\` are joined with the next one; `LexedLine::no` stays the
/// number of the first physical line of the joined block.
pub fn lex(src: &str) -> Lexed {
    let file = PathBuf::from("<memory>");
    let mut out = Lexed::default();

    // A UTF-8 BOM is what most Windows editors write in front of the first key.
    // It is not text: without stripping it the first key is `\u{feff}Host`, the
    // parser reports an unknown directive, and the whole file looks empty --
    // every session in it silently disappears.
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);

    // `\n`, `\r\n` **and a lone `\r`**. A file saved on a classic Mac has no
    // `\n` at all, and splitting on `\n` alone makes it one line and one
    // malformed directive.
    //
    // `\r\n` is folded **first**: splitting on both characters without that turns
    // every CRLF into an empty line between two real ones, which is what an
    // earlier version of this did — caught by `crlf_line_endings_produce_one_line_each`.
    let normalised = src.replace("\r\n", "\n");
    let mut physical: Vec<&str> = normalised.split(['\n', '\r']).collect();
    while physical.last() == Some(&"") {
        physical.pop();
    }

    let mut i = 0usize;
    while i < physical.len() {
        let start_no = (i + 1) as u32;
        let indented = physical[i].starts_with([' ', '\t']);
        let mut tokens: Vec<Token> = Vec::new();

        loop {
            let raw = physical[i];
            let trimmed_end = raw.trim_end_matches([' ', '\t']);
            let continued = trimmed_end.ends_with('\\');
            let text = if continued {
                &trimmed_end[..trimmed_end.len() - 1]
            } else {
                raw
            };

            let (frags, diags) = lex_line(text, &file, start_no);
            out.diagnostics.extend(diags);
            for f in frags {
                match f {
                    Frag::Word(w) => tokens.push(Token::Word(w)),
                    Frag::Quoted(w) => tokens.push(Token::Quoted(w)),
                    Frag::Eq => tokens.push(Token::Eq),
                    Frag::Comment(c) => tokens.push(Token::Comment(c)),
                }
            }

            i += 1;
            if !continued || i >= physical.len() {
                break;
            }
        }

        tokens.push(Token::Eol);
        out.lines.push(LexedLine {
            no: start_no,
            tokens,
            indented,
        });
    }

    out
}

fn lex_line(line: &str, file: &Path, no: u32) -> (Vec<Frag>, Vec<Diagnostic>) {
    let mut frags: Vec<Frag> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    // Whether the word being built carried a quoted part: the word is then
    // **quoted**, and the parser keeps the spaces at its edges.
    let mut quoted = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            // `#` opens a comment only at the start of a token; inside a word it
            // is an ordinary character
            '#' if !in_token => {
                let rest: String = chars.by_ref().collect();
                frags.push(Frag::Comment(rest.trim().to_string()));
                break;
            }
            '"' | '\'' => {
                let quote = c;
                in_token = true;
                quoted = true;
                let mut closed = false;
                for c2 in chars.by_ref() {
                    if c2 == quote {
                        closed = true;
                        break;
                    }
                    cur.push(c2);
                }
                if !closed {
                    diagnostics.push(Diagnostic::UnterminatedQuote {
                        file: file.to_path_buf(),
                        line: no,
                    });
                }
            }
            // `=` is a separator only at the start of a token, otherwise it is
            // part of the value
            '=' if !in_token => frags.push(Frag::Eq),
            '=' => {
                in_token = true;
                cur.push(c);
            }
            c if c.is_whitespace() => {
                if !cur.is_empty() {
                    let word = std::mem::take(&mut cur);
                    frags.push(if quoted {
                        quoted = false;
                        Frag::Quoted(word)
                    } else {
                        Frag::Word(word)
                    });
                    in_token = false;
                }
            }
            c => {
                in_token = true;
                cur.push(c);
            }
        }
    }

    if !cur.is_empty() {
        frags.push(if quoted {
            Frag::Quoted(cur)
        } else {
            Frag::Word(cur)
        });
    }
    (frags, diagnostics)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn words(src: &str) -> Vec<String> {
        lex(src)
            .lines
            .into_iter()
            .flat_map(|l| l.tokens)
            .filter_map(|t| match t {
                Token::Word(w) | Token::Quoted(w) => Some(w),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn splits_words_on_whitespace() {
        assert_eq!(words("Host  a\tb  c"), ["Host", "a", "b", "c"]);
    }

    #[test]
    fn keeps_equals_as_separate_token() {
        let l = &lex("Port = 22").lines[0];
        assert_eq!(
            l.tokens,
            vec![
                Token::Word("Port".into()),
                Token::Eq,
                Token::Word("22".into()),
                Token::Eol
            ]
        );
    }

    #[test]
    fn equals_inside_word_is_kept() {
        // `Port=22` without spaces is a legitimate form; the parser splits it at
        // the first `=`
        assert_eq!(words("Port=22"), ["Port=22"]);
    }

    #[test]
    fn comment_is_not_a_word() {
        assert_eq!(words("User root   # the login name"), ["User", "root"]);
    }

    #[test]
    fn hash_inside_quotes_is_kept() {
        assert_eq!(words("ProxyJump \"a#b\""), ["ProxyJump", "a#b"]);
    }

    #[test]
    fn single_quotes_are_literal() {
        assert_eq!(words("Host 'a b'"), ["Host", "a b"]);
    }

    /// A quoted word is told apart from an unquoted one: the value of a
    /// directive keeps the spaces that were **inside** the quotes.
    #[test]
    fn a_quoted_word_is_marked_as_quoted() {
        let l = &lex("IdentityFile \"/keys/id \"").lines[0];
        assert_eq!(
            l.tokens,
            vec![
                Token::Word("IdentityFile".into()),
                Token::Quoted("/keys/id ".into()),
                Token::Eol
            ]
        );
    }

    #[test]
    fn backslash_continues_line_and_keeps_first_line_number() {
        let out = lex("Host a \\\n     b");
        assert_eq!(out.lines.len(), 1);
        assert_eq!(out.lines[0].no, 1);
        assert_eq!(words("Host a \\\n     b"), ["Host", "a", "b"]);
    }

    #[test]
    fn unterminated_quote_is_diagnostic_not_panic() {
        let out = lex("User \"root");
        assert!(
            !out.diagnostics.is_empty(),
            "a diagnostic was expected for an unterminated quote"
        );
        assert_eq!(words("User \"root"), ["User", "root"]);
    }

    #[test]
    fn replacement_char_survives_as_word() {
        // a lossy read of invalid UTF-8 from disk gives U+FFFD; the lexer must
        // not break it apart
        assert_eq!(
            words("IdentityFile ~sher/key\u{FFFD}"),
            ["IdentityFile", "~sher/key\u{FFFD}"]
        );
    }

    #[test]
    fn crlf_line_endings_produce_one_line_each() {
        assert_eq!(lex("a\r\nb\r\n").lines.len(), 2);
    }

    #[test]
    fn blank_lines_produce_eol_only() {
        let out = lex("a\n\nb");
        assert_eq!(out.lines.len(), 3);
        assert_eq!(out.lines[1].tokens, vec![Token::Eol]);
    }

    #[test]
    fn line_numbers_are_one_based_and_track_source() {
        let out = lex("a\nb\nc");
        assert_eq!(
            out.lines.iter().map(|l| l.no).collect::<Vec<_>>(),
            [1, 2, 3]
        );
    }

    #[test]
    fn trailing_newline_does_not_add_empty_line() {
        assert_eq!(lex("a\n").lines.len(), 1);
    }

    #[test]
    fn empty_input_yields_no_lines() {
        assert!(lex("").lines.is_empty());
    }

    #[test]
    fn comment_becomes_comment_token_with_text() {
        // `#password secret` carries data (a hint), so it must not lose it
        let l = &lex("    #password secret").lines[0];
        assert_eq!(
            l.tokens,
            vec![Token::Comment("password secret".into()), Token::Eol]
        );
    }

    #[test]
    fn trailing_comment_is_kept_after_the_directive() {
        let l = &lex("User root # login").lines[0];
        assert_eq!(
            l.tokens,
            vec![
                Token::Word("User".into()),
                Token::Word("root".into()),
                Token::Comment("login".into()),
                Token::Eol
            ]
        );
    }

    #[test]
    fn line_records_whether_it_was_indented() {
        assert!(lex("    User root").lines[0].indented);
        assert!(!lex("User root").lines[0].indented);
    }
}
