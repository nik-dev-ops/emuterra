//! The **selection** of the hosts a parallel run runs on.
//!
//! ## The five ways to say which hosts
//!
//! * [`Selector::Aliases`] — the aliases, named one by one;
//! * [`Selector::OpenSessions`] — the hosts a session is already open on;
//! * [`Selector::Group`] — a **bookmark group**, which is the folder **path**;
//! * [`Selector::Template`] — a **config template**, a glob over the aliases;
//! * [`Selector::Filter`] — the **sidebar's own query**
//!   ([`emuterra_session::filter`]), so `emt run --filter …` and the
//!   sidebar's search box mean the same thing.
//!
//! ## The rules, and where each one comes from
//!
//! * **A group is the folder path, and it holds the direct members *and* the
//!   sub-folders.** A person who says *PROD* means everything under PROD, and a
//!   person who says *PROD/EU* means that folder and the folders below it. The
//!   separator is the bookmarks crate's own [`FOLDER_SEPARATOR`], so a path
//!   written here and a path written in `bookmarks.toml` are one path.
//! * **A template uses the config's own glob rule**
//!   ([`emuterra_session::glob_matches`], which is `emuterra-sshconf`'s), so a
//!   template means what the same pattern means in `~/.ssh/config`.
//! * **A filter is the sidebar's query** — the same
//!   [`emuterra_session::filter`] function the sidebar and `emt hosts
//!   --filter` use. A second copy of the ranking rule would be a second answer
//!   to "which host does this query mean".
//! * **A selection over `parallel.max_hosts` is refused, with the count.** A
//!   filter that matched every host is a mistake, not a job.
//! * **An empty selection is refused.** A run over no host is a run that
//!   succeeded at nothing, and the row that says so is better than a table
//!   with a header and no rows.
//! * **The same alias twice is one host.** A run that reached one machine
//!   twice is two runs on one host, and the ceiling would count that host
//!   twice as well — so a single host named twice was refused as *"the
//!   selection matched 2 hosts, and the maximum is 1"*. The order the aliases
//!   were named in is kept: the **first** mention decides the place.
//! * **A named alias that matches no host is refused, with the names.** An
//!   earlier version of this rule **dropped** such a name silently, and the
//!   parallel exec's whole purpose is to touch **every** host of a group —
//!   so a typo left part of the fleet **untouched** and the result looked
//!   like a **complete** run. A run that says *typo* is better than a run
//!   that says nothing about the host it never reached.
//! * **The ceiling is checked while the selection is built.** An earlier
//!   version materialised the whole selection — with a **clone** of every
//!   host's facts — and tested `parallel.max_hosts` at the end, so a filter
//!   that matched two thousand hosts spent the memory of two thousand fact
//!   sets **before** the ceiling said no. The facts that are **held** are
//!   bounded by the ceiling now, and the **count** in the refusal stays
//!   **exact**: a refusal that says "501" about a list of two thousand is a
//!   lie. [`facts_held`] is the instrument — a bound that cannot be counted
//!   is a claim.
//!
//! ## The order of the result
//!
//! [`Selector::Aliases`] keeps the order the aliases were **named** in — a
//! person who writes `db-1 web-1` means that order. Every other selector keeps
//! the order of the host list, so two runs over the same hosts produce the same
//! rows in the same order.
//!
//! ## Sans-IO
//!
//! Nothing here opens a socket, reads a clock, spawns a thread or touches a
//! file. The selection is a function of the selector and the host list, and the
//! ceiling comes from the settings the caller read — the number is never
//! written here.

use std::cell::Cell;

use emuterra_session::bookmarks::FOLDER_SEPARATOR;
use emuterra_session::filter::{matches_in, FilterMode, HostFacts, Query};
use emuterra_session::glob_matches;

/// One host a selection may choose.
///
/// ## Why the facts are the sidebar's and not a copy
///
/// The filter matches a query against the **resolved** values — the user, the
/// port, the host name, the group path — and those are exactly the
/// [`HostFacts`] the sidebar's filter and `emt hosts --filter` match
/// against. A second struct with the same five fields would be a second answer
/// to "which host does this query mean", and the two would drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The facts the query is matched against.
    pub facts: HostFacts,
    /// Whether a session of this host is **open right now**.
    ///
    /// A separate fact and not one of the five, because it is not a value the
    /// configuration carries: it is the state of this program at this moment.
    pub open: bool,
}

impl Candidate {
    /// A candidate that is not open.
    pub fn closed(facts: HostFacts) -> Self {
        Self { facts, open: false }
    }

    /// A candidate with an open session.
    pub fn open_session(facts: HostFacts) -> Self {
        Self { facts, open: true }
    }
}

/// The hosts a selection runs over, and the ceiling on how many it may choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosts {
    /// Every host the program knows.
    pub candidates: Vec<Candidate>,
    /// The ceiling — `parallel.max_hosts`.
    ///
    /// A **number the caller read** and not a constant written here: the value
    /// lives in `settings.toml` and in one place there, and a copy of it in
    /// this crate would be right on the day it was written and wrong the day
    /// somebody changed the setting.
    pub max_hosts: usize,
}

impl Hosts {
    /// The host list and the ceiling.
    pub fn new(candidates: Vec<Candidate>, max_hosts: usize) -> Self {
        Self {
            candidates,
            max_hosts,
        }
    }
}

/// How the hosts are chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    /// The aliases, named one by one.
    ///
    /// The same alias named twice is **one** host (the first mention decides
    /// the place), and an alias that names **no** host is **refused** with
    /// [`SelectError::Unknown`] — a run that silently leaves part of the
    /// fleet untouched is worse than a run that says which name it did not
    /// find.
    Aliases(Vec<String>),
    /// The hosts a session is already open on.
    OpenSessions,
    /// A bookmark group — the folder **path**, holding the direct members and
    /// the sub-folders both.
    Group(String),
    /// A config template — a glob over the aliases, in the config's own rule.
    Template(String),
    /// The sidebar's own query.
    Filter(Query),
}

/// A host the selection chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The facts of the chosen host — the values the tokens are substituted
    /// from.
    pub facts: HostFacts,
}

impl Target {
    /// The alias — the name the person knows the host by.
    pub fn alias(&self) -> &str {
        &self.facts.alias
    }
}

/// Why a selection was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectError {
    /// The selection matched **no** host.
    Empty,
    /// A named alias matched **no** host.
    ///
    /// The names are carried, because "the selection was refused" without the
    /// names is a refusal the person cannot act on: the whole point is to say
    /// **which** name was not a host.
    ///
    /// An earlier version of the rule **dropped** such a name silently. The
    /// parallel exec's whole purpose is to touch **every** host of a group,
    /// so a typo left part of the fleet untouched — and the result looked
    /// like a **complete** run.
    Unknown {
        /// The names that matched no host, in the order they were named.
        names: Vec<String>,
    },
    /// The selection is larger than `parallel.max_hosts`.
    ///
    /// The count is carried, because "too many" without the number is a
    /// refusal the person cannot act on.
    TooMany {
        /// How many hosts were selected.
        count: usize,
        /// The ceiling that was crossed.
        max: usize,
    },
}

impl std::fmt::Display for SelectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SelectError::Empty => write!(f, "the selection matched no host"),
            SelectError::Unknown { names } => write!(
                f,
                "the selection names {} that match no host: {}",
                names.len(),
                names.join(", ")
            ),
            SelectError::TooMany { count, max } => write!(
                f,
                "the selection matched {count} hosts, and the maximum is {max}"
            ),
        }
    }
}

impl std::error::Error for SelectError {}

/// Choose the hosts a run runs on.
///
/// The filter's **default** mode — the schema's own (`substring`) — is used
/// for [`Selector::Filter`]. A caller that wants the person's own mode reads
/// it out of the settings and calls [`select_with_mode`].
pub fn select(selector: &Selector, hosts: &Hosts) -> Result<Vec<Target>, SelectError> {
    select_with_mode(selector, hosts, FilterMode::default())
}

/// Choose the hosts, with the filter's mode named.
///
/// The mode is an **argument** and not a read of the settings, because the
/// settings are the caller's business and a function that reads them behind
/// the caller's back is a function nobody can test.
pub fn select_with_mode(
    selector: &Selector,
    hosts: &Hosts,
    mode: FilterMode,
) -> Result<Vec<Target>, SelectError> {
    match selector {
        Selector::Aliases(aliases) => select_aliases(aliases, hosts),
        Selector::OpenSessions => select_matching(hosts, |c| c.open),
        Selector::Group(path) => {
            let wanted = normalise_path(path);
            select_matching(hosts, |c| group_holds(&wanted, &c.facts.group))
        }
        Selector::Template(glob) => select_matching(hosts, |c| glob_matches(glob, &c.facts.alias)),
        Selector::Filter(query) => {
            select_matching(hosts, |c| matches_in(&c.facts, query, mode).is_some())
        }
    }
}

/// The hosts that **match**, with the ceiling checked while they are built.
///
/// The ceiling is not tested at the end: the facts that are **held** are
/// bounded by it, so a list of a million hosts costs the **bound** and not
/// the list. The **count** is exact — every match is counted, so the refusal
/// says how many hosts really matched and not how many the ceiling allowed.
fn select_matching(
    hosts: &Hosts,
    matches: impl Fn(&Candidate) -> bool,
) -> Result<Vec<Target>, SelectError> {
    let mut chosen: Vec<Target> = Vec::new();
    let mut count = 0usize;
    for candidate in &hosts.candidates {
        if !matches(candidate) {
            continue;
        }
        count += 1;
        if chosen.len() < hosts.max_hosts {
            chosen.push(target_of(candidate));
        }
    }
    if count == 0 {
        return Err(SelectError::Empty);
    }
    if count > hosts.max_hosts {
        return Err(SelectError::TooMany {
            count,
            max: hosts.max_hosts,
        });
    }
    Ok(chosen)
}

/// The hosts the **named** aliases point at.
///
/// Three rules are here and not in [`select_matching`]: the same alias named
/// twice is **one** host, a name that matches **no** host is **refused** with
/// the names, and the order the aliases were named in is kept.
fn select_aliases(aliases: &[String], hosts: &Hosts) -> Result<Vec<Target>, SelectError> {
    let mut seen: Vec<&str> = Vec::new();
    let mut chosen: Vec<Target> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut count = 0usize;
    for alias in aliases {
        if seen.contains(&alias.as_str()) {
            continue;
        }
        seen.push(alias.as_str());
        match hosts.candidates.iter().find(|c| &c.facts.alias == alias) {
            Some(candidate) => {
                count += 1;
                if chosen.len() < hosts.max_hosts {
                    chosen.push(target_of(candidate));
                }
            }
            None => unknown.push(alias.clone()),
        }
    }
    // The names that are no host are refused **first**: a typo is the fact
    // the person has to act on, and a run that says *typo* is better than a
    // run that says nothing about the host it never reached.
    if !unknown.is_empty() {
        return Err(SelectError::Unknown { names: unknown });
    }
    if count == 0 {
        return Err(SelectError::Empty);
    }
    if count > hosts.max_hosts {
        return Err(SelectError::TooMany {
            count,
            max: hosts.max_hosts,
        });
    }
    Ok(chosen)
}

/// A target that holds the candidate's facts — and counts them.
///
/// The count is the **instrument** of the ceiling: a bound that cannot be
/// counted is a claim.
fn target_of(candidate: &Candidate) -> Target {
    FACTS_HELD.with(|held| held.set(held.get() + 1));
    Target {
        facts: candidate.facts.clone(),
    }
}

thread_local! {
    /// How many `HostFacts` this thread has **held** in a `Target`.
    ///
    /// A **thread-local**, because the tests of one binary run in parallel
    /// threads and a global counter would make the count a fact about the
    /// machine and not about the call.
    static FACTS_HELD: Cell<usize> = const { Cell::new(0) };
}

/// How many `HostFacts` this thread has **held** in a [`Target`].
///
/// The **instrument** of the ceiling: a selection over the ceiling is
/// refused, and this says how many facts were held before the refusal.
pub fn facts_held() -> usize {
    FACTS_HELD.with(|held| held.get())
}

/// Put the counter back to zero.
pub fn reset_facts_held() {
    FACTS_HELD.with(|held| held.set(0));
}

/// Whether a group path holds a host's group.
///
/// The group holds the host when the paths are the same **or** when the host's
/// group is **below** it — `PROD` holds `PROD/EU` and `PROD/EU/db`, and it does
/// not hold `PRODUCTION`, which is a different folder that merely starts with
/// the same letters.
fn group_holds(group: &str, host_group: &str) -> bool {
    if group.is_empty() {
        // The root holds every host that is in no folder at all — and nothing
        // else, because a path under the root would have a name in front of
        // the separator.
        return host_group.is_empty();
    }
    host_group == group
        || host_group
            .strip_prefix(group)
            .is_some_and(|rest| rest.starts_with(FOLDER_SEPARATOR))
}

/// A folder path without its outer separators.
///
/// `"PROD/EU"`, `"/PROD/EU"` and `"PROD/EU/"` are one folder, and the rule is
/// the bookmarks crate's own — the one that normalises a folder path when it
/// is read from the file.
fn normalise_path(path: &str) -> String {
    path.trim()
        .split(FOLDER_SEPARATOR)
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join(&FOLDER_SEPARATOR.to_string())
}
