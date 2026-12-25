//! The **catalogue** and the reader.
//!
//! ## What this is
//!
//! The program's user-visible words live in **data files** —
//! `assets/i18n/<language>.ftl`, in Project Fluent's syntax — and this module
//! reads them. The catalogue is **not** a Rust table: a table in the code is a
//! table a translator cannot open, and the point of a catalogue is that a
//! person can edit it.
//!
//! ## Why an **in-tree** reader and not the `fluent-bundle` crate
//!
//! Measured on this machine, with `cargo tree -p emuterra-session -e normal
//! --prefix none` and the distinct package names counted:
//!
//! | | distinct packages in the closure |
//! |---|---|
//! | without `fluent-bundle` | **25** |
//! | with `fluent-bundle v0.16.0` | **40** |
//!
//! `fluent-bundle` adds **fifteen** packages (`fluent-bundle`, `fluent-langneg`,
//! `fluent-syntax`, `intl-memoizer`, `intl_pluralrules`, `self_cell`,
//! `smallvec`, `tinystr`, `type-map`, `unic-langid`, `unic-langid-impl`,
//! `rustc-hash`, `thiserror`, `thiserror-impl`, `displaydoc`) to the crate the
//! **CLI's fast build** reads its settings with — the crate whose closure
//! `docs/budgets.md` budgets. The catalogue format we use is a **small subset**
//! of Fluent: messages, comments, continuation lines and `{ $placeholder }`
//! arguments. That subset is about **a hundred lines** of reader, it adds **no
//! package** to any closure, and it is the whole of what the two shipped
//! catalogues use.
//!
//! ## The rules
//!
//! 1. **A missing key falls back to English and says so.** A silent fallback
//!    is a program that shows the wrong language without telling anybody, so
//!    the reader **records** the key and
//!    [`Translator::fallback_note`] writes the sentence the window shows.
//! 2. **`auto` follows the OS locale** — `LC_ALL`, then `LC_MESSAGES`, then
//!    `LANG` — read from the **environment**. The reader does not call
//!    `setlocale` and does not guess about the machine.
//! 3. **Every key is in every catalogue**, and the test that says so is
//!    `crates/emuterra-session/tests/i18n.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::settings::Settings;

/// The catalogues that ship with the program.
///
/// The list is the **only** list of them: the schema's `ui.language` allowed
/// values are read out of [`LANGUAGE_CHOICES`], and this module matches a
/// language against this one — so a language that is in the schema and not in
/// this table cannot happen (the test says so).
pub const LANGUAGES: &[&str] = &["en", "sr-Latn"];

/// The values `ui.language` accepts: the two catalogues and `auto`.
///
/// **`auto` is a mode and not a language**: it is the setting that says "the
/// OS locale decides". It is in the list because the schema's `allowed` list
/// has to name it, and it is not in [`LANGUAGES`] because no catalogue is
/// called `auto`.
pub const LANGUAGE_CHOICES: &[&str] = &["auto", "en", "sr-Latn"];

/// The default of `ui.language` — **the schema's** default, named here so that
/// the two cannot drift apart.
pub const DEFAULT_LANGUAGE: &str = "auto";

/// The key of the **plural rule** — the row that says how a language counts.
///
/// The rule is a row of the catalogue like any other, because a language's
/// plural is the **language's** business and not the window's: English says
/// *one host* and *five hosts*, and Serbian says *jedan host*, *dva hosta* and
/// *pet hostova*. A window that knew that "not one" is one plural would say
/// *"2 hostova"* to a Serbian speaker.
///
/// The row's value is the categories and the counts they cover:
///
/// ```text
/// plural.rule = one=1;few=2-4;many=5+
/// ```
///
/// A count is `1`, a range is `2-4`, and `5+` is that count and every one
/// above it. The **first** category that covers the count is the count's
/// category; a count that no category covers is *many*.
pub const PLURAL_RULE_KEY: &str = "plural.rule";

/// The English catalogue — the fallback of every other catalogue.
const EN_FTL: &str = include_str!("../../../assets/i18n/en.ftl");

/// The Serbian (Latin) catalogue.
const SR_LATN_FTL: &str = include_str!("../../../assets/i18n/sr-Latn.ftl");

/// The **name** of a language, for a sentence a person reads.
///
/// The name is the catalogue's **own** name and not its code: `sr-Latn` in a
/// sentence is a code, and "Serbian (Latin)" is what a person recognises.
pub fn language_name(language: &str) -> String {
    match language {
        "en" => "English".to_string(),
        "sr-Latn" => "Serbian (Latin)".to_string(),
        other => other.to_string(),
    }
}

/// A line the reader could not use.
///
/// The problems are **kept** and not thrown away: a catalogue with a broken
/// line is a catalogue a person has to fix, and the sentence naming the line
/// is the only way they find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The line the problem is on, **1-based** (as an editor counts).
    pub line: usize,
    /// The sentence.
    pub text: String,
}

/// A problem of an **override** file — the file it is in, the line and the
/// sentence.
///
/// ## Why the file is here and not in [`Problem`]
///
/// A [`Problem`] is a line of a **catalogue**; an override problem is a line
/// of a **file a person wrote**, and the person has to be told *which* file:
/// two overrides in the same directory, one of them broken, are two different
/// mistakes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideProblem {
    /// The file the problem is in.
    pub file: PathBuf,
    /// The line the problem is on, **1-based** (as an editor counts).
    pub line: usize,
    /// The sentence.
    pub text: String,
}

impl std::fmt::Display for OverrideProblem {
    /// The sentence a person reads: the file, the line and what is wrong.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}: {}",
            crate::display_path(&self.file),
            self.line,
            self.text
        )
    }
}

/// One catalogue: the messages of one language, by key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalogue {
    entries: BTreeMap<String, String>,
}

impl Catalogue {
    /// Reads a catalogue from Fluent text.
    ///
    /// The reader understands the **subset** the shipped catalogues use:
    ///
    /// * `key = value` — a message;
    /// * `key =` followed by **indented** lines — a message whose value
    ///   continues on the next lines;
    /// * a **blank line** between two indented lines — the **paragraph break**
    ///   of the message above it (the command line's long help is prose, and
    ///   prose has paragraphs);
    /// * `#` — a comment, in the **first column** (an indented `#` is a line
    ///   of the message above it);
    /// * `.name = value` — an attribute of the message above it, stored under
    ///   `message.name`;
    /// * `{ $name }` — a placeholder, filled by `tr!("key", "name" => "…")`.
    ///
    /// A line it cannot use is a [`Problem`] and the reader carries on: a
    /// catalogue with one broken line must not lose the other four hundred.
    pub fn parse(text: &str) -> (Catalogue, Vec<Problem>) {
        let mut entries: BTreeMap<String, String> = BTreeMap::new();
        let mut problems: Vec<Problem> = Vec::new();
        let mut current: Option<String> = None;

        // The **value of the message being read**, in a buffer of its own.
        //
        // The value used to live in the map, and every **continuation** line of
        // a message looked it up again — one map lookup per line of prose, and
        // a catalogue of the shipped size has thousands of them. The buffer
        // holds the value while the message is being read, and the map gets it
        // when the message ends.
        let mut value: String = String::new();

        // The message is **put into the map** when it ends, and the map is the
        // place the duplicate check looks — so the message in the buffer is
        // compared with the buffer as well.
        let flush = |entries: &mut BTreeMap<String, String>,
                     current: &mut Option<String>,
                     value: &mut String| {
            if let Some(key) = current.take() {
                entries.insert(key, std::mem::take(value));
            }
        };

        let lines: Vec<&str> = text
            .lines()
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();

        // The **next non-empty line** of every line, in one backward pass.
        //
        // The blank line below asks "does the message continue after me?", and
        // the answer is the next line that says something. Asking that by
        // scanning the rest of the file for **every** blank line is a scan per
        // blank line — and a catalogue of the shipped size has hundreds of
        // them, so the reader was quadratic in the size of the file. The one
        // backward pass answers it for every line at once.
        let mut next_non_empty: Vec<Option<usize>> = vec![None; lines.len()];
        let mut following: Option<usize> = None;
        for index in (0..lines.len()).rev() {
            next_non_empty[index] = following;
            if !lines[index].trim().is_empty() {
                following = Some(index);
            }
        }

        for (index, line) in lines.iter().enumerate() {
            let number = index + 1;

            // A **comment** starts in the first column (Fluent's rule) — an
            // indented `#` is a **line of the message** above it, and the
            // command line's long help says such things as `## `--all``.
            if !line.starts_with(char::is_whitespace) && line.trim_start().starts_with('#') {
                continue;
            }

            // A **blank line** is a paragraph break of the message above it —
            // but only when the message **continues** after it. A blank line
            // between two messages is a separator and nothing else.
            if line.trim().is_empty() {
                let continues = next_non_empty
                    .get(index)
                    .copied()
                    .flatten()
                    .is_some_and(|next| {
                        let next = lines[next];
                        next.starts_with(char::is_whitespace)
                            && !(next.trim().starts_with('.') && next.contains('='))
                    });
                if continues && current.is_some() {
                    value.push('\n');
                }
                continue;
            }

            // A **continuation** line: indented, and it belongs to the message
            // above it — unless it is an **attribute**, which Fluent also
            // writes indented, under the message it belongs to.
            if line.starts_with(char::is_whitespace) {
                let trimmed = line.trim();
                if trimmed.starts_with('.') && trimmed.contains('=') {
                    let attribute = trimmed.split_once('=').map(|(l, _)| l.trim());
                    let attribute = attribute.unwrap_or_default().trim_start_matches('.');
                    match current.as_ref() {
                        Some(owner) => {
                            let key = format!("{}.{}", owner, attribute);
                            if !is_identifier(&key) {
                                problems.push(Problem {
                                    line: number,
                                    text: format!("`{}` is not a key this reader understands", key),
                                });
                                continue;
                            }
                            if entries.contains_key(&key) {
                                problems.push(Problem {
                                    line: number,
                                    text: format!(
                                        "the key `{}` is defined twice; the first one is kept",
                                        key
                                    ),
                                });
                                continue;
                            }
                            let attribute_value =
                                trimmed.split_once('=').map(|(_, r)| r.trim()).unwrap_or("");
                            entries.insert(key, attribute_value.to_string());
                        }
                        None => problems.push(Problem {
                            line: number,
                            text: format!("the attribute `{}` has no message above it", attribute),
                        }),
                    }
                    continue;
                }
                if current.is_some() {
                    // A message whose value was left empty takes the first
                    // continuation **as** its value — a leading newline
                    // would be a line nobody wrote.
                    if !value.is_empty() {
                        value.push('\n');
                    }
                    value.push_str(trimmed);
                } else {
                    problems.push(Problem {
                        line: number,
                        text: "a continuation line with no message above it".to_string(),
                    });
                }
                continue;
            }

            let (left, right) = match line.split_once('=') {
                Some((l, r)) => (l.trim(), r.trim()),
                None => {
                    problems.push(Problem {
                        line: number,
                        text: format!("no `=` in `{}`", line.trim()),
                    });
                    flush(&mut entries, &mut current, &mut value);
                    current = None;
                    continue;
                }
            };

            // An **attribute** belongs to the message above it.
            let key = match left.strip_prefix('.') {
                Some(attribute) => {
                    let owner = match current.as_ref() {
                        Some(owner) => owner.clone(),
                        None => {
                            problems.push(Problem {
                                line: number,
                                text: format!(
                                    "the attribute `{}` has no message above it",
                                    attribute
                                ),
                            });
                            continue;
                        }
                    };
                    format!("{}.{}", owner, attribute)
                }
                None => left.to_string(),
            };

            if !is_identifier(&key) {
                problems.push(Problem {
                    line: number,
                    text: format!("`{}` is not a key this reader understands", key),
                });
                flush(&mut entries, &mut current, &mut value);
                current = None;
                continue;
            }

            // The **duplicate** is the key in the map **or** the message that is
            // being read right now: the message in the buffer is not in the map
            // yet, and it is a message all the same.
            if entries.contains_key(&key) || current.as_deref() == Some(key.as_str()) {
                problems.push(Problem {
                    line: number,
                    text: format!("the key `{}` is defined twice; the first one is kept", key),
                });
                flush(&mut entries, &mut current, &mut value);
                current = None;
                continue;
            }

            // The message above this one is **finished**: it goes into the map,
            // and this one takes its place.
            flush(&mut entries, &mut current, &mut value);
            current = Some(key);
            value = right.to_string();
        }
        flush(&mut entries, &mut current, &mut value);

        (Catalogue { entries }, problems)
    }

    /// The text of a key, if the catalogue has it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|v| v.as_str())
    }

    /// Every key of the catalogue, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(|k| k.as_str())
    }

    /// How many messages the catalogue holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the catalogue holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Merges another catalogue into this one — **the other one wins**.
    ///
    /// It is how an **override** file is merged over the built-in catalogue: a
    /// file that patches three sentences leaves the other four hundred alone.
    pub fn merge(&mut self, other: &Catalogue) {
        for (key, value) in &other.entries {
            self.entries.insert(key.clone(), value.clone());
        }
    }
}

/// Whether a key is one this reader accepts.
///
/// Letters, digits, `-` and `_` — and a `.` for an attribute's owner. A key
/// with anything else in it is a mistake in a catalogue, and the reader says
/// so rather than storing a key nothing can ask for.
fn is_identifier(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// The catalogue that ships with the program, if there is one.
pub fn builtin(language: &str) -> Option<Catalogue> {
    builtin_catalogue(language).map(|catalogue| (**catalogue).clone())
}

/// The **built-in catalogue** of a language, parsed **once per process**.
///
/// The catalogues are **embedded** in the binary (`include_str!`), so they are
/// always there — but parsing one is not free: the English file is 346 kB and
/// the Serbian one 344 kB, and a program that builds a translator per language
/// parses the same file again and again. The start-up of the command line
/// built **two** translators (the global one and the one the settings named),
/// and each of them parsed the English catalogue — twice over when the
/// language was English, because the catalogue and its fallback were the same
/// file parsed twice.
///
/// The parsed catalogue therefore lives in a [`OnceLock`] per language: the
/// first reader pays for the parse and every later one gets the same map.
fn builtin_catalogue(language: &str) -> Option<&'static Arc<Catalogue>> {
    static EN: OnceLock<Option<Arc<Catalogue>>> = OnceLock::new();
    static SR_LATN: OnceLock<Option<Arc<Catalogue>>> = OnceLock::new();
    match language {
        "en" => EN
            .get_or_init(|| {
                let (catalogue, _problems) = Catalogue::parse(EN_FTL);
                Some(Arc::new(catalogue))
            })
            .as_ref(),
        "sr-Latn" => SR_LATN
            .get_or_init(|| {
                let (catalogue, _problems) = Catalogue::parse(SR_LATN_FTL);
                Some(Arc::new(catalogue))
            })
            .as_ref(),
        _ => None,
    }
}

/// The **text** of a built-in catalogue.
///
/// The tests use it to compare the copy the program carries with the file on
/// disk — a file that is edited and not rebuilt would otherwise be a file
/// nobody sees.
pub fn builtin_text(language: &str) -> Option<&'static str> {
    match language {
        "en" => Some(EN_FTL),
        "sr-Latn" => Some(SR_LATN_FTL),
        _ => None,
    }
}

/// How a catalogue value **marks** a mnemonic letter — the classic Win32
/// resource idiom.
///
/// A value such as `"&New session…"` draws *New session…* and marks the `N`;
/// `&&` is a literal `&`. The mark is **the language's own**: each catalogue
/// chooses the letter a person's keyboard reaches, which is why the marker is
/// in the value and not only in a Rust table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    /// The text a person reads, with every marker removed.
    pub text: String,
    /// The letter the first `&` marked, if the value marks one.
    pub letter: Option<char>,
    /// **Where** [`Self::letter`] stands in [`Self::text`], as a byte offset.
    ///
    /// The painter underlines **that** glyph and not the first occurrence of the
    /// same character: `Sa&ve &as` marks the `v`, and a translation that carries
    /// the letter earlier in its sentence would make `text.find(letter)`
    /// underline the wrong one. `Some` exactly when `letter` is `Some`.
    pub letter_byte: Option<usize>,
}

/// Splits a catalogue value at its **marker**.
///
/// The rule is the Win32 one, in one home:
///
/// * `&x` draws `x` and marks `x`; the **first** marker is the letter — a second
///   one still loses its `&` but does not replace the first;
/// * `&&` draws a literal `&` and marks nothing;
/// * a trailing `&` has nothing to mark and is drawn as itself.
///
/// It is here and not in the window because every front-end reads the same
/// catalogues, and a second implementation would be a second answer to "which
/// letter does this value mark".
pub fn split_marker(value: &str) -> Marked {
    let mut text = String::with_capacity(value.len());
    let mut letter = None;
    let mut letter_byte = None;
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            text.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('&') => {
                chars.next();
                text.push('&');
            }
            Some(next) => {
                chars.next();
                if letter.is_none() {
                    letter = Some(next);
                    letter_byte = Some(text.len());
                }
                text.push(next);
            }
            None => text.push('&'),
        }
    }
    Marked {
        text,
        letter,
        letter_byte,
    }
}

/// Whether the character a person **pressed** is the mnemonic `marked`,
/// ignoring case.
///
/// ## One folding, and it is the Unicode one
///
/// A mnemonic letter is a `char` out of a catalogue, and the key a person presses
/// is a `char` too: `Alt+š` must reach a row whose letter is `š`, and the Serbian
/// `č`, `ž` and `đ` are letters like any other. [`char::to_lowercase`] is the
/// standard's case mapping; `eq_ignore_ascii_case` would leave every letter
/// outside ASCII untouched and make `č` and `Č` two different keys.
///
/// It is here, beside [`split_marker`], because the menu bar's titles and the
/// open menu's rows ask the same question — and they had two answers, one per
/// call site, when this was written.
pub fn mnemonic_matches(marked: char, pressed: char) -> bool {
    marked.to_lowercase().eq(pressed.to_lowercase())
}

/// The **plural category** of a count — the row a counted sentence takes.
///
/// The three are the ones the shipped catalogues use: *one*, *few* and *many*.
/// A rule that names a category this reader does not know falls back to
/// *many*, because a sentence that says "2 hosts" is better than a sentence
/// that says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralCategory {
    /// One — the count is one.
    One,
    /// Few — the count is a few (Serbian's two to four).
    Few,
    /// Many — the count is many.
    Many,
}

impl PluralCategory {
    /// The category's **name**, as the catalogue's rule writes it.
    pub fn name(self) -> &'static str {
        match self {
            PluralCategory::One => "one",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
        }
    }

    /// The category a rule's name stands for.
    fn from_name(name: &str) -> PluralCategory {
        match name.trim() {
            "one" => PluralCategory::One,
            "few" => PluralCategory::Few,
            _ => PluralCategory::Many,
        }
    }
}

/// Whether a rule's range covers a count.
///
/// A range is `1` (that one count), `2-4` (that range) or `5+` (that count
/// and every one above it). A range the reader cannot read covers nothing.
fn range_covers(range: &str, count: u64) -> bool {
    let range = range.trim();
    if let Some((from, to)) = range.split_once('-') {
        let (Ok(from), Ok(to)) = (from.trim().parse::<u64>(), to.trim().parse::<u64>()) else {
            return false;
        };
        return count >= from && count <= to;
    }
    if let Some(from) = range.strip_suffix('+') {
        let Ok(from) = from.trim().parse::<u64>() else {
            return false;
        };
        return count >= from;
    }
    match range.parse::<u64>() {
        Ok(one) => count == one,
        Err(_) => false,
    }
}

/// The category a count is, in the language of a rule.
///
/// The rule is the catalogue's own row ([`PLURAL_RULE_KEY`]); the first
/// category that covers the count is the count's category, and a count that
/// no category covers is *many*.
fn plural_category_from_rule(rule: &str, count: u64) -> PluralCategory {
    for part in rule.split(';') {
        let Some((category, range)) = part.split_once('=') else {
            continue;
        };
        if category.trim().is_empty() {
            continue;
        }
        if range_covers(range, count) {
            return PluralCategory::from_name(category);
        }
    }
    PluralCategory::Many
}

/// The reader of one language, with the English catalogue beside it.
///
/// The **English catalogue is always here**, whether the language is English
/// or not: it is the fallback, and the fallback must not depend on the
/// language that asked for it.
pub struct Translator {
    language: String,
    /// The catalogue of the language, **shared**.
    ///
    /// It is an [`Arc`] and not the map itself because a translator is
    /// **cloned** every time a sentence is read: [`crate::i18n::current`]
    /// hands out a handle, and the command line's help asks for several
    /// hundred sentences. A map of four thousand rows cloned eight hundred
    /// times is eight thousand allocations of four thousand rows — and it
    /// showed: the command line's `--help` spent **690 ms** in the clone
    /// alone, and the whole start-up of every command paid for it.
    catalogue: Arc<Catalogue>,
    /// The English fallback, **shared** for the same reason.
    english: Arc<Catalogue>,
    /// The keys the chosen catalogue did not have — the ones that fell back.
    fallback: Arc<Mutex<Vec<String>>>,
    /// The keys **no** catalogue had.
    unknown: Arc<Mutex<Vec<String>>>,
    /// The **problems** of the override catalogues — the lines of a person's
    /// own file the reader could not use.
    problems: Arc<Mutex<Vec<OverrideProblem>>>,
}

impl Clone for Translator {
    fn clone(&self) -> Self {
        Translator {
            language: self.language.clone(),
            catalogue: self.catalogue.clone(),
            english: self.english.clone(),
            fallback: Arc::clone(&self.fallback),
            unknown: Arc::clone(&self.unknown),
            problems: Arc::clone(&self.problems),
        }
    }
}

impl Translator {
    /// The translator of a language, with the **built-in** catalogue.
    ///
    /// A language that is not one of the shipped ones gets **English** — a
    /// program that shows nothing at all is worse than one that shows the
    /// wrong language, and the wrong language is *said* (see
    /// [`Translator::fallback_note`]).
    pub fn for_language(language: &str) -> Translator {
        // The English catalogue is the fallback of every language, and it is
        // parsed **once** for the whole process (`builtin_catalogue`): a
        // translator that is built twice does not parse the same file twice.
        let english = builtin_catalogue("en").cloned().unwrap_or_default();
        // The language's own catalogue, and the English one when the language
        // **is** English — the same map, not a second parse of the same file.
        let catalogue = builtin_catalogue(language)
            .cloned()
            .unwrap_or_else(|| Arc::clone(&english));
        Translator {
            language: language.to_string(),
            catalogue,
            english,
            fallback: Arc::new(Mutex::new(Vec::new())),
            unknown: Arc::new(Mutex::new(Vec::new())),
            problems: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// A translator of two **given** catalogues.
    ///
    /// It is how a test builds a translator whose catalogue is missing a key
    /// on purpose — the case the fallback exists for — and it is how a caller
    /// that has a catalogue of its own (a file it read, a catalogue it built)
    /// speaks through the same reader.
    pub fn from_catalogues(language: &str, catalogue: Catalogue, english: Catalogue) -> Translator {
        Translator {
            language: language.to_string(),
            catalogue: Arc::new(catalogue),
            english: Arc::new(english),
            fallback: Arc::new(Mutex::new(Vec::new())),
            unknown: Arc::new(Mutex::new(Vec::new())),
            problems: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// The translator of a language, with a **directory of overrides** over the
    /// built-in catalogue.
    ///
    /// A file `<dir>/<language>.ftl` is read and **merged over** the built-in
    /// catalogue: the sentences it holds replace the built-in ones and the
    /// rest are kept. A file `<dir>/en.ftl` overrides the English catalogue in
    /// the same way, so the **fallback** can be corrected too.
    ///
    /// The directory is the one `Paths::i18n_dir()` names — beside
    /// `settings.toml`, where a person looks for the files of the program.
    ///
    /// ## Why the problems are kept
    ///
    /// An override file is **a person's own file**: they wrote it to correct a
    /// sentence, and a line they got wrong is a line they have to fix. The
    /// reader cannot use that line, but it must not lose the whole file
    /// either — so the file is merged and the **problems** are kept and
    /// reported (see [`Translator::problems`]).
    ///
    /// The built-in sentence stays in place for the row the broken line was
    /// meant to correct: a broken override is a note about the person's file,
    /// not a fault of the program.
    pub fn with_overrides(language: &str, dir: &Path) -> Translator {
        let mut translator = Translator::for_language(language);
        let mut problems = Vec::new();
        // The **first** file is the language's own catalogue and the **second**
        // one is the English fallback — the same order [`override_files`]
        // gives, so the two cannot disagree about which file is which.
        for (index, file) in override_files(language, dir).iter().enumerate() {
            let Some(text) = read_catalogue_file(file) else {
                continue;
            };
            let (override_catalogue, found) = Catalogue::parse(&text);
            if index == 0 {
                Arc::make_mut(&mut translator.catalogue).merge(&override_catalogue);
            } else {
                Arc::make_mut(&mut translator.english).merge(&override_catalogue);
            }
            problems.extend(found.into_iter().map(|problem| OverrideProblem {
                file: file.clone(),
                line: problem.line,
                text: problem.text,
            }));
        }
        *lock(&translator.problems) = problems;
        translator
    }

    /// The **problems** of the override catalogues in `dir` — the lines of a
    /// person's own file the reader could not use.
    ///
    /// The list is empty when every override file parsed (or when there is
    /// none), and it names the **file** and the **line** of every broken line:
    /// a person who wrote the file has to be told *which* line to fix.
    ///
    /// It is the same list [`Translator::with_overrides`] keeps, read without
    /// a translator — the command line's doctor asks the question about a
    /// machine it is not running the window on.
    pub fn override_problems(language: &str, dir: &Path) -> Vec<OverrideProblem> {
        let mut problems = Vec::new();
        for file in override_files(language, dir) {
            let Some(text) = read_catalogue_file(&file) else {
                continue;
            };
            let (_, found) = Catalogue::parse(&text);
            problems.extend(found.into_iter().map(|problem| OverrideProblem {
                file: file.clone(),
                line: problem.line,
                text: problem.text,
            }));
        }
        problems
    }

    /// The **problems** of the override catalogues — the lines of a person's
    /// own file the reader could not use.
    ///
    /// The list is empty when every override file parsed, and it names the
    /// **file** and the **line** of every broken line: a person who wrote the
    /// file has to be told *which* line to fix.
    pub fn problems(&self) -> Vec<OverrideProblem> {
        lock(&self.problems).clone()
    }

    /// The **sentence** that says what the override files' problems were —
    /// `None` when there were none.
    ///
    /// This is the "**and says so**" of the rule: an override that is broken
    /// and silent is a person's correction that quietly did not happen.
    pub fn problems_note(&self) -> Option<String> {
        let problems = self.problems();
        if problems.is_empty() {
            return None;
        }
        Some(
            problems
                .iter()
                .map(|problem| problem.to_string())
                .collect::<Vec<String>>()
                .join("; "),
        )
    }

    /// The language this translator speaks.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// The catalogue it reads.
    pub fn catalogue(&self) -> &Catalogue {
        &self.catalogue
    }

    /// The **English** text of a key — the sentence the English catalogue holds.
    ///
    /// ## Why the window needs it
    ///
    /// A control's **identity** is its key, and the sentence a person reads is
    /// the catalogue's — but the **English** sentence is what a *tool* names the
    /// control by: the window's own hit dump prints it, and a script that
    /// drives the window reads it. A dump that printed the Serbian sentence
    /// would be a dump no script could match by name.
    ///
    /// `None` when the English catalogue does not have the key — the same
    /// "unknown key" case [`Translator::t`] answers with the key itself.
    pub fn english_text(&self, key: &str) -> Option<&str> {
        self.english.get(key)
    }

    /// The **English** text of a key, with `{ $name }` placeholders filled in.
    ///
    /// The **English** rendering of a sentence the reader's language says
    /// differently: the command line's own output is English whatever the
    /// reader's language is, and the two must not disagree about what an
    /// export will carry.
    pub fn english_text_with(&self, key: &str, args: &[(&str, &str)]) -> Option<String> {
        self.english.get(key).map(|text| interpolate(text, args))
    }

    /// The **English catalogue's** plural category of a count.
    ///
    /// The same rule as [`Translator::plural_category`] — the catalogue's own
    /// row — read from the **English** catalogue, so the English rendering of a
    /// counted sentence takes the row the English row names.
    pub fn english_plural_category(&self, count: u64) -> PluralCategory {
        match self.english.get(PLURAL_RULE_KEY) {
            Some(rule) => plural_category_from_rule(rule, count),
            None => PluralCategory::Many,
        }
    }

    /// Whether the catalogue has a key — **without** falling back.
    pub fn has(&self, key: &str) -> bool {
        self.catalogue.get(key).is_some()
    }

    /// The text of a key.
    ///
    /// A key the catalogue does not have falls back to **English** and is
    /// recorded, and the recording is what
    /// [`Translator::fallback_note`] turns into a sentence. A key **no**
    /// catalogue has is returned as itself — the key is the best text there
    /// is, and a person who sees it can say which key is missing.
    pub fn t(&self, key: &str) -> String {
        match self.catalogue.get(key) {
            Some(value) => value.to_string(),
            None => match self.english.get(key) {
                Some(value) => {
                    self.record(&self.fallback, key);
                    value.to_string()
                }
                None => {
                    self.record(&self.unknown, key);
                    key.to_string()
                }
            },
        }
    }

    /// The text of a key, with `{ $name }` placeholders filled in.
    pub fn t_with(&self, key: &str, args: &[(&str, &str)]) -> String {
        interpolate(&self.t(key), args)
    }

    /// The **plural category** of a count, in this translator's language.
    ///
    /// The rule is the catalogue's own row ([`PLURAL_RULE_KEY`]), and the
    /// English catalogue's rule is the fallback — the same discipline every
    /// other key follows. A catalogue with **no** rule counts every number as
    /// *many*, which is the category that says "not one".
    pub fn plural_category(&self, count: u64) -> PluralCategory {
        let rule = self
            .catalogue
            .get(PLURAL_RULE_KEY)
            .or_else(|| self.english.get(PLURAL_RULE_KEY));
        match rule {
            Some(rule) => plural_category_from_rule(rule, count),
            None => PluralCategory::Many,
        }
    }

    /// The keys that fell back to English.
    pub fn fallback_keys(&self) -> Vec<String> {
        lock(&self.fallback).clone()
    }

    /// The keys **no** catalogue had.
    pub fn unknown_keys(&self) -> Vec<String> {
        lock(&self.unknown).clone()
    }

    /// The sentence that says what fell back — `None` when nothing did.
    ///
    /// This is the "**and says so**" of the rule: a fallback that is silent is
    /// a program that shows the wrong language without telling anybody.
    pub fn fallback_note(&self) -> Option<String> {
        let fallback = self.fallback_keys();
        let unknown = self.unknown_keys();
        if fallback.is_empty() && unknown.is_empty() {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if !fallback.is_empty() {
            parts.push(format!(
                "the {} catalogue does not have {}; the English text is shown",
                language_name(&self.language),
                list_of(&fallback)
            ));
        }
        if !unknown.is_empty() {
            parts.push(format!("no catalogue has {}", list_of(&unknown)));
        }
        Some(parts.join("; "))
    }

    fn record(&self, list: &Arc<Mutex<Vec<String>>>, key: &str) {
        let mut guard = lock(list);
        if !guard.iter().any(|k| k == key) {
            guard.push(key.to_string());
        }
    }
}

impl std::fmt::Debug for Translator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Translator")
            .field("language", &self.language)
            .field("messages", &self.catalogue.len())
            .finish()
    }
}

/// The keys of a list, as a sentence: `` `a`, `b` ``.
fn list_of(keys: &[String]) -> String {
    keys.iter()
        .map(|k| format!("`{}`", k))
        .collect::<Vec<String>>()
        .join(", ")
}

/// Fills the placeholders of a text.
///
/// Three forms are filled, and they are the **same** placeholder:
///
/// * `{ $name }` — the house form, and the one Fluent writes;
/// * `{${name}}` — the same form without the spaces;
/// * `{name}` — the **Rust** form, which is what a row that has to be byte
///   for byte the sentence a `format!` wrote says (`Close {name}`).
///
/// A placeholder with **no** argument is left as it is: a sentence with
/// `{ $host }` in it is a sentence that says what is missing, and a
/// placeholder that vanished would be a sentence that lies.
///
/// The **longer** names are filled first: a row that holds `{names}` and is
/// given the arguments `name` and `names` must not fill `{names}` with the
/// value of `name`.
fn interpolate(text: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() {
        return text.to_string();
    }
    let mut out = text.to_string();
    let mut ordered: Vec<&(&str, &str)> = args.iter().collect();
    ordered.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    for (name, value) in ordered {
        out = out.replace(&format!("{{ ${} }}", name), value);
        out = out.replace(&format!("{{${}}}", name), value);
        out = out.replace(&format!("{{{}}}", name), value);
    }
    out
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reads a catalogue file, if it is there and it can be read.
fn read_catalogue_file(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// The **override files** of a language, in the order they are read: the
/// language's own catalogue first and the **English** fallback after it.
///
/// The English file is only read for a language that is not English — the
/// English catalogue *is* the English file's own catalogue, and reading it
/// twice would be reading it into itself.
fn override_files(language: &str, dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![dir.join(format!("{}.ftl", language))];
    if language != "en" {
        files.push(dir.join("en.ftl"));
    }
    files
}

/// The catalogue a **locale** names — `LC_ALL`'s or `LANG`'s value.
///
/// The rules, in order:
///
/// * an exact catalogue name (`en`, `sr-Latn`);
/// * `en` and its regional forms (`en_GB.UTF-8` → `en`);
/// * `sr` and its regional forms → **`sr-Latn`**, because Serbian in Latin
///   is the catalogue that ships — but a locale that says the script is
///   **Cyrillic** (`sr-Cyrl`, `sr@Cyrl`, `sr_RS.Cyrl`) has no catalogue and
///   gets **English**, because Serbian in Cyrillic is a **different**
///   language and showing the Latin text for it would be wrong;
/// * anything else → English.
pub fn catalogue_for_locale(value: &str) -> &'static str {
    let value = value.trim();

    // The POSIX modifier: `sr_RS@latin`.
    let (value, modifier) = match value.split_once('@') {
        Some((head, modifier)) => (head, Some(modifier.to_ascii_lowercase())),
        None => (value, None),
    };

    // The codeset: `sr_RS.UTF-8`.
    let mut cyrillic = false;
    let value = match value.split_once('.') {
        Some((head, codeset)) => {
            // A codeset that names a **script** is read as one: `sr_RS.Cyrl`
            // is Serbian in Cyrillic, whatever the codeset rule says.
            if codeset.eq_ignore_ascii_case("cyrl") {
                cyrillic = true;
            }
            head
        }
        None => value,
    };
    if let Some(modifier) = modifier.as_deref() {
        if modifier.contains("cyr") {
            cyrillic = true;
        }
    }

    let value = value.replace('_', "-");

    for language in LANGUAGES {
        if value.eq_ignore_ascii_case(language) {
            return language;
        }
    }

    let mut parts = value.split('-');
    let language = parts.next().unwrap_or("").to_ascii_lowercase();
    if let Some(script) = parts.find_map(|part| {
        let part = part.to_ascii_lowercase();
        if part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic()) {
            Some(part)
        } else {
            None
        }
    }) {
        if script.starts_with("cyr") {
            cyrillic = true;
        }
    }

    match language.as_str() {
        "en" => "en",
        "sr" => {
            if cyrillic {
                "en"
            } else {
                "sr-Latn"
            }
        }
        _ => "en",
    }
}

/// The language the **environment** names.
///
/// The order is `LC_ALL`, then `LC_MESSAGES`, then `LANG` — the order the
/// POSIX locale says, and the order a shell sets them in. The **environment**
/// and not a guess about the machine: the reader does not call `setlocale`,
/// does not read a registry and does not ask the operating system what the
/// desktop is set to.
pub fn detect_language(env: &dyn Fn(&str) -> Option<String>) -> String {
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(value) = env(name) {
            let value = value.trim();
            if !value.is_empty() {
                return catalogue_for_locale(value).to_string();
            }
        }
    }
    "en".to_string()
}

/// The language a **setting** names.
///
/// `auto` (and an empty value) follows the environment; a catalogue's own name
/// is that catalogue; a name that is neither is **English**, because a program
/// that answers "I do not know that language" with nothing is not a program a
/// person can use.
pub fn resolve_language(setting: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    let setting = setting.trim();
    if setting.is_empty() || setting == "auto" {
        return detect_language(env);
    }
    if LANGUAGES.contains(&setting) {
        return setting.to_string();
    }
    "en".to_string()
}

/// The language the **settings** name.
pub fn language_from_settings(settings: &Settings) -> String {
    let setting = settings
        .get_str("ui.language")
        .unwrap_or(DEFAULT_LANGUAGE)
        .to_string();
    resolve_language(&setting, &|name| std::env::var(name).ok())
}

/// The global translator.
///
/// The window and the CLI both read their strings through it, so the language
/// is **one** decision: a window in Serbian and a shell in English would be
/// two answers to one question.
fn global() -> &'static RwLock<Translator> {
    static GLOBAL: OnceLock<RwLock<Translator>> = OnceLock::new();
    GLOBAL.get_or_init(|| RwLock::new(Translator::for_language("en")))
}

/// Puts a translator in place of the global one.
pub fn install(translator: Translator) {
    let mut guard = global()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = translator;
}

/// The global translator, as a handle.
pub fn current() -> Translator {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.clone()
}

/// Reads the global translator's language and installs a translator for it.
///
/// The **one** call a front-end makes at start-up.
pub fn install_from_settings(settings: &Settings, dir: Option<&Path>) -> Translator {
    let language = language_from_settings(settings);
    let translator = match dir {
        Some(dir) => Translator::with_overrides(&language, dir),
        None => Translator::for_language(&language),
    };
    install(translator.clone());
    translator
}

/// The text of a key, from the global translator.
pub fn translate(key: &str) -> String {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.t(key)
}

/// The text of a key, with placeholders filled in, from the global translator.
pub fn translate_with(key: &str, args: &[(&str, &str)]) -> String {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.t_with(key, args)
}

/// The **plural category** of a count, in the language the window speaks.
///
/// The rule is the catalogue's own row, so the window does not have to know
/// that a language's plural is not the English one.
pub fn plural_category(count: u64) -> PluralCategory {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.plural_category(count)
}

/// The **row** of a counted sentence a count takes: *one*, *few* or *many*.
///
/// The rows of a counted sentence are **three** catalogue rows and the rule
/// that names one of them is the catalogue's own (`plural.rule`), so the window
/// does not decide what "2" is called — the language does.
pub fn plural_row(count: usize) -> usize {
    match plural_category(count as u64) {
        PluralCategory::One => 0,
        PluralCategory::Few => 1,
        PluralCategory::Many => 2,
    }
}

/// The text of a **counted** sentence — the row the catalogue's plural rule
/// names — with the placeholders filled in.
///
/// `keys` is the sentence's **three** rows, in the order *one*, *few*,
/// *many*: the same order every counted group of the window uses.
pub fn translate_counted_with(
    keys: [&'static str; 3],
    count: usize,
    args: &[(&str, &str)],
) -> String {
    translate_with(keys[plural_row(count)], args)
}

/// The **English** text of a key, from the global translator.
///
/// The door [`Translator::english_text`] explains: a control's identity is its
/// key, and the English sentence is what a *tool* names the control by.
pub fn english_text(key: &str) -> Option<String> {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.english_text(key).map(str::to_string)
}

/// The **English** text of a key, with placeholders filled in, from the global
/// translator.
pub fn english_text_with(key: &str, args: &[(&str, &str)]) -> Option<String> {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.english_text_with(key, args)
}

/// The **English catalogue's** plural category of a count, from the global
/// translator.
pub fn english_plural_category(count: u64) -> PluralCategory {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.english_plural_category(count)
}

/// The sentence that says what fell back, from the global translator.
pub fn fallback_note() -> Option<String> {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.fallback_note()
}

/// The sentence that says what was wrong with the **override** catalogues,
/// from the global translator.
///
/// `None` when every override file parsed. The front ends put it where they
/// put the settings' own warnings — the window's status strip and the
/// command line's notes — because a person's own file that does not parse is
/// a fact about their file and not a fault of the program.
pub fn problems_note() -> Option<String> {
    let guard = global()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.problems_note()
}

/// The text of a key, from the global translator.
///
/// ```ignore
/// let title = emuterra_session::tr!("menu-sessions");
/// let host = emuterra_session::tr!("status-connected-host", "host" => "web-1");
/// ```
#[macro_export]
macro_rules! tr {
    ($key:expr) => {
        $crate::i18n::translate($key)
    };
    ($key:expr, $($name:expr => $value:expr),+ $(,)?) => {
        $crate::i18n::translate_with($key, &[$(($name, $value)),+])
    };
}

/// The text of a **counted** sentence — the row the catalogue's plural rule
/// names — with the placeholders filled in.
///
/// `$keys` is the sentence's **three** rows, in the order *one*, *few* and
/// *many*; `$count` is the number being counted.
///
/// ```ignore
/// let note = emuterra_session::tr_counted!(
///     emuterra_ui::app::DIAGNOSTICS_PROBLEMS_KEYS,
///     count,
///     "count" => &count.to_string()
/// );
/// ```
#[macro_export]
macro_rules! tr_counted {
    ($keys:expr, $count:expr) => {
        $crate::i18n::translate_counted_with($keys, $count, &[])
    };
    ($keys:expr, $count:expr, $($name:expr => $value:expr),+ $(,)?) => {
        $crate::i18n::translate_counted_with($keys, $count, &[$(($name, $value)),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + use<'a> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn a_message_is_read() {
        let (catalogue, problems) = Catalogue::parse("a-key = a value\n");
        assert!(problems.is_empty());
        assert_eq!(catalogue.get("a-key"), Some("a value"));
    }

    #[test]
    fn a_comment_is_not_a_message() {
        let (catalogue, problems) = Catalogue::parse("# a comment\na-key = a value\n");
        assert!(problems.is_empty());
        assert_eq!(catalogue.len(), 1);
    }

    #[test]
    fn a_continuation_line_belongs_to_the_message_above_it() {
        let (catalogue, problems) = Catalogue::parse("a-key =\n    first\n    second\n");
        assert!(problems.is_empty());
        assert_eq!(catalogue.get("a-key"), Some("first\nsecond"));
    }

    #[test]
    fn a_duplicate_key_is_a_problem_and_the_first_one_is_kept() {
        let (catalogue, problems) = Catalogue::parse("a-key = first\na-key = second\n");
        assert_eq!(catalogue.get("a-key"), Some("first"));
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, 2);
    }

    #[test]
    fn a_line_without_an_equals_is_a_problem_and_the_rest_is_read() {
        let (catalogue, problems) = Catalogue::parse("nonsense\na-key = a value\n");
        assert_eq!(catalogue.get("a-key"), Some("a value"));
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn an_attribute_belongs_to_the_message_above_it() {
        let (catalogue, _problems) = Catalogue::parse("a-key = a value\n    .title = a title\n");
        assert_eq!(catalogue.get("a-key.title"), Some("a title"));
    }

    #[test]
    fn a_placeholder_is_filled_in() {
        let text = interpolate("connected to { $host }", &[("host", "web-1")]);
        assert_eq!(text, "connected to web-1");
    }

    #[test]
    fn a_marker_names_the_letter_and_is_not_drawn() {
        let marked = split_marker("&New session…");
        assert_eq!(
            marked,
            Marked {
                text: "New session…".to_string(),
                letter: Some('N'),
                letter_byte: Some(0),
            }
        );
    }

    #[test]
    fn two_ampersands_are_one_literal_and_mark_nothing() {
        let marked = split_marker("Shell && syntax");
        assert_eq!(marked.text, "Shell & syntax");
        assert_eq!(marked.letter, None, "`&&` is not a mnemonic");
        assert_eq!(marked.letter_byte, None, "`&&` marks no position");
    }

    #[test]
    fn the_first_marker_is_the_letter_and_the_second_is_still_stripped() {
        let marked = split_marker("Sa&ve &as");
        assert_eq!(marked.text, "Save as");
        assert_eq!(marked.letter, Some('v'));
        assert_eq!(marked.letter_byte, Some(2), "the `v` of `Save as`");
    }

    #[test]
    fn the_marked_position_is_the_marker_s_and_not_the_first_occurrence() {
        // `Zatvori &tab` marks the `t` of *tab*, and the same `t` stands earlier
        // in the sentence: the painter must underline the marked one.
        let marked = split_marker("Zatvori &tab");
        assert_eq!(marked.text, "Zatvori tab");
        assert_eq!(marked.letter, Some('t'));
        assert_eq!(marked.letter_byte, Some(8));
        assert_ne!(
            marked.text.find('t'),
            marked.letter_byte,
            "the fixture no longer carries the letter earlier than the marker"
        );
    }

    #[test]
    fn a_marked_letter_may_be_a_non_ascii_char() {
        let marked = split_marker("&Čuvaj");
        assert_eq!(marked.text, "Čuvaj");
        assert_eq!(marked.letter, Some('Č'));
        assert_eq!(marked.letter_byte, Some(0));
        assert_eq!(
            marked.text.get(marked.letter_byte.unwrap()..),
            Some("Čuvaj"),
            "the offset is a byte offset into the stripped text"
        );
    }

    #[test]
    fn the_mnemonic_folding_is_unicode_and_not_ascii() {
        assert!(mnemonic_matches('n', 'N'), "ASCII case is folded");
        assert!(mnemonic_matches('Č', 'č'), "`Č` answers to `č`");
        assert!(mnemonic_matches('ž', 'Ž'), "`ž` answers to `Ž`");
        assert!(mnemonic_matches('đ', 'Đ'), "`đ` answers to `Đ`");
        assert!(!mnemonic_matches('n', 'm'), "two letters stay two letters");
        assert!(
            !mnemonic_matches('č', 'c'),
            "`č` and `c` are different letters in Serbian"
        );
    }

    #[test]
    fn a_trailing_ampersand_is_a_literal() {
        let marked = split_marker("R&&D &");
        assert_eq!(marked.text, "R&D &");
        assert_eq!(marked.letter, None);
        assert_eq!(marked.letter_byte, None);
    }

    #[test]
    fn an_unmarked_value_is_its_own_text() {
        let marked = split_marker("Copy");
        assert_eq!(marked.text, "Copy");
        assert_eq!(marked.letter, None);
        assert_eq!(marked.letter_byte, None);
    }

    #[test]
    fn a_placeholder_with_no_argument_is_left_alone() {
        assert_eq!(
            interpolate("connected to { $host }", &[]),
            "connected to { $host }"
        );
    }

    #[test]
    fn a_missing_key_falls_back_to_english_and_says_so() {
        let (english, _problems) = Catalogue::parse("only-english = the English text\n");
        let translator = Translator::from_catalogues("sr-Latn", Catalogue::default(), english);
        let text = translator.t("only-english");
        assert_eq!(text, "the English text");
        assert_eq!(translator.fallback_keys(), vec!["only-english".to_string()]);
        let note = translator.fallback_note().expect("a note");
        assert!(
            note.contains("only-english"),
            "the note names the key: {}",
            note
        );
        assert!(
            note.contains("English"),
            "the note says what is shown: {}",
            note
        );
    }

    #[test]
    fn a_key_no_catalogue_has_is_returned_as_itself_and_says_so() {
        let translator = Translator::for_language("en");
        assert_eq!(
            translator.t("no-catalogue-has-this"),
            "no-catalogue-has-this"
        );
        assert_eq!(
            translator.unknown_keys(),
            vec!["no-catalogue-has-this".to_string()]
        );
        let note = translator.fallback_note().expect("a note");
        assert!(
            note.contains("no catalogue has"),
            "the note says so: {}",
            note
        );
    }

    #[test]
    fn auto_follows_the_os_locale() {
        assert_eq!(
            detect_language(&env_of(&[("LC_ALL", "sr_RS.UTF-8")])),
            "sr-Latn"
        );
        assert_eq!(
            detect_language(&env_of(&[("LC_MESSAGES", "sr-Latn"), ("LANG", "en_US")])),
            "sr-Latn"
        );
        assert_eq!(detect_language(&env_of(&[("LANG", "en_GB.UTF-8")])), "en");
        assert_eq!(detect_language(&env_of(&[])), "en");
    }

    #[test]
    fn lc_all_wins_over_the_other_two() {
        assert_eq!(
            detect_language(&env_of(&[
                ("LC_ALL", "en_US.UTF-8"),
                ("LC_MESSAGES", "sr_RS.UTF-8"),
                ("LANG", "sr_RS.UTF-8"),
            ])),
            "en"
        );
    }

    #[test]
    fn an_empty_variable_is_skipped() {
        assert_eq!(
            detect_language(&env_of(&[("LC_ALL", ""), ("LANG", "sr_RS.UTF-8")])),
            "sr-Latn"
        );
    }

    #[test]
    fn serbian_in_cyrillic_has_no_catalogue() {
        assert_eq!(catalogue_for_locale("sr-Cyrl"), "en");
        assert_eq!(catalogue_for_locale("sr@Cyrl"), "en");
        assert_eq!(catalogue_for_locale("sr_RS.Cyrl"), "en");
        assert_eq!(catalogue_for_locale("sr-Latn"), "sr-Latn");
        assert_eq!(catalogue_for_locale("sr_RS.UTF-8"), "sr-Latn");
        assert_eq!(catalogue_for_locale("sr"), "sr-Latn");
    }

    #[test]
    fn the_c_locale_is_english() {
        assert_eq!(catalogue_for_locale("C"), "en");
        assert_eq!(catalogue_for_locale("POSIX"), "en");
    }

    #[test]
    fn a_setting_names_its_catalogue_and_auto_follows_the_environment() {
        assert_eq!(
            resolve_language("en", &env_of(&[("LANG", "sr_RS.UTF-8")])),
            "en"
        );
        assert_eq!(
            resolve_language("auto", &env_of(&[("LANG", "sr_RS.UTF-8")])),
            "sr-Latn"
        );
        assert_eq!(resolve_language("nonsense", &env_of(&[])), "en");
    }
}
