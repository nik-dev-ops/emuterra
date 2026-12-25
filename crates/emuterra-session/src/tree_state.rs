//! **The sessions tree's own state** — `tree_state.toml` in the data
//! directory: which folders the person left **closed**.
//!
//! ## Why a file of its own and not `bookmarks.toml`
//!
//! Because a click on a folder is not an edit of a bookmark: every write of
//! `bookmarks.toml` rotates its backups (`bookmarks.backup_count`), and five
//! clicks on folders would push the person's last real backups out. The
//! reasoning is the one `sftp_state.toml` was given.
//!
//! A folder is named by its **path** (`PROD/db`). A path that no longer exists
//! (the folder was moved or renamed outside the window) falls back to the
//! folder's **name**, which is what the window keys its open/closed state by,
//! so a moved folder stays closed. A new folder is open, as it always was.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeState {
    /// The paths of the closed folders, sorted.
    #[serde(default)]
    pub collapsed: Vec<String>,
}

impl TreeState {
    /// A state with these closed folders, sorted and without repeats.
    pub fn with_collapsed(mut paths: Vec<String>) -> Self {
        paths.sort();
        paths.dedup();
        Self { collapsed: paths }
    }
}

/// Reads the file. A missing or damaged file is an empty state: the tree opens
/// every folder, which is what it did before the file existed.
pub fn load(path: &Path) -> TreeState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

/// Writes the file atomically (`0600`, like every file this program writes).
pub fn save(path: &Path, state: &TreeState) -> Result<(), String> {
    let text = toml::to_string_pretty(state).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    emuterra_fsutil::write_atomic_detailed(path, text.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_round_trips_and_a_missing_file_is_empty() {
        let dir = std::env::temp_dir().join(format!("lt-tree-state-{}", std::process::id()));
        let file = dir.join("tree_state.toml");
        assert_eq!(load(&file), TreeState::default());
        let s = TreeState::with_collapsed(vec!["PROD/db".into(), "LAB".into(), "LAB".into()]);
        save(&file, &s).unwrap();
        assert_eq!(load(&file).collapsed, vec!["LAB", "PROD/db"]);
        std::fs::write(&file, "collapsed = [").unwrap();
        assert_eq!(load(&file), TreeState::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
