//! The **copy** and the **paste** of a file pane — the rules the window and
//! the command line share.
//!
//! ## What this is
//!
//! One operation, in three places:
//!
//! * the **Files tab**'s `Ctrl+C` puts the selection's **paths** on the
//!   clipboard, and its `Ctrl+V` puts the clipboard's paths into the pane
//!   the keyboard is in — the same enqueue `F5` makes;
//! * the **command line**'s `emt sftp HOST cp SRC… DST` copies the
//!   entries into a folder on the server.
//!
//! All three are the **same** operation: *copy entries into a destination
//! folder*. So the rule that decides **where** a copied entry lands, and the
//! rule that **refuses** a name that may not become a path component, are
//! **one** set of functions — here — and the window and the command line call
//! them. A second copy of the rule would be a second answer to "where does
//! this file go", and the two answers would drift.
//!
//! ## The security rule, and it is the whole point
//!
//! A name that comes from a **server** or from a **clipboard** is **data**.
//! It is never a command, never a shell word and never a fragment of one:
//!
//! * the name becomes **one component** of a path, and the component is
//!   checked before it is joined — a name that is not a single safe component
//!   is **refused with a reason**, never mangled into something that looks
//!   safe;
//! * the rules are the ones a path has on the machine the name is used on: a
//!   name is never empty, never `.` and never `..`, never holds a separator,
//!   never holds a NUL and never holds a **control character** — the last
//!   because the clipboard's format is one path per line and a newline in a
//!   name would split one path into two;
//! * nothing here builds a **command line**. There is no shell in this
//!   module and no way to reach one, so a name like `a&calc.exe` is carried
//!   **verbatim** as a path component and is never interpreted.
//!
//! The refusals are **kept**, not flattened: a person who copies five files
//! and one of them cannot be copied is told which one and why.

/// One copy: the path the bytes are read from and the path they are written
/// to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyPair {
    /// The path the bytes are read from.
    pub source: String,
    /// The path the bytes are written to.
    pub destination: String,
}

/// What a copy or a paste **decided**.
///
/// The two halves are the two answers a person needs: the pairs that will be
/// done, and the names that were refused and why.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CopyPlan {
    /// The copies that will be done.
    pub pairs: Vec<CopyPair>,
    /// The sentences that say why a name was refused.
    pub refusals: Vec<String>,
}

impl CopyPlan {
    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// How many copies the plan holds.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    /// The **sources** of the plan — the paths the bytes are read from.
    ///
    /// For a **copy** (the selection that goes on the clipboard) the source
    /// and the destination are the same path: a copy has no destination yet,
    /// and the **paste** is what decides where the bytes land.
    pub fn paths(&self) -> Vec<String> {
        self.pairs.iter().map(|pair| pair.source.clone()).collect()
    }

    /// The sentences of the refusals, joined — for a status line.
    pub fn refusal_note(&self) -> Option<String> {
        if self.refusals.is_empty() {
            None
        } else {
            Some(self.refusals.join("; "))
        }
    }
}

/// The text the **copy** puts on the clipboard: one path per line.
///
/// The lines are separated by `\n` and **not** by `\r\n`: the text is read
/// back by this program and by other file managers, and a carriage return
/// would be part of a name on a Unix machine.
///
/// The paths are **not** quoted and **not** escaped. A path is a path, and a
/// program that escapes it would hand back a name that is not the name.
pub fn clipboard_text(paths: &[String]) -> String {
    paths.join("\n")
}

/// The paths a **clipboard** holds.
///
/// One path per line, the empty lines dropped and the **carriage returns**
/// removed — a clipboard written on Windows carries them, and a path with a
/// `\r` at its end is a path that does not exist.
///
/// The lines are **not** unquoted and **not** unescaped: a name is a name,
/// and a program that tried to read a shell's quoting out of a path would
/// invent names nobody has.
pub fn parse_clipboard(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.trim_end_matches('\r'))
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect()
}

/// Whether a name may be used as **one component** of a path.
///
/// The rules are the ones a path has on the machine the name is used on:
///
/// * a name is never empty, never `.` and never `..` — the two of them mean
///   "here" and "the folder above", and a **server** is not this program and
///   may send either;
/// * a name never holds a **separator** — `/` on every machine, and `\` on
///   Windows, where it is a separator too;
/// * a name never holds a **NUL**, which no path can carry;
/// * a name never holds a **control character** — and that includes the
///   newline, because the clipboard's format is one path per line and a name
///   with a newline in it would be read back as two paths.
///
/// The `\` is refused **only on Windows**, because on Unix it is an ordinary
/// character of an ordinary name and refusing it would refuse a file that is
/// really there.
pub fn is_safe_component(name: &str) -> bool {
    is_safe_component_for(name, emuterra_sshfs::NameTarget::ThisMachine)
}

/// [`is_safe_component`] for a named target machine (the tests use it to
/// check the Windows rules on every platform). The reserved-name, `:`,
/// trailing dot/space rules come from `emuterra_sshfs::local_name_problem`.
pub fn is_safe_component_for(name: &str, target: emuterra_sshfs::NameTarget) -> bool {
    if emuterra_sshfs::local_name_problem(name.as_bytes(), target).is_some() {
        return false;
    }
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.contains('/') || name.contains('\0') {
        return false;
    }
    if name.chars().any(|character| character.is_control()) {
        return false;
    }
    if cfg!(windows) && name.contains('\\') {
        return false;
    }
    true
}

/// The **name** of a path — its last component.
///
/// `None` when the path has no name at all (`"/"`), or when its last
/// component is not a safe one: a name that cannot be a component cannot
/// become a destination either.
pub fn name_of(path: &str) -> Option<&str> {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    let name = match trimmed.rfind(['/', '\\']) {
        Some(index) => &trimmed[index + 1..],
        None => trimmed,
    };
    if is_safe_component(name) {
        Some(name)
    } else {
        None
    }
}

/// The **destination** of a copy into `directory`.
///
/// The name is checked **before** it is joined, and a name that may not be a
/// component is **refused with a reason** — the reason names the name and
/// the rule, because a refusal a person cannot act on is a refusal they
/// cannot fix.
///
/// The directory is used as it is: it is the folder a person named, and the
/// name is the only thing this function adds to it.
pub fn destination_path(directory: &str, name: &str) -> Result<String, CopyError> {
    if !is_safe_component(name) {
        return Err(CopyError::RefusedName(name.to_string()));
    }
    Ok(join(directory, name))
}

/// The path a **folder** lands in when it is copied into a **folder**.
///
/// The rule is the one of a file manager, and it has two answers:
///
/// * the destination's own name is **not** the folder's name — the tree's
///   root is the folder's name **under** the destination, the way `scp -r`
///   puts a folder into a folder;
/// * the destination's own name **is** the folder's name — the tree's root
///   is the destination **itself**, and the two sets of contents are
///   **merged**: the files that are only in the source are added,
///   the files that are on **both** sides follow the person's own conflict
///   choice, and nothing on the target is removed.
///
/// A name that may not be a path component is **refused with a reason** —
/// the rule of [`destination_path`].
pub fn tree_destination(destination: &str, name: &str) -> Result<String, CopyError> {
    if name_of(destination) == Some(name) {
        return Ok(destination.to_string());
    }
    destination_path(destination, name)
}

/// The paths of a **selection** — the copy.
///
/// The names are the pane's own, and they come from a server; the ones that
/// may not be a path component are **refused with a reason** and the rest
/// are carried.
pub fn selection_paths(names: &[String], directory: &str) -> CopyPlan {
    let mut plan = CopyPlan::default();
    for name in names {
        match destination_path(directory, name) {
            Ok(path) => plan.pairs.push(CopyPair {
                source: path.clone(),
                destination: path,
            }),
            Err(reason) => plan.refusals.push(reason.to_string()),
        }
    }
    plan
}

/// The plan of a **paste**: the sources into `directory`.
///
/// The sources are the paths a clipboard held, and the destination of each
/// one is the folder the keyboard is in, with the source's own **name**.
///
/// A source that has no name — or a name that may not be a component — is
/// refused with a reason.
pub fn plan_into(sources: &[String], directory: &str) -> CopyPlan {
    let mut plan = CopyPlan::default();
    for source in sources {
        let Some(name) = name_of(source) else {
            plan.refusals.push(format!(
                "the path {} was refused: it has no name that could be a file",
                source
            ));
            continue;
        };
        match destination_path(directory, name) {
            Ok(destination) => plan.pairs.push(CopyPair {
                source: source.clone(),
                destination,
            }),
            Err(reason) => plan.refusals.push(reason.to_string()),
        }
    }
    plan
}

/// Why a copy destination could not be built.
///
/// It **names** the name and the reason, because a server that sends one is
/// a server a person has to know about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyError {
    /// The name may not become a path component.
    RefusedName(String),
}

impl std::fmt::Display for CopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RefusedName(name) => write!(
                f,
                "the name {name} was refused: a name that becomes a path may not be empty, \n                 `.`, `..`, or hold a separator, a NUL or a control character"
            ),
        }
    }
}

impl std::error::Error for CopyError {}

impl From<CopyError> for String {
    fn from(error: CopyError) -> Self {
        error.to_string()
    }
}

/// A directory and a name, joined.
///
/// The separator is `/` on every machine: the remote paths are Unix paths
/// and the local ones accept it too, and a path that mixes the two
/// separators is a path every machine reads.
fn join(directory: &str, name: &str) -> String {
    if directory.is_empty() {
        return name.to_string();
    }
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

#[cfg(test)]
mod tests {
    /// The Windows rules hold for clipboard names on any platform.
    #[test]
    fn windows_hostile_names_are_not_components() {
        use super::is_safe_component_for;
        use emuterra_sshfs::NameTarget::Windows;
        for name in [
            "C:evil.txt",
            "a:b",
            "NUL",
            "CON.txt",
            "name.",
            "name ",
            "..",
        ] {
            assert!(!is_safe_component_for(name, Windows), "{name}");
        }
        assert!(is_safe_component_for("app.log", Windows));
    }

    use super::*;

    #[test]
    fn a_name_that_may_not_be_a_component_is_refused_and_not_mangled() {
        for name in ["", ".", "..", "a/b", "a\0b", "a\nb", "a\tb"] {
            let refused = destination_path("/srv", name)
                .expect_err("the name is refused")
                .to_string();
            assert!(
                refused.contains("was refused"),
                "the reason says so: {refused}"
            );
            assert!(
                refused.contains(name.trim_end_matches('\0')),
                "the reason names the name: {refused}"
            );
        }
    }

    #[test]
    fn a_name_with_a_shell_character_is_carried_verbatim() {
        // The name is **data**: it becomes one component of a path and it is
        // never a word of a command line.
        let path = destination_path("/srv", "a&calc.exe").expect("the name is safe");
        assert_eq!(path, "/srv/a&calc.exe");
    }

    /// The **merge** rule: a folder lands in the folder of the
    /// **same name**, and the two sets of contents are merged there.
    #[test]
    fn a_folder_lands_in_the_folder_of_the_same_name() {
        assert_eq!(
            tree_destination("/srv", "docs").expect("the name is safe"),
            "/srv/docs",
            "a folder copied into a folder lands under its own name"
        );
        assert_eq!(
            tree_destination("/srv/docs", "docs").expect("the name is safe"),
            "/srv/docs",
            "a folder copied onto the folder of the same name is merged into it"
        );
    }

    #[test]
    fn the_name_of_a_path_is_its_last_component() {
        assert_eq!(name_of("/srv/notes.txt"), Some("notes.txt"));
        assert_eq!(name_of("notes.txt"), Some("notes.txt"));
        assert_eq!(name_of("/srv/dir/"), Some("dir"));
        assert_eq!(name_of("/"), None);
        assert_eq!(name_of("/srv/.."), None);
    }

    #[test]
    fn the_clipboard_holds_one_path_per_line() {
        let text = clipboard_text(&["/srv/a".to_string(), "/srv/b".to_string()]);
        assert_eq!(text, "/srv/a\n/srv/b");
        assert_eq!(
            parse_clipboard(&text),
            vec!["/srv/a".to_string(), "/srv/b".to_string()],
            "the text reads back as the two paths"
        );
    }

    #[test]
    fn a_carriage_return_is_not_part_of_a_name() {
        let text = "/srv/a\r\n/srv/b\r\n";
        assert_eq!(
            parse_clipboard(text),
            vec!["/srv/a".to_string(), "/srv/b".to_string()],
            "the carriage returns are gone"
        );
    }

    #[test]
    fn a_paste_puts_the_sources_into_the_folder() {
        let plan = plan_into(
            &["/srv/a.txt".to_string(), "/home/x/b.txt".to_string()],
            "/dst",
        );
        assert_eq!(plan.pairs.len(), 2);
        assert_eq!(plan.pairs[0].source, "/srv/a.txt");
        assert_eq!(plan.pairs[0].destination, "/dst/a.txt");
        assert_eq!(plan.pairs[1].destination, "/dst/b.txt");
        assert!(plan.refusals.is_empty());
    }
}
