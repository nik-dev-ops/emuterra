//! `emuterra_session::hosts::host_browser` — the list the window's sidebar shows.
//!
//! ## What this is for
//!
//! The application can already draw a tree (`chrome::TreeRow`, `with_tree`,
//! scrolling, hit-testing) and every constructor fills it with **one hard-coded
//! row**. This function is what fills it for real.
//!
//! ## The rule about the CLI, and why it is not "the same list"
//!
//! `emt hosts` reads **`~/.ssh/config` only** — `cmd_hosts.rs` calls
//! `scan_all`, filters with `is_concrete_alias` and never opens the bookmark store.
//! So the honest parity claim is **not** "the two print the same list": the browser
//! is a superset, and the test that matters is that it does not **drop or invent**
//! a config host the CLI can reach.
//! `the_config_hosts_are_exactly_the_ones_the_cli_can_list` pins that, by running
//! the CLI's own filter rather than a copy of it.
//!
//! A first draft of this file asserted set **equality** with `emt hosts`. That
//! would have forced the window to hide every bookmark-only session — the thing
//! bookmarks exist for — and it would have been a test written to pass rather than
//! one written to be true.

use emuterra_session::hosts::{host_browser, Attribute, HostBrowser, SidebarSource, Source};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn write(dir: &Path, rel: &str, content: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().expect("every fixture has a parent")).unwrap();
    std::fs::write(&p, content).unwrap();
    p
}

/// A complete `bookmarks.toml` holding the given bookmarks.
///
/// **Complete on purpose.** `Bookmark` has no `#[serde(default)]` on most of its
/// fields, so a bookmark written with only the keys a test cares about fails to
/// **parse** — and `load()`'s error is a `Parse`, not an empty list, which reads
/// like "no bookmarks" to anything that only checks the length. An earlier version
/// of this file wrote `name`/`hostname`/`user` and got four failures that looked
/// like a merge bug.
///
/// Emitting the full shape here means a test states only the keys it is about, and
/// a field added to `Bookmark` later cannot silently break every fixture here.
fn a_bookmarks_file(entries: &[(&str, &str, &str, u16)]) -> String {
    let mut out = String::from("[meta]\nsource = \"test\"\n\n[bookmarks.backup_count]\nkeep = 2\n");
    for (name, hostname, user, port) in entries {
        out.push_str(&format!(
            "[[bookmark]]\nname = \"{name}\"\nhostname = \"{hostname}\"\nport = {port}\nuser = \"{user}\"\nauth = {{ mode = \"password\", remember = true }}\nlegacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n\n"
        ));
    }
    out
}

fn scratch() -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    (d, ssh)
}

/// A config with three hosts, two of them in groups, and the `Host *` catch-all
/// every real config ends with.
fn a_config(dir: &Path) -> PathBuf {
    write(
        dir,
        "config",
        "# PROD\nHost web\n  HostName web.example\n  User deploy\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\n  User root\nHost *\n  StrictHostKeyChecking no\n",
    )
}

fn aliases(b: &HostBrowser) -> Vec<&str> {
    b.groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .map(|h| h.alias.as_str())
        .collect()
}

fn find<'a>(b: &'a HostBrowser, alias: &str) -> &'a emuterra_session::hosts::HostEntry {
    b.groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .find(|h| h.alias == alias)
        .unwrap_or_else(|| panic!("{alias} is not in the browser: {:?}", aliases(b)))
}

#[test]
fn ssh_config_hosts_come_back_in_their_config_order() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(
        aliases(&b),
        vec!["web", "db", "k3s-1"],
        "config order, and `Host *` is not a host a person can connect to"
    );
}

#[test]
fn the_config_hosts_are_exactly_the_ones_the_cli_can_list() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = ssh.join("bookmarks.toml");

    // The CLI's own filter, not a copy of it: a second implementation of "is this
    // a host" is how a tree and a CLI end up disagreeing.
    let parsed = emuterra_sshconf::IncludeLoader::parse(&cfg).0;
    let cli_side: Vec<String> = parsed
        .scan_all(&emuterra_sshconf::ResolveOpts::new(ssh.parent().unwrap()))
        .hosts
        .iter()
        .filter(|h| {
            h.patterns
                .iter()
                .all(|p| emuterra_sshconf::is_concrete_alias(p))
        })
        .filter_map(|h| h.patterns.first().cloned())
        .collect();

    let browser_side: Vec<String> = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig)
        .groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .filter(|h| h.in_ssh_config)
        .map(|h| h.alias.clone())
        .collect();

    assert_eq!(
        browser_side, cli_side,
        "the browser may ADD bookmark-only rows, but it must not drop or invent a \
         config host the CLI can reach"
    );
}

#[test]
fn a_bookmark_over_an_ssh_config_host_is_one_row_showing_both() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &a_bookmarks_file(&[("web", "web.example", "ops", 2222)]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(
        aliases(&b),
        vec!["web", "db", "k3s-1"],
        "a bookmark over a config host is **one** row, not two"
    );

    let web = find(&b, "web");
    assert!(web.in_ssh_config && web.in_bookmarks);
    assert_eq!(
        web.layers.effective(Attribute::User),
        Some("ops"),
        "the bookmark is the later layer, so it wins"
    );
    // Three layers, not two: `default → ssh_config → bookmark`. The assertion
    // first said 2, counting only the two it was thinking about, and the test
    // caught it — the schema's default is the bottom layer precisely so a window
    // can say "this came from the schema" rather than "from nowhere".
    assert_eq!(
        web.layers.of(Attribute::User).len(),
        3,
        "and the ssh_config value is still there to be shown, not replaced"
    );
    assert_eq!(web.layers.of(Attribute::User)[1].value, "deploy");
}

#[test]
fn a_bookmark_with_no_ssh_config_host_adds_a_row() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &a_bookmarks_file(&[("only-a-bookmark", "10.9.9.9", "svc", 22)]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    let only = find(&b, "only-a-bookmark");
    assert!(only.in_bookmarks && !only.in_ssh_config);
    assert_eq!(
        only.resolved, None,
        "there is no `~/.ssh/config` entry, so there is nothing to resolve"
    );
    assert_eq!(only.layers.effective(Attribute::User), Some("svc"));
}

#[test]
fn the_effective_value_is_the_last_layer_and_every_layer_is_kept() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "Host web\n  HostName web.example\n  User deploy\n  Port 22\n",
    );
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &a_bookmarks_file(&[("web", "web.example", "ops", 22)]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    let user = find(&b, "web").layers.of(Attribute::User);
    assert_eq!(
        user.len(),
        3,
        "default → ssh_config → bookmark, all three kept"
    );
    assert_eq!(
        user[0].source,
        Source::Default,
        "the schema's own default is the bottom layer, so the window can say where \
         a value came from when nobody set it"
    );
    assert_eq!(user[1].value, "deploy");
    assert!(
        matches!(user[1].source, Source::SshConfig { .. }),
        "the ssh_config layer must name its file and line: {:?}",
        user[1].source
    );
    assert_eq!(user[2].value, "ops");
    assert_eq!(user[2].source, Source::Bookmark);
    assert_eq!(
        find(&b, "web").layers.effective(Attribute::User),
        Some("ops"),
        "effective is the last layer"
    );
}

#[test]
fn an_ssh_config_value_names_the_file_and_line_it_came_from() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "Host web\n  HostName web.example\n  User deploy\n",
    );
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    let layer = &find(&b, "web").layers.of(Attribute::User)[1];
    let Source::SshConfig { file, line } = &layer.source else {
        panic!(
            "the ssh_config layer must say where it came from: {:?}",
            layer.source
        );
    };
    assert_eq!(file, &cfg, "the same file `emt show` names");
    assert_eq!(*line, 3, "1-based, the line the directive is on");
}

#[test]
fn ungrouped_hosts_appear_under_the_ungrouped_row_at_depth_zero() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "Host plain\n  HostName plain.example\n# PROD\nHost web\n  HostName web.example\n",
    );
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    let labels: Vec<&str> = b.groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(labels, vec!["Ungrouped", "PROD"]);
    assert_eq!(
        b.groups[0].depth, 0,
        "the synthetic row is a peer of a `#` header, not a child of one"
    );
    assert_eq!(b.groups[0].hosts.len(), 1);
    assert_eq!(b.groups[0].hosts[0].alias, "plain");
}

#[test]
fn a_bookmark_with_no_group_lands_in_the_bookmarks_row() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &a_bookmarks_file(&[("only-a-bookmark", "10.9.9.9", "svc", 22)]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    let labels: Vec<&str> = b.groups.iter().map(|g| g.label.as_str()).collect();
    assert!(
        labels.contains(&"Bookmarks"),
        "a bookmark-only row needs somewhere to live: {labels:?}"
    );
}

#[test]
fn a_missing_bookmarks_file_is_not_an_error_and_not_a_row() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = ssh.join("does-not-exist.toml");

    // A first run has no `bookmarks.toml`, and that is the common case, not an
    // error: the config hosts must still come back.
    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(aliases(&b), vec!["web", "db", "k3s-1"]);
    assert!(
        !b.groups.iter().any(|g| g.label == "Bookmarks"),
        "an empty store must not leave an empty row in the tree"
    );
}

#[test]
fn a_config_diagnostic_is_carried_into_the_browser() {
    let (_d, ssh) = scratch();
    // `Port` with no value is a `BadValue`, and the CLI's `validate` is the command
    // whose job it is to report it. The window shows the same list, so it must be
    // able to say the same thing.
    let cfg = write(&ssh, "config", "Host web\n  HostName web.example\n  Port\n");
    // No bookmarks file at all: the config's own diagnostics must still arrive.
    let b = host_browser(
        &cfg,
        &ssh.join("bookmarks.toml"),
        SidebarSource::BookmarksAndConfig,
    );
    assert!(
        !b.diagnostics.is_empty(),
        "a bad directive is dropped silently otherwise, and the user sees a host \
         that will not connect and no reason why"
    );
}

#[test]
fn an_alias_named_twice_is_one_row_with_the_first_obtained_values() {
    // OpenSSH merges two blocks that name the same alias, and the **first
    // obtained** value wins — so the alias is one host with one set of values,
    // and the tree must show it once.
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "Host wsl\n  HostName 192.0.2.10\n  User root\n  Port 22\nHost other\n  HostName 192.0.2.20\nHost wsl\n  HostName 198.51.100.10\n  User someone\n  Port 2222\n",
    );
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(
        aliases(&b),
        vec!["wsl", "other"],
        "one row per alias, not one row per `Host` block"
    );

    let wsl = find(&b, "wsl");
    let resolved = wsl
        .resolved
        .as_ref()
        .expect("a config host carries its resolution");
    assert_eq!(
        resolved.hostname, "192.0.2.10",
        "the first obtained host name"
    );
    assert_eq!(resolved.user, "root", "the first obtained user");
    assert_eq!(resolved.port, 22, "the first obtained port");
    assert_eq!(
        wsl.layers.effective(Attribute::User),
        Some("root"),
        "the row's own value is the one that is in force"
    );
}

#[test]
fn an_alias_named_twice_is_placed_where_its_first_block_is() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "# FIRST\nHost wsl\n  HostName 192.0.2.10\n# SECOND\nHost wsl\n  Port 2222\n",
    );
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    let labels: Vec<&str> = b.groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["FIRST"],
        "the row sits under the group of its **first** block"
    );
    assert_eq!(b.groups[0].hosts.len(), 1);
}

#[test]
fn the_diagnostics_of_both_blocks_of_one_alias_still_name_their_lines() {
    let (_d, ssh) = scratch();
    // An unknown directive in **each** of the two blocks: the row is one, but
    // the file's findings are two and both of them must be reported.
    let cfg = write(
        &ssh,
        "config",
        "Host wsl\n  HostName 192.0.2.10\n  NoSuchDirective one\nHost wsl\n  NoSuchDirective two\n",
    );
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(
        aliases(&b),
        vec!["wsl"],
        "one row, and the second block adds no row"
    );
    let diagnostics = b.diagnostics.join("\n");
    assert!(
        diagnostics.contains("NoSuchDirective"),
        "the unknown directive is reported: {diagnostics}"
    );
    assert!(
        diagnostics.contains("line: 3") && diagnostics.contains("line: 5"),
        "both blocks' lines are named: {diagnostics}"
    );
}

#[test]
fn a_globby_or_negated_host_pattern_is_not_a_row() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "Host *\n  User nobody\nHost web-*\n  User vagrant\nHost !*.internal\n  User no\nHost real\n  HostName real.example\n",
    );
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(
        aliases(&b),
        vec!["real"],
        "a catch-all, a glob and a negation are not sessions a person can open"
    );
}

// ── what the sidebar lists ─────────────────────────────────

/// A bookmarks file holding **imported** bookmarks: the shape the import writes
/// — a pointer to a config alias, with **no** values of its own.
///
/// The values are empty and the port is `0`, and that is the whole contract:
/// `Bookmark::is_alias_only` reads exactly this, and the config stays the
/// source of the values it sets.
fn an_imported_bookmarks_file(entries: &[(&str, Option<&str>)]) -> String {
    let mut out = String::from("[meta]\nsource = \"test\"\n\n");
    for (name, group) in entries {
        out.push_str("[[bookmark]]\n");
        out.push_str(&format!("name = \"{name}\"\n"));
        if let Some(g) = group {
            out.push_str(&format!("group = \"{g}\"\n"));
        }
        out.push_str(&format!(
            "alias = \"{name}\"\nhostname = \"\"\nport = 0\nuser = \"\"\nauth = {{ mode = \"\", remember = false }}\nlegacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n\n"
        ));
    }
    out
}

/// The config of the import's test: three hosts in two groups.
fn a_config_with_five(ssh: &Path) -> PathBuf {
    write(
        ssh,
        "config",
        "# PROD\nHost web\n  HostName web.example\n  User deploy\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\n  User root\nHost *\n  StrictHostKeyChecking no\n",
    )
}

/// The sidebar shows the **bookmarks** and nothing else — the decision.
///
/// This is the whole of the change, and it is a claim about the **number of
/// rows**: a person with 81 hosts in the config sees none of them until they
/// import one.
#[test]
fn the_bookmarks_source_shows_only_the_bookmarks() {
    let (_d, ssh) = scratch();
    let cfg = a_config_with_five(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &a_bookmarks_file(&[("only-a-bookmark", "10.9.9.9", "svc", 22)]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::Bookmarks);
    assert_eq!(
        aliases(&b),
        vec!["only-a-bookmark"],
        "the config's hosts are not in the sidebar: the person chooses them"
    );
}

/// The old tree is one switch away, and it is **unchanged**.
///
/// The claim is that the `bookmarks+config` source is the tree and not a new
/// one: the same three hosts, in the same order, in the same groups.
#[test]
fn the_bookmarks_and_config_source_is_the_tree_of_2026_10_19() {
    let (_d, ssh) = scratch();
    let cfg = a_config_with_five(&ssh);
    let marks = ssh.join("bookmarks.toml");

    let b = host_browser(&cfg, &marks, SidebarSource::BookmarksAndConfig);
    assert_eq!(aliases(&b), vec!["web", "db", "k3s-1"]);
    let labels: Vec<&str> = b.groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(labels, vec!["PROD", "DEV"]);
}

/// An imported bookmark shows the **config's** values, because it copies none.
///
/// The bookmark sets no value of its own, so the row's stack is
/// `default → ssh_config` and the effective values are the config's. A copy
/// would have gone stale the moment the config changed — and nobody would have
/// known it went stale.
#[test]
fn an_imported_bookmark_shows_the_configs_values_and_not_its_own() {
    let (_d, ssh) = scratch();
    let cfg = a_config_with_five(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &an_imported_bookmarks_file(&[("web", Some("PROD"))]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::Bookmarks);
    let web = find(&b, "web");
    assert_eq!(
        web.layers.effective(Attribute::Hostname),
        Some("web.example"),
        "the config's hostname is in force: {web:?}"
    );
    assert_eq!(web.layers.effective(Attribute::User), Some("deploy"));
    assert_eq!(web.layers.effective(Attribute::Port), Some("22"));
    assert!(
        web.layers.of(Attribute::User).len() == 2,
        "two layers — the default and the config's — and no third one from the \
         bookmark, because the bookmark sets no user: {web:?}"
    );
    assert!(
        web.resolved.is_some(),
        "the config's resolution travels with the row, so the front end does not \
         have to resolve it a second time"
    );
}

/// A bookmark that sets a value of its own still **overrides** the config.
///
/// The rule is "a layer for every attribute the bookmark sets" — so a bookmark
/// with a hostname and no user does not override the config's user with an
/// empty string.
#[test]
fn a_bookmark_that_sets_a_value_overrides_only_that_value() {
    let (_d, ssh) = scratch();
    let cfg = a_config_with_five(&ssh);
    let mut text = a_bookmarks_file(&[("web", "web.example", "svc", 22)]);
    // The bookmark sets no user: the empty string is "not set".
    text = text.replace("user = \"svc\"", "user = \"\"");
    let marks = write(&ssh, "bookmarks.toml", &text);

    let b = host_browser(&cfg, &marks, SidebarSource::Bookmarks);
    let web = find(&b, "web");
    assert_eq!(
        web.layers.effective(Attribute::User),
        Some("deploy"),
        "the config's user is still in force: {web:?}"
    );
    assert_eq!(
        web.layers.effective(Attribute::Hostname),
        Some("web.example")
    );
}

/// The bookmarks are grouped by **their own** group, not by the config's.
///
/// The group is what the person chose — and the import fills it with the
/// config's group, so an imported host lands where it was.
#[test]
fn the_bookmarks_source_groups_the_bookmarks_by_their_own_group() {
    let (_d, ssh) = scratch();
    let cfg = a_config_with_five(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &an_imported_bookmarks_file(&[("web", Some("PROD")), ("db", Some("PROD"))]),
    );

    let b = host_browser(&cfg, &marks, SidebarSource::Bookmarks);
    let labels: Vec<&str> = b.groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["PROD"],
        "one group, and it is the bookmark's own: {labels:?}"
    );
    assert_eq!(b.groups[0].hosts.len(), 2);
}

/// A bookmark with no group of its own lands in the `Bookmarks` row — in
/// **both** sources.
///
/// The bookmark's name is one the config does **not** have, so it is a
/// bookmark-only row in both trees: a bookmark whose name **is** a config host
/// merges into that host's row, and that is the rule.
#[test]
fn a_bookmark_with_no_group_lands_in_the_bookmarks_row_in_both_sources() {
    let (_d, ssh) = scratch();
    let cfg = a_config_with_five(&ssh);
    let marks = write(
        &ssh,
        "bookmarks.toml",
        &an_imported_bookmarks_file(&[("not-in-the-config", None)]),
    );

    for source in [SidebarSource::Bookmarks, SidebarSource::BookmarksAndConfig] {
        let b = host_browser(&cfg, &marks, source);
        let labels: Vec<&str> = b.groups.iter().map(|g| g.label.as_str()).collect();
        assert!(
            labels.contains(&"Bookmarks"),
            "the `Bookmarks` row has to be there in {source:?}: {labels:?}"
        );
    }
}

/// The two names of the setting, and the way they are read.
///
/// The **same list** in the schema and in the code — the fault
/// `themes::ALL_THEME_NAMES` exists to prevent, and the reason
/// `ci/check-named-keys.py` cannot catch it.
#[test]
fn the_sidebar_source_names_are_one_list() {
    assert_eq!(SidebarSource::ALL, &["bookmarks", "bookmarks+config"]);
    for name in SidebarSource::ALL {
        let parsed = SidebarSource::parse(name).expect("every name parses");
        assert_eq!(parsed.as_str(), *name);
    }
    assert_eq!(SidebarSource::parse("nonsense"), None);
    assert_eq!(SidebarSource::default(), SidebarSource::Bookmarks);
}

/// The source out of the settings — and the schema's default when the file
/// names something else.
#[test]
fn the_source_is_read_out_of_the_settings() {
    let s = emuterra_session::Settings::default();
    assert_eq!(
        emuterra_session::hosts::source_from_settings(&s),
        SidebarSource::Bookmarks,
        "the default is the bookmarks, not the config's hosts"
    );
}

/// The row of **one** alias is the row the browser lists for it.
///
/// ## Why this is a test
///
/// Because `host_entry_with` is the door the command line's `show` uses to
/// answer "which key does this host use" — and it answers it **without**
/// building the browser, because the browser resolves **every** host of the
/// config and a resolution is a walk of the whole config.
///
/// The two doors must answer the same, and the only way to know that is to
/// ask both: the browser's row and the single alias's row are compared, key
/// by key, for the shapes that differ — a config host, a bookmark over it, a
/// bookmark of its own, and a bookmark that stands over **another** config
/// host.
#[test]
fn the_row_of_one_alias_is_the_row_the_browser_lists() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let marks = ssh.join("bookmarks.toml");
    std::fs::write(
        &marks,
        a_bookmarks_file(&[
            // A bookmark **over** the config host `web` — its own name.
            ("web", "web.example", "deploy", 22),
            // A bookmark of its own, over the config host `db`.
            ("db-alias", "db.example", "reader", 2222),
        ]),
    )
    .unwrap();

    let opts = emuterra_sshconf::ResolveOpts::new(&ssh);
    let parsed = emuterra_sshconf::IncludeLoader::parse(&cfg).0;
    let report = parsed.scan_all(&opts);
    let config = emuterra_session::hosts::ConfigInHand {
        path: &cfg,
        parsed: &parsed,
        opts: &opts,
        report: &report,
    };

    let browser = emuterra_session::hosts::host_browser_with(
        &cfg,
        &parsed,
        &opts,
        &marks,
        SidebarSource::BookmarksAndConfig,
    );

    for alias in ["web", "db", "k3s-1", "db-alias", "no-such-host"] {
        let one = emuterra_session::hosts::host_entry_with(
            &config,
            &marks,
            SidebarSource::BookmarksAndConfig,
            alias,
        );
        let listed = browser
            .groups
            .iter()
            .flat_map(|g| g.hosts.iter())
            .find(|h| h.alias == alias);
        match (one, listed) {
            (None, None) => {}
            (Some(one), Some(listed)) => assert_eq!(
                one, *listed,
                "the row of {alias} is not the row the browser lists"
            ),
            (one, listed) => panic!(
                "{alias}: the single alias found {:?} and the browser found {:?}",
                one.is_some(),
                listed.is_some()
            ),
        }
    }
}
