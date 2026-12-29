//! The sidebar's search, as a rule over the tree's **rows**.
//!
//! ## What is here and what is in `emuterra-session`
//!
//! The **query language** — the terms, the prefixes, the matching — is in
//! [`emuterra_session::filter`], because `emt hosts <term>` has to be the
//! same rule and the CLI may not depend on this crate.
//!
//! What is here is the half that is **about the list**: which rows are shown,
//! in which order, and what each row says about *why* it is there.
//!
//! ## One box, a flat list
//!
//! While a search is typed the tree is a **flat list of the hosts that match**:
//!
//! 1. **No folder rows.** A folder is not a host, so it is neither shown nor a
//!    match of its own; a term never matches a folder's *name* (`group:` is the
//!    way to ask for a folder).
//! 2. Every row says which folder its host is in, as a muted suffix, so two
//!    hosts of the same name can be told apart ([`SearchView::suffix`]).
//! 3. The rows are ordered by their **score** (the best first) and the rows with
//!    the same score keep the order the tree had.
//!
//! ## The facts
//!
//! A row is matched against the **host's facts** — the resolved user, group,
//! port and host name — and the tree row carries no copy of them: the facts
//! are built once, where the hosts are read, and a row is matched to them by
//! its alias. A row with no facts (a local shell) is matched by its label alone.

use crate::chrome::{RowKind, TreeRow};
use std::borrow::Cow;
use std::collections::HashMap;

/// The query language, re-exported so the window does not have to know where
/// it lives — and so the CLI and the window are provably on the same rule.
pub use emuterra_session::filter::{
    matches, matches_in, parse_query, FilterMode, HostFacts, Query, Score,
};
use emuterra_session::typed_ssh::{parse_typed_ssh, ParsedSshCommand};

/// The rows that match `needle`, as a **flat list** of hosts.
///
/// An **empty** needle is not a request to rebuild the tree: it gives back the
/// rows as they were. A needle with text gives only the hosts that match, every
/// one at depth 0 — see the module's header.
pub fn filter_rows(
    rows: &[TreeRow],
    facts: &[HostFacts],
    needle: &str,
    mode: FilterMode,
) -> Vec<TreeRow> {
    if needle.trim().is_empty() {
        return rows.to_vec();
    }
    let query = parse_query(needle);
    let mut found: Vec<(Score, &TreeRow)> = rows
        .iter()
        .filter(|row| !matches!(row.kind, RowKind::Folder { .. }))
        .filter_map(|row| matches_in(&facts_of(facts, row), &query, mode).map(|s| (s, row)))
        .collect();
    // Stable: rows with the same score keep the order the tree had.
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found
        .into_iter()
        .map(|(_, row)| {
            let mut row = row.clone();
            row.depth = 0;
            row
        })
        .collect()
}

/// What a search says about its rows, for the painter.
///
/// Built once when the text changes and handed to the painter by reference, so
/// painting a row costs a lookup and no match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchView {
    /// The plain terms of the query, lowercased: what is highlighted.
    terms: Vec<String>,
    /// The folder (its path) of every host, by alias.
    folders: HashMap<String, String>,
    /// The host name of a host a term found **only** by its address.
    addresses: HashMap<String, String>,
    /// What *Connect to …* offers, when the text is a target nobody saved.
    pub offer: Option<String>,
}

impl SearchView {
    /// The view of a search over `rows`.
    pub fn of(rows: &[TreeRow], facts: &[HostFacts], needle: &str, offer: Option<String>) -> Self {
        let query = parse_query(needle);
        let terms: Vec<String> = query.terms.iter().map(|t| t.to_lowercase()).collect();
        let mut folders = HashMap::new();
        let mut addresses = HashMap::new();
        for row in rows {
            let Some(host) = facts.iter().find(|f| f.alias == row.label) else {
                continue;
            };
            if !host.group.is_empty() {
                folders.insert(row.label.clone(), host.group.clone());
            }
            let alias = host.alias.to_lowercase();
            let name = host.hostname.to_lowercase();
            if terms
                .iter()
                .any(|t| !t.is_empty() && !alias.contains(t.as_str()) && name.contains(t.as_str()))
            {
                addresses.insert(row.label.clone(), host.hostname.clone());
            }
        }
        Self {
            terms,
            folders,
            addresses,
            offer,
        }
    }

    /// The character ranges of `text` that a term matched, merged and sorted.
    pub fn marks(&self, text: &str) -> Vec<(usize, usize)> {
        let lower: Vec<char> = text.to_lowercase().chars().collect();
        // Lowercasing may change the length (a few letters expand); then the
        // positions mean nothing and nothing is marked.
        if lower.len() != text.chars().count() {
            return Vec::new();
        }
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for term in &self.terms {
            let needle: Vec<char> = term.chars().collect();
            if needle.is_empty() || needle.len() > lower.len() {
                continue;
            }
            if let Some(at) =
                (0..=lower.len() - needle.len()).find(|&i| lower[i..i + needle.len()] == needle[..])
            {
                ranges.push((at, at + needle.len()));
            }
        }
        ranges.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (a, b) in ranges {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        merged
    }

    /// The muted text after a host's name, and the character ranges of it a
    /// term matched: the address (only when the address is what matched) and
    /// then the folder.
    pub fn suffix(&self, label: &str) -> (String, Vec<(usize, usize)>) {
        let mut text = String::new();
        let mut marks = Vec::new();
        if let Some(address) = self.addresses.get(label) {
            marks = self.marks(address);
            text.push_str(address);
        }
        if let Some(folder) = self.folders.get(label) {
            if !text.is_empty() {
                text.push_str("   ");
            }
            text.push_str(folder);
        }
        (text, marks)
    }
}

/// What *Connect to …* offers for the typed text, or `None`.
///
/// The text must be one target — `host`, `host:port`, `user@host` or
/// `user@host:port` — and no saved host may be an **exact** match for it (by
/// alias, or by host name, case-insensitively): a saved host that is the very
/// thing typed is connected to through its row.
///
/// A bare **word** (`web`) that already finds hosts is a search and not a
/// target: offering *Connect to web* above the hosts it finds would make the
/// first row of every search a row nobody wanted. A word that finds nothing, and
/// anything with `@`, `:port` or a dot in it (an address), is offered.
/// `any_match` says whether the search found hosts.
pub fn connect_offer(facts: &[HostFacts], any_match: bool, text: &str) -> Option<String> {
    let typed = text.trim();
    // A whole `ssh` command, as typed in a shell, is always a connect.
    if let Ok(command) = parse_typed_ssh(typed) {
        return Some(command_target(&command));
    }
    if !is_target(typed) {
        return None;
    }
    // Exact means the **whole** text names a saved host: its alias, or its host
    // name typed alone. `root@192.0.2.1` or `192.0.2.1:2222` is not the saved host
    // at that address: it says a user or a port the row does not carry.
    let exact = facts
        .iter()
        .any(|f| f.alias.eq_ignore_ascii_case(typed) || f.hostname.eq_ignore_ascii_case(typed));
    let looks_like_address = typed.contains(['@', ':', '.']);
    (!exact && (looks_like_address || !any_match)).then(|| typed.to_string())
}

/// `[user@]host[:port]`, the target an `ssh` command names.
fn command_target(command: &ParsedSshCommand) -> String {
    let user = command
        .user
        .as_ref()
        .map(|user| format!("{user}@"))
        .unwrap_or_default();
    let host = &command.host;
    match command.port {
        Some(port) if host.contains(':') => format!("{user}[{host}]:{port}"),
        Some(port) => format!("{user}{host}:{port}"),
        None => format!("{user}{host}"),
    }
}

/// The parts of what *Connect to …* offers: an `ssh` command's own, or those
/// of a typed `[user@]host[:port]`.
pub fn typed_target(text: &str) -> Option<ParsedSshCommand> {
    let typed = text.trim();
    if let Ok(command) = parse_typed_ssh(typed) {
        return Some(command);
    }
    if !is_target(typed) {
        return None;
    }
    let (user, rest) = match typed.split_once('@') {
        Some((user, rest)) => (Some(user.to_string()), rest),
        None => (None, typed),
    };
    let (host, port) = split_port(rest);
    Some(ParsedSshCommand {
        user,
        host: host.trim_matches(['[', ']']).to_string(),
        port,
        identity_file: None,
        jump: None,
    })
}

/// The *Connect to …* row: a session row whose label is the typed target, so
/// opening it goes through the path every host row takes.
pub fn offer_row(target: String) -> TreeRow {
    TreeRow {
        depth: 0,
        label: target,
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }
}

/// `host` and the port of `host:port`, when it has one.
fn split_port(text: &str) -> (&str, Option<u16>) {
    match text.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => match port.parse::<u16>() {
            Ok(p) if p != 0 => (host, Some(p)),
            _ => (text, None),
        },
        _ => (text, None),
    }
}

/// Whether the text is a connect target: one word of host-name characters, an
/// optional `user@` before it and an optional `:port` after it.
fn is_target(text: &str) -> bool {
    if text.is_empty() || text.contains(char::is_whitespace) {
        return false;
    }
    let (user, rest) = match text.split_once('@') {
        Some((user, rest)) => (Some(user), rest),
        None => (None, text),
    };
    if user.is_some_and(|u| u.is_empty() || u.contains(['@', ':'])) {
        return false;
    }
    let (host, port) = split_port(rest);
    if emuterra_session::filter::PREFIXES.contains(&host.to_ascii_lowercase().as_str()) {
        return false;
    }
    if rest.contains(':') && port.is_none() && !rest.starts_with('[') {
        return false;
    }
    !host.is_empty()
        && !host.contains(['@', '/', '\\'])
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']' | ':'))
}

/// The facts of a row, found by its alias.
///
/// The alias is the row's **label**, and the facts' alias is the host's — the
/// two are the same string, which is why a row needs no copy of the values and
/// no index into a table.
fn facts_of<'a>(facts: &'a [HostFacts], row: &TreeRow) -> Cow<'a, HostFacts> {
    match facts.iter().find(|f| f.alias == row.label) {
        Some(found) => Cow::Borrowed(found),
        None => Cow::Owned(HostFacts {
            alias: row.label.clone(),
            ..HostFacts::default()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(depth: u8, label: &str) -> TreeRow {
        TreeRow {
            depth,
            label: label.to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }
    }

    fn host(depth: u8, label: &str) -> TreeRow {
        TreeRow {
            depth,
            label: label.to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }
    }

    fn labels(rows: &[TreeRow]) -> Vec<String> {
        rows.iter().map(|r| r.label.clone()).collect()
    }

    #[test]
    fn an_empty_needle_gives_the_rows_back() {
        let rows = vec![folder(0, "PROD"), host(1, "web-1")];
        assert_eq!(filter_rows(&rows, &[], "", FilterMode::Fuzzy), rows);
    }

    fn fact(alias: &str, hostname: &str, group: &str) -> HostFacts {
        HostFacts {
            alias: alias.to_string(),
            hostname: hostname.to_string(),
            group: group.to_string(),
            ..HostFacts::default()
        }
    }

    fn the_hosts() -> (Vec<TreeRow>, Vec<HostFacts>) {
        (
            vec![
                folder(0, "PROD"),
                host(1, "web-1"),
                host(1, "db-1"),
                folder(0, "STAGE"),
                host(1, "st-web"),
            ],
            vec![
                fact("web-1", "192.0.2.1", "PROD"),
                fact("db-1", "192.0.2.2", "PROD"),
                fact("st-web", "198.51.100.5", "STAGE"),
            ],
        )
    }

    #[test]
    fn a_search_is_a_flat_list_of_hosts_with_no_folder_row() {
        let (rows, facts) = the_hosts();
        let out = filter_rows(&rows, &facts, "web", FilterMode::Substring);
        assert_eq!(labels(&out), vec!["web-1", "st-web"]);
        assert!(out
            .iter()
            .all(|r| r.depth == 0 && !matches!(r.kind, RowKind::Folder { .. })));
    }

    #[test]
    fn a_folder_whose_name_matches_shows_only_the_matching_hosts() {
        let (rows, facts) = the_hosts();
        assert!(filter_rows(&rows, &facts, "prod", FilterMode::Substring).is_empty());
        let out = filter_rows(&rows, &facts, "group:prod", FilterMode::Substring);
        assert_eq!(labels(&out), vec!["web-1", "db-1"]);
    }

    #[test]
    fn an_address_finds_a_host_with_another_name() {
        let (rows, facts) = the_hosts();
        let out = filter_rows(&rows, &facts, "192.0.2.1", FilterMode::Substring);
        assert_eq!(labels(&out), vec!["web-1"]);
    }

    #[test]
    fn a_name_does_not_show_the_other_hosts() {
        let (rows, facts) = the_hosts();
        let out = filter_rows(&rows, &facts, "web", FilterMode::Substring);
        assert!(!labels(&out).contains(&"db-1".to_string()));
    }

    #[test]
    fn a_row_carries_its_folder_and_the_matched_part() {
        let (rows, facts) = the_hosts();
        let view = SearchView::of(&rows, &facts, "web", None);
        assert_eq!(view.suffix("web-1"), ("PROD".to_string(), Vec::new()));
        assert_eq!(view.marks("web-1"), vec![(0, 3)]);
        assert_eq!(view.marks("st-web"), vec![(3, 6)]);
    }

    #[test]
    fn an_address_match_shows_the_address_with_the_match_marked() {
        let (rows, facts) = the_hosts();
        let view = SearchView::of(&rows, &facts, "0.2.1", None);
        assert_eq!(
            view.suffix("web-1"),
            ("192.0.2.1   PROD".to_string(), vec![(4, 9)])
        );
    }

    #[test]
    fn a_target_nobody_saved_is_offered() {
        let (_, facts) = the_hosts();
        for text in [
            "192.0.2.50",
            "root@192.0.2.50",
            "192.0.2.50:2222",
            "deploy@new.example.test:2200",
            "newhost",
        ] {
            assert_eq!(
                connect_offer(&facts, false, text).as_deref(),
                Some(text),
                "{text}"
            );
        }
    }

    #[test]
    fn a_word_that_finds_hosts_is_a_search_and_not_a_target() {
        let (_, facts) = the_hosts();
        assert_eq!(connect_offer(&facts, true, "web"), None);
        assert_eq!(connect_offer(&facts, false, "web").as_deref(), Some("web"));
        assert_eq!(
            connect_offer(&facts, true, "root@192.0.2.1").as_deref(),
            Some("root@192.0.2.1"),
            "a user the saved row does not carry makes it a different target"
        );
    }

    #[test]
    fn a_saved_host_or_a_query_is_not_offered() {
        let (_, facts) = the_hosts();
        for text in [
            "web-1",
            "192.0.2.1",
            "user:root",
            "port:22",
            "tag:prod",
            "two words",
            "",
            "a@b@c",
            "host:",
        ] {
            assert_eq!(connect_offer(&facts, false, text), None, "{text:?}");
        }
    }
}
