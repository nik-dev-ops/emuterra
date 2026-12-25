//! The **profile file** — `ai.toml` — and the profiles it holds.
//!
//! The file is **not** `settings.toml`: the settings file is the schema's
//! (one key per row, generated documentation, `emt config set`), and
//! `ai.toml` is the profile file. They live in the same directory and are
//! read by different code.
//!
//! The consequence that matters: **a profile's endpoint is a URL the program
//! will send a key to**, so the endpoint is part of the trust decision and
//! not a convenience.
//!
//! ## One shape
//!
//! Every profile is a `[[profiles.<name>]]` table. One shape fixes it.
//!
//! ## The model's name is data
//!
//! The model id lives in the **file**, never in the code: a new model is an
//! edit of the file and not a release. The template this crate ships is
//! `templates/ai.toml`, and it is **outside** `src/` — so a grep of `src/`
//! for a model id finds nothing, and the test says so.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use emuterra_session::defaults;
use serde::Deserialize;

/// The name of the settings key that says which profile is in force.
pub const PROFILE_KEY: &str = "ai.profile";

/// One profile — what a provider, a model and an endpoint are.
///
/// Every one of them is **data**: the crate holds no model id, no endpoint
/// and no provider's own default, because the file holds them (and the
/// provider's own default is the provider's business, in the provider's own
/// module).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Profile {
    /// `anthropic`, `openai` or `custom` — the protocol the endpoint speaks.
    pub provider: String,
    /// The model's id, **as the provider names it**.
    pub model: String,
    /// The endpoint. **Empty** means "the provider's own default", and the
    /// provider's module is where that default lives.
    #[serde(default)]
    pub endpoint: String,
    /// The **reference** to the key in the keychain — never the key itself.
    /// An empty reference is a **local** profile: a server on this machine
    /// that asks for no key.
    #[serde(default)]
    pub api_key_ref: String,
    /// The answer's ceiling, in tokens. `None` = the provider's own.
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// The sampling temperature. `None` = the provider's own.
    #[serde(default)]
    pub temperature: Option<f32>,
    /// Whether the answer is streamed. **On** by default: the tokens are
    /// printed into the overlay panel as they arrive.
    #[serde(default = "stream_is_on_by_default")]
    pub stream: bool,
    /// How much of the model's context the profile may fill. `None` = the
    /// provider's own.
    #[serde(default)]
    pub context_window: Option<u64>,
    /// Whether this profile may carry an **image**. Off by default.
    #[serde(default)]
    pub vision: bool,
}

fn stream_is_on_by_default() -> bool {
    true
}

impl Profile {
    /// **A local profile**: one that asks for no key.
    ///
    /// A local server (Ollama, vLLM, LM Studio, llama.cpp, OpenRouter, Groq,
    /// Together) is a normal thing to point the assistant at, and it does not
    /// ask for a key. The rule is the **empty reference**, so a profile that
    /// names a key is never mistaken for a local one.
    pub fn is_local(&self) -> bool {
        self.api_key_ref.trim().is_empty()
    }

    /// The field a profile **cannot do without**, when it lacks one.
    ///
    /// A profile names a **protocol** and a **model**; without them there is
    /// nothing to call, and the refusal belongs here — where the profile is
    /// read — and not in the provider's answer, where a person sees an
    /// error from somebody else's server.
    pub fn missing_field(&self) -> Option<&'static str> {
        if self.provider.trim().is_empty() {
            Some("provider")
        } else if self.model.trim().is_empty() {
            Some("model")
        } else {
            None
        }
    }
}

/// The file, as it is on disk.
///
/// The shape is a map of **name → a list of tables**, because
/// `[[profiles.<name>]]` is an array of tables in TOML. A list of one is the
/// normal case; a list of two is a file that names the same profile twice,
/// and that is refused rather than resolved by an order.
#[derive(Debug, Deserialize)]
struct ProfileFile {
    #[serde(default)]
    profiles: BTreeMap<String, Vec<Profile>>,
}

/// Everything that can go wrong with the profile file.
///
/// The variants are **facts** and not sentences: a caller decides what to do
/// with each one, and the sentences are only for a person.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileError {
    /// The file is there and cannot be read.
    Unreadable { path: PathBuf, error: String },
    /// The file does not parse. The **line** is the one the parser stopped at,
    /// when the parser knows it.
    Parse {
        path: PathBuf,
        line: Option<usize>,
        message: String,
    },
    /// The file names the same profile twice.
    Duplicate { path: PathBuf, name: String },
    /// The profile lacks a field it cannot do without.
    Incomplete {
        path: PathBuf,
        name: String,
        field: &'static str,
    },
    /// The name is not one the file holds.
    Unknown {
        path: Option<PathBuf>,
        name: String,
        known: Vec<String>,
    },
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { path, error } => {
                write!(f, "{} could not be read: {error}", path.display())
            }
            Self::Parse {
                path,
                line: Some(line),
                message,
            } => write!(f, "{}:{line}: {message}", path.display()),
            Self::Parse {
                path,
                line: None,
                message,
            } => write!(f, "{}: {message}", path.display()),
            Self::Duplicate { path, name } => write!(
                f,
                "{}: the profile '{name}' is named more than once",
                path.display()
            ),
            Self::Incomplete { path, name, field } => {
                write!(f, "{}: the profile '{name}' has no {field}", path.display())
            }
            Self::Unknown { path, name, known } => {
                let where_ = match path {
                    Some(path) => path.display().to_string(),
                    None => "the profile file".to_string(),
                };
                if known.is_empty() {
                    write!(f, "{where_}: there is no profile named '{name}'")
                } else {
                    write!(
                        f,
                        "{where_}: there is no profile named '{name}'; the profiles it holds are: {}",
                        known.join(", ")
                    )
                }
            }
        }
    }
}

impl std::error::Error for ProfileError {}

/// The set of profiles a file holds.
///
/// A **missing file is an empty set and not an error**: "a key is never asked
/// for if the user does not use AI", and a program that treats a missing file
/// as a fault is a program that cannot be started by a person who does not
/// use AI.
#[derive(Debug, Clone, Default)]
pub struct ProfileSet {
    /// The profiles the settings' enum names — the **selectable** ones.
    profiles: BTreeMap<String, Profile>,
    /// The profiles the settings' enum does **not** name. They are ignored,
    /// and `notes` says so.
    ignored: Vec<String>,
    /// The fault the file carries, when it carries one.
    error: Option<ProfileError>,
    /// Where the set was read from.
    path: Option<PathBuf>,
}

impl ProfileSet {
    /// An empty set — no file, no profiles, no fault.
    pub fn empty() -> ProfileSet {
        ProfileSet::default()
    }

    /// **Reads the file.**
    ///
    /// A file that is not there is an **empty set**: no profiles, no fault.
    /// A file that does not parse is a set with **no profiles and a fault** —
    /// the fault is what `error` and `active` report, so a caller cannot
    /// mistake a broken file for a file with nothing in it.
    pub fn load(path: &Path) -> ProfileSet {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            // The file is not there: the person does not use AI. **Not** an
            // error — the program's rule is that a key is never asked for if
            // the person does not use AI.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return ProfileSet {
                    path: Some(path.to_path_buf()),
                    ..ProfileSet::default()
                }
            }
            Err(e) => {
                return ProfileSet {
                    error: Some(ProfileError::Unreadable {
                        path: path.to_path_buf(),
                        error: e.to_string(),
                    }),
                    path: Some(path.to_path_buf()),
                    ..ProfileSet::default()
                }
            }
        };

        let file: ProfileFile = match toml::from_str(&text) {
            Ok(file) => file,
            Err(e) => {
                let line = e.span().map(|span| line_of(&text, span.start));
                return ProfileSet {
                    error: Some(ProfileError::Parse {
                        path: path.to_path_buf(),
                        line,
                        message: e.message().to_string(),
                    }),
                    path: Some(path.to_path_buf()),
                    ..ProfileSet::default()
                };
            }
        };

        let mut profiles = BTreeMap::new();
        let mut ignored = Vec::new();
        for (name, entries) in file.profiles {
            if entries.len() > 1 {
                return ProfileSet {
                    error: Some(ProfileError::Duplicate {
                        path: path.to_path_buf(),
                        name: name.clone(),
                    }),
                    path: Some(path.to_path_buf()),
                    ..ProfileSet::default()
                };
            }
            let Some(profile) = entries.into_iter().next() else {
                // An empty list: `[[profiles.default]]` with no table under
                // it cannot be written in TOML, so this is only reachable
                // through a hand-built value. It is ignored, not an error.
                continue;
            };
            if is_selectable(&name) {
                if let Some(field) = profile.missing_field() {
                    return ProfileSet {
                        error: Some(ProfileError::Incomplete {
                            path: path.to_path_buf(),
                            name: name.clone(),
                            field,
                        }),
                        path: Some(path.to_path_buf()),
                        ..ProfileSet::default()
                    };
                }
                profiles.insert(name, profile);
            } else {
                ignored.push(name);
            }
        }
        ignored.sort();

        ProfileSet {
            profiles,
            ignored,
            error: None,
            path: Some(path.to_path_buf()),
        }
    }

    /// The **names** the set holds — the selectable ones, in order.
    pub fn names(&self) -> Vec<&str> {
        self.profiles.keys().map(String::as_str).collect()
    }

    /// The profile with that name, if the set holds it.
    pub fn get(&self, name: &str) -> Option<&Profile> {
        self.profiles.get(name)
    }

    /// **The profile in force.**
    ///
    /// A name the file does not hold is refused, and the refusal **names the
    /// profiles it does hold** — a person who typed a name needs to see what
    /// the alternatives are.
    pub fn active(&self, name: &str) -> Result<&Profile, ProfileError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        self.profiles
            .get(name)
            .ok_or_else(|| ProfileError::Unknown {
                path: self.path.clone(),
                name: name.to_string(),
                known: self.names().iter().map(|n| n.to_string()).collect(),
            })
    }

    /// The fault the file carries, when it carries one.
    pub fn error(&self) -> Option<&ProfileError> {
        self.error.as_ref()
    }

    /// Whether the set holds nothing at all.
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    /// Where the set was read from.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// **The notes about the profiles that are ignored.**
    ///
    /// A file may hold more profiles than the settings' enum names, and the
    /// ones the enum does not name are **ignored with a note** — they are not
    /// an error, because a file with a profile the settings do not select is a
    /// normal thing to have.
    pub fn notes(&self) -> Vec<String> {
        self.ignored
            .iter()
            .map(|name| {
                format!(
                    "the profile '{name}' is not named by the {PROFILE_KEY} setting and is ignored (the names are: {})",
                    selectable_names().unwrap_or(&[]).join(", ")
                )
            })
            .collect()
    }
}

/// The names the settings' enum names — the **selectable** ones.
///
/// The list is read out of the **schema** and not written out here: the
/// schema is the one place a settings value's allowed names live, and a
/// copy of the list in this crate is a list that rots. `None` means the
/// schema has no such row, and then **nothing** is ignored — a missing row
/// must not make every profile disappear.
fn selectable_names() -> Option<&'static [&'static str]> {
    defaults::spec_for(PROFILE_KEY).and_then(|spec| spec.allowed)
}

/// Whether a profile of that name may be selected.
fn is_selectable(name: &str) -> bool {
    match selectable_names() {
        Some(names) => names.contains(&name),
        None => true,
    }
}

/// The line a byte offset is on — **one-based**, the way a person counts.
fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_an_empty_set_and_not_an_error() {
        let set = ProfileSet::load(Path::new("/nonexistent/ai.toml"));
        assert!(set.is_empty());
        assert!(set.error().is_none());
    }

    #[test]
    fn the_line_of_an_offset_is_one_based() {
        assert_eq!(line_of("a\nb\nc", 0), 1);
        assert_eq!(line_of("a\nb\nc", 2), 2);
        assert_eq!(line_of("a\nb\nc", 4), 3);
    }
}
