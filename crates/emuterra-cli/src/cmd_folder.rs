//! `emt folder add|rm|rename|ls`.
//!
//! ## What a folder is
//!
//! A folder is a **path** (`B/C`) and the bookmarks that name it in their
//! `group`. A folder that holds no host yet is written down as a `[[folder]]`
//! entry — the same entry that holds a folder's **key** — so an empty folder
//! and a folder with a key are one kind of thing in the file.
//!
//! ## Why the commands exist
//!
//! The window's tree menu can create a folder, rename one and remove one; the
//! shell has to be able to do the same, over the same store and with the same
//! refusals.
//!
//! ## The refusals, and they are the **store's**
//!
//! * A folder that holds hosts is **not** removed — the refusal says how many
//!   hosts are in it, and **nothing is written**.
//! * A folder that is **already there** under the new name is not renamed into
//!   it.
//! * A name that is **taken** is not renamed over.
//!
//! Each of them is the store's own rule, so the window and the shell cannot
//! disagree about what a folder may be.

use crate::{Ctx, FolderAction, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK};
use emuterra_session::bookmarks::{BookmarkStore, Dragged, DropAt};

/// The bookmark store — a short name instead of a long path.
type Store = BookmarkStore;

/// `emt folder …` — the folders of `bookmarks.toml`.
pub fn run(ctx: &Ctx, action: FolderAction) -> u8 {
    let store = match store(ctx) {
        Ok(s) => s,
        Err(e) => return error(e),
    };
    match action {
        FolderAction::Add { path } => add(ctx, &store, &path),
        FolderAction::Rm { path } => remove(ctx, &store, &path),
        FolderAction::Rename { from, to } => rename(ctx, &store, &from, &to),
        FolderAction::Mv {
            path,
            to,
            before,
            after,
        } => {
            let at = match (to, before, after) {
                (Some(to), _, _) => {
                    let to = emuterra_session::bookmarks::normalise_folder(&to);
                    DropAt::Into((!to.is_empty()).then_some(to))
                }
                (_, Some(b), _) => {
                    DropAt::BeforeFolder(emuterra_session::bookmarks::normalise_folder(&b))
                }
                (_, _, Some(a)) => {
                    DropAt::AfterFolder(emuterra_session::bookmarks::normalise_folder(&a))
                }
                _ => DropAt::Into(None),
            };
            move_folder(ctx, &store, &path, &at)
        }
        FolderAction::Ls => list(ctx, &store),
    }
}

/// The store, from the paths the context carries.
///
/// It is the **bookmark command's** store: the two commands must build the
/// same one, or the same file would be written two ways.
fn store(ctx: &Ctx) -> Result<Store, emuterra_session::ConfigError> {
    crate::cmd_bookmark::store(ctx)
}

// ── add ─────────────────────────────────────────────────────────────────────

/// Creates a folder — even one that holds no host yet.
fn add(ctx: &Ctx, store: &Store, path: &str) -> u8 {
    let existed = folder_exists(store, path);
    match store.ensure_folder(path) {
        Ok(()) => {
            if ctx.json {
                crate::cmd_bookmark::print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "folder": emuterra_session::bookmarks::normalise_folder(path),
                    "existed": existed,
                }));
            } else {
                // Nothing is written for a folder that is already there: say so
                // instead of "created" twice.
                let name = emuterra_session::bookmarks::normalise_folder(path);
                let where_ = emuterra_session::display_path(&store.path);
                if existed {
                    println!(
                        "{}",
                        crate::i18n::t_with(
                            "cmd.folder.exists",
                            &[("name", &name), ("where", &where_)]
                        )
                    );
                } else {
                    println!(
                        "✓ {}",
                        crate::i18n::t_with(
                            "cmd.folder.created",
                            &[("name", &name), ("where", &where_)]
                        )
                    );
                }
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

/// Is `path` a folder — written down as an entry, or named by a host's group?
fn folder_exists(store: &Store, path: &str) -> bool {
    let wanted = emuterra_session::bookmarks::normalise_folder(path);
    if wanted.is_empty() {
        return false;
    }
    let entry = store.folders().is_ok_and(|fs| {
        fs.iter()
            .any(|f| emuterra_session::bookmarks::normalise_folder(&f.path) == wanted)
    });
    entry
        || store.load().is_ok_and(|bs| {
            bs.iter().any(|b| {
                b.group
                    .as_deref()
                    .is_some_and(|g| emuterra_session::bookmarks::normalise_folder(g) == wanted)
            })
        })
}

// ── rm ──────────────────────────────────────────────────────────────────────

/// Removes a folder — and only an **empty** one.
fn remove(ctx: &Ctx, store: &Store, path: &str) -> u8 {
    let wanted = emuterra_session::bookmarks::normalise_folder(path);
    if !folder_exists(store, &wanted) {
        eprintln!(
            "✗ {}",
            crate::i18n::t_with("cmd.folder.not-found", &[("name", &wanted)])
        );
        eprintln!("  {}", crate::i18n::t("cmd.folder.list-hint"));
        return EXIT_NOT_FOUND;
    }
    match store.remove_folder(&wanted) {
        Ok(_) => {
            if ctx.json {
                crate::cmd_bookmark::print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "removed": wanted,
                }));
            } else {
                println!(
                    "✓ {}",
                    crate::i18n::t_with(
                        "cmd.folder.removed",
                        &[
                            ("name", &wanted),
                            ("where", &emuterra_session::display_path(&store.path)),
                        ],
                    )
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

// ── rename ──────────────────────────────────────────────────────────────────

/// Renames a folder — and the hosts in it.
fn rename(ctx: &Ctx, store: &Store, from: &str, to: &str) -> u8 {
    match store.rename_folder(from, to) {
        Ok(_) => {
            let from = emuterra_session::bookmarks::normalise_folder(from);
            let to = emuterra_session::bookmarks::normalise_folder(to);
            if ctx.json {
                crate::cmd_bookmark::print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "renamed": from,
                    "to": to,
                }));
            } else {
                println!(
                    "✓ {}",
                    crate::i18n::t_with("cmd.folder.renamed", &[("from", &from), ("to", &to)])
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

// ── mv ──────────────────────────────────────────────────────────────────────

/// Moves a folder into another one — the shell's half of a folder dropped on a
/// folder in the sidebar. The refusals are [`BookmarkStore::move_items`]'s.
fn move_folder(ctx: &Ctx, store: &Store, path: &str, at: &DropAt) -> u8 {
    let path = emuterra_session::bookmarks::normalise_folder(path);
    // Where it went, for the sentence: the folder it is in now.
    let to = match at {
        DropAt::Into(t) => t.clone().unwrap_or_default(),
        DropAt::BeforeFolder(t) | DropAt::AfterFolder(t) => {
            emuterra_session::tree_order::parent_of(t)
                .unwrap_or_default()
                .to_string()
        }
        DropAt::Before(_) | DropAt::After(_) => String::new(),
    };
    match store.move_items(&[Dragged::Folder(path.clone())], at) {
        Ok((_, changed)) => {
            if ctx.json {
                crate::cmd_bookmark::print_json(&serde_json::json!({
                    "path": store.path.display().to_string(),
                    "moved": path,
                    "to": to,
                    "changed": changed,
                }));
            } else if changed {
                println!(
                    "✓ {}",
                    crate::i18n::t_with("cmd.folder.moved", &[("name", &path), ("to", &to)])
                );
            } else {
                println!(
                    "{}",
                    crate::i18n::t_with("cmd.folder.not-moved", &[("name", &path)])
                );
            }
            EXIT_OK
        }
        Err(e) => error(e),
    }
}

// ── ls ──────────────────────────────────────────────────────────────────────

/// Lists the folders — every one of them, by full path.
fn list(ctx: &Ctx, store: &Store) -> u8 {
    let folders = match store.folders() {
        Ok(f) => f,
        Err(e) => return error(e),
    };
    // The folders of the **bookmarks** as well: a folder that holds hosts but
    // chose no key is a folder, and a listing that left it out would be a
    // listing of half the tree.
    let mut paths: Vec<String> = folders
        .iter()
        .map(|f| emuterra_session::bookmarks::normalise_folder(&f.path))
        .filter(|p| !p.is_empty())
        .collect();
    if let Ok(bookmarks) = store.load() {
        for b in bookmarks {
            if let Some(group) = b.group.as_deref() {
                let g = emuterra_session::bookmarks::normalise_folder(group);
                if !g.is_empty() && !paths.contains(&g) {
                    paths.push(g);
                }
            }
        }
    }
    paths.sort();

    if ctx.json {
        let arr: Vec<serde_json::Value> = paths
            .iter()
            .map(|p| serde_json::json!({ "path": p }))
            .collect();
        crate::cmd_bookmark::print_json(&serde_json::Value::Array(arr));
    } else if paths.is_empty() {
        eprintln!(
            "{}",
            crate::i18n::t_with(
                "cmd.folder.none",
                &[("where", &emuterra_session::display_path(&store.path))]
            )
        );
        eprintln!("  {}", crate::i18n::t("cmd.folder.create-hint"));
    } else {
        println!(
            "{}\n",
            crate::i18n::t_counted(
                [
                    "cmd.folder.count.one",
                    "cmd.folder.count.few",
                    "cmd.folder.count.many",
                ],
                paths.len(),
                &[
                    ("count", &paths.len().to_string()),
                    ("where", &emuterra_session::display_path(&store.path))
                ],
            )
        );
        for p in &paths {
            println!("  {p}");
        }
    }
    EXIT_OK
}

// ── the shared error ────────────────────────────────────────────────────────

/// The one way this module reports a fault.
///
/// The exit code comes from the **kind** of the fault and not from the English
/// of the message: a configuration fault is `8`, and a script has to be able to
/// tell it apart from a usage fault.
fn error(e: emuterra_session::ConfigError) -> u8 {
    eprintln!("✗ {e}");
    EXIT_CONFIG
}
