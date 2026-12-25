//! The **serial profiles** — `serial_profiles.toml`, the named serial devices.
//!
//! ## What a profile is, and what it is not
//!
//! A profile names a **device** (`switch-1`, `ups-apc`) and the line settings
//! that device wants. *"that works for 20+ devices that are chosen from a
//! drop-down list"* — a person with twenty consoles does not want to type a
//! port path and a baud rate twenty times, and does not want to remember which
//! switch is 9600 8N1 and which is 115200 8N1.
//!
//! A profile therefore carries a **name**, a **port**, and the **five line
//! settings that may differ between devices** (`baud`, `parity`, `data_bits`,
//! `stop_bits`, `flow`). Every one of the five is an [`Option`], and an absent
//! field means **"the setting decides"** — the value comes from `settings.toml`
//! (`serial.baud`, `serial.parity`, `serial.data_bits`, `serial.stop_bits`,
//! `serial.flow_control`). That is not the same as zero: a profile that says
//! nothing about the baud must not open the port at 0 baud, which is not a
//! speed at all.
//!
//! A profile carries **no** echo, line mode, log or reconnect setting. Those
//! are **how the session behaves**, not **what the device is**, and they live
//! in `settings.toml` for every session at once (`serial.echo`,
//! `serial.line_mode`, `serial.log_enabled`, `serial.log_path`,
//! `serial.log_format` and `serial.auto_reconnect`). A profile that
//! carried them would be a second place the same value can be, and the two
//! would drift.
//!
//!
//! ## The rules
//!
//! * A **missing** file is no profiles — not a fault. A program that has never
//!   saved a profile has no file, and that is not an error.
//! * A file that **does not parse** is **set aside**, never deleted: the same
//!   rule as `tunnels.toml`, `layout.toml` and the SFTP state file. The bytes
//!   may be the only copy of a device's settings, and the error names the new
//!   file.
//! * A file of **another schema** is refused **with its number** and left
//!   where it is — a newer program may read it.
//! * The write is **atomic** and **`0600`**, through `emuterra-fsutil`'s own
//!   writer. A port path is not a secret, but this file sits beside
//!   `bookmarks.toml` and follows its rule rather than inventing a second one.
//! * The read-modify-write is **one lock**, for the reason every other store
//!   of this crate takes one: two writers that read the same image and both
//!   write their own silently delete one another's change.
//! * **Two profiles cannot share a name.** Saving a profile whose name is
//!   already in the file **replaces** that profile; it never adds a second one
//!   beside it with the same name, because the name is how a person chooses a
//!   device from the list and two rows with one name would be a choice that
//!   cannot be made.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::defaults;
use crate::settings::Settings;

/// The name of the profiles file, beside `bookmarks.toml`.
pub const FILE_NAME: &str = "serial_profiles.toml";

/// The schema this build reads and writes.
pub const SCHEMA: u32 = 1;

/// One profile — a named serial device and the line settings it wants.
///
/// Every line setting is an [`Option`], and `None` means **the setting's
/// value**; see the module's header for why that is not the same as zero.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SerialProfile {
    /// The name the person gave the device (`switch-1`).
    pub name: String,
    /// The device — `/dev/ttyUSB0`, `COM3`.
    pub port: String,
    /// `serial.baud` — the speed, when the profile has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baud: Option<u32>,
    /// `serial.parity` — `none`, `even` or `odd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parity: Option<String>,
    /// `serial.data_bits` — five to eight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_bits: Option<u8>,
    /// `serial.stop_bits` — one or two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_bits: Option<u8>,
    /// `serial.flow_control` — `none`, `rts/cts` or `xon/xoff`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// The keys this version does not know, kept as they are.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

impl SerialProfile {
    /// A profile with a name, a port and **no opinion** about the line.
    pub fn new(name: &str, port: &str) -> Self {
        Self {
            name: name.to_string(),
            port: port.to_string(),
            ..SerialProfile::default()
        }
    }

    /// The line settings the profile **really** opens the port with.
    ///
    /// Each of the five is the profile's own value when it has one, and the
    /// **setting's** value when it does not — read out of the [`Settings`]
    /// passed in, so this module holds **no copy of a default**. A number
    /// outside the schema's own range is clamped to it, and a word the schema
    /// does not accept is treated as an absent field: a file written by hand
    /// or by a newer program must not open a line the schema has already
    /// refused.
    pub fn effective(&self, settings: &Settings) -> EffectiveSerialProfile {
        EffectiveSerialProfile {
            name: self.name.clone(),
            port: self.port.clone(),
            baud: number(self.baud.map(i64::from), settings, "serial.baud") as u32,
            parity: word(self.parity.as_deref(), settings, "serial.parity"),
            data_bits: number(self.data_bits.map(i64::from), settings, "serial.data_bits") as u8,
            stop_bits: number(self.stop_bits.map(i64::from), settings, "serial.stop_bits") as u8,
            flow: word(self.flow.as_deref(), settings, "serial.flow_control"),
        }
    }
}

/// The line settings a profile opens its port with: the profile's own where it
/// has them, the settings' where it has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveSerialProfile {
    /// The name of the profile and of the device it names.
    pub name: String,
    /// The device — `/dev/ttyUSB0`, `COM3`.
    pub port: String,
    /// The speed in bits per second.
    pub baud: u32,
    /// The parity bit, as the schema's own word.
    pub parity: String,
    /// The number of data bits.
    pub data_bits: u8,
    /// The number of stop bits.
    pub stop_bits: u8,
    /// The handshake, as the schema's own word.
    pub flow: String,
}

/// A number: the profile's own when it has one, the setting's otherwise, in
/// both cases clamped to the schema's own range.
fn number(own: Option<i64>, settings: &Settings, key: &str) -> i64 {
    let value = own.unwrap_or_else(|| settings.int_or_default(key));
    match defaults::spec_for(key) {
        Some(spec) => {
            let min = spec.min.map(|m| m as i64).unwrap_or(i64::MIN);
            let max = spec.max.map(|m| m as i64).unwrap_or(i64::MAX);
            value.clamp(min, max)
        }
        None => value,
    }
}

/// A word: the profile's own when the schema accepts it, the setting's
/// otherwise.
///
/// The schema's own list is the test, and not a list written here — a word the
/// schema refuses is a word the port must not be opened with, and the list of
/// accepted words lives in `defaults.rs` and nowhere else.
fn word(own: Option<&str>, settings: &Settings, key: &str) -> String {
    let allowed = defaults::spec_for(key)
        .and_then(|spec| spec.allowed)
        .unwrap_or(&[]);
    match own {
        Some(word) if allowed.contains(&word) => word.to_string(),
        _ => settings.str_or_default(key).to_string(),
    }
}

/// The whole `serial_profiles.toml` as a document.
///
/// The parts are kept **separately**, for the reason every other file of this
/// crate keeps them: the version mark and the keys this version does not know
/// live in the same document as the profiles, and a write that dropped them
/// would be a write out of nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SerialProfilesFile {
    /// The schema of the file — [`SCHEMA`] for this build.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// The profiles, in the order they are in the file.
    ///
    /// The table is `[[profile]]`, beside `[[bookmark]]` and `[[tunnel]]`.
    #[serde(default, rename = "profile", skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<SerialProfile>,
    /// The keys this version does not know, kept as they are.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

fn default_schema() -> u32 {
    SCHEMA
}

impl Default for SerialProfilesFile {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            profile: Vec::new(),
            passthrough: BTreeMap::new(),
        }
    }
}

/// What went wrong with the profiles file.
#[derive(Debug)]
pub enum SerialProfileError {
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

impl fmt::Display for SerialProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SerialProfileError::Io { op, path, source } => {
                write!(f, "{op} {}: {source}", path.display())
            }
            SerialProfileError::Parse { path, detail } => write!(
                f,
                "the serial profiles file {} does not parse: {detail}",
                path.display()
            ),
            SerialProfileError::Schema { path, found } => write!(
                f,
                "the serial profiles file {} has schema {found}, and this build reads schema {SCHEMA}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for SerialProfileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SerialProfileError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The store of the serial profiles — `serial_profiles.toml`.
///
/// The shape is the shape of [`crate::tunnels_file::TunnelStore`]: an exclusive
/// lock around the whole read-modify-write, an atomic publication and a file
/// that cannot be read set aside rather than deleted.
pub struct SerialProfileStore {
    /// The file the profiles are in.
    pub path: PathBuf,
    /// The path of `settings.toml` from which the lock policy is read.
    ///
    /// A **path** and not a `Settings`: the values are read fresh before every
    /// write, so a change to `settings.toml` applies to the next write without
    /// recreating the store — the same arrangement as `BookmarkStore`.
    pub settings_path: PathBuf,
}

impl SerialProfileStore {
    /// A store over a path whose lock policy comes from the **environment's**
    /// settings file.
    ///
    /// It is the only constructor that reads the environment, and it is kept
    /// for the same reason `BookmarkStore::new` is: a caller that knows only
    /// the path of the file. The tests use `with_settings`, because `new` would
    /// read the real developer's settings and the lock policy would depend on
    /// what the user has on the machine.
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
    fn settings(&self) -> Settings {
        Settings::load(&self.settings_path).unwrap_or_default()
    }

    /// Every profile, in the order they are in the file.
    pub fn profiles(&self) -> Result<Vec<SerialProfile>, SerialProfileError> {
        Ok(self.read()?.profile)
    }

    /// The profile of that name, if there is one.
    pub fn profile(&self, name: &str) -> Result<Option<SerialProfile>, SerialProfileError> {
        Ok(self.read()?.profile.into_iter().find(|p| p.name == name))
    }

    /// Saves a profile — a profile of that name is **replaced**, never added
    /// beside it.
    ///
    /// The whole read-modify-write is under one lock, so two writers cannot
    /// delete one another's change.
    pub fn save_profile(
        &self,
        profile: SerialProfile,
    ) -> Result<Vec<SerialProfile>, SerialProfileError> {
        let file = self.locked_edit(|file| {
            match file.profile.iter_mut().find(|p| p.name == profile.name) {
                Some(slot) => *slot = profile,
                None => file.profile.push(profile),
            }
        })?;
        Ok(file.profile)
    }

    /// Removes the profile of that name.
    ///
    /// A profile that is not there is **not** a fault: the file is the fact,
    /// and removing what is not there changed nothing.
    pub fn remove_profile(&self, name: &str) -> Result<Vec<SerialProfile>, SerialProfileError> {
        let file = self.locked_edit(|file| {
            file.profile.retain(|p| p.name != name);
        })?;
        Ok(file.profile)
    }

    /// Reads the whole file.
    ///
    /// * a **missing** file is an empty file — there are no profiles;
    /// * a file that **does not parse** is **set aside**
    ///   (the file's name with a `.bad-<timestamp>` suffix) and the error names
    ///   the new name;
    /// * a file of **another schema** is refused with its number and **left
    ///   where it is**.
    fn read(&self) -> Result<SerialProfilesFile, SerialProfileError> {
        if !self.path.exists() {
            return Ok(SerialProfilesFile::default());
        }
        let text =
            std::fs::read_to_string(&self.path).map_err(|source| SerialProfileError::Io {
                op: "cannot read the serial profiles file",
                path: self.path.to_path_buf(),
                source,
            })?;
        // The schema is read **before** the file is parsed, for the reason the
        // tunnels file gives: a file written by a newer build is of a shape
        // this build does not know, and a parse failure is a file that is set
        // aside — so a merely *newer* file must not be thrown away.
        match schema_of(&text) {
            Some(found) if found != SCHEMA => {
                return Err(SerialProfileError::Schema {
                    path: self.path.to_path_buf(),
                    found,
                });
            }
            Some(_) => {}
            None => {
                let set_aside = set_aside(&self.path)?;
                return Err(SerialProfileError::Parse {
                    path: set_aside,
                    detail: "the file has no `schema` line".to_string(),
                });
            }
        }
        let mut file: SerialProfilesFile = match toml::from_str(&text) {
            Ok(file) => file,
            Err(error) => {
                let set_aside = set_aside(&self.path)?;
                return Err(SerialProfileError::Parse {
                    path: set_aside,
                    detail: error.to_string(),
                });
            }
        };
        if file.schema != SCHEMA {
            return Err(SerialProfileError::Schema {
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
        change: impl FnOnce(&mut SerialProfilesFile),
    ) -> Result<SerialProfilesFile, SerialProfileError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent).map_err(|source| SerialProfileError::Io {
                    op: "cannot create the directory of the serial profiles file",
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        let policy = crate::lock_options(&self.settings());
        let _lock = crate::FileLock::acquire_with(&self.path, policy).map_err(|error| {
            SerialProfileError::Io {
                op: "cannot lock the serial profiles file",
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
    fn write_atomic(&self, file: &SerialProfilesFile) -> Result<(), SerialProfileError> {
        let mut file = file.clone();
        file.schema = SCHEMA;
        let text = toml::to_string_pretty(&file).map_err(|error| SerialProfileError::Io {
            op: "cannot write the serial profiles file",
            path: self.path.to_path_buf(),
            source: io::Error::other(error.to_string()),
        })?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| SerialProfileError::Io {
                op: "cannot create the directory of the serial profiles file",
                path: parent.to_path_buf(),
                source,
            })?;
        }
        emuterra_fsutil::write_atomic_detailed(&self.path, text.as_bytes()).map_err(|source| {
            SerialProfileError::Io {
                op: "cannot write the serial profiles file",
                path: self.path.to_path_buf(),
                source: source.into(),
            }
        })
    }
}

/// The profiles file **beside** a bookmarks file the caller named.
///
/// A free function and not a second place the answer lives: a command that was
/// given `--bookmarks /somewhere/bookmarks.toml` gets
/// `/somewhere/serial_profiles.toml`, which is where the person would look for
/// it.
pub fn serial_profiles_file_beside(bookmarks_file: &Path) -> PathBuf {
    bookmarks_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(FILE_NAME)
}

/// Renames a profiles file that cannot be used, and returns its **new** name.
///
/// The file is **renamed**, never deleted: the bytes may be the only copy of a
/// device's settings, and a program that destroys a file it cannot read is a
/// program that loses work.
pub fn set_aside(path: &Path) -> Result<PathBuf, SerialProfileError> {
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
    std::fs::rename(path, &candidate).map_err(|source| SerialProfileError::Io {
        op: "cannot set the broken serial profiles file aside",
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
        assert_eq!(schema_of("schema = 1\n\n[[profile]]\n"), Some(1));
        assert_eq!(schema_of("# a comment\nschema = 2\n"), Some(2));
        assert_eq!(schema_of("[[profile]]\nname = \"schemax\"\n"), None);
        assert_eq!(schema_of(""), None);
    }
}
