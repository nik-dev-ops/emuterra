//! **The order of the sessions tree** — manual, by name or by host.
//!
//! ## Where the order lives
//!
//! * **Manual** (the default): the bookmarks of a folder are listed in the
//!   order of `bookmarks.toml`, and the sub-folders of a folder in the order of
//!   their `[[folder]]` entries. A folder without an entry keeps the place it
//!   always had (the first bookmark that names it); see [`manual_order`].
//! * **Name A–Z / Z–A** and **Host**: a view over the same tree, chosen by
//!   `ui.sidebar_sort`. Nothing is written for them.
//!
//! In every mode the sub-folders of a folder are listed **above** its hosts.
//!
//! The window and the shell read the same rules: `emt bookmark mv` and
//! `emt folder mv --before/--after` write the order this module reads.

use crate::hosts::{Attribute, HostBrowser, BOOKMARKS};
use std::cmp::Ordering;

/// How the sidebar orders its rows — `ui.sidebar_sort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeSort {
    /// The person's own order (drag and drop, `mv --before/--after`).
    #[default]
    Manual,
    /// By name, A to Z (natural, case-insensitive).
    Name,
    /// By name, Z to A.
    NameDesc,
    /// Hosts by their host name, then by name; folders by name.
    Host,
}

impl TreeSort {
    /// The names `ui.sidebar_sort` accepts.
    pub const ALL: &'static [&'static str] = &["manual", "name", "name-desc", "host"];

    /// The setting's name of this order.
    pub fn as_str(self) -> &'static str {
        match self {
            TreeSort::Manual => "manual",
            TreeSort::Name => "name",
            TreeSort::NameDesc => "name-desc",
            TreeSort::Host => "host",
        }
    }

    /// The order a setting's value names.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "manual" => Some(TreeSort::Manual),
            "name" => Some(TreeSort::Name),
            "name-desc" => Some(TreeSort::NameDesc),
            "host" => Some(TreeSort::Host),
            _ => None,
        }
    }

    /// Every order, in the menu's order.
    pub fn every() -> [TreeSort; 4] {
        [
            TreeSort::Manual,
            TreeSort::Name,
            TreeSort::NameDesc,
            TreeSort::Host,
        ]
    }
}

/// `ui.sidebar_sort`, or the schema's default.
pub fn sort_from_settings(settings: &crate::Settings) -> TreeSort {
    settings
        .get("ui.sidebar_sort")
        .and_then(|v| v.as_str())
        .and_then(TreeSort::parse)
        .unwrap_or_default()
}

/// `ui.sidebar_folders_first`, or the schema's default (`true`).
pub fn folders_first_from_settings(settings: &crate::Settings) -> bool {
    settings
        .get_bool("ui.sidebar_folders_first")
        .unwrap_or(true)
}

/// Natural, case-insensitive comparison: `web-2` before `web-10`, `Alpha`
/// beside `alpha`. Equal under that rule, the plain comparison decides, so the
/// order is total and stable between runs.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    n.push(c);
                    x.next();
                }
                let mut m = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    m.push(d);
                    y.next();
                }
                let (nt, mt) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = nt.len().cmp(&mt.len()).then_with(|| nt.cmp(mt));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The manual order of sibling folders.
///
/// `natural` is the siblings in the order they first appear (the first
/// bookmark that names them, then the empty `[[folder]]` entries); `entries`
/// is the paths of the `[[folder]]` entries in the file's order. The siblings
/// that have an entry are put, in the entries' order, into the places the
/// siblings with an entry held; a sibling without an entry keeps its place.
/// So a file nobody reordered keeps the order it always had, and a reorder
/// (which writes an entry for every sibling) is the whole order.
pub fn manual_order(natural: &[String], entries: &[String]) -> Vec<String> {
    let rank = |p: &String| entries.iter().position(|e| e == p);
    let mut listed: Vec<&String> = natural.iter().filter(|p| rank(p).is_some()).collect();
    listed.sort_by_key(|p| rank(p));
    let mut listed = listed.into_iter();
    natural
        .iter()
        .map(|p| {
            if rank(p).is_some() {
                listed.next().expect("one per listed sibling").clone()
            } else {
                p.clone()
            }
        })
        .collect()
}

/// The parent path of a folder path (`B/C` → `B`); `None` for a root.
pub fn parent_of(path: &str) -> Option<&str> {
    path.rfind(crate::bookmarks::FOLDER_SEPARATOR)
        .map(|i| &path[..i])
}

/// One row of the arranged tree: a group of the browser, or one host of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutRow {
    /// The index into [`HostBrowser::groups`].
    pub group: usize,
    /// The index into that group's `hosts`, for a host row.
    pub host: Option<usize>,
}

/// The browser's rows in the order the sidebar draws them.
///
/// A folder row is followed by its sub-folders (each with everything under
/// it) and its hosts — sub-folders first when `folders_first`.
pub fn layout(browser: &HostBrowser, sort: TreeSort, folders_first: bool) -> Vec<LayoutRow> {
    let groups = &browser.groups;
    let parent = |i: usize| -> Option<usize> {
        let p = parent_of(&groups[i].path)?;
        groups.iter().position(|g| g.path == p)
    };
    let children_of = |of: Option<usize>| -> Vec<usize> {
        let natural: Vec<usize> = (0..groups.len()).filter(|&i| parent(i) == of).collect();
        let mut out = match sort {
            TreeSort::Manual => {
                let paths: Vec<String> = natural.iter().map(|&i| groups[i].path.clone()).collect();
                manual_order(&paths, &browser.folder_order)
                    .into_iter()
                    .filter_map(|p| natural.iter().copied().find(|&i| groups[i].path == p))
                    .collect()
            }
            _ => {
                let mut v = natural;
                v.sort_by(|&a, &b| natural_cmp(&groups[a].label, &groups[b].label));
                if sort == TreeSort::NameDesc {
                    v.reverse();
                }
                v
            }
        };
        // The pseudo-folder of the bookmarks in no folder stays last when the
        // tree is sorted: it is not a name the person gave.
        if sort != TreeSort::Manual {
            if let Some(k) = out.iter().position(|&i| groups[i].path == BOOKMARKS) {
                let b = out.remove(k);
                out.push(b);
            }
        }
        out
    };
    let hosts_of = |g: usize| -> Vec<usize> {
        let hosts = &groups[g].hosts;
        let mut v: Vec<usize> = (0..hosts.len()).collect();
        match sort {
            TreeSort::Manual => {}
            TreeSort::Name => v.sort_by(|&a, &b| natural_cmp(&hosts[a].alias, &hosts[b].alias)),
            TreeSort::NameDesc => v.sort_by(|&a, &b| natural_cmp(&hosts[b].alias, &hosts[a].alias)),
            TreeSort::Host => v.sort_by(|&a, &b| {
                let h = |i: usize| {
                    hosts[i]
                        .layers
                        .effective(Attribute::Hostname)
                        .unwrap_or(&hosts[i].alias)
                        .to_string()
                };
                natural_cmp(&h(a), &h(b))
                    .then_with(|| natural_cmp(&hosts[a].alias, &hosts[b].alias))
            }),
        }
        v
    };
    fn walk(
        g: usize,
        out: &mut Vec<LayoutRow>,
        folders_first: bool,
        children_of: &dyn Fn(Option<usize>) -> Vec<usize>,
        hosts_of: &dyn Fn(usize) -> Vec<usize>,
    ) {
        out.push(LayoutRow {
            group: g,
            host: None,
        });
        let hosts = |out: &mut Vec<LayoutRow>| {
            for h in hosts_of(g) {
                out.push(LayoutRow {
                    group: g,
                    host: Some(h),
                });
            }
        };
        if !folders_first {
            hosts(out);
        }
        for c in children_of(Some(g)) {
            walk(c, out, folders_first, children_of, hosts_of);
        }
        if folders_first {
            hosts(out);
        }
    }
    let mut out = Vec::new();
    for root in children_of(None) {
        walk(root, &mut out, folders_first, &children_of, &hosts_of);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosts::{HostEntry, HostGroup};

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn natural_order_is_case_insensitive_and_numeric() {
        let mut v = s(&["web-10", "Web-2", "alpha", "web-1", "Beta"]);
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, s(&["alpha", "Beta", "web-1", "Web-2", "web-10"]));
    }

    #[test]
    fn manual_order_permutes_only_the_listed_siblings() {
        let natural = s(&["A", "B", "C", "D"]);
        assert_eq!(manual_order(&natural, &[]), natural);
        assert_eq!(
            manual_order(&natural, &s(&["D", "B"])),
            s(&["A", "D", "C", "B"])
        );
        assert_eq!(
            manual_order(&natural, &s(&["C", "A", "D", "B"])),
            s(&["C", "A", "D", "B"])
        );
    }

    fn host(alias: &str, hostname: &str) -> HostEntry {
        let mut h = HostEntry {
            alias: alias.into(),
            ..HostEntry::default()
        };
        h.layers.hostname = vec![crate::hosts::Layer {
            source: crate::hosts::Source::Bookmark,
            value: hostname.to_string(),
        }];
        h
    }

    fn group(path: &str, hosts: Vec<HostEntry>) -> HostGroup {
        HostGroup {
            label: path.rsplit('/').next().unwrap().into(),
            depth: path.matches('/').count() as u8,
            path: path.into(),
            hosts,
        }
    }

    fn names(b: &HostBrowser, rows: &[LayoutRow]) -> Vec<String> {
        rows.iter()
            .map(|r| match r.host {
                None => format!("[{}]", b.groups[r.group].path),
                Some(h) => b.groups[r.group].hosts[h].alias.clone(),
            })
            .collect()
    }

    fn sample() -> HostBrowser {
        HostBrowser {
            groups: vec![
                group(
                    "prod",
                    vec![host("web-10", "192.0.2.3"), host("Web-2", "192.0.2.1")],
                ),
                group("prod/db", vec![host("db-1", "192.0.2.9")]),
                group("Alpha", vec![]),
                group(BOOKMARKS, vec![host("loose", "198.51.100.1")]),
            ],
            ..HostBrowser::default()
        }
    }

    #[test]
    fn folders_are_listed_above_hosts_by_default() {
        let b = sample();
        assert_eq!(
            names(&b, &layout(&b, TreeSort::Manual, true)),
            s(&[
                "[prod]",
                "[prod/db]",
                "db-1",
                "web-10",
                "Web-2",
                "[Alpha]",
                "[Bookmarks]",
                "loose"
            ])
        );
        assert_eq!(
            names(&b, &layout(&b, TreeSort::Manual, false)),
            s(&[
                "[prod]",
                "web-10",
                "Web-2",
                "[prod/db]",
                "db-1",
                "[Alpha]",
                "[Bookmarks]",
                "loose"
            ])
        );
    }

    #[test]
    fn manual_folder_order_follows_the_folder_entries() {
        let mut b = sample();
        b.folder_order = s(&["Alpha", "prod"]);
        assert_eq!(
            names(&b, &layout(&b, TreeSort::Manual, true))[..2],
            s(&["[Alpha]", "[prod]"])
        );
    }

    #[test]
    fn sorted_modes() {
        let b = sample();
        assert_eq!(
            names(&b, &layout(&b, TreeSort::Name, true)),
            s(&[
                "[Alpha]",
                "[prod]",
                "[prod/db]",
                "db-1",
                "Web-2",
                "web-10",
                "[Bookmarks]",
                "loose"
            ])
        );
        assert_eq!(
            names(&b, &layout(&b, TreeSort::NameDesc, true)),
            s(&[
                "[prod]",
                "[prod/db]",
                "db-1",
                "web-10",
                "Web-2",
                "[Alpha]",
                "[Bookmarks]",
                "loose"
            ])
        );
        assert_eq!(
            names(&b, &layout(&b, TreeSort::Host, true))[4..6],
            s(&["Web-2", "web-10"])
        );
    }

    #[test]
    fn sort_names_round_trip() {
        for t in TreeSort::every() {
            assert_eq!(TreeSort::parse(t.as_str()), Some(t));
            assert!(TreeSort::ALL.contains(&t.as_str()));
        }
    }
}
