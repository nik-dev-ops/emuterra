use std::path::PathBuf;

/// The attribute of one row: `file` is the file the row was read from, `line`
/// is the 1-based physical line, `block` is the name of the `Host`/`Match` block
/// in which the row stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub file: PathBuf,
    pub line: u32,
    pub block: String,
}

impl Origin {
    pub fn memory(line: u32) -> Self {
        Self {
            file: PathBuf::from("<memory>"),
            line,
            block: String::new(),
        }
    }
}

/// A problem found while reading the configuration. The parser carries on —
/// the diagnostics are collected and listed to the user, they never abort the
/// parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diagnostic {
    UnterminatedQuote {
        file: PathBuf,
        line: u32,
    },
    UnknownDirective {
        file: PathBuf,
        line: u32,
        name: String,
    },
    BadValue {
        file: PathBuf,
        line: u32,
        directive: String,
        value: String,
        expected: &'static str,
    },
    /// An `Include` whose pattern matches no file.
    MissingInclude {
        file: PathBuf,
        line: u32,
        pattern: String,
    },
    IncludeCycle {
        path: PathBuf,
    },
    /// Separate from `IncludeCycle` **on purpose**: a cycle is a file that
    /// includes itself, while crossing the depth limit is a chain
    /// `a → b → c → …`. Those are two different messages for the user and two
    /// different fixes (`find`, or a shorter `Include` path). Both cases used to
    /// be reported as `IncludeCycle`, which is false and lost the reason.
    IncludeDepth {
        path: PathBuf,
        limit: usize,
    },
    /// A condition the parser understands and `resolve` does not judge — e.g.
    /// `exec`.
    ///
    /// It carries the **real** place of origin. It used to carry only
    /// `condition`, so the CLI had to invent `file = "Match"` and `line = 0` in
    /// the JSON output: the fields of the contract for scripts claimed a file
    /// that does not exist and a line that was nowhere.
    UnsupportedMatch {
        file: PathBuf,
        line: u32,
        condition: String,
    },
    UnreadableFile {
        path: PathBuf,
        error: String,
    },
    EmptyPattern {
        file: PathBuf,
        line: u32,
    },
    /// A method of `PreferredAuthentications` that this build does **not**
    /// implement — `gssapi-with-mic` or `hostbased`.
    ///
    /// ## Why the method is named and not only dropped
    ///
    /// Because a method that is ignored in silence is a method the person
    /// believes is in force: the config says "try this one first", the client
    /// tries the others, and the connection fails with no word about the one
    /// that was asked for. The same rule the unsupported **directives** follow:
    /// what this build does not do is **said**.
    UnsupportedAuthMethod {
        file: PathBuf,
        line: u32,
        /// The method's name, as the config wrote it.
        method: String,
    },
}
