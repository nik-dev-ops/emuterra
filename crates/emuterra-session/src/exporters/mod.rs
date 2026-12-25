//! The **export**: the sessions, the folder tree and — only when asked — the passwords,
//! written in one of seven formats.
//!
//! ## One set, seven writers
//!
//! Every format is fed by the **same** [`ExportSet`]: the bookmarks in the
//! store's order, each with the values in force (a bookmark that only points at
//! an `~/.ssh/config` alias gets the config's hostname, user and port, the
//! values the sidebar shows), and the **folder tree** — every folder by its full
//! path, in order, **empty folders included**, each with the key it chose. A
//! writer that built its own list could disagree with another writer about what
//! "the sessions" are.
//!
//! ## What lives here and what does not
//!
//! The **cryptography** does not: this crate is what the fast CLI reads its settings with,
//! and an AEAD and a KDF here would put them into every consumer's closure
//! (`crates/emuterra-cli/tests/budget.rs`). So the native format's *payload* is built here
//! ([`native::payload`]) and **sealed** in `emuterra-core::export`, and mRemoteNG's
//! password field is encrypted by a function the caller hands over
//! ([`RenderOptions::mremoteng_cipher`]).
//!
//! ## A password is not a `String` here
//!
//! It is an [`ExportPassword`], whose `Debug` prints `«redacted»` and which has
//! no `Display` and no `Serialize`. This crate does not depend on
//! `emuterra-secrets` (the budget again), so it cannot use `Secret`; the type
//! is the same rule in the one place the rule is needed. A password reaches
//! bytes **only** inside a writer, and only when the caller said
//! `with_passwords`.

pub mod csv;
pub mod json;
pub mod mremoteng;
pub mod mxtsessions;
pub mod native;
pub mod putty;
pub mod xlsx;

use crate::bookmarks::{Bookmark, BookmarkStore};
use crate::hosts::{host_browser, SidebarSource};
use crate::ConfigError;
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// The separator of a folder path — `B/C` is the folder `C` inside `B`.
pub const FOLDER_SEPARATOR: char = '/';

/// The name of the `[[folder]]` table in `bookmarks.toml`.
pub const FOLDER_TABLE: &str = "folder";

/// A folder path in its one written form: the segments trimmed, empty
/// segments dropped, joined with `/`. `None` for a path with no segment.
pub fn folder_path(raw: &str) -> Option<String> {
    let segments: Vec<&str> = raw
        .split(FOLDER_SEPARATOR)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        None
    } else {
        Some(segments.join(&FOLDER_SEPARATOR.to_string()))
    }
}

/// The parent of a folder path — `None` for a top-level folder.
pub fn parent_of(path: &str) -> Option<&str> {
    path.rfind(FOLDER_SEPARATOR).map(|i| &path[..i])
}

/// The last segment of a folder path — what a tree row shows.
pub fn leaf_of(path: &str) -> &str {
    path.rsplit(FOLDER_SEPARATOR).next().unwrap_or(path)
}

/// Whether `path` is `folder` or inside it.
pub fn is_within(path: &str, folder: &str) -> bool {
    path == folder
        || (path.len() > folder.len()
            && path.starts_with(folder)
            && path[folder.len()..].starts_with(FOLDER_SEPARATOR))
}

// ---------------------------------------------------------------------------
// The formats
// ---------------------------------------------------------------------------

/// The seven formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// `.emtexport` — everything, always encrypted with an export passphrase.
    Emuterra,
    /// A documented JSON schema, the tree nested.
    Json,
    /// The columns CSV import reads by default.
    Csv,
    /// One sheet of an Excel workbook, the same columns as the CSV.
    Xlsx,
    /// The usual `.mxtsessions`.
    Mxtsessions,
    /// mRemoteNG's `confCons.xml`.
    Mremoteng,
    /// PuTTY's sessions as a registry file.
    Putty,
}

/// How a format carries a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordCarriage {
    /// Inside an encrypted file only the export passphrase opens.
    Encrypted,
    /// Readable by anyone who opens the file — the second confirmation.
    Plaintext,
    /// Encrypted the way mRemoteNG does it; with mRemoteNG's default master
    /// password that is obfuscation, and the summary says so.
    Mremoteng,
    /// The format has no password field at all.
    Never,
}

/// How a format carries the folder tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeCarriage {
    /// The whole tree: order, empty folders and each folder's key.
    Whole,
    /// The program's own nested folders, empty ones included; no folder keys.
    Nested,
    /// A `folder` column with the full path; empty folders are lost.
    Column,
    /// The folder as a prefix of the session's name; empty folders are lost.
    NamePrefix,
}

impl ExportFormat {
    /// Every format, in the order the window lists them.
    pub const ALL: &'static [ExportFormat] = &[
        ExportFormat::Emuterra,
        ExportFormat::Json,
        ExportFormat::Csv,
        ExportFormat::Xlsx,
        ExportFormat::Mxtsessions,
        ExportFormat::Mremoteng,
        ExportFormat::Putty,
    ];

    /// The name the CLI's `--format` and the setting `export.default_format`
    /// take.
    pub const fn name(self) -> &'static str {
        match self {
            ExportFormat::Emuterra => "emuterra",
            ExportFormat::Json => "json",
            ExportFormat::Csv => "csv",
            ExportFormat::Xlsx => "xlsx",
            ExportFormat::Mxtsessions => "mxtsessions",
            ExportFormat::Mremoteng => "mremoteng",
            ExportFormat::Putty => "putty",
        }
    }

    /// The **catalogue key** of the format's name.
    ///
    /// The name is a **technical** name — *Emuterra (.emtexport, encrypted)* —
    /// and it is the catalogue's, so the window's summary says it in the
    /// reader's language and the command line says it in English.
    pub const fn label_key(self) -> &'static str {
        match self {
            ExportFormat::Emuterra => "export-format.emuterra",
            ExportFormat::Json => "export-format.json",
            ExportFormat::Csv => "export-format.csv",
            ExportFormat::Xlsx => "export-format.xlsx",
            ExportFormat::Mxtsessions => "export-format.mxtsessions",
            ExportFormat::Mremoteng => "export-format.mremoteng",
            ExportFormat::Putty => "export-format.putty",
        }
    }

    /// What a person reads — in **English**.
    ///
    /// The **English** catalogue's row and not the reader's: the command
    /// line's own messages are English whatever the reader's language is, and
    /// a message that is half in one language and half in another is worse
    /// than either. The window's summary reads the reader's row
    /// ([`ExportFormat::label_key`]).
    pub fn label(self) -> String {
        crate::i18n::english_text(self.label_key()).unwrap_or_else(|| self.label_key().to_string())
    }

    /// The file name's usual ending.
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Emuterra => "emtexport",
            ExportFormat::Json => "json",
            ExportFormat::Csv => "csv",
            ExportFormat::Xlsx => "xlsx",
            ExportFormat::Mxtsessions => "mxtsessions",
            ExportFormat::Mremoteng => "xml",
            ExportFormat::Putty => "reg",
        }
    }

    /// A format by its name, case-insensitively.
    pub fn parse(name: &str) -> Option<ExportFormat> {
        ExportFormat::ALL
            .iter()
            .copied()
            .find(|f| f.name().eq_ignore_ascii_case(name.trim()))
    }

    /// How the format carries a password.
    pub fn passwords(self) -> PasswordCarriage {
        match self {
            ExportFormat::Emuterra => PasswordCarriage::Encrypted,
            ExportFormat::Json | ExportFormat::Csv | ExportFormat::Xlsx => {
                PasswordCarriage::Plaintext
            }
            ExportFormat::Mremoteng => PasswordCarriage::Mremoteng,
            ExportFormat::Mxtsessions | ExportFormat::Putty => PasswordCarriage::Never,
        }
    }

    /// How the format carries the folder tree.
    pub fn tree(self) -> TreeCarriage {
        match self {
            ExportFormat::Emuterra => TreeCarriage::Whole,
            ExportFormat::Json | ExportFormat::Mxtsessions | ExportFormat::Mremoteng => {
                TreeCarriage::Nested
            }
            ExportFormat::Csv | ExportFormat::Xlsx => TreeCarriage::Column,
            ExportFormat::Putty => TreeCarriage::NamePrefix,
        }
    }

    /// Whether writing **with** passwords needs the second confirmation —
    /// rule 2: the passwords would be readable by anyone who opens the file.
    pub fn needs_plaintext_confirmation(self) -> bool {
        self.passwords() == PasswordCarriage::Plaintext
    }
}

/// The names of the formats, as one `const` list — what the schema's
/// `export.default_format` allows, read out of [`ExportFormat::ALL`] so a
/// format cannot be added to one list and missed in the other.
pub const FORMAT_NAMES: &[&str] = &format_names();

const fn format_names() -> [&'static str; 7] {
    let mut out = [""; 7];
    let mut i = 0;
    while i < 7 {
        out[i] = ExportFormat::ALL[i].name();
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// The password
// ---------------------------------------------------------------------------

/// A password on its way into an export file.
///
/// `Debug` prints `«redacted»`; there is no `Display` and no `Serialize`, so
/// the only way out is [`ExportPassword::expose`], and only a writer calls it.
/// The bytes are overwritten when the value is dropped — hygiene, not a
/// guarantee: a `String` that was ever reallocated left copies behind, and
/// this crate forbids the `unsafe` that would be needed to be sure.
pub struct ExportPassword(String);

impl ExportPassword {
    /// Wraps a password.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value. Called by a writer, and nowhere else.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl Clone for ExportPassword {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl PartialEq for ExportPassword {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl fmt::Debug for ExportPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

impl Drop for ExportPassword {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.iter_mut().for_each(|b| *b = 0);
        std::hint::black_box(&bytes);
    }
}

// ---------------------------------------------------------------------------
// The set
// ---------------------------------------------------------------------------

/// One folder of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFolder {
    /// The full path, normalised (`PROD/db`).
    pub path: String,
    /// The private key the folder chose for the hosts directly in it, as
    /// the person wrote its path.
    pub identity_file: Option<String>,
    /// Whether the folder chose "generate one for this folder".
    pub generate: bool,
}

impl ExportFolder {
    /// A folder that chose no key.
    pub fn plain(path: &str) -> Self {
        Self {
            path: path.to_string(),
            identity_file: None,
            generate: false,
        }
    }
}

/// One host.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportHost {
    /// The bookmark as it is stored — what the native format carries, so an
    /// import rebuilds the same bookmark (a pointer to a config alias stays a
    /// pointer).
    pub bookmark: Bookmark,
    /// The host name in force.
    pub hostname: String,
    /// The port in force.
    pub port: u16,
    /// The user in force.
    pub user: String,
    /// The credential store's key for the password (`v1/user@host:port`), set
    /// by whoever read the store.
    pub password_key: Option<String>,
    /// The password — `None` unless the export was asked for passwords **and**
    /// the store had one.
    pub password: Option<ExportPassword>,
}

impl ExportHost {
    /// The session's name.
    pub fn name(&self) -> &str {
        &self.bookmark.name
    }

    /// The folder the host is directly in.
    pub fn folder(&self) -> Option<String> {
        self.bookmark.group.as_deref().and_then(folder_path)
    }
}

/// Everything an export writes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExportSet {
    /// Every folder, by full path, in order; a folder's parent comes before
    /// it. Empty folders are here.
    pub folders: Vec<ExportFolder>,
    /// The hosts, in the store's order.
    pub hosts: Vec<ExportHost>,
}

impl ExportSet {
    /// The hosts directly in `folder` (`None` = the root), in order.
    pub fn hosts_in<'a>(&'a self, folder: Option<&'a str>) -> impl Iterator<Item = &'a ExportHost> {
        self.hosts
            .iter()
            .filter(move |h| h.folder().as_deref() == folder)
    }

    /// The folders directly under `parent` (`None` = the root), in order.
    pub fn children_of<'a>(
        &'a self,
        parent: Option<&'a str>,
    ) -> impl Iterator<Item = &'a ExportFolder> {
        self.folders
            .iter()
            .filter(move |f| parent_of(&f.path) == parent)
    }

    /// The folders no host is in, directly or below.
    pub fn empty_folders(&self) -> Vec<&str> {
        self.folders
            .iter()
            .filter(|f| {
                !self
                    .hosts
                    .iter()
                    .any(|h| h.folder().is_some_and(|p| is_within(&p, &f.path)))
            })
            .map(|f| f.path.as_str())
            .collect()
    }

    /// How many hosts carry a password.
    pub fn with_password(&self) -> usize {
        self.hosts.iter().filter(|h| h.password.is_some()).count()
    }

    /// Drops every password — what an export **without** passwords writes.
    pub fn without_passwords(mut self) -> Self {
        for h in &mut self.hosts {
            h.password = None;
        }
        self
    }

    /// Adds a folder (and every ancestor that is missing) at the end, keeping
    /// "a parent before its child".
    pub fn push_folder(&mut self, folder: ExportFolder) {
        let mut ancestors: Vec<String> = Vec::new();
        let mut cur = parent_of(&folder.path);
        while let Some(p) = cur {
            ancestors.push(p.to_string());
            cur = parent_of(p);
        }
        for a in ancestors.into_iter().rev() {
            if !self.folders.iter().any(|f| f.path == a) {
                self.folders.push(ExportFolder::plain(&a));
            }
        }
        match self.folders.iter_mut().find(|f| f.path == folder.path) {
            Some(existing) => {
                if folder.identity_file.is_some() || folder.generate {
                    *existing = folder;
                }
            }
            None => self.folders.push(folder),
        }
    }
}

/// Which sessions an export writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportScope {
    /// Every bookmark and every folder.
    All,
    /// One folder **and everything below it** — the path as the tree shows it.
    Folder(String),
    /// The named hosts, and the folders they are in.
    Hosts(Vec<String>),
}

/// Why an export could not be built or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The bookmark store could not be read.
    Store(String),
    /// `--folder` named a folder that is not in the tree.
    UnknownFolder { folder: String, known: Vec<String> },
    /// The scope named hosts that are not bookmarks.
    UnknownHosts(Vec<String>),
    /// The format cannot do what was asked.
    Unsupported(String),
    /// A writer failed.
    Write(String),
    /// A file to import is not what it claims to be.
    Malformed(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Store(e) => write!(f, "the bookmarks cannot be read: {e}"),
            ExportError::UnknownFolder { folder, known } => {
                if known.is_empty() {
                    write!(
                        f,
                        "there is no folder `{folder}` — there are no folders at all"
                    )
                } else {
                    write!(
                        f,
                        "there is no folder `{folder}` — the folders are: {}",
                        known.join(", ")
                    )
                }
            }
            ExportError::UnknownHosts(names) => write!(
                f,
                "no bookmark named {}",
                names
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            ExportError::Unsupported(m) | ExportError::Write(m) | ExportError::Malformed(m) => {
                f.write_str(m)
            }
        }
    }
}

impl std::error::Error for ExportError {}

impl From<ConfigError> for ExportError {
    fn from(e: ConfigError) -> Self {
        ExportError::Store(e.to_string())
    }
}

/// The `[[folder]]` entries of `bookmarks.toml`, read **as data**: `path`,
/// `identity_file` and `generate`. A file with no such table, or with entries
/// that are not tables, gives what it has — an export is not the place to
/// refuse a hand-edited file.
pub fn read_folder_entries(bookmarks: &Path) -> Vec<ExportFolder> {
    let Ok(text) = std::fs::read_to_string(bookmarks) else {
        return Vec::new();
    };
    let Ok(doc) = toml::from_str::<toml::Table>(&text) else {
        return Vec::new();
    };
    let Some(entries) = doc.get(FOLDER_TABLE).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|e| e.as_table())
        .filter_map(|t| {
            let path = folder_path(t.get("path")?.as_str()?)?;
            Some(ExportFolder {
                path,
                identity_file: t
                    .get("identity_file")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                generate: t.get("generate").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

/// Builds the set: the bookmarks, the values in force, and the folder tree.
///
/// **No password is read here** — this crate has no credential store. The
/// caller that wants passwords fills [`ExportHost::password`] afterwards, and
/// only when the person asked for them.
///
/// ## The folder order
///
/// The `[[folder]]` entries first, in the file's order (so a native import,
/// which writes one entry per folder, gives the same order back), then the
/// folders the bookmarks name that have no entry, in the bookmarks' order.
pub fn export_set(
    store: &BookmarkStore,
    ssh_config: &Path,
    scope: &ExportScope,
) -> Result<ExportSet, ExportError> {
    let bookmarks = store.load()?;
    let browser = host_browser(ssh_config, &store.path, SidebarSource::Bookmarks);
    let mut in_force: BTreeMap<&str, (String, String, u16)> = BTreeMap::new();
    for entry in browser.groups.iter().flat_map(|g| g.hosts.iter()) {
        let hostname = entry.layers.hostname.last().map(|l| l.value.clone());
        let user = entry.layers.user.last().map(|l| l.value.clone());
        let port = entry
            .layers
            .port
            .last()
            .and_then(|l| l.value.parse::<u16>().ok());
        if let (Some(h), Some(u), Some(p)) = (hostname, user, port) {
            in_force.insert(entry.alias.as_str(), (h, u, p));
        }
    }

    let mut set = ExportSet::default();
    for folder in read_folder_entries(&store.path) {
        set.push_folder(folder);
    }
    for b in &bookmarks {
        if let Some(path) = b.group.as_deref().and_then(folder_path) {
            set.push_folder(ExportFolder::plain(&path));
        }
    }
    for b in bookmarks {
        let (hostname, user, port) = in_force.get(b.name.as_str()).cloned().unwrap_or_else(|| {
            (
                if b.hostname.is_empty() {
                    b.name.clone()
                } else {
                    b.hostname.clone()
                },
                b.user.clone(),
                if b.port == 0 {
                    emuterra_sshconf::defaults::DEFAULT_SSH_PORT
                } else {
                    b.port
                },
            )
        });
        set.hosts.push(ExportHost {
            bookmark: b,
            hostname,
            port,
            user,
            password_key: None,
            password: None,
        });
    }
    narrow(set, scope)
}

/// The set, narrowed to a scope.
pub fn narrow(set: ExportSet, scope: &ExportScope) -> Result<ExportSet, ExportError> {
    match scope {
        ExportScope::All => Ok(set),
        ExportScope::Folder(raw) => {
            let Some(folder) = folder_path(raw) else {
                return Ok(set);
            };
            if !set.folders.iter().any(|f| f.path == folder) {
                return Err(ExportError::UnknownFolder {
                    folder,
                    known: set.folders.iter().map(|f| f.path.clone()).collect(),
                });
            }
            let ExportSet { folders, hosts } = set;
            let mut out = ExportSet::default();
            for f in folders {
                if is_within(&f.path, &folder) || is_within(&folder, &f.path) {
                    out.folders.push(f);
                }
            }
            out.hosts = hosts
                .into_iter()
                .filter(|h| h.folder().is_some_and(|p| is_within(&p, &folder)))
                .collect();
            Ok(out)
        }
        ExportScope::Hosts(names) => {
            let unknown: Vec<String> = names
                .iter()
                .filter(|n| !set.hosts.iter().any(|h| h.name() == n.as_str()))
                .cloned()
                .collect();
            if !unknown.is_empty() {
                return Err(ExportError::UnknownHosts(unknown));
            }
            let ExportSet { folders, hosts } = set;
            let hosts: Vec<ExportHost> = hosts
                .into_iter()
                .filter(|h| names.iter().any(|n| n == h.name()))
                .collect();
            let mut out = ExportSet::default();
            for f in folders {
                if hosts
                    .iter()
                    .any(|h| h.folder().is_some_and(|p| is_within(&p, &f.path)))
                {
                    out.folders.push(f);
                }
            }
            out.hosts = hosts;
            Ok(out)
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering and the summary
// ---------------------------------------------------------------------------

/// A function that encrypts one mRemoteNG field — `emuterra-core` hands one
/// over, because the cipher is not in this crate's closure.
pub type FieldCipher<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// What a writer needs besides the set.
#[derive(Clone, Copy)]
pub struct RenderOptions<'a> {
    /// Whether passwords are written. `false` is the default everywhere
    /// (rule 1), and a writer with `false` never calls `expose`.
    pub with_passwords: bool,
    /// mRemoteNG's field cipher — required by [`ExportFormat::Mremoteng`],
    /// which encrypts its `Protected` marker even without passwords.
    pub mremoteng_cipher: Option<FieldCipher<'a>>,
    /// Whether the mRemoteNG file is protected by a password of the person's
    /// own (and not mRemoteNG's default master password).
    pub mremoteng_protected: bool,
    /// The PBKDF2 iterations the mRemoteNG file declares
    /// (`export.mremoteng_kdf_iterations`).
    pub mremoteng_kdf_iterations: u32,
}

impl Default for RenderOptions<'_> {
    fn default() -> Self {
        Self {
            with_passwords: false,
            mremoteng_cipher: None,
            mremoteng_protected: false,
            mremoteng_kdf_iterations: crate::defaults::default_i64(
                "export.mremoteng_kdf_iterations",
            ) as u32,
        }
    }
}

impl fmt::Debug for RenderOptions<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderOptions")
            .field("with_passwords", &self.with_passwords)
            .field("mremoteng_cipher", &self.mremoteng_cipher.is_some())
            .field("mremoteng_protected", &self.mremoteng_protected)
            .field("mremoteng_kdf_iterations", &self.mremoteng_kdf_iterations)
            .finish()
    }
}

/// Writes the set in one of the **plain** formats.
///
/// [`ExportFormat::Emuterra`] is refused: its payload is sealed by
/// `emuterra-core::export`, and a function here that returned the payload
/// under the format's name would be one call away from writing every
/// password in clear text into a file called `.emtexport`.
pub fn render(
    format: ExportFormat,
    set: &ExportSet,
    options: &RenderOptions<'_>,
) -> Result<Vec<u8>, ExportError> {
    if options.with_passwords && format.passwords() == PasswordCarriage::Never {
        return Err(ExportError::Unsupported(format!(
            "the {} format has no password field — export without passwords, or use \
             --format emuterra",
            format.label()
        )));
    }
    match format {
        ExportFormat::Emuterra => Err(ExportError::Unsupported(
            "the Emuterra format is sealed with an export passphrase by emuterra-core".to_string(),
        )),
        ExportFormat::Json => Ok(json::render(set, options.with_passwords)),
        ExportFormat::Csv => Ok(csv::render(set, options.with_passwords).into_bytes()),
        ExportFormat::Xlsx => Ok(xlsx::render(set, options.with_passwords)),
        ExportFormat::Mxtsessions => Ok(mxtsessions::render(set).into_bytes()),
        ExportFormat::Mremoteng => mremoteng::render(set, options).map(String::into_bytes),
        ExportFormat::Putty => Ok(putty::render(set)),
    }
}

/// One note of the summary — a **key** and the numbers the sentence carries.
///
/// ## Why a key and not a sentence
///
/// Because the sentence is the **catalogue's** ([`crate::i18n`]): the window
/// says it in the reader's language and the command line in English, and the
/// two read the same catalogue. A sentence written here would be English in a
/// Serbian window.
///
/// The note is a **fact** and the sentence is its **saying**: the count it
/// carries is the count the sentence's plural follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportNote {
    /// The catalogue key of the note.
    pub key: &'static str,
    /// The numbers the sentence carries.
    pub vars: Vec<(String, String)>,
    /// The count the note's plural follows, when it counts one.
    pub count: Option<u64>,
}

impl ExportNote {
    /// The note's numbers, in the shape the reader takes.
    fn vars(&self) -> Vec<(&str, &str)> {
        self.vars
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }
}

/// What an export wrote — shown **before** the file is written, and again
/// after. It counts; it never carries a value.
///
/// ## The sentences are the **catalogue's**
///
/// The summary holds the **facts** — the counts, the tree's carriage and the
/// notes' keys — and the sentences are built from them by
/// [`ExportSummary::lines`] (the reader's language) and
/// [`ExportSummary::english_lines`] (the command line's own output). Both read
/// the same catalogue, so the two cannot disagree about what an export will
/// carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSummary {
    /// The format.
    pub format: ExportFormat,
    /// How many hosts.
    pub hosts: usize,
    /// How many folders.
    pub folders: usize,
    /// Whether passwords were asked for.
    pub with_passwords: bool,
    /// How many hosts carry a password.
    pub with_password: usize,
    /// How many hosts carry none (rule 5).
    pub without_password: usize,
    /// What the format does with the tree — the **carriage**, not a sentence.
    pub tree: TreeCarriage,
    /// How many **empty** folders the set carries.
    pub empty_folders: usize,
    /// The warnings and the limits of the format, one note each.
    pub notes: Vec<ExportNote>,
}

/// Which language the summary is said in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Words {
    /// The **reader's** language — the window's.
    Reader,
    /// **English** — the command line's own output.
    English,
}

impl Words {
    /// The **key** of a note: the whole key for a note that does not count, and
    /// the prefix plus the category for one that does.
    fn note_key(&self, note: &ExportNote) -> String {
        match note.count {
            Some(count) => format!("{}{}", note.key, self.plural(count).name()),
            None => note.key.to_string(),
        }
    }

    /// The sentence of a key, with its placeholders filled in.
    fn text(&self, key: &str, args: &[(&str, &str)]) -> String {
        match self {
            Words::Reader => crate::i18n::translate_with(key, args),
            // A key **no** catalogue has is answered with the key itself — the
            // same answer [`crate::i18n::Translator::t`] gives.
            Words::English => {
                crate::i18n::english_text_with(key, args).unwrap_or_else(|| key.to_string())
            }
        }
    }

    /// The **plural category** of a count, in this language.
    fn plural(&self, count: u64) -> crate::i18n::PluralCategory {
        match self {
            Words::Reader => crate::i18n::plural_category(count),
            Words::English => crate::i18n::english_plural_category(count),
        }
    }

    /// The **key** of a counted sentence, for the count.
    ///
    /// The prefix names the sentence and the **suffix** is the catalogue's own
    /// category (`plural.rule`): *one*, *few* and *many*. The prefix carries
    /// the hyphen, so the code that writes it and the key it builds are one
    /// string.
    fn counted(&self, prefix: &str, count: u64) -> String {
        format!("{prefix}{}", self.plural(count).name())
    }
}

impl ExportSummary {
    /// The count, as the summary's second row says it — "12 hosts, 9 with a
    /// password, 3 without" — in the **reader's** language.
    pub fn counts(&self) -> String {
        self.counts_in(Words::Reader)
    }

    /// The count, in **English** — the command line's own output.
    pub fn english_counts(&self) -> String {
        self.counts_in(Words::English)
    }

    fn counts_in(&self, words: Words) -> String {
        let hosts = words.text(
            &words.counted("export-summary.hosts-", self.hosts as u64),
            &[("count", &self.hosts.to_string())],
        );
        let passwords = if self.with_passwords {
            words.text(
                &words.counted("export-summary.passwords-", self.without_password as u64),
                &[
                    ("with", &self.with_password.to_string()),
                    ("without", &self.without_password.to_string()),
                ],
            )
        } else {
            words.text("export-summary.passwords-none", &[])
        };
        format!("{hosts}, {passwords}")
    }

    /// Every line of the summary, in the **reader's** language.
    pub fn lines(&self) -> Vec<String> {
        self.lines_in(Words::Reader)
    }

    /// Every line of the summary, in **English** — the command line's own
    /// output.
    pub fn english_lines(&self) -> Vec<String> {
        self.lines_in(Words::English)
    }

    /// The tree's sentence, in **English** — the command line's own JSON.
    pub fn english_tree(&self) -> String {
        self.tree_sentence(Words::English)
    }

    /// The notes' sentences, in **English** — the command line's own JSON.
    pub fn english_notes(&self) -> Vec<String> {
        self.notes
            .iter()
            .map(|note| {
                let vars = note.vars();
                Words::English.text(&Words::English.note_key(note), &vars)
            })
            .collect()
    }

    fn lines_in(&self, words: Words) -> Vec<String> {
        let mut out = vec![words.text(
            "export-summary.format",
            &[("format", &words.text(self.format.label_key(), &[]))],
        )];
        out.push(self.counts_in(words));
        let tree = self.tree_sentence(words);
        out.push(words.text(
            &words.counted("export-summary.folders-", self.folders as u64),
            &[("count", &self.folders.to_string()), ("tree", &tree)],
        ));
        for note in &self.notes {
            let vars = note.vars();
            out.push(words.text(&words.note_key(note), &vars));
        }
        out
    }

    /// The tree's sentence — what the format does with the folder tree.
    ///
    /// The **empty folders'** clause is a clause and not a sentence: it hangs
    /// off the carriage that drops them, and the two are one row.
    fn tree_sentence(&self, words: Words) -> String {
        let key = match (self.tree, self.format) {
            (TreeCarriage::Whole, _) => "export-summary.tree-whole",
            (TreeCarriage::Nested, ExportFormat::Json) => "export-summary.tree-nested-json",
            (TreeCarriage::Nested, ExportFormat::Mxtsessions) => {
                "export-summary.tree-nested-mxtsessions"
            }
            (TreeCarriage::Nested, _) => "export-summary.tree-nested-mremoteng",
            (TreeCarriage::Column, _) => "export-summary.tree-column",
            (TreeCarriage::NamePrefix, _) => "export-summary.tree-prefix",
        };
        let empty = if self.drops_empty_folders() && self.empty_folders > 0 {
            words.text(
                &words.counted("export-summary.empty-folders-", self.empty_folders as u64),
                &[("count", &self.empty_folders.to_string())],
            )
        } else {
            String::new()
        };
        words.text(key, &[("empty", &empty)])
    }

    /// Whether the format **drops** the empty folders.
    fn drops_empty_folders(&self) -> bool {
        matches!(self.tree, TreeCarriage::Column | TreeCarriage::NamePrefix)
    }
}

/// The summary of an export — what it will write, counted.
pub fn summary(format: ExportFormat, set: &ExportSet, with_passwords: bool) -> ExportSummary {
    let with_password = if with_passwords {
        set.with_password()
    } else {
        0
    };
    let empty = set.empty_folders().len();

    let mut notes: Vec<ExportNote> = Vec::new();
    match format.passwords() {
        PasswordCarriage::Never => notes.push(ExportNote {
            key: match format {
                ExportFormat::Mxtsessions => "export-summary.note-no-passwords-mxtsessions",
                _ => "export-summary.note-no-passwords-putty",
            },
            vars: Vec::new(),
            count: None,
        }),
        PasswordCarriage::Plaintext if with_passwords => notes.push(ExportNote {
            key: "export-summary.note-plaintext",
            vars: Vec::new(),
            count: None,
        }),
        PasswordCarriage::Mremoteng if with_passwords => notes.push(ExportNote {
            key: "export-summary.note-mremoteng",
            vars: Vec::new(),
            count: None,
        }),
        PasswordCarriage::Encrypted => notes.push(ExportNote {
            key: "export-summary.note-encrypted",
            vars: Vec::new(),
            count: None,
        }),
        _ => {}
    }
    let pointers = set
        .hosts
        .iter()
        .filter(|h| h.bookmark.is_alias_only())
        .count();
    if pointers > 0 && format != ExportFormat::Emuterra {
        notes.push(ExportNote {
            // The **prefix**: the count's category is added to it.
            key: "export-summary.note-aliases-",
            vars: vec![("count".to_string(), pointers.to_string())],
            count: Some(pointers as u64),
        });
    }
    match format {
        ExportFormat::Mxtsessions => notes.push(ExportNote {
            key: "export-summary.note-mxtsessions-unverified",
            vars: Vec::new(),
            count: None,
        }),
        ExportFormat::Mremoteng => notes.push(ExportNote {
            key: "export-summary.note-mremoteng-key",
            vars: Vec::new(),
            count: None,
        }),
        ExportFormat::Putty if set.hosts.iter().any(|h| h.bookmark.identity_file.is_some()) => {
            notes.push(ExportNote {
                key: "export-summary.note-putty-key",
                vars: Vec::new(),
                count: None,
            })
        }
        _ => {}
    }

    ExportSummary {
        format,
        hosts: set.hosts.len(),
        folders: set.folders.len(),
        with_passwords,
        with_password,
        without_password: if with_passwords {
            set.hosts.len() - with_password
        } else {
            0
        },
        tree: format.tree(),
        empty_folders: empty,
        notes,
    }
}

/// Escapes text for an XML attribute or element, and drops the characters
/// XML 1.0 cannot carry at all.
pub(crate) fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push_str(&format!("&#{};", c as u32)),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// The columns of the CSV and the Excel sheet.
pub const TABLE_COLUMNS: &[&str] = &[
    "name",
    "host",
    "port",
    "user",
    "folder",
    "identity_file",
    "note",
];

/// The password's column, added only when passwords are written.
pub const PASSWORD_COLUMN: &str = "password";

/// One row of the table, as strings, in [`TABLE_COLUMNS`] order (plus the
/// password when `with_passwords`).
pub(crate) fn table_row(h: &ExportHost, with_passwords: bool) -> Vec<String> {
    let mut row = vec![
        h.name().to_string(),
        h.hostname.clone(),
        h.port.to_string(),
        h.user.clone(),
        h.folder().unwrap_or_default(),
        h.bookmark.identity_file.clone().unwrap_or_default(),
        h.bookmark.note.clone(),
    ];
    if with_passwords {
        row.push(
            h.password
                .as_ref()
                .map(|p| p.expose().to_string())
                .unwrap_or_default(),
        );
    }
    row
}

/// The header of the table.
pub(crate) fn table_header(with_passwords: bool) -> Vec<String> {
    let mut header: Vec<String> = TABLE_COLUMNS.iter().map(|s| (*s).to_string()).collect();
    if with_passwords {
        header.push(PASSWORD_COLUMN.to_string());
    }
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_paths_are_normalised() {
        assert_eq!(folder_path(" B / C/ "), Some("B/C".to_string()));
        assert_eq!(folder_path("/"), None);
        assert_eq!(parent_of("B/C"), Some("B"));
        assert_eq!(parent_of("B"), None);
        assert_eq!(leaf_of("B/C"), "C");
        assert!(is_within("B/C", "B"));
        assert!(!is_within("BC", "B"));
    }

    #[test]
    fn the_format_names_round_trip_and_are_one_list() {
        for f in ExportFormat::ALL {
            assert_eq!(ExportFormat::parse(f.name()), Some(*f));
        }
        assert_eq!(FORMAT_NAMES.len(), ExportFormat::ALL.len());
    }

    #[test]
    fn a_password_never_prints() {
        let p = ExportPassword::new("MARKER-SECRET-123");
        assert_eq!(format!("{p:?}"), "«redacted»");
    }

    #[test]
    fn push_folder_puts_parents_first() {
        let mut set = ExportSet::default();
        set.push_folder(ExportFolder::plain("A/B/C"));
        let paths: Vec<&str> = set.folders.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["A", "A/B", "A/B/C"]);
    }
}
