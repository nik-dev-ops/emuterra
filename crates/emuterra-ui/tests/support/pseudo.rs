//! The **pseudo-locale** `qps-ploc`, built at test time from `en.ftl`.
//!
//! Every value of the English catalogue is transformed: each ASCII letter becomes
//! an accented twin and the value is wrapped in `⟦` … `⟧`. Kept as they are:
//! placeholders (`{ $name }`, `{name}` — the whole braced expression), the
//! mnemonic marker `&` with the letter after it (and `&&`), escaped characters
//! (`\x`), and the plural-rule row, which is copied verbatim. A window painted
//! under this translator draws `⟦…⟧` for every run that came out of the catalogue;
//! a run without it is a sentence that did not.
//!
//! Never shipped: no file, no `LANGUAGES` entry, no setting.
#![allow(dead_code)]

use emuterra_session::i18n::{Catalogue, Translator, PLURAL_RULE_KEY};

/// The language tag of the test-only translator.
pub const TAG: &str = "qps-ploc";

/// The accented twin of an ASCII letter; every other character is its own twin.
pub fn twin(c: char) -> char {
    const LOWER: [char; 26] = [
        'á', 'ƀ', 'ç', 'ð', 'é', 'ƒ', 'ĝ', 'ĥ', 'í', 'ĵ', 'ķ', 'ĺ', 'ḿ', 'ñ', 'ó', 'þ', 'ʠ', 'ŕ',
        'š', 'ţ', 'ú', 'ṽ', 'ŵ', 'ẋ', 'ý', 'ž',
    ];
    const UPPER: [char; 26] = [
        'Á', 'Ɓ', 'Ç', 'Ð', 'É', 'Ƒ', 'Ĝ', 'Ĥ', 'Í', 'Ĵ', 'Ķ', 'Ĺ', 'Ḿ', 'Ñ', 'Ó', 'Þ', 'Ǫ', 'Ŕ',
        'Ŝ', 'Ţ', 'Ú', 'Ṽ', 'Ŵ', 'Ẋ', 'Ý', 'Ž',
    ];
    match c {
        'a'..='z' => LOWER[(c as u8 - b'a') as usize],
        'A'..='Z' => UPPER[(c as u8 - b'A') as usize],
        other => other,
    }
}

/// One value, transformed and wrapped.
pub fn transform_value(value: &str) -> String {
    let mut out = String::from("⟦");
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                out.push('{');
                for inner in chars.by_ref() {
                    out.push(inner);
                    if inner == '}' {
                        break;
                    }
                }
            }
            '&' => {
                out.push('&');
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '\\' => {
                out.push('\\');
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            other => out.push(twin(other)),
        }
    }
    out.push('⟧');
    out
}

/// `en.ftl`'s text with every value transformed, line by line.
pub fn transform_catalogue_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push_str(line);
        } else if line.starts_with(char::is_whitespace) {
            let indent = &line[..line.len() - line.trim_start().len()];
            match trimmed.split_once('=') {
                Some((left, right)) if trimmed.starts_with('.') => {
                    out.push_str(&format!(
                        "{indent}{}= {}",
                        left,
                        transform_value(right.trim())
                    ));
                }
                _ => out.push_str(&format!("{indent}{}", transform_value(trimmed))),
            }
        } else if let Some((left, right)) = line.split_once('=') {
            if left.trim() == PLURAL_RULE_KEY || right.trim().is_empty() {
                out.push_str(line);
            } else {
                out.push_str(&format!(
                    "{} = {}",
                    left.trim(),
                    transform_value(right.trim())
                ));
            }
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// The shipped English catalogue's text.
pub fn english_text() -> &'static str {
    emuterra_session::i18n::builtin_text("en").expect("the English catalogue is built in")
}

/// The pseudo catalogue, parsed by the reader's own rules.
pub fn pseudo_catalogue() -> Catalogue {
    let (catalogue, problems) = Catalogue::parse(&transform_catalogue_text(english_text()));
    assert!(
        problems.is_empty(),
        "the pseudo catalogue parses: {problems:?}"
    );
    catalogue
}

/// The test-only translator.
pub fn translator() -> Translator {
    let (english, _) = Catalogue::parse(english_text());
    Translator::from_catalogues(TAG, pseudo_catalogue(), english)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_and_mnemonic_survive() {
        assert_eq!(transform_value("Open { $name }"), "⟦Óþéñ { $name }⟧");
        assert_eq!(transform_value("&File"), "⟦&Fíĺé⟧");
        assert_eq!(transform_value("A && B {n}"), "⟦Á && Ɓ {n}⟧");
    }

    #[test]
    fn every_letter_has_a_distinct_twin() {
        let mut seen = std::collections::BTreeSet::new();
        for c in ('a'..='z').chain('A'..='Z') {
            let t = twin(c);
            assert!(!t.is_ascii(), "{c} maps to an accented letter");
            assert!(seen.insert(t), "{c}'s twin is unique");
        }
    }

    #[test]
    fn every_key_survives_and_the_plural_rule_is_verbatim() {
        let (english, _) = Catalogue::parse(english_text());
        let pseudo = pseudo_catalogue();
        for key in english.keys() {
            assert!(
                pseudo.get(key).is_some(),
                "{key} is in the pseudo catalogue"
            );
        }
        assert_eq!(pseudo.len(), english.len());
        assert_eq!(pseudo.get(PLURAL_RULE_KEY), english.get(PLURAL_RULE_KEY));
        assert_eq!(pseudo.get("menu-help"), Some("⟦Ĥéĺþ⟧"));
    }

    #[test]
    fn placeholders_agree_with_english() {
        let (english, _) = Catalogue::parse(english_text());
        let pseudo = pseudo_catalogue();
        let braces = |s: &str| s.matches('{').count();
        for key in english.keys() {
            assert_eq!(
                braces(english.get(key).unwrap()),
                braces(pseudo.get(key).unwrap()),
                "{key}"
            );
        }
    }
}
