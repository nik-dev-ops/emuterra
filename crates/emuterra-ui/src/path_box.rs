//! The **path box** of the file browsers.
//!
//! One editable field with a folder icon at the left and a drop-down arrow at
//! the right, in the sidebar browser and in both panes of the Files page. It
//! replaced the breadcrumb of the 12-08 redesign: a click on a segment is not
//! needed when the drop-down lists the parents.
//!
//! This module is **data only**: what the drop-down lists, how a typed
//! folder name is completed, and the state of the open drop-down. The painter
//! ([`crate::chrome::paint_path_box`]) and the window's handlers read it, so
//! the list that is drawn is the list that is chosen from.

use crate::chrome::{Dropdown, DropdownOption};

/// Where a path box stands: the sidebar browser or one pane of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathPlacement {
    /// The sidebar browser's box.
    Sidebar,
    /// One pane's box on the Files page.
    Page(crate::transfer_queue::PaneSide),
}

/// Whose list is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatOwner {
    /// A path box's drop-down.
    Path(PathPlacement),
    /// The sidebar toolbar's *More* menu.
    SidebarMore,
    /// The column header's menu: which columns are shown, and *Reset columns*.
    SidebarColumns,
    /// The Files page's column menu of one pane.
    PageColumns(crate::transfer_queue::PaneSide),
    /// The queue's *Speed limit* menu.
    QueueSpeed,
    /// The queue's *When done* menu.
    QueueWhenDone,
}

impl FloatOwner {
    /// Whether the list belongs to the Files page and not to the sidebar.
    pub fn is_page(self) -> bool {
        matches!(
            self,
            FloatOwner::Path(PathPlacement::Page(_))
                | FloatOwner::PageColumns(_)
                | FloatOwner::QueueSpeed
                | FloatOwner::QueueWhenDone
        )
    }
}

/// A list that floats over the browser: a path box's drop-down, or the
/// toolbar's *More* menu. Both are the window's one dropdown component
/// ([`crate::chrome::dropdown_layout`]), so they look and key alike.
#[derive(Debug, Clone, PartialEq)]
pub struct FloatList {
    /// Whose list it is.
    pub owner: FloatOwner,
    /// The entries: the value is what is chosen (a path, or a tool's name).
    pub options: Vec<DropdownOption>,
    /// Which entries cannot be chosen (a disabled tool), by index.
    pub disabled: Vec<usize>,
    /// The highlighted entry, the scroll and the hovered entry.
    pub list: Dropdown,
}

impl FloatList {
    /// A list opened on its first entry.
    pub fn open(owner: FloatOwner, options: Vec<DropdownOption>) -> FloatList {
        FloatList {
            owner,
            options,
            disabled: Vec::new(),
            list: Dropdown::open(0),
        }
    }

    /// The value of the entry at `index`.
    pub fn value_at(&self, index: usize) -> Option<&str> {
        self.options.get(index).map(|option| option.value.as_str())
    }

    /// Whether the entry at `index` can be chosen.
    pub fn is_enabled(&self, index: usize) -> bool {
        index < self.options.len() && !self.disabled.contains(&index)
    }
}

/// The folders above `path`, nearest first, root last.
///
/// `/srv/data/logs` has `/srv/data`, `/srv` and `/`; a Windows path keeps its
/// drive (`C:\Users\demo` has `C:\Users` and `C:\`). A relative path (`.` or
/// `~/x`) has the parts it names, and the home itself has none.
pub fn parents(path: &str) -> Vec<String> {
    let crumbs = crate::breadcrumb::crumbs(path.trim());
    if crumbs.len() < 2 {
        return Vec::new();
    }
    crumbs[..crumbs.len() - 1]
        .iter()
        .rev()
        .map(|crumb| crumb.path.clone())
        .collect()
}

/// What the drop-down lists: home, `/`, the parents of the current folder, and
/// then the folders visited on this host (newest first, at most `history_limit`).
///
/// Every folder is listed once, in the first place it would appear. `home` is
/// the path that is *opened* for the home entry (the server's `.`, a local home
/// folder); `None` leaves the entry out when the home is not known.
pub fn menu_options(
    current: &str,
    home: Option<&str>,
    history: &[String],
    history_limit: usize,
) -> Vec<DropdownOption> {
    let mut out: Vec<DropdownOption> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut push = |value: &str, label: String| {
        let value = value.trim();
        if value.is_empty() || seen.iter().any(|kept| kept == value) {
            return;
        }
        seen.push(value.to_string());
        out.push(DropdownOption::new(value, label));
    };
    if let Some(home) = home {
        push(home, "~".to_string());
    }
    let windows = current.contains('\\') && !current.contains('/');
    if !windows {
        push("/", "/".to_string());
    }
    for parent in parents(current) {
        push(&parent.clone(), parent);
    }
    for path in history.iter().take(history_limit) {
        // The folder the box is in is not a place to go to.
        if path != current {
            push(path, path.clone());
        }
    }
    out
}

/// What `Tab` does to a typed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completion {
    /// One folder matches: the whole path with the folder and a closing
    /// separator.
    Unique(String),
    /// Several match: the longest text they share (never shorter than what was
    /// typed) and how many there are.
    Partial(String, usize),
    /// Nothing matches; the text is left alone.
    None,
}

/// The folder a typed path asks the server to list for completion, and the
/// part of the last word already typed.
///
/// `/srv/da` is `("/srv", "da")`, `/sr` is `("/", "sr")`, and a path that ends
/// in a separator lists that folder with nothing typed.
pub fn completion_parent(typed: &str) -> (String, String) {
    let sep_at = typed.rfind(['/', '\\']);
    match sep_at {
        Some(at) => {
            let (head, tail) = typed.split_at(at + 1);
            let parent = if head.len() > 1 {
                head.trim_end_matches(['/', '\\']).to_string()
            } else {
                head.to_string()
            };
            let parent = if parent.is_empty() {
                head.to_string()
            } else {
                parent
            };
            (parent, tail.to_string())
        }
        None => (String::new(), typed.to_string()),
    }
}

/// Completes `typed` against the folder names of its parent (`folders`).
///
/// Matching is by prefix and case-sensitive on the remote side (where names
/// are), and the caller passes `ignore_case` for a local Windows path.
pub fn complete(typed: &str, folders: &[String], ignore_case: bool) -> Completion {
    let (_, word) = completion_parent(typed);
    let starts = |name: &str| {
        if ignore_case {
            name.to_lowercase().starts_with(&word.to_lowercase())
        } else {
            name.starts_with(&word)
        }
    };
    let mut hits: Vec<&String> = folders.iter().filter(|name| starts(name)).collect();
    hits.sort();
    let base = &typed[..typed.len() - word.len()];
    let sep = if typed.contains('\\') && !typed.contains('/') {
        '\\'
    } else {
        '/'
    };
    match hits.as_slice() {
        [] => Completion::None,
        [one] => Completion::Unique(format!("{base}{one}{sep}")),
        many => {
            let mut common: String = many[0].clone();
            for name in &many[1..] {
                let shared = common
                    .chars()
                    .zip(name.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                common = common.chars().take(shared).collect();
            }
            Completion::Partial(format!("{base}{common}"), many.len())
        }
    }
}

/// The end of the path that is wrong, as a character range of `typed`, for the
/// selection after a refused path: the last word the server did not find.
pub fn wrong_part(typed: &str) -> (usize, usize) {
    let total = typed.chars().count();
    let trimmed = typed.trim_end_matches(['/', '\\']);
    let end = trimmed.chars().count();
    let start = trimmed
        .char_indices()
        .rev()
        .find(|(_, c)| *c == '/' || *c == '\\')
        .map(|(at, _)| trimmed[..=at].chars().count())
        .unwrap_or(0);
    (start.min(end), end.min(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(options: &[DropdownOption]) -> Vec<&str> {
        options.iter().map(|o| o.value.as_str()).collect()
    }

    #[test]
    fn parents_run_from_the_nearest_up_to_the_root() {
        assert_eq!(parents("/srv/data/logs"), ["/srv/data", "/srv", "/"]);
        assert_eq!(parents("/srv"), ["/"]);
        assert!(parents("/").is_empty());
        assert_eq!(parents("C:\\Users\\demo"), ["C:\\Users", "C:\\"]);
        assert_eq!(parents("~/work/x"), ["~/work", "~"]);
    }

    #[test]
    fn the_drop_down_lists_home_root_parents_then_history_once_each() {
        let history = vec![
            "/srv/data/logs".to_string(),
            "/var/www".to_string(),
            "/srv".to_string(),
            "/opt".to_string(),
        ];
        let options = menu_options("/srv/data/logs", Some("."), &history, 10);
        assert_eq!(
            values(&options),
            [".", "/", "/srv/data", "/srv", "/var/www", "/opt"]
        );
        // The home entry reads as `~`; the others are the paths themselves.
        assert_eq!(options[0].label, "~");
        assert_eq!(options[2].label, "/srv/data");
    }

    #[test]
    fn the_history_limit_cuts_the_visited_folders_and_the_root_is_not_a_windows_folder() {
        let history: Vec<String> = (0..20).map(|n| format!("/h/{n}")).collect();
        let options = menu_options("/a", None, &history, 3);
        assert_eq!(values(&options), ["/", "/h/0", "/h/1", "/h/2"]);
        let windows = menu_options("C:\\a\\b", None, &[], 10);
        assert_eq!(values(&windows), ["C:\\a", "C:\\"]);
    }

    #[test]
    fn a_unique_folder_is_completed_with_its_separator() {
        let folders = vec!["data".to_string(), "log".to_string(), "lib".to_string()];
        assert_eq!(
            complete("/srv/da", &folders, false),
            Completion::Unique("/srv/data/".to_string())
        );
        assert_eq!(complete("/srv/zz", &folders, false), Completion::None);
    }

    #[test]
    fn several_folders_complete_to_what_they_share() {
        let folders = vec![
            "release-2026-a".to_string(),
            "release-2026-b".to_string(),
            "rel".to_string(),
        ];
        assert_eq!(
            complete("/srv/r", &folders, false),
            Completion::Partial("/srv/rel".to_string(), 3)
        );
        // An empty last word lists every folder and shares nothing.
        let two = vec!["a".to_string(), "b".to_string()];
        assert_eq!(
            complete("/srv/", &two, false),
            Completion::Partial("/srv/".to_string(), 2)
        );
    }

    #[test]
    fn completion_ignores_case_only_when_told_to() {
        let folders = vec!["Users".to_string()];
        assert_eq!(complete("C:\\us", &folders, false), Completion::None);
        assert_eq!(
            complete("C:\\us", &folders, true),
            Completion::Unique("C:\\Users\\".to_string())
        );
    }

    #[test]
    fn the_parent_to_list_is_the_text_before_the_last_word() {
        assert_eq!(completion_parent("/srv/da"), ("/srv".into(), "da".into()));
        assert_eq!(completion_parent("/sr"), ("/".into(), "sr".into()));
        assert_eq!(completion_parent("/srv/"), ("/srv".into(), String::new()));
        assert_eq!(completion_parent("x"), (String::new(), "x".into()));
    }

    #[test]
    fn the_wrong_part_is_the_last_word() {
        assert_eq!(wrong_part("/srv/nope"), (5, 9));
        assert_eq!(wrong_part("/srv/nope/"), (5, 9));
        assert_eq!(wrong_part("nope"), (0, 4));
    }

    #[test]
    fn the_list_remembers_which_entry_is_which_and_which_cannot_be_chosen() {
        let mut list = FloatList::open(
            FloatOwner::Path(PathPlacement::Sidebar),
            menu_options("/a/b", None, &[], 10),
        );
        assert_eq!(list.value_at(0), Some("/"));
        assert_eq!(list.value_at(1), Some("/a"));
        assert_eq!(list.value_at(9), None);
        list.disabled.push(1);
        assert!(list.is_enabled(0));
        assert!(!list.is_enabled(1));
        assert!(!list.is_enabled(9));
    }
}
