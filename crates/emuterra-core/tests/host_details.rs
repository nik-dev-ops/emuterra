//! The host's details: every value with its source, the key in use, and the
//! password's **absence**.
//!
//! ## What this file is for
//!
//! Three claims, and each of them is a claim about **what a person can see**:
//!
//! * every value of a host says **where it came from** — the ssh config's
//!   `file:line`, the bookmark, or the schema's default;
//! * the **key in use** is named with its algorithm and its `SHA256:`
//!   fingerprint, and an encrypted key says so instead of inventing one;
//! * the **password** is never in the details, in their `Debug`, or in
//!   anything built from them.
//!
//! The store is a `MemoryStore` and never the real keyring: a test that wrote
//! a secret into the person's own credential store would be a test that
//! changes the world.

use std::path::{Path, PathBuf};

use emuterra_core::host_details::{host_details, AgentSnapshot, DetailsError, Source};
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};

/// The marker of the secret that must never be seen.
const MARKER: &str = "MARKER-SECRET-123";

/// A directory the test owns.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Writes the ssh config and returns its path.
    fn config(&self, text: &str) -> PathBuf {
        let path = self.path("config");
        std::fs::write(&path, text).expect("the config is written");
        path
    }

    /// Writes the bookmarks file and returns its path.
    fn bookmarks(&self, text: &str) -> PathBuf {
        let path = self.path("bookmarks.toml");
        std::fs::write(&path, text).expect("the bookmarks are written");
        path
    }

    /// A bookmarks file with **nothing** in it.
    fn no_bookmarks(&self) -> PathBuf {
        self.path("bookmarks.toml")
    }
}

/// A store holding the marker for `web-1`'s key.
fn store_with_the_marker() -> MemoryStore {
    let store = MemoryStore::new();
    store
        .set(
            &SecretKey::ssh("192.0.2.10", 2222, "deploy"),
            &Secret::new(MARKER),
        )
        .expect("the marker is stored");
    store
}

/// The details of `web-1`, with the store that holds the marker.
fn details_of(fixture: &Fixture, config: &Path) -> emuterra_core::host_details::HostDetails {
    host_details(
        "web-1",
        config,
        &fixture.no_bookmarks(),
        &store_with_the_marker(),
        None,
    )
    .expect("the host is in the config")
}

/// The value of one row, by its name.
fn value<'a>(
    details: &'a emuterra_core::host_details::HostDetails,
    name: &str,
) -> &'a emuterra_core::host_details::Value {
    details
        .values
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no `{name}` row in {:?}", details.values))
}

#[test]
fn every_value_carries_its_source() {
    let fixture = Fixture::new();
    let config = fixture.config("Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n");
    let details = details_of(&fixture, &config);

    // The three attributes, with the **config's** line.
    let hostname = value(&details, "hostname");
    assert_eq!(hostname.value, "192.0.2.10");
    match &hostname.source {
        Source::SshConfig { file, line } => {
            assert_eq!(file, &config);
            assert_eq!(*line, 2, "the HostName directive is on line 2");
        }
        other => panic!("the hostname must come from the config: {other:?}"),
    }
    assert_eq!(value(&details, "user").value, "deploy");
    assert_eq!(value(&details, "port").value, "2222");

    // A value the config never said comes from the **default**.
    let auth = value(&details, "auth");
    assert_eq!(auth.source, Source::Default, "{auth:?}");
}

#[test]
fn a_bookmark_value_wins_over_the_config_and_says_so() {
    let fixture = Fixture::new();
    let config = fixture.config("Host web-1\n  HostName 192.0.2.10\n  User deploy\n");
    let bookmarks = fixture.bookmarks(
        "schema = 1\n\n[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.99\"\n\
         port = 0\nuser = \"\"\nauth = { mode = \"\", remember = false }\n\
         legacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n",
    );
    let details = host_details("web-1", &config, &bookmarks, &store_with_the_marker(), None)
        .expect("the host is in the config");

    let hostname = value(&details, "hostname");
    assert_eq!(
        hostname.value, "192.0.2.99",
        "the bookmark overrides the config"
    );
    assert_eq!(
        hostname.source,
        Source::Bookmark,
        "and the panel has to say so: {hostname:?}"
    );
}

#[test]
fn the_password_is_never_in_the_details() {
    let fixture = Fixture::new();
    let config = fixture.config("Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n");
    let details = details_of(&fixture, &config);

    assert!(
        details.password_saved,
        "the store holds a password for this host"
    );
    let printed = format!("{details:?}");
    assert!(!printed.contains(MARKER), "{printed}");
    for row in &details.values {
        assert!(!row.value.contains(MARKER), "{row:?}");
    }
    for identity in &details.identities {
        assert!(!format!("{identity:?}").contains(MARKER), "{identity:?}");
    }
}

#[test]
fn a_host_with_no_saved_password_says_so() {
    let fixture = Fixture::new();
    let config = fixture.config("Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n");
    let details = host_details(
        "web-1",
        &config,
        &fixture.no_bookmarks(),
        &MemoryStore::new(),
        None,
    )
    .expect("the host is in the config");
    assert!(!details.password_saved);
    assert_eq!(details.store_note, None);
}

#[test]
fn an_unknown_alias_is_a_fault_and_not_an_empty_panel() {
    let fixture = Fixture::new();
    let config = fixture.config("Host web-1\n  HostName 192.0.2.10\n");
    let outcome = host_details(
        "nope",
        &config,
        &fixture.no_bookmarks(),
        &MemoryStore::new(),
        None,
    );
    assert_eq!(
        outcome,
        Err(DetailsError::UnknownHost {
            alias: "nope".to_string()
        })
    );
}

#[test]
fn a_pub_beside_the_key_gives_the_fingerprint_without_reading_the_private_key() {
    let fixture = Fixture::new();
    let key = emuterra_sshcore::test_support::ed25519_key();
    let key_path = fixture.path("id_ed25519");
    // The private key is **not** a key at all: the panel must not need it.
    std::fs::write(&key_path, b"this is not a private key\n").expect("the file is written");
    emuterra_sshcore::test_support::write_public_key(&fixture.path("id_ed25519.pub"), &key)
        .expect("the public key is written");

    let config = fixture.config(&format!(
        "Host web-1\n  HostName 192.0.2.10\n  IdentityFile {}\n",
        key_path.display()
    ));
    let details = details_of(&fixture, &config);

    assert_eq!(details.identities.len(), 1, "{:?}", details.identities);
    let identity = &details.identities[0];
    assert_eq!(identity.algorithm.as_deref(), Some("ssh-ed25519"));
    let fingerprint = identity
        .fingerprint_sha256
        .as_deref()
        .expect("the .pub gives the fingerprint");
    assert!(fingerprint.starts_with("SHA256:"), "{fingerprint}");
    assert_eq!(identity.note, None);
}

#[test]
fn a_missing_pub_derives_the_fingerprint_from_an_unencrypted_private_key() {
    let fixture = Fixture::new();
    let key = emuterra_sshcore::test_support::ed25519_key();
    let key_path = fixture.path("id_ed25519");
    emuterra_sshcore::test_support::write_private_key(&key_path, &key)
        .expect("the private key is written");

    let config = fixture.config(&format!(
        "Host web-1\n  HostName 192.0.2.10\n  IdentityFile {}\n",
        key_path.display()
    ));
    let details = details_of(&fixture, &config);

    let identity = &details.identities[0];
    assert_eq!(identity.algorithm.as_deref(), Some("ssh-ed25519"));
    let fingerprint = identity
        .fingerprint_sha256
        .as_deref()
        .expect("the private key gives the fingerprint");
    assert!(fingerprint.starts_with("SHA256:"), "{fingerprint}");

    // And it is the **same** fingerprint the `.pub` would have given.
    let fixture2 = Fixture::new();
    let key_path2 = fixture2.path("id_ed25519");
    emuterra_sshcore::test_support::write_private_key(&key_path2, &key).expect("written");
    emuterra_sshcore::test_support::write_public_key(&fixture2.path("id_ed25519.pub"), &key)
        .expect("written");
    let config2 = fixture2.config(&format!(
        "Host web-1\n  HostName 192.0.2.10\n  IdentityFile {}\n",
        key_path2.display()
    ));
    let details2 = details_of(&fixture2, &config2);
    assert_eq!(
        identity.fingerprint_sha256, details2.identities[0].fingerprint_sha256,
        "the two ways of reading the same key must agree"
    );
}

#[test]
fn an_encrypted_private_key_says_the_fingerprint_is_unknown() {
    let fixture = Fixture::new();
    let key = emuterra_sshcore::test_support::ed25519_key();
    let key_path = fixture.path("id_ed25519");
    emuterra_sshcore::test_support::write_encrypted_private_key(&key_path, &key, "hunter2")
        .expect("the encrypted key is written");

    let config = fixture.config(&format!(
        "Host web-1\n  HostName 192.0.2.10\n  IdentityFile {}\n",
        key_path.display()
    ));
    let details = details_of(&fixture, &config);

    let identity = &details.identities[0];
    assert_eq!(
        identity.fingerprint_sha256, None,
        "an encrypted key has no fingerprint this program may invent"
    );
    assert_eq!(
        identity.note.as_deref(),
        Some("encrypted — fingerprint unknown until unlocked"),
        "{identity:?}"
    );
}

#[test]
fn the_agent_is_asked_whether_it_holds_the_key() {
    let fixture = Fixture::new();
    let key = emuterra_sshcore::test_support::ed25519_key();
    let key_path = fixture.path("id_ed25519");
    emuterra_sshcore::test_support::write_private_key(&key_path, &key).expect("written");
    let line = emuterra_sshcore::test_support::public_key_line(&key).expect("the line");

    let config = fixture.config(&format!(
        "Host web-1\n  HostName 192.0.2.10\n  IdentityFile {}\n",
        key_path.display()
    ));

    // The agent holds it.
    let agent = AgentSnapshot::from_keys(vec![line.clone()]);
    let details = host_details(
        "web-1",
        &config,
        &fixture.no_bookmarks(),
        &store_with_the_marker(),
        Some(&agent),
    )
    .expect("the host is in the config");
    assert_eq!(details.identities[0].in_agent, Some(true));

    // The agent holds something else.
    let other = AgentSnapshot::from_keys(vec![
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOther".to_string()
    ]);
    let details = host_details(
        "web-1",
        &config,
        &fixture.no_bookmarks(),
        &store_with_the_marker(),
        Some(&other),
    )
    .expect("the host is in the config");
    assert_eq!(details.identities[0].in_agent, Some(false));

    // Nobody knows.
    let details = details_of(&fixture, &config);
    assert_eq!(
        details.identities[0].in_agent, None,
        "three answers, and `None` is the third"
    );
}

#[test]
fn the_agent_compares_the_key_and_not_its_comment() {
    let key = emuterra_sshcore::test_support::ed25519_key();
    let line = emuterra_sshcore::test_support::public_key_line(&key).expect("the line");
    let mut fields = line.split_whitespace();
    let algorithm = fields.next().expect("the algorithm");
    let blob = fields.next().expect("the blob");

    let agent = AgentSnapshot::from_keys(vec![format!("{algorithm} {blob} someone@laptop")]);
    assert!(
        agent.holds(key.public_key()),
        "the comment is not part of the key"
    );
}
