//! The config migrations — the chain from a file's own schema to this build's.
//!
//! ## Why this module exists
//!
//! Before this module there was **no** migration function in any crate.
//!
//! ## The shape
//!
//! Every file that carries a version mark has a [`Format`]: the schema this
//! build writes, the chain of steps that leads there, and the version a file
//! *without* a mark is taken to be. A step is
//! `fn(toml::Table) -> Result<toml::Table, MigrateError>`: the document as it
//! is at one version, as the document is at the next.
//!
//! ## The rules
//!
//! * **A newer file is refused, not migrated.** A file of a future format is
//!   not this build's to rewrite. The **reader** decides what happens to it:
//!   `layout.toml` refuses it with its number, `settings.toml` reads it with a
//!   warning and keeps the rest as it is. The migration never downgrades a
//!   file.
//! * **An unknown key survives.** A key the schema does not describe was
//!   written by another program; a migration that drops it is a **reset**, not
//!   a migration. A setting the schema itself retires is removed only by that
//!   setting's explicit versioned migration.
//! * **A backup is written before the first write.** The bytes on disk may be
//!   the only copy of a configuration nobody wrote down, and a migration that
//!   loses them destroys a person's setup.
//!
//! The settings chain includes the synthetic `v0 → v1` version mark and the
//! `v1 → v2` removal of the unused interactive-throttle setting. The other
//! formats retain their `v0 → v1` version-mark steps.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What a document's version mark says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Declared {
    /// The document carries **no** version mark.
    None,
    /// The document carries `schema = N`.
    Number(u32),
    /// The document carries a mark that is **not a number** (`schema = "three"`).
    /// It belongs to another program and is not ours to migrate.
    Foreign,
}

/// What a file **without** a version mark is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoMarker {
    /// The file is the oldest format: the chain brings it forward.
    Oldest,
    /// The file has no version at all — it is **not** a file of this format
    /// (that is `layout.toml`'s rule: the schema is read before the file is
    /// parsed, and a file without a `schema` line is set aside).
    NotOurs,
}

/// What can go wrong while a file is migrated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrateError {
    /// The file's schema is **newer** than this build's: it is refused, not
    /// migrated.
    Newer {
        /// The file's name.
        file: &'static str,
        /// The version the file declares.
        found: u32,
        /// The version this build writes.
        current: u32,
    },
    /// The file carries a version mark that is not a number.
    Foreign {
        /// The file's name.
        file: &'static str,
    },
    /// The file has no version mark and this format has no oldest version.
    NotOurs {
        /// The file's name.
        file: &'static str,
    },
    /// The chain has no step from this version to the next.
    NoStep {
        /// The file's name.
        file: &'static str,
        /// The version the chain does not reach from.
        from: u32,
    },
    /// The file could not be read, written or parsed.
    Io {
        /// The file's name.
        file: &'static str,
        /// What went wrong.
        detail: String,
    },
}

impl std::fmt::Display for MigrateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrateError::Newer {
                file,
                found,
                current,
            } => write!(
                f,
                "{file} says `schema = {found}` but this build knows `schema = {current}`; \
                 a newer file is not migrated"
            ),
            MigrateError::Foreign { file } => write!(
                f,
                "{file} carries a `schema` that is not a number; it is left as it is"
            ),
            MigrateError::NotOurs { file } => {
                write!(
                    f,
                    "{file} carries no `schema`; it is not a file of this build"
                )
            }
            MigrateError::NoStep { file, from } => write!(
                f,
                "{file} has no migration from `schema = {from}`; the chain does not \
                 reach that version"
            ),
            MigrateError::Io { file, detail } => write!(f, "cannot migrate {file}: {detail}"),
        }
    }
}

impl std::error::Error for MigrateError {}

/// One step of a chain: the document at version `from`, as the document at
/// version `from + 1`.
pub type Step = fn(toml::Table) -> Result<toml::Table, MigrateError>;

/// A file and the chain that leads from its own schema to this build's.
#[derive(Clone, Copy)]
pub struct Format {
    /// The file's name, for the messages.
    pub name: &'static str,
    /// The module of this crate that owns the file. The test that proves
    /// **every** file with a schema has a chain walks the sources and
    /// compares the two sets, so this is how a file is matched with its
    /// chain.
    pub owner: &'static str,
    /// The schema this build writes.
    pub current: u32,
    /// The version a file **without** a mark is taken to be.
    pub base: u32,
    /// What a file without a mark means.
    pub no_marker: NoMarker,
    /// The steps, oldest first: `steps[i]` takes the file from `base + i` to
    /// `base + i + 1`.
    pub steps: &'static [Step],
}

/// The settings schema before the retired interactive-throttle setting.
const SETTINGS_V1: u32 = 1;
/// The settings schema after retiring interactive throttling.
const SETTINGS_V2: u32 = 2;
/// The settings schema this build writes.
const SETTINGS_V3: u32 = crate::defaults::SETTINGS_SCHEMA_VERSION;

/// `settings.toml` — the settings of the program.
pub const SETTINGS: Format = Format {
    name: "settings.toml",
    owner: "settings.rs",
    current: SETTINGS_V3,
    base: 0,
    no_marker: NoMarker::Oldest,
    steps: &[settings_v0_to_v1, settings_v1_to_v2, settings_v2_to_v3],
};

/// `bookmarks.toml` — the sessions the person chose.
pub const BOOKMARKS: Format = Format {
    name: "bookmarks.toml",
    owner: "bookmarks.rs",
    current: crate::defaults::SCHEMA_VERSION,
    base: 0,
    no_marker: NoMarker::Oldest,
    steps: &[bookmarks_v0_to_v1],
};

/// `presets.toml` — the session presets.
pub const PRESETS: Format = Format {
    name: "presets.toml",
    owner: "presets.rs",
    current: crate::defaults::SCHEMA_VERSION,
    base: 0,
    no_marker: NoMarker::Oldest,
    steps: &[presets_v0_to_v1],
};

/// `layout.toml` — the window layout.
///
/// **The chain is empty and the base is the current version**, because this
/// file has always carried its mark: `layout.toml` reads the `schema` line
/// **before** it parses the file, and a file without one is not a layout file
/// at all. The chain is registered anyway — a format that changes needs a
/// place for its step, and the test that proves every file with a schema has
/// a chain asks the registry, not the files.
pub const LAYOUT: Format = Format {
    name: "layout.toml",
    owner: "layout.rs",
    current: crate::layout::SCHEMA,
    base: crate::layout::SCHEMA,
    no_marker: NoMarker::NotOurs,
    steps: &[],
};

/// `sftp_state.toml` — the folder each session remembered.
///
/// **The chain is empty and the base is the current version**, for the same
/// reason `layout.toml`'s is: this file has always carried its mark, and a
/// file without one is not a state file at all. It is registered anyway — the
/// test that proves every file with a schema has a chain asks the registry,
/// and the SFTP side tab's file arrived **after** this table was written, so
/// the registry did not know about it.
pub const SFTP_STATE: Format = Format {
    name: crate::sftp_state::FILE_NAME,
    owner: "sftp_state.rs",
    current: crate::sftp_state::SCHEMA,
    base: crate::sftp_state::SCHEMA,
    no_marker: NoMarker::NotOurs,
    steps: &[],
};

/// `macros/<name>.toml` — one file per macro.
///
/// **The chain is empty and the base is the current version**, for the same
/// reason `layout.toml`'s is: a macro file has always carried its mark, and a
/// file without one is read as it is (the mark is `Option`, and a file
/// without it is a macro of this build). It is registered anyway — the test
/// that proves every file with a schema has a chain asks the registry, and
/// the macro file arrived **after** this table was written.
pub const MACROS: Format = Format {
    name: "macros/<name>.toml",
    owner: "macros.rs",
    current: crate::macros::SCHEMA,
    base: crate::macros::SCHEMA,
    no_marker: NoMarker::Oldest,
    steps: &[],
};

/// `tunnels.toml` — the ad-hoc tunnels.
///
/// **The chain is empty and the base is the current version**, for the same
/// reason: the file's mark is read with a default of this build's version, so
/// a file without one is a file of this build. It is registered anyway — the
/// tunnels file arrived **after** this table was written.
pub const TUNNELS: Format = Format {
    name: crate::tunnels_file::FILE_NAME,
    owner: "tunnels_file.rs",
    current: crate::tunnels_file::SCHEMA,
    base: crate::tunnels_file::SCHEMA,
    no_marker: NoMarker::Oldest,
    steps: &[],
};

/// `serial_profiles.toml` — the named serial devices and their line settings.
///
/// **The chain is empty and the base is the current version**, for the same
/// reason as the tunnels file: the file's mark is read with a default of this
/// build's version, so a file without one is a file of this build. It is
/// registered anyway — the profiles file arrived **after** this table was
/// written, and the test that proves every file with a schema has a chain
/// asks the registry.
pub const SERIAL_PROFILES: Format = Format {
    name: crate::serial_profiles::FILE_NAME,
    owner: "serial_profiles.rs",
    current: crate::serial_profiles::SCHEMA,
    base: crate::serial_profiles::SCHEMA,
    no_marker: NoMarker::Oldest,
    steps: &[],
};

/// Every format, in the order the registry lists them.
pub const FORMATS: &[Format] = &[
    SETTINGS,
    BOOKMARKS,
    PRESETS,
    LAYOUT,
    SFTP_STATE,
    MACROS,
    TUNNELS,
    SERIAL_PROFILES,
];

/// The version a document declares.
pub fn declared(doc: &toml::Table) -> Declared {
    match doc.get("schema") {
        None => Declared::None,
        // `u32::try_from` and not `as u32`: `i64` is larger than `u32`, and
        // `schema = 4294967296` would become 0 without the check — a number
        // this build cannot read is not a version it may migrate.
        Some(v) => match v.as_integer().and_then(|n| u32::try_from(n).ok()) {
            Some(n) => Declared::Number(n),
            None => Declared::Foreign,
        },
    }
}

/// What a migration did.
#[derive(Debug, Clone, PartialEq)]
pub enum Migration {
    /// The document was **already** at this build's schema: it is read as it
    /// is, and no copy of it is made.
    Already {
        /// The version the document carries.
        from: u32,
        /// The version this build writes.
        to: u32,
    },
    /// The document was brought forward to this build's schema.
    Changed {
        /// The version the document was at.
        from: u32,
        /// The version it is at now.
        to: u32,
        /// The migrated document.
        doc: toml::Table,
    },
}

/// Runs the chain of `format` over `doc`.
///
/// A document that is **newer** than this build's is **not** migrated
/// ([`MigrateError::Newer`]): a file of a future format is not this build's
/// to rewrite. The reader decides what to do with it — `layout.toml` refuses
/// it, `settings.toml` reads it with a warning.
///
/// The document is **borrowed**, so a reader that refuses to migrate keeps the
/// document it has and reads that one: a refusal must never change what the
/// file says.
pub fn migrate(format: &Format, doc: &toml::Table) -> Result<Migration, MigrateError> {
    let from = match declared(doc) {
        Declared::Number(n) => n,
        Declared::None => match format.no_marker {
            NoMarker::Oldest => format.base,
            NoMarker::NotOurs => return Err(MigrateError::NotOurs { file: format.name }),
        },
        Declared::Foreign => return Err(MigrateError::Foreign { file: format.name }),
    };
    if from > format.current {
        return Err(MigrateError::Newer {
            file: format.name,
            found: from,
            current: format.current,
        });
    }
    if from < format.base {
        return Err(MigrateError::NoStep {
            file: format.name,
            from,
        });
    }
    if from == format.current {
        return Ok(Migration::Already {
            from,
            to: format.current,
        });
    }
    let mut doc = doc.clone();
    let mut version = from;
    while version < format.current {
        let step =
            format
                .steps
                .get((version - format.base) as usize)
                .ok_or(MigrateError::NoStep {
                    file: format.name,
                    from: version,
                })?;
        doc = step(doc)?;
        version += 1;
    }
    Ok(Migration::Changed {
        from,
        to: version,
        doc,
    })
}

/// The path of the backup of a file: `<file>.v<N>.bak`.
///
/// **`<N>` is the version the file carried** — the backup holds the bytes of
/// that version, so the name says what is inside it.
pub fn backup_path(path: &Path, version: u32) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".v{version}.bak"));
    path.with_file_name(name)
}

/// Migrates the file at `path` in place.
///
/// The chain runs over the document the file holds, the original bytes are
/// kept as `<file>.v<N>.bak` — **before** the first write — and the migrated
/// document replaces the file.
///
/// The backup is written **once**: a second migration finds it and leaves it
/// alone, because the first backup is the one that holds the original.
///
/// `Ok(None)` means there was nothing to do: the file is not there, or it is
/// already at this build's schema.
pub fn migrate_file(format: &Format, path: &Path) -> Result<Option<Migration>, MigrateError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(MigrateError::Io {
                file: format.name,
                detail: e.to_string(),
            })
        }
    };
    let doc: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| MigrateError::Io {
            file: format.name,
            detail: e.to_string(),
        })?;
    let migration = match migrate(format, &doc)? {
        Migration::Already { .. } => return Ok(None),
        Migration::Changed { from, to, doc } => (from, to, doc),
    };
    let (from, to, doc) = migration;
    // The backup, before the first write: the bytes on disk may be the only
    // copy of a configuration nobody wrote down.
    let backup = backup_path(path, from);
    if !backup.exists() {
        emuterra_fsutil::copy_atomic_detailed(path, &backup).map_err(|e| MigrateError::Io {
            file: format.name,
            detail: e.to_string(),
        })?;
    }
    let text = toml::to_string_pretty(&doc).map_err(|e| MigrateError::Io {
        file: format.name,
        detail: e.to_string(),
    })?;
    emuterra_fsutil::write_atomic_detailed(path, text.as_bytes()).map_err(|e| {
        MigrateError::Io {
            file: format.name,
            detail: e.to_string(),
        }
    })?;
    Ok(Some(Migration::Changed { from, to, doc }))
}

/// The top-level names a `settings.toml` may hold: the schema's own sections
/// and the profiles table.
///
/// A name that is not in here is a key **the schema does not describe** — it
/// was written by another program, and a migration that drops it is a reset.
fn settings_names() -> BTreeSet<&'static str> {
    let mut names: BTreeSet<&'static str> = crate::defaults::SPECS
        .iter()
        .filter_map(|s| s.key.split_once('.').map(|(head, _)| head).or(Some(s.key)))
        .collect();
    names.insert("profiles");
    names
}

/// `settings.toml` v0 → v1: the file gains its version mark.
///
/// v0 is a `settings.toml` written before the version mark was required; v1 is
/// the same file with `schema = 1` in the header.
///
/// The document is rebuilt in two halves — the names the schema describes, and
/// the names it does not — and **the second half is carried over unchanged**:
/// a key the schema does not know was written by another program, and a
/// migration that drops it is a reset rather than a migration. The split is
/// what makes the rule checkable: the two halves travel separately, so a
/// change to the known half cannot lose the other one.
///
/// The names are carried over **whole**: a table is copied as it is, so the
/// keys inside a section the schema does not describe survive with it.
fn settings_v0_to_v1(doc: toml::Table) -> Result<toml::Table, MigrateError> {
    let names = settings_names();
    let mut known = toml::Table::new();
    let mut unknown = toml::Table::new();
    for (key, value) in doc {
        if key == "schema" {
            continue;
        }
        if names.contains(key.as_str()) {
            known.insert(key, value);
        } else {
            unknown.insert(key, value);
        }
    }
    let mut out = toml::Table::new();
    // The mark goes in **first**: TOML holds either a scalar value or a table
    // in one place, and a value after a table is not valid TOML.
    out.insert(
        "schema".to_string(),
        toml::Value::Integer(i64::from(SETTINGS_V1)),
    );
    for (key, value) in known {
        out.insert(key, value);
    }
    // The keys the schema does not describe are carried over **unchanged**.
    for (key, value) in unknown {
        out.insert(key, value);
    }
    Ok(out)
}

/// Removes the known but unused interactive-throttle setting from one
/// settings table. This is deliberately narrow: every other unknown value
/// remains intact.
fn remove_retired_transfer_throttle(doc: &mut toml::Table) {
    if let Some(transfer) = doc.get_mut("transfer").and_then(toml::Value::as_table_mut) {
        transfer.remove("throttle_interactive");
    }
}

/// `settings.toml` v1 → v2: remove the unused interactive-throttle setting.
///
/// The setting had no upload or download reader. It is removed from the base
/// settings and every named profile. `migrate_file` makes the required v1
/// backup before writing this migration, and unrelated keys are preserved.
fn settings_v1_to_v2(mut doc: toml::Table) -> Result<toml::Table, MigrateError> {
    remove_retired_transfer_throttle(&mut doc);
    if let Some(profiles) = doc.get_mut("profiles").and_then(toml::Value::as_table_mut) {
        for (_, profile) in profiles.iter_mut() {
            if let Some(profile) = profile.as_table_mut() {
                remove_retired_transfer_throttle(profile);
            }
        }
    }
    doc.insert(
        "schema".to_string(),
        toml::Value::Integer(i64::from(SETTINGS_V2)),
    );
    Ok(doc)
}

/// Removes the retired keyboard and UI choices from a settings table.
fn remove_retired_settings(doc: &mut toml::Table) {
    for (section, key) in [
        ("keyboard", "key_protocol"),
        ("terminal", "alt_screen_mode"),
        ("terminal", "font_smoothing"),
        ("ui", "icon_set"),
        ("ui", "onboarding_done"),
    ] {
        if let Some(table) = doc.get_mut(section).and_then(toml::Value::as_table_mut) {
            table.remove(key);
        }
    }
}

/// `settings.toml` v2 → v3: remove controls the product does not support.
///
/// Removed values are dropped from the base settings and every named profile.
/// `migrate_file` preserves the prior file in its versioned backup before the
/// migrated document is written.
fn settings_v2_to_v3(mut doc: toml::Table) -> Result<toml::Table, MigrateError> {
    remove_retired_settings(&mut doc);
    if let Some(profiles) = doc.get_mut("profiles").and_then(toml::Value::as_table_mut) {
        for (_, profile) in profiles.iter_mut() {
            if let Some(profile) = profile.as_table_mut() {
                remove_retired_settings(profile);
            }
        }
    }
    doc.insert(
        "schema".to_string(),
        toml::Value::Integer(i64::from(SETTINGS_V3)),
    );
    Ok(doc)
}

/// `bookmarks.toml` v0 → v1: the file gains its version mark.
///
/// The same rule as for the settings: the names this format describes
/// (`bookmark`, `folder`) are kept, and **every other name is carried over
/// unchanged** — a `[meta]` table of another program, a key a newer version
/// added. A migration that drops them is a reset, not a migration.
fn bookmarks_v0_to_v1(doc: toml::Table) -> Result<toml::Table, MigrateError> {
    let mut known = toml::Table::new();
    let mut unknown = toml::Table::new();
    for (key, value) in doc {
        if key == "schema" {
            continue;
        }
        if key == "bookmark" || key == "folder" {
            known.insert(key, value);
        } else {
            unknown.insert(key, value);
        }
    }
    let mut out = toml::Table::new();
    out.insert(
        "schema".to_string(),
        toml::Value::Integer(i64::from(crate::defaults::SCHEMA_VERSION)),
    );
    for (key, value) in known {
        out.insert(key, value);
    }
    for (key, value) in unknown {
        out.insert(key, value);
    }
    Ok(out)
}

/// `presets.toml` v0 → v1: the file gains its version mark.
///
/// The same rule as for the settings and the bookmarks: the names this format
/// describes (`preset`, `default`) are kept, and every other name is carried
/// over unchanged.
fn presets_v0_to_v1(doc: toml::Table) -> Result<toml::Table, MigrateError> {
    let mut known = toml::Table::new();
    let mut unknown = toml::Table::new();
    for (key, value) in doc {
        if key == "schema" {
            continue;
        }
        if key == "preset" || key == "default" {
            known.insert(key, value);
        } else {
            unknown.insert(key, value);
        }
    }
    let mut out = toml::Table::new();
    out.insert(
        "schema".to_string(),
        toml::Value::Integer(i64::from(crate::defaults::SCHEMA_VERSION)),
    );
    for (key, value) in known {
        out.insert(key, value);
    }
    for (key, value) in unknown {
        out.insert(key, value);
    }
    Ok(out)
}
