//! `emt bookmark add|rm|ls`.
//!
//! This module is **thin**, as are the others: it parses the flags, calls
//! `emuterra_session::BookmarkStore` and formats the output. It does not
//! implement writing `bookmarks.toml` — that is the only place in the program
//! allowed to do it, and it holds an exclusive lock around the whole
//! read-modify-write (`BookmarkStore::upsert`/`remove`).
//!
//! **Why `secret set/ls/rm` is not here.** `crates/emuterra-cli/tests/budget.rs`
//! already forbids that by name (`FORBIDDEN_FOR_CLI`), and the measured budget is
//! 48. That is why it is **not implemented** here rather than half-built.
//!
//! ## Why `add` does not overwrite an existing bookmark
//!
//! `BookmarkStore::upsert` by name exists and `add` calls it, but `add` first asks
//! `load()` whether the name already exists and refuses (exit 8). A wrong name in
//! `bookmark add legacy-1 --hostname 10.0.0.1` would quietly take down the
//! tunnels, tags and note of an existing bookmark, and at that point
//! `bookmarks.toml.1` does not exist yet — the first `save` rotates nothing
//! because the `.1` slot is not filled yet. Editing an existing bookmark is a
//! separate command, which does not exist yet.
//!
//! **The boundary that stays recorded: the "already exists" check is not under
//! the lock.** `load` and `upsert` are two calls and two entries into the file;
//! `upsert` holds the lock around its own read-modify-write, but the check in
//! front of it is outside that lock. Two `emt bookmark add same-name` at
//! the same time therefore both pass the check, and the last write wins. The
//! consequence is the same as for `upsert` itself (the last writer wins, without
//! a report) and is **not** the loss of unrelated records, but the claim "`add`
//! never overwrites" holds for one process at one moment. Closing it completely
//! wants the check inside `locked_edit`, and that is a place in
//! `emuterra-session` (`BookmarkStore`), not in this crate.

use crate::{
    cmd_hosts::suggest, BookmarkAction, BookmarkTagAction, Ctx, EXIT_CONFIG, EXIT_NOT_FOUND,
    EXIT_OK, EXIT_USAGE,
};
use emuterra_session::bookmarks::{
    AuthSettings, Bookmark, BookmarkStore, Dragged, DropAt, TunnelSpec,
};
use emuterra_session::ConfigError;

/// The bookmark store — a short name instead of a long path, because it appears
/// in every signature of this module.
type Store = BookmarkStore;

/// A `--strict-host-key-checking` value: `Some` = the override, `None` =
/// `inherit`. A newtype, because clap reads `Option<Option<_>>` as "a flag
/// with an optional value".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrictChoice(pub Option<emuterra_sshconf::StrictMode>);

/// Reads `--strict-host-key-checking` with the reader the window's select
/// uses (`emuterra_session::bookmarks::parse_strict_choice`).
pub fn parse_strict_flag(word: &str) -> Result<StrictChoice, String> {
    emuterra_session::bookmarks::parse_strict_choice(word).map(StrictChoice)
}

/// `emt bookmark …` — `bookmarks.toml` from `emuterra-session`.
pub fn run(ctx: &Ctx, action: BookmarkAction) -> u8 {
    let store = match store(ctx) {
        Ok(s) => s,
        Err(e) => return error(e),
    };
    match action {
        BookmarkAction::Add {
            name,
            hostname,
            user,
            port,
            group,
            alias,
            note,
            tags,
            password_save,
            no_password_save,
            preset,
            identity_file,
            legacy_algorithms,
            strict_host_key_checking,
            #[cfg(feature = "trust")]
            startup_macro,
            #[cfg(feature = "trust")]
            no_startup_macro,
        } => {
            // The startup macro is **sealed here**, before the bookmark is
            // built: the seal needs the credential store, and the bookmark only
            // ever carries the blob.
            #[cfg(feature = "trust")]
            let startup_macro = match sealed_startup_macro(ctx, startup_macro, no_startup_macro) {
                Ok(v) => v,
                Err(why) => {
                    eprintln!("✗ {why}");
                    return EXIT_USAGE;
                }
            };
            add(
                ctx,
                &store,
                add_arg::Raw {
                    name,
                    hostname,
                    user,
                    port,
                    group,
                    alias,
                    note,
                    tags,
                    password_save,
                    no_password_save,
                    preset,
                    identity_file,
                    legacy_algorithms,
                    strict_host_key_checking: strict_host_key_checking.and_then(|c| c.0),
                    #[cfg(feature = "trust")]
                    startup_macro,
                },
            )
        }
        BookmarkAction::Rm { name } => remove(ctx, &store, &name),
        BookmarkAction::Tag { action } => tag(&store, action).print(),
        // The tree's own operations: the shell's half of the window's tree
        // menu, over the same store.
        BookmarkAction::Mv {
            name,
            to,
            before,
            after,
        } => match (to, before, after) {
            (_, Some(other), _) => move_beside(ctx, &store, &name, DropAt::Before(other)),
            (_, _, Some(other)) => move_beside(ctx, &store, &name, DropAt::After(other)),
            (to, _, _) => move_to_folder(ctx, &store, &name, &to.unwrap_or_default()),
        },
        BookmarkAction::Rename { from, to } => rename(ctx, &store, &from, &to),
        BookmarkAction::Cp { name, to } => copy(ctx, &store, &name, &to),
        BookmarkAction::Edit {
            name,
            group,
            port,
            user,
            note,
            hostname,
            identity_file,
            no_identity_file,
            strict_host_key_checking,
            #[cfg(feature = "trust")]
            startup_macro,
            #[cfg(feature = "trust")]
            no_startup_macro,
        } => {
            // The seal happens here for the same reason as in `add`: the
            // credential store is the window's and the shell's shared thing, and
            // the bookmark only ever carries the blob.
            #[cfg(feature = "trust")]
            let startup_macro = match sealed_startup_macro(ctx, startup_macro, no_startup_macro) {
                Ok(v) => v,
                Err(why) => {
                    eprintln!("✗ {why}");
                    return EXIT_USAGE;
                }
            };
            edit(
                ctx,
                &store,
                &name,
                edit_arg::Raw {
                    group,
                    port,
                    user,
                    note,
                    hostname,
                    identity_file,
                    no_identity_file,
                    strict_host_key_checking: strict_host_key_checking.map(|c| c.0),
                    #[cfg(feature = "trust")]
                    startup_macro,
                },
            )
        }
        BookmarkAction::Restore { from } => restore(ctx, &store, from),
        BookmarkAction::Ls { group } => list(ctx, &store, group.as_deref()),
        // The **presets** have their own module: they are a different file, a
        // different set of commands and a different set of answers.
        BookmarkAction::Preset(action) => crate::cmd_preset::run(ctx, action),
    }
}

fn tag(store: &Store, action: BookmarkTagAction) -> crate::Output {
    let (alias, operation) = match action {
        BookmarkTagAction::Add { alias, tag } => (alias, Some((true, Some(tag)))),
        BookmarkTagAction::Rm { alias, tag } => (alias, Some((false, tag))),
        BookmarkTagAction::Ls { alias } => (alias, None),
    };
    let mut all = match store.load() {
        Ok(all) => all,
        Err(e) => return crate::Output::fault(e.to_string(), EXIT_CONFIG),
    };
    let Some(bookmark) = all
        .iter_mut()
        .find(|b| b.name == alias || b.alias.as_deref() == Some(&alias))
    else {
        return crate::Output::fault(
            format!(
                "✗ {}\n",
                crate::i18n::t_with("cmd.bookmark.not-found", &[("name", &alias)])
            ),
            EXIT_NOT_FOUND,
        );
    };
    if let Some((add, tag)) = operation {
        if add {
            let Some(tag) = tag
                .as_deref()
                .and_then(emuterra_session::bookmarks::normalize_tag)
            else {
                return crate::Output::fault(
                    format!("✗ {}\n", crate::i18n::t("cmd.bookmark.bad-tag")),
                    EXIT_USAGE,
                );
            };
            if !bookmark.tags.contains(&tag) {
                bookmark.tags.push(tag);
            }
        } else if let Some(tag) = tag {
            let Some(tag) = emuterra_session::bookmarks::normalize_tag(&tag) else {
                return crate::Output::fault(
                    format!("✗ {}\n", crate::i18n::t("cmd.bookmark.bad-tag")),
                    EXIT_USAGE,
                );
            };
            bookmark.tags.retain(|current| current != &tag);
        } else {
            bookmark.tags.clear();
        }
        if let Err(e) = store.upsert(bookmark.clone()) {
            return crate::Output::fault(e.to_string(), EXIT_CONFIG);
        }
    }
    crate::Output::data(format!("{}\n", bookmark.tags.join(" ")), EXIT_OK)
}

/// The `add` arguments before normalisation — separate from `Bookmark` so that
/// it is visible which value is the **default** and which one is given.
mod add_arg {
    /// The raw state from the command line.
    pub struct Raw {
        pub name: String,
        pub hostname: String,
        pub user: Option<String>,
        pub port: Option<u16>,
        pub group: Option<String>,
        pub alias: Option<String>,
        pub note: Option<String>,
        pub tags: Vec<String>,
        pub password_save: bool,
        pub no_password_save: bool,
        /// The **preset** the new bookmark starts from (`None` = the default
        /// preset, if there is one).
        pub preset: Option<String>,
        /// The key file, as written.
        pub identity_file: Option<String>,
        /// Whether the **legacy (weak) algorithms** are offered for this
        /// host.
        pub legacy_algorithms: bool,
        /// The bookmark's own `StrictHostKeyChecking` (`None` = inherit).
        pub strict_host_key_checking: Option<emuterra_sshconf::StrictMode>,
        /// The **sealed** startup macro, or the fact that it is cleared.
        ///
        /// The outer `Option` is "the flag was given at all" and the inner one
        /// is "with a blob" or "without one": `None` leaves the bookmark alone,
        /// `Some(Some(blob))` carries the blob, `Some(None)` **clears** it. The
        /// name is sealed before it gets here — the seal needs the credential
        /// store, and the bookmark only ever holds the blob.
        #[cfg(feature = "trust")]
        pub startup_macro: Option<Option<String>>,
    }
}

/// The `edit` arguments — every one of them **optional**, because `edit`
/// changes **only** the fields that are named.
mod edit_arg {
    /// The raw state from the command line.
    pub struct Raw {
        pub group: Option<String>,
        pub port: Option<u16>,
        pub user: Option<String>,
        pub note: Option<String>,
        pub hostname: Option<String>,
        /// The key file, as written.
        pub identity_file: Option<String>,
        /// Clear the stored key file.
        pub no_identity_file: bool,
        /// The host-key override: `None` = not named, `Some(None)` = inherit.
        pub strict_host_key_checking: Option<Option<emuterra_sshconf::StrictMode>>,
        /// The **sealed** startup macro, or the fact that it is cleared — the
        /// same three states [`super::add_arg::Raw`] carries.
        #[cfg(feature = "trust")]
        pub startup_macro: Option<Option<String>>,
    }
}

/// A store over the file the user (or the test) explicitly named.
///
/// `with_settings`, not `new`: `new` reads the developer default settings
/// (`~/.config/emuterra/settings.toml`), so the number of rotated backups and the
/// lock policy would depend on what the user has on the machine.
///
/// Both `None` cases are a **fault**, not a default value: `main` always sets
/// them (`Paths::resolve()`), so none is reachable today — but
/// `PathBuf::from("settings.toml")` as a fallback would be another, quiet place
/// for the same truth, and on a machine where the working directory belongs to
/// someone else it would end up reading **someone else's** `settings.toml`. That
/// is the same pattern that `main::default_ssh_config` documents for the ssh
/// config.
pub(crate) fn store(ctx: &Ctx) -> Result<Store, ConfigError> {
    let path = ctx.bookmarks_path.clone().ok_or_else(|| {
        ConfigError::Io(
            "cannot determine the bookmarks path; pass --bookmarks with the path to \
             bookmarks.toml"
                .to_string(),
        )
    })?;
    let settings = ctx.settings_path.clone().ok_or_else(|| {
        ConfigError::Io(
            "cannot determine the settings path; pass --config with the path to \
             settings.toml"
                .to_string(),
        )
    })?;
    Ok(Store::with_settings(path, settings))
}

// ── add ────────────────────────────────────────────────────────────────────

/// The **sealed** startup macro for the flag pair, or the fact that it is cleared.
///
/// The three states are the ones the window's *Startup macro* row has: nothing
/// was asked for (the bookmark is left alone), a blob (the macro runs at the
/// connect), or cleared (the macro is taken away).
#[cfg(feature = "trust")]
fn sealed_startup_macro(
    ctx: &Ctx,
    name: Option<String>,
    clear: bool,
) -> Result<Option<Option<String>>, String> {
    if clear {
        return Ok(Some(None));
    }
    let Some(name) = name else {
        return Ok(None);
    };
    Ok(Some(Some(seal_startup_macro(ctx, &name)?)))
}

/// The **sealed blob** of the macro with that name.
///
/// The window's *Startup macro* row and this flag are **one operation**: the row
/// holds the macro's **name**, and the bookmark carries the **sealed blob** that
/// `open_startup_macro` opens at the connect. The seal needs the credential store
/// — the installation key lives in it — which is the `trust` feature's edge, the
/// same one `emt known-hosts` and `emt password` stand on.
///
/// ## Why the name is not simply written into the bookmark
///
/// Because a startup macro types into a terminal, and the bookmarks file is read,
/// copied, synced and backed up: a macro that types a password must not be in it
/// in the clear. The window seals with the **same** function this does, so the
/// window and the command line write blobs one implementation makes.
#[cfg(feature = "trust")]
fn seal_startup_macro(ctx: &Ctx, name: &str) -> Result<String, String> {
    let dir = crate::cmd_macro::macro_dir(ctx)?;
    let unlocker = std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin());
    let secrets = crate::store::selected(ctx, unlocker);
    seal_startup_macro_with(secrets.store.as_ref(), &dir, name)
}

/// The **sealed blob** of the macro with that name, with the store the caller
/// hands over.
///
/// ## Why the store is a parameter
///
/// Because the seal must be **provable** without the machine's own credential
/// store: the window's *Startup macro* row and this flag write the **same**
/// blob, and a test that opens the blob with `macro_seal::open` — the function
/// the connect uses — is the proof that the window and the command line agree. A test that
/// wrote to the real keyring would prove nothing and would touch the
/// developer's machine.
#[cfg(feature = "trust")]
pub fn seal_startup_macro_with(
    secrets: &dyn emuterra_secrets::SecretStore,
    dir: &std::path::Path,
    name: &str,
) -> Result<String, String> {
    let macros = emuterra_session::macros::MacroStore::new(dir.to_path_buf());
    let macro_ = macros
        .load(name)
        .map_err(|e| format!("there is no macro called {name}: {e}"))?;
    emuterra_core::macro_seal::seal(&macro_, secrets).map_err(|e| e.to_string())
}

fn add(ctx: &Ctx, store: &Store, s: add_arg::Raw) -> u8 {
    if s.name.trim().is_empty() {
        eprintln!("✗ {}", crate::i18n::t("cmd.bookmark.needs-name"));
        return crate::EXIT_USAGE;
    }
    if blank_key(&s.identity_file) {
        return bad_key();
    }
    let mut s = s;
    match judge_identity(s.identity_file.take()) {
        Ok(file) => s.identity_file = file,
        Err(code) => return code,
    }
    let existing = match store.load() {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if existing.iter().any(|b| b.name == s.name) {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with(
                "cmd.bookmark.exists",
                &[
                    ("file", &s.name),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
        eprintln!("  {}", crate::i18n::t("cmd.bookmark.never-overwrites"));
        eprintln!(
            "  {}",
            crate::i18n::t_with("cmd.bookmark.remove-first", &[("name", &s.name)])
        );
        return EXIT_CONFIG;
    }

    let (mode, remember) = match policy(ctx, s.password_save, s.no_password_save) {
        Ok(v) => v,
        Err(e) => return crate::settings_fault(&e),
    };
    let mut tags = Vec::new();
    for raw in s.tags {
        let Some(tag) = emuterra_session::bookmarks::normalize_tag(&raw) else {
            eprintln!("✗ {}", crate::i18n::t("cmd.bookmark.bad-tag"));
            return EXIT_USAGE;
        };
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }

    let mut b = Bookmark {
        name: s.name.clone(),
        group: s.group,
        alias: s.alias,
        hostname: s.hostname,
        port: s
            .port
            .unwrap_or(emuterra_sshconf::defaults::DEFAULT_SSH_PORT),
        user: s.user.unwrap_or_default(),
        auth: AuthSettings {
            mode,
            remember,
            passthrough: Default::default(),
        },
        note: s.note.unwrap_or_default(),
        tags,
        legacy_algorithms: s.legacy_algorithms,
        identity_file: s.identity_file.as_ref().map(|f| f.trim().to_string()),
        strict_host_key_checking: s.strict_host_key_checking,
        ..Bookmark::default()
    };

    // The **preset**: the named one, or the default one — the preset new
    // sessions get. A preset that is not there is a fault and **nothing is
    // written**: a bookmark created without the settings the person asked
    // for is a bookmark that is wrong in a way nobody notices.
    let preset = match s.preset.as_deref() {
        Some(name) => match crate::cmd_preset::the_preset(ctx, name) {
            Ok(p) => Some(p),
            Err(e) => return error(e),
        },
        None => match crate::cmd_preset::the_default_preset(ctx) {
            Ok(p) => p,
            Err(e) => return error(e),
        },
    };
    if let Some(p) = &preset {
        p.apply_to(&mut b);
        // The **explicit flags** are the more specific of the two: a person
        // who typed `--no-password-save` next to `--preset` has said what
        // they want, and the preset is the default they are overriding.
        if s.no_password_save {
            b.auth.remember = false;
        } else if s.password_save {
            b.auth.remember = true;
        }
    }

    // The **startup macro**: the sealed blob the connect opens. It was sealed
    // before this — the seal needs the credential store, and the bookmark only
    // ever carries the blob.
    #[cfg(feature = "trust")]
    if let Some(blob) = s.startup_macro {
        b.startup_macro = blob;
    }
    if let Err(e) = store.upsert(b.clone()) {
        return error(e);
    }

    if ctx.json {
        print_json(&serde_json::json!({
            "path": store.path.display().to_string(),
            "bookmark": record(&b),
        }));
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.bookmark.saved",
                &[
                    ("name", &b.name),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
    }
    EXIT_OK
}

/// The password saving policy: `ssh.password_policy` and `ssh.save_passwords`
/// from `settings.toml`, with `--password-save` / `--no-password-save` as the
/// override.
///
/// **Why `unwrap_or_default` and not a fault.** `BookmarkStore::settings()`
/// deliberately reads the settings with `unwrap_or_default` and that is written
/// down on both sides (`bookmarks.rs`): `bookmarks.toml` is a **second file**,
/// which a damaged `settings.toml` does not turn into anything else, so reading
/// the policy must not get to decide that the bookmark cannot be added.
/// `Settings::update` is the opposite by design (it writes `settings.toml`), so
/// that asymmetry is deliberate and is described there. The CLI here only
/// **does not make a third decision**.
///
/// Why `--password-save` is not a password input: a secret must not enter
/// through a command line argument — an argument is in the shell history and is
/// visible in `ps`. The flag is a switch and records only `auth.remember`; the
/// test `password_save_takes_no_value` (`tests/bookmark.rs`) fails if a value
/// stands after it.
///
/// The settings come from **the one loader** ([`Ctx::settings_lenient`]), so
/// that a `--profile` that changes the policy changes it here too.
fn policy(
    ctx: &Ctx,
    password_save: bool,
    no_password_save: bool,
) -> Result<(String, bool), crate::SettingsError> {
    let s = ctx.settings_lenient()?;
    let get = |k: &str| s.get(k).cloned();
    let mode = get("ssh.password_policy")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let mut remember = get("ssh.save_passwords")
        .and_then(|v| v.as_bool())
        .unwrap_or_default();
    // `overrides_with` in clap already sets `password_save = false` when only
    // `--no-password-save` is present, so these two branches are not another
    // place for the same truth but an expression of the same decision where the
    // decision is read.
    if no_password_save {
        remember = false;
    } else if password_save {
        remember = true;
    }
    Ok((mode, remember))
}

// ── rm ─────────────────────────────────────────────────────────────────────

fn remove(ctx: &Ctx, store: &Store, name: &str) -> u8 {
    let all = match store.load() {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if !all.iter().any(|b| b.name == name) {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with("cmd.bookmark.not-found", &[("name", name)])
        );
        let suggestions = suggest(name, all.iter().map(|b| b.name.as_str()));
        if suggestions.is_empty() {
            eprintln!("  {}", crate::i18n::t("cmd.bookmark.list-hint"));
        } else {
            eprintln!(
                "  {}",
                crate::i18n::t_with("cmd.did-you-mean", &[("names", &suggestions.join(", "))])
            );
            eprintln!("  {}", crate::i18n::t("cmd.bookmark.list-hint"));
        }
        return EXIT_NOT_FOUND;
    }

    let after = match store.remove(name) {
        Ok(v) => v,
        Err(e) => return error(e),
    };

    if ctx.json {
        print_json(&serde_json::json!({
            "path": store.path.display().to_string(),
            "removed": name,
            "total": after.len(),
        }));
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.bookmark.removed",
                &[
                    ("name", name),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
    }
    EXIT_OK
}

// ── restore ───────────────────────────────────────────

/// Restores `bookmarks.toml` from a backup: the shell's half of the sidebar's
/// *Restore from backup* button. The file that is replaced is kept aside
/// (`<file>.broken-<time>`) and no slot is rotated.
fn restore(ctx: &Ctx, store: &Store, from: Option<u32>) -> u8 {
    let report = match store.restore_backup(from) {
        Ok(r) => r,
        Err(e) => return error(e),
    };
    if ctx.json {
        print_json(&serde_json::json!({
            "path": store.path.display().to_string(),
            "restored_from": report.from.display().to_string(),
            "slot": report.slot,
            "kept": report.kept.as_ref().map(|p| p.display().to_string()),
        }));
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.bookmark.restored",
                &[
                    ("what", &emuterra_session::display_path(&store.path)),
                    ("where", &emuterra_session::display_path(&report.from)),
                ],
            )
        );
        if let Some(kept) = &report.kept {
            println!(
                "  {}",
                crate::i18n::t_with(
                    "cmd.bookmark.replaced-kept",
                    &[("where", &emuterra_session::display_path(kept))]
                )
            );
        }
    }
    EXIT_OK
}

// ── mv ─ rename ─ cp ────────────────────────────

/// Moves a bookmark into a folder — or out of every folder.
///
/// The rules are the **store's**: the name has to exist, and a folder that is
/// written is written by the one writer in the program.
fn move_to_folder(ctx: &Ctx, store: &Store, name: &str, to: &str) -> u8 {
    let folder = to.trim();
    let all = match store.load() {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if !all.iter().any(|b| b.name == name) {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with("cmd.bookmark.not-found", &[("name", name)])
        );
        return EXIT_NOT_FOUND;
    }
    match store.move_bookmark(name, (!folder.is_empty()).then_some(folder)) {
        Ok(_) => {
            if ctx.json {
                print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "moved": name,
                    "group": folder,
                }));
            } else if folder.is_empty() {
                println!(
                    "✓ {}",
                    crate::i18n::t_with("cmd.bookmark.moved-out", &[("name", name)])
                );
            } else {
                println!(
                    "✓ {}",
                    crate::i18n::t_with(
                        "cmd.bookmark.moved-to",
                        &[("name", name), ("folder", folder)]
                    )
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

/// Puts a bookmark beside another one — the reorder a drop in the sidebar does.
///
/// The rule is the store's [`BookmarkStore::move_items`], the same call the
/// window's drop makes, so a move the window refuses is refused here too.
fn move_beside(ctx: &Ctx, store: &Store, name: &str, at: DropAt) -> u8 {
    let (DropAt::Before(other) | DropAt::After(other)) = &at else {
        unreachable!("only a bookmark's side is asked for here");
    };
    let all = match store.load() {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    for wanted in [name, other.as_str()] {
        if !all.iter().any(|b| b.name == wanted) {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with("cmd.bookmark.not-found", &[("name", wanted)])
            );
            return EXIT_NOT_FOUND;
        }
    }
    match store.move_items(&[Dragged::Bookmark(name.to_string())], &at) {
        Ok((_, changed)) => {
            if ctx.json {
                print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "moved": name,
                    "beside": other,
                    "changed": changed,
                }));
            } else if changed {
                println!(
                    "✓ {}",
                    crate::i18n::t_with(
                        "cmd.bookmark.moved-beside",
                        &[("name", name), ("other", other)]
                    )
                );
            } else {
                println!(
                    "{}",
                    crate::i18n::t_with("cmd.bookmark.not-moved", &[("name", name)])
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

/// Renames a bookmark.
fn rename(ctx: &Ctx, store: &Store, from: &str, to: &str) -> u8 {
    match store.rename_bookmark(from, to) {
        // The store's own answer: a rename to the name the bookmark already
        // holds writes **nothing**, and a message that says "renamed" claims
        // a write that did not happen.
        Ok((_, changed)) => {
            if ctx.json {
                print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "renamed": from,
                    "to": to,
                    "changed": changed,
                }));
            } else if changed {
                println!(
                    "✓ {}",
                    crate::i18n::t_with("cmd.bookmark.renamed", &[("from", from), ("to", to)])
                );
            } else {
                println!(
                    "{}",
                    crate::i18n::t_with(
                        "cmd.bookmark.nothing-changed",
                        &[("from", from), ("to", to)]
                    )
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

/// Copies a bookmark under another name.
fn copy(ctx: &Ctx, store: &Store, name: &str, to: &str) -> u8 {
    match store.duplicate_bookmark(name, to) {
        Ok(_) => {
            if ctx.json {
                print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "copied": name,
                    "to": to,
                }));
            } else {
                println!(
                    "✓ {}",
                    crate::i18n::t_with("cmd.bookmark.copied", &[("name", name), ("to", to)])
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

// ── edit ────────────────────────────────────────────────────────────────────

/// Changes the fields of a bookmark — **only** the ones that are named.
///
/// The shell's half of the window's host panel. The rules are three:
///
/// * **only the named fields change** — the record is loaded, the named fields
///   are written over it, and the whole record goes back through the store's
///   one writer. A field nobody named keeps the value it had, and so do the
///   keys this build does not know (`passthrough`), the tags and the tunnels;
/// * **a bookmark that is not there is exit `5`** — the same answer
///   `bookmark rm` gives for a name that is not there, and the same answer
///   the window's panel gives;
/// * **nothing is written when no field was named** — a command that changed
///   nothing and said it had changed something would be a lie, so it is
///   refused (exit `2`, a usage fault: the fix is in the command line).
fn edit(ctx: &Ctx, store: &Store, name: &str, s: edit_arg::Raw) -> u8 {
    if s.group.is_none()
        && s.port.is_none()
        && s.user.is_none()
        && s.note.is_none()
        && s.hostname.is_none()
        && s.identity_file.is_none()
        && !s.no_identity_file
        && s.strict_host_key_checking.is_none()
        // The startup macro is a **field** like the others: naming it alone is
        // a change, and `edit` must not answer "nothing to change" to a person
        // who asked for exactly one thing.
        && {
            #[cfg(feature = "trust")]
            {
                s.startup_macro.is_none()
            }
            #[cfg(not(feature = "trust"))]
            {
                true
            }
        }
    {
        eprintln!("✗ {}", crate::i18n::t("cmd.bookmark.nothing-to-change"));
        eprintln!(
            "  {}",
            crate::i18n::t_with("cmd.bookmark.edit-hint", &[("name", name)])
        );
        return EXIT_USAGE;
    }
    if s.port == Some(0) {
        eprintln!("✗ {}", crate::i18n::t("cmd.bookmark.bad-port"));
        return EXIT_USAGE;
    }
    if blank_key(&s.identity_file) {
        return bad_key();
    }
    let mut s = s;
    match judge_identity(s.identity_file.take()) {
        Ok(file) => s.identity_file = file,
        Err(code) => return code,
    }

    let all = match store.load() {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    let Some(existing) = all.iter().find(|b| b.name == name) else {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with("cmd.bookmark.not-found", &[("name", name)])
        );
        let suggestions = suggest(name, all.iter().map(|b| b.name.as_str()));
        if suggestions.is_empty() {
            eprintln!("  {}", crate::i18n::t("cmd.bookmark.list-hint"));
        } else {
            eprintln!(
                "  {}",
                crate::i18n::t_with("cmd.did-you-mean", &[("names", &suggestions.join(", "))])
            );
            eprintln!("  {}", crate::i18n::t("cmd.bookmark.list-hint"));
        }
        return EXIT_NOT_FOUND;
    };

    let mut b = existing.clone();
    if let Some(group) = s.group {
        // An empty group is "no folder" — the same answer `bookmark mv --to ""`
        // gives, and the same one the window's tree menu gives.
        let folder = group.trim();
        b.group = if folder.is_empty() {
            None
        } else {
            Some(folder.to_string())
        };
    }
    if let Some(port) = s.port {
        b.port = port;
    }
    if let Some(user) = s.user {
        b.user = user;
    }
    if let Some(note) = s.note {
        b.note = note;
    }
    if let Some(hostname) = s.hostname {
        b.hostname = hostname;
    }
    if s.no_identity_file {
        b.identity_file = None;
    } else if let Some(file) = s.identity_file {
        b.identity_file = Some(file.trim().to_string());
    }
    if let Some(mode) = s.strict_host_key_checking {
        b.strict_host_key_checking = mode;
    }
    // The **startup macro**: the sealed blob the connect opens, or the fact
    // that it is cleared. `edit` changes **only** the fields that are named,
    // and this one is named only when the flag was given.
    #[cfg(feature = "trust")]
    if let Some(blob) = s.startup_macro {
        b.startup_macro = blob;
    }

    if let Err(e) = store.upsert(b.clone()) {
        return error(e);
    }

    if ctx.json {
        print_json(&serde_json::json!({
            "path": store.path.display().to_string(),
            "bookmark": record(&b),
        }));
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.bookmark.changed",
                &[
                    ("name", &b.name),
                    ("where", &emuterra_session::display_path(&store.path)),
                ],
            )
        );
    }
    EXIT_OK
}

// ── ls ─────────────────────────────────────────────────────────────────────
fn list(ctx: &Ctx, store: &Store, group: Option<&str>) -> u8 {
    let mut all = match store.load() {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if let Some(g) = group {
        all.retain(|b| b.group.as_deref() == Some(g));
    }
    // `load` returns the elements in the order they are in the file, and the write
    // order depends on the order in which the user added them. Without sorting,
    // two machines with the same set of bookmarks give a different `ls --json`
    // and a script that diffs it reports a false change.
    all.sort_by(|a, b| a.name.cmp(&b.name));

    if ctx.json {
        let arr: Vec<serde_json::Value> = all.iter().map(record).collect();
        print_json(&serde_json::Value::Array(arr));
    } else if all.is_empty() {
        eprintln!(
            "{}",
            crate::i18n::t_with(
                "cmd.bookmark.none",
                &[("where", &emuterra_session::display_path(&store.path))]
            )
        );
        if group.is_some() {
            eprintln!("  {}", crate::i18n::t("cmd.bookmark.list-all-hint"));
        } else {
            eprintln!("  {}", crate::i18n::t("cmd.bookmark.add-hint"));
        }
    } else {
        println!(
            "{}\n",
            crate::i18n::t_counted(
                [
                    "cmd.bookmark.count.one",
                    "cmd.bookmark.count.few",
                    "cmd.bookmark.count.many",
                ],
                all.len(),
                &[
                    ("count", &all.len().to_string()),
                    ("where", &emuterra_session::display_path(&store.path))
                ],
            )
        );
        println!(
            "  {:<28} {:<22} {:<6} {:<14} {:<14} {}",
            crate::i18n::t("cmd.table.name"),
            crate::i18n::t("cmd.table.hostname"),
            crate::i18n::t("cmd.table.port"),
            crate::i18n::t("cmd.table.user"),
            crate::i18n::t("cmd.table.group"),
            crate::i18n::t("cmd.table.alias")
        );
        for b in &all {
            println!(
                "  {} {} {:<6} {} {} {}",
                crate::table::pad(&b.name, 28),
                crate::table::pad(&b.hostname, 22),
                b.port,
                crate::table::pad(&b.user, 14),
                crate::table::pad(b.group.as_deref().unwrap_or("—"), 14),
                b.alias.as_deref().unwrap_or("—")
            );
        }
    }
    EXIT_OK
}

// ── JSON ───────────────────────────────────────────────────────────────────

/// The JSON form of one bookmark — a **stable contract**.
///
/// `extra` exists **always**, empty when there are no unknown keys: a field that
/// appears only occasionally does not give a script a stable shape, and `ls` has
/// to show also the keys this build does not know because the program otherwise
/// preserves them invisibly. They are under one field and not each under its own
/// name.
///
/// `color` and `order` are **fields of the type** (`Bookmark`'s own accent
/// colour and stable order), and they are said **by name**: a script reads
/// `b["color"]` and not `b["extra"]["color"]`. They are **left out** when the
/// bookmark has none — a key that is `null` says "there is no value" in a way
/// a script cannot tell from "the program does not know this field".
fn record(b: &Bookmark) -> serde_json::Value {
    let mut value = serde_json::json!({
        "name": b.name,
        "group": b.group,
        "alias": b.alias,
        "hostname": b.hostname,
        "port": b.port,
        "user": b.user,
        "auth": {
            "mode": b.auth.mode,
            "remember": b.auth.remember,
            "extra": json_object(&b.auth.passthrough),
        },
        "legacy_algorithms": b.legacy_algorithms,
        "identity_file": b.identity_file,
        // The host-key override: the word, or `inherit`.
        "strict_host_key_checking": b
            .strict_host_key_checking
            .map_or(emuterra_session::bookmarks::STRICT_INHERIT, |m| m.as_str()),
        "note": b.note,
        "tags": b.tags,
        "tunnels": b.tunnels.iter().map(record_tunnel).collect::<Vec<_>>(),
        "extra": json_object(&b.passthrough),
    });
    if let Some(color) = &b.color {
        value["color"] = serde_json::Value::String(color.clone());
    }
    if let Some(order) = b.order {
        value["order"] = serde_json::Value::from(order);
    }
    value
}

fn record_tunnel(t: &TunnelSpec) -> serde_json::Value {
    serde_json::json!({
        "name": t.name,
        "kind": t.kind,
        "bind": t.bind,
        "local_port": t.local_port,
        "remote_host": t.remote_host,
        "remote_port": t.remote_port,
        "autostart": t.autostart,
        "label": t.label,
        "extra": json_object(&t.passthrough),
    })
}

/// `toml::Value` into a `serde_json::Value`.
///
/// The values from `passthrough` are **mapped verbatim** — the program does not
/// use them, so it must not judge them either (the same reason as in
/// `bookmarks.rs`). The only excluded value is a TOML date: JSON has none, so it
/// goes as text in `to_string()` form; that is a **loss of type, not of value**,
/// and it happens only for unknown keys (everything this build knows is already
/// in the fields above). `inf` and `nan` get the same treatment: TOML allows them
/// in a real record, and `serde_json::Number::from_f64` refuses them, so
/// `Value::from(f64)` gives `null`. That is the only case in which an unknown key
/// loses its value, and `null` is the correct answer there — JSON has no number
/// that could stand in for them, and omitting the field would be worse (the
/// script would not know the key exists).
fn json_value(v: &toml::Value) -> serde_json::Value {
    match v {
        toml::Value::String(s) => serde_json::Value::String(s.clone()),
        toml::Value::Integer(i) => serde_json::Value::from(*i),
        toml::Value::Float(f) => serde_json::Value::from(*f),
        toml::Value::Boolean(b) => serde_json::Value::Bool(*b),
        toml::Value::Datetime(d) => serde_json::Value::String(d.to_string()),
        toml::Value::Array(a) => serde_json::Value::Array(a.iter().map(json_value).collect()),
        toml::Value::Table(t) => json_object(t.iter()),
    }
}

/// A table into a JSON object.
///
/// Generic over the iteration, not over a concrete type: `Bookmark::passthrough`
/// is a `BTreeMap<String, toml::Value>`, and `toml::Value::Table` is a
/// `toml::map::Map<String, toml::Value>`. Two functions for the same transition
/// would be two places for the same truth; the generic boundary is one.
fn json_object<'a, I>(t: I) -> serde_json::Value
where
    I: IntoIterator<Item = (&'a String, &'a toml::Value)>,
{
    let mut m = serde_json::Map::new();
    for (k, v) in t {
        m.insert(k.clone(), json_value(v));
    }
    serde_json::Value::Object(m)
}

/// Prints to stdout — `stdout` is data, `stderr` is messages.
///
/// `unwrap_or_default` on `to_string_pretty`: it cannot fail (everything is
/// `Serialize`), and a `panic!` message would put neither `~` nor the path in
/// it.
pub(crate) fn print_json(v: &serde_json::Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

// ── fault ──────────────────────────────────────────────────────────────────

/// The message comes from the crate (`ConfigError: Display`), exit 8.
///
/// All `ConfigError` messages already go through `display_path` and offer an
/// action (`general.lock_wait_ms`, "fix or remove the file"), so this module
/// adds no message of its own — a second message for the same fault would be a
/// second place for the same truth, and `emuterra-fsutil/tests` and
/// `cmd_config::error` are already aligned with that.
fn error(e: ConfigError) -> u8 {
    // The **code** comes from the kind of the fault and not from the English of
    // the message: a preset that is not there is "not found" (5), like a
    // bookmark that is not there, and everything else is a configuration
    // fault (8).
    let code = match e {
        ConfigError::UnknownPreset { .. } => EXIT_NOT_FOUND,
        _ => EXIT_CONFIG,
    };
    eprintln!("✗ {e}");
    if matches!(&e, ConfigError::Parse { path, .. } if path.file_name().is_some_and(|n| n == "bookmarks.toml"))
    {
        eprintln!("  {}", crate::i18n::t("cmd.bookmark.restore-hint"));
    }
    code
}

/// Whether `--identity-file` was given with nothing in it.
fn blank_key(file: &Option<String>) -> bool {
    file.as_deref().is_some_and(|f| f.trim().is_empty())
}

/// The identity path as it is stored. A `.pub` path (the public half, which
/// cannot sign in) becomes its private sibling when that exists, and the
/// answer says so; with no sibling it is refused.
fn judge_identity(file: Option<String>) -> Result<Option<String>, u8> {
    use emuterra_fsutil::identity_key::{is_public_key_path, resolve_identity_path, IdentityPath};
    let Some(file) = file else {
        return Ok(None);
    };
    let text = file.trim();
    let path = std::path::Path::new(text);
    if !is_public_key_path(path) {
        return Ok(Some(text.to_string()));
    }
    // A `~/…` path is looked up under the home folder, and stored as written.
    let looked_up = match text.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|home| std::path::PathBuf::from(home).join(rest))
            .unwrap_or_else(|| path.to_path_buf()),
        None => path.to_path_buf(),
    };
    match resolve_identity_path(&looked_up) {
        IdentityPath::PrivateSibling { private } => {
            let stored = text.strip_suffix(".pub").unwrap_or(text).to_string();
            let name = private
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            eprintln!(
                "{}",
                crate::i18n::t_with("cmd.bookmark.identity-private-used", &[("name", &name)])
            );
            Ok(Some(stored))
        }
        IdentityPath::PublicOnly(_) | IdentityPath::AsGiven(_) => {
            eprintln!("✗ {}", crate::i18n::t("cmd.bookmark.identity-is-public"));
            Err(EXIT_USAGE)
        }
    }
}

fn bad_key() -> u8 {
    eprintln!("✗ {}", crate::i18n::t("cmd.bookmark.bad-identity-file"));
    EXIT_USAGE
}

#[cfg(test)]
/// This module does **not** test `display_path` — that would be repeating
/// someone else's test over someone else's code, and the claim "the message uses
/// `~`" depends on the `HOME` of the machine the test runs on (writing a fixed
/// `/home/tine/…` here failed on a machine where that directory does not
/// exist). The real proof for this crate is the integration test:
/// `messages_have_a_tilde_and_json_has_the_full_path` (`tests/bookmark.rs`) sets
/// `HOME` to a temporary directory in which the file really lives, and asserts
/// both forms.
mod tests {
    use super::*;
    use emuterra_session::Settings;

    /// An unknown key is preserved verbatim, by value and by type.
    ///
    /// This is the exact shape of the claim "keys we do not know are not
    /// deleted": not that `ls` omits something (that is `add` on disk), but that
    /// it **shows them to the user** in the same form they have on disk. The date
    /// is the only exception (JSON has no TOML date) and that is written down in
    /// `json_value`.
    #[test]
    fn passthrough_is_mapped_by_value_and_type() {
        let doc: toml::Table = toml::from_str(
            r#"
            a = "text"
            b = 10
            c = true
            d = 1.5
            [e]
            f = "in the table"
            "#,
        )
        .unwrap();

        let j = json_object(doc.iter());

        assert_eq!(j["a"], "text");
        assert_eq!(j["b"], 10);
        assert_eq!(j["c"], true);
        assert_eq!(j["c"], serde_json::json!(true));
        assert_eq!(j["d"], 1.5);
        assert_eq!(j["e"]["f"], "in the table");
    }

    /// An empty `passthrough` table is `{}`, not a missing field — a field that
    /// appears only occasionally does not give a script a stable shape.
    #[test]
    fn an_empty_passthrough_is_an_empty_object() {
        let p = std::collections::BTreeMap::new();
        assert_eq!(json_object(p.iter()), serde_json::json!({}));
    }

    /// The record carries all the agreed fields, and `extra` is always present.
    #[test]
    fn the_record_has_all_the_agreed_fields() {
        let b = Bookmark {
            name: "web".into(),
            hostname: "10.0.0.1".into(),
            ..Bookmark::default()
        };

        let j = record(&b);

        for field in [
            "name",
            "group",
            "alias",
            "hostname",
            "port",
            "user",
            "auth",
            "legacy_algorithms",
            "note",
            "tags",
            "tunnels",
            "extra",
        ] {
            assert!(j.get(field).is_some(), "missing field `{field}`: {j}");
        }
        assert!(
            j["auth"].get("extra").is_some(),
            "auth carries `extra`: {j}"
        );
    }

    /// The policy comes from the settings; the explicit flags override it.
    ///
    /// The claim does not rely on `Settings::default()` having particular
    /// values — if `ssh.password_policy` changes in the schema, this test still
    /// has to pass, because it compares with `Settings::default()` and not with
    /// a literal.
    #[test]
    fn the_default_policy_is_from_the_schema_and_the_flags_override_it() {
        let ctx = Ctx {
            json: false,
            ssh_config: None,
            settings_path: None,
            bookmarks_path: None,
            vault_path: None,
            ..Default::default()
        };

        let (mode, remember) = policy(&ctx, false, false).expect("the defaults load");
        let s = Settings::default();
        assert_eq!(
            Some(mode.as_str()),
            s.get("ssh.password_policy").and_then(|v| v.as_str()),
            "without settings and without flags the policy is the value from the schema"
        );
        assert_eq!(
            Some(remember),
            s.get("ssh.save_passwords").and_then(|v| v.as_bool()),
            "the same for `save_passwords`"
        );

        assert!(
            policy(&ctx, true, false).expect("the defaults load").1,
            "`--password-save` turns remembering on"
        );
        assert!(
            !policy(&ctx, false, true).expect("the defaults load").1,
            "`--no-password-save` turns remembering off"
        );
    }
}
