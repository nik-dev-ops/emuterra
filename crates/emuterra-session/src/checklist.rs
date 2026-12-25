//! The **import checklist** — the model behind "which hosts do I import?".
//!
//! ## What is here
//!
//! The **pure** half of the checklist: the candidates, the filter, the checked
//! flags and the rows the panel shows (the group headers and the hosts under
//! them). Nothing here draws anything and nothing here knows about a
//! terminal, so every caller asks the same question and gets the same answer.
//!
//! ## Why the checklist is **its own model** and not a list of candidates
//!
//! Because a checklist is **not** a list: it is a list, a **filter** over it,
//! a set of **checked** flags and a **grouping** — and the grouping is what a
//! person reads. A candidate list cannot answer "which rows are shown" and a
//! checked set cannot answer "in which order", and a front end that
//! assembled the two itself would have two answers to "what is in the
//! checklist".
//!
//! ## The **already imported** rows
//!
//! A host a bookmark already covers is **kept in the checklist** and marked as
//! imported: it is shown, it cannot be checked and it says why. The import
//! itself skips it, so the file is not written twice
//! ([`crate::import::import`]).
//!
//! A model that dropped the imported rows would make the panel shorter and
//! the panel **wrong**: a person who sees five hosts and imported four would
//! not know that the fifth one is already there.

use std::collections::BTreeMap;

/// One host of the source, as the checklist holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistEntry {
    /// The alias — the name the source gives the host.
    pub alias: String,
    /// The group the host sits in, if any.
    pub group: Option<String>,
    /// The resolved host name.
    pub hostname: String,
    /// The resolved port.
    pub port: u16,
    /// The resolved user.
    pub user: String,
    /// The private key the source names, if it names one.
    pub identity_file: Option<String>,
    /// What the source knows that a bookmark has no field for.
    pub note: String,
    /// Whether a bookmark already covers this host.
    pub imported: bool,
    /// Where the host came from — the source's own `file:line`.
    pub origin: String,
}

impl ChecklistEntry {
    /// Whether the entry passes the filter's text.
    ///
    /// The text is matched against the alias, the host name, the user and the
    /// group — the same facts the window's own filter matches.
    pub fn matches(&self, needle: &str) -> bool {
        let needle = needle.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        let haystacks = [
            self.alias.as_str(),
            self.hostname.as_str(),
            self.user.as_str(),
            self.group.as_deref().unwrap_or(""),
        ];
        haystacks
            .iter()
            .any(|haystack| haystack.to_lowercase().contains(&needle))
    }
}

/// One row of the checklist, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecklistRow {
    /// The header of a group, with the number of hosts under it.
    Group {
        /// The group's path.
        group: String,
        /// How many hosts the group shows.
        count: usize,
    },
    /// One host.
    Entry {
        /// The host's index in the checklist's entries.
        index: usize,
    },
}

/// The checklist's state.
#[derive(Debug, Clone, Default)]
pub struct Checklist {
    /// Every candidate of the source — the imported ones included.
    entries: Vec<ChecklistEntry>,
    /// The filter's text.
    filter: String,
    /// Which entries are checked — one flag per entry.
    checked: Vec<bool>,
}

impl Checklist {
    /// The checklist over the candidates.
    ///
    /// Nothing is checked: a person chooses the hosts, and a checklist that
    /// checked everything would make the "Import" button a reflex.
    pub fn new(entries: Vec<ChecklistEntry>) -> Self {
        let checked = vec![false; entries.len()];
        Self {
            entries,
            filter: String::new(),
            checked,
        }
    }

    /// Every candidate, in the source's order.
    pub fn entries(&self) -> &[ChecklistEntry] {
        &self.entries
    }

    /// The filter's text.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Sets the filter.
    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.to_string();
    }

    /// Checks or unchecks one entry, by its alias.
    ///
    /// An **already imported** entry cannot be checked: it is in the
    /// bookmarks already, and a checked imported row would ask for a second
    /// copy of a host that has one.
    ///
    /// `false` when there is no such entry, or when it is already imported.
    pub fn set_checked(&mut self, alias: &str, checked: bool) -> bool {
        let Some(index) = self.entries.iter().position(|entry| entry.alias == alias) else {
            return false;
        };
        if self.entries[index].imported {
            return false;
        }
        self.checked[index] = checked;
        true
    }

    /// Whether an entry is checked.
    pub fn is_checked(&self, alias: &str) -> bool {
        self.entries
            .iter()
            .position(|entry| entry.alias == alias)
            .is_some_and(|index| self.checked[index])
    }

    /// The aliases of the checked hosts, in the checklist's order.
    pub fn checked_aliases(&self) -> Vec<String> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| self.checked[*index] && !entry.imported)
            .map(|(_, entry)| entry.alias.clone())
            .collect()
    }

    /// The rows the panel shows: the group headers and the hosts under them.
    ///
    /// The hosts of **no** group come **last**: a person reads the folders
    /// first, and the same rule is in the window's own grouping.
    pub fn rows(&self) -> Vec<ChecklistRow> {
        // The groups, in the order they first appear, and the hosts under
        // each of them.
        let mut groups: Vec<String> = Vec::new();
        let mut hosts: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut ungrouped: Vec<usize> = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if !entry.matches(&self.filter) {
                continue;
            }
            match entry.group.as_deref().filter(|group| !group.is_empty()) {
                Some(group) => {
                    if !hosts.contains_key(group) {
                        groups.push(group.to_string());
                    }
                    hosts.entry(group.to_string()).or_default().push(index);
                }
                None => ungrouped.push(index),
            }
        }
        let mut rows: Vec<ChecklistRow> = Vec::new();
        for group in groups {
            let indices = hosts.get(&group).cloned().unwrap_or_default();
            rows.push(ChecklistRow::Group {
                count: indices.len(),
                group,
            });
            for index in indices {
                rows.push(ChecklistRow::Entry { index });
            }
        }
        if !ungrouped.is_empty() {
            rows.push(ChecklistRow::Group {
                count: ungrouped.len(),
                group: String::new(),
            });
            for index in ungrouped {
                rows.push(ChecklistRow::Entry { index });
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(alias: &str, group: Option<&str>) -> ChecklistEntry {
        ChecklistEntry {
            alias: alias.to_string(),
            group: group.map(str::to_string),
            hostname: "192.0.2.10".to_string(),
            port: 22,
            user: "deploy".to_string(),
            identity_file: None,
            note: String::new(),
            imported: false,
            origin: "config:3".to_string(),
        }
    }

    #[test]
    fn the_groups_come_first_and_the_hosts_of_no_group_come_last() {
        let checklist = Checklist::new(vec![
            entry("web-1", Some("PROD")),
            entry("db-1", None),
            entry("web-2", Some("PROD")),
        ]);

        let rows = checklist.rows();

        assert_eq!(
            rows,
            vec![
                ChecklistRow::Group {
                    group: "PROD".to_string(),
                    count: 2
                },
                ChecklistRow::Entry { index: 0 },
                ChecklistRow::Entry { index: 2 },
                ChecklistRow::Group {
                    group: String::new(),
                    count: 1
                },
                ChecklistRow::Entry { index: 1 },
            ]
        );
    }

    #[test]
    fn the_filter_hides_the_hosts_that_do_not_answer_it() {
        let mut checklist = Checklist::new(vec![
            entry("web-1", Some("PROD")),
            entry("db-1", Some("STAGE")),
        ]);

        checklist.set_filter("stage");

        let rows = checklist.rows();
        assert_eq!(
            rows,
            vec![
                ChecklistRow::Group {
                    group: "STAGE".to_string(),
                    count: 1
                },
                ChecklistRow::Entry { index: 1 },
            ]
        );
    }

    #[test]
    fn an_already_imported_host_is_kept_and_cannot_be_checked() {
        let mut imported = entry("web-1", Some("PROD"));
        imported.imported = true;
        let mut checklist = Checklist::new(vec![imported, entry("db-1", Some("PROD"))]);

        assert!(
            !checklist.set_checked("web-1", true),
            "an imported host cannot be checked"
        );
        assert!(checklist.set_checked("db-1", true));

        let rows = checklist.rows();
        assert_eq!(rows.len(), 3, "the imported host is still shown");
        assert_eq!(checklist.checked_aliases(), ["db-1"]);
    }

    #[test]
    fn clearing_the_filter_gives_every_host_back() {
        let mut checklist = Checklist::new(vec![
            entry("web-1", Some("PROD")),
            entry("db-1", Some("STAGE")),
        ]);

        checklist.set_filter("stage");
        assert_eq!(checklist.rows().len(), 2);

        checklist.set_filter("");
        assert_eq!(checklist.rows().len(), 4);
    }
}
