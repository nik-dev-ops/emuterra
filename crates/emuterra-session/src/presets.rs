//! The **session presets** — a named set of session settings that new
//! bookmarks start from.
//!
//! ## What a preset is
//!
//! A preset carries the **session's settings** and nothing else:
//!
//! * `auth_mode` — how the session authenticates (`auth.mode` of a bookmark);
//! * `auth_remember` — whether the password is remembered (`auth.remember`);
//! * `legacy_algorithms` — whether the old algorithms are allowed;
//! * `identity_file` — the private key the session would use;
//! * `syntax` — the syntax highlighting definition.
//!
//! ## What a preset never carries
//!
//! **The identity of the host.** `name`, `alias`, `hostname`, `user`, `port`,
//! `group`, `note`, `tags` and `tunnels` are never part of a preset: they say
//! *which* host, and a preset says *how* a session to a host behaves. A preset
//! that carried a hostname would be a bookmark with a different name, and the
//! program already has that.
//!
//! The fields are therefore [`Option`]s, and an absent field means **"no
//! opinion"** — the target keeps its own value. That is not the same as
//! "false": a preset that says nothing about `auth_remember` must not switch
//! remembering off, because the global policy (`ssh.save_passwords`) decides
//! that when the preset has nothing to say.
//!
//! ## Where the presets live, and why it is a **separate file**
//!
//! `presets.toml`, beside `bookmarks.toml` — and the separation is the rule
//! the feature rests on, not a convenience:
//!
//! * **A preset changes new bookmarks only.** The two files are written by
//!   different code and there is no path from one to the other, so saving or
//!   changing a preset **cannot** touch a bookmark — not "does not", but
//!   *cannot*: the preset store has no handle on the bookmark store. The claim
//!   is a property of the file layout, and a test proves it on the bytes.
//!
//! The presets file is the person's own file: `0600`, atomic writes and
//! rotated backups, exactly like `bookmarks.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bookmarks::{Bookmark, BookmarkStore};
use crate::hosts::{host_browser, SidebarSource};
use crate::ConfigError;

/// The file name of the presets file, beside `bookmarks.toml`.
///
/// The name is in [`crate::paths::Paths`] and here only as the **default**
/// beside a bookmarks file that the caller named itself
/// ([`presets_file_beside`]) — the same arrangement as
/// `emuterra_session::paths::syntax_dir_beside`.
pub const FILE_NAME: &str = "presets.toml";

/// The presets file **beside** a bookmarks file the caller named.
///
/// A free function and not a second place the answer lives: a command that
/// was given `--bookmarks /somewhere/bookmarks.toml` gets
/// `/somewhere/presets.toml`, which is where the person would look for it.
pub fn presets_file_beside(bookmarks_file: &Path) -> PathBuf {
    bookmarks_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(FILE_NAME)
}

/// One preset — the settings a new session starts from.
///
/// Every field is an [`Option`] and an absent field means **"no opinion"**;
/// see the module's header for why that is not the same as "false".
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Preset {
    /// The name the person gave it.
    pub name: String,
    /// How the session authenticates (`auth.mode` of a bookmark).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_mode: Option<String>,
    /// Whether the password is remembered (`auth.remember`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_remember: Option<bool>,
    /// Whether the old algorithms are allowed (`legacy_algorithms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_algorithms: Option<bool>,
    /// The private key the session would use (`identity_file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// The syntax highlighting definition (`syntax`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax: Option<String>,
}

impl Preset {
    /// A preset with a name and nothing else.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            ..Preset::default()
        }
    }

    /// The preset that captures a **bookmark's** own settings.
    ///
    /// ## Why the bookmark and not the effective session
    ///
    /// Because the bookmark is **what is written down**: a value that comes
    /// from `~/.ssh/config` belongs to the config, and a preset that copied it
    /// would carry a copy of a file the person may change tomorrow. The
    /// bookmark is the person's own statement about the session.
    ///
    /// The **mode** is the one exception: an empty mode means "the global
    /// policy decides", and a preset that recorded "the global policy decides"
    /// would stop deciding the moment the policy changes. The mode is recorded
    /// only when the bookmark says one.
    pub fn from_bookmark(b: &Bookmark) -> Self {
        Self {
            name: b.name.clone(),
            auth_mode: if b.auth.mode.is_empty() {
                None
            } else {
                Some(b.auth.mode.clone())
            },
            auth_remember: Some(b.auth.remember),
            legacy_algorithms: Some(b.legacy_algorithms),
            identity_file: b.identity_file.clone(),
            syntax: b.syntax().map(str::to_string),
        }
    }

    /// Whether the preset says **nothing** about the session.
    ///
    /// A preset with no settings is not a preset: it would change nothing,
    /// and a person who saved one would be told it saved.
    pub fn is_empty(&self) -> bool {
        self.auth_mode.is_none()
            && self.auth_remember.is_none()
            && self.legacy_algorithms.is_none()
            && self.identity_file.is_none()
            && self.syntax.is_none()
    }

    /// Applies the preset to a **bookmark**.
    ///
    /// ## Why this is a method on the preset and not on the store
    ///
    /// Because the rule "a preset changes **new** bookmarks only" is a rule
    /// about **when** a preset is applied, and the only place that can be
    /// enforced by the types is the place the bookmark is **built**: a caller
    /// that wants a preset to touch an existing bookmark has to say so
    /// explicitly, and the default — the creation path — is the one the
    /// product uses.
    ///
    /// ## What it does to the target
    ///
    /// * `auth_mode` — set when the preset has one; the target's own mode stays
    ///   when the preset has none.
    /// * `auth_remember` — set when the preset has one. The **global policy**
    ///   is not consulted here: the caller decides what the target's value is
    ///   before the preset is applied, and the preset's value is the more
    ///   specific of the two.
    /// * `legacy_algorithms` — set when the preset has one.
    /// * `identity_file` — set when the preset has one; the target keeps its
    ///   own key otherwise.
    /// * `syntax` — set when the preset has one. It goes into the bookmark's
    ///   **passthrough**, because that is where a bookmark's `syntax` lives.
    pub fn apply_to(&self, b: &mut Bookmark) {
        if let Some(mode) = &self.auth_mode {
            b.auth.mode = mode.clone();
        }
        if let Some(remember) = self.auth_remember {
            b.auth.remember = remember;
        }
        if let Some(legacy) = self.legacy_algorithms {
            b.legacy_algorithms = legacy;
        }
        if let Some(file) = &self.identity_file {
            b.identity_file = Some(file.clone());
        }
        if let Some(syntax) = &self.syntax {
            b.passthrough
                .insert("syntax".to_string(), toml::Value::String(syntax.clone()));
        }
    }
}

/// The whole `presets.toml` as a document.
///
/// The three parts are kept **separately**, for the same reason they are in
/// `bookmarks.toml`: the version mark and the keys this version does not know
/// live in the same document as the presets, and a write that dropped them
/// would be a write out of nothing.
///
/// `default` is the **preset new sessions get**. It is a fact about the file and not a
/// setting: it names a preset that is in the same file, and a setting in `settings.toml`
/// could name a preset that is not there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PresetFile {
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    preset: Vec<Preset>,
    #[serde(default, flatten)]
    passthrough: BTreeMap<String, toml::Value>,
}

/// The store of the presets — `presets.toml`, atomic, with rotated backups.
///
/// The shape is the shape of [`crate::bookmarks::BookmarkStore`]: an exclusive
/// lock around the whole read-modify-write, an atomic publication and a
/// rotation of the backups. The two stores are **separate files** and they
/// never see each other — that is what makes "a preset changes new bookmarks
/// only" a property of the program and not a promise.
pub struct PresetStore {
    /// The file the presets are in.
    pub path: PathBuf,
    /// How many `presets.toml.N` slots are kept: `None` = read from
    /// `settings.toml`, `Some(n)` = explicitly given.
    pub backups: Option<u32>,
    /// The path of `settings.toml` from which the lock policy and the backup
    /// count are read.
    pub settings_path: PathBuf,
}

impl PresetStore {
    /// A store over a path, with the lock policy and the backup count read
    /// from an **explicit** settings path.
    pub fn with_settings(path: PathBuf, settings_path: PathBuf) -> Self {
        Self {
            path,
            backups: None,
            settings_path,
        }
    }

    /// The settings that govern this store, read **fresh**.
    ///
    /// A damaged `settings.toml` gives the schema's default values: the
    /// presets are a file of their own, and a broken settings file must not
    /// make them unwritable. The same asymmetry as in `BookmarkStore` and for
    /// the same reason — `Settings::update` refuses a damaged settings file
    /// because it **writes** it.
    fn settings(&self) -> crate::Settings {
        crate::Settings::load(&self.settings_path).unwrap_or_default()
    }

    /// How many slots are rotated.
    ///
    /// The setting is `bookmarks.backup_count` — **the same number** as for
    /// the bookmarks file, and deliberately so: both files are the person's
    /// own session list, and a second number for the same thing is a number
    /// the person has to think about twice. The default comes from the schema
    /// (`crate::defaults::default_i64`), never from a literal here.
    fn backup_count(&self) -> u32 {
        self.backups.unwrap_or_else(|| {
            self.settings()
                .get("bookmarks.backup_count")
                .and_then(|v| v.as_integer())
                .map(|n| n.clamp(1, 64) as u32)
                .unwrap_or_else(|| crate::defaults::default_i64("bookmarks.backup_count") as u32)
        })
    }

    /// Every preset, in the order they are in the file.
    pub fn presets(&self) -> Result<Vec<Preset>, ConfigError> {
        Ok(self.read()?.preset)
    }

    /// The preset of that name, if there is one.
    pub fn preset(&self, name: &str) -> Result<Option<Preset>, ConfigError> {
        Ok(self.read()?.preset.into_iter().find(|p| p.name == name))
    }

    /// The name of the preset **new sessions get**, if there is one.
    pub fn default_name(&self) -> Result<Option<String>, ConfigError> {
        Ok(self.read()?.default)
    }

    /// The preset **new sessions get**, if there is one and it is still there.
    ///
    /// A default that names a preset which is not in the file answers
    /// `None`: the file is the fact, and a dangling name is a fault of the
    /// file — not a reason to invent a preset.
    pub fn default_preset(&self) -> Result<Option<Preset>, ConfigError> {
        let f = self.read()?;
        let Some(name) = f.default else {
            return Ok(None);
        };
        Ok(f.preset.into_iter().find(|p| p.name == name))
    }

    /// Reads the whole file.
    fn read(&self) -> Result<PresetFile, ConfigError> {
        if !self.path.exists() {
            return Ok(PresetFile::default());
        }
        let text = std::fs::read_to_string(&self.path).map_err(|e| ConfigError::Unreadable {
            path: self.path.clone(),
            error: e.to_string(),
        })?;
        toml::from_str(&text).map_err(|e| ConfigError::Parse {
            path: self.path.clone(),
            error: e.to_string(),
        })
    }

    /// Atomic: rotation of the backups → temp + fsync → rename.
    fn save(&self, f: &PresetFile) -> Result<(), ConfigError> {
        self.rotate_backups()?;
        self.write_atomic(f)
    }

    /// A temporary file with the PID in its name and `0600` at creation →
    /// `fsync` → `rename` (`emuterra-fsutil`).
    ///
    /// The temporary file's name is the contract between **all** the writers on
    /// disk, which is why the same helper is used here and in
    /// `bookmarks.rs`: two processes writing `presets.toml` at the same time
    /// must not write into the same temporary file.
    fn write_atomic(&self, f: &PresetFile) -> Result<(), ConfigError> {
        let mut f = f.clone();
        f.schema.get_or_insert(crate::defaults::SCHEMA_VERSION);
        let text = toml::to_string_pretty(&f)
            .map_err(|e| ConfigError::Io(format!("cannot serialize presets: {e}")))?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ConfigError::Io(format!(
                    "cannot create {}: {e}",
                    crate::display_path(parent)
                ))
            })?;
        }
        emuterra_fsutil::write_atomic_detailed(&self.path, text.as_bytes())
            .map_err(ConfigError::from)
    }

    /// `presets.toml.1` is the newest; the older ones are pushed further.
    ///
    /// A slot is **not** deleted before the move (`std::fs::rename` replaces
    /// an existing file on both platforms), and the last step is an **atomic
    /// copy** and not `fs::copy` — a non-atomic truncate+write would let a
    /// reader of `presets.toml.1` see half a file. Both rules are the ones
    /// `bookmarks.rs` follows, and they are written down there with the
    /// measurements behind them.
    fn rotate_backups(&self) -> Result<(), ConfigError> {
        if !self.path.exists() {
            return Ok(());
        }
        let mut n = self.backup_count();
        while n >= 2 {
            let from = backup_path(&self.path, n - 1);
            let to = backup_path(&self.path, n);
            if from.exists() {
                std::fs::rename(&from, &to).map_err(|e| {
                    ConfigError::Io(format!(
                        "cannot rotate {} to {}: {e}",
                        crate::display_path(&from),
                        crate::display_path(&to)
                    ))
                })?;
            }
            n -= 1;
        }
        let first = backup_path(&self.path, 1);
        emuterra_fsutil::copy_atomic_detailed(&self.path, &first).map_err(ConfigError::from)
    }

    /// Read → change → write, **the whole thing under an exclusive lock**.
    ///
    /// Without the lock two writers read the same image of the file and both
    /// overwrite it with their own: the second silently deletes the first
    /// change. The same reason, and the same mechanism, as in `BookmarkStore`.
    ///
    /// The change may **refuse**: a refusal leaves the file exactly as it was,
    /// because the write comes after the change and a refused change never
    /// reaches it.
    fn locked_edit(
        &self,
        change: impl FnOnce(&mut PresetFile) -> Result<(), ConfigError>,
    ) -> Result<PresetFile, ConfigError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ConfigError::Io(format!(
                    "cannot create {}: {e}",
                    crate::display_path(parent)
                ))
            })?;
        }
        let policy = crate::lock_options(&self.settings());
        let _lock = crate::FileLock::acquire_with(&self.path, policy)?;
        let mut f = self.read()?;
        change(&mut f)?;
        self.save(&f)?;
        Ok(f)
    }

    /// Saves a preset — a preset of that name is replaced.
    ///
    /// The **default** is not touched: saving a preset is not the same act as
    /// choosing it for new sessions.
    pub fn save_preset(&self, p: Preset) -> Result<Vec<Preset>, ConfigError> {
        let f = self.locked_edit(|file| {
            match file.preset.iter_mut().find(|x| x.name == p.name) {
                Some(slot) => *slot = p,
                None => file.preset.push(p),
            }
            Ok(())
        })?;
        Ok(f.preset)
    }

    /// Removes a preset.
    ///
    /// A preset that **was** the default stops being it: a default that names
    /// a preset which is not in the file is a dangling name, and the file is
    /// the fact.
    pub fn remove_preset(&self, name: &str) -> Result<Vec<Preset>, ConfigError> {
        let f = self.locked_edit(|file| {
            file.preset.retain(|p| p.name != name);
            if file.default.as_deref() == Some(name) {
                file.default = None;
            }
            Ok(())
        })?;
        Ok(f.preset)
    }

    /// Makes a preset **the one new sessions get**.
    ///
    /// A preset that is not there is a fault
    /// ([`ConfigError::UnknownPreset`]) and **nothing is written**: a default
    /// that names nothing is a file that lies about what new sessions get.
    pub fn set_default(&self, name: &str) -> Result<(), ConfigError> {
        self.locked_edit(|file| {
            if !file.preset.iter().any(|p| p.name == name) {
                // The fault is raised **before** the write: `locked_edit` writes
                // the file after the change, and a refused change never
                // reaches it.
                return Err(ConfigError::UnknownPreset {
                    name: name.to_string(),
                });
            }
            file.default = Some(name.to_string());
            Ok(())
        })?;
        Ok(())
    }

    /// Removes the default — new sessions get the global defaults again.
    pub fn clear_default(&self) -> Result<(), ConfigError> {
        self.locked_edit(|file| {
            file.default = None;
            Ok(())
        })?;
        Ok(())
    }
}

/// The path of the backup slot `n`.
fn backup_path(path: &Path, n: u32) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}

// ── capturing a session's settings ─────────────────────────────────────────

/// Why a session's settings could not be captured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// The name is not a host of the ssh config and not a bookmark.
    UnknownHost {
        /// The name that was asked for.
        alias: String,
    },
    /// The ssh config could not be read at all.
    Config(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureError::UnknownHost { alias } => write!(
                f,
                "no host named `{alias}` in the ssh config or in the bookmarks"
            ),
            CaptureError::Config(why) => write!(f, "the ssh config could not be read: {why}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// The settings of the session that would be opened for `alias`, as a preset.
///
/// ## What is captured, and from where
///
/// Each setting is taken from the **most specific** source that has one:
///
/// | the preset's field | the bookmark | the ssh config | the settings |
/// |---|---|---|---|
/// | `auth_mode` | the bookmark's `auth.mode` | — | `ssh.password_policy` |
/// | `auth_remember` | the bookmark's `auth.remember` | — | `ssh.save_passwords` |
/// | `legacy_algorithms` | the bookmark's | — | — (no opinion) |
/// | `identity_file` | the bookmark's | the config's `IdentityFile` | — |
/// | `syntax` | the bookmark's | — | `terminal.syntax` |
///
/// ## Why the **identity** is not captured
///
/// Because it is not a setting of the session: the host, the user, the port
/// and the name say **which** host the session is to, and a preset says **how**
/// the session behaves. A preset that carried a hostname would be a bookmark
/// with a different name.
///
/// ## Why it is here and not in `emuterra-core`
///
/// Because it needs **nothing** that is not in this crate — the bookmark
/// store, the host browser and the settings are all here — and the CLI reads
/// this crate without the `trust` feature. A capture in `emuterra-core` would
/// put the whole SSH stack (185 packages) into the fast command line, for a
/// function that reads two files.
pub fn capture(
    alias: &str,
    ssh_config: &Path,
    bookmarks: &Path,
    settings: &crate::Settings,
) -> Result<Preset, CaptureError> {
    let all = BookmarkStore::new(bookmarks.to_path_buf())
        .load()
        .unwrap_or_default();
    let bookmark = all
        .iter()
        .find(|b| b.name == alias || b.alias.as_deref() == Some(alias));

    let browser = host_browser(ssh_config, bookmarks, SidebarSource::BookmarksAndConfig);
    let entry = browser
        .groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .find(|h| h.alias == alias);

    if entry.is_none() && bookmark.is_none() {
        return Err(CaptureError::UnknownHost {
            alias: alias.to_string(),
        });
    }

    let mut preset = Preset::new(alias);

    // The **mode**: the bookmark's own, and — when the bookmark does not name
    // one — the global policy. A bookmark with an empty mode means "the
    // policy decides", and the preset records the decision that is in force
    // now, because a preset that recorded "the policy decides" would stop
    // deciding the moment the policy changes.
    preset.auth_mode = bookmark
        .and_then(|b| {
            if b.auth.mode.is_empty() {
                None
            } else {
                Some(b.auth.mode.clone())
            }
        })
        .or_else(|| {
            settings
                .get("ssh.password_policy")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });

    // The **remembering**: the bookmark's, or the policy's when the host has
    // no bookmark of its own.
    preset.auth_remember = Some(match bookmark {
        Some(b) => b.auth.remember,
        None => settings.bool_or_default("ssh.save_passwords"),
    });

    // The **old algorithms**: only a bookmark can say so. There is no global
    // setting for them, and a preset that answered `false` would switch off
    // something the host never asked about.
    preset.legacy_algorithms = bookmark.map(|b| b.legacy_algorithms);

    // The **key**: the bookmark's own, and otherwise the config's first
    // `IdentityFile` — the key the session would really use.
    preset.identity_file = bookmark.and_then(|b| b.identity_file.clone()).or_else(|| {
        entry
            .and_then(|e| e.resolved.as_ref())
            .and_then(|r| r.identity_files.first().cloned())
    });

    // The **syntax definition**: the effective one, by the same stack the
    // window and `emt show` use.
    let settings_syntax = settings
        .get("terminal.syntax")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let bookmark_syntax = bookmark.and_then(|b| b.syntax()).map(str::to_string);
    let (syntax, _) =
        crate::syntax::effective_syntax(settings_syntax.as_deref(), bookmark_syntax.as_deref());
    preset.syntax = Some(syntax);

    Ok(preset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_with_nothing_in_it_is_empty() {
        assert!(Preset::new("web").is_empty());
        assert!(!Preset {
            auth_remember: Some(false),
            ..Preset::new("web")
        }
        .is_empty());
    }

    #[test]
    fn an_absent_field_means_no_opinion_and_not_false() {
        let p = Preset::new("web");
        let mut b = Bookmark {
            name: "b".into(),
            auth: crate::bookmarks::AuthSettings {
                mode: "password".into(),
                remember: true,
                ..Default::default()
            },
            ..Bookmark::default()
        };

        p.apply_to(&mut b);

        assert_eq!(b.auth.mode, "password", "the mode is the target's own");
        assert!(
            b.auth.remember,
            "remembering is **not** switched off by a preset that says nothing about it"
        );
    }

    #[test]
    fn a_preset_carries_the_bookmarks_settings_and_not_its_identity() {
        let b = Bookmark {
            name: "web".into(),
            hostname: "192.0.2.10".into(),
            user: "root".into(),
            port: 2222,
            legacy_algorithms: true,
            identity_file: Some("~/.ssh/id_ed25519".into()),
            ..Bookmark::default()
        };

        let p = Preset::from_bookmark(&b);

        assert_eq!(p.name, "web");
        assert_eq!(p.legacy_algorithms, Some(true));
        assert_eq!(p.identity_file.as_deref(), Some("~/.ssh/id_ed25519"));
        // The identity is **not** in the preset: the type has no field for it.
        let json = serde_json::to_string(&p).unwrap();
        assert!(
            !json.contains("192.0.2.10"),
            "the host is not in the preset"
        );
        assert!(!json.contains("2222"), "the port is not in the preset");
    }
}
