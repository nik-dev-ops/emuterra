//! **The name a person types** — a bookmark, an alias, or an address written
//! out.
//!
//! ## What is claimed here
//!
//! * a **bookmark** whose name differs from its hostname dials the **hostname**
//!   — the sidebar's rows are bookmarks, and a bookmark named `lab` that says
//!   `192.0.2.10` used to dial a host called `lab`;
//! * a **pointer** bookmark — the shape the import writes, which carries no
//!   values of its own — keeps resolving through the config alias it names;
//! * a **config alias** is the target it has always been;
//! * an **address** written out (`user@host[:port]`) becomes a host, a user and
//!   a port, and the user and the port are the ones that win;
//! * a name that is **none** of the three is refused **with a sentence**, and
//!   not with a connect that fails later;
//! * a **plain word** is a name and not an address — otherwise every typo would
//!   become a connect to a host called after the typo.
//!
//! ## The addresses are RFC 5737's
//!
//! `192.0.2.0/24` is the documentation range, and the host names are the
//! examples the rest of this repository uses (`web-1`, `db-1`). No real host
//! name and no real address is written here — the check that proves it is
//! `crates/emuterra-secrets/tests/no_real_hosts.rs`, and it runs at the merge.

use emuterra_core::target::{target_for, ConfigTargetResolver, TargetOrigin, TargetResolver};
use emuterra_core::{resolve_host, resolve_target, ConnectTarget};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

// -- the fixtures -------------------------------------------------------------

/// Writes a file under the directory and hands back its path.
fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, content).expect("the fixture is written");
    path
}

/// The SSH config: two hosts and the catch-all every real config ends with.
///
/// `lab` is there **on purpose**: the config says a `Host lab` block exists,
/// so a bookmark named `lab` has a config host under its own name, and the
/// bookmark's own values have to win over that block's.
fn a_config(dir: &Path) -> PathBuf {
    write(
        dir,
        "config",
        "Host lab\n  HostName 10.0.0.1\n  User config-user\n  Port 2200\n\
         Host web-1\n  HostName web-1.example.com\n  User deploy\n\
         Host *\n  StrictHostKeyChecking no\n",
    )
}

/// The bookmarks: one that carries values and one that is a **pointer**.
fn a_bookmarks(dir: &Path) -> PathBuf {
    write(
        dir,
        "bookmarks.toml",
        "schema = 1\n\
         \n\
         [[bookmark]]\n\
         name = \"lab\"\n\
         hostname = \"192.0.2.10\"\n\
         port = 2222\n\
         user = \"deploy\"\n\
         proxy_jump = \"relay@jump.example:2200,backup.example\"\n\
         auth = { mode = \"\", remember = false }\n\
         legacy_algorithms = false\n\
         note = \"\"\n\
         tags = []\n\
         tunnels = []\n\
         \n\
         [[bookmark]]\n\
         name = \"My web\"\n\
         alias = \"web-1\"\n\
         hostname = \"\"\n\
         port = 0\n\
         user = \"\"\n\
         auth = { mode = \"\", remember = false }\n\
         legacy_algorithms = false\n\
         note = \"\"\n\
         tags = []\n\
         tunnels = []\n",
    )
}

/// A directory with the config and the bookmarks in it.
fn a_fixture() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = a_config(dir.path());
    let bookmarks = a_bookmarks(dir.path());
    (dir, config, bookmarks)
}

// -- the tests ----------------------------------------------------------------

/// A bookmark whose **name** differs from its **hostname** dials the hostname.
///
/// Without the **bookmark lookup**,
/// `lab` is an unknown name, the address rule refuses it (a plain word is
/// not an address), and this test is red.
#[test]
fn a_bookmark_whose_name_differs_from_its_hostname_dials_the_hostname() {
    let (_dir, config, bookmarks) = a_fixture();

    let choice = target_for("lab", &config, Some(&bookmarks)).expect("the bookmark is found");

    // The resolution is what the connect dials — and it is asserted **first**,
    // because it is the claim: a dropped bookmark lookup has to fail **here**
    // and not on a detail.
    let host = resolve_target(&choice.target, &config);
    assert_eq!(
        host.hostname, "192.0.2.10",
        "the bookmark's **hostname** — not its name, and not the config's `10.0.0.1`"
    );
    assert_eq!(host.user, "deploy", "and the bookmark's own user");
    assert_eq!(host.port, 2222, "and the bookmark's own port");
    assert_eq!(
        host.proxy_jump
            .iter()
            .map(emuterra_sshconf::resolve::JumpHop::label)
            .collect::<Vec<_>>(),
        ["relay@jump.example:2200", "backup.example"],
        "the saved bookmark's ProxyJump chain is resolved with its host"
    );

    assert_eq!(
        choice.origin,
        TargetOrigin::Bookmark,
        "the name is the person's own bookmark"
    );
    assert_eq!(
        choice.target.name, "lab",
        "the **name** stays the bookmark's name: it is what the tab is titled with \
         and what the host's own bookmark is looked up by"
    );
}

/// A **pointer** bookmark — the shape the import writes — resolves through the
/// config alias it names.
///
/// The values stay in `~/.ssh/config`: the bookmark says "this host, in this
/// group", and the config is the source of the values it sets.
#[test]
fn a_pointer_bookmark_resolves_through_the_config_alias() {
    let (_dir, config, bookmarks) = a_fixture();

    let choice = target_for("My web", &config, Some(&bookmarks)).expect("the bookmark is found");
    assert_eq!(choice.origin, TargetOrigin::Bookmark);
    assert_eq!(
        choice.target.name, "web-1",
        "the alias the bookmark points at — the values are the config's"
    );
    assert!(
        choice.target.command_line.is_empty(),
        "and nothing is overridden: {:?}",
        choice.target.command_line
    );

    let host = resolve_target(&choice.target, &config);
    assert_eq!(
        host.hostname, "web-1.example.com",
        "the **config's** host name, which is what a pointer means"
    );
    assert_eq!(host.user, "deploy");
}

/// A config alias is the target it has always been — the same name and nothing
/// overridden.
#[test]
fn a_config_alias_is_the_target_it_has_always_been() {
    let (_dir, config, bookmarks) = a_fixture();

    let choice = target_for("web-1", &config, Some(&bookmarks)).expect("the alias is found");
    assert_eq!(choice.origin, TargetOrigin::ConfigAlias);
    assert_eq!(choice.target, ConnectTarget::named("web-1"));

    let host = resolve_target(&choice.target, &config);
    assert_eq!(host.hostname, "web-1.example.com");
    assert_eq!(host.user, "deploy");
}

/// An address written out becomes a host, a user and a port.
///
/// The user and the port are the target's **own** fields, so they go through
/// the command-line layer and win over the config's values for the same host
/// — which is what "the person typed it" means.
#[test]
fn an_address_carries_its_user_and_its_port() {
    let (_dir, config, bookmarks) = a_fixture();

    let choice =
        target_for("root@192.0.2.10:2222", &config, Some(&bookmarks)).expect("the address is read");
    assert_eq!(choice.origin, TargetOrigin::Address);
    assert_eq!(
        choice.target.name, "192.0.2.10",
        "the **host** is the name: OpenSSH matches the `Host` patterns of the config \
         against the host part, not against the whole text"
    );
    assert_eq!(choice.target.user.as_deref(), Some("root"));
    assert_eq!(choice.target.port, Some(2222));

    let host = resolve_target(&choice.target, &config);
    assert_eq!(host.hostname, "192.0.2.10");
    assert_eq!(host.user, "root", "the user that was typed");
    assert_eq!(host.port, 2222, "and the port that was typed");
}

/// An address **without** a user keeps the config's user.
///
/// The port is the only thing that was given, so the user is the config's —
/// and a user of `root` that nobody typed is a user the program invented.
#[test]
fn an_address_without_a_user_keeps_the_config_user() {
    let (_dir, config, bookmarks) = a_fixture();

    let choice = target_for("web-1.example.com:2222", &config, Some(&bookmarks))
        .expect("the address is read");
    assert_eq!(choice.origin, TargetOrigin::Address);
    assert_eq!(choice.target.user, None, "no user was typed");
    assert_eq!(choice.target.port, Some(2222));
}

/// A name that is **nothing** is refused with a sentence.
///
/// The refusal is the point: the person typed something, and the program has to
/// say what it did not understand — and to say it **before** a connection is
/// attempted.
#[test]
fn a_name_that_is_nothing_is_refused_with_a_sentence() {
    let (_dir, config, bookmarks) = a_fixture();

    let refusal = target_for("no-such-host", &config, Some(&bookmarks))
        .expect_err("the name is nothing at all");
    assert!(
        refusal.contains("no-such-host"),
        "the refusal names what was typed: {refusal}"
    );
    assert!(
        refusal.contains("user@host"),
        "and it says how a host is written: {refusal}"
    );
}

/// A **plain word** is a name and not an address.
///
/// `parse_jump_hop` accepts any word as a host name, so a function that read
/// every word as an address would make the refusal unreachable: every typo
/// would become a connect to a host called after the typo.
#[test]
fn a_plain_word_is_a_name_and_not_an_address() {
    let (_dir, config, bookmarks) = a_fixture();

    let refusal = target_for("web-2", &config, Some(&bookmarks))
        .expect_err("a word with no dot is not an address");
    assert!(
        refusal.contains("not an address"),
        "the refusal says what it was not: {refusal}"
    );
}

/// An empty name is refused too — there is nothing to dial.
#[test]
fn an_empty_name_is_refused() {
    let (_dir, config, bookmarks) = a_fixture();

    let refusal = target_for("   ", &config, Some(&bookmarks))
        .expect_err("there is no host in an empty name");
    assert!(
        refusal.contains("no host"),
        "the refusal says what is missing: {refusal}"
    );
}

// -- one resolution for every path that dials a host ---------------------------

/// A bookmark-only host: a bookmark and **no** `Host` block in the config.
fn a_bookmark_only_fixture() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = write(dir.path(), "config", "Host *\n  StrictHostKeyChecking no\n");
    let bookmarks = write(
        dir.path(),
        "bookmarks.toml",
        "schema = 1\n\
         \n\
         [[bookmark]]\n\
         name = \"intra-docker-dev\"\n\
         hostname = \"192.0.2.44\"\n\
         port = 2201\n\
         user = \"deploy\"\n\
         auth = { mode = \"\", remember = false }\n\
         legacy_algorithms = false\n\
         note = \"\"\n\
         tags = []\n\
         tunnels = []\n",
    );
    (dir, config, bookmarks)
}

/// The key install, the key rotation and the server keys used to resolve the
/// **name** against the config alone, so a host that only a bookmark defines
/// was dialled as a DNS name ("No such host is known"). They now resolve the
/// way the terminal does.
#[test]
fn a_bookmark_only_host_resolves_to_its_address_for_the_key_paths() {
    let (_dir, config, bookmarks) = a_bookmark_only_fixture();

    let resolved = emuterra_core::resolve_host("intra-docker-dev", &config, Some(&bookmarks));

    assert_eq!(resolved.hostname, "192.0.2.44");
    assert_eq!(resolved.port, 2201);
    assert_eq!(resolved.user, "deploy");
}

/// The same answer as the terminal's: `target_for` then `resolve_target`.
#[test]
fn the_key_paths_resolve_exactly_as_the_terminal_does() {
    let (_dir, config, bookmarks) = a_fixture();
    for name in ["lab", "My web", "web-1"] {
        let choice = target_for(name, &config, Some(&bookmarks)).expect("a known name");
        let terminal = resolve_target(&choice.target, &config);
        let keys = emuterra_core::resolve_host(name, &config, Some(&bookmarks));
        assert_eq!(keys.hostname, terminal.hostname, "{name}");
        assert_eq!(keys.port, terminal.port, "{name}");
        assert_eq!(keys.user, terminal.user, "{name}");
    }
}

/// A host of the config that has no bookmark still resolves through the file.
#[test]
fn a_config_only_host_resolves_through_the_file() {
    let (_dir, config, bookmarks) = a_bookmark_only_fixture();
    std::fs::write(&config, "Host web-9\n  HostName 192.0.2.99\n  User ops\n").unwrap();

    let resolved = emuterra_core::resolve_host("web-9", &config, Some(&bookmarks));

    assert_eq!(resolved.hostname, "192.0.2.99");
    assert_eq!(resolved.user, "ops");
}

/// A bookmark that covers an alias is found by that alias too.
#[test]
fn a_bookmark_is_found_by_its_alias() {
    let (_dir, config, bookmarks) = a_fixture();

    let resolved = emuterra_core::resolve_host("web-1", &config, Some(&bookmarks));

    // The pointer bookmark keeps resolving through the config's `web-1`.
    assert_eq!(resolved.hostname, "web-1.example.com");
    assert_eq!(resolved.user, "deploy");
}

/// **A bookmark's host-key override wins over the config**: the config's `Host
/// *` says `StrictHostKeyChecking no`, the bookmark says `ask`, and the
/// connect's resolution — what the verifier and the host-key prompt are built
/// from — says `ask`, for a bookmark with values and for a pointer alike.
/// Without the override, the config's `no` stays.
#[test]
fn a_bookmarks_strict_host_key_checking_wins_over_the_config() {
    use emuterra_session::bookmarks::BookmarkStore;
    use emuterra_sshconf::StrictMode;
    let (_dir, config, bookmarks) = a_fixture();
    let store = BookmarkStore::new(bookmarks.clone());
    let all = store.load().expect("the bookmarks");

    for name in ["lab", "My web"] {
        let inherited = target_for(name, &config, Some(&bookmarks)).expect("found");
        assert_eq!(
            resolve_target(&inherited.target, &config).strict_host_key_checking,
            StrictMode::No,
            "{name}: no override, the config's `no`"
        );
    }

    for bookmark in all {
        let mut b = bookmark.clone();
        b.strict_host_key_checking = Some(StrictMode::Ask);
        store.upsert(b.clone()).expect("written");
        let choice = target_for(&b.name, &config, Some(&bookmarks)).expect("found");
        assert_eq!(
            resolve_target(&choice.target, &config).strict_host_key_checking,
            StrictMode::Ask,
            "{}: the bookmark's `ask` wins on the connect",
            b.name
        );
        let host = emuterra_core::resolve_bookmark(&b, &config);
        assert_eq!(host.strict_host_key_checking, StrictMode::Ask);
        let origin = host
            .origins
            .get("stricthostkeychecking")
            .expect("an origin");
        assert_eq!(
            origin.file,
            PathBuf::from(emuterra_core::target::BOOKMARK_SOURCE),
            "the origin says it came from the bookmark"
        );
        assert_eq!(origin.block, b.name);
    }
}

// -- the resolver of written names ---------------------------------------------

/// The resolver every command and the run on many hosts share: a saved host, an
/// address and a config alias each become the host they stand for, and what the
/// caller gave wins over the bookmark.
#[test]
fn the_resolver_reads_saved_hosts_and_written_addresses() {
    use emuterra_core::target::TargetResolver;
    let dir = TempDir::new().expect("a directory");
    let resolver = emuterra_core::ConfigTargetResolver::new(a_config(dir.path()))
        .with_saved_hosts(Some(a_bookmarks(dir.path())));
    let resolve = |target: &ConnectTarget| {
        let host = resolver.resolve(target).host;
        (host.hostname, host.user, host.port)
    };
    let expected = |host: &str, user: &str, port| (host.to_string(), user.to_string(), port);

    assert_eq!(
        resolve(&ConnectTarget::named("lab")),
        expected("192.0.2.10", "deploy", 2222)
    );
    assert_eq!(
        resolve(&ConnectTarget::named("web-1")),
        expected("web-1.example.com", "deploy", 22)
    );
    assert_eq!(
        resolve(&ConnectTarget::named("ops@192.0.2.20:2022")),
        expected("192.0.2.20", "ops", 2022)
    );

    let mut target = ConnectTarget::named("lab");
    target.user = Some("root".to_string());
    target
        .command_line
        .push(("Port".to_string(), "2022".to_string()));
    assert_eq!(resolve(&target), expected("192.0.2.10", "root", 2022));
}

/// `user@name[:port]` is that user (and port) on the saved host, for the
/// resolver, `resolve_host` and `target_for` alike.
#[test]
fn a_typed_user_and_port_apply_to_the_saved_host_of_that_name() {
    let (_dir, config, bookmarks) = a_fixture();
    for (typed, host, port, user) in [
        ("admin@lab", "192.0.2.10", 2222, "admin"),
        ("admin@lab:2022", "192.0.2.10", 2022, "admin"),
        ("lab:2022", "192.0.2.10", 2022, "deploy"),
        ("admin@My web", "web-1.example.com", 22, "admin"),
    ] {
        let choice = target_for(typed, &config, Some(&bookmarks)).expect(typed);
        let resolver = ConfigTargetResolver::new(&config).with_saved_hosts(Some(bookmarks.clone()));
        for (door, resolved) in [
            ("target_for", resolve_target(&choice.target, &config)),
            (
                "resolve_host",
                resolve_host(typed, &config, Some(&bookmarks)),
            ),
            (
                "resolver",
                resolver.resolve(&ConnectTarget::named(typed)).host,
            ),
        ] {
            assert_eq!(
                (
                    resolved.hostname.as_str(),
                    resolved.port,
                    resolved.user.as_str()
                ),
                (host, port, user),
                "{typed} through {door}"
            );
        }
    }
}

/// A saved host whose own name has an `@` is that host.
#[test]
fn a_saved_name_with_an_at_sign_wins_over_the_split() {
    let (dir, config, _) = a_fixture();
    let bookmarks = write(
        dir.path(),
        "at.toml",
        "schema = 1\n\n[[bookmark]]\nname = \"ops@lab\"\nhostname = \"192.0.2.30\"\nport = 0\n\
         user = \"own\"\nauth = { mode = \"\", remember = false }\nlegacy_algorithms = false\n\
         note = \"\"\ntags = []\ntunnels = []\n",
    );
    let resolved = resolve_host("ops@lab", &config, Some(&bookmarks));
    assert_eq!(
        (resolved.hostname.as_str(), resolved.user.as_str()),
        ("192.0.2.30", "own")
    );
}
