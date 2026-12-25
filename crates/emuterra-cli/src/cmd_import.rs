//! `emt import` — the import of session files, including those of **other programs**.
//!
//! ## What it does
//!
//! Two shapes, one command:
//!
//! * `emt import <alias>…` — the **ssh config's** hosts. One bookmark per
//!   alias, and **no copied values**: the bookmark points at the config alias
//!   (`alias = …`) and the config stays the source of the values it sets. The
//!   sidebar then shows the host, because the sidebar lists the bookmarks.
//! * `emt import --from putty|rdm|securecrt|csv <path> [alias…]` — the
//!   hosts of **another program**. A host that lives in PuTTY has no config
//!   to point at, so its bookmark carries the **values** the importer read.
//!
//! ## Nothing is written without being asked for
//!
//! With `--from`, the command **lists** the candidates it found and writes
//! **nothing** until the person says which hosts to import — by naming them
//! or by giving `--all`. `--dry-run` says the same and forbids the write
//! whatever else is on the command line.
//!
//! ## The exit codes
//!
//! * `0` — the hosts were imported, **or** there was nothing to do (an alias
//!   that is already imported is skipped and reported, and the file is not
//!   touched at all);
//! * `2` — a usage fault: an alias is not a host of the config, the
//!   `--from` name is not a program, the `--map` does not name a column;
//! * `8` — the store could not be written, or the file that was read is not
//!   what it claims to be.

use crate::{cmd_hosts::suggest, Ctx, EXIT_CONFIG, EXIT_OK, EXIT_USAGE};
use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::importers::{csv::CsvMapping, ImportSource};
use emuterra_session::ConfigError;
use std::path::PathBuf;

/// What the command was asked to do.
#[derive(Debug, Clone, Default)]
pub struct ImportArgs<'a> {
    /// The positional arguments.
    ///
    /// Without `--from` they are the **aliases** of the ssh config. With
    /// `--from` the **first** is the path of the file to read and the rest are
    /// the aliases to import.
    pub targets: &'a [String],
    /// The group to put them in (the source's own group by default)
    pub group: Option<&'a str>,
    /// The program to import from — `putty`, `rdm`, `securecrt` or `csv`.
    pub from: Option<&'a str>,
    /// The column mapping, for the CSV.
    pub map: Option<&'a str>,
    /// Import **every** candidate that was found.
    pub all: bool,
    /// List the candidates and write nothing.
    pub dry_run: bool,
    /// Read the export passphrase from standard input (the native export).
    pub passphrase_stdin: bool,
}

/// `emt import <alias>… [--group G]` and
/// `emt import --from <program> <path> [alias…] [--map …] [--all] [--dry-run]`.
pub fn run(ctx: &Ctx, args: &ImportArgs) -> u8 {
    match args.from {
        Some(from) => run_from(ctx, args, from),
        None => run_config(ctx, args),
    }
}

/// The import of the **ssh config's** hosts.
fn run_config(ctx: &Ctx, args: &ImportArgs) -> u8 {
    let (store, ssh_config) = match paths(ctx) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("✗ {e}");
            return EXIT_CONFIG;
        }
    };
    let aliases = args.targets;
    if aliases.is_empty() {
        // The config's import needs **names**: it imports the aliases it is
        // given, and "every alias of the config" is `emt hosts`. An empty
        // list is a usage fault and not an empty import — the command that
        // imports nothing must say so rather than print a sentence about
        // nothing.
        eprintln!("✗ {}", crate::i18n::t("cmd.import.name-them"));
        return EXIT_USAGE;
    }

    // The candidates first, so an unknown alias is refused **before** anything is
    // written: a command that imports two of three aliases and then refuses the
    // third has done half of what was asked in an order nobody asked for.
    let candidates = emuterra_session::import::import_candidates(&ssh_config, &store.path);
    let mut unknown: Vec<&str> = Vec::new();
    for alias in aliases {
        if !candidates.iter().any(|c| c.alias == *alias) {
            unknown.push(alias);
        }
    }
    if !unknown.is_empty() {
        for alias in &unknown {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with("cmd.import.no-host", &[("alias", alias)])
            );
            let suggestions = suggest(alias, candidates.iter().map(|c| c.alias.as_str()));
            if suggestions.is_empty() {
                eprintln!("  {}", crate::i18n::t("cmd.import.list-hosts"));
            } else {
                eprintln!(
                    "  {}",
                    crate::i18n::t_with("cmd.did-you-mean", &[("names", &suggestions.join(", "))])
                );
            }
        }
        return EXIT_USAGE;
    }

    let created = match emuterra_session::import::import(&store, &ssh_config, aliases, args.group) {
        Ok(v) => v,
        Err(e) => return error(e),
    };

    // The ones that were asked for and were **not** created: already imported.
    let skipped: Vec<&String> = aliases
        .iter()
        .filter(|a| !created.iter().any(|b| &b.name == *a))
        .collect();

    if ctx.json {
        let value = serde_json::json!({
            "path": store.path.display().to_string(),
            "imported": created.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
            "skipped": skipped.iter().map(|a| (*a).clone()).collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else if created.is_empty() {
        // "Nothing to do" is **not** a failure: the person asked for a host that
        // is already there, and the file is byte for byte what it was.
        eprintln!(
            "{}",
            crate::i18n::t_with(
                "cmd.import.nothing-to-import",
                &[
                    (
                        "what",
                        &skipped
                            .iter()
                            .map(|a| format!("`{a}`"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_counted(
                [
                    "cmd.import.imported.one",
                    "cmd.import.imported.few",
                    "cmd.import.imported.many",
                ],
                created.len(),
                &[
                    ("count", &created.len().to_string()),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
        for b in &created {
            println!(
                "  {} {} {}",
                crate::table::pad(&b.name, 28),
                crate::table::pad(b.group.as_deref().unwrap_or("—"), 12),
                b.alias.as_deref().unwrap_or("—")
            );
        }
        if !skipped.is_empty() {
            println!(
                "  {}",
                crate::i18n::t_with(
                    "cmd.import.already-imported",
                    &[(
                        "names",
                        &skipped
                            .iter()
                            .map(|a| (*a).clone())
                            .collect::<Vec<_>>()
                            .join(", "),
                    )],
                )
            );
        }
    }
    EXIT_OK
}

/// The import of the hosts of **another program**.
fn run_from(ctx: &Ctx, args: &ImportArgs, from: &str) -> u8 {
    let Some(source) = ImportSource::parse(from) else {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with(
                "cmd.import.not-a-program",
                &[
                    ("name", from),
                    (
                        "names",
                        &ImportSource::ALL
                            .iter()
                            .map(|s| s.name())
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                ],
            )
        );
        return EXIT_USAGE;
    };

    // The **native** export is not a list of candidates — it is a whole tree,
    // and it is read by its own path.
    if source == ImportSource::Emuterra {
        return run_native(ctx, args);
    }

    // The **first** positional is the path of the file; the rest are the hosts
    // to import. PuTTY is the one source that may have no path at all: on
    // Windows its sessions live in the registry.
    let (path, aliases) = match args.targets.split_first() {
        Some((path, rest)) => (Some(PathBuf::from(path)), rest.to_vec()),
        None => (None, Vec::new()),
    };
    if source != ImportSource::Putty && path.is_none() {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with(
                "cmd.import.needs-source-file",
                &[("source", source.label())]
            )
        );
        return EXIT_USAGE;
    }

    // The mapping, for the CSV: the person's `--map`, or the guess out of the
    // header row.
    let mapping = match (source, args.map, path.as_deref()) {
        (ImportSource::Csv, Some(spec), Some(path)) => {
            let text = match emuterra_session::importers::read_to_string(path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("✗ {e}");
                    return EXIT_CONFIG;
                }
            };
            match CsvMapping::parse(spec, &emuterra_session::importers::csv::csv_header(&text)) {
                Ok(m) => Some(m),
                Err(e) => {
                    eprintln!("✗ {e}");
                    return EXIT_USAGE;
                }
            }
        }
        (ImportSource::Csv, None, Some(path)) => {
            let text = match emuterra_session::importers::read_to_string(path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("✗ {e}");
                    return EXIT_CONFIG;
                }
            };
            Some(CsvMapping::guess(
                &emuterra_session::importers::csv::csv_header(&text),
            ))
        }
        _ => None,
    };

    let imported = match emuterra_session::importers::candidates_from(
        source,
        path.as_deref(),
        mapping.as_ref(),
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("✗ {e}");
            return EXIT_CONFIG;
        }
    };

    let (store, _ssh_config) = match paths(ctx) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("✗ {e}");
            return EXIT_CONFIG;
        }
    };
    let existing = store.load().unwrap_or_default();
    let mut candidates = imported.candidates.clone();
    emuterra_session::import::mark_imported(&mut candidates, &existing);

    // The hosts that were asked for and are not among the candidates: a
    // **usage** fault, and it is refused **before** anything is written.
    let unknown: Vec<&String> = aliases
        .iter()
        .filter(|a| !candidates.iter().any(|c| &c.alias == *a))
        .collect();
    if !unknown.is_empty() {
        for alias in &unknown {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with(
                    "cmd.import.no-host-in-file",
                    &[("alias", alias), ("source", source.label())]
                )
            );
            let suggestions = suggest(alias, candidates.iter().map(|c| c.alias.as_str()));
            if suggestions.is_empty() {
                eprintln!(
                    "  {}",
                    crate::i18n::t_with("cmd.import.list-found", &[("source", source.name())])
                );
            } else {
                eprintln!(
                    "  {}",
                    crate::i18n::t_with("cmd.did-you-mean", &[("names", &suggestions.join(", "))])
                );
            }
        }
        return EXIT_USAGE;
    }

    // What to import: the named hosts, or **all** of them, or nothing at all.
    let chosen: Vec<String> = if args.all {
        candidates
            .iter()
            .filter(|c| !c.imported)
            .map(|c| c.alias.clone())
            .collect()
    } else {
        aliases.to_vec()
    };

    if ctx.json {
        let value = serde_json::json!({
            "source": source.name(),
            "path": path.as_ref().map(|p| p.display().to_string()),
            "candidates": candidates.iter().map(|c| serde_json::json!({
                "alias": c.alias,
                "user": c.user,
                "hostname": c.hostname,
                "port": c.port,
                "group": c.group,
                "identity_file": c.identity_file,
                "note": c.note,
                "origin": c.origin(),
                "imported": c.imported,
            })).collect::<Vec<_>>(),
            "skipped": imported.skipped.iter().map(|s| serde_json::json!({
                "name": s.name,
                "reason": s.reason,
            })).collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else {
        println!(
            "{}",
            crate::i18n::t_counted(
                [
                    "cmd.import.found.one",
                    "cmd.import.found.few",
                    "cmd.import.found.many",
                ],
                candidates.len(),
                &[
                    ("count", &candidates.len().to_string()),
                    (
                        "where",
                        &match path.as_deref() {
                            Some(p) => emuterra_session::display_path(p),
                            None => source.label().to_string(),
                        },
                    ),
                ],
            )
        );
        for c in &candidates {
            println!(
                "  {} {} {} {}{}",
                crate::table::pad(&c.alias, 28),
                crate::table::pad(&format!("{}@{}:{}", c.user, c.hostname, c.port), 12),
                crate::table::pad(c.group.as_deref().unwrap_or("—"), 28),
                c.origin(),
                if c.imported {
                    format!("  {}", crate::i18n::t("cmd.import.already"))
                } else {
                    String::new()
                }
            );
            if !c.note.is_empty() {
                println!(
                    "      {}",
                    crate::i18n::t_with("cmd.import.note", &[("note", &c.note)])
                );
            }
        }
        for s in &imported.skipped {
            println!(
                "  {}",
                crate::i18n::t_with(
                    "cmd.import.skipped",
                    &[("name", &s.name), ("why", &s.reason)]
                )
            );
        }
    }

    // **Nothing is written** without being asked for: the hosts have to be
    // named, or `--all` has to be given.
    if args.dry_run {
        eprintln!("{}", crate::i18n::t("cmd.import.dry-run"));
        return EXIT_OK;
    }
    if chosen.is_empty() {
        eprintln!(
            "{}",
            crate::i18n::t_with(
                "cmd.import.nothing-imported",
                &[("count", &candidates.len().to_string())]
            )
        );
        return EXIT_OK;
    }

    let created =
        match emuterra_session::import::import_external(&store, &candidates, &chosen, args.group) {
            Ok(v) => v,
            Err(e) => return error(e),
        };
    if !ctx.json {
        println!(
            "✓ {}",
            crate::i18n::t_counted(
                [
                    "cmd.import.imported.one",
                    "cmd.import.imported.few",
                    "cmd.import.imported.many",
                ],
                created.len(),
                &[
                    ("count", &created.len().to_string()),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
    }
    EXIT_OK
}

/// The import of Emuterra's **own** export — the `.emtexport` file.
///
/// It is the way **out** and the way **back in**: the file carries the
/// bookmarks, the **whole** folder tree — every folder by its full path, in
/// order, the empty ones included, each with its key — and, when the export
/// was asked for them, the passwords.
///
/// The file is **encrypted**: the passphrase is read from the **terminal**,
/// never from the command line, and the file cannot be read without it.
fn run_native(ctx: &Ctx, args: &ImportArgs) -> u8 {
    #[cfg(feature = "trust")]
    {
        native::run(ctx, args)
    }
    #[cfg(not(feature = "trust"))]
    {
        let _ = (ctx, args);
        eprintln!(
            "✗ {}\n  {}\n  {}",
            crate::i18n::t("cmd.import.no-trust"),
            crate::i18n::t("cmd.import.no-trust-feature"),
            crate::i18n::t("cmd.import.no-trust-build")
        );
        EXIT_CONFIG
    }
}

/// The native import, with the code that needs the cipher.
#[cfg(feature = "trust")]
mod native {
    use super::*;
    use emuterra_session::exporters::native;

    /// The command, with the reader of the passphrase as an argument.
    pub fn run(ctx: &Ctx, args: &ImportArgs) -> u8 {
        let Some(path) = args.targets.first() else {
            eprintln!("✗ {}", crate::i18n::t("cmd.import.needs-path"));
            return EXIT_USAGE;
        };
        let path = PathBuf::from(path);
        let bytes = match std::fs::read(&path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!(
                    "✗ {}",
                    crate::i18n::t_with(
                        "cmd.import.failed",
                        &[
                            ("what", &emuterra_session::display_path(&path)),
                            ("why", &e.to_string()),
                        ],
                    )
                );
                return EXIT_CONFIG;
            }
        };
        let passphrase = match read_passphrase(args.passphrase_stdin) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("✗ {e}");
                return EXIT_USAGE;
            }
        };
        let payload = match emuterra_core::export::open(&bytes, &passphrase) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("✗ {e}");
                return EXIT_CONFIG;
            }
        };
        let set = match native::parse_payload(&payload) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("✗ {e}");
                return EXIT_CONFIG;
            }
        };
        let (store, _ssh_config) = match paths(ctx) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("✗ {e}");
                return EXIT_CONFIG;
            }
        };
        let report = match native::apply_tree(&store, &set, args.dry_run) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("✗ {e}");
                return EXIT_CONFIG;
            }
        };

        // The passwords, into the store the product uses — under the key the
        // export carried, so they land where the program looks for them.
        let saved = save_passwords(args.dry_run, &set, || {
            unlocker().map(|unlocker| crate::store::selected(ctx, unlocker).store)
        });

        if ctx.json {
            let value = serde_json::json!({
                "path": path.display().to_string(),
                "imported": report.imported,
                "skipped": report.skipped,
                "folders": report.folders_added,
                "passwords": saved,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            );
        } else {
            println!(
                "✓ {}",
                crate::i18n::t_counted(
                    [
                        "cmd.import.imported-more.one",
                        "cmd.import.imported-more.few",
                        "cmd.import.imported-more.many",
                    ],
                    report.imported.len(),
                    &[
                        ("hosts", &report.imported.len().to_string()),
                        ("folders", &report.folders_added.len().to_string()),
                        (
                            "folder",
                            &crate::i18n::t_word(
                                [
                                    "cmd.noun.folder.one",
                                    "cmd.noun.folder.few",
                                    "cmd.noun.folder.many",
                                ],
                                report.folders_added.len(),
                            ),
                        ),
                        ("where", &emuterra_session::display_path(&store.path)),
                    ],
                )
            );
            for name in &report.imported {
                println!("  {name}");
            }
            if !report.skipped.is_empty() {
                println!(
                    "  {}",
                    crate::i18n::t_with(
                        "cmd.import.already-imported",
                        &[("names", &report.skipped.join(", "))]
                    )
                );
            }
            if saved > 0 {
                println!(
                    "  {}",
                    crate::i18n::t_counted(
                        [
                            "cmd.import.saved.one",
                            "cmd.import.saved.few",
                            "cmd.import.saved.many",
                        ],
                        saved,
                        &[("count", &saved.to_string())],
                    )
                );
            }
        }
        EXIT_OK
    }

    /// Reads the export passphrase from the terminal — or from a pipe the
    /// person said was a pipe.
    fn read_passphrase(from_stdin: bool) -> Result<String, String> {
        let mut input = std::io::stdin();
        let passphrase = crate::store::read_a_secret_typed_flagged(
            &mut input,
            from_stdin,
            crate::store::stdin_is_a_terminal(),
            "export passphrase",
            "--passphrase-stdin",
            "Export passphrase: ",
        )?;
        if passphrase.is_empty() {
            return Err("the export passphrase may not be empty".to_string());
        }
        Ok(passphrase)
    }

    /// The unlocker of the credential store.
    fn unlocker() -> Option<std::sync::Arc<dyn emuterra_secrets::VaultUnlocker>> {
        Some(std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin()))
    }

    /// Persists archive passwords only for a real import. The provider is
    /// lazy so a dry run does not prepare or unlock the secret store.
    fn save_passwords(
        dry_run: bool,
        set: &emuterra_session::exporters::ExportSet,
        provide_store: impl FnOnce() -> Option<std::sync::Arc<dyn emuterra_secrets::SecretStore>>,
    ) -> usize {
        if dry_run {
            return 0;
        }
        let Some(store) = provide_store() else {
            return 0;
        };
        if store.prepare().is_err() {
            return 0;
        }

        set.hosts
            .iter()
            .filter_map(|host| {
                let (Some(key), Some(password)) = (&host.password_key, &host.password) else {
                    return None;
                };
                let secret_key = emuterra_secrets::SecretKey {
                    service: emuterra_secrets::SERVICE_SSH.to_string(),
                    user: key.clone(),
                };
                store
                    .set(
                        &secret_key,
                        &emuterra_secrets::Secret::new(password.expose()),
                    )
                    .is_ok()
                    .then_some(())
            })
            .count()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use emuterra_secrets::{MemoryStore, SecretStore};
        use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
        use emuterra_session::exporters::{ExportHost, ExportPassword, ExportSet};
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };

        #[test]
        fn dry_run_leaves_bookmarks_and_credentials_unchanged() {
            let directory = tempfile::tempdir().expect("temporary directory");
            let bookmarks_path = directory.path().join("bookmarks.toml");
            let settings_path = directory.path().join("settings.toml");
            let original = b"# preserved bookmarks\n";
            std::fs::write(&bookmarks_path, original).expect("seed bookmarks");
            let bookmarks = BookmarkStore::with_settings(bookmarks_path.clone(), settings_path);
            let set = ExportSet {
                hosts: vec![ExportHost {
                    bookmark: Bookmark {
                        name: "web-1".to_string(),
                        hostname: "192.0.2.30".to_string(),
                        user: "deploy".to_string(),
                        ..Default::default()
                    },
                    hostname: "192.0.2.30".to_string(),
                    port: 22,
                    user: "deploy".to_string(),
                    password_key: Some("v1/deploy@192.0.2.30:22".to_string()),
                    password: Some(ExportPassword::new("test-only-secret")),
                }],
                ..Default::default()
            };
            let store = Arc::new(MemoryStore::new());
            let provider_store = Arc::clone(&store);
            let store_touched = Arc::new(AtomicBool::new(false));
            let provider_touched = Arc::clone(&store_touched);

            native::apply_tree(&bookmarks, &set, true).expect("dry-run import");
            let saved = save_passwords(true, &set, move || {
                provider_touched.store(true, Ordering::SeqCst);
                Some(provider_store)
            });

            assert_eq!(saved, 0);
            assert!(!store_touched.load(Ordering::SeqCst));
            assert_eq!(
                std::fs::read(bookmarks_path).expect("bookmarks remain"),
                original
            );
            assert!(store.list().expect("credential keys").is_empty());
        }
    }
}

/// The two files the command needs: the bookmark store and the ssh config.
/// A missing path is a **fault**, not a default: `main` always sets both
/// (`Paths::resolve()`), and a `PathBuf::from("bookmarks.toml")` fallback would
/// read a file that belongs to whoever owns the working directory. The same
/// pattern as `cmd_bookmark::store`.
fn paths(ctx: &Ctx) -> Result<(BookmarkStore, PathBuf), String> {
    let bookmarks = ctx.bookmarks_path.clone().ok_or_else(|| {
        "cannot determine the bookmarks path; pass --bookmarks with the path to \
         bookmarks.toml"
            .to_string()
    })?;
    let settings = ctx.settings_path.clone().ok_or_else(|| {
        "cannot determine the settings path; pass --config with the path to \
         settings.toml"
            .to_string()
    })?;
    let ssh_config = crate::resolve_ssh_config(ctx.ssh_config.as_deref())?;
    Ok((
        BookmarkStore::with_settings(bookmarks, settings),
        ssh_config,
    ))
}

/// The message comes from the crate (`ConfigError: Display`), exit 8.
fn error(e: ConfigError) -> u8 {
    eprintln!("✗ {e}");
    EXIT_CONFIG
}
