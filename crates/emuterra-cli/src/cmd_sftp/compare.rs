//! `compare LOCAL REMOTE` — the Files page's *Compare* as a command.
//!
//! The classification is [`emuterra_transfer::compare_listings`], the function
//! the page marks its rows with: only-left (only in `LOCAL`), only-right (only
//! in `REMOTE`), newer-left, newer-right, different. Only the two folders'
//! own entries are compared, by name, size and modified time.

use std::path::Path;

use emuterra_transfer::{compare_listings, ListingClass, Node, Tree};

use super::Fault;
use crate::Ctx;

/// One entry of the remote folder, whichever way it was listed.
pub(super) struct RemoteItem {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

/// The tree of a local folder's entries.
fn local_tree(dir: &Path, show_hidden: bool) -> Result<Tree, Fault> {
    let read = std::fs::read_dir(dir)
        .map_err(|error| Fault::Usage(format!("✗ {}: {error}\n", dir.display())))?;
    let mut tree = Tree::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let node = if meta.is_dir() {
            Node::directory(mtime)
        } else {
            Node::file(meta.len(), mtime)
        };
        tree.insert(name.as_bytes(), node);
    }
    Ok(tree)
}

/// Compares the local folder `dir` with the remote entries and prints the
/// classification, one `CLASS  NAME` line per name that differs.
pub(super) fn report(
    ctx: &Ctx,
    dir: &Path,
    remote_path: &str,
    remote: &[RemoteItem],
    show_hidden: bool,
) -> Result<String, Fault> {
    let left = local_tree(dir, show_hidden)?;
    let mut right = Tree::new();
    for item in remote {
        if !show_hidden && item.name.starts_with('.') {
            continue;
        }
        let node = if item.is_dir {
            Node::directory(item.mtime)
        } else {
            Node::file(item.size, item.mtime)
        };
        right.insert(item.name.as_bytes(), node);
    }
    let diffs = compare_listings(&left, &right);
    if ctx.json {
        let rows: Vec<serde_json::Value> = diffs
            .iter()
            .map(|d| {
                serde_json::json!({
                    "name": String::from_utf8_lossy(&d.name),
                    "class": d.class.word(),
                })
            })
            .collect();
        let document = serde_json::json!({
            "command": "compare",
            "local": dir.display().to_string(),
            "remote": remote_path,
            "differences": rows,
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    let mut text = String::new();
    for d in &diffs {
        text.push_str(&format!(
            "{:<11} {}\n",
            d.class.word(),
            crate::display_safe::display_name(&String::from_utf8_lossy(&d.name))
        ));
    }
    let only = |c: ListingClass| diffs.iter().filter(|d| d.class == c).count();
    let only_here = only(ListingClass::OnlyLeft) + only(ListingClass::OnlyRight);
    text.push_str(&format!(
        "{}\n",
        crate::i18n::t_with(
            "cmd.sftp.compare-summary",
            &[
                ("different", &(diffs.len() - only_here).to_string()),
                ("only", &only_here.to_string()),
            ],
        )
    ));
    Ok(text)
}

/// The two arguments of `compare`.
pub(super) fn two_arguments(args: &[String]) -> Result<(String, String), Fault> {
    match args {
        [local, remote] => Ok((local.clone(), remote.clone())),
        _ => Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t("cmd.sftp.compare-usage")
        ))),
    }
}
