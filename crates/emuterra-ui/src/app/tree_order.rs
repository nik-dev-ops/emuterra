//! **The tree's order and its remembered folders** — the window's half.
//!
//! The order itself is the shared core's (`emuterra_session::tree_order`):
//! the caller's tree hook reads `ui.sidebar_sort` and builds the rows in that
//! order. The window keeps the choice to refuse a drag that only places a row
//! among its siblings in a sorted tree, writes the choice from the *Sort by*
//! menu, moves the selected row with `Alt+Up` / `Alt+Down` (the keyboard way to
//! reorder, W09), and remembers which folders were left closed.

use super::*;
use emuterra_session::bookmarks::{Dragged, DropAt};
use emuterra_session::tree_order::TreeSort;

/// The full path of the folder row `i` of `rows` (`B/C` for `C` under `B`).
pub(super) fn folder_path_in(rows: &[TreeRow], i: usize) -> Option<String> {
    let row = rows.get(i)?;
    if !matches!(row.kind, chrome::RowKind::Folder { .. }) {
        return None;
    }
    let mut segments = vec![row.label.clone()];
    let mut depth = row.depth;
    for above in rows[..i].iter().rev() {
        if depth == 0 {
            break;
        }
        if matches!(above.kind, chrome::RowKind::Folder { .. }) && above.depth < depth {
            segments.push(above.label.clone());
            depth = above.depth;
        }
    }
    segments.reverse();
    Some(segments.join(&emuterra_session::bookmarks::FOLDER_SEPARATOR.to_string()))
}

/// The row of the same kind and depth next to row `i`, within the same parent:
/// the one above (`down == false`) or below.
pub(super) fn sibling_of(rows: &[TreeRow], i: usize, down: bool) -> Option<usize> {
    let row = rows.get(i)?;
    let folder = matches!(row.kind, chrome::RowKind::Folder { .. });
    let same = |r: &TreeRow| matches!(r.kind, chrome::RowKind::Folder { .. }) == folder;
    let mut j = i;
    loop {
        j = if down { j + 1 } else { j.checked_sub(1)? };
        let r = rows.get(j)?;
        if r.depth < row.depth {
            return None;
        }
        if r.depth == row.depth {
            return same(r).then_some(j);
        }
    }
}

impl TerminalApp {
    /// Hands the window the tree's order, read from `ui.sidebar_sort`.
    pub fn with_tree_sort(mut self, sort: TreeSort) -> Self {
        self.tree_sort = sort;
        self
    }

    /// The tree's order.
    pub fn tree_sort(&self) -> TreeSort {
        self.tree_sort
    }

    /// Hands the window where the closed folders are remembered, and closes
    /// the ones the file names. Call it after [`Self::with_tree`].
    pub fn with_tree_state_path(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        let path = path.into();
        let state = emuterra_session::tree_state::load(&path);
        // A folder is remembered by its path and closed by its name: the name
        // is what the window keys its open/closed state by, and it is what a
        // folder moved by the shell still has.
        self.collapsed = state
            .collapsed
            .iter()
            .map(|p| {
                emuterra_session::bookmarks::folder_segments(p)
                    .last()
                    .map_or_else(|| p.clone(), |s| s.to_string())
            })
            .collect();
        self.collapsed.dedup();
        self.tree_state_saved = state.collapsed;
        self.tree_state_path = Some(path);
        self.tree = self.visible_tree();
        self
    }

    /// The paths of the closed folders, over the whole tree.
    pub fn collapsed_folder_paths(&self) -> Vec<String> {
        let mut out: Vec<String> = (0..self.all_rows.len())
            .filter(|&i| {
                matches!(self.all_rows[i].kind, chrome::RowKind::Folder { .. })
                    && self.collapsed.contains(&self.all_rows[i].label)
            })
            .filter_map(|i| folder_path_in(&self.all_rows, i))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Writes the closed folders when they changed. Silent on failure: the
    /// tree works the same, only the next start opens every folder.
    pub(super) fn persist_tree_state(&mut self) {
        let Some(path) = self.tree_state_path.clone() else {
            return;
        };
        let now = self.collapsed_folder_paths();
        if now == self.tree_state_saved {
            return;
        }
        let state = emuterra_session::tree_state::TreeState::with_collapsed(now.clone());
        if emuterra_session::tree_state::save(&path, &state).is_ok() {
            self.tree_state_saved = now;
        }
    }

    /// The *Sort by* menu's choice: written the way `emt config set`
    /// writes it, and the tree is read again in that order.
    pub fn set_tree_sort(&mut self, sort: TreeSort) -> bool {
        if !self.persist("ui.sidebar_sort", sort.as_str()) {
            return false;
        }
        self.tree_sort = sort;
        self.refresh_tree();
        self.note = tr!("tree-sort.changed", "order" => &tr!(sort_key(sort)));
        self.request_redraw();
        true
    }

    /// `Alt+Up` / `Alt+Down` on the selected row: the keyboard's reorder. It
    /// writes through the store call a drop and `emt bookmark mv` use.
    /// Whether the key was taken.
    pub fn move_selected_row(&mut self, down: bool) -> bool {
        let Some(i) = self.selected_row else {
            return false;
        };
        let Some(row) = self.tree.get(i).cloned() else {
            return false;
        };
        if self.tree_sort != TreeSort::Manual {
            self.note = tr!("tree-drag.refused-sorted");
            self.request_redraw();
            return true;
        }
        let Some(j) = sibling_of(&self.tree, i, down) else {
            return true;
        };
        let (dragged, at) = match row.kind {
            chrome::RowKind::Session => {
                let other = self.tree[j].label.clone();
                (
                    Dragged::Bookmark(row.label.clone()),
                    if down {
                        DropAt::After(other)
                    } else {
                        DropAt::Before(other)
                    },
                )
            }
            chrome::RowKind::Folder { .. } => {
                let (Some(me), Some(other)) =
                    (self.folder_path_of_row(i), self.folder_path_of_row(j))
                else {
                    return true;
                };
                if row.label == emuterra_session::hosts::BOOKMARKS
                    || self.tree[j].label == emuterra_session::hosts::BOOKMARKS
                {
                    return true;
                }
                (
                    Dragged::Folder(me),
                    if down {
                        DropAt::AfterFolder(other)
                    } else {
                        DropAt::BeforeFolder(other)
                    },
                )
            }
            _ => return true,
        };
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-writable");
            return true;
        };
        match store.move_items(std::slice::from_ref(&dragged), &at) {
            Ok(_) => {
                self.refresh_tree();
                if let Some(k) = self.tree.iter().position(|r| r.label == row.label) {
                    self.select_row(k);
                }
                self.note = tr!("tree-move.moved", "name" => &row.label);
            }
            Err(e) => self.note = e.to_string(),
        }
        self.request_redraw();
        true
    }
}

/// The catalogue key of an order's name in the *Sort by* menu.
pub fn sort_key(sort: TreeSort) -> &'static str {
    match sort {
        TreeSort::Manual => "tree-sort.manual",
        TreeSort::Name => "tree-sort.name",
        TreeSort::NameDesc => "tree-sort.name-desc",
        TreeSort::Host => "tree-sort.host",
    }
}

/// The table a host row's tooltip shows: one `label\tvalue` per line.
pub fn host_tooltip_text(s: &emuterra_session::host_summary::HostSummary) -> String {
    use emuterra_session::host_summary::AuthSummary;
    let mut lines = vec![format!("{}\t{}", tr!("host-tooltip.name"), s.name)];
    if let Some(alias) = &s.alias {
        lines.push(format!("{}\t{alias}", tr!("host-tooltip.alias")));
    }
    lines.push(format!("{}\t{}", tr!("host-tooltip.hostname"), s.hostname));
    lines.push(format!("{}\t{}", tr!("host-tooltip.port"), s.port));
    lines.push(format!("{}\t{}", tr!("host-tooltip.user"), s.user));
    let auth = match &s.auth {
        AuthSummary::Password => tr!("host-tooltip.auth-password"),
        AuthSummary::Key(path) => tr!("host-tooltip.auth-key", "path" => path),
        AuthSummary::Other(mode) => mode.clone(),
    };
    lines.push(format!("{}\t{auth}", tr!("host-tooltip.auth")));
    // The note stands after a blank line, one table row per line of it.
    let note = note_tooltip_lines(&s.note);
    if !note.is_empty() {
        lines.push(String::new());
        for (k, line) in note.into_iter().enumerate() {
            let label = if k == 0 {
                tr!("host-tooltip.note")
            } else {
                String::new()
            };
            lines.push(format!("{label}\t{line}"));
        }
    }
    lines.join("\n")
}

/// The most lines and characters of a note a tooltip shows.
const NOTE_TOOLTIP_LINES: usize = 10;
const NOTE_TOOLTIP_CHARS: usize = 500;

/// A note cut for a tooltip: trimmed, at most [`NOTE_TOOLTIP_LINES`] lines and
/// [`NOTE_TOOLTIP_CHARS`] characters, ending in `…` when something was cut.
/// Empty for an empty (or blank) note.
pub fn note_tooltip_lines(note: &str) -> Vec<String> {
    let note = note.trim();
    let note = note.replace('\t', " ");
    if note.is_empty() {
        return Vec::new();
    }
    let mut cut = false;
    let mut budget = NOTE_TOOLTIP_CHARS;
    let mut out: Vec<String> = Vec::new();
    for line in note.lines() {
        if out.len() == NOTE_TOOLTIP_LINES {
            cut = true;
            break;
        }
        let line = line.trim_end();
        let len = line.chars().count();
        if len > budget {
            out.push(line.chars().take(budget).collect());
            cut = true;
            break;
        }
        budget -= len;
        out.push(line.to_string());
    }
    if cut {
        if let Some(last) = out.last_mut() {
            last.push('\u{2026}');
        }
    }
    out
}

impl TerminalApp {
    /// Hands the window the way to read a host's facts for its tooltip.
    pub fn with_host_summary_source(
        mut self,
        source: impl Fn(&str) -> Option<emuterra_session::host_summary::HostSummary>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.host_summary_source = Some(std::sync::Arc::new(source));
        self
    }

    /// The tooltip of the host row under the pointer, once the pointer has
    /// rested for the delay. Placed to the **right** of the row's band, top
    /// aligned with it, so it never covers the row, its icon or its badges.
    pub fn host_row_tooltip(&self, at: (f32, f32)) -> Option<chrome::Tooltip> {
        let (row, _) = self.host_tooltip.hovered()?;
        if !self
            .host_tooltip
            .due(std::time::Instant::now(), self.tooltip_delay_ms)
        {
            return None;
        }
        if self.hit_at(at.0, at.1) != chrome::Hit::TreeRow(row) {
            return None;
        }
        let label = self.tree.get(row).map(|r| r.label.clone())?;
        let band = self
            .hits
            .as_ref()?
            .tree_rows
            .iter()
            .find(|s| s.hit == chrome::Hit::TreeRow(row))
            .map(|s| s.band)?;
        let source = self.host_summary_source.as_ref()?;
        let summary = {
            let mut cache = self.host_summary_cache.lock().ok()?;
            match cache.as_ref() {
                Some((name, s)) if *name == label => s.clone(),
                _ => {
                    let s = source(&label);
                    *cache = Some((label.clone(), s.clone()));
                    s
                }
            }
        }?;
        Some(chrome::Tooltip {
            text: host_tooltip_text(&summary),
            at,
            anchor: Some(host_tooltip_anchor(band)),
        })
    }
}

/// The anchor a host row's tooltip is placed by: a zero-height mark at the
/// row's **right edge and top**, so [`chrome::tooltip_origin`] puts the plate
/// beside the row (to its right), top aligned with it.
pub fn host_tooltip_anchor(band: chrome::Band) -> (f32, f32, f32, f32) {
    (band.x + band.w, band.y, 0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(note: &str) -> emuterra_session::host_summary::HostSummary {
        emuterra_session::host_summary::HostSummary {
            name: "web-1".into(),
            alias: None,
            hostname: "192.0.2.10".into(),
            port: "22".into(),
            user: "deploy".into(),
            auth: emuterra_session::host_summary::AuthSummary::Password,
            note: note.into(),
        }
    }

    #[test]
    fn an_empty_note_leaves_the_tooltip_as_it_was() {
        let plain = host_tooltip_text(&summary(""));
        assert_eq!(host_tooltip_text(&summary("  \n ")), plain);
        assert!(!plain.contains(&tr!("host-tooltip.note")));
    }

    #[test]
    fn a_note_follows_the_table_after_a_blank_line() {
        let text = host_tooltip_text(&summary("  ticket 4821\nrenew in March  "));
        let tail: Vec<&str> = text.lines().rev().take(4).collect();
        assert_eq!(tail[0], "\trenew in March");
        assert_eq!(
            tail[1],
            format!("{}\tticket 4821", tr!("host-tooltip.note"))
        );
        assert_eq!(tail[2], "");
    }

    #[test]
    fn a_long_note_is_cut_with_an_ellipsis() {
        let many = (1..=30)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let lines = note_tooltip_lines(&many);
        assert_eq!(lines.len(), 10);
        assert_eq!(lines[9], "line 10\u{2026}");
        let wide = "x".repeat(900);
        let lines = note_tooltip_lines(&wide);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].chars().count(), 501);
        assert!(lines[0].ends_with('\u{2026}'));
        assert_eq!(note_tooltip_lines("short"), ["short"]);
    }

    fn r(depth: u8, label: &str, folder: bool) -> TreeRow {
        TreeRow {
            depth,
            label: label.into(),
            kind: if folder {
                chrome::RowKind::Folder { expanded: true }
            } else {
                chrome::RowKind::Session
            },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }
    }

    #[test]
    fn siblings_stay_within_their_parent_and_kind() {
        let rows = vec![
            r(0, "PROD", true),
            r(1, "db", true),
            r(2, "db-1", false),
            r(1, "web-1", false),
            r(1, "web-2", false),
            r(0, "LAB", true),
        ];
        assert_eq!(sibling_of(&rows, 3, true), Some(4));
        assert_eq!(
            sibling_of(&rows, 3, false),
            None,
            "a folder is not a host's sibling"
        );
        assert_eq!(sibling_of(&rows, 4, true), None);
        assert_eq!(sibling_of(&rows, 0, true), Some(5));
        assert_eq!(sibling_of(&rows, 5, false), Some(0));
        assert_eq!(folder_path_in(&rows, 1).as_deref(), Some("PROD/db"));
    }
}
