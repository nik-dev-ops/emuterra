//! What a successful connect teaches a bookmark about the key that worked.
//!
//! Remembering **which** key authenticated is the half that makes the bookmark
//! say what the host really uses.
//!
//! The rules are small and all of them are refusals to overwrite:
//!
//! * only a key **from disk** teaches anything (a password, a
//!   keyboard-interactive exchange and an agent signature do not name a file);
//! * a bookmark that already has an identity file is **never** touched;
//! * a path under the home directory is written as `~/.ssh/<file>`, so a
//!   bookmark file stays portable between machines.

use std::path::Path;

use emuterra_session::bookmarks::BookmarkStore;
use emuterra_session::ConfigError;
use emuterra_sshcore::AuthMethodUsed;

/// Remembers the key a connect used, in the bookmark `name`.
///
/// `Ok(true)` means the bookmark was written; `Ok(false)` means there was
/// nothing to learn (a password, a keyboard-interactive exchange or an agent
/// signature, a bookmark that already names a key, or a name that is not a
/// bookmark at all).
pub fn remember_identity(
    store: &BookmarkStore,
    name: &str,
    used: &AuthMethodUsed,
) -> Result<bool, ConfigError> {
    remember_identity_under(store, name, used, emuterra_sshconf::home_dir().as_deref())
}

/// [`remember_identity`] with the home directory handed in.
///
/// The home is a parameter so the portable form can be proved against a home
/// of the test's own, and so no test reads the person's `~/.ssh`.
pub fn remember_identity_under(
    store: &BookmarkStore,
    name: &str,
    used: &AuthMethodUsed,
    home: Option<&Path>,
) -> Result<bool, ConfigError> {
    let AuthMethodUsed::PublicKeyFile(path) = used else {
        return Ok(false);
    };
    // The bookmark **as the file holds it now**: a snapshot from before the
    // connect could take away whatever another writer put in since.
    let existing = store.load()?;
    let Some(bookmark) = existing.iter().find(|b| b.name == name) else {
        return Ok(false);
    };
    if bookmark
        .identity_file
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Ok(false);
    }
    let wanted = portable_form(path, home);
    // Under the store's lock, and re-checked there: the edit is applied to the
    // bookmark the file holds, never to the snapshot read above.
    let mut wrote = false;
    store.replace_bookmark(name, name, |slot| {
        if slot
            .identity_file
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return Ok(());
        }
        slot.identity_file = Some(wanted.clone());
        wrote = true;
        Ok(())
    })?;
    Ok(wrote)
}

/// The path as a bookmark writes it: `~/…` when it is under the home.
fn portable_form(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home {
        if let Ok(rest) = path.strip_prefix(home) {
            let parts: Vec<String> = rest
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            if !parts.is_empty() {
                return format!("~/{}", parts.join("/"));
            }
        }
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_session::bookmarks::{AuthSettings, Bookmark, BookmarkStore};
    use emuterra_sshcore::AuthMethodUsed;
    use std::path::PathBuf;

    /// A store with one bookmark that has **no** identity file.
    fn store_with(name: &str, identity_file: Option<&str>) -> (tempfile::TempDir, BookmarkStore) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("bookmarks.toml");
        let store = BookmarkStore::new(path);
        store
            .upsert(Bookmark {
                name: name.to_string(),
                hostname: "192.0.2.10".to_string(),
                port: 22,
                user: "deploy".to_string(),
                auth: AuthSettings::default(),
                identity_file: identity_file.map(str::to_string),
                ..Default::default()
            })
            .expect("the bookmark is written");
        (dir, store)
    }

    fn identity_of(store: &BookmarkStore, name: &str) -> Option<String> {
        store
            .load()
            .expect("the bookmarks load")
            .into_iter()
            .find(|b| b.name == name)
            .and_then(|b| b.identity_file)
    }

    #[test]
    fn a_key_from_disk_is_written_into_the_bookmark() {
        let (dir, store) = store_with("web", None);
        let key = dir.path().join("keys").join("id_ed25519");
        let wrote = remember_identity_under(
            &store,
            "web",
            &AuthMethodUsed::PublicKeyFile(key.clone()),
            None,
        )
        .expect("the bookmark is written");
        assert!(wrote, "the key that worked is remembered");
        assert_eq!(
            identity_of(&store, "web"),
            Some(key.to_string_lossy().into_owned())
        );
    }

    #[test]
    fn a_bookmark_that_already_has_a_key_is_never_overwritten() {
        let (_dir, store) = store_with("web", Some("~/.ssh/work"));
        let wrote = remember_identity_under(
            &store,
            "web",
            &AuthMethodUsed::PublicKeyFile(PathBuf::from("/keys/other")),
            None,
        )
        .expect("nothing is refused");
        assert!(!wrote, "an existing identity file is left alone");
        assert_eq!(identity_of(&store, "web"), Some("~/.ssh/work".to_string()));
    }

    #[test]
    fn a_password_a_keyboard_interactive_login_and_an_agent_teach_nothing() {
        let (_dir, store) = store_with("web", None);
        for used in [
            AuthMethodUsed::Password,
            AuthMethodUsed::KeyboardInteractive,
            AuthMethodUsed::PublicKeyAgent,
        ] {
            let wrote = remember_identity_under(&store, "web", &used, None).expect("no fault");
            assert!(!wrote, "only a key from disk names a file: {used:?}");
        }
        assert_eq!(identity_of(&store, "web"), None);
    }

    #[test]
    fn a_key_under_the_home_is_written_in_its_portable_form() {
        let (_dir, store) = store_with("web", None);
        let home = tempfile::tempdir().expect("a temporary home");
        let key = home.path().join(".ssh").join("id_ed25519");
        let wrote = remember_identity_under(
            &store,
            "web",
            &AuthMethodUsed::PublicKeyFile(key),
            Some(home.path()),
        )
        .expect("the bookmark is written");
        assert!(wrote);
        assert_eq!(
            identity_of(&store, "web"),
            Some("~/.ssh/id_ed25519".to_string())
        );
    }

    #[test]
    fn a_bookmark_that_is_not_there_is_not_an_error() {
        let (_dir, store) = store_with("web", None);
        let wrote = remember_identity_under(
            &store,
            "db",
            &AuthMethodUsed::PublicKeyFile(PathBuf::from("/keys/id_ed25519")),
            None,
        )
        .expect("a name that is not there writes nothing");
        assert!(!wrote);
    }
}
