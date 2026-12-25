//! `emt hosts --filter` — the shell's half of the sidebar's filter.
//!
//! ## The claim
//!
//! **The same rule.** The query language lives in `emuterra-session` — the CLI
//! may not depend on the window, and the sidebar's filter and this command
//! have to answer "which host does this query mean" the same way. So the
//! expectation here is computed with **the same function** the sidebar uses,
//! over **the same fixture**, and the command's own list has to be it.
//!
//! The expectations are also written out by hand, so the test is not only a
//! comparison of the command with itself.

use emuterra_session::filter::{matches_in, parse_query, FilterMode, HostFacts};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// The config the tests share: three hosts in two groups.
///
/// The names are the project's own: `web-1`, `webx1` and `st-web`, and the
/// addresses are RFC 5737's documentation range.
fn a_config() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config");
    std::fs::write(
        &config,
        "# PROD\n\
         Host web-1\n\
         \x20 HostName 192.0.2.10\n\
         \x20 User root\n\
         \x20 Port 2222\n\
         Host webx1\n\
         \x20 HostName 192.0.2.21\n\
         \x20 User deploy\n\
         # STAGE\n\
         Host st-web\n\
         \x20 HostName 198.51.100.5\n\
         \x20 User root\n",
    )
    .expect("the config is written");
    (d, config)
}

/// The aliases the command printed, in the order it printed them.
fn aliases(config: &Path, args: &[&str]) -> Vec<String> {
    let mut argv: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    argv.push("--ssh-config".into());
    argv.push(config.display().to_string());
    argv.push("--json".into());
    let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let out = run(&refs);
    let arr: serde_json::Value =
        serde_json::from_str(&stdout(&out)).unwrap_or_else(|e| panic!("the JSON parses: {e}"));
    arr.as_array()
        .expect("an array of hosts")
        .iter()
        .map(|h| h["alias"].as_str().expect("an alias").to_string())
        .collect()
}

/// The facts of the fixture — the values the sidebar's rows carry.
fn the_facts() -> Vec<HostFacts> {
    vec![
        HostFacts {
            alias: "web-1".into(),
            user: "root".into(),
            group: "PROD".into(),
            port: "2222".into(),
            hostname: "192.0.2.10".into(),
            tags: Vec::new(),
        },
        HostFacts {
            alias: "webx1".into(),
            user: "deploy".into(),
            group: "PROD".into(),
            port: "22".into(),
            hostname: "192.0.2.21".into(),
            tags: Vec::new(),
        },
        HostFacts {
            alias: "st-web".into(),
            user: "root".into(),
            group: "STAGE".into(),
            port: "22".into(),
            hostname: "198.51.100.5".into(),
            tags: Vec::new(),
        },
    ]
}

/// The command's list is the **sidebar's rule** applied to the same hosts.
#[test]
fn hosts_filter_uses_the_same_rule_as_the_sidebar() {
    let (_d, config) = a_config();
    let facts = the_facts();

    for query in [
        "wb1",
        "192.0.2.21",
        "user:root",
        "group:PROD",
        "port:2222",
        "host:192.0.2",
        "web",
    ] {
        let mut expected: Vec<String> = facts
            .iter()
            .filter(|f| matches_in(f, &parse_query(query), FilterMode::default()).is_some())
            .map(|f| f.alias.clone())
            .collect();
        expected.sort();
        let got = aliases(&config, &["hosts", "--filter", query]);
        assert_eq!(
            got, expected,
            "the query `{query}` did not answer the way the sidebar's rule answers it"
        );
    }
}

/// The queries, and what they mean, written out by hand.
#[test]
fn the_queries_mean_what_they_say() {
    let (_d, config) = a_config();

    // The default mode is `substring`: a subsequence matched too many hosts,
    // so `wb1` finds nothing any more.
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "wb1"]),
        Vec::<String>::new(),
        "`wb1` is not a substring of any alias"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "web"]),
        vec!["st-web", "web-1", "webx1"],
        "a plain term is a substring of the alias"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "192.0.2.21"]),
        vec!["webx1"],
        "a plain term is also a substring of the host name, so an address finds the host"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "user:root"]),
        vec!["st-web", "web-1"],
        "the user is the **resolved** one"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "group:PROD"]),
        vec!["web-1", "webx1"],
        "the group is the one the host sits in"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "port:2222"]),
        vec!["web-1"],
        "a port is equal and not a substring"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "host:192.0.2"]),
        vec!["web-1", "webx1"],
        "the host name is matched as a substring, and `st-web` is on another network"
    );
    assert_eq!(
        aliases(&config, &["hosts", "--filter", "nothing-like-this"]),
        Vec::<String>::new(),
        "a query that matches nothing is not an error"
    );
}

/// The **positional** argument and `--filter` are the same query.
#[test]
fn the_positional_argument_and_the_flag_are_the_same_query() {
    let (_d, config) = a_config();
    assert_eq!(
        aliases(&config, &["hosts", "web"]),
        aliases(&config, &["hosts", "--filter", "web"]),
        "one query, two spellings"
    );
}

/// A prefix with no value is a **term**, and an unknown prefix is a term.
#[test]
fn a_prefix_without_a_value_and_an_unknown_prefix_are_terms() {
    let (_d, config) = a_config();
    assert!(
        aliases(&config, &["hosts", "--filter", "user:"]).is_empty(),
        "`user:` filters by nothing and would match everything; it is a term"
    );
    assert!(
        aliases(&config, &["hosts", "--filter", "foo:bar"]).is_empty(),
        "an unknown prefix is a term, and no alias holds those letters"
    );
}
