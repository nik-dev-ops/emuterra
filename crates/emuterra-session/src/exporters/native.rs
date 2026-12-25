//! The **native** format's payload — what a `.emtexport` holds once it is
//! opened — and the import that rebuilds the tree from it.
//!
//! ## The payload, and where it is sealed
//!
//! A JSON document: the folders (every one, by full path, in order, with its
//! key) and the hosts (the **stored** bookmark, the values in force, and —
//! when the export was asked for them — the password and the credential
//! store's key it lives under). It is **never written as it is**:
//! `emuterra-core::export::seal` encrypts it with the export passphrase
//! (argon2id + XChaCha20-Poly1305, the vault's scheme), and the file on disk
//! is that envelope. This crate has no cipher, so it builds and reads the
//! payload and nothing else — [`super::render`] refuses the native format for
//! that reason.
//!
//! ## The import rebuilds the tree
//!
//! [`apply_tree`] writes, in **one** locked edit of `bookmarks.toml`:
//!
//! * every bookmark whose name is not there yet, **in the file's order**, as
//!   it was stored (a pointer to a config alias stays a pointer);
//! * one `[[folder]]` entry per folder that has none yet — `path`, and the
//!   folder's key — so an **empty** folder and the order of the folders
//!   survive.
//!
//! A bookmark that is already there is **kept** and reported as skipped:
//! an import never overwrites a session the person already has.

use super::{ExportError, ExportFolder, ExportHost, ExportPassword, ExportSet, FOLDER_TABLE};
use crate::bookmarks::{Bookmark, BookmarkStore};
use crate::ConfigError;
use serde_json::{json, Map, Value};

/// The payload's format marker.
pub const FORMAT: &str = "emuterra-export";
/// The payload's version.
pub const VERSION: u64 = 1;

/// The payload, as bytes. The passwords are in it when `with_passwords` —
/// which is why it is only ever handed to the sealing function.
pub fn payload(set: &ExportSet, with_passwords: bool) -> Result<Vec<u8>, ExportError> {
    let folders: Vec<Value> = set
        .folders
        .iter()
        .map(|f| {
            json!({
                "path": f.path,
                "identity_file": f.identity_file,
                "generate": f.generate,
            })
        })
        .collect();
    let mut hosts: Vec<Value> = Vec::with_capacity(set.hosts.len());
    for h in &set.hosts {
        let bookmark = serde_json::to_value(&h.bookmark)
            .map_err(|e| ExportError::Write(format!("the bookmark `{}`: {e}", h.name())))?;
        let mut m = Map::new();
        m.insert("bookmark".into(), bookmark);
        m.insert("hostname".into(), json!(h.hostname));
        m.insert("port".into(), json!(h.port));
        m.insert("user".into(), json!(h.user));
        if with_passwords {
            if let (Some(key), Some(password)) = (&h.password_key, &h.password) {
                m.insert("password_key".into(), json!(key));
                m.insert("password".into(), json!(password.expose()));
            }
        }
        hosts.push(Value::Object(m));
    }
    let doc = json!({
        "format": FORMAT,
        "version": VERSION,
        "passwords": with_passwords,
        "folders": folders,
        "hosts": hosts,
    });
    serde_json::to_vec(&doc).map_err(|e| ExportError::Write(e.to_string()))
}

/// The set a payload holds.
pub fn parse_payload(bytes: &[u8]) -> Result<ExportSet, ExportError> {
    let bad = |m: &str| ExportError::Malformed(format!("the export file's content {m}"));
    let doc: Value =
        serde_json::from_slice(bytes).map_err(|_| bad("is not the format Emuterra writes"))?;
    if doc.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(bad("is not an Emuterra export"));
    }
    let version = doc.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version != VERSION {
        return Err(bad(&format!(
            "is version {version}, and this build reads version {VERSION}"
        )));
    }
    let mut set = ExportSet::default();
    for f in doc
        .get("folders")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("has no folder list"))?
    {
        let path = f
            .get("path")
            .and_then(Value::as_str)
            .and_then(super::folder_path)
            .ok_or_else(|| bad("has a folder with no path"))?;
        set.folders.push(ExportFolder {
            path,
            identity_file: f
                .get("identity_file")
                .and_then(Value::as_str)
                .map(str::to_string),
            generate: f.get("generate").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    for h in doc
        .get("hosts")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("has no host list"))?
    {
        let bookmark: Bookmark = serde_json::from_value(
            h.get("bookmark")
                .cloned()
                .ok_or_else(|| bad("has a host with no bookmark"))?,
        )
        .map_err(|_| bad("has a bookmark this build cannot read"))?;
        let password = h
            .get("password")
            .and_then(Value::as_str)
            .map(ExportPassword::new);
        set.hosts.push(ExportHost {
            hostname: h
                .get("hostname")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            port: h
                .get("port")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(0),
            user: h
                .get("user")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            password_key: h
                .get("password_key")
                .and_then(Value::as_str)
                .map(str::to_string),
            password,
            bookmark,
        });
    }
    Ok(set)
}

/// What an import wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyReport {
    /// The bookmarks that were added, in order.
    pub imported: Vec<String>,
    /// The bookmarks that were **already there** and were kept.
    pub skipped: Vec<String>,
    /// The `[[folder]]` entries that were added.
    pub folders_added: Vec<String>,
}

/// Rebuilds the tree in the bookmark store — one locked edit, one rotation of
/// the backups, one atomic write. See the module header for the rules.
///
/// `dry_run` computes the report and writes nothing.
pub fn apply_tree(
    store: &BookmarkStore,
    set: &ExportSet,
    dry_run: bool,
) -> Result<ApplyReport, ConfigError> {
    if let Some(parent) = store.path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            ConfigError::Io(format!(
                "cannot create {}: {e}",
                crate::display_path(parent)
            ))
        })?;
    }
    let settings = crate::Settings::load(&store.settings_path).unwrap_or_default();
    let _lock = crate::FileLock::acquire_with(&store.path, crate::lock_options(&settings))?;

    let mut doc: toml::Table = if store.path.exists() {
        let text = std::fs::read_to_string(&store.path).map_err(|e| ConfigError::Unreadable {
            path: store.path.clone(),
            error: e.to_string(),
        })?;
        toml::from_str(&text).map_err(|e| ConfigError::Parse {
            path: store.path.clone(),
            error: e.to_string(),
        })?
    } else {
        toml::Table::new()
    };

    let existing_names: Vec<String> = doc
        .get("bookmark")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|b| b.get("name").and_then(|n| n.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let existing_folders: Vec<String> = doc
        .get(FOLDER_TABLE)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|f| f.get("path").and_then(|p| p.as_str()))
                .filter_map(super::folder_path)
                .collect()
        })
        .unwrap_or_default();

    let mut report = ApplyReport::default();
    let mut new_bookmarks: Vec<toml::Value> = Vec::new();
    for h in &set.hosts {
        if existing_names.iter().any(|n| n == h.name())
            || report.imported.iter().any(|n| n == h.name())
        {
            report.skipped.push(h.name().to_string());
            continue;
        }
        let value = toml::Value::try_from(&h.bookmark).map_err(|e| {
            ConfigError::Io(format!("cannot serialize the bookmark `{}`: {e}", h.name()))
        })?;
        new_bookmarks.push(value);
        report.imported.push(h.name().to_string());
    }
    let mut new_folders: Vec<toml::Value> = Vec::new();
    for f in &set.folders {
        if existing_folders.contains(&f.path) {
            continue;
        }
        let mut t = toml::Table::new();
        t.insert("path".into(), toml::Value::String(f.path.clone()));
        if let Some(key) = &f.identity_file {
            t.insert("identity_file".into(), toml::Value::String(key.clone()));
        }
        if f.generate {
            t.insert("generate".into(), toml::Value::Boolean(true));
        }
        new_folders.push(toml::Value::Table(t));
        report.folders_added.push(f.path.clone());
    }

    if dry_run || (new_bookmarks.is_empty() && new_folders.is_empty()) {
        return Ok(report);
    }

    append(&mut doc, "bookmark", new_bookmarks);
    append(&mut doc, FOLDER_TABLE, new_folders);
    doc.entry("schema")
        .or_insert(toml::Value::Integer(i64::from(
            crate::defaults::SCHEMA_VERSION,
        )));
    let text = toml::to_string_pretty(&doc)
        .map_err(|e| ConfigError::Io(format!("cannot serialize bookmarks: {e}")))?;
    store.rotate_backups()?;
    emuterra_fsutil::write_atomic_detailed(&store.path, text.as_bytes())
        .map_err(ConfigError::from)?;
    Ok(report)
}

fn append(doc: &mut toml::Table, key: &str, values: Vec<toml::Value>) {
    if values.is_empty() {
        return;
    }
    match doc.get_mut(key).and_then(|v| v.as_array_mut()) {
        Some(array) => array.extend(values),
        None => {
            doc.insert(key.to_string(), toml::Value::Array(values));
        }
    }
}
