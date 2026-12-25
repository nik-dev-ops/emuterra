//! The format of the key index file and its place on disk.
//!
//! The file exists because the OS store (`keyring` 4.x) **cannot list** entries
//! — it only has operations on a single entry. `KeyringStore` therefore remembers
//! which keys it wrote itself, and `list()` **verifies** them in the store on
//! every call: the index is a cache, the store is the truth.
//!
//! Four boundaries that stay written down instead of being hidden:
//!
//! - The file is **shared** by all services and by all processes (GUI + CLI), so
//!   writing to it is a read-modify-write under an **exclusive lock**
//!   (`emuterra_fsutil::FileLock`, always in `keyring_store::locked_index_edit`):
//!   `rename` is atomic, but without a lock two writers read the same initial
//!   image and both overwrite it with their own, so the second write silently
//!   disappears. `set()` is still idempotent, and `list()` cleans up after
//!   itself.
//! - The temporary file carries the **PID** in its name
//!   (`keyring_index.toml.4242.tmp`, the name is built by
//!   `emuterra_fsutil::temp_path`). Without it two processes at the same moment
//!   would write the same temporary file: one would `rename` a file the other
//!   has already published, and this one would finish with `ENOENT` and report a
//!   fault for a write that actually succeeded. `vault.rs` uses the same marks —
//!   both files are written by the same mechanism, out of the same
//!   `emuterra-fsutil`. The boundary that remains: the PID separates
//!   **processes**, not two threads of the same process (two threads in the same
//!   process get the same temporary file); the write therefore has to be under a
//!   lock, because the lock turns two concurrent writers into two sequential
//!   ones.
//! - The file **never contains a secret value**, only keys
//!   (`v1/root@10.0.0.1:22`) — so it may be read, shown and locked safely under
//!   the rules of the configuration. The permission of the **file** is a separate
//!   question: it is also created with `0600` — not because it would hold a
//!   secret, but because a list of hosts and users is data that another user on a
//!   shared machine has no business seeing.
//! - The file stores the key **literally, without normalization**: the prefix
//!   `v1/` is neither added nor removed, so a key written by hand without the
//!   prefix (`root@10.0.0.1:22`) stays as it is. The index is a cache over a
//!   foreign backend (`keyring` does not know keys), so the shape of the key
//!   comes from `SecretKey::ssh` and not from the file — normalization here would
//!   add nothing, it would only separate the content of the file from what
//!   `list()` returns. That is also why the only test of this module that asserts
//!   the shape of the written text
//!   (`index_is_plain_toml_with_the_dotted_service_quoted`) deliberately uses a
//!   key without the prefix.

use crate::secret::SecretError;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The name of the index file. Fixed and known to the user: next to
/// `settings.toml` in the same directory, easy to delete; it deliberately does
/// not carry `schema = N`.
pub(crate) const INDEX_FILE_NAME: &str = "keyring_index.toml";

/// The key in the TOML table of the index (`[emuterra.ssh]` → `keys = [...]`).
const KEYS_FIELD: &str = "keys";

/// The directory for the fallback when `dirs` does not know the config dir (no
/// `HOME`, …). The same logic as `emuterra_session::Paths::resolve()`.
const FALLBACK_CONFIG_DIR: &str = ".config/emuterra";

/// service → the list of `user` identifiers. **Never a secret value** — `keys`
/// are identifiers (`v1/root@10.0.0.1:22`), passwords live only in the keychain.
pub(crate) type Index = BTreeMap<String, Vec<String>>;

/// Where `KeyringStore` keeps the index of keys: in the config directory of the
/// application.
///
/// Derived from `dirs`, the same as `emuterra_session::Paths::resolve()`.
pub fn default_index_path() -> PathBuf {
    dirs::config_dir()
        .map(|p| p.join("emuterra").join(INDEX_FILE_NAME))
        .unwrap_or_else(|| PathBuf::from(FALLBACK_CONFIG_DIR).join(INDEX_FILE_NAME))
}

/// Creates the real directory the index lives in, if it does not exist yet.
///
/// It is called **before** taking the lock, not only before the write: the lock
/// file (`keyring_index.toml.lock`) is created by the same `create_new` call as
/// the temporary file, so without the directory the first `set()` on a fresh
/// installation fails with "I cannot create the lock file" — a message about the
/// lock, while the problem is the `~/.config/emuterra` that does not exist yet.
///
/// An empty `parent` means a relative name in the current directory;
/// `create_dir_all` would report a fault for `""` over a directory that does not
/// exist, so it is skipped then.
///
/// **The boundary this call creates, written down instead of hidden:** `read()`
/// creates nothing, but every **change** of the index now creates an empty
/// `~/.config/emuterra` if it is missing, because the lock file has to have
/// somewhere to be created. That includes the `delete()` of a key that does not
/// exist. The index file itself is not affected (`set_adds_the_key_to_the_index`
/// asserts that the index does not come into being before the first write), and
/// an empty directory is harmless and is never reported. The only alternative
/// would be to skip the lock when the index does not exist — and that would
/// bring back exactly the loss of a record that the lock closed: two processes
/// would both see "there is no file" and both would write only their own key.
pub(crate) fn ensure_parent(path: &Path) -> Result<(), SecretError> {
    match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        // The path in the message is the **directory**, not the index: the
        // directory is what could not be created, and the name of the index would
        // point the message at a file that actually exists and is readable.
        Some(dir) => fs::create_dir_all(dir).map_err(|e| index_error(dir, OP_CREATE_DIR, &e)),
        None => Ok(()),
    }
}

/// Reads the index. A missing file = an empty index (the store is just starting).
///
/// Invalid TOML over the whole file is a **fault**, not an emptiness: the user
/// has to know that the file should be deleted, instead of `emt secret list`
/// telling them "you have no password".
pub(crate) fn read(path: &Path) -> Result<Index, SecretError> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Index::new()),
        Err(e) => return Err(index_error(path, OP_READ, &e)),
    };
    let table = text
        .parse::<toml::Table>()
        .map_err(|e| SecretError::Backend(format!("{OP_PARSE} {}: {e}", path.display())))?;
    let mut index = Index::new();
    collect_entries("", &table, &mut index);
    Ok(index)
}

/// The atomic write: a temporary file in the same directory → `fsync` → `rename`.
/// An interruption at any moment leaves the **old** index untouched. The
/// mechanism is `emuterra_fsutil::write_atomic`, the same one as for `vault.dat`,
/// `settings.toml` and `bookmarks.toml` — the name of the temporary file is a
/// contract between all writers, so it must not differ between two writers.
pub(crate) fn write(path: &Path, index: &Index) -> Result<(), SecretError> {
    let text = toml::to_string_pretty(&index_to_table(index))
        .map_err(|e| SecretError::Backend(format!("{OP_SERIALIZE}: {e}")))?;
    ensure_parent(path)?;
    // The helper carries all three things this file has to have: `0600` right at
    // creation (the index does not hold a secret value — only keys, see the
    // module doc — but a list of the hosts and users of one account holder on a
    // shared machine need not be readable by others), the PID in the name of the
    // temporary file and the deletion of the temporary file on failure. The
    // directory is created in `ensure_parent` (`write_atomic` creates a file, not
    // a directory), and that has to happen **before** taking the lock because the
    // lock file is also created with `create_new`.
    //
    // `write_atomic_detailed`, not `write_atomic` (M16): the message of `FsError`
    // is already "operation + path + cause", so adding `format!("{path}: {e}")`
    // repeats the same path and deletes the only word about what was happening.
    emuterra_fsutil::write_atomic_detailed(path, text.as_bytes())
        .map_err(|e| SecretError::Backend(e.to_string()))
}

/// The operations in the messages of this module: `&'static str`, the same as
/// `FsError::op` in `emuterra-fsutil`, and in the same verb form.
///
/// Why they exist at all: `io::ErrorKind` cannot be turned into a message (the
/// same `IsADirectory` means both "the file exists" and "meta is a directory"),
/// and a message that does not name the operation gives the user "what happened"
/// without "what to check".
const OP_READ: &str = "cannot read key index";
const OP_PARSE: &str = "cannot parse key index";
const OP_SERIALIZE: &str = "cannot serialize key index";
const OP_CREATE_DIR: &str = "cannot create directory for key index";

/// `operation + path + cause` — the same order that `FsError::Display` writes,
/// so the same fault does not have two shapes in the program.
fn index_error(path: &Path, op: &'static str, e: &io::Error) -> SecretError {
    SecretError::Backend(format!("{op} {}: {e}", path.display()))
}

/// Service names contain a dot (`emuterra.ssh`), and TOML reads `[emuterra.ssh]`
/// as two nested tables. That is why the entries are collected by the **full
/// dotted path**, so an index written by hand (without quotes), an index written
/// by the tool (`["emuterra.ssh"]`) and our file give the same result.
fn collect_entries(prefix: &str, table: &toml::Table, out: &mut Index) {
    for (name, value) in table {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        let toml::Value::Table(inner) = value else {
            continue;
        };
        match inner.get(KEYS_FIELD) {
            Some(users) => out.entry(path).or_default().extend(users_from_value(users)),
            None => collect_entries(&path, inner, out),
        }
    }
}

/// Anything that is not an array of strings is treated as "no entry": the index
/// is our file, but an older version may have written it or a human may have
/// edited it — a broken cache must not take down `emt secret list`.
fn users_from_value(value: &toml::Value) -> Vec<String> {
    let toml::Value::Array(items) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|i| match i {
            toml::Value::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn index_to_table(index: &Index) -> toml::Table {
    let mut table = toml::Table::new();
    for (service, users) in index {
        let mut entry = toml::Table::new();
        entry.insert(
            KEYS_FIELD.to_string(),
            toml::Value::Array(users.iter().cloned().map(toml::Value::String).collect()),
        );
        table.insert(service.clone(), toml::Value::Table(entry));
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring_store::KeyringStore;
    use crate::{Keychain, MemoryKeychain, Secret, SecretKey, SecretStore};

    fn key(service: &str, user: &str) -> SecretKey {
        SecretKey {
            service: service.into(),
            user: user.into(),
        }
    }

    fn store(dir: &tempfile::TempDir, service: &str) -> KeyringStore<MemoryKeychain> {
        KeyringStore::with_index(
            service,
            dir.path().join(INDEX_FILE_NAME),
            MemoryKeychain::new(),
        )
    }

    #[test]
    fn index_is_plain_toml_with_the_dotted_service_quoted() {
        let d = tempfile::tempdir().unwrap();
        let s = store(&d, "emuterra.ssh");
        s.set(&key("emuterra.ssh", "root@10.0.0.1:22"), &Secret::new("t"))
            .unwrap();

        let text = fs::read_to_string(s.index_path()).unwrap();
        assert!(
            text.contains("[\"emuterra.ssh\"]"),
            "the dot in the service name has to be quoted for the TOML to be valid:\n{text}"
        );
        assert!(text.contains("keys = [\"root@10.0.0.1:22\"]"), "{text}");
    }

    #[test]
    fn index_written_by_hand_without_quotes_reads_the_same() {
        // `[emuterra.ssh]` is two nested tables in TOML, not a key with a dot;
        // an index written by hand or by a foreign tool has to work the same, and
        // an unsorted one with duplicates must not give a wrong list.
        let d = tempfile::tempdir().unwrap();
        let chain = MemoryKeychain::new();
        let s = KeyringStore::with_index(
            "emuterra.ssh",
            d.path().join(INDEX_FILE_NAME),
            chain.clone(),
        );
        fs::write(
            s.index_path(),
            "[emuterra.ssh]\nkeys = [\"b@host:22\", \"a@host:22\", \"a@host:22\"]\n",
        )
        .unwrap();
        for user in ["a@host:22", "b@host:22"] {
            chain
                .write(&key("emuterra.ssh", user), &Secret::new("t"))
                .unwrap();
        }

        assert_eq!(
            s.list().unwrap(),
            vec![
                key("emuterra.ssh", "a@host:22"),
                key("emuterra.ssh", "b@host:22")
            ]
        );
    }

    #[test]
    fn broken_entry_is_ignored_but_broken_file_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let s = store(&d, "emuterra.ssh");

        fs::write(s.index_path(), "[emuterra.ssh]\nkeys = \"not an array\"\n").unwrap();
        assert_eq!(s.list().unwrap(), Vec::new(), "an empty cache, not a panic");

        fs::write(s.index_path(), "[emuterra.ssh\nkeys = [\n").unwrap();
        match s.list() {
            Err(SecretError::Backend(m)) => assert!(
                m.contains(INDEX_FILE_NAME),
                "the message must have the name of the file so that the user knows \
                 what to delete: {m}"
            ),
            other => panic!("`Backend` expected, got: {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_index_is_written_with_0600_although_it_holds_no_secret() {
        // The file **does not contain a secret value** (module doc), so `0600`
        // does not protect a secret that would leak — what leaks is the list of
        // the hosts and users of one account holder, and that others on a shared
        // machine have no business seeing. The decision is the same as for
        // `vault.dat`: both files are written by this crate, both are created as
        // a temporary file and then `rename`d, and `rename` does not change
        // permissions.
        use std::os::unix::fs::PermissionsExt as _;
        let d = tempfile::tempdir().unwrap();
        let s = store(&d, "emuterra.ssh");
        s.set(
            &key("emuterra.ssh", "v1/root@10.0.0.1:22"),
            &Secret::new("t"),
        )
        .unwrap();

        let mode = fs::metadata(s.index_path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "the index must be created with 0600, not with a permission umask decides: {mode:o}"
        );
    }

    #[test]
    fn temp_file_name_carries_the_pid() {
        // The name is built by `emuterra_fsutil::temp_path` — the same function
        // that `vault.rs` uses, so this test keeps both sides in one place.
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(INDEX_FILE_NAME);
        let tmp = emuterra_fsutil::temp_path(&p);

        assert_eq!(
            tmp,
            d.path()
                .join(format!("{INDEX_FILE_NAME}.{}.tmp", std::process::id())),
            "two processes must not write the same temporary file"
        );
        assert!(
            tmp.starts_with(d.path()),
            "the temporary file has to be in the same directory for the rename to be atomic"
        );
    }

    #[test]
    fn failed_write_leaves_no_temporary_file() {
        // A directory on the path of the target file: the `rename` fails, and the
        // temporary file has to disappear — otherwise the next write finds its
        // own "old" content.
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(INDEX_FILE_NAME);
        fs::create_dir(&p).unwrap();

        let index: Index = BTreeMap::new();
        assert!(write(&p, &index).is_err());

        let leftovers: Vec<_> = fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "files are left over: {leftovers:?}");
    }

    #[test]
    fn default_index_path_lives_next_to_the_other_config_files() {
        let p = default_index_path();
        assert_eq!(p.file_name().unwrap(), INDEX_FILE_NAME);
        assert!(
            p.parent().unwrap().ends_with("emuterra"),
            "the configuration is in the directory of the application: {}",
            p.display()
        );
    }
}
