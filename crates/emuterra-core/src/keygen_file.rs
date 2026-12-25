//! Writing a key pair to disk — the **file** half of key generation.
//!
//! ## Why this is here and not in the window
//!
//! Because the window and the shell must write the **same** files, in the same
//! way, with the same refusals: a key written by *Tools → Generate a key…* and a
//! key written by `emt key generate` are one operation,
//! and two implementations of it would be two answers to "may this file be
//! overwritten".
//!
//! The **generation** itself is `emuterra_sshcore::keygen`'s — the crate that
//! already speaks the key formats — and this module is the part that decides
//! **where** the files go and **what may not be overwritten**.
//!
//! ## The three rules, and each one is a refusal
//!
//! * **An existing file is never overwritten.** Both halves of the pair are
//!   checked — the private key *and* the `.pub` beside it — **before** the
//!   first byte is written. The check is not under a lock: two runs at the same
//!   moment can both pass it, and the last write wins. That boundary is
//!   recorded here rather than closed, because closing it wants an
//!   exclusive-create write in the atomic writer.
//! * **The private key is `0600`.** The write goes through
//!   `emuterra-fsutil`'s atomic writer, whose temporary file is created with
//!   that mode and is renamed over the target — so the mode is the one the
//!   file is **published** with, and not a mode set afterwards.
//! * **The passphrase is never in a message.** It is an argument and nothing
//!   else: no error of this module carries it, and the type that holds it
//!   (`emuterra_secrets::Secret`) prints `«redacted»` in every `Debug`.
//!
//! ## The default name and the default comment
//!
//! `~/.ssh/id_<type>` and `user@host` — the two the window's dialog starts
//! with, and the two the shell starts with. They live **here** because they are
//! one answer to "what shall this key be called" and the window and the command line must
//! not answer it differently.

use std::path::{Path, PathBuf};

use emuterra_sshcore::keygen::{self, KeyType};

/// A key pair that was written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPair {
    /// The private key — `0600`.
    pub private_path: PathBuf,
    /// The public key beside it.
    pub public_path: PathBuf,
    /// The `SHA256:` fingerprint, the form `ssh-keygen -l` prints.
    pub fingerprint_sha256: String,
    /// The public key in OpenSSH's one-line form, **with** the comment.
    pub public_line: String,
    /// The comment that was written into the public key.
    pub comment: String,
}

/// Why a key pair could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeygenFileError {
    /// A file of that name is already there, and it was **not** overwritten.
    Exists {
        /// The file that is in the way.
        path: PathBuf,
    },
    /// The path has no file name — a directory is not a key.
    NotAFile(PathBuf),
    /// The key could not be generated.
    Generation(String),
    /// The key could not be written.
    Write(String),
    /// The person **stopped** the generation: nothing was written.
    Cancelled,
}

impl std::fmt::Display for KeygenFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeygenFileError::Exists { path } => write!(
                f,
                "{} is already there, and it was not overwritten",
                path.display()
            ),
            KeygenFileError::NotAFile(path) => write!(
                f,
                "{} is not a file name: a key is a file with a name",
                path.display()
            ),
            KeygenFileError::Generation(detail) => {
                write!(f, "the key cannot be generated: {detail}")
            }
            KeygenFileError::Write(detail) => {
                write!(f, "the key cannot be written: {detail}")
            }
            KeygenFileError::Cancelled => {
                write!(f, "the key generation was cancelled: nothing was written")
            }
        }
    }
}

impl std::error::Error for KeygenFileError {}

/// The public key's path for a private key's path.
///
/// The name is **appended**, not the extension replaced: a key called
/// `id_ed25519.key` has `id_ed25519.key.pub` beside it — the same rule
/// `emuterra_sshcore::keygen::public_key_of` reads the public half by.
pub fn public_path_of(private_path: &Path) -> PathBuf {
    let mut name = private_path.file_name().unwrap_or_default().to_os_string();
    name.push(".pub");
    private_path.with_file_name(name)
}

/// Writes a key pair: the private key at `path` and the public key beside it.
///
/// `path` is the **private** key's path. The public key is `path` with `.pub`
/// appended.
///
/// The passphrase is `None` for a key written without one. A passphrase is
/// **never** in an error of this function — the generator's own errors carry
/// the algorithm's words and not the secret.
pub fn write_key_pair(
    path: &Path,
    key_type: KeyType,
    comment: &str,
    passphrase: Option<&str>,
) -> Result<KeyPair, KeygenFileError> {
    write_key_pair_cancellable(path, key_type, comment, passphrase, &|| false)
}

/// Writes a key pair, and **stops** when the person says so.
///
/// ## Why the generation and the writing are apart
///
/// Because the generation is the **slow** half — an RSA-4096 key takes
/// seconds — and the writing is the half that must not happen when the
/// person says no. The key is therefore **made** first, and the person is
/// asked **after** that, before a single byte is written: a cancelled
/// generation leaves **nothing** on the disk, and never a half-written file
/// (the write itself is atomic).
///
/// ## The two refusals, and the order they come in
///
/// The **existence** checks are **before** the generation: a file that is in
/// the way is refused before a second of work is done, and the refusal names
/// the file.
pub fn write_key_pair_cancellable(
    path: &Path,
    key_type: KeyType,
    comment: &str,
    passphrase: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<KeyPair, KeygenFileError> {
    let stem = path
        .file_name()
        .ok_or_else(|| KeygenFileError::NotAFile(path.to_path_buf()))?;
    let stem = stem.to_string_lossy().into_owned();
    if stem.is_empty() {
        return Err(KeygenFileError::NotAFile(path.to_path_buf()));
    }
    // The **directory** is the path's parent, and an empty parent is the
    // **current** directory: a path of `id_ed25519` has no directory part at
    // all, and `create_dir_all("")` would fail with a message about a
    // directory that does not exist.
    let dir = parent_dir(path);
    let public_path = public_path_of(path);

    // **Both** halves are checked **before** the first write. The `.pub` is
    // checked too: a key whose public half is there and whose private half is
    // not is a key somebody made with another tool, and overwriting its
    // public half would break the pair they hold.
    if path.exists() {
        return Err(KeygenFileError::Exists {
            path: path.to_path_buf(),
        });
    }
    if public_path.exists() {
        return Err(KeygenFileError::Exists { path: public_path });
    }

    // The **slow** half: the key is made in memory and nothing is on the disk
    // yet.
    let made = keygen::make(key_type, passphrase)
        .map_err(|e| KeygenFileError::Generation(e.to_string()))?;

    // The person is asked **here** — after the slow half and before the first
    // byte — so a cancelled generation leaves nothing behind.
    if cancelled() {
        return Err(KeygenFileError::Cancelled);
    }

    // The comment is **appended** to the public key, the way OpenSSH writes
    // it: `<type> <base64> <comment>`. The generator writes the first two
    // parts, and the comment is the third.
    let public_line = if comment.trim().is_empty() {
        made.public_line.clone()
    } else {
        format!("{} {}", made.public_line, comment.trim())
    };
    let generated =
        keygen::write_made(dir, &stem, &made).map_err(|e| KeygenFileError::Write(e.to_string()))?;
    if public_line != made.public_line {
        emuterra_fsutil::write_atomic_detailed(&public_path, format!("{public_line}\n").as_bytes())
            .map_err(|e| KeygenFileError::Write(e.to_string()))?;
    }

    // The person may have said **no** in the moment between the question
    // above and the write. The pair is **whole** — the write is atomic — and
    // it is taken away again, so a cancelled generation leaves nothing on the
    // disk and not a half-written file either.
    if cancelled() {
        let _ = std::fs::remove_file(&generated.private_path);
        let _ = std::fs::remove_file(&generated.public_path);
        return Err(KeygenFileError::Cancelled);
    }

    Ok(KeyPair {
        private_path: generated.private_path,
        public_path: generated.public_path,
        fingerprint_sha256: generated.fingerprint_sha256,
        public_line,
        comment: comment.trim().to_string(),
    })
}

/// The directory a key's files are written into.
///
/// An **empty** parent is the current directory: a path of `id_ed25519` has
/// no directory part at all, and `create_dir_all("")` would fail with a
/// message about a directory that does not exist.
fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// The path a generated key gets by default: `~/.ssh/id_<type>`.
///
/// `None` when the home directory is **not known** — the answer is not a
/// guess: a key written to a relative path is a key nobody finds, and the
/// directory the ssh config is read from is the same one.
pub fn default_path(key_type: &str) -> Option<PathBuf> {
    let home = emuterra_sshconf::home::home_dir()?;
    Some(home.join(".ssh").join(format!("id_{key_type}")))
}

/// The comment a generated key gets by default: `user@host` of **this**
/// machine.
///
/// The two halves are read from the environment — `USER` (or `USERNAME`, or
/// `LOGNAME`) and `HOSTNAME` (or `COMPUTERNAME`) — because the environment is
/// the only place a portable program can read them from, and a key's comment
/// is a convenience and not a fact the program depends on. A half that is not
/// there is left out rather than invented: `web-1@` is worse than `web-1`.
pub fn default_comment() -> String {
    default_comment_from(&user_name(), &host_name())
}

/// The comment from the two halves, as a **pure** function.
///
/// The split is the testable half: the environment cannot be arranged by a
/// test, and the rule — a half that is missing is left out — is the rule that
/// matters.
pub fn default_comment_from(user: &str, host: &str) -> String {
    let user = user.trim();
    let host = host.trim();
    match (user.is_empty(), host.is_empty()) {
        (true, true) => String::new(),
        (false, true) => user.to_string(),
        (true, false) => host.to_string(),
        (false, false) => format!("{user}@{host}"),
    }
}

/// The name of the user of this machine, or `""`.
fn user_name() -> String {
    for key in ["USER", "USERNAME", "LOGNAME"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return value;
            }
        }
    }
    String::new()
}

/// The name of this machine, or `""`.
fn host_name() -> String {
    for key in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return value;
            }
        }
    }
    String::new()
}

/// A path with a leading `~` expanded to the home directory.
///
/// The `~` is expanded **once**, and only at the front: a path whose *name*
/// holds a `~` is not a path in the home directory.
pub fn expand_home(path: &Path) -> Option<PathBuf> {
    let text = path.to_string_lossy();
    let rest = text
        .strip_prefix("~/")
        .or_else(|| if text == "~" { Some("") } else { None })?;
    let home = emuterra_sshconf::home::home_dir()?;
    if rest.is_empty() {
        Some(home)
    } else {
        Some(home.join(rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_without_a_directory_is_written_in_the_current_one() {
        // A path of `id_ed25519` has **no** directory part, and the empty
        // parent is the current directory — not a directory that does not
        // exist. The rule is a **pure function** and is asked of it directly:
        // a test that changed the process's directory would change it for
        // every other test in this binary.
        assert_eq!(
            parent_dir(Path::new("id_ed25519")),
            Path::new("."),
            "a path with no directory is in the current one"
        );
        assert_eq!(
            parent_dir(Path::new("/tmp/keys/id_ed25519")),
            Path::new("/tmp/keys"),
            "and a path with one keeps it"
        );
    }

    #[test]
    fn the_public_key_is_beside_the_private_one() {
        let p = public_path_of(Path::new("/tmp/keys/id_ed25519"));
        assert_eq!(p, PathBuf::from("/tmp/keys/id_ed25519.pub"));
        // The name is **appended**, not the extension replaced.
        let p = public_path_of(Path::new("/tmp/keys/id_ed25519.key"));
        assert_eq!(p, PathBuf::from("/tmp/keys/id_ed25519.key.pub"));
    }

    #[test]
    fn a_comment_is_built_from_the_halves_that_are_there() {
        assert_eq!(default_comment_from("root", "web-1"), "root@web-1");
        assert_eq!(default_comment_from("root", ""), "root");
        assert_eq!(default_comment_from("", "web-1"), "web-1");
        assert_eq!(default_comment_from("", ""), "");
    }

    #[test]
    fn a_pair_is_written_and_the_public_key_carries_the_comment() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("id_ed25519");
        let pair = write_key_pair(&path, KeyType::Ed25519, "root@web-1", None)
            .expect("the pair is written");
        assert!(pair.private_path.exists());
        assert!(pair.public_path.exists());
        let line = std::fs::read_to_string(&pair.public_path).expect("the public key");
        assert!(
            line.starts_with("ssh-ed25519 ") && line.trim_end().ends_with("root@web-1"),
            "the public key carries the comment: {line}"
        );
        assert!(pair.fingerprint_sha256.starts_with("SHA256:"));
    }

    #[test]
    fn an_existing_private_key_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("id_ed25519");
        std::fs::write(&path, b"the old key").expect("the file is there");
        let err = write_key_pair(&path, KeyType::Ed25519, "root@web-1", None)
            .expect_err("the file is in the way");
        assert_eq!(err, KeygenFileError::Exists { path: path.clone() });
        assert_eq!(
            std::fs::read(&path).expect("the file is untouched"),
            b"the old key",
            "the file's bytes are unchanged"
        );
    }

    #[test]
    fn an_existing_public_key_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("id_ed25519");
        let public = public_path_of(&path);
        std::fs::write(&public, b"ssh-ed25519 AAAA the other key").expect("the file is there");
        let err = write_key_pair(&path, KeyType::Ed25519, "root@web-1", None)
            .expect_err("the file is in the way");
        assert_eq!(
            err,
            KeygenFileError::Exists {
                path: public.clone()
            }
        );
        assert_eq!(
            std::fs::read(&public).expect("the file is untouched"),
            b"ssh-ed25519 AAAA the other key"
        );
        assert!(
            !path.exists(),
            "the private key was not written either: the refusal is before the first write"
        );
    }

    #[test]
    #[cfg(unix)]
    fn the_private_key_is_the_owner_s_alone() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("id_ed25519");
        let pair = write_key_pair(&path, KeyType::Ed25519, "root@web-1", None)
            .expect("the pair is written");
        let mode = std::fs::metadata(&pair.private_path)
            .expect("the private key")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "the private key is the owner's alone: {mode:o}"
        );
    }

    #[test]
    fn an_encrypted_key_opens_with_its_passphrase_and_not_without() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("id_locked");
        let pair = write_key_pair(&path, KeyType::Ed25519, "root@web-1", Some("a passphrase"))
            .expect("the pair is written");
        let text = std::fs::read_to_string(&pair.private_path).expect("the private key");
        let parsed = emuterra_sshcore::PrivateKey::from_openssh(text.trim())
            .expect("the key on disk parses");
        assert!(parsed.is_encrypted(), "the key on disk is encrypted");
        assert!(
            parsed.decrypt("the wrong passphrase").is_err(),
            "the key cannot be read with the wrong passphrase"
        );
        assert!(
            parsed.decrypt("a passphrase").is_ok(),
            "the right passphrase opens the key"
        );
        assert!(
            !text.contains("a passphrase"),
            "the passphrase is not in the file"
        );
    }
}
