//! The query language behind the sidebar's filter.
//!
//! ## Why this is in `emuterra-session` and not in the window
//!
//! Because the CLI may not depend on the window. A filter that lived in `emuterra-ui` would have to
//! be **copied** into `emuterra-cli`, and two copies of a ranking rule are two answers to the
//! question "which host does this query mean". This crate is the one the window and the command line already depend
//! on, and it holds the schema the mode is read from.
//!
//! ## The query
//!
//! A query is a list of **terms** and up to four **field filters**:
//!
//! ```text
//! web-1                -> one term: a substring of the alias or of the host name
//! 192.0.2.1            -> one term: finds the host whose address it is
//! user:root group:PROD port:2222 host:192.0.2
//!                     -> four field filters and no term
//! wb1 user:root        -> one term and one field filter
//! ```
//!
//! A term is matched against the **alias** *or* the resolved **host name** (the IP or DNS name the
//! host connects to), so a host can be found by what it is called and by where it is. The values a
//! field filter reads are the *resolved* ones (the same ones `emt show` prints), so a query
//! says what it means.
//!
//! ## The prefixes, and the two rules about them
//!
//! * `user:`, `group:`, `port:` and `host:` are the four field filters.
//! * A prefix **with no value** (`user:`) is **a term**, not a filter: there is
//!   nothing to filter by, and a filter that filters by nothing would answer
//!   every query the same way.
//! * An **unknown** prefix (`foo:bar`) is **a term** as well: the aliases may
//!   hold a colon, and a query that refused to be typed would be a query a
//!   person cannot write.
//!
//! ## The scoring
//!
//! In `fuzzy` mode a term is a **subsequence** of the alias,
//! case-insensitively, and the score says how good a match it is. (A term that
//! is not a subsequence of the alias still matches when it is a substring of
//! the host name, with no points.)
//!
//! * a matched character is worth [`MATCH`];
//! * a matched character at the **start of a word** is worth [`BOUNDARY`]
//!   more — `wb1` is `web-1` because the `1` starts a word;
//! * a matched character right **after** the previous one is worth
//!   [`CONSECUTIVE`] more;
//! * a term matched as **one unbroken run** is worth [`ONE_RUN`] more;
//! * every character the match **skips** costs [`GAP`].
//!
//! The last one is what makes the ranking say something: `web-1` and
//! `wombat-1` both match `wb1` with two word starts, and the gaps are what
//! tell them apart.
//!
//! ## `substring` mode
//!
//! `ui.sidebar_filter_mode = substring` is the **default**: a term is a case-insensitive substring
//! of the alias or of the host name, and the rows keep the order they had. The field filters are
//! still field filters — a prefix is a prefix in both modes.
//!
//! ## The points are **constants** and not settings
//!
//! The weights below are the **inside** of the rule: they are not a preference but the definition
//! of "a better match", and a setting for each of them would be a setting nobody would ever move
//! and a rule that could be made to answer anything.

use crate::Settings;

/// The four field filters, as the names they are written with.
///
/// A `const` and not a function, for the reason
/// [`crate::hosts::SidebarSource::ALL`] is one: the schema's `allowed` list is a
/// `&'static [&'static str]` inside a `const`.
pub const PREFIXES: &[&str] = &["user", "group", "port", "host", "tag"];

/// A matched character's own points.
const MATCH: i64 = 1;

/// A matched character at the start of a word.
const BOUNDARY: i64 = 8;

/// A matched character right after the previous one.
const CONSECUTIVE: i64 = 4;

/// A term matched as one unbroken run.
const ONE_RUN: i64 = 12;

/// What one skipped character costs.
const GAP: i64 = 1;

/// The most one gap can cost.
///
/// A cap and not a rule without one: a needle of ten characters against an
/// alias of two hundred would otherwise cost a hundred points and every match
/// would look the same.
const GAP_MAX: i64 = 8;

/// How the sidebar's filter matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    /// The subsequence rule of this module.
    Fuzzy,
    /// A case-insensitive substring of the alias or of the host name.
    Substring,
}

impl FilterMode {
    /// The two names `ui.sidebar_filter_mode` accepts.
    pub const ALL: &'static [&'static str] = &["fuzzy", "substring"];

    /// The name this mode is written as in `settings.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            FilterMode::Fuzzy => "fuzzy",
            FilterMode::Substring => "substring",
        }
    }

    /// The name → the mode. `None` for a name the setting does not accept.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "fuzzy" => Some(FilterMode::Fuzzy),
            "substring" => Some(FilterMode::Substring),
            _ => None,
        }
    }
}

impl Default for FilterMode {
    /// The **schema's** default and not a name written here.
    ///
    /// A schema default that is not a mode this build knows is a programming
    /// error, and the schema's own helpers panic on the same kind of mistake.
    fn default() -> Self {
        match FilterMode::parse(crate::defaults::default_str("ui.sidebar_filter_mode")) {
            Some(mode) => mode,
            None => panic!(
                "the schema's default for `ui.sidebar_filter_mode` is not a mode this \
                 build knows: check defaults.rs"
            ),
        }
    }
}

/// The mode out of the settings.
///
/// The schema's own default when the file names something the setting does not
/// accept — a value `Settings::load` has already refused, so this is the belt
/// to that braces. The same shape as [`crate::hosts::source_from_settings`].
pub fn mode_from_settings(settings: &Settings) -> FilterMode {
    settings
        .get("ui.sidebar_filter_mode")
        .and_then(|v| v.as_str())
        .and_then(FilterMode::parse)
        .unwrap_or_default()
}

/// A parsed query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// The words that are matched against the alias and the host name.
    pub terms: Vec<String>,
    /// `user:` — the resolved user.
    pub user: Option<String>,
    /// `group:` — the host's group path.
    pub group: Option<String>,
    /// `port:` — the resolved port.
    pub port: Option<String>,
    /// `host:` — the resolved host name.
    pub host: Option<String>,
    /// Every `tag:` filter; all must be present on the host.
    pub tags: Vec<String>,
}

impl Query {
    /// Whether the query asks for anything at all.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.user.is_none()
            && self.group.is_none()
            && self.port.is_none()
            && self.host.is_none()
            && self.tags.is_empty()
    }
}

/// The values a query is matched against.
///
/// ## Why these are **copies** and not a reference
///
/// The window's tree rows carry an **index** into the host list, so a row does
/// not copy a user, a port and a group — a tree of a thousand hosts would
/// carry a thousand copies of the same string. The facts are built **once**,
/// where the hosts are read, and the rows point at them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostFacts {
    /// The alias — what the tree row says.
    pub alias: String,
    /// The resolved user.
    pub user: String,
    /// The host's group path (`PROD/EU`), as the folders name it.
    pub group: String,
    /// The resolved port.
    pub port: String,
    /// The resolved host name.
    pub hostname: String,
    /// Normalized bookmark tags.
    pub tags: Vec<String>,
}

/// How well a host matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score {
    /// The points. **Higher is better.**
    pub total: i64,
}

/// Parse a query.
///
/// The rules are in the module's header: the four prefixes are field filters,
/// a prefix without a value and an unknown prefix are terms.
///
/// The **last** field filter of one kind wins, the way a file's last line
/// wins: a query that said `user:root user:deploy` is a query with two
/// answers, and the second one is the answer.
pub fn parse_query(text: &str) -> Query {
    let mut query = Query::default();
    for token in text.split_whitespace() {
        if let Some((prefix, value)) = token.split_once(':') {
            let prefix = prefix.to_ascii_lowercase();
            if PREFIXES.contains(&prefix.as_str()) && !value.is_empty() {
                let value = value.to_string();
                match prefix.as_str() {
                    "user" => query.user = Some(value),
                    "group" => query.group = Some(value),
                    "port" => query.port = Some(value),
                    "host" => query.host = Some(value),
                    _ => query.tags.push(value),
                }
                continue;
            }
        }
        query.terms.push(token.to_string());
    }
    query
}

/// Whether a host matches a query, and how well.
///
/// `None` for a host that does not match. The **fuzzy** rule is the default;
/// [`matches_in`] takes the mode.
pub fn matches(facts: &HostFacts, query: &Query) -> Option<Score> {
    matches_in(facts, query, FilterMode::Fuzzy)
}

/// Whether a host matches a query, in one of the two modes.
///
/// The field filters are the same in both modes: a prefix is a prefix. Only the
/// **terms** differ — a subsequence in `fuzzy`, a substring in `substring`.
pub fn matches_in(facts: &HostFacts, query: &Query, mode: FilterMode) -> Option<Score> {
    let mut total = 0i64;

    if let Some(value) = &query.user {
        if !contains_ignore_case(&facts.user, value) {
            return None;
        }
    }
    if let Some(value) = &query.group {
        if !contains_ignore_case(&facts.group, value) {
            return None;
        }
    }
    if let Some(value) = &query.port {
        if !port_matches(&facts.port, value) {
            return None;
        }
    }
    if let Some(value) = &query.host {
        if !contains_ignore_case(&facts.hostname, value) {
            return None;
        }
    }
    if query.tags.iter().any(|tag| {
        !facts
            .tags
            .iter()
            .any(|host_tag| contains_ignore_case(host_tag, tag))
    }) {
        return None;
    }

    for term in &query.terms {
        // The host name is matched as a substring in both modes: an address is
        // not a word a subsequence means anything for.
        let by_address = contains_ignore_case(&facts.hostname, term);
        match mode {
            FilterMode::Fuzzy => match score_term(term, &facts.alias) {
                Some(score) => total += score,
                None if by_address => {}
                None => return None,
            },
            FilterMode::Substring => {
                // The score is **zero** on purpose: every substring match is
                // equally good, so the rows keep the order they had.
                if !contains_ignore_case(&facts.alias, term) && !by_address {
                    return None;
                }
            }
        }
    }

    Some(Score { total })
}

/// A case-insensitive substring test.
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Whether a port matches.
///
/// **Equal**, and not a substring: `port:22` must not match `2222`, and a
/// port is a number. Two ports written the same way are the same port.
fn port_matches(port: &str, wanted: &str) -> bool {
    match (port.trim().parse::<u16>(), wanted.trim().parse::<u16>()) {
        (Ok(a), Ok(b)) => a == b,
        _ => port.trim().eq_ignore_ascii_case(wanted.trim()),
    }
}

/// Whether the character at `index` starts a word.
///
/// The start of the alias, or a character after one that is not a letter or a
/// digit — `-`, `_`, `.` and a space are the separators in an alias.
fn word_start(alias: &[char], index: usize) -> bool {
    index == 0 || !alias[index - 1].is_alphanumeric()
}

/// The score of one term against one alias.
///
/// `None` when the term is **not** a subsequence of the alias.
///
/// ## The two tables
///
/// `best` is the best score over **every** alignment, with the gaps charged;
/// `cont` is the best score over the alignments that are **one unbroken run**.
/// The second one is kept apart because the run's bonus is a property of the
/// whole match and not of any one step of it.
///
/// A run that reaches `i` at `j` has the same points as any other alignment
/// that ends there — the points are the characters' own — and it paid no gap
/// at all, so it is never worse. That is why the run's table can be filled
/// from `j - 1` alone.
fn score_term(term: &str, alias: &str) -> Option<i64> {
    let needle: Vec<char> = term.to_lowercase().chars().collect();
    let haystack: Vec<char> = alias.to_lowercase().chars().collect();
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }

    /// "No alignment here" — far below any real score, so it never wins.
    const NEG: i64 = i64::MIN / 4;

    let m = haystack.len();
    let mut best = vec![NEG; m + 1];
    let mut cont = vec![NEG; m + 1];

    // The first character of the term, matched anywhere it occurs.
    for (j, slot) in best.iter_mut().enumerate().take(m) {
        if haystack[j] != needle[0] {
            continue;
        }
        let boundary = if word_start(&haystack, j) {
            BOUNDARY
        } else {
            0
        };
        *slot = MATCH + boundary;
    }
    cont.copy_from_slice(&best);

    for wanted in needle.iter().skip(1) {
        let mut next_best = vec![NEG; m + 1];
        let mut next_cont = vec![NEG; m + 1];
        for (j, slot) in next_best.iter_mut().enumerate().take(m) {
            if haystack[j] != *wanted {
                continue;
            }
            let boundary = if word_start(&haystack, j) {
                BOUNDARY
            } else {
                0
            };
            let mut best_here = NEG;
            for (p, &previous) in best.iter().enumerate().take(j) {
                if previous == NEG {
                    continue;
                }
                let gap = (j - p - 1) as i64;
                let penalty = GAP * gap.min(GAP_MAX);
                let consecutive = if p + 1 == j { CONSECUTIVE } else { 0 };
                let value = previous + MATCH + boundary + consecutive - penalty;
                if value > best_here {
                    best_here = value;
                }
            }
            *slot = best_here;
            // A run continues only from the character right before it.
            if j >= 1 && cont[j - 1] != NEG {
                next_cont[j] = cont[j - 1] + MATCH + boundary + CONSECUTIVE;
            }
        }
        best = next_best;
        cont = next_cont;
    }

    let mut score = NEG;
    for j in 0..m {
        if best[j] != NEG && best[j] > score {
            score = best[j];
        }
        if cont[j] != NEG && cont[j] + ONE_RUN > score {
            score = cont[j] + ONE_RUN;
        }
    }
    if score == NEG {
        None
    } else {
        Some(score)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(alias: &str) -> HostFacts {
        HostFacts {
            alias: alias.to_string(),
            ..HostFacts::default()
        }
    }

    #[test]
    fn the_four_prefixes_are_field_filters() {
        let query = parse_query("user:root group:PROD port:2222 host:192.0.2");
        assert_eq!(query.user.as_deref(), Some("root"));
        assert_eq!(query.group.as_deref(), Some("PROD"));
        assert_eq!(query.port.as_deref(), Some("2222"));
        assert_eq!(query.host.as_deref(), Some("192.0.2"));
        assert!(query.terms.is_empty());
    }

    #[test]
    fn tag_filters_are_anded() {
        let query = parse_query("tag:prod tag:db");
        assert_eq!(query.tags, ["prod", "db"]);
        let facts = HostFacts {
            alias: "db-1".to_string(),
            tags: vec!["prod".to_string(), "db".to_string()],
            ..HostFacts::default()
        };
        assert!(matches(&facts, &query).is_some());
        let only_prod = HostFacts {
            tags: vec!["prod".to_string()],
            ..facts.clone()
        };
        assert!(matches(&only_prod, &query).is_none());
    }

    #[test]
    fn a_prefix_with_no_value_is_a_term() {
        let query = parse_query("user:");
        assert!(query.user.is_none());
        assert_eq!(query.terms, vec!["user:".to_string()]);
    }

    #[test]
    fn an_unknown_prefix_is_a_term() {
        let query = parse_query("foo:bar");
        assert!(query.user.is_none() && query.group.is_none());
        assert_eq!(query.terms, vec!["foo:bar".to_string()]);
    }

    #[test]
    fn a_term_is_a_subsequence() {
        assert!(matches(&facts("web-1"), &parse_query("wb1")).is_some());
        assert!(matches(&facts("web-1"), &parse_query("wb2")).is_none());
    }

    #[test]
    fn a_tighter_match_scores_higher() {
        let strong = score_term("wb1", "web-1").unwrap();
        let weak = score_term("wb1", "wombat-1").unwrap();
        assert!(
            strong > weak,
            "the gaps are what tell them apart: {strong} against {weak}"
        );
    }

    #[test]
    fn a_port_is_equal_and_not_a_substring() {
        let host = HostFacts {
            alias: "web-1".into(),
            port: "2222".into(),
            ..HostFacts::default()
        };
        assert!(matches(&host, &parse_query("port:2222")).is_some());
        assert!(matches(&host, &parse_query("port:222")).is_none());
    }

    #[test]
    fn the_substring_mode_is_the_old_rule() {
        let host = facts("web-1");
        assert!(matches_in(&host, &parse_query("eb-"), FilterMode::Substring).is_some());
        assert!(matches_in(&host, &parse_query("wb1"), FilterMode::Substring).is_none());
        assert!(matches_in(&host, &parse_query("wb1"), FilterMode::Fuzzy).is_some());
    }

    fn host_at(alias: &str, hostname: &str) -> HostFacts {
        HostFacts {
            alias: alias.to_string(),
            hostname: hostname.to_string(),
            group: "PROD".to_string(),
            ..HostFacts::default()
        }
    }

    #[test]
    fn an_address_finds_a_host_whose_alias_is_something_else() {
        let web = host_at("web-1", "192.0.2.1");
        for mode in [FilterMode::Substring, FilterMode::Fuzzy] {
            assert!(matches_in(&web, &parse_query("192.0.2.1"), mode).is_some());
            assert!(matches_in(&web, &parse_query("0.2."), mode).is_some());
            assert!(matches_in(&web, &parse_query("192.0.2.9"), mode).is_none());
        }
    }

    #[test]
    fn a_name_does_not_show_the_other_hosts() {
        let db = host_at("db-1", "192.0.2.2");
        assert!(matches_in(&db, &parse_query("web"), FilterMode::Substring).is_none());
        assert!(matches_in(&db, &parse_query("web"), FilterMode::Fuzzy).is_none());
    }

    #[test]
    fn a_folder_name_is_not_a_term_match_unless_group_is_used() {
        let web = host_at("web-1", "192.0.2.1");
        assert!(matches_in(&web, &parse_query("PROD"), FilterMode::Substring).is_none());
        assert!(matches_in(&web, &parse_query("group:PROD"), FilterMode::Substring).is_some());
    }

    #[test]
    fn a_fuzzy_alias_match_still_works_with_an_address_present() {
        let web = host_at("web-1", "192.0.2.1");
        assert!(matches_in(&web, &parse_query("wb1"), FilterMode::Fuzzy).is_some());
        assert!(matches_in(&web, &parse_query("wb1"), FilterMode::Substring).is_none());
    }

    #[test]
    fn the_schema_and_the_mode_agree_on_their_names() {
        let spec =
            crate::defaults::spec_for("ui.sidebar_filter_mode").expect("the schema has the key");
        assert_eq!(
            spec.allowed,
            Some(FilterMode::ALL),
            "the schema's list of names is the mode's list"
        );
        assert_eq!(
            FilterMode::default().as_str(),
            crate::defaults::default_str("ui.sidebar_filter_mode"),
            "the default mode is the schema's default, and not a name written here"
        );
        assert_eq!(
            FilterMode::default(),
            FilterMode::Substring,
            "and the schema's default is the substring rule"
        );
    }
}
