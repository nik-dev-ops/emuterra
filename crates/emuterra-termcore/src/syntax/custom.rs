//! The eight **user** definitions — `custom-1`…`custom-8` — and the files
//! they live in.
//!
//! ## What a custom definition **is**
//!
//! A definition is **one `.msyn` file**, named after the slot it fills
//! (`custom-3.msyn`), in a `syntax/` directory **beside** `settings.toml`.
//!
//! One file per definition, and the file's name is the slot's name, for two
//! reasons: a person who opens the directory knows which file is which without a
//! table anywhere, and **the import is a file copy**.
//!
//! ## What this module is **not**
//!
//! It does not know **where** the directory is.
//!
//! It does not write anything either. `write_atomic` is `emuterra-fsutil`'s job,
//! and the caller that owns the file owns the write.

use std::path::{Path, PathBuf};

use super::presets::parse_msyn;
use super::SyntaxDef;
use super::SyntaxError;

/// The eight **user** definitions, in the usual order.
///
/// They are **not** presets: a preset is built into the binary, and a custom
/// definition is a file on the person's disk.
pub const CUSTOM_NAMES: [&str; 8] = [
    "custom-1", "custom-2", "custom-3", "custom-4", "custom-5", "custom-6", "custom-7", "custom-8",
];

/// The file a custom definition lives in, or `None` when the name is not one
/// of the eight.
///
/// `custom-3` → `custom-3.msyn`. The name **is** the file name, so a person
/// who looks in the `syntax/` directory knows which file is which without a
/// table anywhere.
pub fn file_name(name: &str) -> Option<String> {
    CUSTOM_NAMES
        .iter()
        .find(|n| **n == name)
        .map(|n| format!("{n}.msyn"))
}

/// The path of a custom definition's file inside `dir`.
pub fn path_of(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    file_name(name).map(|f| dir.join(f))
}

/// Why a custom definition could not be used.
///
/// **Three faults and not one**, because they are three different things a
/// person can do about them: a name that is not a slot is a typo, an empty
/// slot is a definition that has not been written yet, and a file that does
/// not parse is a file that has to be fixed.
///
/// The broken case carries the parser's own [`SyntaxError`], so the message
/// names the **key** and quotes the **entry** — "the file does not parse" sends
/// a reader to the file, and the key sends them to the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomError {
    /// The name is not one of the eight.
    NotCustom(String),
    /// The slot is empty — there is no such file.
    Missing(PathBuf),
    /// The file is there and cannot be read.
    Unreadable { path: PathBuf, reason: String },
    /// The file is there and does not parse.
    Broken(SyntaxError),
}

impl std::fmt::Display for CustomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CustomError::NotCustom(name) => write!(
                f,
                "`{name}` is not one of the eight user definitions: {}",
                CUSTOM_NAMES.join(", ")
            ),
            CustomError::Missing(path) => {
                write!(f, "there is no definition file at {}", path.display())
            }
            CustomError::Unreadable { path, reason } => {
                write!(f, "{} cannot be read: {reason}", path.display())
            }
            CustomError::Broken(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CustomError {}

/// Read the definition called `name` out of `dir`.
///
/// The faults are [`CustomError`]'s, and each one says what a person can do
/// about it.
pub fn load(dir: &Path, name: &str) -> Result<SyntaxDef, CustomError> {
    let Some(path) = path_of(dir, name) else {
        return Err(CustomError::NotCustom(name.to_string()));
    };
    if !path.is_file() {
        return Err(CustomError::Missing(path));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| CustomError::Unreadable {
        path: path.clone(),
        reason: e.to_string(),
    })?;
    parse_msyn(&text).map_err(CustomError::Broken)
}

/// The custom definitions **that are there**, in the order of the eight.
///
/// A slot with no file is **not** an error: it is an empty slot, and the
/// submenu shows the ones a person has.
///
/// The list is the **names**, not the definitions: loading and compiling eight
/// definitions to draw a menu is a cost the menu does not need, and a broken
/// file must not take the menu down with it.
pub fn present(dir: &Path) -> Vec<String> {
    CUSTOM_NAMES
        .iter()
        .filter(|name| path_of(dir, name).is_some_and(|p| p.is_file()))
        .map(|name| (*name).to_string())
        .collect()
}

/// The **label** of a custom definition: the `Name=` its own file carries.
///
/// `None` when there is **no definition to name**: no file at all, or a file
/// that does not parse — a broken file has a slot but no name.
///
/// ## Why it is **one** function
///
/// Because a definition has **one** name, and two places show it: the
/// window's right-click submenu and `emt syntax ls`. Two places that
/// spelled the name out separately were two places that could disagree about
/// what a definition is called — and the built-in presets did disagree: the
/// submenu said "Standard keywords" and the listing said "standard".
///
/// The **fallback** is each front-end's own business: the submenu draws the
/// slot's name, because a row needs a label, and the listing leaves the
/// column empty and prints the reason beside it.
pub fn label(dir: &Path, name: &str) -> Option<String> {
    load(dir, name).ok().map(|def| def.name)
}
