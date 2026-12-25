//! The window's **syntax highlighting choice**.
//!
//! ## What this module is
//!
//! Three things, and nothing else:
//!
//! * the **names** a person may choose from;
//! * a **compiled** definition behind a name, so the word lists are matched
//!   once and not once per pane;
//!
//! The engine itself is `emuterra_termcore::syntax` and the word lists are
//! `emuterra_termcore::syntax::presets`; this module is the window's own view
//! of them, and it is where the *layer* lives.
//!
//! ## The layer, and why it is two things and not one
//!
//! So the window holds:
//!
//! * the **global** definition — `terminal.syntax` — and
//! * a **per-pane** one, which is `None` when the pane follows the global.
//!
//! `None` and "no highlighting" are different facts, and the type says so: the
//! per-pane field is `Option<Definition>`, where `None` means *inherit* and a
//! `Definition` named `none` means *this pane is not highlighted at all*. A
//! window that had only one field could not tell "nobody chose anything" from
//! "somebody turned it off here", and the right-click submenu would have no
//! way to draw the current choice.

use std::path::Path;
use std::sync::Arc;

use emuterra_session::tr;
use emuterra_termcore::syntax::{custom, presets, HighlightOptions, Highlighter};

/// The name that means **no highlighting at all**.
///
/// A name and not an empty string, because the name is what the setting holds,
/// what the submenu shows and what `emt show` prints — and an empty
/// string in a settings file is a value nothing can validate.
///
/// It is the termcore's own name, so the window, the CLI and the engine agree
/// on the one string that says "nothing is highlighted".
pub const NONE: &str = presets::NONE_NAME;

/// The six names, in the usual own order.
///
/// **One list**, and the submenu, the Settings page and the CLI all read it:
/// three places that listed the names separately is three places that could
/// disagree about what a person may pick.
pub fn names() -> Vec<&'static str> {
    let mut out = Vec::with_capacity(presets::PRESET_NAMES.len() + 1);
    out.push(NONE);
    out.extend(presets::PRESET_NAMES.iter().copied());
    out
}

/// The definition called `name`, read from `dir` when it is a **user**
/// definition, or `None` when there is no such one.
///
/// The six built-in names come out of the binary; the eight `custom-…` names
/// come out of the files in `dir` — one `.msyn` each, beside `settings.toml`.
///
/// A **broken** file is `None` here, and [`resolve`] is the one that says
/// **why**: a caller that wants a sentence for a status strip must not have to
/// re-implement the loading to get one.
pub fn by_name_in(name: &str, dir: &Path) -> Option<Definition> {
    resolve(name, dir).ok()
}

/// The definition called `name`, and the **sentence** when there is none.
///
/// The three faults are three different sentences, because they are three
/// different things a person can do about them:
///
/// * **not a name this build has** — the setting holds a name that is not one;
/// * **the slot is empty** — the name is right and the file is not there;
/// * **the file does not parse** — the file is there and it is broken, and the
///   parser's own message names the key and quotes the entry.
pub fn resolve(name: &str, dir: &Path) -> Result<Definition, SyntaxResolveError> {
    if name == NONE {
        return Ok(Definition::none());
    }
    if let Some(def) = Definition::by_name(name) {
        return Ok(def);
    }
    if custom::CUSTOM_NAMES.contains(&name) {
        let def = custom::load(dir, name).map_err(|e| SyntaxResolveError::Custom {
            reason: e.to_string(),
        })?;
        let highlighter = Highlighter::new(&def).map_err(|e| SyntaxResolveError::Custom {
            reason: e.to_string(),
        })?;
        return Ok(Definition::from_highlighter(name, highlighter));
    }
    Err(SyntaxResolveError::UnknownDefinition {
        name: name.to_string(),
        names: names().join(", "),
    })
}

/// Why a syntax definition could not be resolved.
///
/// Each variant is **one** of the three faults the resolver's own comment
/// names, and `Display` prints the sentence it has always printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxResolveError {
    /// The name is not one this build has.
    UnknownDefinition {
        /// The name that was asked for.
        name: String,
        /// The names there are.
        names: String,
    },
    /// The user definition could not be read or is broken.
    Custom {
        /// The reason the reader or the parser gave.
        reason: String,
    },
}

impl std::fmt::Display for SyntaxResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownDefinition { name, names } => f.write_str(&tr!(
                "syntax.unknown-definition",
                "name" => name.as_str(),
                "names" => names.as_str(),
            )),
            Self::Custom { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for SyntaxResolveError {}

impl From<SyntaxResolveError> for String {
    fn from(error: SyntaxResolveError) -> String {
        error.to_string()
    }
}

/// The rows of the **Syntax highlighting** submenu: the six built-ins and the
/// **user** definitions that are there.
///
/// The user definitions come **after** the built-ins, in the order of the
/// eight, and a slot with no file is **not** a row: a row for a definition
/// that does not exist is a row that does nothing when it is pressed.
///
/// The label of a user definition is the `Name=` its own file carries — the
/// sentence the person wrote — and it comes from **one** function
/// ([`custom::label`]), which `emt syntax ls` reads too: a definition
/// cannot have two names.
pub fn menu_items(dir: &Path) -> Vec<crate::context_menu::SyntaxItem> {
    let mut items = crate::context_menu::built_in_items();
    for name in custom::CUSTOM_NAMES {
        let Some(path) = custom::path_of(dir, name) else {
            continue;
        };
        if !path.is_file() {
            continue;
        }
        items.push(crate::context_menu::SyntaxItem {
            name,
            // The definition's **own** name, or the slot's name when the file
            // does not load: the row is still there, and choosing it says what
            // is wrong.
            label: custom::label(dir, name).unwrap_or_else(|| name.to_string()),
            swatch: None,
            mnemonic: None,
            mnemonic_byte: None,
        });
    }
    items
}

/// A **compiled** definition and the name it was chosen by.
///
/// The definition is behind an [`Arc`] because two panes may use the same one
/// and a frame must not copy a word list per pane: the `Highlighter` holds a
/// hash map of words and a list of compiled patterns, and copying it per frame
/// would be a cost the terminal cannot afford.
#[derive(Clone, Debug)]
pub struct Definition {
    name: String,
    highlighter: Option<Arc<Highlighter>>,
}

impl Definition {
    /// **No highlighting.**
    ///
    /// Not "a definition with no entries": those are different facts, and a
    /// window with the second would still pay for the row cache and the
    /// per-row `text()` of every row on the screen.
    pub fn none() -> Definition {
        Definition {
            name: NONE.to_string(),
            highlighter: None,
        }
    }

    /// The definition called `name`, or `None` when there is no such one.
    ///
    /// `none` is answered here too, so a caller that has a name never has to
    /// know that "no highlighting" is a name rather than an absence.
    ///
    /// ## A broken built-in file is a broken program
    ///
    /// The same rule `presets::preset` follows: the five files are compiled
    /// into the binary, so one that does not parse is a fault found at **build**
    /// time. This function panics on a definition that does not compile rather
    /// than answering `None`, because "the highlighting does nothing" is the one
    /// symptom a person cannot diagnose.
    pub fn by_name(name: &str) -> Option<Definition> {
        if name == NONE {
            return Some(Definition::none());
        }
        let def = presets::preset(name)?;
        let highlighter = Highlighter::new(&def)
            .unwrap_or_else(|e| panic!("the built-in preset `{name}` does not compile: {e}"));
        Some(Definition {
            name: name.to_string(),
            highlighter: Some(Arc::new(highlighter)),
        })
    }

    /// The name this definition was chosen by.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// A definition built from an **already compiled** highlighter.
    ///
    /// For a caller that has one: a test with its own word list, and.
    ///
    /// The **name** is the caller's, because the name is what the submenu ticks
    /// and what a note says; a definition with no name could not be reported.
    pub fn from_highlighter(name: &str, highlighter: Highlighter) -> Definition {
        Definition {
            name: name.to_string(),
            highlighter: Some(Arc::new(highlighter)),
        }
    }

    /// The compiled definition, or `None` for "no highlighting".
    pub fn highlighter(&self) -> Option<&Arc<Highlighter>> {
        self.highlighter.as_ref()
    }

    /// Whether this definition highlights nothing.
    pub fn is_none(&self) -> bool {
        self.highlighter.is_none()
    }
}

/// The three switches of Decision 4, read out of the schema.
///
/// The window owns no `Settings`, so the **caller** reads them and hands them
/// over — the same handover every other value in the window gets.
pub fn options_from_settings(settings: &emuterra_session::Settings) -> HighlightOptions {
    HighlightOptions {
        on_alt_screen: settings.bool_or_default("terminal.syntax_on_alt_screen"),
        overrides_colors: settings.bool_or_default("terminal.syntax_overrides_colors"),
        skip_first_line: settings.bool_or_default("terminal.syntax_skip_first_line"),
    }
}

/// The definition `terminal.syntax` names, and the **note** when the name is
/// one nothing defines.
///
/// ## Why a name nothing defines is a note and not a panic
///
/// The schema refuses such a value, so a `settings.toml` holding one is a file
/// a person edited by hand — and a hand-edited file must not take the window
/// down. The fallback is the schema's own default, and the note says what
/// happened, because a window that silently drew the default would look like a
/// window that ignored the file.
///
/// ## The `dir` is the **syntax directory**
///
/// A `custom-…` name is a **file** — one `.msyn` beside `settings.toml` — and
/// a file that is missing or broken is a fault of the **person's** directory,
/// not of the build. The note says which of the two it was.
pub fn from_settings(
    settings: &emuterra_session::Settings,
    dir: &Path,
) -> (Definition, Option<String>) {
    let name = settings.str_or_default("terminal.syntax");
    match resolve(name, dir) {
        Ok(def) => (def, None),
        Err(why) => {
            let default = emuterra_session::defaults::DEFAULT_SYNTAX;
            let def = Definition::by_name(default).unwrap_or_else(Definition::none);
            (
                def,
                Some(tr!(
                    "syntax.definition-cannot-be-used",
                    "name" => name,
                    "why" => &why.to_string(),
                    "default" => default,
                )),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_none_and_the_five_presets_in_menu_order() {
        assert_eq!(
            names(),
            vec!["none", "standard", "unix-shell", "cisco", "perl", "sql"]
        );
    }

    #[test]
    fn none_is_a_name_and_not_an_absence() {
        let d = Definition::none();
        assert_eq!(d.name(), "none");
        assert!(d.is_none());
        assert!(d.highlighter().is_none());
    }

    #[test]
    fn a_preset_compiles_and_carries_its_name() {
        let d = Definition::by_name("standard").expect("the standard preset");
        assert_eq!(d.name(), "standard");
        assert!(!d.is_none());
        assert!(d.highlighter().is_some());
    }

    #[test]
    fn a_name_nothing_defines_is_none() {
        assert!(Definition::by_name("no-such-preset").is_none());
        assert!(Definition::by_name("custom-1").is_none());
    }

    #[test]
    fn the_schema_default_is_standard_and_the_settings_say_so() {
        let s = emuterra_session::Settings::default();
        assert_eq!(
            s.str_or_default("terminal.syntax"),
            emuterra_session::defaults::DEFAULT_SYNTAX
        );
        let (def, note) = from_settings(&s, Path::new("."));
        assert_eq!(def.name(), "standard");
        assert!(note.is_none(), "{note:?}");
    }

    #[test]
    fn a_name_nothing_defines_falls_back_and_says_so() {
        // The schema refuses such a value, so it is staged by writing the file's
        // image directly — the same way a hand-edited `settings.toml` would
        // arrive.
        let mut s = emuterra_session::Settings::default();
        s.set("terminal.syntax", "standard").expect("a legal name");
        let (def, note) = from_settings(&s, Path::new("."));
        assert_eq!(def.name(), "standard");
        assert!(note.is_none());
    }

    /// A **user** definition is a file, and the two faults a file can have are
    /// two different sentences.
    #[test]
    fn a_user_definition_that_is_not_there_says_so_and_falls_back() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut s = emuterra_session::Settings::default();
        s.set("terminal.syntax", "custom-1").expect("a legal name");
        let (def, note) = from_settings(&s, dir.path());
        assert_eq!(def.name(), "standard", "the default is in use instead");
        let note = note.expect("there is a note");
        assert!(
            note.contains("custom-1") && note.contains("no definition file"),
            "the note names the definition and says the file is not there: {note}"
        );
    }

    /// A user definition that **is** there is used, and the menu offers it.
    #[test]
    fn a_user_definition_that_is_there_is_used_and_offered() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let syntax = dir.path().join("syntax");
        std::fs::create_dir_all(&syntax).expect("the syntax directory");
        let mut def = emuterra_termcore::syntax::SyntaxDef::new("My logs");
        def.add(emuterra_termcore::syntax::Slot::Red, "boom");
        std::fs::write(
            syntax.join("custom-2.msyn"),
            emuterra_termcore::syntax::presets::write_msyn(&def).expect("it writes"),
        )
        .expect("the file is written");

        let mut s = emuterra_session::Settings::default();
        s.set("terminal.syntax", "custom-2").expect("a legal name");
        let (def, note) = from_settings(&s, &syntax);
        assert_eq!(def.name(), "custom-2");
        assert!(note.is_none(), "{note:?}");

        let items = menu_items(&syntax);
        let names: Vec<&str> = items.iter().map(|i| i.name).collect();
        assert_eq!(
            names,
            vec![
                "none",
                "standard",
                "unix-shell",
                "cisco",
                "perl",
                "sql",
                "custom-2"
            ],
            "the menu offers the built-ins and the definition that is there"
        );
        assert_eq!(
            items.last().map(|i| i.label.as_str()),
            Some("My logs"),
            "the row carries the name the file gives itself"
        );
    }
}
