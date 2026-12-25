//! The bookmark store — atomic TOML with rotated backups.
//!
//! The difference is in **what the number means**: the number of slots is
//! visible on disk (`bookmarks.toml.1` …) so it is a setting; `POLL_INTERVAL`
//! and `MAX_STALE_REMOVE_FAILURES` are an internal bound of a loop whose value
//! changes nothing visible, so they carry a recorded deviation instead of a
//! setting.
use crate::ConfigError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod tree_move;
pub use tree_move::{check_drop, folder_children, Dragged, DropAt, DropRefusal};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AuthSettings {
    pub mode: String,
    pub remember: bool,
    /// The keys this version does not know. The same pattern as
    /// `Settings::passthrough` — the difference is that here it is a table in
    /// **one line** (`auth = { … }`), so there are no paths with dots and nothing
    /// that can collide with the schema.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TunnelSpec {
    pub name: String,
    pub kind: String,
    pub bind: String,
    pub local_port: u16,
    pub remote_host: String,
    pub remote_port: u16,
    pub autostart: bool,
    pub label: String,
    /// Whether a failure of this tunnel closes the **session**.
    ///
    /// `serde(default)` so that every file written before this field existed
    /// still parses — the rule the whole file follows for a key a newer
    /// version added.
    #[serde(default)]
    pub exit_on_failure: bool,
    /// Whether the **server** may listen on an address other than the
    /// loopback.
    ///
    /// It is the server's setting and the program cannot see it, so this is
    /// the person's request, and the warning about it is ours.
    ///
    /// `serde(default)` — see [`TunnelSpec::exit_on_failure`].
    #[serde(default)]
    pub gateway_ports: bool,
    /// The **user name** of a SOCKS5 tunnel (`-D`), for the server that asks
    /// for one.
    ///
    /// Empty means "no user name": the SOCKS5 server does not ask for a name
    /// unless the tunnel names one. It is a **field of the tunnel** and not a
    /// setting, because a user name is per tunnel.
    ///
    /// `serde(default)` — see [`TunnelSpec::exit_on_failure`].
    #[serde(default)]
    pub socks_user: String,
    /// As `AuthSettings::passthrough`: a key a newer version added survives
    /// `bookmark add`.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

/// One `[[bookmark]]` element, as the design writes it.
///
/// **Without `Eq`:** `passthrough` is `BTreeMap<String, toml::Value>`, and
/// `toml::Value` implements `PartialEq` but **not** `Eq`, so `Eq` on the struct
/// can no longer be derived. Nobody in the crate asks for it (`assert_eq!` is
/// enough, and `BookmarkStore` has no `Eq` in any signature).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub group: Option<String>,
    pub alias: Option<String>,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub auth: AuthSettings,
    pub legacy_algorithms: bool,
    /// A bookmark's optional accent color (`#rrggbb`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Optional stable display order; lower values appear first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i64>,
    /// The bookmark's own **private key**.
    ///
    /// ## Why it is a field and not a passthrough key
    ///
    /// Because a **key rotation** writes it: the new key is recorded here and
    /// the person's `~/.ssh/config` is **never** edited, so this is the only
    /// place the host can learn about the new key. A passthrough key would
    /// carry the value from one version to the next and this version would
    /// not be able to *set* it.
    ///
    /// ## Why the path is stored as it is written
    ///
    /// As the person would write it — `~/.ssh/…` is kept as `~/.ssh/…` — and
    /// the expansion happens where the connect happens, so the file on disk
    /// says what the person put in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// The bookmark's own **`StrictHostKeyChecking`** — the override of the
    /// config's value.
    ///
    /// `None` means **inherit**: the value comes from `~/.ssh/config`, as it
    /// always did. `Some` wins over the config for every connect of this
    /// bookmark, the sidebar's ⚑ badge and the host-key prompt, because the
    /// connect puts it on the command-line layer, and the person's
    /// `~/.ssh/config` is never edited.
    ///
    /// Written in the file with `ssh_config(5)`'s own words — `yes`, `no`,
    /// `accept-new`, `ask` — and left out when it is `None`, so a file written
    /// before this field existed loads and saves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "strict_word")]
    pub strict_host_key_checking: Option<emuterra_sshconf::StrictMode>,
    /// The bookmark's **sealed startup macro**.
    ///
    /// ## What is in it
    ///
    /// The **sealed blob**, and not the steps: the blob is
    /// `base64(version ‖ nonce ‖ ciphertext ‖ tag)` — XChaCha20-Poly1305 under
    /// the **installation key** (`emuterra_core::macro_seal`). A bookmark file
    /// is a file that is read, copied and synced, and a macro written in the
    /// clear would be a macro anybody with the file could read and edit.
    ///
    /// ## Why it is a field of the bookmark and not a setting
    ///
    /// Because a startup macro is **per host**: the steps a person wants on
    /// one server are not the steps they want on another, and the bookmark is
    /// the thing that names a host.
    ///
    /// ## Why a **duplicate keeps it**
    ///
    /// The blob is copied with the rest of the bookmark: a copy of a bookmark
    /// is a copy of that host, and a copy that lost its startup macro would be
    /// a host that quietly does something less. The blob is sealed under the
    /// **installation's** key, so the copy opens on the same machine and
    /// **not** on another one.
    ///
    /// `serde(default)` — see [`TunnelSpec::exit_on_failure`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_macro: Option<String>,
    pub note: String,
    pub tags: Vec<String>,
    pub tunnels: Vec<TunnelSpec>,
    /// The keys this `Bookmark` does not describe and that the user (or a newer
    /// version of the program) wrote into the file.
    ///
    /// These are not invented keys: Color and order are typed fields; this map
    /// preserves `pinned`, `updated_at` and keys added by later versions.
    /// Without this field `emt bookmark add` silently deleted them at the
    /// first write — the same fault that was solved for `settings.toml`.
    ///
    /// Unknown values are carried literally (without validation): the program
    /// does not use them, so it must not judge them either.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

/// Normalizes one host tag for storage, display and filtering.
pub fn normalize_tag(tag: &str) -> Option<String> {
    let tag = tag.trim().to_ascii_lowercase();
    if tag.is_empty()
        || tag.len() > 32
        || !tag.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
    {
        return None;
    }
    Some(tag)
}

impl Bookmark {
    /// The SSH `ProxyJump` override stored by the Connect form.
    pub fn proxy_jump(&self) -> Option<&str> {
        self.passthrough
            .get("proxy_jump")
            .and_then(toml::Value::as_str)
    }

    /// Stores or removes the SSH `ProxyJump` override using the same
    /// passthrough key the window's Connect form writes.
    pub fn set_proxy_jump(&mut self, value: Option<String>) {
        match value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            Some(value) => {
                self.passthrough
                    .insert("proxy_jump".to_string(), toml::Value::String(value));
            }
            None => {
                self.passthrough.remove("proxy_jump");
            }
        }
    }

    /// The bookmark's own **syntax highlighting** definition, if it has one.
    ///
    /// ## Why it is a passthrough key and not a field
    ///
    /// Because it **is** a passthrough key today: `syntax = "cisco"` in
    /// `bookmarks.toml` is a key this version of the program does not describe,
    /// and it is carried literally so that a write does not delete it.
    ///
    /// ## Why the value is **not** validated here
    ///
    /// Because a bookmark is a **file**, and a file a person edited by hand may
    /// hold a name this build does not have. The caller decides what to do with
    /// a name it cannot use — the window falls back to the global definition,
    /// and `emt show` says so — and a reader that refused the file would
    /// make one bad line unreadable instead of one line ineffective.
    pub fn syntax(&self) -> Option<&str> {
        self.passthrough.get("syntax").and_then(|v| v.as_str())
    }

    /// The bookmark's **pin** of `sftp.mode` (`auto`, `sftp` or `scp`), if it
    /// has one. Carried as the passthrough key `sftp_mode`, like
    /// [`Bookmark::syntax`], and **not** validated here: the caller falls back
    /// to the setting for a name it does not know.
    pub fn sftp_mode(&self) -> Option<&str> {
        self.passthrough.get("sftp_mode").and_then(|v| v.as_str())
    }

    /// The bookmark's own **icon**, if it has one.
    ///
    /// ## Why it is a passthrough key and not a field
    ///
    /// For the same reason [`Bookmark::syntax`] is one: `icon = "server"` in
    /// `bookmarks.toml` is a key this version of the program does not describe,
    /// and it is carried literally so that a write does not delete it.
    ///
    /// ## Why the value is **not** validated here
    ///
    /// Because a bookmark is a **file**, and a file a person edited by hand may
    /// hold a name this build does not have. The caller decides what to do with
    /// a name it cannot use — the sidebar falls back to the default icon and
    /// says so — and a reader that refused the file would make one bad line
    /// unreadable instead of one line ineffective.
    pub fn icon(&self) -> Option<&str> {
        self.passthrough.get("icon").and_then(|v| v.as_str())
    }

    /// Whether the bookmark carries **no** host values of its own.
    ///
    /// ## What such a bookmark is
    ///
    /// A **pointer** to a config alias: it says "this host, in this group", and
    /// the values stay in `~/.ssh/config`.
    ///
    /// ## Why the rule is "all three are unset"
    ///
    /// Because a bookmark that sets **one** value sets that value, and the other
    /// two are the config's. A rule that asked "is the hostname empty" would
    /// call a bookmark with a hostname and no user a pointer, and the config's
    /// user would be lost.
    ///
    /// The port's "unset" is `0`, because a port of `0` is not a port anybody
    /// connects to and `Bookmark::default()` carries it.
    pub fn is_alias_only(&self) -> bool {
        self.hostname.is_empty() && self.user.is_empty() && self.port == 0
    }

    /// The bookmark's own private key, if it has one.
    ///
    /// The **override** of the config's `IdentityFile`. A key rotation
    /// writes it, and the person's `~/.ssh/config` is never edited — so
    /// this is where the host learns that its key changed.
    pub fn identity_file(&self) -> Option<&str> {
        self.identity_file.as_deref()
    }
}

/// The TOML spelling of [`Bookmark::strict_host_key_checking`]: the word
/// `ssh_config(5)` uses, read with [`emuterra_sshconf::StrictMode::from_word`].
mod strict_word {
    use emuterra_sshconf::StrictMode;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        value: &Option<StrictMode>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(mode) => serializer.serialize_str(mode.as_str()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<StrictMode>, D::Error> {
        let word = String::deserialize(deserializer)?;
        StrictMode::from_word(&word).map(Some).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "strict_host_key_checking = \"{word}\" is not one of yes, no, accept-new, ask"
            ))
        })
    }
}

/// The word that means "no override — the SSH config decides" in the CLI
/// flag and the session sheet's select.
pub const STRICT_INHERIT: &str = "inherit";

/// Reads a host-key-checking **choice**: one of `ssh_config(5)`'s four words,
/// or [`STRICT_INHERIT`] for "no override".
///
/// The one reader the CLI's `--strict-host-key-checking` and the window's
/// *Host key checking* select share, so the window and the command line cannot accept
/// different words. `Ok(None)` is *inherit*.
pub fn parse_strict_choice(word: &str) -> Result<Option<emuterra_sshconf::StrictMode>, String> {
    if word.trim().eq_ignore_ascii_case(STRICT_INHERIT) {
        return Ok(None);
    }
    emuterra_sshconf::StrictMode::from_word(word)
        .map(Some)
        .ok_or_else(|| crate::tr!("bookmark.strict-choice-invalid", "word" => word.trim()))
}

/// The whole `bookmarks.toml` as a document — three parts that are kept
/// **separately**, because different parts of this module write them:
///
/// * `schema` — the version mark from the file. `Option`, not `u32`, because "the
///   file has no marker" and "the marker is 0" are not the same file: the first
///   is filled in with the version of this build, the second is rewritten
///   literally.
/// * `bookmark` — the elements that `BookmarkStore` knows and changes.
/// * `passthrough` — everything else at the top level (today `[meta]`, tomorrow a
///   key that version 2 adds). `flatten` is here because `serde`'s `flatten` is
///   the only way to keep "everything else" **and** return it automatically on
///   write; parsing the remaining keys by hand would be a second mechanism for
///   the same job as `Settings::passthrough`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BookmarkFile {
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default)]
    bookmark: Vec<Bookmark>,
    /// The folders that **chose** a key — `[[folder]]`.
    ///
    /// Beside the bookmarks and not in `settings.toml`, because a folder is a
    /// thing the bookmarks make: it exists because a bookmark's `group` names
    /// it, and a choice about it that lived in another file could outlive the
    /// folder it was about without anybody noticing. Skipped when empty, so a
    /// file written by this build and by an older one are the same file until
    /// somebody chooses a key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folder: Vec<Folder>,
    #[serde(default, flatten)]
    passthrough: BTreeMap<String, toml::Value>,
}

/// The separator of a folder **path** — `B/C` is the folder `C` inside `B`.
///
/// ## Why a path and not a label
///
/// Folders nest, and two sub-folders may share a name under two parents. A
/// key shared by "the folder `C`" would then be shared by hosts nobody put
/// together, which is exactly what a per-folder key must not do. So a folder
/// is named by its whole path, and a bookmark's `group` holds that path.
pub const FOLDER_SEPARATOR: char = '/';

/// The segments of a folder path, trimmed, with empty segments dropped.
///
/// `"B / C"`, `"B/C"` and `"/B/C/"` are the same folder: the separator may be
/// written with spaces around it (the way the config's comments are often
/// written), and a path is compared segment by segment.
pub fn folder_segments(path: &str) -> Vec<&str> {
    path.split(FOLDER_SEPARATOR)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// A folder path in its one written form — the segments joined with `/` and no
/// spaces — so two spellings of one folder compare equal.
pub fn normalise_folder(path: &str) -> String {
    folder_segments(path).join(&FOLDER_SEPARATOR.to_string())
}

/// What a folder chose as the key of the hosts directly in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderKey {
    /// "Generate one for this folder": the hosts share the folder's generated
    /// key even when `ssh.key_scope` is `host`.
    Generate,
    /// An existing private key file, as the person wrote its path.
    File(String),
}

/// One `[[folder]]` entry: a folder path and the key it chose.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Folder {
    /// The folder's full path (`B/C`), in the normalised form.
    pub path: String,
    /// The chosen key file, when the folder chose one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// Whether the folder chose "generate one for this folder".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generate: bool,
    /// Keys a newer version wrote, kept as they are.
    #[serde(default, flatten)]
    pub passthrough: BTreeMap<String, toml::Value>,
}

impl Folder {
    /// The folder's choice — `None` when the entry chose nothing.
    ///
    /// A file wins over `generate` when a hand-edited entry says both: the file
    /// is the more specific answer, and it is the one a person typed a path for.
    pub fn choice(&self) -> Option<FolderKey> {
        match (&self.identity_file, self.generate) {
            (Some(file), _) if !file.trim().is_empty() => Some(FolderKey::File(file.clone())),
            (_, true) => Some(FolderKey::Generate),
            _ => None,
        }
    }
}

/// What is wrong with `bookmarks.toml`, as the sidebar and `emt bookmark restore` say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkDamage {
    /// The file.
    pub path: PathBuf,
    /// The error in one line, with the line and column the parser gave.
    pub why: String,
    /// The newest backup that still parses: its slot and its path.
    pub newest_backup: Option<(u32, PathBuf)>,
}

/// What [`BookmarkStore::restore_backup`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkRestore {
    /// The backup slot that was restored.
    pub slot: u32,
    /// The backup file.
    pub from: PathBuf,
    /// Where the file that was replaced was kept, when there was one.
    pub kept: Option<PathBuf>,
}

pub struct BookmarkStore {
    pub path: PathBuf,
    /// How many `bookmarks.toml.N` slots are kept: `None` = read from
    /// `settings.toml` (`bookmarks.backup_count`), `Some(n)` = explicitly given
    /// and **stronger** than the setting.
    ///
    /// Why `Option` and not `u32` with a default: the default lives in
    /// `defaults.rs`, so writing `backups: 5` here would have been a **second**
    /// default — the same fault as `const BACKUP_COUNT`. `Some` exists for the
    /// tests (one slot is enough to provoke the rotation failing) and for a
    /// future `--backup-count`.
    pub backups: Option<u32>,
    /// The path of `settings.toml` from which `general.lock_wait_ms`,
    /// `general.lock_stale_ms` and `bookmarks.backup_count` are read.
    ///
    /// A separate field because `settings.toml` and `bookmarks.toml` are **two
    /// files**: the wait policy is a setting and has to come from the settings,
    /// not from the bookmark.
    ///
    /// Why `PathBuf` and not `Settings`: the values are read **every time before a
    /// write**, not once at construction — a change to `settings.toml` has to
    /// apply to the next write without recreating the store. That is why the
    /// explicit dependency is a **path** and not a value: a value read fresh must
    /// not be copied into the constructor (`with_settings` exists exactly for
    /// that).
    pub settings_path: PathBuf,
}

impl BookmarkStore {
    /// A store over a path it **determines itself** from the environment
    /// (`$XDG_CONFIG_HOME` or `~/.config`). The only constructor that reads the
    /// environment.
    ///
    /// It is kept because it is the only shape in which a caller gives only the
    /// path to the bookmark but **not** for the tests: `store()` in the tests of
    /// this file uses `with_settings`, because `new` would read the real
    /// developer's setting (`~/.config/emuterra/settings.toml`) and the backup
    /// count and the lock policy would depend on what the user has on the
    /// machine. Code that already knows its path (`Ctx`, `Paths`) uses
    /// `with_settings`.
    pub fn new(path: PathBuf) -> Self {
        Self::with_settings(path, crate::paths::Paths::resolve().settings_file())
    }

    /// A store whose lock policy and backup count come from an **explicit** path
    /// to the settings — the route for the tests and for processes that already
    /// have `Paths`.
    pub fn with_settings(path: PathBuf, settings_path: PathBuf) -> Self {
        Self {
            path,
            backups: None,
            settings_path,
        }
    }

    /// The settings that govern this store, read **fresh**.
    ///
    /// An unreadable or damaged `settings.toml` gives the schema's default
    /// values. That is **deliberately the opposite** of `Settings::update`, which
    /// refuses such a file: `settings.toml` here is read only for the lock policy
    /// and the backup count, and `bookmarks.toml` is written — a different file,
    /// whose content a damaged `settings.toml` turns into nothing. The asymmetry
    /// is described on both sides (`Settings::update` and here) because the first
    /// person to "even this out" usually turns one of those two decisions into a
    /// bug.
    fn settings(&self) -> crate::Settings {
        crate::Settings::load(&self.settings_path).unwrap_or_default()
    }

    /// How many slots are rotated: the explicit value if it is given, otherwise
    /// `bookmarks.backup_count` from `settings.toml` (the default from the
    /// schema).
    ///
    /// The `clamp(1, 64)` mimics `Settings::load`, which already returns the
    /// default value for a key out of range — but `Settings` can also come from
    /// `Settings::default()` without a `load`, and the `rotate_backups` loop with
    /// `n = 0` would rotate nothing without an error. The range is the same as in
    /// the schema.
    fn backup_count(&self) -> u32 {
        self.backups.unwrap_or_else(|| {
            self.settings()
                .get("bookmarks.backup_count")
                .and_then(|v| v.as_integer())
                .map(|n| n.clamp(1, 64) as u32)
                // The schema's `5`, read through `SPECS`: this was the literal `1`, which
                // is not anybody's default.
                .unwrap_or_else(|| crate::defaults::default_i64("bookmarks.backup_count") as u32)
        })
    }

    /// The elements this store knows — `emt bookmark list` needs no other
    /// part of the file, and `passthrough`/`schema` do not apply.
    pub fn load(&self) -> Result<Vec<Bookmark>, ConfigError> {
        Ok(self.read()?.bookmark)
    }

    /// The whole file — `bookmark` **and** what `Bookmark` does not describe.
    ///
    /// Separate from `load` because `load` returns only the elements the caller
    /// sees (`emt bookmark list`), and `locked_edit` has to keep both the
    /// version mark and the keys it does not know. Were `load` the only route,
    /// `save` would turn the image in memory into a file that is on disk
    /// **smaller** than the one it read — precisely the fault that is prevented
    /// for `settings.toml`.
    fn read(&self) -> Result<BookmarkFile, ConfigError> {
        if !self.path.exists() {
            return Ok(BookmarkFile::default());
        }
        // Three states of the file are three different errors: it does not exist
        // (`Ok(vec![])`), it exists and cannot be read (`Unreadable`), it exists
        // and the content is not TOML (`Parse`). All three are typed because the
        // CLI distinguishes them by exit code, and the message is the only way to
        // tell them apart while the type is `String`.
        let text = std::fs::read_to_string(&self.path).map_err(|e| ConfigError::Unreadable {
            path: self.path.clone(),
            error: e.to_string(),
        })?;
        // The chain: a file of an **older** schema is brought forward to this
        // build's before it is read. A file of a **newer** schema is **not**
        // migrated — a file of a future format is not this build's to rewrite
        // — and it is read as it is, with the warning below.
        //
        // The document is parsed as a table **first**, because the chain works
        // on the document and not on the struct; the struct is still parsed
        // from the **text** it was given, so a file this build cannot read
        // fails with the same message it always did.
        let doc: toml::Table = toml::from_str(&text).map_err(|e| ConfigError::Parse {
            path: self.path.clone(),
            error: e.to_string(),
        })?;
        let migrated = crate::migrate::migrate(&crate::migrate::BOOKMARKS, &doc);
        let f: BookmarkFile = match migrated {
            // The chain changed the document: it is read from the migrated
            // one. This happens only for a file of an older schema, which
            // today is a file without a version mark.
            Ok(crate::migrate::Migration::Changed { doc, .. }) => {
                let text = toml::to_string(&doc).map_err(|e| ConfigError::Parse {
                    path: self.path.clone(),
                    error: e.to_string(),
                })?;
                toml::from_str(&text).map_err(|e: toml::de::Error| ConfigError::Parse {
                    path: self.path.clone(),
                    error: e.to_string(),
                })?
            }
            _ => toml::from_str(&text).map_err(|e| ConfigError::Parse {
                path: self.path.clone(),
                error: e.to_string(),
            })?,
        };
        self.warnings_for_unrecognised(&f);
        Ok(f)
    }

    /// The warnings that `bookmarks.toml` raises when read, on `stderr`.
    ///
    /// **Why `eprintln!` and not `warnings()` as in `Settings`:** `Settings` holds
    /// the warnings in the value because `emt config list` prints them out
    /// of a `Settings` object; `BookmarkStore::load` returns `Vec<Bookmark>` and
    /// there is no output through which the list of warnings could be shown to
    /// the user (the same pattern as `warn_clamped` in `settings.rs`, which writes
    /// the clamp's one sentence to `stderr`).
    ///
    /// The message says **that the key is not deleted**.
    fn warnings_for_unrecognised(&self, f: &BookmarkFile) {
        if let Some(v) = f.schema.filter(|v| *v > crate::defaults::SCHEMA_VERSION) {
            eprintln!(
                "warning: {}: file says `schema = {v}` but this build knows \
                 `schema = {}`; keys this version does not use are kept as-is",
                crate::display_path(&self.path),
                crate::defaults::SCHEMA_VERSION
            );
        }
        for key in f.passthrough.keys() {
            // `[[folder]]` is a table this version **writes**, so it is not
            // "a key this version does not use".
            if key == crate::exporters::FOLDER_TABLE {
                continue;
            }
            self.warning_for_key(key, None);
        }
        for b in &f.bookmark {
            for key in b.passthrough.keys() {
                self.warning_for_key(key, Some(&b.name));
            }
            for t in &b.tunnels {
                for key in t.passthrough.keys() {
                    self.warning_for_key(key, Some(&b.name));
                }
            }
        }
    }

    fn warning_for_key(&self, key: &str, in_bookmark: Option<&str>) {
        eprintln!(
            "warning: {}: unknown key `{key}`{} (not used here, kept as-is for other \
             versions)",
            crate::display_path(&self.path),
            in_bookmark
                .map(|name| format!(" in bookmark `{name}`"))
                .unwrap_or_default()
        );
    }

    /// Atomic: rotation of the backups → temp + fsync → rename.
    ///
    /// **Not `pub` on purpose.** A public writer of `bookmarks.toml` without an
    /// exclusive lock is not offered for `settings.toml` either:
    /// two processes read the same image and both overwrite it with their own, so
    /// the second silently deletes the first change. `Settings::save` is therefore
    /// `pub(crate)` and the public route is `update`/`save_under_lock`; here the
    /// public route is `upsert`/`remove`/`rename_bookmark`/`replace_bookmark`,
    /// which hold the lock around the whole read-modify-write. A caller who
    /// wanted to write the file outside `BookmarkStore` has not a single public
    /// entry point.
    fn save(&self, f: &BookmarkFile) -> Result<(), ConfigError> {
        self.rotate_backups()?;
        self.write_atomic(f)
    }

    /// A temporary file with the PID in its name and `0600` at creation → `fsync`
    /// → `rename` (`emuterra-fsutil`, shared with `settings.rs` and with the
    /// secret store — the name of the temporary file is the contract between all
    /// the writers).
    ///
    /// Separate from `save` so that a **failed write** is available to a test:
    /// `save` first rotates the backups, and the rotation fails before the
    /// temporary file (a target that is a directory fails there), so a failed
    /// `rename` cannot be provoked out of `save`. Here it can: it is private, so
    /// a caller cannot use it for a partial state.
    fn write_atomic(&self, f: &BookmarkFile) -> Result<(), ConfigError> {
        // A file without a marker gets the version of this build, and a file
        // **with** a marker keeps it literally — `schema = 3` must not become
        // `schema = 1` only because this build knows version 1. A write without
        // that was a silent lowering of the version mark at the first `bookmark
        // add`.
        let mut f = f.clone();
        f.schema.get_or_insert(crate::defaults::SCHEMA_VERSION);
        let text = toml::to_string_pretty(&f)
            .map_err(|e| ConfigError::Io(format!("cannot serialize bookmarks: {e}")))?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ConfigError::Io(format!(
                    "cannot create {}: {e}",
                    crate::display_path(parent)
                ))
            })?;
        }
        // `_detailed` + `From<FsError>`: the path in the message is printed by
        // `display_path`. A wrapper that returned `io::Error` would bring an
        // absolute path out of `FsError`'s `Display` into the same message — two
        // paths for one file.
        emuterra_fsutil::write_atomic_detailed(&self.path, text.as_bytes())
            .map_err(ConfigError::from)
    }

    /// `bookmarks.toml.1` is the newest; the older ones are pushed further, and
    /// the oldest slot is overwritten (`bookmarks.backup_count`, five by
    /// default).
    ///
    /// A slot is **not deleted before the move**: `std::fs::rename` replaces an
    /// existing file on both platforms (`std::fs::rename`, "replacing the original
    /// file if `to` already exists"; Unix `rename(2)`, Windows `MoveFileExW` with
    /// `MOVEFILE_REPLACE_EXISTING`, from Windows 10 1607 and `FileRenameInfoEx`
    /// the same as Unix). A `remove_file(&to)` before that would open a window in
    /// which slot N **does not exist**, and the `rename` is not atomic in that
    /// sense either: a backup reader sees the missing slot, and a failure of the
    /// move (the window is small but real) would leave slot N permanently empty —
    /// precisely the loss the rotation has to prevent. `copy_atomic` for slot `.1`
    /// has worked without `remove_file` from the start, so now all slots have the
    /// same shape.
    pub fn rotate_backups(&self) -> Result<(), ConfigError> {
        if !self.path.exists() {
            return Ok(());
        }
        // **A file that cannot be read is not a backup.** Rotating it into slot `.1` would push
        // the newest good backup one slot further, and the oldest one out — so the damaged
        // file is kept **aside** (`<file>.broken-<time>`) and the slots stay as they
        // are.
        if self.read().is_err() {
            crate::broken::keep_copy(&self.path)?;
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
        // The last step is an **atomic copy**, not `fs::copy`: `copy` into a
        // fixed name is a non-atomic truncate+write, so a reader of
        // `bookmarks.toml.1` could see an empty or half-written backup — the same
        // kind of fault `write_atomic` does not allow for `bookmarks.toml`.
        // Besides, `copy` carries the source permissions, so a backup with the
        // permission `0644` (if `bookmarks.toml` arose that way before `0600`)
        // would be readable by others.
        let first = backup_path(&self.path, 1);
        emuterra_fsutil::copy_atomic_detailed(&self.path, &first).map_err(ConfigError::from)
    }

    /// The file is **there and cannot be used**: what is wrong with it, and the newest backup
    /// that still parses. `None` for a missing or readable file.
    ///
    /// This is what the sidebar says instead of "No hosts yet": an empty list and a list that
    /// could not be read are different facts with different cures.
    pub fn damage(&self) -> Option<BookmarkDamage> {
        let error = match self.read() {
            Ok(_) => return None,
            Err(e) => e,
        };
        let why = match &error {
            ConfigError::Parse { error, .. } => crate::broken::summarise(error),
            other => other.to_string(),
        };
        Some(BookmarkDamage {
            path: self.path.clone(),
            why,
            newest_backup: self.newest_good_backup(),
        })
    }

    /// The newest backup slot (`bookmarks.toml.1`…) that parses: its number and its path.
    pub fn newest_good_backup(&self) -> Option<(u32, PathBuf)> {
        let slots = self
            .backup_count()
            .max(crate::defaults::default_i64("bookmarks.backup_count") as u32);
        (1..=slots)
            .map(|n| (n, backup_path(&self.path, n)))
            .find(|(_, p)| p.is_file() && self.parses(p))
    }

    fn parses(&self, path: &Path) -> bool {
        std::fs::read_to_string(path)
            .ok()
            .is_some_and(|text| toml::from_str::<BookmarkFile>(&text).is_ok())
    }

    /// **Restores** `bookmarks.toml` from a backup: the newest that parses, or slot `slot`.
    ///
    /// Under the same lock every write takes. The current file — damaged or not — is first
    /// copied to `<file>.broken-<time>` and the backup slots are **not rotated**, so a
    /// restore can neither lose the file it replaces nor push a good backup out. The backup
    /// that is restored must itself parse: restoring a second broken file would be no repair.
    pub fn restore_backup(&self, slot: Option<u32>) -> Result<BookmarkRestore, ConfigError> {
        let policy = crate::lock_options(&self.settings());
        let _lock = crate::FileLock::acquire_with(&self.path, policy)?;
        let (slot, from) = match slot {
            Some(n) => {
                let from = backup_path(&self.path, n);
                if !from.is_file() {
                    return Err(ConfigError::Io(format!(
                        "there is no backup {}",
                        crate::display_path(&from)
                    )));
                }
                if !self.parses(&from) {
                    return Err(ConfigError::Io(format!(
                        "the backup {} does not parse either; try another slot",
                        crate::display_path(&from)
                    )));
                }
                (n, from)
            }
            None => self.newest_good_backup().ok_or_else(|| {
                ConfigError::Io(format!(
                    "no backup of {} parses — there is nothing to restore from",
                    crate::display_path(&self.path)
                ))
            })?,
        };
        let kept = if self.path.exists() {
            Some(crate::broken::keep_copy(&self.path)?)
        } else {
            None
        };
        emuterra_fsutil::copy_atomic_detailed(&from, &self.path).map_err(ConfigError::from)?;
        Ok(BookmarkRestore { slot, from, kept })
    }

    /// Read → change → write, **the whole thing under an exclusive lock**
    /// (`crate::FileLock`, a re-export from `emuterra-fsutil`) — the same pattern
    /// as `Settings::update`.
    ///
    /// Without the lock two writers (two windows, or a window and the command
    /// line) read the **same** image of `bookmarks.toml` and both overwrite it
    /// with their own: the second silently deletes the first change, without an
    /// error and without a trace. That is the same loss of a change that
    /// `FileLock` removes for `settings.toml`, and it does not wait for the GUI to
    /// appear.
    ///
    /// The lock policy is read **from `settings.toml`** before the lock is
    /// acquired, because those values determine how long one waits for it; if
    /// that file is unreadable or damaged, the schema's default values are used —
    /// a damaged `settings.toml` must not lock out reading and writing of the
    /// bookmark.
    ///
    /// The lock error is returned **typed** (`ConfigError::LockHeld`), not as a
    /// `String`: `emt bookmark` has stable exit codes (retry = 8), and a
    /// script that tells "retry in 2 s" from "it cannot be written" must not tell
    /// a message from a decision.
    fn locked_edit(
        &self,
        change: impl FnOnce(&mut Vec<Bookmark>),
    ) -> Result<Vec<Bookmark>, ConfigError> {
        self.locked_edit_file(|f| change(&mut f.bookmark))
    }

    /// [`Self::locked_edit`] over the **whole** document — the bookmarks and
    /// the folders are one file, so they are one lock and one write.
    fn locked_edit_file(
        &self,
        change: impl FnOnce(&mut BookmarkFile),
    ) -> Result<Vec<Bookmark>, ConfigError> {
        self.locked_file(|f| {
            change(f);
            Ok(true)
        })
    }

    /// The same lock and the same read, but the change may **refuse**.
    ///
    /// `Ok(true)` means "write the file", `Ok(false)` means "nothing changed,
    /// so nothing is written", and an `Err` is a refusal that writes **nothing
    /// at all** — not even the same bytes in a new order.
    ///
    /// ## Why a refusal must not write
    ///
    /// Because a refusal that rewrites the file is a refusal that **changes
    /// it**: a person who asked to delete a folder that is not empty must find
    /// the file exactly as it was, byte for byte. A store that wrote the
    /// document back after every refusal would re-order it, drop a comment and
    /// change the line endings — and the "nothing happened" would be a lie.
    fn locked_file(
        &self,
        change: impl FnOnce(&mut BookmarkFile) -> Result<bool, ConfigError>,
    ) -> Result<Vec<Bookmark>, ConfigError> {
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
        // The whole file, **not** only `bookmark`: `schema` and the keys we do not
        // know live in the same document as the elements this store changes, so
        // reading only those and writing the whole document would be a "write out
        // of nothing" — precisely the loss that is prevented for
        // `settings.toml`.
        let mut f = self.read()?;
        if change(&mut f)? {
            self.save(&f)?;
        }
        Ok(f.bookmark)
    }

    pub fn upsert(&self, b: Bookmark) -> Result<Vec<Bookmark>, ConfigError> {
        // `FnOnce` means that `b` may be moved into either branch: the branches
        // are exclusive, so there is no clone and no two attempts.
        self.locked_edit(|all| match all.iter_mut().find(|x| x.name == b.name) {
            Some(slot) => *slot = b,
            None => all.push(b),
        })
    }

    /// Restores a removed bookmark without replacing a record created since its deletion.
    pub fn restore_bookmark(&self, bookmark: Bookmark) -> Result<bool, ConfigError> {
        let mut restored = false;
        self.locked_file(|file| {
            if file.bookmark.iter().any(|item| item.name == bookmark.name) {
                return Ok(false);
            }
            file.bookmark.push(bookmark);
            restored = true;
            Ok(true)
        })?;
        Ok(restored)
    }

    pub fn remove(&self, name: &str) -> Result<Vec<Bookmark>, ConfigError> {
        self.locked_edit(|all| all.retain(|x| x.name != name))
    }

    /// The folders that chose a key.
    pub fn folders(&self) -> Result<Vec<Folder>, ConfigError> {
        Ok(self.read()?.folder)
    }

    // --- the tree's own operations ---------------
    //
    // Five operations a person needs to shape the tree by hand: a folder that
    // holds nothing yet, a folder that is renamed, a folder that is removed, a
    // host that is renamed and a host that is moved into another folder.
    //
    // They are here and not in the window because the window and the shell
    // must write **the same file** the same way: one writer, one lock, one
    // atomic replace.

    /// Makes sure a **folder** exists — even when it holds no host.
    ///
    /// ## Why an empty folder is written down
    ///
    /// Because a folder is a thing a person creates **before** it has hosts,
    /// and a folder that is only implied by a host's `group` cannot exist
    /// before its first host. The `[[folder]]` entry carries the path and
    /// nothing else, and it is the same entry the folder's **key** lives in
    /// — so an empty folder and a folder with a key are one kind of thing in
    /// the file.
    ///
    /// The write is **idempotent**: a folder that is already there is not
    /// written again, so the second call leaves the file byte for byte what
    /// it was.
    pub fn ensure_folder(&self, path: &str) -> Result<(), ConfigError> {
        let wanted = normalise_folder(path);
        if wanted.is_empty() {
            return Err(ConfigError::Io(
                "a folder needs a name: nothing was written".to_string(),
            ));
        }
        self.locked_file(|f| {
            if f.folder.iter().any(|x| normalise_folder(&x.path) == wanted) {
                return Ok(false);
            }
            f.folder.push(Folder {
                path: wanted.clone(),
                identity_file: None,
                generate: false,
                passthrough: BTreeMap::new(),
            });
            Ok(true)
        })
        .map(|_| ())
    }

    /// Restores a removed folder record with all of its key and passthrough data.
    ///
    /// Undo uses the original record so an empty folder that carries a key is
    /// restored without narrowing its configuration.
    pub fn restore_folder(&self, folder: Folder) -> Result<bool, ConfigError> {
        let wanted = normalise_folder(&folder.path);
        if wanted.is_empty() {
            return Err(ConfigError::Io(
                "a folder needs a name: nothing was written".to_string(),
            ));
        }
        let mut restored = false;
        self.locked_file(|file| {
            if file
                .folder
                .iter()
                .any(|item| normalise_folder(&item.path) == wanted)
            {
                return Ok(false);
            }
            let mut folder = folder;
            folder.path = wanted;
            file.folder.push(folder);
            restored = true;
            Ok(true)
        })?;
        Ok(restored)
    }

    /// Removes a **folder** — and only an **empty** one.
    ///
    /// ## Why a folder that holds hosts is refused
    ///
    /// Because removing the folder would take the hosts out of the tree with
    /// it, and a person who asked to remove a folder did not ask to remove
    /// the hosts in it. The refusal **says how many** hosts are in it, so the
    /// next step is obvious: move them, or delete them one by one.
    ///
    /// The refusal writes **nothing** — the file is byte for byte what it
    /// was, because [`Self::locked_file`] only writes when the change says
    /// so.
    pub fn remove_folder(&self, path: &str) -> Result<Vec<Bookmark>, ConfigError> {
        let wanted = normalise_folder(path);
        self.locked_file(|f| {
            let hosts = f
                .bookmark
                .iter()
                .filter(|b| {
                    b.group
                        .as_deref()
                        .map(normalise_folder)
                        .is_some_and(|g| g == wanted)
                })
                .count();
            if hosts > 0 {
                return Err(ConfigError::Io(format!(
                    "the folder `{wanted}` holds {hosts} host{}; move them or delete them \
                     first — nothing was written",
                    if hosts == 1 { "" } else { "s" }
                )));
            }
            let before = f.folder.len();
            f.folder.retain(|x| normalise_folder(&x.path) != wanted);
            Ok(before != f.folder.len())
        })
    }

    /// Renames a **folder** — and the hosts in it, and the folders below it.
    ///
    /// ## Why the hosts move with it
    ///
    /// Because a host's `group` is the folder's **full path**, and a folder
    /// that kept its old name while its hosts moved to a new one would leave
    /// two folders where there was one.
    ///
    /// A folder that is **already there** under the new name is refused: two
    /// folders of one name cannot be told apart in the tree, and merging them
    /// without being asked is a change nobody asked for.
    pub fn rename_folder(&self, from: &str, to: &str) -> Result<Vec<Bookmark>, ConfigError> {
        let old = normalise_folder(from);
        let new = normalise_folder(to);
        if old.is_empty() || new.is_empty() {
            return Err(ConfigError::Io(
                "a folder needs a name: nothing was written".to_string(),
            ));
        }
        if old == new {
            return self.load();
        }
        let sep = crate::bookmarks::FOLDER_SEPARATOR;
        self.locked_file(|f| {
            let taken = f.folder.iter().any(|x| {
                let p = normalise_folder(&x.path);
                p == new || p.starts_with(&format!("{new}{sep}"))
            });
            if taken {
                return Err(ConfigError::Io(format!(
                    "there is already a folder `{new}`; nothing was written"
                )));
            }
            let changed =
                tree_move::rewrite_folder_paths(&mut f.bookmark, &mut f.folder, &old, &new);
            if !changed {
                return Err(ConfigError::Io(format!(
                    "there is no folder `{old}`; nothing was written"
                )));
            }
            Ok(true)
        })
    }

    /// Moves a **bookmark** into a folder — or out of every folder.
    ///
    /// An empty `group` means "no folder", and it is written as `None`: a
    /// bookmark with an empty group and a bookmark with no group are the same
    /// bookmark, and the file should say it once.
    pub fn move_bookmark(
        &self,
        name: &str,
        group: Option<&str>,
    ) -> Result<Vec<Bookmark>, ConfigError> {
        let wanted = group.map(normalise_folder).filter(|g| !g.is_empty());
        self.locked_file(|f| {
            let Some(b) = f.bookmark.iter_mut().find(|b| b.name == name) else {
                return Err(ConfigError::Io(format!(
                    "there is no bookmark named `{name}`; nothing was written"
                )));
            };
            b.group = wanted.clone();
            Ok(true)
        })
    }

    /// Renames a **bookmark** — the host keeps everything it was.
    ///
    /// A name that is **taken** is refused: a bookmark carries tunnels, tags
    /// and a note, and overwriting one would take them away without asking.
    ///
    /// Renaming to the name the bookmark already holds changes nothing, so
    /// **nothing is written** — the same no-op a folder's rename keeps
    /// ([`Self::rename_folder`]). The rule is [`rename_and_replace`]'s, shared
    /// with [`Self::replace_bookmark`], so `emt bookmark rename` and the
    /// window's property sheet cannot disagree.
    ///
    /// ## The `bool` is the **write**
    ///
    /// It says whether the file **changed**. A caller that says "renamed" for
    /// a no-op claims a write that did not happen, and the shell and the
    /// window's tree both say what happened: *nothing changed*.
    pub fn rename_bookmark(
        &self,
        from: &str,
        to: &str,
    ) -> Result<(Vec<Bookmark>, bool), ConfigError> {
        let new = to.trim();
        let mut changed = false;
        let all = self.locked_file(|f| {
            changed = rename_and_replace(f, from, new, None)?;
            Ok(changed)
        })?;
        Ok((all, changed))
    }

    /// The alias **and** the attributes are **one** bookmark, written in
    /// **one** locked edit.
    ///
    /// The caller hands over the **edits** — what changed — and the store
    /// applies them to the bookmark **as the file holds it now**, inside the
    /// lock. The store answers out of the rule [`Self::rename_bookmark`]
    /// shares: a **taken** name is refused, a bookmark that is **not** there is
    /// refused, a name that is **not** one writes nothing, and a lock another
    /// writer holds answers anyway. Any refusal leaves the file byte for byte
    /// what it was.
    ///
    /// ## Why the edits and not the bookmark
    ///
    /// Because the bookmark the caller holds is a **snapshot** from when it
    /// opened, and writing it back would take away whatever another writer
    /// put in the file since — the lost update that is prevented for
    /// `settings.toml`. The edits are the **changes**, and a change applied to
    /// the file's own bookmark leaves the rest of it alone.
    ///
    /// The writer is here and not on two calls because two writes of one
    /// commit are two transactions: the rename through one and the attributes
    /// through the other, and a failure between them **tears** the file —
    /// the alias changed, the hostname did not. One locked edit has no
    /// between, so there is nothing to be torn.
    pub fn replace_bookmark<F>(
        &self,
        from: &str,
        new_name: &str,
        apply: F,
    ) -> Result<Vec<Bookmark>, ConfigError>
    where
        F: FnMut(&mut Bookmark) -> Result<(), String>,
    {
        let new = new_name.trim().to_string();
        let mut apply = Some(apply);
        self.locked_file(move |f| {
            let mut edits = apply.take();
            rename_and_replace(
                f,
                from,
                &new,
                edits.as_mut().map(|e| e as BookmarkEdits<'_>),
            )
        })
    }

    /// How many bookmarks are **in** the folder at `path`.
    ///
    /// It is the number the delete panel puts in its message, so the person
    /// knows what the question is about — and it is the number the store's
    /// own refusal carries, so the two cannot disagree.
    pub fn hosts_in_folder(&self, path: &str) -> Result<usize, ConfigError> {
        let wanted = normalise_folder(path);
        Ok(self
            .load()?
            .iter()
            .filter(|b| {
                b.group
                    .as_deref()
                    .map(normalise_folder)
                    .is_some_and(|g| g == wanted)
            })
            .count())
    }

    /// A **copy** of a bookmark under a new name.
    ///
    /// The copy keeps everything the original carries — its host, its folder,
    /// its tags and its note — because a copy that lost them would be a
    /// different host and not a copy of this one.
    pub fn duplicate_bookmark(
        &self,
        name: &str,
        new_name: &str,
    ) -> Result<Vec<Bookmark>, ConfigError> {
        let new = new_name.trim();
        if new.is_empty() {
            return Err(empty_name_refusal());
        }
        self.locked_file(|f| {
            if f.bookmark.iter().any(|b| b.name == new) {
                return Err(ConfigError::Io(format!(
                    "there is already a bookmark named `{new}`; nothing was written"
                )));
            }
            let Some(b) = f.bookmark.iter().find(|b| b.name == name).cloned() else {
                return Err(ConfigError::Io(format!(
                    "there is no bookmark named `{name}`; nothing was written"
                )));
            };
            let mut copy = b;
            copy.name = new.to_string();
            f.bookmark.push(copy);
            Ok(true)
        })
    }

    /// The key the folder at `path` chose, if it chose one.
    pub fn folder_key(&self, path: &str) -> Result<Option<FolderKey>, ConfigError> {
        let wanted = normalise_folder(path);
        Ok(self
            .folders()?
            .into_iter()
            .find(|f| normalise_folder(&f.path) == wanted)
            .and_then(|f| f.choice()))
    }

    /// Records the folder's choice, or **clears** it with `None`.
    ///
    /// Under the same lock as every other write of the file, and the bookmarks
    /// themselves are carried through untouched. Clearing removes the entry,
    /// so a folder that chose nothing leaves nothing behind in the file.
    pub fn set_folder_key(&self, path: &str, key: Option<FolderKey>) -> Result<(), ConfigError> {
        let wanted = normalise_folder(path);
        self.locked_edit_file(|f| {
            let at = f
                .folder
                .iter()
                .position(|x| normalise_folder(&x.path) == wanted);
            match key {
                None => {
                    if let Some(i) = at {
                        f.folder.remove(i);
                    }
                }
                Some(choice) => {
                    let (identity_file, generate) = match choice {
                        FolderKey::Generate => (None, true),
                        FolderKey::File(file) => (Some(file), false),
                    };
                    match at {
                        Some(i) => {
                            f.folder[i].identity_file = identity_file;
                            f.folder[i].generate = generate;
                        }
                        None => f.folder.push(Folder {
                            path: wanted.clone(),
                            identity_file,
                            generate,
                            passthrough: BTreeMap::new(),
                        }),
                    }
                }
            }
        })
        .map(|_| ())
    }

    pub fn groups(&self) -> Result<BTreeMap<String, usize>, ConfigError> {
        let mut g = BTreeMap::new();
        for b in self.load()? {
            *g.entry(b.group.unwrap_or_default()).or_insert(0) += 1;
        }
        Ok(g)
    }
}

/// The **edits** a replacement applies to the bookmark the file holds.
///
/// A name for the type, because the type says what the rule does: the
/// caller's changes, applied to the file's own bookmark under the lock.
type BookmarkEdits<'a> = &'a mut dyn FnMut(&mut Bookmark) -> Result<(), String>;

/// The **one** rule the bookmark's alias writers share:
/// [`BookmarkStore::rename_bookmark`] renames, [`BookmarkStore::replace_bookmark`]
/// renames **and** writes the new bookmark, and both go through this one
/// closure inside their caller's **one** locked edit — so a taken name is
/// refused by one sentence, a missing bookmark by one other, and either
/// refusal leaves the file to [`BookmarkStore::locked_file`]'s own rule, which
/// writes nothing on an `Err`.
///
/// `Ok(true)` = the file changed and is written **once**; `Ok(false)` = the
/// new name is the one the bookmark already holds, so nothing changed and
/// nothing is written.
///
/// The name the replacement is written under is `new`: with `Some(b)`, the
/// bookmark's `name` is forced to it, so a caller cannot hand over a bookmark
/// whose name disagrees with the name the rule checked.
fn rename_and_replace(
    f: &mut BookmarkFile,
    from: &str,
    new: &str,
    edits: Option<BookmarkEdits<'_>>,
) -> Result<bool, ConfigError> {
    // The **empty name** is refused **here**, once: the rule is the one
    // function both writers go through, so the sentence is one sentence and
    // not two that happen to read alike.
    if new.is_empty() {
        return Err(empty_name_refusal());
    }
    if new != from && f.bookmark.iter().any(|x| x.name == new) {
        return Err(ConfigError::Io(format!(
            "there is already a bookmark named `{new}`; nothing was written"
        )));
    }
    let Some(slot) = f.bookmark.iter_mut().find(|x| x.name == from) else {
        return Err(ConfigError::Io(format!(
            "there is no bookmark named `{from}`; nothing was written"
        )));
    };
    // The **edits** are the caller's changes, and they are applied to the
    // bookmark **as the file holds it now** — not to the caller's snapshot,
    // which would take away whatever another writer put in the file since.
    let had_edits = edits.is_some();
    if let Some(apply) = edits {
        apply(slot).map_err(ConfigError::Io)?;
    }
    // The name carried is the **new** one, trimmed: a caller cannot hand over
    // a bookmark whose name disagrees with `new`.
    if slot.name == new && !had_edits {
        // Nothing changed **and** nothing was asked to change: the no-op a
        // folder's rename keeps, and the `Ok(false)` the callers report.
        return Ok(false);
    }
    slot.name = new.to_string();
    Ok(true)
}

/// The **one** refusal for a bookmark with no name.
///
/// It is a function and not a literal at each call site because the wording is
/// the rule: a writer that says it and a writer that says it differently are
/// two rules, and a person who reads one and meets the other is told the
/// program does not know what it is doing.
fn empty_name_refusal() -> ConfigError {
    ConfigError::Io("a bookmark needs a name: nothing was written".to_string())
}

fn backup_path(path: &Path, n: u32) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}

/// The file names in the directory — sorted so that the failure messages are
/// stable. It panics only on an impossibility of reading the directory, which in
/// a test means the test itself did not set up/restore the directory.
/// The `sftp.mode` pin of the bookmark a connect target names: the target
/// is a config alias or a bookmark name, so a bookmark matches by its alias
/// **or** its name. The window and the CLI both look the pin up here, so a
/// bookmark whose name differs from its connect target is found by both.
pub fn sftp_pin(bookmarks: &[Bookmark], target: &str) -> Option<String> {
    bookmarks
        .iter()
        .find(|b| b.alias.as_deref() == Some(target) || b.name == target)
        .and_then(|b| b.sftp_mode().map(str::to_string))
}

#[cfg(test)]
fn entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("the directory exists")
        .map(|e| {
            e.expect("a readable entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store over a temporary directory with an **explicit** path to the
    /// settings — `new` would read the real developer's setting from
    /// `~/.config/emuterra/settings.toml`, so the test would depend on what the
    /// user has on the machine.
    fn store(dir: &Path) -> BookmarkStore {
        BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
    }

    fn bookmark(name: &str) -> Bookmark {
        Bookmark {
            name: name.to_string(),
            hostname: "10.0.0.1".to_string(),
            ..Bookmark::default()
        }
    }

    #[test]
    fn normalizes_tags_and_refuses_invalid_words() {
        assert_eq!(
            normalize_tag("  Prod.Web-1_  ").as_deref(),
            Some("prod.web-1_")
        );
        assert_eq!(normalize_tag("a".repeat(33).as_str()), None);
        assert_eq!(normalize_tag("bad tag"), None);
        assert_eq!(normalize_tag(""), None);
    }

    #[test]
    fn bookmark_tags_survive_the_atomic_store_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let mut saved = bookmark("edge");
        saved.tags = vec!["prod".into(), "eu-1".into()];
        store.upsert(saved).unwrap();
        assert_eq!(store.load().unwrap()[0].tags, ["prod", "eu-1"]);
    }

    /// A document for the `write`/`write_atomic` calls: `save` no longer exists
    /// as a public writer, so the tests build the document themselves. The
    /// version mark is `None`, that is `write_atomic` writes the version of this
    /// build — the same that `upsert` does over a file that does not exist.
    fn file(bookmarks: &[Bookmark]) -> BookmarkFile {
        BookmarkFile {
            schema: None,
            bookmark: bookmarks.to_vec(),
            folder: Vec::new(),
            passthrough: BTreeMap::new(),
        }
    }

    /// A `bookmarks.toml` file as described in the design — including the typed
    /// fields `color` and `order`, the unknown fields `pinned` and `updated_at`,
    /// the `[meta]` table and the version mark `schema = 3`.
    // The doubled `#` is because of `color = "#d08770"` in the example: a single
    // one would terminate the raw string at the `#` after the quote.
    const FILE_FROM_PLAN: &str = r##"
schema = 3

[meta]
source = "manual"

[[bookmark]]
name = "legacy box (old ciphers)"
group = "legacy"
alias = "legacy-1"
hostname = "192.0.2.82"
port = 22
user = "root"
auth = { mode = "password", remember = true }
legacy_algorithms = true
note = "acme ticket #4821 — old ciphers."
tags = ["legacy", "acme"]
color = "#d08770"
pinned = true
order = 10
updated_at = "2026-10-15T20:11:00Z"

[[bookmark.tunnels]]
name = "postgres"
kind = "local"
bind = "127.0.0.1"
local_port = 15432
remote_host = "localhost"
remote_port = 5432
autostart = true
label = "postgres"
keepalive = true
"##;

    /// What the design says the message must contain, checked against the product's
    /// **own** display rule rather than against a literal.
    ///
    /// An earlier version asserted `e.to_string().contains(s.path.to_str())`. That
    /// compares a **native** path against a **displayed** one, and it only ever
    /// passed by coincidence:
    ///
    /// * on Unix the temp dir is not under the home, nothing is shortened, and the
    ///   two spellings happen to be the same string — so the assertion was
    ///   satisfied without testing the rule;
    /// * on Windows the temp dir **is** under the profile, so the message correctly
    ///   says `~/AppData/Local/Temp/.tmpXXXX/bookmarks.toml` while
    ///   `s.path.display()` is `C:\Users\...\bookmarks.toml`, and the assertion
    ///   failed on a **correct** message:
    ///   `cannot publish file ~/…/bookmarks.toml: Access is denied. (os error 5)`.
    ///
    /// `display_path` **is** the rule, so asking it what it would print makes the
    /// assertion true on both platforms and stops it passing for the wrong reason.
    fn assert_names_the_file_the_caller_named(e: &str, target: &Path, what: &str) {
        let shown = emuterra_fsutil::display_path(target, dirs::home_dir().as_deref());
        assert!(
            e.contains(&shown),
            "{what}: the message must name the file by the display rule, which is \
             `{shown}`: {e}"
        );
    }

    /// The name of the temporary file is part of the contract between **all** the
    /// writers on disk and not a matter of this module: without the PID two
    /// processes at the same time write the same `bookmarks.toml.tmp`, so one
    /// `rename`s a file that the other has already published and ends up with
    /// `ENOENT` — an error for a write that succeeded.
    ///
    /// The name is seen by making an obstacle: a directory at the **exact** path
    /// of the temporary file makes creating it impossible, so the write fails.
    /// The old fixed name (`bookmarks.toml.tmp`) would not even touch the
    /// obstacle, the write would pass and this test would fail.
    ///
    /// The claim is carried by the **failure**, not by a message: the error message
    /// deliberately does not mention the name of the temporary file, so it is
    /// visible only by the fact that `save` failed exactly at that path.
    #[test]
    fn writing_uses_a_temporary_file_with_the_pid_in_its_name() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        let name = format!("bookmarks.toml.{}.tmp", std::process::id());
        std::fs::create_dir(d.path().join(&name)).unwrap();

        let e = s.save(&file(&[bookmark("a")])).unwrap_err();
        assert_names_the_file_the_caller_named(&e.to_string(), &s.path, "the message");
        assert_eq!(
            entries(d.path()),
            vec![name],
            "the write into the temporary file is prevented — nothing else is touched"
        );
        assert!(
            !s.path.exists(),
            "the target file was not even created: the write fell before the `rename`"
        );
    }

    /// A failed write leaves no temporary file. The failure is provoked through
    /// `write_atomic` (a directory as the target → the `rename` fails) because
    /// `save` first rotates the backups and would fall there earlier, before the
    /// temporary file.
    ///
    /// The error message no longer mentions the name of the temporary file, so the
    /// claim does not rely on it: what is claimed is **what is on disk after the
    /// failure**, and that is the only thing the user sees. Which step exactly
    /// fell can no longer be read out of the message — a deliberate consequence of
    /// the claim "the message names the target file" — and the phases of the write
    /// are still covered by tests in `emuterra-fsutil`.
    #[test]
    fn a_leftover_temporary_file_is_deleted_when_the_rename_fails() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        std::fs::create_dir(&s.path).unwrap();

        let e = s.write_atomic(&file(&[bookmark("a")])).unwrap_err();
        assert_names_the_file_the_caller_named(&e.to_string(), &s.path, "the target file");
        assert_eq!(
            entries(d.path()),
            vec!["bookmarks.toml".to_string()],
            "the config directory must not keep `bookmarks.toml.<pid>.tmp`"
        );
    }

    /// The rotation of the backups **does not write a fixed name**: the last step
    /// (`copy` into `bookmarks.toml.1`) is an atomic copy through a temporary
    /// file.
    ///
    /// Two claims, both discriminators:
    ///
    /// * `bookmarks.toml.1` gets `0600` **regardless of the source permission** —
    ///   the old `fs::copy` carried the source permission, so this `assert_eq`
    ///   would fail on `0644`;
    /// * a failed rotation leaves no `.tmp` — the target slot is created as a
    ///   directory, so the `rename` fails and the temporary file is deleted.
    ///
    /// The claim about the atomic publication (a reader does not see half a
    /// backup) cannot be proven by execution — `rename` is the only mechanism and
    /// there is nothing to replace it with in a test; so what is measured here is
    /// the permission and the cleanliness of the directory. The structure of the
    /// code (no `fs::copy` in `rotate_backups`) is kept by the test
    /// `rotation_does_not_use_fs_copy` below.
    #[cfg(unix)]
    #[test]
    fn backup_rotation_gives_the_same_result_as_a_fixed_copy() {
        use std::os::unix::fs::PermissionsExt as _;

        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        s.save(&file(&[bookmark("a")])).unwrap();
        // A source with the `umask`'s permission: `fs::copy` would carry `0644`
        // there.
        std::fs::set_permissions(&s.path, std::fs::Permissions::from_mode(0o644)).unwrap();

        s.rotate_backups().expect("the rotation succeeds");

        let first = d.path().join("bookmarks.toml.1");
        let mode = std::fs::metadata(&first).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "the backup gets `0600` at creation itself and not the source's \
             permission: {mode:o}"
        );
        assert_eq!(
            std::fs::read(&first).unwrap(),
            std::fs::read(&s.path).unwrap(),
            "the backup is a copy of the same content"
        );
        assert_eq!(
            entries(d.path()),
            vec!["bookmarks.toml".to_string(), "bookmarks.toml.1".to_string()],
            "no temporary file after a successful rotation: {:?}",
            entries(d.path())
        );
    }

    /// A failed rotation leaves no temporary file. The slot `bookmarks.toml.1`
    /// is created as a directory with content, so the `rename` of the temporary
    /// file over it fails (`ENOTEMPTY`) — exactly the moment between "I created
    /// the temporary file" and "I published it".
    ///
    /// The old `fs::copy` would have fallen **earlier** (`EISDIR` on opening the
    /// target) and would not even have created a temporary file, so the directory
    /// would be clean and nothing would be seen from the `assert` about the
    /// leftover file — which is why the claim also carries a message: it has to
    /// name the **slot** (`bookmarks.toml.1`) that is being written into and not
    /// the source.
    #[test]
    fn a_failed_rotation_leaves_no_temporary_file() {
        let d = tempfile::tempdir().unwrap();
        let mut s = store(d.path());
        // One slot is enough here: with all five, the moving loop would first
        // carry `.1` away to `.2` (a `rename` of a directory onto a nonexistent
        // path **succeeds**), so the slot for the copy would be empty and the
        // write would pass.
        s.backups = Some(1);
        s.save(&file(&[bookmark("a")])).unwrap();
        // The first `save` rotates nothing (`bookmarks.toml` does not exist yet),
        // so the slot `.1` is just free — it is taken by a directory with content.
        let slot = d.path().join("bookmarks.toml.1");
        std::fs::create_dir(&slot).unwrap();
        std::fs::write(slot.join("occupied"), b"x").unwrap();

        let e = s.rotate_backups().unwrap_err();
        assert!(
            e.to_string().contains("bookmarks.toml.1"),
            "the message names the slot that is being written into and not the source: {e}"
        );
        let mut rest = entries(d.path());
        rest.retain(|n| n != "bookmarks.toml.1");
        assert_eq!(
            rest,
            vec!["bookmarks.toml".to_string()],
            "the config directory must not keep `bookmarks.toml.1.<pid>.tmp`: {:?}",
            entries(d.path())
        );
    }

    /// A safety net for what the executed test does not see: `rotate_backups` must
    /// not write the fixed slot through `fs::copy` (a non-atomic truncate+write).
    /// The **structure of the source** is looked at, not the behaviour — the same
    /// as the structure test in `emuterra-fsutil` for `mode(0o600)`.
    #[test]
    fn rotation_does_not_use_fs_copy() {
        // Compiled in: a path read at run time from `CARGO_MANIFEST_DIR` is fixed when the binary
        // is built, and a binary reused from a removed worktree read nothing.
        let src: String = include_str!("bookmarks.rs").to_string();
        let after = src
            .split_once("pub fn rotate_backups")
            .expect("`rotate_backups` is gone — the guard is stale")
            .1;
        let body = after
            .split_once("\n    }\n")
            .map(|(body, _)| body)
            .expect("the body of `rotate_backups` is not closed");
        // A comment is not looked at: the doc and the explanation **name**
        // `fs::copy` in order to say why it is gone. Only the code is looked at.
        let body: Vec<&str> = body
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect();
        let body = body.join("\n");
        assert!(
            !body.contains("fs::copy"),
            "`rotate_backups` writes the fixed slot through `fs::copy` again, which is \
             a non-atomic truncate+write: a backup reader sees half a file"
        );
        assert!(
            body.contains("copy_atomic"),
            "`rotate_backups` has to use `emuterra_fsutil::copy_atomic`"
        );
    }

    /// The other half of the same guard: a slot is not deleted before the move.
    ///
    /// `std::fs::rename` replaces an existing file on both platforms, so
    /// `remove_file(&to)` is unnecessary. Besides being redundant, it opens a
    /// window in which slot N **does not exist** — and that is exactly the fault
    /// the rotation prevents: a backup reader in that window sees a missing slot,
    /// and a failure of the move after the deletion would leave slot N
    /// permanently empty.
    ///
    /// Why this is a guard and not an executed claim: the window between
    /// `remove_file` and `rename` is a few microseconds and cannot be provoked
    /// deterministically — a thread reading the slot in the window would be a
    /// test that passes or fails depending on the scheduling of the test runner,
    /// which is worse than a guard. The proof of the replacement on both
    /// platforms is the documentation of `std::fs::rename` (see the doc of
    /// `rotate_backups`); here only the fact that `remove_file` does not come
    /// back is looked at.
    #[test]
    fn rotation_does_not_delete_a_slot_before_moving() {
        // Compiled in: a path read at run time from `CARGO_MANIFEST_DIR` is fixed when the binary
        // is built, and a binary reused from a removed worktree read nothing.
        let src: String = include_str!("bookmarks.rs").to_string();
        let after = src
            .split_once("pub fn rotate_backups")
            .expect("`rotate_backups` is gone — the guard is stale")
            .1;
        let body = after
            .split_once("\n    }\n")
            .map(|(body, _)| body)
            .expect("the body of `rotate_backups` is not closed");
        let body: Vec<&str> = body
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect();
        let body = body.join("\n");
        assert!(
            !body.contains("remove_file"),
            "`rotate_backups` deletes the slot before moving again: `rename` already \
             replaces an existing file, and the deletion opens a window in which slot N \
             does not exist"
        );
        assert!(
            body.contains("rename(&from, &to)"),
            "the slot is moved with a `rename` over the file and not via a path variable"
        );
    }

    /// The temporary file is created with `0600` — `rename` does not change
    /// permissions, so the permission the temporary file gets becomes the
    /// permission of the `bookmarks.toml` file. The claim is about the
    /// **mechanism**: under `umask 0022` a file without
    /// `OpenOptionsExt::mode` comes out `0644`.
    #[cfg(unix)]
    #[test]
    fn writing_gives_the_file_the_owner_permission() {
        use std::os::unix::fs::PermissionsExt as _;

        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        s.save(&file(&[bookmark("a")])).unwrap();

        let mode = std::fs::metadata(&s.path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "bookmarks.toml arises from the temporary file, so it has to get the \
             permission at creation itself: {mode:o}"
        );
    }

    // ── the error is a type, not a message (M17) ─────────────────────────────

    /// "The lock is taken" (retry, exit 8) and "I cannot write" (do not retry)
    /// have to differ **structurally**, because `emt bookmark` has stable
    /// exit codes (`crates/emuterra-cli/src/main.rs`) and a script must not tell
    /// a message from a decision. While the error was a `String`, the only exit
    /// was string matching.
    #[test]
    fn a_taken_bookmark_lock_is_lockheld() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        // A short wait budget in the settings: the default 5 s would end the test
        // successfully, but it would take 5 s and at first glance look like a hang
        // rather than a fast test that deliberately waits for a foreign lock.
        std::fs::write(
            d.path().join("settings.toml"),
            "[general]\nlock_wait_ms = 100\n",
        )
        .unwrap();
        // A foreign lock over the same file, which this test holds.
        let held =
            crate::FileLock::acquire_with(&s.path, crate::LockOptions::new(50, 60_000)).unwrap();

        let e = s.upsert(bookmark("a")).unwrap_err();

        assert!(
            matches!(&e, crate::ConfigError::LockHeld { path, .. } if path == &s.path),
            "a taken lock is `LockHeld` over the file being written and not a message \
             that is searched: {e:?}"
        );
        drop(held);
    }

    /// The file exists but is not readable as a file (`EISDIR`) — the same
    /// deterministic substitute for "root's `0600`" as in the settings.
    #[test]
    fn an_unreadable_bookmark_file_is_unreadable() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        std::fs::create_dir(&s.path).unwrap();

        let e = s.load().unwrap_err();

        assert!(
            matches!(&e, crate::ConfigError::Unreadable { path, .. } if path == &s.path),
            "a file that exists and is unreadable is `Unreadable`: {e:?}"
        );
    }

    /// The content exists but is not TOML: `Parse` is the third, separate case —
    /// "there are no bookmarks" (`Ok(vec![])`), "I cannot read it" (`Unreadable`)
    /// and "I cannot understand it" (`Parse`). All three have a different action.
    #[test]
    fn a_damaged_bookmark_file_is_parse() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        std::fs::write(&s.path, "bookmark = [\n").unwrap();

        let e = s.load().unwrap_err();

        assert!(
            matches!(&e, crate::ConfigError::Parse { path, .. } if path == &s.path),
            "damaged content is `Parse` and not `Unreadable`: {e:?}"
        );
        assert!(
            e.to_string().contains("cannot parse"),
            "the message says what happened: {e}"
        );
    }

    // ── the backup count is a setting, not a constant (M3) ───────────────────

    /// The backup count comes from `settings.toml`. A `const BACKUP_COUNT = 5` was
    /// in this file — a value the user cannot change, even though it takes up
    /// space on disk that the user sees.
    #[test]
    fn the_backup_count_comes_from_the_settings() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        std::fs::write(
            d.path().join("settings.toml"),
            "[bookmarks]\nbackup_count = 2\n",
        )
        .unwrap();

        // Three writes after the first: with two slots the oldest version
        // disappears.
        for name in ["a", "b", "c"] {
            s.upsert(bookmark(name)).unwrap();
        }

        let slots: Vec<String> = entries(d.path())
            .into_iter()
            .filter(|n| n.starts_with("bookmarks.toml."))
            .collect();
        assert_eq!(
            slots,
            vec![
                "bookmarks.toml.1".to_string(),
                "bookmarks.toml.2".to_string()
            ],
            "`backup_count = 2` keeps two slots; the assertion sees both the count and \
             the names: {slots:?}"
        );
    }

    /// Without `settings.toml` (or without that key) the number is the schema's
    /// **default** value — the same one `emt config list` prints, and the same
    /// one the documentation generated from `defaults.rs` would say.
    #[test]
    fn the_default_backup_count_is_from_the_schema() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());

        for name in ["a", "b", "c", "d", "e", "f", "g"] {
            s.upsert(bookmark(name)).unwrap();
        }

        let mut slots: Vec<String> = entries(d.path())
            .into_iter()
            .filter(|n| n.starts_with("bookmarks.toml."))
            .collect();
        slots.sort();
        assert_eq!(
            slots,
            vec![
                "bookmarks.toml.1".to_string(),
                "bookmarks.toml.2".to_string(),
                "bookmarks.toml.3".to_string(),
                "bookmarks.toml.4".to_string(),
                "bookmarks.toml.5".to_string(),
            ],
            "five slots by default (`bookmarks.backup_count`) and not a number from \
             the code: {slots:?}"
        );
        let from_schema = crate::Settings::default()
            .get("bookmarks.backup_count")
            .and_then(|v| v.as_integer());
        assert_eq!(
            from_schema,
            Some(5),
            "the default value lives in `defaults.rs`"
        );
    }

    /// An explicitly given value (`backups: Some(n)`) **overrides** the setting:
    /// that is the field for the tests and for a future `--backup-count`, and the
    /// one who set it must have it honoured, otherwise
    /// `emt bookmark ... --backup-count 1` would silently ignore its own
    /// option.
    #[test]
    fn an_explicit_backup_count_overrides_the_setting() {
        let d = tempfile::tempdir().unwrap();
        let mut s = store(d.path());
        std::fs::write(
            d.path().join("settings.toml"),
            "[bookmarks]\nbackup_count = 5\n",
        )
        .unwrap();
        s.backups = Some(1);

        for name in ["a", "b", "c"] {
            s.upsert(bookmark(name)).unwrap();
        }

        let slots: Vec<String> = entries(d.path())
            .into_iter()
            .filter(|n| n.starts_with("bookmarks.toml."))
            .collect();
        assert_eq!(
            slots,
            vec!["bookmarks.toml.1".to_string()],
            "the explicit value is stronger than `settings.toml`: {slots:?}"
        );
    }

    /// `emt bookmark add` **must not** clean a file it does not know.
    ///
    /// The old logic is a `BookmarkFile` without `passthrough` and a `save` that always
    /// writes `SCHEMA_VERSION`, so one `upsert` lost all of that: two unknown fields,
    /// the table and the version mark, without a message.
    ///
    /// The claim also carries **that the write happened**: without that the test
    /// would fall in the opposite direction (when `upsert` wrote nothing at all)
    /// and not on the loss of data.
    #[test]
    fn a_bookmark_does_not_swallow_keys_it_does_not_know_nor_the_version_mark() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        std::fs::write(&s.path, FILE_FROM_PLAN).unwrap();

        let all = s.upsert(bookmark("new")).expect("the write passes");

        let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&s.path).unwrap()).unwrap();
        assert_eq!(
            all.len(),
            2,
            "the write happened (the outer form of the claim): {all:?}"
        );
        assert_eq!(
            doc["schema"].as_integer(),
            Some(3),
            "`schema = N` is not lowered to the version of this build: {doc:?}"
        );
        assert_eq!(
            doc["meta"]["source"].as_str(),
            Some("manual"),
            "a table that `BookmarkFile` does not describe is kept: {doc:?}"
        );
        let old = doc["bookmark"]
            .as_array()
            .and_then(|a| a.first())
            .expect("the first bookmark is still there");
        for (key, expected) in [
            ("color", toml::Value::String("#d08770".into())),
            ("pinned", toml::Value::Boolean(true)),
            ("order", toml::Value::Integer(10)),
            (
                "updated_at",
                toml::Value::String("2026-10-15T20:11:00Z".into()),
            ),
        ] {
            assert_eq!(
                old[key], expected,
                "`{key}` from the older format survives `bookmark add`: {doc:?}"
            );
        }
        assert_eq!(
            old["tunnels"][0]["keepalive"].as_bool(),
            Some(true),
            "a key `TunnelSpec` does not know is kept in the tunnel: {doc:?}"
        );
        // A second pass through the same read-modify-write: the second `upsert`
        // must not clean what the first just saved (the first pass just rewrote the
        // file into our shape — without `passthrough` the loss would appear there).
        s.upsert(bookmark("one more"))
            .expect("the second write passes");
        let doc2: toml::Table = toml::from_str(&std::fs::read_to_string(&s.path).unwrap()).unwrap();
        assert_eq!(
            doc2["schema"], doc["schema"],
            "`schema` survives every pass through the read-modify-write: {doc2:?}"
        );
        assert_eq!(
            doc2["meta"], doc["meta"],
            "the top-level keys survive: {doc2:?}"
        );
        assert_eq!(
            doc2["bookmark"][0], doc["bookmark"][0],
            "the fields `Bookmark` does not know survive: {doc2:?}"
        );
    }

    /// `schema` is written into a file that **does not have** it, because that
    /// is the only sign by which the next version recognises an old format.
    ///
    /// This test does **not** fail on the old logic.
    #[test]
    fn every_bookmark_file_gets_a_version_mark() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());

        s.upsert(bookmark("a")).expect("the write passes");

        let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&s.path).unwrap()).unwrap();
        assert_eq!(
            doc["schema"].as_integer(),
            Some(i64::from(crate::defaults::SCHEMA_VERSION)),
            "a fresh `bookmarks.toml` carries `schema = N`: {doc:?}"
        );
    }

    /// A setting that **does not exist** (an unreadable `settings.toml`) must not
    /// make writing a bookmark impossible: `bookmarks.toml` is a different file
    /// and its backups are not chosen out of a file we cannot read. The asymmetry
    /// with `Settings::update` (which refuses) is deliberate and described there.
    #[test]
    fn an_unreadable_setting_does_not_block_writing_a_bookmark() {
        let d = tempfile::tempdir().unwrap();
        let s = store(d.path());
        std::fs::create_dir(d.path().join("settings.toml")).unwrap();

        s.upsert(bookmark("a")).expect("the write passes");

        assert_eq!(
            entries(d.path())
                .iter()
                .filter(|n| n.as_str() == "bookmarks.toml")
                .count(),
            1,
            "the bookmark is written even with an unreadable `settings.toml`"
        );
    }
}
