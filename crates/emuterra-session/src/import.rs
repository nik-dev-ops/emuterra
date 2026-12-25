//! The import: `~/.ssh/config`'s hosts as **candidates**, and the writing of one
//! bookmark per chosen alias.
//!
//! ## What an imported bookmark is
//!
//! A **pointer**, not a copy: the bookmark carries the alias and the group and
//! **no values at all**, so the config stays the source of the values it sets. A
//! person who edits `~/.ssh/config` sees the edit in the session they imported,
//! which is the opposite of what a copy would do — a copy is a snapshot that goes
//! stale and nobody knows it went stale.
//!
//! The shape of such a bookmark is [`Bookmark::is_alias_only`]: an empty
//! hostname, an empty user and a port of `0`. The window reads that shape as
//! "this row's values are the config's", and `emt show` prints the config's
//! `file:line` beside every value.
//!
//! ## Why the candidates live here and not in the CLI
//!
//! Because the **window** needs them too, and a list that the window and the command line build
//! separately is a list that shows two different things. The CLI's `emt
//! hosts --all` and the window's checklist read the same function.
//!
//! ## The concrete-alias rule is the parser's
//!
//! [`emuterra_sshconf::is_concrete_alias`] — the same one `emt hosts`
//! uses, so a candidate is a host a person can open and nothing else. A catch-all
//! (`Host *`), a glob (`Host web-*`) and a negation (`Host !x`) are not
//! candidates.
//!
//! ## The one-row-per-alias rule is the parser's too
//!
//! [`emuterra_sshconf::blocks_by_alias`] — an alias the config names **twice**
//! is **one** host (OpenSSH merges the blocks and the first obtained value
//! wins), so the checklist offers it **once** and the import writes **one**
//! bookmark. The same rule is the one the tree and `emt hosts` follow, so
//! the three lists cannot disagree about how many hosts a config has.

use crate::bookmarks::{Bookmark, BookmarkStore};
use crate::ConfigError;
use emuterra_sshconf::{IncludeLoader, ResolveOpts};
use std::path::{Path, PathBuf};

/// One host of `~/.ssh/config` a person may import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The alias — the name the `Host` line gives it.
    pub alias: String,
    /// The file the `Host` line is in.
    ///
    /// The **included** file when the host came from an `Include`, because that
    /// is the file a person has to open to change the host.
    pub file: PathBuf,
    /// The line the `Host` line is on (1-based).
    pub line: u32,
    /// The column-0 comment group the host sits under, if any.
    ///
    /// The **full path** of the group (`INFRASTRUCTURE/STORAGE` for a `##
    /// STORAGE` under `# INFRASTRUCTURE`), segments joined with
    /// [`crate::bookmarks::FOLDER_SEPARATOR`].
    pub group: Option<String>,
    /// The resolved user — what the config says, not what a bookmark would say.
    pub user: String,
    /// The resolved hostname.
    pub hostname: String,
    /// The resolved port.
    pub port: u16,
    /// Whether a bookmark already covers this host.
    ///
    /// "Covers" and not "is named": a bookmark whose `alias` names the host
    /// covers it whatever the bookmark is called, and a bookmark with the same
    /// name covers it too.
    pub imported: bool,
    /// The private key the source names — the bookmark's own `IdentityFile`.
    ///
    /// `None` for a host of the ssh config: the config's `IdentityFile` is
    /// read where the connection is made, and a config import writes a
    /// **pointer** (see the module header), so the value is not copied into
    /// the bookmark. A host that comes from **another program** has no config
    /// to read, so the key it names is copied — and a host that is imported
    /// without its key is a host that asks for a password it did not need.
    pub identity_file: Option<String>,
    /// What the source knows that a bookmark has **no field** for.
    ///
    /// A proxy, a host certificate authority, a Teleport cluster: the
    /// bookmark has no place for them, and a field that is read and dropped is
    /// a field the person believes was imported. The note carries them, and
    /// the importer says which they are.
    pub note: String,
}

impl Candidate {
    /// The `file:line` the host comes from — the same spelling
    /// `emt show` uses.
    ///
    /// **The line is dropped when there is none.** A host of another program
    /// comes from a file whose format has no lines to speak of — an XML
    /// export, a JSON export — and `hosts.rdm:0` is a line number that means
    /// nothing.
    pub fn origin(&self) -> String {
        if self.line == 0 {
            self.file.display().to_string()
        } else {
            format!("{}:{}", self.file.display(), self.line)
        }
    }
}

/// The hosts of the config that a person may import, in the config's order.
///
/// The bookmarks are read to answer `imported`, so a candidate that is already
/// in the store is marked as such and the checklist can leave it out.
///
/// A missing or unreadable bookmarks file is **not** an error: it is a first
/// run, and every candidate is then un-imported.
///
/// The **problems** the parser found are **not** in this answer: a caller that
/// has to tell a person that a line of the config was not read asks
/// [`import_candidates_with_diagnostics`].
pub fn import_candidates(ssh_config: &Path, bookmarks: &Path) -> Vec<Candidate> {
    import_candidates_with_diagnostics(ssh_config, bookmarks).0
}

/// The hosts of the config that a person may import, **and** the problems the
/// parser found in it.
///
/// ## Why the problems come back with the hosts
///
/// Because they are found in the **same reading**: the scan walks every block
/// of the config and of the files it includes, and a line it could not read is
/// a host that is **not** in the list. The diagnostics used to be dropped here,
/// and the window's host manager never learned that a line of the config was
/// skipped — a list that says nothing about the line it could not read is a
/// list that lies about the config.
///
/// The findings are the [`crate::config_report::Finding`]s — the **one**
/// description of a diagnostic that the command line and the window both read,
/// so the note the window draws and the output `emt validate` prints are
/// the same facts.
pub fn import_candidates_with_diagnostics(
    ssh_config: &Path,
    bookmarks: &Path,
) -> (Vec<Candidate>, Vec<crate::config_report::Finding>) {
    let ssh_dir = ssh_config.parent().unwrap_or(Path::new("."));
    let opts = ResolveOpts::new(ssh_dir);
    let parsed = IncludeLoader::parse(ssh_config).0;
    let report = parsed.scan_all(&opts);

    let store =
        BookmarkStore::with_settings(bookmarks.to_path_buf(), ssh_dir.join("settings.toml"));
    let existing = store.load().unwrap_or_default();

    let candidates = emuterra_sshconf::blocks_by_alias(&report.hosts)
        .into_iter()
        // Every concrete alias of a `Host` line is a host (`Host db-1 db-2`),
        // and an alias the config names **twice** is **one** host: OpenSSH
        // merges the blocks and the first obtained value wins. The rule is the
        // config crate's own (`blocks_by_alias`), so the checklist offers the
        // same hosts the tree draws.
        .map(|(alias, blocks)| {
            // The block the candidate is **placed** at: the alias's first one.
            let block = blocks[0];
            let resolved = emuterra_sshconf::resolve_with(&parsed, &alias, &opts);
            Candidate {
                alias: alias.clone(),
                file: block.file.clone(),
                line: block.start_line,
                // The **whole** path (`B/C`), not its leaf: two sub-folders
                // may share a name under two parents, and a folder's key
                // belongs to the hosts directly in **that** folder. A
                // one-level group is its own path, so a config with no `##`
                // headers imports exactly what it imported before.
                group: block
                    .group
                    .as_ref()
                    .filter(|g| !g.is_empty())
                    .map(|g| g.0.join(&crate::bookmarks::FOLDER_SEPARATOR.to_string())),
                user: resolved.user.clone(),
                hostname: resolved.hostname.clone(),
                port: resolved.port,
                imported: is_covered(&existing, &alias),
                // A config import copies **nothing**: the key stays in the
                // config and the note is empty.
                identity_file: None,
                note: String::new(),
            }
        })
        .collect();
    let findings = report
        .diagnostics
        .iter()
        .map(crate::config_report::describe)
        .collect();
    (candidates, findings)
}

/// Marks the candidates a bookmark already covers.
///
/// The importers of the other programs do not read the bookmark store —
/// they read a file that has nothing to do with it — so **one** function
/// answers "is this host already imported" for every importer, and it is
/// this one.
pub fn mark_imported(candidates: &mut [Candidate], existing: &[Bookmark]) {
    for c in candidates.iter_mut() {
        c.imported = is_covered(existing, &c.alias);
    }
}

/// Whether a bookmark already covers this alias.
///
/// **Two ways**, because a bookmark can name a host in two ways: by its own
/// name (`name = "web"`) and by the config alias it overrides
/// (`alias = "web"`). The imported bookmark has **both**, and a bookmark a
/// person made by hand has usually only the first.
fn is_covered(existing: &[Bookmark], alias: &str) -> bool {
    existing.iter().any(|b| bookmark_covers(b, alias))
}

/// Whether **this bookmark** stands for the config's `alias`.
///
/// The one answer to the question, in the one direction it is ever asked.
/// [`is_covered`] and [`covering_bookmarks`] read it, and so does the window's
/// host manager when it decides whether a bookmark is a **second** row for a
/// host the config already listed: a bookmark called `prod-web` whose `alias`
/// is `web-1` covers `web-1`, and a manager that compared only the **name**
/// showed that host twice, against this module's own *"one host, one row"*.
pub fn bookmark_covers(bookmark: &Bookmark, alias: &str) -> bool {
    bookmark.name == alias || bookmark.alias.as_deref().map(str::trim) == Some(alias)
}

/// The bookmarks the store already holds for these aliases.
///
/// The names of the bookmarks that cover an alias — the same rule as
/// [`is_covered`], and **one** rule: a second implementation of "does this
/// bookmark cover this host" is a second answer.
pub fn covering_bookmarks<'a>(existing: &'a [Bookmark], alias: &str) -> Vec<&'a Bookmark> {
    existing
        .iter()
        .filter(|b| bookmark_covers(b, alias))
        .collect()
}

/// Import the given aliases: one bookmark per alias, and **no copied values**.
///
/// ## The group
///
/// The **config's** own column-0 group, unless the caller names one. The
/// config's group is what the host was under before, and the import is a
/// choice of *which* hosts to show — not a rearrangement of them.
///
/// ## Idempotence
///
/// An alias that is already covered is **skipped**, and the file is not
/// touched: the second import of the same alias writes nothing at all, so the
/// file stays byte for byte what it was. That is a property worth having, and it is a property of *not writing*, not of a comparison after the
/// write.
///
/// ## The unknown alias
///
/// An alias that is not a host of the config is [`ConfigError::UnknownAlias`],
/// and the caller decides what that means for the exit code — it is a usage
/// fault, not a broken file.
pub fn import(
    store: &BookmarkStore,
    ssh_config: &Path,
    aliases: &[String],
    group: Option<&str>,
) -> Result<Vec<Bookmark>, ConfigError> {
    let candidates = import_candidates(ssh_config, &store.path);
    let mut created: Vec<Bookmark> = Vec::new();
    for alias in aliases {
        let candidate = candidates
            .iter()
            .find(|c| c.alias == *alias)
            .ok_or_else(|| ConfigError::UnknownAlias {
                alias: alias.clone(),
            })?;
        if candidate.imported {
            continue;
        }
        let bookmark = Bookmark {
            name: candidate.alias.clone(),
            group: group
                .map(str::to_string)
                .or_else(|| candidate.group.clone()),
            // The pointer: the config alias this bookmark stands for.
            alias: Some(candidate.alias.clone()),
            // **No values.** The hostname, the user and the port stay in the
            // config — see the module header.
            ..Bookmark::default()
        };
        store.upsert(bookmark.clone())?;
        created.push(bookmark);
    }
    Ok(created)
}

/// Import the given aliases out of hosts that come from **another program**.
///
/// ## Why this is a second function and not a flag
///
/// A config import writes a **pointer**: the bookmark carries the alias and
/// the config keeps the values it sets. A host that lives in PuTTY, in RDM or
/// in SecureCRT has **no config to point at**, so its bookmark carries the
/// **values** the importer read — the host, the port, the user, the key and
/// the note.
///
/// The two are different **shapes** of bookmark, and a shape decided by a
/// boolean at the call site is a shape two call sites can disagree about.
///
/// ## The group
///
/// The **source's** own group (RDM's folder, SecureCRT's folder, the CSV's
/// group column), unless the caller names one.
///
/// ## Idempotence
///
/// As with the config's import: a host that is already covered is **skipped**
/// and the file is not touched at all.
pub fn import_external(
    store: &BookmarkStore,
    candidates: &[Candidate],
    aliases: &[String],
    group: Option<&str>,
) -> Result<Vec<Bookmark>, ConfigError> {
    let mut created: Vec<Bookmark> = Vec::new();
    for alias in aliases {
        let candidate = candidates
            .iter()
            .find(|c| c.alias == *alias)
            .ok_or_else(|| ConfigError::UnknownCandidate {
                alias: alias.clone(),
            })?;
        if candidate.imported {
            continue;
        }
        let bookmark = Bookmark {
            name: candidate.alias.clone(),
            group: group
                .map(str::to_string)
                .or_else(|| candidate.group.clone()),
            // **No config alias**: this host is not in `~/.ssh/config`, and a
            // pointer to a host that is not there is a bookmark that opens
            // nothing.
            alias: None,
            // The **values**, because there is no config behind them.
            hostname: candidate.hostname.clone(),
            port: candidate.port,
            user: candidate.user.clone(),
            identity_file: candidate.identity_file.clone(),
            note: candidate.note.clone(),
            ..Bookmark::default()
        };
        store.upsert(bookmark.clone())?;
        created.push(bookmark);
    }
    Ok(created)
}
