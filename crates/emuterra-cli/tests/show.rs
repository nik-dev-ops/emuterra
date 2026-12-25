//! `emt show` — the key in use and the saved password.
//!
//! ## What is proved here
//!
//! * the **fingerprint** of the key the host would use, in the form
//!   `ssh-keygen -l` prints;
//! * whether a **password is saved**, and **never** the password itself;
//! * And that the two answers come from the **same function** the window's
//!   host panel uses.
//!
//! ## The store
//!
//! A `MemoryStore`, never the real keyring: the real one is a side effect on
//! the user's machine, and a test that read it would be a test that reaches
//! into the person's own credentials.

#![cfg(feature = "trust")]

use emuterra_cli::cmd_show::{key_and_password_json, key_and_password_lines};
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};

/// The secret the store holds. It must never appear in any output.
const MARKER: &str = "MARKER-SECRET-123";

/// A config with one host and one identity file, and the store that holds the
/// host's password.
fn fixture() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    MemoryStore,
) {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let key_path = dir.path().join("id_ed25519");
    let key = emuterra_sshcore::test_support::ed25519_key();
    emuterra_sshcore::test_support::write_private_key(&key_path, &key).expect("the key is written");

    let config = dir.path().join("config");
    std::fs::write(
        &config,
        format!(
            "Host web\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n  IdentityFile {}\n",
            key_path.display()
        ),
    )
    .expect("the config is written");

    let store = MemoryStore::new();
    store
        .set(
            &SecretKey::ssh("192.0.2.10", 2222, "deploy"),
            &Secret::new(MARKER),
        )
        .expect("the marker is stored");

    let bookmarks = dir.path().join("bookmarks.toml");
    (dir, config, bookmarks, store)
}

#[test]
fn show_prints_the_fingerprint_of_the_key_in_use() {
    let (_dir, config, bookmarks, store) = fixture();
    let lines = key_and_password_lines("web", &config, &bookmarks, &store);
    let text = lines.join("\n");
    assert!(text.contains("SHA256:"), "{text}");
    assert!(text.contains("ssh-ed25519"), "{text}");
}

#[test]
fn show_says_whether_a_password_is_saved_and_never_prints_it() {
    let (_dir, config, bookmarks, store) = fixture();
    let text = key_and_password_lines("web", &config, &bookmarks, &store).join("\n");
    assert!(text.contains("password saved"), "{text}");
    assert!(text.contains("yes"), "{text}");
    assert!(
        !text.contains(MARKER),
        "a password must never be printed: {text}"
    );

    // And an empty store says **no**.
    let (_dir, config, bookmarks, _) = fixture();
    let text = key_and_password_lines("web", &config, &bookmarks, &MemoryStore::new()).join("\n");
    assert!(text.contains("no"), "{text}");
}

#[test]
fn the_json_carries_the_same_two_facts() {
    let (_dir, config, bookmarks, store) = fixture();
    let value = key_and_password_json("web", &config, &bookmarks, &store);
    assert_eq!(value["password_saved"], serde_json::Value::Bool(true));
    let identities = value["identities"].as_array().expect("an array");
    assert_eq!(identities.len(), 1, "{value}");
    assert!(
        identities[0]["fingerprint_sha256"]
            .as_str()
            .expect("a fingerprint")
            .starts_with("SHA256:"),
        "{value}"
    );
    let text = value.to_string();
    assert!(
        !text.contains(MARKER),
        "a password must never be printed: {text}"
    );
}

/// A method of `PreferredAuthentications` that this build does not implement
/// is **named** beside the auth row.
///
/// ## Why the command is run and not a function called
///
/// Because the note is a line of the command's output, and a line of output is
/// what a person reads. A test of the function that builds the line would
/// prove that the sentence is right and not that the command says it.
///
/// ## Why the store is the **vault**
///
/// Because the `trust` build of `show` reads the credential store, and a test
/// must never read the person's own keyring: the settings choose the vault
/// and the `--vault` flag points it at a file of the test's own, which is not
/// there — so the answer is "no password is saved" and the keyring is never
/// touched.
#[test]
fn show_names_the_auth_method_this_build_does_not_have() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host web\n  HostName 192.0.2.10\n  \
         PreferredAuthentications gssapi-with-mic,publickey,password\n",
    )
    .expect("the config is written");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "secrets.backend = \"vault\"\n").expect("the settings are written");
    let vault = dir.path().join("vault.dat");

    let output = crate::test_profile::cli()
        .arg("--ssh-config")
        .arg(&config)
        .arg("--config")
        .arg(&settings)
        .arg("--vault")
        .arg(&vault)
        .args(["show", "web"])
        .output()
        .expect("the binary runs");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("keythenpassword"),
        "the auth row must stay the one it was: {stdout}"
    );
    assert!(
        stdout.contains("gssapi-with-mic is not supported by this build and was ignored"),
        "the note must name the method: {stdout}"
    );
}
