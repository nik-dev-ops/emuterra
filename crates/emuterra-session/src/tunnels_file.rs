//! The **tunnels file** — `tunnels.toml`, the ad-hoc tunnels.
//!
//! ## The tunnels live in two places with one shape
//!
//! A bookmark's `[[bookmark.tunnels]]` and this file, beside `bookmarks.toml`,
//! are **the same thing**: both are deserialised into
//! [`crate::bookmarks::TunnelSpec`], so the file format is written once and a
//! tunnel means the same thing whether it rides a bookmark or stands on its
//! own. A second type for the ad-hoc tunnels would be a second answer to "what
//! is a tunnel", and the two answers would drift.
//!
//! ## Why a file of its own and not a table in `bookmarks.toml`
//!
//! Because an ad-hoc tunnel has **no bookmark**: it is a forward the person
//! wants *now*, with no session of its own to hang from, and putting it in the
//! bookmarks file would give it a name in the sidebar it does not have. The
//! bookmarks file is the person's list of **sessions**; this file is the
//! person's list of **forwards**.
//!
//! ## The rules
//!
//! * A **missing** file is no tunnels — not a fault. A program that has never
//!   raised a tunnel has no file, and that is not an error.
//! * A file that **does not parse** is **set aside**, never deleted:
//!   a name of its own — the file's name with a `.bad-<timestamp>` suffix. The
//!   bytes may be the only copy of a forward somebody wrote, and the error
//!   names the new name.
//! * A file of **another schema** is refused **with its number** and left
//!   where it is — a newer program may read it.
//! * The write is **atomic** and **`0600`**, through `emuterra-fsutil`'s own
//!   writer: the same writer `settings.toml`, `bookmarks.toml` and
//!   `layout.toml` use, because a temporary file and a permission are a
//!   **contract about how a file is written** and not a decision each writer
//!   makes.
//! * The read-modify-write is **one lock**: two writers that read the same
//!   image and both write their own would silently delete one another's
//!   change.
//!
//! ## What is in the file
//!
//! `exit_on_failure`, `gateway_ports` and `socks_user`. All three are
//! `serde(default)`, so every file written before them still parses — the same
//! rule the bookmarks file follows for a key a newer version added.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bookmarks::TunnelSpec;

/// The name of the tunnels file, beside `bookmarks.toml`.
pub const FILE_NAME: &str = "tunnels.toml";

/// The schema this build reads and writes.
pub const SCHEMA: u32 = 1;

/// The whole `tunnels.toml` as a document.
///
/// The three parts are kept **separately**, for the same reason they are in
/// `bookmarks.toml`: the version mark and the keys this version does not know
/// live in the same document as the tunnels, and a write that dropped them
/// would be a write out of nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunnelsFile {
    /// The schema of the file — [`SCHEMA`] for this build.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// The tunnels, in the order they are in the file.
    ///
    /// The table is `[[tunnel]]`, the same spelling a bookmark's tunnels have
    /// inside `bookmarks.toml`.
    #[serde(default, rename = "tunnel", skip_serializing_if = "Vec::is_empty")]
    pub tunnel: Vec<TunnelSpec>,
    /// The keys this version does not know, kept as they are.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

fn default_schema() -> u32 {
    SCHEMA
}

impl Default for TunnelsFile {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            tunnel: Vec::new(),
            passthrough: BTreeMap::new(),
        }
    }
}

/// What went wrong with the tunnels file.
#[derive(Debug)]
pub enum TunnelsFileError {
    /// The file could not be read or written.
    Io {
        /// What was being done.
        op: &'static str,
        /// The file it was being done to.
        path: PathBuf,
        /// What the system answered.
        source: io::Error,
    },
    /// The file does not parse — and it has been **set aside**.
    Parse {
        /// Where the file is now (the set-aside name).
        path: PathBuf,
        /// What the parser said.
        detail: String,
    },
    /// The file is of another schema — and it is **not** guessed at.
    Schema {
        /// The file.
        path: PathBuf,
        /// The schema it carries.
        found: u32,
    },
}

impl fmt::Display for TunnelsFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TunnelsFileError::Io { op, path, source } => {
                write!(f, "{op} {}: {source}", path.display())
            }
            TunnelsFileError::Parse { path, detail } => write!(
                f,
                "the tunnels file {} does not parse: {detail}",
                path.display()
            ),
            TunnelsFileError::Schema { path, found } => write!(
                f,
                "the tunnels file {} has schema {found}, and this build reads schema {SCHEMA}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for TunnelsFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TunnelsFileError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The store of the ad-hoc tunnels — `tunnels.toml`.
///
/// The shape is the shape of [`crate::bookmarks::BookmarkStore`] and of
/// [`crate::presets::PresetStore`]: an exclusive lock around the whole
/// read-modify-write, an atomic publication and a file that cannot be read
/// set aside rather than deleted.
pub struct TunnelStore {
    /// The file the tunnels are in.
    pub path: PathBuf,
    /// The path of `settings.toml` from which the lock policy is read.
    ///
    /// A **path** and not a `Settings`: the values are read fresh before every
    /// write, so a change to `settings.toml` applies to the next write without
    /// recreating the store — the same arrangement as `BookmarkStore`.
    pub settings_path: PathBuf,
}

impl TunnelStore {
    /// A store over a path whose lock policy comes from the **environment's**
    /// settings file.
    ///
    /// It is the only constructor that reads the environment, and it is kept
    /// for the same reason `BookmarkStore::new` is: a caller that knows only
    /// the path of the file. The tests use `with_settings`, because `new`
    /// would read the real developer's settings and the lock policy would
    /// depend on what the user has on the machine.
    pub fn new(path: PathBuf) -> Self {
        Self::with_settings(path, crate::paths::Paths::resolve().settings_file())
    }

    /// A store over a path, with the lock policy read from an **explicit**
    /// settings path.
    pub fn with_settings(path: PathBuf, settings_path: PathBuf) -> Self {
        Self {
            path,
            settings_path,
        }
    }

    /// The settings that govern this store, read **fresh**.
    ///
    /// A damaged `settings.toml` gives the schema's default values: this file
    /// is written, and a broken settings file must not make it unwritable. The
    /// same asymmetry as in `BookmarkStore`, and for the same reason.
    fn settings(&self) -> crate::Settings {
        crate::Settings::load(&self.settings_path).unwrap_or_default()
    }

    /// Every tunnel, in the order they are in the file.
    pub fn tunnels(&self) -> Result<Vec<TunnelSpec>, TunnelsFileError> {
        Ok(self.read()?.tunnel)
    }

    /// The tunnel of that name, if there is one.
    pub fn tunnel(&self, name: &str) -> Result<Option<TunnelSpec>, TunnelsFileError> {
        Ok(self.read()?.tunnel.into_iter().find(|t| t.name == name))
    }

    /// Saves a tunnel — a tunnel of that name is **replaced**.
    ///
    /// The whole read-modify-write is under one lock, so two writers cannot
    /// delete one another's change.
    pub fn save_tunnel(&self, tunnel: TunnelSpec) -> Result<Vec<TunnelSpec>, TunnelsFileError> {
        let file = self.locked_edit(|file| {
            match file.tunnel.iter_mut().find(|t| t.name == tunnel.name) {
                Some(slot) => *slot = tunnel,
                None => file.tunnel.push(tunnel),
            }
        })?;
        Ok(file.tunnel)
    }

    /// Writes the **order** of the tunnels.
    ///
    /// The names are the order the person arranged the rows in — the panel's
    /// own order, which is **not** the manager's. The file's own order is
    /// the arrangement: the file is a list, and a list has an order.
    ///
    /// A name the file does not hold is **ignored**: the file is the fact,
    /// and a name that is not in it is not a tunnel. A tunnel the order does
    /// not name keeps its own place **after** the ones the order does name —
    /// a reorder that dropped a tunnel nobody had mentioned would be a
    /// reorder that lost a tunnel.
    pub fn save_order(&self, names: &[String]) -> Result<Vec<TunnelSpec>, TunnelsFileError> {
        let file = self.locked_edit(|file| {
            let mut ordered: Vec<TunnelSpec> = Vec::with_capacity(file.tunnel.len());
            for name in names {
                if let Some(at) = file.tunnel.iter().position(|t| &t.name == name) {
                    ordered.push(file.tunnel.remove(at));
                }
            }
            // The tunnels the order did not name keep their own order.
            ordered.append(&mut file.tunnel);
            file.tunnel = ordered;
        })?;
        Ok(file.tunnel)
    }

    /// Restores a removed tunnel without replacing a same-name entry created since deletion.
    pub fn restore_tunnel(&self, tunnel: TunnelSpec) -> Result<bool, TunnelsFileError> {
        let mut restored = false;
        self.locked_edit(|file| {
            if !file.tunnel.iter().any(|item| item.name == tunnel.name) {
                file.tunnel.push(tunnel);
                restored = true;
            }
        })?;
        Ok(restored)
    }

    /// Removes the tunnel of that name.
    ///
    /// A tunnel that is not there is **not** a fault: the file is the fact, and
    /// removing what is not there changed nothing.
    pub fn remove_tunnel(&self, name: &str) -> Result<Vec<TunnelSpec>, TunnelsFileError> {
        let file = self.locked_edit(|file| {
            file.tunnel.retain(|t| t.name != name);
        })?;
        Ok(file.tunnel)
    }

    /// Reads the whole file.
    ///
    /// * a **missing** file is an empty file — there are no tunnels;
    /// * a file that **does not parse** is **set aside**
    ///   (the file's name with a `.bad-<timestamp>` suffix) and the error names
    ///   the new name;
    /// * a file of **another schema** is refused with its number and **left
    ///   where it is**.
    fn read(&self) -> Result<TunnelsFile, TunnelsFileError> {
        if !self.path.exists() {
            return Ok(TunnelsFile::default());
        }
        let text = std::fs::read_to_string(&self.path).map_err(|source| TunnelsFileError::Io {
            op: "cannot read the tunnels file",
            path: self.path.to_path_buf(),
            source,
        })?;
        // The schema is read **before** the file is parsed, for the reason the
        // layout file and the SFTP state file give: a file written by a newer
        // build is of a shape this build does not know, and a parse failure is
        // a file that is set aside — so a merely *newer* file must not be
        // thrown away.
        match schema_of(&text) {
            Some(found) if found != SCHEMA => {
                return Err(TunnelsFileError::Schema {
                    path: self.path.to_path_buf(),
                    found,
                });
            }
            Some(_) => {}
            None => {
                let set_aside = set_aside(&self.path)?;
                return Err(TunnelsFileError::Parse {
                    path: set_aside,
                    detail: "the file has no `schema` line".to_string(),
                });
            }
        }
        let mut file: TunnelsFile = match toml::from_str(&text) {
            Ok(file) => file,
            Err(error) => {
                let set_aside = set_aside(&self.path)?;
                return Err(TunnelsFileError::Parse {
                    path: set_aside,
                    detail: error.to_string(),
                });
            }
        };
        if file.schema != SCHEMA {
            return Err(TunnelsFileError::Schema {
                path: self.path.to_path_buf(),
                found: file.schema,
            });
        }
        file.schema = SCHEMA;
        Ok(file)
    }

    /// Read → change → write, **the whole thing under an exclusive lock**.
    ///
    /// The lock policy comes from `settings.toml` and is read **before** the
    /// lock is acquired, because those values decide how long one waits for it.
    fn locked_edit(
        &self,
        change: impl FnOnce(&mut TunnelsFile),
    ) -> Result<TunnelsFile, TunnelsFileError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent).map_err(|source| TunnelsFileError::Io {
                    op: "cannot create the directory of the tunnels file",
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        let policy = crate::lock_options(&self.settings());
        let _lock = crate::FileLock::acquire_with(&self.path, policy).map_err(|error| {
            TunnelsFileError::Io {
                op: "cannot lock the tunnels file",
                path: self.path.to_path_buf(),
                source: io::Error::other(error.to_string()),
            }
        })?;
        let mut file = self.read()?;
        change(&mut file);
        self.write_atomic(&file)?;
        Ok(file)
    }

    /// A temporary file with the PID in its name and `0600` at creation →
    /// `fsync` → `rename` (`emuterra-fsutil`).
    fn write_atomic(&self, file: &TunnelsFile) -> Result<(), TunnelsFileError> {
        let mut file = file.clone();
        file.schema = SCHEMA;
        let text = toml::to_string_pretty(&file).map_err(|error| TunnelsFileError::Io {
            op: "cannot write the tunnels file",
            path: self.path.to_path_buf(),
            source: io::Error::other(error.to_string()),
        })?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| TunnelsFileError::Io {
                op: "cannot create the directory of the tunnels file",
                path: parent.to_path_buf(),
                source,
            })?;
        }
        emuterra_fsutil::write_atomic_detailed(&self.path, text.as_bytes()).map_err(|source| {
            TunnelsFileError::Io {
                op: "cannot write the tunnels file",
                path: self.path.to_path_buf(),
                source: source.into(),
            }
        })
    }
}

/// The tunnels file **beside** a bookmarks file the caller named.
///
/// A free function and not a second place the answer lives: a command that was
/// given `--bookmarks /somewhere/bookmarks.toml` gets
/// `/somewhere/tunnels.toml`, which is where the person would look for it.
pub fn tunnels_file_beside(bookmarks_file: &Path) -> PathBuf {
    bookmarks_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(FILE_NAME)
}

/// Renames a tunnels file that cannot be used, and returns its **new** name.
///
/// The file is **renamed**, never deleted: the bytes may be the only copy of a
/// forward somebody wrote, and a program that destroys a file it cannot read
/// is a program that loses work.
pub fn set_aside(path: &Path) -> Result<PathBuf, TunnelsFileError> {
    let stamp = crate::sftp_state::stamp_now();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| FILE_NAME.to_string());
    let mut candidate = parent.join(format!("{name}.bad-{stamp}"));
    let mut counter = 1;
    while candidate.exists() {
        candidate = parent.join(format!("{name}.bad-{stamp}-{counter}"));
        counter += 1;
    }
    std::fs::rename(path, &candidate).map_err(|source| TunnelsFileError::Io {
        op: "cannot set the broken tunnels file aside",
        path: path.to_path_buf(),
        source,
    })?;
    Ok(candidate)
}

/// The schema the file's **header** carries, read without parsing the file.
fn schema_of(text: &str) -> Option<u32> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some(rest) = line.strip_prefix("schema") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        return value.trim().parse::<u32>().ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_of_a_header_is_read_without_parsing_the_file() {
        assert_eq!(
            schema_of("schema = 1\n\n[[tunnel]]\nname = \"a\"\n"),
            Some(1)
        );
        assert_eq!(schema_of("[[tunnel]]\nname = \"a\"\nschema = 1\n"), None);
        assert_eq!(schema_of("schema = \"one\"\n"), None);
    }
}
