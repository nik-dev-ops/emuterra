//! Which file an *identity file* path really names.
//!
//! A `.pub` file is the **public half** of a key pair: it cannot sign, so it
//! can never authenticate. A person who picks `id_ed25519.pub` almost always
//! means `id_ed25519` next to it. This module is the one rule for that, shared
//! by the window's fields, the CLI's `--identity-file` and the connect itself
//! (so a host saved with a `.pub` path works too).

use std::path::{Path, PathBuf};

/// What an identity path stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityPath {
    /// Not a `.pub` path: used as given.
    AsGiven(PathBuf),
    /// A `.pub` path whose private sibling exists: use the sibling.
    PrivateSibling {
        /// The private key file (the path without `.pub`).
        private: PathBuf,
    },
    /// A `.pub` path with no private sibling: nothing to authenticate with.
    PublicOnly(PathBuf),
}

impl IdentityPath {
    /// The path to use, when there is one.
    pub fn usable(&self) -> Option<&Path> {
        match self {
            Self::AsGiven(path) => Some(path),
            Self::PrivateSibling { private } => Some(private),
            Self::PublicOnly(_) => None,
        }
    }
}

/// Whether `path` ends in `.pub` (case-insensitive).
pub fn is_public_key_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pub"))
}

/// Resolves `path` per the module rule. Looks at the disk only for a `.pub`
/// path (one `is_file` on the sibling).
pub fn resolve_identity_path(path: &Path) -> IdentityPath {
    if !is_public_key_path(path) {
        return IdentityPath::AsGiven(path.to_path_buf());
    }
    let private = path.with_extension("");
    if !private.as_os_str().is_empty() && private.is_file() {
        IdentityPath::PrivateSibling { private }
    } else {
        IdentityPath::PublicOnly(path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-idkey-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_normal_key_is_unchanged() {
        let dir = temp("normal");
        let key = dir.join("id_ed25519");
        std::fs::write(&key, "throwaway").unwrap();
        assert_eq!(resolve_identity_path(&key), IdentityPath::AsGiven(key));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pub_path_with_a_private_sibling_uses_the_sibling() {
        let dir = temp("sibling");
        let private = dir.join("id_ed25519");
        let public = dir.join("id_ed25519.pub");
        std::fs::write(&private, "throwaway").unwrap();
        std::fs::write(&public, "throwaway").unwrap();
        let got = resolve_identity_path(&public);
        assert_eq!(
            got,
            IdentityPath::PrivateSibling {
                private: private.clone()
            }
        );
        assert_eq!(got.usable(), Some(private.as_path()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pub_path_without_a_private_sibling_is_public_only() {
        let dir = temp("missing");
        let public = dir.join("id_ed25519.pub");
        std::fs::write(&public, "throwaway").unwrap();
        let got = resolve_identity_path(&public);
        assert_eq!(got, IdentityPath::PublicOnly(public));
        assert_eq!(got.usable(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_extension_is_matched_without_case() {
        assert!(is_public_key_path(Path::new("k.PUB")));
        assert!(!is_public_key_path(Path::new("k.pem")));
        assert!(!is_public_key_path(Path::new("pub")));
    }
}
