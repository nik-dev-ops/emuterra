use crate::{load_ssh_config, resolve_ssh_config, Ctx, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK};
use emuterra_session::filter::{matches_in, parse_query, FilterMode, HostFacts, Query};
use emuterra_sshconf::resolve_with;
use std::path::PathBuf;

fn hosts_report(
    cfg: &emuterra_sshconf::ParsedConfig,
    opts: &emuterra_sshconf::ResolveOpts,
) -> emuterra_sshconf::resolve::ScanReport {
    let needs_scan = cfg.stream.iter().any(|item| match item {
        emuterra_sshconf::parser::Item::GroupComment { .. } => true,
        emuterra_sshconf::parser::Item::Dir(d) => d.key.eq_ignore_ascii_case("Include"),
        _ => false,
    });
    if needs_scan {
        return cfg.scan_all(opts);
    }
    emuterra_sshconf::resolve::ScanReport {
        diagnostics: cfg.diagnostics.clone(),
        files: cfg
            .source()
            .map(|path| vec![path.to_path_buf()])
            .unwrap_or_default(),
        hosts: cfg.host_blocks(),
    }
}

/// `emt hosts` — the inventory of `~/.ssh/config`, in the human or the JSON
/// shape.
///
/// The list comes from `scan_all` and not from `host_blocks()`: `Include` is no
/// longer resolved at load time, so the main file does not know by itself about
/// the hosts of its included files. `scan_all` is the same pass over the stream
/// that `resolve` uses, only without the restriction to the active branches, so
/// the list cannot diverge from what the resolution sees.
///
/// ## `--all`
///
/// The config's hosts **and** the bookmarks, each row saying which it is
/// (`source`) and where it comes from (`origin` — the `file:line` of the `Host`
/// line, or the bookmarks file).
///
/// The two lists are **not** merged: a host that is in both files appears
/// twice, once as each. The two rows carry different values — the config's and
/// the bookmark's — and a list that showed only one of them would hide a value
/// that is really in force. The `source` column is what tells them apart.
pub fn run(ctx: &Ctx, filter: Option<&str>, all: bool) -> u8 {
    let path = match resolve_ssh_config(ctx.ssh_config.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("✗ {e}");
            return EXIT_CONFIG;
        }
    };
    let (cfg, opts) = load_ssh_config(&path);
    let report = hosts_report(&cfg, &opts);

    // The **query**, parsed once: a term is a subsequence of the alias and
    // `user:`, `group:`, `port:` and `host:` are the resolved values.
    let query: Option<Query> = filter.map(parse_query);
    // The filter mode is a setting and loading settings crosses the filesystem
    // boundary. An unfiltered inventory never reads it, so do not pay for that
    // load on the common `hosts --json` path.
    let mode = match &query {
        Some(_) => match filter_mode(ctx) {
            Ok(mode) => Some(mode),
            Err(e) => return crate::settings_fault(&e),
        },
        None => None,
    };
    // The credential store's keys, listed **once** for the whole listing — one
    // keyring query, not one per host.
    let store = Store::new(ctx);
    let mut rows: Vec<Row> = emuterra_sshconf::blocks_by_alias(&report.hosts)
        .into_iter()
        // `Host *` and `Host ?x` are patterns, not aliases — they are not shown
        // as hosts, the same as the negations `!foo`, which exclude rather than
        // add. `blocks_by_alias` leaves them out.
        //
        // **One row per alias**: OpenSSH merges the blocks that name the same
        // alias, so the alias is one host — and the row is placed at its
        // **first** block, whose values are the ones in force.
        .map(|(alias, blocks)| {
            let b = blocks[0];
            Row::from_config(
                &cfg,
                &opts,
                ConfigRowSource {
                    alias: &alias,
                    file: &b.file,
                    line: b.start_line,
                    group: b.group.as_ref().and_then(|g| g.leaf()).map(str::to_string),
                    group_path: b.group.as_ref().and_then(group_path),
                },
                &store,
            )
        })
        .filter(|r| match &query {
            Some(q) => {
                matches_in(&r.facts(), q, mode.expect("a query has a filter mode")).is_some()
            }
            None => true,
        })
        .collect();
    rows.sort_by(|a, b| a.alias.cmp(&b.alias));

    if all {
        // The bookmarks, after the config's hosts. A bookmark that is **over** a
        // config host is a row of its own: its values are the bookmark's, and
        // the row says so.
        for bm in bookmark_rows(ctx, &cfg, &opts, &store) {
            if let Some(q) = &query {
                if matches_in(&bm.facts(), q, mode.expect("a query has a filter mode")).is_none() {
                    continue;
                }
            }
            rows.push(bm);
        }
    }

    if ctx.json {
        let arr: Vec<serde_json::Value> = rows.iter().map(Row::to_json).collect();
        println!("{}", serde_json::to_string_pretty(&arr).unwrap_or_default());
    } else if rows.is_empty() {
        eprintln!(
            "{}",
            crate::i18n::t_with(
                "cmd.hosts.none",
                &[("where", &emuterra_session::display_path(&path))]
            )
        );
        eprintln!("  {}", crate::i18n::t("cmd.hosts.not-readable"));
    } else {
        println!(
            "{}\n",
            crate::i18n::t_counted(
                [
                    "cmd.hosts.count.one",
                    "cmd.hosts.count.few",
                    "cmd.hosts.count.many",
                ],
                rows.len(),
                &[
                    ("count", &rows.len().to_string()),
                    ("files", &report.files.len().to_string()),
                    (
                        "file",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.file.one",
                                "cmd.noun.file.few",
                                "cmd.noun.file.many",
                            ],
                            report.files.len(),
                        ),
                    ),
                    ("where", &emuterra_session::display_path(&path)),
                ],
            )
        );
        if all {
            println!(
                "  {:<28} {:<22} {:<6} {:<14} {:<10} {:<12} {}",
                crate::i18n::t("cmd.table.alias"),
                crate::i18n::t("cmd.table.hostname"),
                crate::i18n::t("cmd.table.port"),
                crate::i18n::t("cmd.table.user"),
                crate::i18n::t("cmd.table.source"),
                crate::i18n::t("cmd.table.group"),
                crate::i18n::t("cmd.table.origin")
            );
            for r in &rows {
                println!(
                    "  {} {} {:<6} {} {:<10} {} {}",
                    crate::table::pad(&r.alias, 28),
                    crate::table::pad(&r.hostname, 22),
                    r.port,
                    crate::table::pad(&r.user, 14),
                    r.source,
                    crate::table::pad(r.group.as_deref().unwrap_or("—"), 12),
                    r.origin
                );
            }
        } else {
            println!(
                "  {:<28} {:<22} {:<6} {:<14} {}",
                crate::i18n::t("cmd.table.alias"),
                crate::i18n::t("cmd.table.hostname"),
                crate::i18n::t("cmd.table.port"),
                crate::i18n::t("cmd.table.user"),
                crate::i18n::t("cmd.table.key")
            );
            for r in &rows {
                println!(
                    "  {} {} {:<6} {} {}",
                    crate::table::pad(&r.alias, 28),
                    crate::table::pad(&r.hostname, 22),
                    r.port,
                    crate::table::pad(&r.user, 14),
                    r.key_summary()
                );
            }
        }
    }
    EXIT_OK
}

/// The bookmarks as rows, for `--all`.
///
/// A bookmark that sets **no** value of its own — the shape the import writes —
/// shows the **config's** values, because that is what is in force for it. The
/// row still says `bookmark`, because the file it is in is the bookmarks file.
fn bookmark_rows(
    ctx: &Ctx,
    cfg: &emuterra_sshconf::ParsedConfig,
    opts: &emuterra_sshconf::ResolveOpts,
    store: &Store,
) -> Vec<Row> {
    let Some(path) = ctx.bookmarks_path.as_ref() else {
        return Vec::new();
    };
    let bookmark_store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        path.clone(),
        ctx.settings_path
            .clone()
            .unwrap_or_else(|| PathBuf::from("settings.toml")),
    );
    let Ok(all) = bookmark_store.load() else {
        return Vec::new();
    };
    all.into_iter()
        .map(|b| {
            // The pointer: the config's values, resolved through the alias the
            // bookmark names — and the **resolution** itself, because the
            // badges' facts come from it.
            let resolved = if b.is_alias_only() {
                let alias = b
                    .alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .unwrap_or(b.name.as_str());
                Some(resolve_with(cfg, alias, opts))
            } else {
                None
            };
            let (hostname, user, port) = match &resolved {
                Some(r) => (r.hostname.clone(), r.user.clone(), r.port),
                None => (b.hostname.clone(), b.user.clone(), b.port),
            };
            Row {
                alias: b.name.clone(),
                hostname: hostname.clone(),
                port,
                user: user.clone(),
                legacy: false,
                key: None,
                port_origin: "default".into(),
                source: "bookmark",
                origin: emuterra_session::display_path(path),
                // The **path**, in both columns: the printed one is what the
                // column has always shown (the import writes `INFRA/STORAGE`,
                // not the leaf), and the query's one is the same string, so a
                // `group:` query means the same folder in the window and here.
                group: b.group.clone(),
                group_path: b.group.clone(),
                tags: b.tags.clone(),
                // The **badges**: the resolution the row's values came from,
                // and the bookmark's own facts.
                badges: badges_of(
                    &b.name,
                    &hostname,
                    port,
                    &user,
                    resolved.as_ref(),
                    Some(&b),
                    store,
                ),
            }
        })
        .collect()
}

struct Row {
    alias: String,
    hostname: String,
    port: u16,
    user: String,
    legacy: bool,
    key: Option<String>,
    /// Where the **port** came from: `config:12` or `default`.
    ///
    /// The port is the one value the resolution can point at a line for, so it
    /// is the one the row names.
    port_origin: String,
    /// Which file the row is from: `config` or `bookmark`.
    source: &'static str,
    /// Where the row comes from: the `file:line` of the `Host` line, or the
    /// bookmarks file.
    origin: String,
    /// The group the row is in, when it is in one.
    group: Option<String>,
    /// The group's **path** — the same string the sidebar's folders are named
    /// by, so `group:PROD` means the same thing in the window and here.
    group_path: Option<String>,
    /// The row's **badges**, in the design's order.
    badges: Vec<String>,
    tags: Vec<String>,
}

impl Row {
    /// The values a query is matched against.
    ///
    /// The **resolved** ones: the user, the port and the host name the row
    /// prints, and the group's path. A `user:` query in the shell and a
    /// `user:` query in the sidebar must mean the same host.
    fn facts(&self) -> HostFacts {
        HostFacts {
            alias: self.alias.clone(),
            user: self.user.clone(),
            group: self.group_path.clone().unwrap_or_default(),
            port: self.port.to_string(),
            hostname: self.hostname.clone(),
            tags: self.tags.clone(),
        }
    }
}

/// The group's path, joined the way the sidebar's folders are joined.
///
/// The separator is the **bookmark store's** one, because that is what the
/// folders are named by — a second spelling of the same path is a second
/// answer to "which group is this host in".
fn group_path(group: &emuterra_sshconf::groups::GroupPath) -> Option<String> {
    if group.is_empty() {
        return None;
    }
    Some(
        group
            .0
            .join(&emuterra_session::bookmarks::FOLDER_SEPARATOR.to_string()),
    )
}

/// How the filter matches: `ui.sidebar_filter_mode`.
///
/// The **same setting** the sidebar's filter reads, so the window and the command line
/// answer a query the same way — and a person who turned the fuzzy rule off
/// gets the old rule in both.
///
/// The settings come from **the one loader** ([`Ctx::settings_lenient`]), so
/// that a `--profile` that changes the mode changes it here too.
fn filter_mode(ctx: &Ctx) -> Result<FilterMode, crate::SettingsError> {
    let settings = ctx.settings_lenient()?;
    Ok(emuterra_session::filter::mode_from_settings(&settings))
}

/// Where a config row comes from — the **five** facts of the block it was read
/// from.
///
/// ## Why a struct and not five arguments
///
/// Because the row's own builder grew a sixth (`store`, for the badges) and a
/// function of eight arguments is a function nobody can read. The five travel
/// together — they are the block's alias, its file, its line and its two
/// groups — so they are one thing.
struct ConfigRowSource<'a> {
    alias: &'a str,
    file: &'a std::path::Path,
    line: u32,
    group: Option<String>,
    group_path: Option<String>,
}

impl Row {
    fn from_config(
        cfg: &emuterra_sshconf::ParsedConfig,
        opts: &emuterra_sshconf::ResolveOpts,
        from: ConfigRowSource<'_>,
        store: &Store,
    ) -> Row {
        let ConfigRowSource {
            alias,
            file,
            line,
            group,
            group_path,
        } = from;
        let h = resolve_with(cfg, alias, opts);
        // legacy = the user explicitly asked for SHA-1/3des algorithms
        let legacy = h.kex.iter().any(|k| k.ends_with("-sha1"))
            || h.ciphers.iter().any(|c| c.contains("3des"))
            || h.host_keys.iter().any(|k| k == "ssh-rsa");
        Row {
            alias: alias.to_string(),
            hostname: h.hostname.clone(),
            port: h.port,
            user: h.user.clone(),
            legacy,
            key: h.identity_files.first().cloned(),
            port_origin: h
                .origins
                .get("port")
                .map(|o| format!("config:{}", o.line))
                .unwrap_or_else(|| "default".into()),
            source: "config",
            origin: format!("{}:{}", file.display(), line),
            group,
            group_path,
            tags: Vec::new(),
            badges: badges_of(alias, &h.hostname, h.port, &h.user, Some(&h), None, store),
        }
    }

    /// The name of the key file, not the whole path: `~/.ssh/db_key` is shown as
    /// `db_key`. `rsplit_once` is `None` **exactly** for a path without `/`, so
    /// `k` as the file name is an explicit branch; `rsplit('/').next()` would
    /// always give `Some` (rsplit is `split(..).rev()` and yields at least one
    /// item), and the arm over that `Option` would be an arm that cannot be
    /// executed. Pin: the claim is in
    /// `tests/cli.rs::hosts_shows_the_key_name_and_not_the_full_path`.
    fn key_summary(&self) -> String {
        let mut s = String::new();
        if let Some(k) = &self.key {
            s.push_str(k.rsplit_once('/').map_or(k, |(_, name)| name));
        }
        if self.legacy {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str("[legacy]");
        }
        if s.is_empty() {
            "—".into()
        } else {
            s
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "alias": self.alias,
            "hostname": self.hostname,
            "port": self.port,
            "user": self.user,
            "identity_file": self.key,
            "legacy": self.legacy,
            "source": self.source,
            "origin": self.origin,
            "group": self.group,
            "port_origin": self.port_origin,
            "badges": self.badges,
        })
    }
}

/// The **badges** of one host, in the design's order.
fn badges_of(
    alias: &str,
    hostname: &str,
    port: u16,
    user: &str,
    resolved: Option<&emuterra_sshconf::ResolvedHost>,
    bookmark: Option<&emuterra_session::bookmarks::Bookmark>,
    store: &Store,
) -> Vec<String> {
    let mut facts = emuterra_session::hosts::badge_facts(alias, resolved, bookmark);
    facts.password_key = Some(emuterra_session::hosts::StoreKeys::password_key(
        store, user, hostname, port,
    ));
    emuterra_session::hosts::badges(&facts, &store.index)
        .into_iter()
        .map(|b| b.key().to_string())
        .collect()
}

/// The credential store, as the **badges** see it.
///
/// ## Why the store is listed **once**
///
/// Because the alternative is one keyring query **per host**, and a listing of
/// eighty hosts would then ask the operating system's keychain eighty times.
struct Store {
    index: emuterra_session::hosts::StoreIndex,
}

#[cfg(feature = "trust")]
impl Store {
    /// The store the **product** uses, and the keys it holds.
    ///
    /// ## Why the store is **chosen** and not built
    ///
    /// Because `secrets.backend` decides and the **one** function that knows
    /// about both backends is `crate::store::selected` — a store that the
    /// window builds one way and the CLI another is two stores, and
    /// `crates/emuterra-cli/tests/password.rs` says so in a test.
    ///
    /// ## Why the **vault** is not listed
    ///
    /// Because listing a vault means **asking** for its master password, and
    /// `emt hosts` is a listing nobody asked a question in. So the vault's
    /// keys are unknown here, and the saved-password badge is absent — the safe
    /// direction, and the same answer the window gives at start-up.
    fn new(ctx: &Ctx) -> Self {
        let selected = crate::store::selected(ctx, std::sync::Arc::new(RefusingUnlocker));
        let index = if selected.backend == emuterra_secrets::backend::Backend::Keyring {
            match selected.store.list() {
                Ok(keys) => {
                    emuterra_session::hosts::StoreIndex::from_keys(keys.into_iter().map(|k| k.user))
                }
                Err(_) => emuterra_session::hosts::StoreIndex::empty(),
            }
        } else {
            emuterra_session::hosts::StoreIndex::empty()
        };
        Self { index }
    }
}

/// The store in a build **without** the credential store.
///
/// The default build has no keyring — it is 96 packages on Linux and this build
/// is measured at 48 — so the saved-password badge is not there. The **shipped**
/// build has the `trust` feature and lists the store.
#[cfg(not(feature = "trust"))]
impl Store {
    fn new(_ctx: &Ctx) -> Self {
        Self {
            index: emuterra_session::hosts::StoreIndex::empty(),
        }
    }
}

/// An unlocker that **never** asks.
///
/// The vault's master password is asked through an unlocker, and a **listing**
/// must not ask: `emt hosts` is a command about the hosts, and a question
/// in the middle of it is a question nobody asked. So the store is built with
/// this one, and the vault's keys stay unknown.
#[cfg(feature = "trust")]
struct RefusingUnlocker;

#[cfg(feature = "trust")]
impl emuterra_secrets::VaultUnlocker for RefusingUnlocker {
    fn ask(
        &self,
        _path: &std::path::Path,
        _what: emuterra_secrets::Ask,
        _last_error: Option<&str>,
    ) -> Result<emuterra_secrets::UnlockAnswer, String> {
        Err("this command does not ask for the vault's master password".to_string())
    }
}

impl emuterra_session::hosts::StoreKeys for Store {
    fn keys(&self) -> Vec<String> {
        self.index.keys()
    }

    fn password_key(&self, user: &str, host: &str, port: u16) -> String {
        password_key(user, host, port)
    }
}

/// The **store key** of a host's password — in a build with the credential store.
///
/// ## Why the format is not written out here
///
/// Because `v1/{user}@{host}:{port}` is the **credential store's** format and
/// this crate must not carry a second copy of it: the store's own function builds
/// the key.
#[cfg(feature = "trust")]
fn password_key(user: &str, host: &str, port: u16) -> String {
    emuterra_secrets::SecretKey::ssh(host, port, user).user
}

/// The **store key** of a host's password — in a build **without** the store.
///
/// The format belongs to the store, and a build that has no store has no key to
/// offer: the badge that depends on it is absent, and that is the same answer
/// the empty index gives.
#[cfg(not(feature = "trust"))]
fn password_key(_user: &str, _host: &str, _port: u16) -> String {
    String::new()
}
/// An alias is "concrete" if it contains no wildcard (`*`, `?`) and is not a
/// negation (`!`). Such a row represents one host that can be opened.
/// The parser's, so that this list and the window's session tree cannot disagree
/// about what a session is. It was defined here and re-implemented in
/// `emuterra-ui`, and the two copies could drift.
pub use emuterra_sshconf::is_concrete_alias;

/// A helper for the message "I did not find X, did you mean…": Levenshtein over
/// the aliases, without a dependency.
pub fn suggest<'a>(input: &str, candidates: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut scored: Vec<(usize, &str)> = candidates
        .map(|c| (distance(input, c), c))
        .filter(|(d, _)| *d <= 3)
        .collect();
    scored.sort_by_key(|(d, _)| *d);
    scored
        .into_iter()
        .take(5)
        .map(|(_, c)| c.to_string())
        .collect()
}

pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// The message for an unknown host, and the exit code.
///
/// The **message** and not the printing: a command that computes its output
/// (`Output`) has to hand the same words back as the one that prints them,
/// and two spellings of "no host named" would be two answers.
pub fn not_found_message(alias: &str, suggestions: Vec<String>) -> (String, u8) {
    let mut text = format!("✗ no host named `{alias}`\n");
    if suggestions.is_empty() {
        text.push_str("  list available hosts: emt hosts\n");
    } else {
        text.push_str(&format!("  did you mean: {}\n", suggestions.join(", ")));
    }
    (text, EXIT_NOT_FOUND)
}

/// Prints the message of [`not_found_message`] and returns its code.
pub fn not_found(alias: &str, suggestions: Vec<String>) -> u8 {
    let (text, code) = not_found_message(alias, suggestions);
    eprint!("{text}");
    code
}

#[cfg(test)]
mod tests {
    use super::hosts_report;

    #[test]
    fn simple_config_inventory_matches_the_full_scan() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config");
        std::fs::write(
            &config_path,
            "Host web-1\n    HostName 192.0.2.1\n    User tester\n\nHost db-1\n    Port 2200\n",
        )
        .unwrap();
        let cfg = emuterra_sshconf::IncludeLoader::parse(&config_path).0;
        let opts = emuterra_sshconf::ResolveOpts::new(dir.path());

        let fast = hosts_report(&cfg, &opts);
        let full = cfg.scan_all(&opts);
        assert_eq!(fast.hosts, full.hosts);
        assert_eq!(fast.files, full.files);
    }

    #[test]
    fn group_comments_keep_the_full_scan_path() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config");
        std::fs::write(&config_path, "# PROD\nHost web-1\n    User tester\n").unwrap();
        let cfg = emuterra_sshconf::IncludeLoader::parse(&config_path).0;
        let opts = emuterra_sshconf::ResolveOpts::new(dir.path());
        let report = hosts_report(&cfg, &opts);
        let full = cfg.scan_all(&opts);
        assert_eq!(report.hosts, full.hosts);
        assert_eq!(report.files, full.files);
        assert_eq!(report.hosts[0].group.as_ref().unwrap().0, ["PROD"]);
    }
}
