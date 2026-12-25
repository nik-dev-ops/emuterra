//! The format of a stored secret's key, and the lock policy the secrets crate
//! mirrors from the settings schema.

use emuterra_secrets::SecretKey;
use std::path::{Path, PathBuf};

/// The service every SSH secret is stored under.
const SERVICE: &str = "emuterra.ssh";

/// The user part of the key. `v1/` marks the format; there is deliberately no
/// alias, which changes when a host is renamed and would orphan the secret.
const USER_TEMPLATE: &str = "v1/{username}@{host}:{port}";

/// The repo root: `crates/emuterra-secrets` is two levels below it.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits in <repo>/crates/<name>, so the root is two levels up")
        .to_path_buf()
}

/// The session crate's settings table: every file of `defaults/`, as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}

/// The quoted number that follows a key's name in the schema.
fn default_from_schema(src: &str, key: &str) -> u64 {
    let marker = format!("\"{key}\"");
    let lines: Vec<&str> = src.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if !line.contains(&marker) {
            continue;
        }
        let window: String = lines[i..(i + 4).min(lines.len())].join(" ");
        for parts in window.split('"').skip(1).step_by(2) {
            if !parts.is_empty() && parts.chars().all(|c| c.is_ascii_digit()) {
                return parts.parse().unwrap_or_else(|e| {
                    panic!("`{key}` has the value `{parts}` which is not a number: {e}")
                });
            }
        }
    }
    panic!(
        "`crates/emuterra-session/src/defaults/` has no quoted number for `{key}` — the \
         mirror of the lock policy has nothing to follow"
    )
}

#[test]
fn a_stored_key_is_the_template_and_carries_no_alias() {
    let key = SecretKey::ssh("192.0.2.10", 22, "root");
    let expected = USER_TEMPLATE
        .replace("{username}", "root")
        .replace("{host}", "192.0.2.10")
        .replace("{port}", "22");
    assert_eq!(
        key.user, expected,
        "the key format changed: stored secrets would be lost"
    );
    assert_eq!(
        key.service, SERVICE,
        "the service changed: stored secrets would be lost"
    );
}

/// `DEFAULT_LOCK_OPTIONS` mirrors the schema's defaults, because this crate
/// must not depend on `emuterra-session`.
#[test]
fn lock_policy_matches_the_schema() {
    let defaults = read_session_defaults(&repo_root().join("crates/emuterra-session/src/defaults"))
        .expect("the schema's `defaults/` directory must be readable");

    assert_eq!(
        emuterra_secrets::DEFAULT_LOCK_OPTIONS.wait_ms,
        default_from_schema(&defaults, "general.lock_wait_ms"),
        "`DEFAULT_LOCK_OPTIONS.wait_ms` does not match `general.lock_wait_ms` from the schema: \
         a mirror that goes stale does not affect `emuterra-session` (which reads the \
         schema), but it would silently change the behaviour of `emt secret set` — \
         the user would wait a different period than the one they set, for both options"
    );
    assert_eq!(
        emuterra_secrets::DEFAULT_LOCK_OPTIONS.stale_ms,
        default_from_schema(&defaults, "general.lock_stale_ms"),
        "`DEFAULT_LOCK_OPTIONS.stale_ms` does not match `general.lock_stale_ms` from the schema: \
         the dead-lock threshold must be the same for `settings.toml`, `bookmarks.toml` and \
         `keyring_index.toml`, or one user sees two different policies on two files"
    );
}
