//! `emt hosts --json` carries the **badges** of a host, and they are the
//! window's badges.
//!
//! ## The claim
//!
//! **The same list.** So the expectation here is computed with **the same
//! function** the window uses — over **the same fixture** — and the command's
//! own JSON has to be it.
//!
//! ## Why the fixture hosts are named `web-1` and the like
//!
//! Because a real host name from a developer's own `~/.ssh/config` is not a
//! fixture. The addresses are RFC 5737's (`192.0.2.0/24`).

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

/// The config the tests share: four hosts, one fact each.
fn a_config() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let config = d.path().join("config");
    let settings = d.path().join("settings.toml");
    std::fs::write(&settings, "secrets.backend = \"vault\"\n").expect("the settings are written");
    std::fs::write(
        &config,
        "Host web-1\n\
         \x20 HostName 192.0.2.10\n\
         \x20 User root\n\
         \x20 PreferredAuthentications password\n\
         Host db-1\n\
         \x20 HostName 192.0.2.11\n\
         \x20 User root\n\
         \x20 ProxyJump web-1\n\
         Host lax-1\n\
         \x20 HostName 192.0.2.13\n\
         \x20 User root\n\
         \x20 StrictHostKeyChecking no\n\
         Host plain-1\n\
         \x20 HostName 192.0.2.14\n\
         \x20 User root\n",
    )
    .expect("the config is written");
    (d, config, settings)
}

/// The JSON of `emt hosts --json` over the fixture.
///
/// **Every** path is given: the ssh config, the bookmarks file **and** the
/// settings file, so that the command cannot reach the developer's own files.
///
/// The settings file says `secrets.backend = "vault"`, and the reason is the
/// **store**: the keyring would be listed, and listing the keyring reads the
/// person's own index file. The **vault** is never listed (listing it means
/// asking for the master password), so the command touches nothing of the
/// person's — and the badges it prints are the ones a listing can know without
/// a question, which is what the window prints too.
fn the_listing(config: &Path, bookmarks: &Path, settings: &Path) -> Vec<serde_json::Value> {
    let out = run(&[
        "hosts",
        "--json",
        "--ssh-config",
        config.to_str().expect("a path"),
        "--bookmarks",
        bookmarks.to_str().expect("a path"),
        "--config",
        settings.to_str().expect("a path"),
    ]);
    assert!(
        out.status.success(),
        "the command failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("the JSON parses")
}

/// A store that holds **nothing** — the shape of a machine with no keychain.
///
/// The window's answer is computed with the same function over the same
/// fixture, and the store is the one thing that could make the two differ.
struct NoStore;

impl emuterra_session::hosts::StoreKeys for NoStore {
    fn keys(&self) -> Vec<String> {
        Vec::new()
    }

    fn password_key(&self, user: &str, host: &str, port: u16) -> String {
        format!("v1/{user}@{host}:{port}")
    }
}

#[test]
fn the_badges_of_the_listing_are_the_badges_of_the_window() {
    let (d, config, settings) = a_config();
    let bookmarks = d.path().join("bookmarks.toml");
    let listing = the_listing(&config, &bookmarks, &settings);

    // The **window's** answer: the same function, over the same fixture.
    let browser = emuterra_session::hosts::host_browser(
        &config,
        &bookmarks,
        emuterra_session::hosts::SidebarSource::BookmarksAndConfig,
    );
    let window = emuterra_session::hosts::tree_badges(&browser, &NoStore);

    assert!(!listing.is_empty(), "the listing has rows");
    for row in &listing {
        let alias = row["alias"].as_str().expect("an alias");
        let expected: Vec<String> = window
            .get(alias)
            .expect("the window knows this host")
            .iter()
            .map(|b| b.key().to_string())
            .collect();
        let got: Vec<String> = row["badges"]
            .as_array()
            .expect("the badges are a list")
            .iter()
            .map(|b| b.as_str().expect("a name").to_string())
            .collect();
        assert_eq!(got, expected, "{alias} has the same badges in both");
    }
}

#[test]
fn the_listing_names_the_badge_of_each_fact() {
    let (d, config, settings) = a_config();
    let listing = the_listing(&config, &d.path().join("bookmarks.toml"), &settings);
    let badge_of = |alias: &str| -> Vec<String> {
        listing
            .iter()
            .find(|r| r["alias"] == alias)
            .expect("the row")["badges"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|b| b.as_str().expect("a name").to_string())
            .collect()
    };
    assert_eq!(badge_of("web-1"), vec!["password-only".to_string()]);
    assert_eq!(badge_of("db-1"), vec!["proxy-jump".to_string()]);
    assert_eq!(badge_of("lax-1"), vec!["insecure-host-key".to_string()]);
    assert!(
        badge_of("plain-1").is_empty(),
        "a host with no fact has no badge"
    );
}
