//! The sidebar's filter — the **fuzzy** matching rule.
//!
//! The claims are about **which rows survive** and **in what order**:
//!
//! * a term is a subsequence of the alias, scored by contiguous runs and a
//!   word-start bonus — `wb1` finds `web-1`;
//! * `user:`, `group:`, `port:` and `host:` match the **resolved** values;
//! * a prefix with no value and an unknown prefix are **terms**;
//! * `substring` is the rule;
//! * a search is a flat list of the matching hosts: no folder row, a plain term
//!   also matches the host name, and a folder's name matches only through
//!   `group:`.
//!
//! The rule itself lives in `emuterra-session` — the CLI may not depend on the
//! window, and `emt hosts --filter` has to be the same rule — and this
//! file is the window's half of it.

use emuterra_session::filter::{FilterMode, HostFacts};
use emuterra_ui::app::filter_rows;
use emuterra_ui::chrome::{RowKind, TreeRow};

/// A folder row.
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

/// A host row.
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

/// The labels of the rows that survived.
fn labels(rows: &[TreeRow]) -> Vec<String> {
    rows.iter().map(|r| r.label.clone()).collect()
}

/// The facts of one host: the alias and the four resolved values.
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

/// The tree the tests share: two folders and four hosts.
///
/// **The order matters**: `webx1` comes **before** `web-1`, and a filter that
/// did not rank its results would leave them in that order. The test that
/// ranks them is the one that notices.
fn the_tree() -> (Vec<TreeRow>, Vec<HostFacts>) {
    let rows = vec![
        folder(0, "PROD"),
        // The **weaker** match for `wb1`: the same three characters in the same
        // three places, but the `1` does not start a word.
        host(1, "webx1"),
        host(1, "web-1"),
        host(1, "db-1"),
        folder(0, "STAGE"),
        host(1, "st-web"),
    ];
    let facts = vec![
        facts("webx1", "deploy", "PROD", "22", "192.0.2.21"),
        facts("web-1", "root", "PROD", "2222", "192.0.2.10"),
        facts("db-1", "root", "PROD", "2222", "192.0.2.12"),
        facts("st-web", "root", "STAGE", "22", "198.51.100.5"),
    ];
    (rows, facts)
}

/// `wb1` finds `web-1` and ranks it above a weaker match.
#[test]
fn wb1_finds_web_1_and_ranks_it_above_a_weaker_match() {
    let (rows, facts) = the_tree();
    let out = filter_rows(&rows, &facts, "wb1", FilterMode::Fuzzy);
    assert_eq!(
        labels(&out),
        vec!["web-1", "webx1"],
        "`wb1` is a subsequence of both hosts, and the one whose `1` starts a word is \
         the better answer"
    );
}

/// The four prefixes match the **resolved** values.
#[test]
fn user_group_port_and_host_prefixes_match_the_resolved_values() {
    let (rows, facts) = the_tree();

    let by_user = filter_rows(&rows, &facts, "user:root", FilterMode::Fuzzy);
    assert_eq!(
        labels(&by_user),
        vec!["web-1", "db-1", "st-web"],
        "the user is the **resolved** one, and a host of another group is not left out"
    );

    let by_group = filter_rows(&rows, &facts, "group:PROD", FilterMode::Fuzzy);
    assert_eq!(
        labels(&by_group),
        vec!["webx1", "web-1", "db-1"],
        "the group is the folder the host sits in"
    );

    let by_port = filter_rows(&rows, &facts, "port:2222", FilterMode::Fuzzy);
    assert_eq!(
        labels(&by_port),
        vec!["web-1", "db-1"],
        "a port is **equal** and not a substring: `2222` is not `22`"
    );

    let by_host = filter_rows(&rows, &facts, "host:192.0.2", FilterMode::Fuzzy);
    assert_eq!(
        labels(&by_host),
        vec!["webx1", "web-1", "db-1"],
        "the host name is matched as a substring, so a prefix of it is enough"
    );
}

/// A prefix with **no value** is a term and not a filter.
#[test]
fn a_prefix_with_no_value_is_a_term_not_a_filter() {
    let (rows, facts) = the_tree();
    let out = filter_rows(&rows, &facts, "user:", FilterMode::Fuzzy);
    assert!(
        out.is_empty(),
        "`user:` filters by nothing and so would match everything; it is a **term**, \
         and no alias holds the letters `user:`"
    );
}

/// An **unknown** prefix is a term and not a fault.
#[test]
fn an_unknown_prefix_is_a_term() {
    let rows = vec![folder(0, "PROD"), host(1, "foo:bar")];
    let out = filter_rows(&rows, &[], "foo:bar", FilterMode::Fuzzy);
    assert_eq!(
        labels(&out),
        vec!["foo:bar"],
        "an alias may hold a colon, and a query that refused to be typed would be a \
         query a person cannot write"
    );
}

/// The `substring` mode is the rule.
#[test]
fn substring_mode_is_the_old_rule() {
    let (rows, facts) = the_tree();

    // A **substring**: `wb1` is in no alias, so nothing survives.
    let old = filter_rows(&rows, &facts, "wb1", FilterMode::Substring);
    assert!(
        old.is_empty(),
        "the old rule was a substring, and `wb1` is a subsequence and not a substring"
    );

    // And a substring that **is** in an alias still works.
    let old = filter_rows(&rows, &facts, "web-1", FilterMode::Substring);
    assert_eq!(
        labels(&old),
        vec!["web-1"],
        "the old rule still finds what it always found"
    );

    // The **order** is the old one too: every substring match is equally good,
    // so the rows keep the order they had.
    let old = filter_rows(&rows, &facts, "web", FilterMode::Substring);
    assert_eq!(
        labels(&old),
        vec!["webx1", "web-1", "st-web"],
        "the old rule kept the order, and so does this one"
    );
}

/// A search is a **flat list**: no folder row, whatever the nesting.
#[test]
fn a_search_has_no_folder_rows_and_no_nesting() {
    let rows = vec![
        folder(0, "ACME"),
        folder(1, "PROD"),
        host(2, "db-web"),
        folder(1, "STAGE"),
        host(2, "st-web"),
    ];
    let out = filter_rows(&rows, &[], "web", FilterMode::Substring);
    assert_eq!(labels(&out), vec!["db-web", "st-web"]);
    assert!(out.iter().all(|r| r.depth == 0));

    // A folder whose **name** is typed matches no host by it: a term is a
    // name or an address, and `group:` is how a folder is asked for.
    assert!(filter_rows(&rows, &[], "prod", FilterMode::Substring).is_empty());
}

/// An address finds a host whose alias is something else.
#[test]
fn an_address_finds_the_host_and_a_name_leaves_the_others_out() {
    let (rows, facts) = the_tree();
    let by_address = filter_rows(&rows, &facts, "198.51.100.5", FilterMode::Substring);
    assert_eq!(labels(&by_address), vec!["st-web"]);
    let by_name = filter_rows(&rows, &facts, "web", FilterMode::Substring);
    assert!(!labels(&by_name).contains(&"db-1".to_string()));
}

/// An empty needle gives the tree back, and it does not re-flow it.
#[test]
fn an_empty_filter_is_not_a_rebuild_of_the_tree() {
    let (rows, facts) = the_tree();
    assert_eq!(
        filter_rows(&rows, &facts, "", FilterMode::Fuzzy),
        rows,
        "an empty field is not a request to regroup"
    );
}

/// The window's own filter asks the same question.
#[test]
fn the_window_filter_uses_the_facts_it_was_given() {
    let (rows, facts) = the_tree();
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_tree(rows, "hosts")
    .with_host_facts(facts)
    .with_filter_mode(FilterMode::Fuzzy);

    let initial_filter = app
        .filter_view()
        .expect("the search field is visible before it has keyboard focus");
    assert!(initial_filter.text.is_empty());
    assert!(!initial_filter.focused);

    app.toggle_filter();
    app.filter_field_mut().set_text("user:root");
    app.apply_filter();
    let visible: Vec<String> = app.visible_tree().iter().map(|r| r.label.clone()).collect();
    assert_eq!(
        visible,
        vec!["web-1", "db-1", "st-web"],
        "the window filtered by the resolved user, as a flat list"
    );
}

#[test]
fn filter_max_rows_caps_the_window_tree_after_filtering() {
    let (rows, facts) = the_tree();
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.filter_max_rows", "2")
        .expect("valid row limit");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_tree(rows, "hosts")
    .with_host_facts(facts)
    .with_filter_mode(FilterMode::Fuzzy);
    app.toggle_filter();
    app.filter_field_mut().set_text("user:root");
    app.apply_filter();
    assert_eq!(app.visible_tree().len(), 2);
}
