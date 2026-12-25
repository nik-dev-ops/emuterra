//! The **badges** of the session tree — the seven pictures of a host's facts.
//!
//! ## What this file proves
//!
//! * each badge comes from **its** fact, and from no other (a table, one
//!   fixture host per badge);
//! * the credential store is listed **once** per tree build — not once per row;
//!
//! ## Why the fixture hosts are named `web-1`, `db-1` and the like
//!
//! Because a real host name from a developer's own `~/.ssh/config` is not a
//! fixture: `crates/emuterra-secrets/tests/no_real_hosts.rs` fails the build on
//! one. The addresses are RFC 5737's (`192.0.2.0/24`).

use std::cell::Cell;

use emuterra_session::bookmarks::{Bookmark, BookmarkStore, TunnelSpec};
use emuterra_session::hosts::{
    badge_facts, badges, host_browser, tree_badges, Badge, BadgeFacts, SidebarSource, StoreIndex,
    StoreKeys,
};

/// A directory for the fixtures of one test.
fn dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("emuterra-badges-{tag}-"))
        .tempdir()
        .expect("a directory")
}

/// The fixture's `~/.ssh/config`.
///
/// Every host carries **one** fact, so that "this badge comes from this fact"
/// is a claim and not a coincidence.
const CONFIG: &str = "\
Host web-1
    HostName 192.0.2.10
    User root
    PreferredAuthentications password

Host db-1
    HostName 192.0.2.11
    User root
    ProxyJump web-1

Host legacy-1
    HostName 192.0.2.12
    User root
    KexAlgorithms diffie-hellman-group1-sha1

Host lax-1
    HostName 192.0.2.13
    User root
    StrictHostKeyChecking no

Host plain-1
    HostName 192.0.2.14
    User root
";

/// The config, written into `dir`, and the path of the bookmarks file beside it.
fn fixture(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let config = dir.join("config");
    std::fs::write(&config, CONFIG).expect("the config");
    (config, dir.join("bookmarks.toml"))
}

/// A bookmark with a **tunnel**, a **note**, a **tag** and the legacy flag.
fn bookmark_with_everything(name: &str) -> Bookmark {
    Bookmark {
        name: name.to_string(),
        hostname: "192.0.2.20".to_string(),
        user: "root".to_string(),
        port: 22,
        note: "the staging box".to_string(),
        tags: vec!["staging".to_string()],
        legacy_algorithms: true,
        tunnels: vec![TunnelSpec {
            name: "web".to_string(),
            kind: "local".to_string(),
            bind: "127.0.0.1".to_string(),
            local_port: 8080,
            remote_host: "127.0.0.1".to_string(),
            remote_port: 80,
            autostart: false,
            label: String::new(),
            exit_on_failure: false,
            gateway_ports: false,
            socks_user: String::new(),
            passthrough: Default::default(),
        }],
        ..Default::default()
    }
}

/// A store that **counts** how often it is asked for its keys.
struct CountingStore {
    keys: Vec<String>,
    listings: Cell<usize>,
}

impl CountingStore {
    fn new(keys: &[&str]) -> Self {
        Self {
            keys: keys.iter().map(|k| k.to_string()).collect(),
            listings: Cell::new(0),
        }
    }
}

impl StoreKeys for CountingStore {
    fn keys(&self) -> Vec<String> {
        self.listings.set(self.listings.get() + 1);
        self.keys.clone()
    }

    fn password_key(&self, user: &str, host: &str, port: u16) -> String {
        format!("v1/{user}@{host}:{port}")
    }
}

/// The badges of one host of the fixture config.
fn badges_of(alias: &str) -> Vec<Badge> {
    let d = dir("one");
    let (config, bookmarks) = fixture(d.path());
    let browser = host_browser(&config, &bookmarks, SidebarSource::BookmarksAndConfig);
    let store = CountingStore::new(&[]);
    let all = tree_badges(&browser, &store);
    all.get(alias).cloned().unwrap_or_default()
}

#[test]
fn each_badge_comes_from_its_fact() {
    // One fixture host per badge, and the host with **no** fact — the negative
    // case, so that "the badge comes from the fact" is checked both ways.
    let cases: [(&str, Vec<Badge>); 5] = [
        ("web-1", vec![Badge::PasswordOnly]),
        ("db-1", vec![Badge::ProxyJump]),
        ("legacy-1", vec![Badge::Legacy]),
        ("lax-1", vec![Badge::InsecureHostKey]),
        ("plain-1", vec![]),
    ];
    for (alias, expected) in cases {
        assert_eq!(
            badges_of(alias),
            expected,
            "{alias} has exactly the badges of its facts"
        );
    }
}

#[test]
fn a_bookmarks_own_facts_are_the_bookmarks_facts() {
    let d = dir("bookmark");
    let (config, bookmarks) = fixture(d.path());
    let store = BookmarkStore::with_settings(bookmarks.clone(), d.path().join("settings.toml"));
    store
        .upsert(bookmark_with_everything("app-1"))
        .expect("a bookmark");

    let browser = host_browser(&config, &bookmarks, SidebarSource::BookmarksAndConfig);
    let got = tree_badges(&browser, &CountingStore::new(&[]))
        .get("app-1")
        .cloned()
        .expect("the row");
    // The tunnels, the note and tags, and the bookmark's own legacy flag.
    assert!(got.contains(&Badge::Tunnels), "{got:?}");
    assert!(got.contains(&Badge::SftpNotes), "{got:?}");
    assert!(got.contains(&Badge::Legacy), "{got:?}");
}

#[test]
fn the_store_is_listed_once_per_tree_build() {
    let d = dir("once");
    let (config, bookmarks) = fixture(d.path());
    let browser = host_browser(&config, &bookmarks, SidebarSource::BookmarksAndConfig);
    let store = CountingStore::new(&[]);
    let all = tree_badges(&browser, &store);
    // Five hosts in the fixture, and the store was asked **once**.
    assert_eq!(all.len(), 5, "every host has a row: {all:?}");
    assert_eq!(
        store.listings.get(),
        1,
        "the store is listed once for the whole tree, not once per row"
    );
}

#[test]
fn a_saved_password_is_a_badge_only_when_the_store_holds_the_key() {
    let d = dir("saved");
    let (config, bookmarks) = fixture(d.path());
    let browser = host_browser(&config, &bookmarks, SidebarSource::BookmarksAndConfig);

    // The store holds the key of `web-1` (`v1/root@192.0.2.10:22`).
    let with = tree_badges(&browser, &CountingStore::new(&["v1/root@192.0.2.10:22"]));
    assert!(
        with.get("web-1")
            .expect("the row")
            .contains(&Badge::SavedPassword),
        "the store holds the key, so the badge is there: {:?}",
        with.get("web-1")
    );
    assert!(
        !with
            .get("db-1")
            .expect("the row")
            .contains(&Badge::SavedPassword),
        "the store does not hold that host's key: {:?}",
        with.get("db-1")
    );

    // And with an empty store there is no such badge anywhere.
    let without = tree_badges(&browser, &CountingStore::new(&[]));
    assert!(
        without.values().all(|b| !b.contains(&Badge::SavedPassword)),
        "a store that holds nothing gives no saved-password badge: {without:?}"
    );
}

#[test]
fn the_badges_come_out_in_a_fixed_order() {
    let facts = BadgeFacts {
        alias: "web-1".to_string(),
        password_only: true,
        legacy: true,
        tunnels: true,
        proxy_jump: true,
        sftp_notes: true,
        insecure_host_key: true,
        host_key_override: None,
        config_problem: true,
        password_key: Some("v1/root@192.0.2.10:22".to_string()),
    };
    let index = StoreIndex::from_keys(["v1/root@192.0.2.10:22".to_string()]);
    assert_eq!(
        badges(&facts, &index),
        vec![
            Badge::ConfigProblem,
            Badge::SavedPassword,
            Badge::PasswordOnly,
            Badge::Legacy,
            Badge::Tunnels,
            Badge::ProxyJump,
            Badge::SftpNotes,
            Badge::InsecureHostKey,
        ],
        "the documented order, and every badge of it"
    );
}

#[test]
fn every_badge_names_itself() {
    // The tooltip says what the badge means, so a picture of a fact is never
    // the only place the fact is written down.
    for badge in Badge::ALL {
        assert!(
            !badge.meaning().is_empty(),
            "{badge:?} has no sentence of its own"
        );
        assert!(
            !badge.use_name().is_empty(),
            "{badge:?} has no icon use of its own"
        );
        assert!(!badge.key().is_empty(), "{badge:?} has no name of its own");
    }
}

#[test]
fn a_fact_the_resolution_does_not_have_gives_no_badge() {
    // A host that is not in the config at all: no resolution, no facts.
    let facts = badge_facts("nowhere", None, None);
    assert!(!facts.password_only);
    assert!(!facts.legacy);
    assert!(!facts.tunnels);
    assert!(!facts.proxy_jump);
    assert!(!facts.sftp_notes);
    assert!(!facts.insecure_host_key);
    assert!(
        badges(&facts, &StoreIndex::empty()).is_empty(),
        "no facts, no badges"
    );
}

/// A host whose ssh-config block has errors carries the
/// config-problem badge, and its neighbours do not.
#[test]
fn a_host_whose_block_has_errors_carries_the_config_problem_badge() {
    let d = dir("broken");
    let config = d.path().join("config");
    std::fs::write(
        &config,
        "Host fine-1\n    HostName 192.0.2.30\n\nHost broken-1\n    HostName 192.0.2.31\n    Frobnicate yes\n",
    )
    .expect("the config");
    let browser = host_browser(
        &config,
        &d.path().join("bookmarks.toml"),
        SidebarSource::BookmarksAndConfig,
    );
    let all = tree_badges(&browser, &CountingStore::new(&[]));
    assert_eq!(all["broken-1"], vec![Badge::ConfigProblem], "{all:?}");
    assert!(all["fine-1"].is_empty(), "{all:?}");
}

/// **The bookmark's host-key override decides the ⚑ badge**: a bookmark over
/// the config's `lax-1` (`StrictHostKeyChecking no`) that says `ask` has no
/// badge, a bookmark over `plain-1` that says `no` has it, and a bookmark that
/// inherits keeps the config's answer.
#[test]
fn the_bookmarks_host_key_override_decides_the_insecure_badge() {
    use emuterra_sshconf::StrictMode;
    let d = dir("strict");
    let (config, bookmarks) = fixture(d.path());
    let store = BookmarkStore::with_settings(bookmarks.clone(), d.path().join("settings.toml"));
    let over = |name: &str, mode: Option<StrictMode>| Bookmark {
        name: name.to_string(),
        alias: Some(name.to_string()),
        strict_host_key_checking: mode,
        ..Bookmark::default()
    };
    store.upsert(over("lax-1", Some(StrictMode::Ask))).unwrap();
    store.upsert(over("plain-1", Some(StrictMode::No))).unwrap();
    store.upsert(over("db-1", None)).unwrap();

    let browser = host_browser(&config, &bookmarks, SidebarSource::BookmarksAndConfig);
    let all = tree_badges(&browser, &CountingStore::new(&[]));
    let has = |alias: &str| {
        all.get(alias)
            .expect("the row")
            .contains(&Badge::InsecureHostKey)
    };
    assert!(
        !has("lax-1"),
        "the bookmark's ask wins over the config's no"
    );
    assert!(
        has("plain-1"),
        "the bookmark's no wins over the config's ask"
    );
    assert!(
        !has("db-1"),
        "an inheriting bookmark keeps the config's answer"
    );

    let facts = badge_facts(
        "plain-1",
        None,
        Some(&over("plain-1", Some(StrictMode::No))),
    );
    assert!(
        facts.insecure_host_key,
        "a bookmark-only row has the badge too"
    );
    assert_eq!(facts.host_key_override, Some(StrictMode::No));
}
