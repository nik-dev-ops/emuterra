//! **Which key** an install or a rotation gives a host — one key per folder, a
//! key per host, or a file the person chose — and the **facts** a folder's
//! checklist is built from.
//!
//! ## The precedence, in one function
//!
//! [`effective_key`] is the whole rule, so the window, the CLI and the
//! checklist cannot answer it three ways:
//!
//! 1. the **explicit choice of this run** (`--key host|<path>`, the dialog's
//!    *Key* row) — `--key group` means "the folder's key", whatever the folder
//!    chose;
//! 2. the folder's **chosen** key (`[[folder]]` in `bookmarks.toml`): a file,
//!    or "generate one for this folder";
//! 3. the folder's **generated** key, when `ssh.key_scope` is `group`;
//! 4. a key of the host's **own** — `ssh.key_scope = host`, or a host in no
//!    folder.
//!
//! ## Direct members only
//!
//! A folder's key belongs to the hosts **directly** in that folder: with `B` =
//! {host4, host5} and its sub-folder `B/C` = {host6, host7, host8}, `B`'s key
//! is host4's and host5's and `B/C` has its own. A folder is named by its
//! **full path**, so two sub-folders called `C` under two parents are two
//! folders with two keys — the file name is a slug of the path, not of the last
//! label.
//!
//! ## The folder's key file
//!
//! `<key_dir>/group-<path-slug>_<type>`, and after a rotation of the shared key
//! `…-2`, `…-3`: the **highest** suffix is the folder's current key. The name
//! is a fact on disk, so the checklist can be rebuilt from the files and the
//! bookmarks at any time — closing and reopening a panel loses nothing.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use emuterra_session::bookmarks::{normalise_folder, Bookmark, BookmarkStore, FolderKey};
use emuterra_sshconf::diagnostics::Diagnostic;
use emuterra_sshconf::{
    glob_matches, Directive, IncludeLoader, Item, ResolveOpts, ResolvedHost, TokenCtx,
};
use emuterra_sshcore::keygen::KeyType;

use crate::connect::{existing_identity_files, expand_identity};

/// The values of `ssh.key_scope`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KeyScope {
    /// The hosts directly in one folder share one key — the default.
    #[default]
    Group,
    /// Every host gets a key of its own.
    Host,
}

impl KeyScope {
    /// The values the schema allows, in its order.
    pub const ALL: &'static [&'static str] = &["group", "host"];

    /// The value as the setting spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            KeyScope::Group => "group",
            KeyScope::Host => "host",
        }
    }

    /// The scope a setting names, or `None` for a value the schema refuses.
    pub fn parse(name: &str) -> Option<KeyScope> {
        match name.trim() {
            "group" => Some(KeyScope::Group),
            "host" => Some(KeyScope::Host),
            _ => None,
        }
    }

    /// The scope `ssh.key_scope` names in `settings`, the schema's default for
    /// anything else.
    pub fn from_settings(settings: &emuterra_session::Settings) -> KeyScope {
        let name = settings
            .get_str("ssh.key_scope")
            .map(str::to_string)
            .unwrap_or_else(|| {
                emuterra_session::defaults::default_str("ssh.key_scope").to_string()
            });
        KeyScope::parse(&name).unwrap_or_default()
    }
}

/// The **explicit** choice of one run — `--key group|host|<path>` and the
/// dialog's *Key* row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyChoice {
    /// The folder's key, whatever the folder chose.
    Group,
    /// A new key for this host only.
    Host,
    /// An existing private key file.
    File(PathBuf),
}

impl KeyChoice {
    /// The choice a word names: `group`, `host`, or a path. An empty value is
    /// "no explicit choice" and answers `None`.
    pub fn parse(text: &str) -> Option<KeyChoice> {
        match text.trim() {
            "" => None,
            "group" => Some(KeyChoice::Group),
            "host" => Some(KeyChoice::Host),
            path => Some(KeyChoice::File(expand_identity(path))),
        }
    }

    /// The choice as the *Key* row and `--key` write it.
    pub fn as_text(&self) -> String {
        match self {
            KeyChoice::Group => "group".to_string(),
            KeyChoice::Host => "host".to_string(),
            KeyChoice::File(path) => path.display().to_string(),
        }
    }
}

/// The key a run actually uses — the answer of [`effective_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyTarget {
    /// A key of the host's own, `<alias>_<type>_<date>`.
    Own,
    /// The generated key of the folder with this path.
    Folder(String),
    /// An existing private key file.
    File(PathBuf),
}

impl KeyTarget {
    /// A sentence for a status line and the CLI: which key this is.
    pub fn describe(&self) -> String {
        match self {
            KeyTarget::Own => "a key of the host's own".to_string(),
            KeyTarget::Folder(path) => format!("the generated key of the folder {path}"),
            KeyTarget::File(path) => format!("the key file {}", path.display()),
        }
    }
}

/// The precedence, as one function — see the module's header.
///
/// `folder` is the host's folder path (`None` for a host in no folder) and
/// `chosen` is what that folder chose in `bookmarks.toml`.
pub fn effective_key(
    explicit: Option<&KeyChoice>,
    folder: Option<&str>,
    chosen: Option<&FolderKey>,
    scope: KeyScope,
) -> KeyTarget {
    match explicit {
        Some(KeyChoice::Host) => return KeyTarget::Own,
        Some(KeyChoice::File(path)) => return KeyTarget::File(path.clone()),
        Some(KeyChoice::Group) | None => {}
    }
    let Some(folder) = folder.map(normalise_folder).filter(|f| !f.is_empty()) else {
        // A host in no folder has nobody to share a key with.
        return KeyTarget::Own;
    };
    match chosen {
        Some(FolderKey::File(file)) => KeyTarget::File(expand_identity(file)),
        Some(FolderKey::Generate) => KeyTarget::Folder(folder),
        None if scope == KeyScope::Group || explicit == Some(&KeyChoice::Group) => {
            KeyTarget::Folder(folder)
        }
        None => KeyTarget::Own,
    }
}

/// The folder path as a file name: lower case, letters and digits kept, every
/// other run of characters one `-`, and the path's separator a `--`, so
/// `B/C` and `B-C` are two names.
pub fn folder_slug(path: &str) -> String {
    let segments: Vec<String> = emuterra_session::bookmarks::folder_segments(path)
        .into_iter()
        .map(|segment| {
            let mut out = String::new();
            for c in segment.chars() {
                if c.is_ascii_alphanumeric() {
                    out.push(c.to_ascii_lowercase());
                } else if !out.ends_with('-') {
                    out.push('-');
                }
            }
            out.trim_matches('-').to_string()
        })
        .map(|s| if s.is_empty() { "x".to_string() } else { s })
        .collect();
    segments.join("--")
}

/// The base name of a folder's key: `group-<path-slug>_<type>`.
pub fn folder_key_stem(path: &str, key_type: KeyType) -> String {
    format!("group-{}_{}", folder_slug(path), key_type.as_str())
}

/// The suffix of a file name that is one of the folder's keys: `1` for the
/// base name, `n` for `<base>-n`, `None` for anything else.
fn folder_key_suffix(name: &str, stem: &str) -> Option<u32> {
    let rest = name.strip_prefix(stem)?;
    if rest.is_empty() {
        return Some(1);
    }
    rest.strip_prefix('-')?
        .parse::<u32>()
        .ok()
        .filter(|n| *n >= 2)
}

/// The folder's keys in `key_dir`, as `(suffix, path)`.
fn folder_keys(key_dir: &Path, path: &str, key_type: KeyType) -> Vec<(u32, PathBuf)> {
    let stem = folder_key_stem(path, key_type);
    let Ok(entries) = std::fs::read_dir(key_dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            folder_key_suffix(&name, &stem).map(|n| (n, e.path()))
        })
        .collect()
}

/// The folder's **current** key: the one with the highest suffix, if any.
pub fn current_folder_key(key_dir: &Path, path: &str, key_type: KeyType) -> Option<PathBuf> {
    folder_keys(key_dir, path, key_type)
        .into_iter()
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

/// The name the folder's **next** key gets — one past the highest suffix, so
/// the newest key is always the current one even after an older one was
/// retired (renamed away).
pub fn next_folder_key_stem(key_dir: &Path, path: &str, key_type: KeyType) -> String {
    let stem = folder_key_stem(path, key_type);
    match folder_keys(key_dir, path, key_type)
        .into_iter()
        .map(|(n, _)| n)
        .max()
    {
        None => stem,
        Some(n) => format!("{stem}-{}", n + 1),
    }
}

/// Whether a path **as a bookmark wrote it** (`~/.ssh/…` kept) and a path on
/// disk are the same file.
pub fn same_key_file(written: &str, path: &Path) -> bool {
    same_path(&expand_identity(written), path)
}

/// Whether two paths are the same file — compared as written and, when both
/// exist, as their canonical forms.
pub fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The file names OpenSSH offers for a host that names no `IdentityFile`.
const DEFAULT_KEY_NAMES: [&str; 6] = [
    "id_rsa",
    "id_ecdsa",
    "id_ecdsa_sk",
    "id_ed25519",
    "id_ed25519_sk",
    "id_dsa",
];

/// Why a replaced private key file keeps its name although no saved host
/// points at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyHold {
    /// The ssh config names it, at these places.
    ConfigNames(Vec<String>),
    /// These folders chose it as the key of their hosts.
    FolderKey(Vec<String>),
    /// It has a default name, so every host without an `IdentityFile` uses it.
    DefaultName,
    /// Who else uses it could not be read.
    Unreadable(String),
}

impl KeyHold {
    /// The word the command line's JSON carries.
    pub fn as_str(&self) -> &'static str {
        match self {
            KeyHold::ConfigNames(_) => "ssh-config",
            KeyHold::FolderKey(_) => "folder-key",
            KeyHold::DefaultName => "default-name",
            KeyHold::Unreadable(_) => "unreadable",
        }
    }

    /// The reason in English, for the command line.
    pub fn describe(&self) -> String {
        match self {
            KeyHold::ConfigNames(places) => {
                format!("the ssh config names it ({})", places.join(", "))
            }
            KeyHold::FolderKey(folders) => {
                format!("it is the chosen key of the folder {}", folders.join(", "))
            }
            KeyHold::DefaultName => {
                "it has a default name, which every host without an IdentityFile uses".to_string()
            }
            KeyHold::Unreadable(problem) => {
                format!("who else uses it cannot be checked: {problem}")
            }
        }
    }
}

/// Whether `path` has one of the default names.
pub fn has_default_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            DEFAULT_KEY_NAMES
                .iter()
                .any(|d| d.eq_ignore_ascii_case(name))
        })
}

/// Whether any `IdentityFile` of the ssh config names `identity`: every block,
/// included files too. A config that cannot be read holds the key.
pub fn config_hold(ssh_config: &Path, identity: &Path) -> Option<KeyHold> {
    match ssh_config.try_exists() {
        Ok(false) => return None,
        Ok(true) => {}
        Err(e) => {
            return Some(KeyHold::Unreadable(format!(
                "{}: {e}",
                ssh_config.display()
            )))
        }
    }
    let (config, _) = IncludeLoader::parse(ssh_config);
    let mut walk = ConfigWalk {
        ssh_dir: key_dir_of(ssh_config),
        identity,
        tokens: TokenCtx::from_env(),
        seen: HashSet::new(),
        places: Vec::new(),
        problem: unreadable(&config.diagnostics),
    };
    walk.items(&config.stream, 0);
    match walk.problem {
        _ if !walk.places.is_empty() => Some(KeyHold::ConfigNames(walk.places)),
        Some(problem) => Some(KeyHold::Unreadable(problem)),
        None => None,
    }
}

/// The first diagnostic that means a part of the config was not read.
fn unreadable(diagnostics: &[Diagnostic]) -> Option<String> {
    diagnostics.iter().find_map(|d| match d {
        Diagnostic::UnreadableFile { path, error } => Some(format!("{}: {error}", path.display())),
        Diagnostic::IncludeDepth { path, .. } => {
            Some(format!("{}: included too deeply", path.display()))
        }
        _ => None,
    })
}

struct ConfigWalk<'a> {
    ssh_dir: PathBuf,
    identity: &'a Path,
    tokens: TokenCtx,
    seen: HashSet<PathBuf>,
    places: Vec<String>,
    problem: Option<String>,
}

impl ConfigWalk<'_> {
    fn items(&mut self, items: &[Item], depth: usize) {
        let mut block = String::new();
        for item in items {
            match item {
                Item::HostBegin { patterns, .. } => block = format!("Host {}", patterns.join(" ")),
                Item::MatchBegin { .. } => block = "Match".to_string(),
                Item::MatchEnd { .. } => block.clear(),
                Item::Dir(d) if d.key.eq_ignore_ascii_case("IdentityFile") => {
                    if self.names_identity(&d.value) {
                        let at = format!("{}:{}", d.file.display(), d.line);
                        self.places.push(if block.is_empty() {
                            at
                        } else {
                            format!("{block}, {at}")
                        });
                    }
                }
                Item::Dir(d) if d.key.eq_ignore_ascii_case("Include") => self.include(d, depth),
                _ => {}
            }
        }
    }

    fn include(&mut self, directive: &Directive, depth: usize) {
        // A path that depends on the host cannot be followed for all of them.
        let fixed = directive.value.replace("%d", "").replace("%u", "");
        if fixed.contains('%') || fixed.contains("${") {
            self.problem
                .get_or_insert_with(|| format!("Include {} depends on the host", directive.value));
            return;
        }
        let loader = IncludeLoader::new();
        if depth >= loader.max_depth {
            self.problem
                .get_or_insert_with(|| format!("Include {}: too deep", directive.value));
            return;
        }
        let (items, diagnostics) = loader.expand(
            directive,
            &self.tokens,
            &ResolveOpts::new(self.ssh_dir.clone()),
            &mut self.seen,
            depth + 1,
        );
        if let Some(problem) = unreadable(&diagnostics) {
            self.problem.get_or_insert(problem);
        }
        self.items(&items, depth + 1);
    }

    /// Whether one `IdentityFile` value can mean the key. A token that depends
    /// on the host matches anything.
    fn names_identity(&self, value: &str) -> bool {
        let home = self.tokens.home.display().to_string();
        let mut out = String::new();
        let mut chars = value.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '%' => match chars.next() {
                    Some('d') => out.push_str(&home),
                    Some('u') => out.push_str(&self.tokens.local_user),
                    Some('%') => out.push('%'),
                    _ => out.push('*'),
                },
                '$' if chars.peek() == Some(&'{') => {
                    chars.by_ref().find(|c| *c == '}');
                    out.push('*');
                }
                c => out.push(c),
            }
        }
        if let Some(rest) = out.strip_prefix('~') {
            if rest.is_empty() || rest.starts_with(['/', '\\']) {
                out = format!("{home}{rest}");
            }
        }
        let out = out.strip_suffix(".pub").unwrap_or(&out);
        let written = self.ssh_dir.join(out);
        if out.contains('*') {
            let flat = |p: &Path| p.to_string_lossy().replace('\\', "/");
            glob_matches(&flat(&written), &flat(self.identity))
        } else {
            same_path(&written, self.identity)
        }
    }
}

/// The private key a host uses today: the bookmark's own `IdentityFile`
/// override when the file is there, then the first of the config's
/// `IdentityFile`s that is on disk. `None` — the host has no private key, and
/// the button reads *Install key…*.
pub fn current_identity(bookmark: Option<&Bookmark>, resolved: &ResolvedHost) -> Option<PathBuf> {
    if let Some(file) = bookmark.and_then(Bookmark::identity_file) {
        let path = expand_identity(file);
        if path.exists() {
            return Some(path);
        }
    }
    existing_identity_files(&resolved.identity_files)
        .into_iter()
        .next()
}

/// The alias a bookmark connects to: its `alias`, or its name.
pub fn alias_of(bookmark: &Bookmark) -> String {
    bookmark
        .alias
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .unwrap_or(bookmark.name.as_str())
        .to_string()
}

/// The folder path of a bookmark, normalised — `None` when it is in no folder.
pub fn folder_of(bookmark: &Bookmark) -> Option<String> {
    bookmark
        .group
        .as_deref()
        .map(normalise_folder)
        .filter(|p| !p.is_empty())
}

/// What a run does for a host: an **install** when it has no private key, a
/// **rotation** when it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// The host has no private key: a key is installed beside its password.
    Install,
    /// The host has a private key: it is replaced.
    Rotate,
}

impl Operation {
    /// The word the checklist and the CLI print.
    pub fn as_str(self) -> &'static str {
        match self {
            Operation::Install => "install",
            Operation::Rotate => "rotate",
        }
    }
}

/// Whether a host of a folder is on the folder's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberState {
    /// The host's bookmark points at the folder's current key.
    Done,
    /// It does not (yet).
    NotDone,
}

impl MemberState {
    /// The word a row carries beside its colour — colour is never the only
    /// signal.
    pub fn as_str(self) -> &'static str {
        match self {
            MemberState::Done => "done",
            MemberState::NotDone => "not done",
        }
    }
}

/// One host directly in a folder, and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderMember {
    /// The bookmark's name — the row's label.
    pub name: String,
    /// The alias the host connects to.
    pub alias: String,
    /// The private key the host uses today.
    pub identity: Option<PathBuf>,
    /// Whether that is the folder's key.
    pub state: MemberState,
    /// What a *Run* of this row does.
    pub operation: Operation,
}

/// A folder, its key, and its **direct** hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderStatus {
    /// The folder's normalised path.
    pub path: String,
    /// The key the folder's hosts get.
    pub target: KeyTarget,
    /// The file of that key, when there is one yet.
    pub key: Option<PathBuf>,
    /// The hosts directly in the folder, in the bookmarks' order.
    pub members: Vec<FolderMember>,
}

/// The **facts** of a folder: which key its hosts should share, and which of
/// them point at it — read from the bookmarks and the key directory every
/// time, so a panel that is reopened shows the same states.
///
/// Only the hosts **directly** in the folder: a sub-folder's hosts are the
/// sub-folder's.
pub fn folder_status(
    path: &str,
    ssh_config: &Path,
    store: &BookmarkStore,
    scope: KeyScope,
    key_type: KeyType,
) -> Result<FolderStatus, String> {
    let path = normalise_folder(path);
    let bookmarks = store.load().map_err(|e| e.to_string())?;
    let chosen = store.folder_key(&path).map_err(|e| e.to_string())?;
    let target = effective_key(None, Some(&path), chosen.as_ref(), scope);
    let key_dir = key_dir_of(ssh_config);
    let key = match &target {
        KeyTarget::Own => None,
        KeyTarget::Folder(folder) => current_folder_key(&key_dir, folder, key_type),
        KeyTarget::File(file) => Some(file.clone()),
    };
    let members = bookmarks
        .iter()
        .filter(|b| folder_of(b).as_deref() == Some(path.as_str()))
        .map(|b| {
            let alias = alias_of(b);
            let resolved = crate::resolve_bookmark(b, ssh_config);
            let identity = current_identity(Some(b), &resolved);
            let done = match (&target, &key, &identity) {
                // No shared key: a host is done when it has a key at all.
                (KeyTarget::Own, _, Some(_)) => true,
                (_, Some(key), Some(identity)) => same_path(identity, key),
                _ => false,
            };
            FolderMember {
                name: b.name.clone(),
                alias,
                operation: if identity.is_some() {
                    Operation::Rotate
                } else {
                    Operation::Install
                },
                identity,
                state: if done {
                    MemberState::Done
                } else {
                    MemberState::NotDone
                },
            }
        })
        .collect();
    Ok(FolderStatus {
        path,
        target,
        key,
        members,
    })
}

/// The directory new keys are written to: the ssh config's own directory —
/// `~/.ssh` in the product — and not a constant.
pub fn key_dir_of(ssh_config: &Path) -> PathBuf {
    ssh_config
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_precedence_is_run_then_folder_choice_then_scope() {
        let file = FolderKey::File("/k/chosen".to_string());
        assert_eq!(
            effective_key(None, Some("B/C"), None, KeyScope::Group),
            KeyTarget::Folder("B/C".to_string())
        );
        assert_eq!(
            effective_key(None, Some("B/C"), None, KeyScope::Host),
            KeyTarget::Own
        );
        assert_eq!(
            effective_key(
                None,
                Some("B/C"),
                Some(&FolderKey::Generate),
                KeyScope::Host
            ),
            KeyTarget::Folder("B/C".to_string())
        );
        assert_eq!(
            effective_key(None, Some("B"), Some(&file), KeyScope::Group),
            KeyTarget::File(PathBuf::from("/k/chosen"))
        );
        assert_eq!(
            effective_key(
                Some(&KeyChoice::Host),
                Some("B"),
                Some(&file),
                KeyScope::Group
            ),
            KeyTarget::Own
        );
        assert_eq!(
            effective_key(
                Some(&KeyChoice::File(PathBuf::from("/k/run"))),
                Some("B"),
                Some(&file),
                KeyScope::Group
            ),
            KeyTarget::File(PathBuf::from("/k/run"))
        );
        assert_eq!(
            effective_key(Some(&KeyChoice::Group), Some("B"), None, KeyScope::Host),
            KeyTarget::Folder("B".to_string())
        );
        assert_eq!(
            effective_key(Some(&KeyChoice::Group), None, None, KeyScope::Group),
            KeyTarget::Own,
            "a host in no folder has nobody to share a key with"
        );
    }

    #[test]
    fn the_config_is_read_through_includes_tokens_and_home() {
        let dir = tempfile::tempdir().expect("a directory");
        let config = dir.path().join("config");
        // Nothing is written under the home: the paths only have to be equal.
        let home = emuterra_sshconf::home_dir().expect("a home");
        let key = home.join(".ssh").join("no_such_key_for_this_test");
        for line in [
            "IdentityFile ~/.ssh/no_such_key_for_this_test",
            "IdentityFile %d/.ssh/no_such_key_for_this_test",
            "IdentityFile ~/.ssh/no_such_%h_for_this_test",
        ] {
            std::fs::write(&config, "Include extra.conf\n").expect("the config");
            std::fs::write(dir.path().join("extra.conf"), format!("Host a\n {line}\n"))
                .expect("the included file");
            assert!(
                matches!(config_hold(&config, &key), Some(KeyHold::ConfigNames(_))),
                "{line}"
            );
        }
        assert_eq!(config_hold(&config, &home.join("other_key")), None);
    }

    #[test]
    fn a_config_that_cannot_be_read_holds_the_key() {
        let dir = tempfile::tempdir().expect("a directory");
        let config = dir.path().join("config");
        std::fs::create_dir(&config).expect("a directory where the file should be");
        assert!(matches!(
            config_hold(&config, &dir.path().join("work_key")),
            Some(KeyHold::Unreadable(_))
        ));
        assert_eq!(
            config_hold(&dir.path().join("none"), &dir.path().join("work_key")),
            None,
            "no config names nothing"
        );
    }

    #[test]
    fn the_slug_is_of_the_whole_path() {
        assert_eq!(folder_slug("B/C"), "b--c");
        assert_eq!(folder_slug("A/C"), "a--c");
        assert_ne!(folder_slug("B/C"), folder_slug("B-C"));
        assert_eq!(folder_slug(" Web Servers / EU "), "web-servers--eu");
    }

    #[test]
    fn the_suffix_rule_reads_only_the_folders_own_names() {
        let stem = "group-b_ed25519";
        assert_eq!(folder_key_suffix("group-b_ed25519", stem), Some(1));
        assert_eq!(folder_key_suffix("group-b_ed25519-3", stem), Some(3));
        assert_eq!(folder_key_suffix("group-b_ed25519.pub", stem), None);
        assert_eq!(
            folder_key_suffix("group-b_ed25519.retired-2026-10-20", stem),
            None
        );
        assert_eq!(folder_key_suffix("group-b_ed25519-x", stem), None);
    }
}
