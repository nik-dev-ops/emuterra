//! The import: the config's hosts as candidates, and one bookmark per
//! chosen alias.
//!
//! ## What is claimed here
//!
//! * the candidates are the **concrete** aliases and nothing else;
//! * a candidate knows the **file and line** it comes from, and the group;
//! * the import writes **no copied values** — the config stays the source;
//! * the import is **idempotent**: the second run writes nothing at all, so
//!   the file stays byte for byte what it was;
//! * an alias that is not a host of the config is a **typed** fault, not a
//!   message.

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::import::{covering_bookmarks, import, import_candidates};
use emuterra_session::ConfigError;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn write(dir: &Path, rel: &str, content: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().expect("every fixture has a parent")).unwrap();
    std::fs::write(&p, content).unwrap();
    p
}

fn scratch() -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    (d, ssh)
}

/// The config of the import's tests: three hosts in two groups, and the
/// catch-all every real config ends with.
fn a_config(ssh: &Path) -> PathBuf {
    write(
        ssh,
        "config",
        "# PROD\nHost web\n  HostName web.example\n  User deploy\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\n  User root\nHost *\n  StrictHostKeyChecking no\n",
    )
}

fn a_store(ssh: &Path) -> BookmarkStore {
    BookmarkStore::with_settings(ssh.join("bookmarks.toml"), ssh.join("settings.toml"))
}

/// The candidates are the **concrete** aliases, and the catch-all is not one.
#[test]
fn the_candidates_are_the_concrete_aliases_only() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);

    let c = import_candidates(&cfg, &ssh.join("bookmarks.toml"));
    let aliases: Vec<&str> = c.iter().map(|x| x.alias.as_str()).collect();
    assert_eq!(
        aliases,
        vec!["web", "db", "k3s-1"],
        "`Host *` is a pattern, not a host a person can open"
    );
}

/// A candidate knows **where** it comes from — the `file:line` the person has to
/// open to change the host.
#[test]
fn a_candidate_names_the_file_and_the_line_it_comes_from() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);

    let c = import_candidates(&cfg, &ssh.join("bookmarks.toml"));
    let web = c.iter().find(|x| x.alias == "web").expect("`web`");
    assert_eq!(web.file, cfg);
    assert_eq!(web.line, 2, "the `Host web` line, 1-based");
    assert_eq!(web.origin(), format!("{}:2", cfg.display()));
    assert_eq!(web.group.as_deref(), Some("PROD"));
    assert_eq!(web.hostname, "web.example");
    assert_eq!(web.user, "deploy");
    assert_eq!(web.port, 22);
}

/// The checklist offers an alias the config names **twice** **once**.
///
/// OpenSSH merges the blocks that name the same alias and the **first
/// obtained** value wins, so the alias is one host: a checklist that offers it
/// twice offers one host twice.
#[test]
fn the_checklist_offers_an_alias_the_config_names_twice_once() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "# FIRST\nHost wsl\n  HostName 192.0.2.10\n  User root\n  Port 22\n# SECOND\nHost wsl\n  HostName 198.51.100.10\n  User someone\n  Port 2222\n",
    );

    let c = import_candidates(&cfg, &ssh.join("bookmarks.toml"));
    let aliases: Vec<&str> = c.iter().map(|x| x.alias.as_str()).collect();
    assert_eq!(
        aliases,
        vec!["wsl"],
        "one row per alias, not one row per `Host` block"
    );
    let wsl = &c[0];
    assert_eq!(wsl.hostname, "192.0.2.10", "the first obtained host name");
    assert_eq!(wsl.user, "root", "the first obtained user");
    assert_eq!(wsl.port, 22, "the first obtained port");
    assert_eq!(
        wsl.group.as_deref(),
        Some("FIRST"),
        "the first block's group"
    );
    assert_eq!(wsl.line, 2, "the first block's `Host` line");
}

/// Importing an alias the config names twice writes **one** bookmark, and the
/// bookmark points at the alias — so the values it shows are the config's
/// **first obtained** ones.
#[test]
fn importing_an_alias_the_config_names_twice_writes_one_bookmark() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "# FIRST\nHost wsl\n  HostName 192.0.2.10\n  User root\n  Port 22\n# SECOND\nHost wsl\n  HostName 198.51.100.10\n  User someone\n  Port 2222\n",
    );
    let store = a_store(&ssh);

    let created = import(&store, &cfg, &["wsl".to_string()], None).expect("the import passes");
    assert_eq!(created.len(), 1, "one bookmark for one alias");

    let all = store.load().expect("the store reads");
    assert_eq!(all.len(), 1, "and only that one in the store");
    assert_eq!(all[0].name, "wsl");
    assert_eq!(
        all[0].alias.as_deref(),
        Some("wsl"),
        "it points at the config"
    );
    assert!(
        all[0].is_alias_only(),
        "the values stay in the config, so the first obtained ones are in force"
    );
}

/// The group of a host **without** a column-0 comment is nothing, not
/// `Ungrouped` — the import writes the group into the bookmark, and a
/// synthetic bucket is not a group a person chose.
#[test]
fn a_candidate_without_a_group_has_none() {
    let (_d, ssh) = scratch();
    let cfg = write(&ssh, "config", "Host plain\n  HostName plain.example\n");

    let c = import_candidates(&cfg, &ssh.join("bookmarks.toml"));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].group, None);
}

/// Two of five config aliases give **two** bookmarks — and the other three are
/// not in the store.
///
/// The number is the whole claim: the sidebar shows what was imported and
/// nothing else.
#[test]
fn two_of_the_config_aliases_give_two_bookmarks() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);

    let created = import(&store, &cfg, &["web".to_string(), "db".to_string()], None)
        .expect("the import passes");

    assert_eq!(created.len(), 2);
    let all = store.load().expect("the store reads");
    let names: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["web", "db"], "and only those two");
}

/// The imported bookmark copies **nothing**: the config stays the source of the
/// values it sets.
#[test]
fn an_imported_bookmark_carries_no_values_of_its_own() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);

    import(&store, &cfg, &["web".to_string()], None).expect("the import passes");

    let all = store.load().expect("the store reads");
    let web = &all[0];
    assert_eq!(web.alias.as_deref(), Some("web"), "it points at the config");
    assert!(web.hostname.is_empty(), "no hostname was copied");
    assert!(web.user.is_empty(), "no user was copied");
    assert_eq!(web.port, 0, "no port was copied");
    assert!(
        web.is_alias_only(),
        "and that is the shape the window reads as \"the config's values\""
    );
}

/// The group is the **config's** column-0 group, unless one is given.
#[test]
fn the_group_is_the_configs_own_group_unless_one_is_given() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);

    import(&store, &cfg, &["web".to_string()], None).expect("the import passes");
    let all = store.load().expect("the store reads");
    assert_eq!(all[0].group.as_deref(), Some("PROD"));

    let other = tempfile::tempdir().unwrap();
    let ssh2 = other.path().join(".ssh");
    std::fs::create_dir_all(&ssh2).unwrap();
    let cfg2 = a_config(&ssh2);
    let store2 = a_store(&ssh2);
    import(&store2, &cfg2, &["web".to_string()], Some("MINE")).expect("the import passes");
    let all2 = store2.load().expect("the store reads");
    assert_eq!(
        all2[0].group.as_deref(),
        Some("MINE"),
        "the group the person asked for wins"
    );
}

/// Importing again changes **nothing** — and the claim is made on the
/// **bytes**, because "the second import did not add a row" is a weaker claim
/// than "the file is what it was".
#[test]
fn importing_again_changes_nothing() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);

    import(&store, &cfg, &["web".to_string()], None).expect("the first import");
    let first = std::fs::read(&store.path).expect("the file is there");

    let created = import(&store, &cfg, &["web".to_string()], None).expect("the second import");
    assert!(
        created.is_empty(),
        "the alias was already imported, so nothing was created: {created:?}"
    );
    let second = std::fs::read(&store.path).expect("the file is there");
    assert_eq!(
        first, second,
        "the file has to be byte for byte what it was — a second import that \
         rewrites the file is a second import that can lose something"
    );
}

/// A candidate that is already imported is **marked**, so the checklist of
/// can leave it out.
#[test]
fn an_imported_candidate_is_marked_as_imported() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);
    import(&store, &cfg, &["web".to_string()], None).expect("the import passes");

    let c = import_candidates(&cfg, &store.path);
    let web = c.iter().find(|x| x.alias == "web").expect("`web`");
    assert!(web.imported);
    let db = c.iter().find(|x| x.alias == "db").expect("`db`");
    assert!(!db.imported, "the other one is not");
}

/// An alias that is not a host of the config is a **typed** fault.
///
/// The type and not the message: the CLI's exit code for it is 2 (a usage
/// fault) and for a store that cannot be written it is 8, and a command that
/// tells them apart by reading English is a command whose contract is English.
#[test]
fn an_unknown_alias_is_a_typed_fault() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);

    let e = import(&store, &cfg, &["nope".to_string()], None).unwrap_err();
    assert!(
        matches!(&e, ConfigError::UnknownAlias { alias } if alias == "nope"),
        "the fault has to name the alias and be a fault of its own: {e:?}"
    );
    assert!(
        !store.path.exists(),
        "and nothing was written: the fault came before the first write"
    );
}

/// A candidate in an **included** file names **that** file.
///
/// The whole point of the `file` on a candidate: a config that `Include`s seven
/// files has most of its hosts in the included ones, and a program that says
/// "this host is in `~/.ssh/config`" sends the reader to the wrong file.
#[test]
fn a_candidate_in_an_included_file_names_that_file() {
    let (_d, ssh) = scratch();
    let cfg = write(
        &ssh,
        "config",
        "Include other\nHost main\n  HostName main.example\n",
    );
    write(
        &ssh,
        "other",
        "# PROD\nHost included\n  HostName included.example\n",
    );

    let c = import_candidates(&cfg, &ssh.join("bookmarks.toml"));
    let included = c
        .iter()
        .find(|x| x.alias == "included")
        .expect("`included`");
    assert_eq!(
        included.file,
        ssh.join("other"),
        "the file the `Host` line is really in"
    );
    assert_eq!(included.group.as_deref(), Some("PROD"));
}

/// A bookmark that points at a config host **by its alias** covers that host,
/// whatever the bookmark is called.
///
/// The import writes a bookmark whose `name` **is** the alias, so the two tests
/// of "does a bookmark cover this host" agreed with each other by accident. A
/// bookmark made by hand — *New…* in the window, or an edit of the file — usually
/// has a name of its own and only the `alias` pointing at the config. `is_covered`
/// and `covering_bookmarks` accepted either, and [`bookmark_covers`] is now the
/// one place that rule lives, because the window's host manager asked the same
/// question and answered it by the **name** alone: the same host appeared twice,
/// once as the config's row and once as the person's own.
#[test]
fn a_bookmark_that_points_at_a_host_by_alias_covers_it() {
    let (_d, ssh) = scratch();
    let cfg = a_config(&ssh);
    let store = a_store(&ssh);
    store
        .upsert(Bookmark {
            name: "the-prod-box".to_string(),
            alias: Some("web".to_string()),
            ..Default::default()
        })
        .expect("the bookmark is written");

    let c = import_candidates(&cfg, &store.path);
    let web = c.iter().find(|x| x.alias == "web").expect("`web`");
    assert!(
        web.imported,
        "a bookmark whose alias names the host covers it, under any name"
    );
    assert!(!c.iter().find(|x| x.alias == "db").expect("`db`").imported);

    let saved = store.load().expect("the store reads");
    let covering = covering_bookmarks(&saved, "web");
    assert_eq!(
        covering.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        ["the-prod-box"],
        "the covering test names the bookmark that covers it"
    );
}
