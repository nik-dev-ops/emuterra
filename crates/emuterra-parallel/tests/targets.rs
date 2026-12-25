//! The **selection** of the hosts a parallel run runs on, and the **token
//! substitution** of its command.
//!
//! ## What is proved here
//!
//! One test each:
//!
//! * `a_group_selects_the_hosts_of_the_group` — a group is the folder **path**
//!   and holds the direct members **and** the sub-folders;
//! * `a_template_selects_the_hosts_that_match_it` — a template is a glob in the
//!   **config's own rule**;
//! * `a_filter_is_the_sidebars_query` — a filter is `emuterra_session::filter`'s
//!   query, the one the sidebar uses;
//! * `a_selection_over_the_maximum_is_refused_with_the_count` — the ceiling is
//!   `parallel.max_hosts` and the refusal carries the count;
//! * `the_tokens_are_the_resolved_values` — `%h`, `%u`, `%p`, `%n`, `%d` are
//!   the resolved values;
//! * `an_unknown_token_stays_in_the_command` — a token this build does not
//!   know is left exactly as it was;
//! * `a_double_percent_is_a_percent` — `%%` is a percent;
//! * `the_crate_depends_on_the_session_crate_only` — the crate's manifest rule.
//!
//! ## No file of the person is read
//!
//! Every fixture here is **written by the test**. Nothing opens a config, a
//! settings file or a key ring — the crate is sans-IO and its tests are too.

use std::path::{Path, PathBuf};

use emuterra_parallel::targets::{Candidate, Hosts, SelectError, Selector};
use emuterra_parallel::tokens::{substitute, MissingToken};
use emuterra_parallel::{
    facts_held, reset_facts_held, select, select_with_mode, FilterMode, HostFacts, ParallelSettings,
};
use emuterra_session::defaults::spec_for;
use emuterra_session::filter::parse_query;

/// The facts of one host.
fn facts(alias: &str, user: &str, group: &str, port: &str, hostname: &str) -> HostFacts {
    HostFacts {
        alias: alias.to_string(),
        user: user.to_string(),
        group: group.to_string(),
        port: port.to_string(),
        hostname: hostname.to_string(),
        tags: Vec::new(),
    }
}

/// The host list of the tests below: three hosts in two folders.
fn hosts() -> Hosts {
    Hosts::new(
        vec![
            Candidate::closed(facts("web-1", "root", "PROD", "22", "192.0.2.10")),
            Candidate::closed(facts("web-2", "root", "PROD/EU", "22", "192.0.2.11")),
            Candidate::open_session(facts("db-1", "admin", "PROD/EU", "2222", "192.0.2.12")),
        ],
        500,
    )
}

/// The aliases a selection chose, or the **refusal** it answered with.
///
/// A selection that matches nothing is refused, so a helper that unwrapped the
/// answer would panic on the very case the tests below want to see.
fn aliases(selector: &Selector) -> Result<Vec<String>, SelectError> {
    select(selector, &hosts())
        .map(|targets| targets.into_iter().map(|t| t.alias().to_string()).collect())
}

/// The aliases a selection chose — for the selections that are not refused.
fn chosen(selector: &Selector) -> Vec<String> {
    aliases(selector).expect("the selection is not refused")
}

/// A group is the folder **path**, and it holds the direct members and the
/// sub-folders both.
///
/// `PROD` holds `PROD` and `PROD/EU` — and it does **not** hold `PRODUCTION`,
/// which is a different folder that starts with the same letters.
#[test]
fn a_group_selects_the_hosts_of_the_group() {
    assert_eq!(
        chosen(&Selector::Group("PROD".to_string())),
        vec!["web-1".to_string(), "web-2".to_string(), "db-1".to_string()],
        "a group holds its direct members and its sub-folders"
    );
    assert_eq!(
        chosen(&Selector::Group("PROD/EU".to_string())),
        vec!["web-2".to_string(), "db-1".to_string()],
        "a sub-folder holds only what is under it"
    );
    assert_eq!(
        aliases(&Selector::Group("PRODUCTION".to_string())),
        Err(SelectError::Empty),
        "a folder that merely starts with the same letters is a different folder, \
         and it holds nothing"
    );
    // The path may be written with its outer separators — one folder, three
    // spellings, and the rule is the bookmarks crate's own.
    for spelling in ["PROD/EU", "/PROD/EU", "PROD/EU/"] {
        let got = chosen(&Selector::Group(spelling.to_string()));
        assert_eq!(
            got,
            vec!["web-2".to_string(), "db-1".to_string()],
            "`{spelling}` is the same folder as `PROD/EU`"
        );
    }
}

/// A template is a glob in the **config's own rule**.
///
/// The rule is `emuterra-sshconf`'s, re-exported by `emuterra-session`: the
/// same pattern means the same hosts here as it means in `~/.ssh/config`.
#[test]
fn a_template_selects_the_hosts_that_match_it() {
    assert_eq!(
        chosen(&Selector::Template("web-*".to_string())),
        vec!["web-1".to_string(), "web-2".to_string()],
        "a glob selects the aliases it matches"
    );
    assert_eq!(
        chosen(&Selector::Template("db-1".to_string())),
        vec!["db-1".to_string()],
        "a template without a wildcard is the alias itself"
    );
    // And the rule is the config's: a `*` does **not** cross a separator, and
    // the pattern is matched against the **alias**.
    assert_eq!(
        chosen(&Selector::Template("*".to_string())),
        vec!["web-1".to_string(), "web-2".to_string(), "db-1".to_string()],
        "a star matches the alias, which has no separator in it"
    );
    assert_eq!(
        aliases(&Selector::Template("192.0.2.*".to_string())),
        Err(SelectError::Empty),
        "the pattern is matched against the alias, not against the host name"
    );
}

/// A filter is the **sidebar's own query**.
///
/// The claim is made by **computing the expectation with the same function**,
/// over the same fixtures — so a filter here that meant something else from
/// the sidebar's would be caught.
#[test]
fn a_filter_is_the_sidebars_query() {
    let list = hosts();
    let query = parse_query("web-1");
    let expected: Vec<String> = list
        .candidates
        .iter()
        .filter(|c| {
            emuterra_session::filter::matches_in(&c.facts, &query, FilterMode::default()).is_some()
        })
        .map(|c| c.facts.alias.clone())
        .collect();
    assert_eq!(
        expected,
        vec!["web-1".to_string()],
        "the fixture must match the sidebar's rule, or the comparison is vacuous"
    );
    let got = select(&Selector::Filter(query), &list)
        .expect("the selection is not refused")
        .into_iter()
        .map(|t| t.alias().to_string())
        .collect::<Vec<_>>();
    assert_eq!(got, expected, "the filter is the sidebar's query");
}

/// The **field** filters work here too — they are the same query.
#[test]
fn the_field_filters_of_the_query_work_in_a_selection() {
    let list = hosts();
    let got = select(&Selector::Filter(parse_query("group:PROD/EU")), &list)
        .expect("the selection is not refused")
        .into_iter()
        .map(|t| t.alias().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        got,
        vec!["web-2".to_string(), "db-1".to_string()],
        "the query's own prefixes are matched against the resolved values"
    );
}

/// A selection over `parallel.max_hosts` is **refused with the count**.
#[test]
fn a_selection_over_the_maximum_is_refused_with_the_count() {
    let mut list = hosts();
    list.max_hosts = 2;
    let refused = select(&Selector::Group("PROD".to_string()), &list)
        .expect_err("three hosts over a ceiling of two is refused");
    assert_eq!(
        refused,
        SelectError::TooMany { count: 3, max: 2 },
        "the refusal carries the count and the ceiling"
    );
    // And a selection **at** the ceiling is not refused.
    list.max_hosts = 3;
    assert!(
        select(&Selector::Group("PROD".to_string()), &list).is_ok(),
        "a selection of exactly the ceiling is allowed"
    );
}

/// An **empty** selection is refused.
#[test]
fn an_empty_selection_is_refused() {
    let refused = select(&Selector::Group("nothing-here".to_string()), &hosts())
        .expect_err("a selection of no host is refused");
    assert_eq!(refused, SelectError::Empty);
    assert!(
        refused.to_string().contains("no host"),
        "the refusal says what happened: {refused}"
    );
}

/// The aliases are named one by one, and the order they were named in is the
/// order of the result.
#[test]
fn the_aliases_are_the_named_ones_in_the_named_order() {
    assert_eq!(
        chosen(&Selector::Aliases(vec![
            "db-1".to_string(),
            "web-1".to_string()
        ])),
        vec!["db-1".to_string(), "web-1".to_string()],
        "the order the person named them in is the order of the rows"
    );
}

/// The **same alias twice is one host**.
///
/// A run that reached one machine twice is two runs on one host, and the
/// ceiling would count that host twice as well — so a single host named
/// twice was refused as *"the selection matched 2 hosts, and the maximum is
/// 1"*.
#[test]
fn the_same_alias_twice_is_one_host() {
    assert_eq!(
        chosen(&Selector::Aliases(vec![
            "web-1".to_string(),
            "web-1".to_string()
        ])),
        vec!["web-1".to_string()],
        "the same alias twice is one host"
    );
    // And the ceiling counts it **once**: a single host named twice is not a
    // selection of two hosts.
    let mut list = hosts();
    list.max_hosts = 1;
    assert_eq!(
        select(
            &Selector::Aliases(vec!["web-1".to_string(), "web-1".to_string()]),
            &list
        )
        .map(|targets| targets
            .into_iter()
            .map(|t| t.alias().to_string())
            .collect::<Vec<_>>()),
        Ok(vec!["web-1".to_string()]),
        "one host named twice is under a ceiling of one"
    );
    // The order the aliases were named in is kept: the first mention decides
    // the place, and a name that is named again does not move.
    assert_eq!(
        chosen(&Selector::Aliases(vec![
            "web-1".to_string(),
            "db-1".to_string(),
            "web-1".to_string()
        ])),
        vec!["web-1".to_string(), "db-1".to_string()],
        "the order of the first mention is the order of the rows"
    );
}

/// A named alias that matches **no** host is **refused**, with the names.
///
/// An earlier version of this rule dropped such a name **silently**: the
/// selection answered `["web-1"]` for `["web-1", "typo"]` and nothing said
/// so. The parallel exec's whole purpose is to touch **every** host of a
/// group, so a typo left part of the fleet untouched — and the result looked
/// like a **complete** run.
#[test]
fn a_named_alias_that_is_no_host_is_refused_with_the_names() {
    let refused = aliases(&Selector::Aliases(vec![
        "web-1".to_string(),
        "typo".to_string(),
    ]))
    .expect_err("a name that is no host is refused");
    assert_eq!(
        refused,
        SelectError::Unknown {
            names: vec!["typo".to_string()]
        },
        "the refusal carries the names that matched no host"
    );
    assert!(
        refused.to_string().contains("typo"),
        "and the sentence names them: {refused}"
    );
    // Two names, both carried, in the order they were named.
    assert_eq!(
        aliases(&Selector::Aliases(vec![
            "typo".to_string(),
            "web-1".to_string(),
            "other-typo".to_string()
        ])),
        Err(SelectError::Unknown {
            names: vec!["typo".to_string(), "other-typo".to_string()]
        }),
        "every name that is no host is carried, in the order they were named"
    );
    // The **empty** selection is still its own refusal: a selection of no
    // name at all is not a selection of a name that is no host.
    assert_eq!(
        aliases(&Selector::Aliases(Vec::new())),
        Err(SelectError::Empty),
        "no name at all is the empty selection"
    );
}

/// The ceiling is checked **while** the selection is built.
///
/// An earlier version materialised the whole selection — with a **clone** of
/// every host's facts — and tested the ceiling at the end, so a filter that
/// matched two thousand hosts spent the memory of two thousand fact sets
/// **before** the ceiling said no.
///
/// The **count** in the refusal stays **exact** (a refusal that says "501"
/// about a list of two thousand is a lie) and the facts that are **held** are
/// bounded by the ceiling — which is what [`facts_held`] measures.
#[test]
fn the_ceiling_is_checked_while_the_selection_is_built() {
    let mut list = hosts();
    list.max_hosts = 2;
    list.candidates = (0..2000)
        .map(|number| {
            Candidate::closed(facts(
                &format!("web-{number}"),
                "root",
                "PROD",
                "22",
                "192.0.2.10",
            ))
        })
        .collect();

    reset_facts_held();
    let refused = select(&Selector::Group("PROD".to_string()), &list)
        .expect_err("two thousand hosts over a ceiling of two is refused");
    assert_eq!(
        refused,
        SelectError::TooMany {
            count: 2000,
            max: 2
        },
        "the refusal carries the count — and the count is exact"
    );
    assert!(
        facts_held() <= 2,
        "the facts that were held are bounded by the ceiling, and not by the list: {}",
        facts_held()
    );
    reset_facts_held();

    // The **control**: a selection at the ceiling holds exactly the ceiling's
    // facts, and the instrument is not stuck at zero.
    let mut small = hosts();
    small.max_hosts = 3;
    reset_facts_held();
    let chosen = select(&Selector::Group("PROD".to_string()), &small)
        .expect("a selection at the ceiling is allowed");
    assert_eq!(chosen.len(), 3, "three hosts over a ceiling of three");
    assert_eq!(
        facts_held(),
        3,
        "and the instrument counted the three facts that were held"
    );
    reset_facts_held();
}

/// The open sessions are a selection of their own.
#[test]
fn the_open_sessions_are_a_selection_of_their_own() {
    assert_eq!(
        chosen(&Selector::OpenSessions),
        vec!["db-1".to_string()],
        "only the host with an open session is selected"
    );
}

/// The tokens are the **resolved** values.
#[test]
fn the_tokens_are_the_resolved_values() {
    let facts = facts("web-1", "root", "PROD", "2222", "192.0.2.10");
    let (command, missing) = substitute("ssh %u@%h -p %p # %n in %d", &facts);
    assert_eq!(
        command, "ssh root@192.0.2.10 -p 2222 # web-1 in PROD",
        "every token is the value it stands for"
    );
    assert!(missing.is_empty(), "nothing was missing: {missing:?}");
}

/// A token this build does not know stays in the command.
///
/// The command is the person's own: `date +%Z` is a command that works, and a
/// substitution that ate the `%Z` would break it. The token is **reported**,
/// so the row can say that it was not touched.
#[test]
fn an_unknown_token_stays_in_the_command() {
    let facts = facts("web-1", "root", "PROD", "22", "192.0.2.10");
    let (command, missing) = substitute("date +%Z on %h", &facts);
    assert_eq!(
        command, "date +%Z on 192.0.2.10",
        "the token this build does not know is left exactly as it was"
    );
    assert_eq!(
        missing,
        vec![MissingToken::Unknown('Z')],
        "and the row is told which token it did not fill in"
    );
}

/// A token whose **value** this host does not have stays in the command too.
#[test]
fn a_token_without_a_value_stays_in_the_command_and_is_reported() {
    let facts = facts("web-1", "", "PROD", "22", "192.0.2.10");
    let (command, missing) = substitute("ssh %u@%h", &facts);
    assert_eq!(
        command, "ssh %u@192.0.2.10",
        "a token with no value is left in the command, not replaced by nothing"
    );
    assert_eq!(
        missing,
        vec![MissingToken::User],
        "and the row says which token it was"
    );
}

/// `%%` is a percent.
#[test]
fn a_double_percent_is_a_percent() {
    let facts = facts("web-1", "root", "PROD", "22", "192.0.2.10");
    let (command, missing) = substitute("100%% done on %h", &facts);
    assert_eq!(
        command, "100% done on 192.0.2.10",
        "a double percent is one percent"
    );
    assert!(
        missing.is_empty(),
        "a percent is not a missing token: {missing:?}"
    );
}

/// A `%` at the end of the command is text.
#[test]
fn a_trailing_percent_is_text() {
    let facts = facts("web-1", "root", "PROD", "22", "192.0.2.10");
    let (command, missing) = substitute("echo 50%", &facts);
    assert_eq!(command, "echo 50%", "a trailing percent is not a token");
    assert!(missing.is_empty(), "and nothing is reported: {missing:?}");
}

/// The mode is an **argument**, not a read of the settings.
#[test]
fn the_filter_mode_is_an_argument() {
    let list = hosts();
    // `w1` is a **subsequence** of `web-1` and not a **substring** of it, so
    // the two modes answer differently and the difference is the mode's.
    let query = parse_query("w1");
    let fuzzy = select_with_mode(&Selector::Filter(query.clone()), &list, FilterMode::Fuzzy);
    let substring = select_with_mode(&Selector::Filter(query), &list, FilterMode::Substring);
    assert_eq!(
        fuzzy
            .expect("the fuzzy rule matches a subsequence")
            .iter()
            .map(|t| t.alias().to_string())
            .collect::<Vec<_>>(),
        vec!["web-1".to_string()],
        "the fuzzy rule matches `w1` against `web-1`"
    );
    assert_eq!(
        substring,
        Err(SelectError::Empty),
        "the substring rule does not, and the mode is the caller's"
    );
}

/// The keys this crate reads are the schema's, and their **first** readers.
#[test]
fn the_settings_are_read_from_the_schema() {
    assert_eq!(
        spec_for("parallel.default_parallel")
            .expect("the key is in the schema")
            .default,
        "4"
    );
    assert_eq!(
        spec_for("parallel.max_hosts")
            .expect("the key is in the schema")
            .default,
        "500"
    );
    // And a settings object with no file gives the schema's own defaults.
    let settings = emuterra_session::Settings::default();
    let read = ParallelSettings::from_settings(&settings);
    assert_eq!(
        read.default_parallel, 4,
        "the default is the schema's, and not a copy of it"
    );
    assert_eq!(read.max_hosts, 500, "and the same for the ceiling");
    // A file that says otherwise is honoured.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "[parallel]\ndefault_parallel = 8\nmax_hosts = 12\n")
        .expect("the file is written");
    let loaded = emuterra_session::Settings::load(&path).expect("the file loads");
    let read = ParallelSettings::from_settings(&loaded);
    assert_eq!(read.default_parallel, 8, "the file is read");
    assert_eq!(read.max_hosts, 12, "and the ceiling with it");
}

/// The crate's **manifest rule**, checked on the real manifest.
///
/// The crate depends on `emuterra-session` **only**: no `tokio`, no `russh`,
/// no GUI. The check reads the **dependency lines** and leaves the comments
/// alone — a check that read the whole file would fail on the comment that
/// says *why* a dependency is not there.
#[test]
fn the_crate_depends_on_the_session_crate_only() {
    // The check can see a dependency: proved on texts that have one.
    let dirty = "[dependencies]\nwgpu = \"26\"\n";
    assert!(
        dependency_names(dirty).iter().any(|name| name == "wgpu"),
        "the check has to see a dependency in a text that contains one"
    );
    // And a **target-specific** section is a dependency section too — an
    // earlier version of this parser did not read it, so a `russh` put there
    // was invisible to it (and would have been compiled on the one platform
    // the Windows job builds).
    for dirty in [
        "[target.'cfg(windows)'.dependencies]\nwindows-sys = \"0.61\"\n",
        "[target.'cfg(windows)'.dependencies.russh]\nversion = \"0.4\"\n",
        "[target.'cfg(unix)'.dependencies]\nrussh = \"0.4\"\n",
    ] {
        assert!(
            !dependency_names(dirty).is_empty(),
            "the check has to see a dependency in a target-specific section: {dirty}"
        );
    }
    // The **dev**-dependencies are the test's own tools and are not the
    // product's dependencies: they are left out on purpose.
    assert!(
        dependency_names("[dev-dependencies]\ntempfile = \"3\"\n").is_empty(),
        "the dev-dependencies are not the product's dependencies"
    );

    let manifest = std::fs::read_to_string(MANIFEST).expect("this crate's own manifest");
    let names = dependency_names(&manifest);
    assert_eq!(
        names,
        vec!["emuterra-session".to_string()],
        "the crate depends on the session crate only: {names:?}"
    );
}

/// This crate's own manifest.
const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

/// The names of the packages a manifest declares as **product** dependencies.
///
/// **Every** section that carries a `dependencies` component is read — not
/// only the ones that **start** with it. An earlier version of this parser
/// read `[dependencies]` and `[dependencies.*]` and nothing else, so a
/// `[target.'cfg(windows)'.dependencies]` section was **invisible** to it: a
/// `russh` (or a `windows-sys`) put there would have put the SSH stack into
/// a crate whose rule forbids it — **on the one platform where it is
/// compiled**, which is the platform the Windows job builds.
///
/// The **dev**-dependencies are left out on purpose: they are the test's own
/// tools (`tempfile`), they are not linked into the crate, and a rule that
/// counted them would count the test harness as a dependency of the product.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut section: Vec<String> = Vec::new();
    let mut found: Vec<String> = Vec::new();
    for row in manifest.lines() {
        let trimmed = row.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = split_section(name.trim());
            continue;
        }
        let Some(index) = section
            .iter()
            .position(|part| part == "dependencies" || part == "build-dependencies")
        else {
            continue;
        };
        let key = trimmed.split('=').next().unwrap_or(trimmed).trim();
        if key.is_empty() {
            continue;
        }
        let name = if index + 1 == section.len() {
            // The section **is** the dependency table: the key is the name.
            key.trim_matches('"').to_string()
        } else {
            // The section names the dependency: `[dependencies.name]`.
            section[index + 1..].join(".")
        };
        found.push(name);
    }
    found
}

/// The parts of a section's name, split on the dots **outside** the quotes.
///
/// `[target.'cfg(windows)'.dependencies]` is three parts and
/// `[target.'cfg(target_os = "macos")'.dependencies]` is three parts as well —
/// the dot inside the quotes is part of the **value** of the condition and
/// not a separator.
fn split_section(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in name.chars() {
        match quote {
            Some(open) if character == open => {
                quote = None;
                current.push(character);
            }
            Some(_) => current.push(character),
            None => match character {
                '\'' | '"' => {
                    quote = Some(character);
                    current.push(character);
                }
                '.' => {
                    parts.push(current.trim().to_string());
                    current = String::new();
                }
                _ => current.push(character),
            },
        }
    }
    parts.push(current.trim().to_string());
    parts
}

/// The crate is **sans-IO**: no clock, no thread, no socket and no file.
///
/// The rule is checked on the crate's own **sources**, because a rule that is
/// only a comment is not a rule.
///
/// ## The check looks for the **shapes**, not for a list of words
///
/// An earlier version of this guard was a list of substrings (`"std::fs"`,
/// `"tokio::"`, `"SystemTime"`, …), and a **grouped** import — `use
/// std::{fs, net};` — contains **none** of them: a crate that read a file,
/// opened a socket and read the clock passed it. A list of words is a list of
/// the words that happen to be written today.
///
/// The guard now parses the **paths**. Every path rooted at `std`, `tokio` or
/// `russh` is taken out of the source — a brace group is expanded into the
/// paths it stands for, so `use std::{fs, net};` is the two paths `std::fs`
/// and `std::net` — and each is checked against the forbidden **items**. A
/// path written out in the code (`std::fs::read_to_string(..)`) is caught as
/// well as one imported (`use std::fs::read_to_string;`), because the scan is
/// over the whole text and not over the `use` declarations.
///
/// The check is **proved able to fail** below, on texts that hold a
/// violation: a check that cannot fail is not a check.
#[test]
fn the_crate_reads_no_clock_no_thread_no_socket_and_no_file() {
    // The check can see a violation: proved on texts that hold one. The first
    // two are the shapes the **old** guard (a list of substrings) missed.
    for dirty in [
        "use std::{fs, net};\n",
        "use std::time::{Duration, Instant};\n",
        "use tokio::{sync, time};\n",
        "use std::fs::read_to_string;\n",
        "fn f() { let _ = std::net::TcpStream::connect(\"127.0.0.1:1\"); }\n",
    ] {
        assert!(
            !forbidden_paths(dirty).is_empty(),
            "the check has to see a violation in a text that contains one: {dirty}"
        );
    }
    // And a text that holds none is not reported — the check is not a rule
    // that fires on everything.
    assert!(
        forbidden_paths("use std::fmt::Display;\nuse emuterra_session::filter::Query;\n")
            .is_empty(),
        "the check must not fire on a text that holds no violation"
    );

    let src = crate_root();
    let mut files: Vec<PathBuf> = Vec::new();
    collect(&src.join("src"), &mut files);
    assert!(
        !files.is_empty(),
        "the crate's sources were not found under {}",
        src.display()
    );
    for file in files {
        let text = std::fs::read_to_string(&file).expect("the source is read");
        let found = forbidden_paths(&text);
        assert!(
            found.is_empty(),
            "{} uses {:?}: the crate is sans-IO",
            file.display(),
            found
        );
    }
}

/// The crates a path may not be rooted at, at all.
const FORBIDDEN_ROOTS: &[&str] = &["tokio", "russh"];

/// The items under `std` that break the rule.
///
/// `fs` reads and writes files, `net` opens sockets, `thread` spawns threads,
/// `process` starts processes, `io` reads and writes streams and `sync` hands
/// values between threads. `fmt` and `error` are **not** in the list: they are
/// the two a model crate needs to print an error.
const FORBIDDEN_STD_ITEMS: &[&str] = &["fs", "net", "thread", "process", "io", "sync"];

/// The paths under `std` that break the rule, in whole.
///
/// `std::time::Duration` is a **number** and is allowed; `std::time::Instant`
/// and `std::time::SystemTime` are **the clock** and are not.
const FORBIDDEN_STD_PATHS: &[&[&str]] = &[
    &["time", "Instant"],
    &["time", "SystemTime"],
    &["time", "Sleep"],
];

/// The paths a text uses that the crate may not use.
///
/// The paths are the **shapes**: a brace group is expanded, so a grouped
/// import is the paths it stands for, and a path written out in the code is
/// found as well as one imported.
fn forbidden_paths(text: &str) -> Vec<String> {
    let stripped = strip_noise(text);
    let bytes = stripped.as_bytes();
    let mut found: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        if !is_ident_start(bytes[index]) || (index > 0 && is_ident(bytes[index - 1])) {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && is_ident(bytes[index]) {
            index += 1;
        }
        let word = &stripped[start..index];
        let is_root = word == "std" || FORBIDDEN_ROOTS.contains(&word);
        if !is_root || bytes.get(index..index + 2) != Some(b"::") {
            continue;
        }
        let mut paths: Vec<String> = Vec::new();
        let end = parse_tree(&stripped, index + 2, &format!("{word}::"), &mut paths);
        index = end.max(index + 1);
        for path in paths {
            if violates_sans_io(&path) {
                found.push(path);
            }
        }
    }
    found
}

/// Whether a path breaks the sans-IO rule.
fn violates_sans_io(path: &str) -> bool {
    let parts: Vec<&str> = path.split("::").collect();
    if FORBIDDEN_ROOTS.contains(&parts[0]) {
        return true;
    }
    if parts.first() != Some(&"std") {
        return false;
    }
    if parts.len() > 1 && FORBIDDEN_STD_ITEMS.contains(&parts[1]) {
        return true;
    }
    // Every **prefix** of the path is checked, so `std::time::Instant::now()`
    // is caught by the prefix `std::time::Instant` and `std::fs::read` by the
    // prefix `std::fs`.
    for length in 2..=parts.len() {
        let tail = &parts[1..length];
        if FORBIDDEN_STD_PATHS.contains(&tail) {
            return true;
        }
    }
    false
}

/// The paths of a `use` tree, as a list of full paths.
///
/// `std::{fs, net}` is the two paths `std::fs` and `std::net`; `std::time::
/// {Duration, Instant}` is `std::time::Duration` and `std::time::Instant`.
fn parse_tree(text: &str, mut index: usize, prefix: &str, out: &mut Vec<String>) -> usize {
    let bytes = text.as_bytes();
    while index < bytes.len() && (bytes[index] as char).is_whitespace() {
        index += 1;
    }
    if index >= bytes.len() {
        return index;
    }
    if bytes[index] == b'{' {
        index += 1;
        loop {
            index = parse_tree(text, index, prefix, out);
            while index < bytes.len() && (bytes[index] as char).is_whitespace() {
                index += 1;
            }
            if index < bytes.len() && bytes[index] == b',' {
                index += 1;
                continue;
            }
            if index < bytes.len() && bytes[index] == b'}' {
                index += 1;
            }
            return index;
        }
    }
    if bytes[index] == b'*' {
        out.push(format!("{prefix}*"));
        return index + 1;
    }
    let start = index;
    while index < bytes.len() && is_ident(bytes[index]) {
        index += 1;
    }
    if start == index {
        // Not an identifier and not a group: the tree ends here.
        return index + 1;
    }
    let name = &text[start..index];
    let mut after = index;
    while after < bytes.len() && (bytes[after] as char).is_whitespace() {
        after += 1;
    }
    if bytes.get(after..after + 2) == Some(b"::") {
        return parse_tree(text, after + 2, &format!("{prefix}{name}::"), out);
    }
    out.push(format!("{prefix}{name}"));
    index
}

/// The text with its **comments and literals** taken out.
///
/// A path is code, and a path written in a comment or in a string is not one —
/// so a comment that *names* `std::fs` must not make the guard fire, and a
/// string that holds one must not hide a real path.
fn strip_noise(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            while index < bytes.len() && bytes[index] != b'\n' {
                out.push(' ');
                index += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            let mut depth = 1usize;
            index += 2;
            while index < bytes.len() && depth > 0 {
                if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
                    depth += 1;
                    index += 2;
                    continue;
                }
                if bytes[index] == b'*' && bytes.get(index + 1) == Some(&b'/') {
                    depth -= 1;
                    index += 2;
                    continue;
                }
                out.push(if bytes[index] == b'\n' { '\n' } else { ' ' });
                index += 1;
            }
            continue;
        }
        if byte == b'r' && matches!(bytes.get(index + 1), Some(b'"') | Some(b'#')) {
            if let Some(end) = raw_string_end(bytes, index) {
                for _ in index..end {
                    out.push(' ');
                }
                index = end;
                continue;
            }
        }
        if byte == b'"' {
            let mut end = index + 1;
            while end < bytes.len() {
                if bytes[end] == b'\\' {
                    end += 2;
                    continue;
                }
                if bytes[end] == b'"' {
                    end += 1;
                    break;
                }
                end += 1;
            }
            for _ in index..end.min(bytes.len()) {
                out.push(' ');
            }
            index = end.min(bytes.len());
            continue;
        }
        if byte == b'\'' {
            // A **char literal** (`'x'`, `'\n'`) and a **lifetime** (`'a`)
            // look the same; the literal has a closing quote.
            if let Some(end) = char_literal_end(bytes, index) {
                for _ in index..end {
                    out.push(' ');
                }
                index = end;
                continue;
            }
        }
        let character = text[index..].chars().next().unwrap_or('\u{fffd}');
        out.push(character);
        index += character.len_utf8();
    }
    out
}

/// Where a **raw** string (`r"…"`, `r#"…"#`) ends, if it is one.
fn raw_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut index = start + 1;
    let mut hashes = 0usize;
    while bytes.get(index) == Some(&b'#') {
        hashes += 1;
        index += 1;
    }
    if bytes.get(index) != Some(&b'"') {
        return None;
    }
    index += 1;
    while index < bytes.len() {
        if bytes[index] == b'"' {
            let mut closing = 0usize;
            while closing < hashes && bytes.get(index + 1 + closing) == Some(&b'#') {
                closing += 1;
            }
            if closing == hashes {
                return Some(index + 1 + hashes);
            }
        }
        index += 1;
    }
    Some(bytes.len())
}

/// Where a **char literal** (`'x'`, `'\n'`) ends, if the quote opens one.
fn char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let next = *bytes.get(start + 1)?;
    if next == b'\\' {
        let mut index = start + 2;
        while index < bytes.len() && bytes[index] != b'\'' {
            index += 1;
        }
        return (index < bytes.len()).then_some(index + 1);
    }
    if bytes.get(start + 2) == Some(&b'\'') {
        return Some(start + 3);
    }
    None
}

/// Whether a byte may begin an identifier.
fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

/// Whether a byte may be **inside** an identifier.
fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The crate's root directory.
fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// Every `.rs` file under a directory.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}
