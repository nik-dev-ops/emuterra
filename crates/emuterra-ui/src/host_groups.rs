//! The **one** grouping by folder — the host picker's and the host manager's.
//!
//! ## Why a module and not two functions
//!
//! Because the **picker** and the **manager** list the same hosts and both say
//! which folder a host is in, and two grouping rules would be two answers to
//! "which folder is this host in". The rule is **one** function, and both
//! panels ask it — the way the tree asks the sidebar's one list of folders.
//!
//! ## The rule
//!
//! * the folders come in the order of their **names**, and the hosts of **no**
//!   folder come **last**: a person reads the folders first;
//! * the hosts of a folder keep the order they were given in;
//! * the folder is the **whole path** (`INFRASTRUCTURE/STORAGE`), so two
//!   sub-folders with one name under two parents are two folders and their
//!   hosts never interleave.

use emuterra_session::tr;

/// The catalogue key of the words for the hosts that are in **no** folder.
pub const NO_FOLDER: &str = "host-groups.no-folder";

/// The **groups** of a list of items by their folder path.
///
/// The items are the **pairs** of a folder path and the item itself: the
/// folder is what the groups are built from, and the item is what the group
/// holds.
///
/// The folders are **sorted** — by their names, and the ones of no folder
/// **last** — and the items of a folder keep the order they were given in.
pub fn group_by_folder<T>(items: Vec<(String, T)>) -> Vec<(String, Vec<T>)> {
    let mut out: Vec<(String, Vec<T>)> = Vec::new();
    for (folder, item) in items {
        match out.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, items)) => items.push(item),
            None => out.push((folder, vec![item])),
        }
    }
    out.sort_by(|a, b| {
        let empty = |folder: &String| folder.is_empty();
        empty(&a.0).cmp(&empty(&b.0)).then(a.0.cmp(&b.0))
    });
    out
}

/// The **name** of a folder: its path, or the words for the hosts that are in
/// no folder.
///
/// The words are the **same** for the picker and for the manager: a host that
/// is in no folder is in no folder, and two panels that call it two different
/// names are two answers to one question.
pub fn folder_name(folder: &str) -> String {
    if folder.is_empty() {
        tr!(NO_FOLDER).to_string()
    } else {
        folder.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folders come in the order of their names, and the hosts of **no**
    /// folder come **last**.
    #[test]
    fn the_folders_are_sorted_and_the_empty_one_is_last() {
        let groups = group_by_folder(vec![
            ("STAGING".to_string(), 1),
            ("".to_string(), 2),
            ("PROD".to_string(), 3),
            ("PROD".to_string(), 4),
        ]);
        let names: Vec<&str> = groups.iter().map(|(folder, _)| folder.as_str()).collect();
        assert_eq!(names, ["PROD", "STAGING", ""]);
        let counts: Vec<usize> = groups.iter().map(|(_, items)| items.len()).collect();
        assert_eq!(counts, [2, 1, 1], "the hosts of a folder stay together");
    }

    /// The hosts of a folder keep the order they were given in.
    #[test]
    fn the_hosts_of_a_folder_keep_their_order() {
        let groups = group_by_folder(vec![
            ("PROD".to_string(), "web-1".to_string()),
            ("STAGING".to_string(), "web-2".to_string()),
            ("PROD".to_string(), "db-1".to_string()),
        ]);
        let prod: Vec<&str> = groups[0].1.iter().map(|s| s.as_str()).collect();
        assert_eq!(prod, ["web-1", "db-1"]);
    }

    /// The folder of no folder has words, and a folder has its path.
    #[test]
    fn the_name_of_a_folder_is_its_path_or_the_words() {
        assert_eq!(folder_name("PROD/EU"), "PROD/EU");
        assert!(!folder_name("").is_empty(), "the empty folder has words");
    }
}
