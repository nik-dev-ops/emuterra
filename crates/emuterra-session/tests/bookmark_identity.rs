//! **The bookmark's `IdentityFile` override** — the one place a rotated key is
//! recorded.
//!
//! ## Why the override is in the bookmark
//!
//! That is why the field exists and why it is a field and not a passthrough
//! key — a passthrough key could be carried from one version to the next but
//! not *written* by one.
//!
//! ## What is proved here
//!
//! 1. The override **survives** a write and a read: the store round-trips it.
//! 2. The override **replaces** the config's `IdentityFile`, and with it
//!    `IdentitiesOnly` — because an override that says "**this** key" and a
//!    client that also offers the agent and the rest of `~/.ssh` would offer
//!    the old key too, which is the key the rotation retired.
//! 3. A bookmark **without** an override changes nothing: the config's keys
//!    stay the config's keys.

use std::path::PathBuf;

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::hosts::apply_identity_override;

fn store_of(dir: &std::path::Path) -> BookmarkStore {
    BookmarkStore::with_settings(dir.join("bookmarks.toml"), dir.join("settings.toml"))
}

/// A resolution of a host whose config names a key.
///
/// The resolution comes out of the **parser**, and not out of a literal: the
/// claim is about a host the program really resolves, and a hand-written
/// `ResolvedHost` would be a second implementation of the resolution.
fn resolved(dir: &std::path::Path) -> emuterra_sshconf::ResolvedHost {
    let config = dir.join("config");
    std::fs::write(
        &config,
        "Host loopback\n    HostName 192.0.2.10\n    User tester\n    \
         IdentityFile ~/.ssh/id_ed25519\n",
    )
    .expect("the config is written");
    let parsed = emuterra_sshconf::IncludeLoader::parse(&config).0;
    let opts = emuterra_sshconf::ResolveOpts::new(dir);
    emuterra_sshconf::resolve_with(&parsed, "loopback", &opts)
}

/// The override survives a write and a read.
#[test]
fn the_identity_file_survives_the_store() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = store_of(dir.path());

    store
        .upsert(Bookmark {
            name: "loopback".to_string(),
            alias: Some("loopback".to_string()),
            identity_file: Some("~/.ssh/loopback_ed25519_2026-10-20".to_string()),
            ..Default::default()
        })
        .expect("the bookmark is written");

    let read = store.load().expect("the bookmarks");
    let bookmark = read
        .iter()
        .find(|b| b.name == "loopback")
        .expect("the bookmark is there");
    assert_eq!(
        bookmark.identity_file(),
        Some("~/.ssh/loopback_ed25519_2026-10-20"),
        "the override is what was written"
    );
}

/// The override replaces the config's key — and `IdentitiesOnly` with it.
#[test]
fn the_override_replaces_the_config_key() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut host = resolved(dir.path());
    assert_eq!(
        host.identity_files,
        vec!["~/.ssh/id_ed25519".to_string()],
        "the config names the key the rotation is about to replace"
    );
    let bookmark = Bookmark {
        name: "loopback".to_string(),
        alias: Some("loopback".to_string()),
        identity_file: Some("~/.ssh/loopback_ed25519_2026-10-20".to_string()),
        ..Default::default()
    };

    apply_identity_override(&mut host, &bookmark);

    assert_eq!(
        host.identity_files,
        vec!["~/.ssh/loopback_ed25519_2026-10-20".to_string()],
        "the bookmark's key is the host's key"
    );
    assert!(
        host.identities_only,
        "only that key is offered — the old one is not, and the agent is not"
    );
}

/// A bookmark **without** an override changes nothing.
#[test]
fn a_bookmark_without_an_override_changes_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut host = resolved(dir.path());
    let before: Vec<String> = host.identity_files.clone();

    apply_identity_override(&mut host, &Bookmark::default());
    apply_identity_override(
        &mut host,
        &Bookmark {
            name: "empty".to_string(),
            identity_file: Some("   ".to_string()),
            ..Default::default()
        },
    );

    assert_eq!(
        host.identity_files, before,
        "the config's keys are the config's keys"
    );
    assert!(!host.identities_only, "and nothing else was changed");
}

/// The path is stored as the person would write it.
#[test]
fn the_path_is_stored_as_it_was_written() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = store_of(dir.path());
    let path = PathBuf::from("~/.ssh/loopback_ed25519_2026-10-20");

    store
        .upsert(Bookmark {
            name: "loopback".to_string(),
            identity_file: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        })
        .expect("the bookmark is written");

    let read = store.load().expect("the bookmarks");
    assert_eq!(
        read[0].identity_file.as_deref(),
        Some("~/.ssh/loopback_ed25519_2026-10-20"),
        "the file says what the person put in it"
    );
}
