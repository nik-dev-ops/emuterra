//! Which **syntax highlighting definition** a terminal uses, and where it came
//! from.
//!
//! ## The stack
//!
//! Three of the four layers are stored somewhere and can be read back:
//!
//! * **default** — the schema's own `terminal.syntax` default
//!   (`standard`), in force when nobody said otherwise;
//! * **settings** — `terminal.syntax` in `settings.toml`;
//! * **bookmark** — a `[[bookmark]]` entry's own `syntax` key.
//!
//! The fourth, **runtime**, is the right-click submenu's choice, and it is
//! **not** here: it lives in the window, for one pane, and is never written to
//! a file. An `emt show` cannot see it, and it says so rather than
//! pretending the file is the whole truth.
//!
//! ## Why this is a module of its own
//!
//! Because the rule is **one** rule and three front-ends need it: the window
//! (which applies it to a pane), the CLI (which prints it) and the settings
//! dialog (which changes the middle layer). A rule written twice is a rule
//! that will be written twice differently.

use crate::defaults::{DEFAULT_SYNTAX, SYNTAX_NAMES};

/// Where a **syntax definition** came from.
///
/// Three sources and not four: the **runtime** one is a pane's own choice,
/// made in the window and never written down, so it has no place in a file
/// and no place in this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxSource {
    /// The schema's own default — nobody said anything.
    Default,
    /// `terminal.syntax` in `settings.toml`.
    Settings,
    /// A `[[bookmark]]` entry's own `syntax` key.
    Bookmark,
}

impl SyntaxSource {
    /// The name the CLI prints.
    pub fn as_str(self) -> &'static str {
        match self {
            SyntaxSource::Default => "default",
            SyntaxSource::Settings => "settings",
            SyntaxSource::Bookmark => "bookmark",
        }
    }
}

impl std::fmt::Display for SyntaxSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The effective definition for a host, and the layer it came from.
///
/// ## The rule, as one function
///
/// The **last** layer that said something wins:
///
/// 1. the **bookmark's** own `syntax`, if it has one — it is the most
///    specific and it names a host;
/// 2. otherwise the **settings'** `terminal.syntax`, if the file holds it;
/// 3. otherwise the **schema's** default.
///
/// A **name** and not a compiled definition: the caller decides what to do
/// with a name it cannot use, and the CLI prints the name whether or not this
/// build has it.
pub fn effective_syntax(
    settings_value: Option<&str>,
    bookmark_value: Option<&str>,
) -> (String, SyntaxSource) {
    if let Some(name) = bookmark_value {
        return (name.to_string(), SyntaxSource::Bookmark);
    }
    if let Some(name) = settings_value {
        return (name.to_string(), SyntaxSource::Settings);
    }
    (DEFAULT_SYNTAX.to_string(), SyntaxSource::Default)
}

/// Whether `name` is one this build has a definition for.
///
/// A `custom-…` name is "known" whether or not the **file** is there: the
/// schema cannot look at the disk, and the window says what is missing rather
/// than colouring nothing in silence.
pub fn is_known(name: &str) -> bool {
    SYNTAX_NAMES.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bookmark_wins_over_the_settings() {
        let (name, source) = effective_syntax(Some("cisco"), Some("perl"));
        assert_eq!(name, "perl");
        assert_eq!(source, SyntaxSource::Bookmark);
    }

    #[test]
    fn the_settings_win_over_the_default() {
        let (name, source) = effective_syntax(Some("cisco"), None);
        assert_eq!(name, "cisco");
        assert_eq!(source, SyntaxSource::Settings);
    }

    #[test]
    fn the_default_is_in_force_when_nobody_said_anything() {
        let (name, source) = effective_syntax(None, None);
        assert_eq!(name, DEFAULT_SYNTAX);
        assert_eq!(source, SyntaxSource::Default);
    }

    #[test]
    fn the_sources_print_their_names() {
        assert_eq!(SyntaxSource::Default.as_str(), "default");
        assert_eq!(SyntaxSource::Settings.as_str(), "settings");
        assert_eq!(SyntaxSource::Bookmark.as_str(), "bookmark");
    }

    #[test]
    fn the_known_names_are_the_built_in_ones_and_the_eight_user_definitions() {
        for name in ["none", "standard", "unix-shell", "cisco", "perl", "sql"] {
            assert!(
                is_known(name),
                "`{name}` should be a definition this build has"
            );
        }
        // The eight **user** definitions: a name the schema accepts whether
        // or not the file is beside the settings.
        for i in 1..=8 {
            assert!(
                is_known(&format!("custom-{i}")),
                "`custom-{i}` should be a definition this build accepts"
            );
        }
        assert!(!is_known("custom-9"), "there are only eight");
        assert!(!is_known(""), "an empty name is not a definition");
    }
}
