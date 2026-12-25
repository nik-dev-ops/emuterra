//! Where the window and the command line meet.
//!
//! # Two shapes, one name
//!
//! On Unix the endpoint is a **file** — a socket in `$XDG_RUNTIME_DIR`, or in
//! the cache directory when there is no runtime directory. On Windows it is a
//! **named pipe**, `\\.\pipe\emuterra-<SID>`: a pipe has no file, and the SID
//! in its name is what keeps another user's session out of it.
//!
//! So the transport cannot speak of "the path" and mean one thing on both
//! platforms, and this type is the answer: [`Endpoint::Unix`] and
//! [`Endpoint::Pipe`]. Every function that takes an endpoint takes **this**,
//! and the platform modules turn it into the system call their platform has.
//!
//! # Who decides the name
//!
//! The **default** path is the session crate's business, so it arrives as an
//! argument. The **override** is `cli.ipc_path` — the tests point it into a
//! temporary directory, and a person may point it wherever they like.
//!
//! On Windows the override is a *file name*, not a path: the pipe's name is
//! `\\.\pipe\emuterra-<that name>`, because a pipe has no directory to sit in.
//!
//! # The namespace: a test's own endpoint
//!
//! The names above are **machine-global**: one window answers on one pipe,
//! and every client on the machine looks for that one pipe. That is right
//! for the product — one window, one command line — and wrong for a **test**:
//! a test that asks "is there a window?" would answer with the window of
//! whatever else runs on the machine, and the test's result would depend on
//! the machine rather than on the code.
//!
//! So the endpoint carries a **namespace**, read from
//! [`NAMESPACE_ENV`] (`EMUTERRA_IPC_NAMESPACE`). When it is set, the name
//! grows a namespace segment:
//!
//! * Windows: `\\.\pipe\emuterra-<namespace>-<name>-<SID>`;
//! * Unix: the socket's file name grows it too (`<name>-<namespace>.sock`).
//!
//! The variable is **test-only in intent** and is never set by the product:
//! with it unset, every name is exactly the name of before — the window and
//! the command line still find each other. A test sets it once per process
//! and is then alone on the machine: no running window and
//! no other test binary can be seen by it, and it cannot be seen by them.

use std::path::{Path, PathBuf};

/// The environment variable that puts this process in an endpoint namespace
/// of its own.
///
/// The value is the namespace itself: a short word (`tests`, a binary's
/// name, a process id). Only ASCII letters, digits, `-` and `_` survive it —
/// a namespace ends up in a pipe's name and in a file's name, and neither
/// may hold anything else. An empty or unusable value means **no namespace**,
/// which is the product's own behaviour.
pub const NAMESPACE_ENV: &str = "EMUTERRA_IPC_NAMESPACE";

/// The namespace this process runs in, or `None` when it runs in the
/// machine's own.
#[must_use]
pub fn namespace() -> Option<String> {
    namespace_of(std::env::var(NAMESPACE_ENV).ok().as_deref())
}

/// The namespace a raw value means, cleaned up.
///
/// Empty is nothing, and a value that holds nothing usable is nothing too:
/// a namespace that is a single separator would make a name that means
/// something else.
fn namespace_of(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Creates the directory an endpoint's socket **and its lock** live in, if it
/// is not there yet.
///
/// The mode is `0700` on Unix — created **with** that mode, not narrowed
/// afterwards, because a directory that exists for a moment with the world in
/// it is a directory another user may look into.
///
/// ## Why the `umask` is **not** narrowed around the bind
///
/// The `umask` is **process-wide**, and narrowing it around the `bind` changes
/// the mode of **every file another thread creates at that moment** — and that
/// was measured, in this crate's own test suite: a temporary directory created
/// in that window came out `0600` (without the execute bit), and the `bind`
/// into it failed with `EACCES`.
///
/// So the guarantee is reached the other way round: the socket's **directory**
/// is `0700` and therefore unreachable by another user, and the socket's own
/// mode is set to `0600` immediately after the `bind`. The window between the
/// two is a few microseconds, and it is inside a directory nobody else may
/// enter — so the socket is never world-accessible, and no other thread's
/// files are affected.
///
/// ## Why the **lock** needs it too
///
/// The socket's directory is created by the socket's bind — and the bind
/// happens **after** the single-instance lock is taken. So on a machine where
/// the program had never run, the directory did not exist when the lock was
/// taken: the lock could not be created, the window said so on **stderr**,
/// and it ran **without** the lock. A second instance could then start, and
/// its bind would take the socket over.
#[cfg(unix)]
pub(crate) fn create_private_dir(parent: &Path) -> std::io::Result<()> {
    if parent.exists() {
        return Ok(());
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(parent)
}

/// The same rule on the platforms that have no mode to set: the directory is
/// created if it is not there, and the platform's own permissions rule applies.
#[cfg(not(unix))]
pub(crate) fn create_private_dir(parent: &Path) -> std::io::Result<()> {
    if parent.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(parent)
}

/// Where the IPC endpoint is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Endpoint {
    /// A Unix domain socket.
    Unix(PathBuf),
    /// A Windows named pipe.
    Pipe(String),
}

impl Endpoint {
    /// The endpoint the settings name, or the platform's own.
    ///
    /// `configured` is `cli.ipc_path`: **empty means the default**, and a
    /// non-empty value is the override. `default_socket` is the path the
    /// session crate computed.
    ///
    /// On Windows the override becomes the **suffix** of the pipe's name and
    /// the default is the pipe that carries the user's SID — the SID is read
    /// from the operating system and not guessed, because a pipe whose name
    /// does not carry it can be opened from another user's session.
    ///
    /// The name carries this process's **namespace** when it has one — see
    /// [`namespace`].
    pub fn resolve(configured: &str, default_socket: &Path) -> Endpoint {
        Endpoint::resolve_in(configured, default_socket, namespace().as_deref())
    }

    /// The endpoint the settings name, in a **given** namespace.
    ///
    /// `namespace` is `None` for the machine's own name.
    pub fn resolve_in(
        configured: &str,
        default_socket: &Path,
        namespace: Option<&str>,
    ) -> Endpoint {
        let configured = configured.trim();
        if configured.is_empty() {
            return Endpoint::platform_default_in(default_socket, namespace);
        }
        #[cfg(windows)]
        {
            let mut parts = vec!["emuterra"];
            if let Some(ns) = namespace {
                parts.push(ns);
            }
            let suffix = pipe_suffix(configured);
            parts.push(&suffix);
            Endpoint::Pipe(format!(r"\\.\pipe\{}", parts.join("-")))
        }
        #[cfg(not(windows))]
        {
            let _ = default_socket;
            Endpoint::Unix(namespaced_path(&PathBuf::from(configured), namespace))
        }
    }

    /// The endpoint this platform uses when nobody named one.
    fn platform_default_in(default_socket: &Path, namespace: Option<&str>) -> Endpoint {
        #[cfg(windows)]
        {
            let _ = default_socket;
            let mut parts = vec!["emuterra"];
            if let Some(ns) = namespace {
                parts.push(ns);
            }
            let sid = user_sid_or_unknown();
            parts.push(&sid);
            Endpoint::Pipe(format!(r"\\.\pipe\{}", parts.join("-")))
        }
        #[cfg(not(windows))]
        {
            Endpoint::Unix(namespaced_path(default_socket, namespace))
        }
    }

    /// The endpoint as a person reads it — in a message, in a log line.
    pub fn describe(&self) -> String {
        match self {
            Endpoint::Unix(path) => path.display().to_string(),
            Endpoint::Pipe(name) => name.clone(),
        }
    }

    /// The path, on the platforms that have one.
    ///
    /// `None` on Windows: a named pipe has no path, and a caller that wanted
    /// one has to be told so rather than handed a string that means nothing.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Endpoint::Unix(path) => Some(path),
            Endpoint::Pipe(_) => None,
        }
    }

    /// The pipe's name, on the platforms that have one.
    pub fn pipe_name(&self) -> Option<&str> {
        match self {
            Endpoint::Pipe(name) => Some(name),
            Endpoint::Unix(_) => None,
        }
    }
}

/// A socket's path, in a namespace.
///
/// The namespace is a segment of the **file name** and not of the
/// directory: the directory is the session's own (and its permissions are
/// its business), while the name is what two processes on the machine would
/// otherwise share.
#[cfg(not(windows))]
fn namespaced_path(path: &Path, namespace: Option<&str>) -> PathBuf {
    let Some(namespace) = namespace else {
        return path.to_path_buf();
    };
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return path.to_path_buf();
    };
    let (stem, extension) = match name.rfind('.') {
        Some(index) if index > 0 => (&name[..index], &name[index..]),
        _ => (name.as_str(), ""),
    };
    let renamed = format!("{stem}-{namespace}{extension}");
    match path.parent() {
        Some(parent) => parent.join(renamed),
        None => PathBuf::from(renamed),
    }
}

/// The suffix of a pipe's name, from a configured value.
///
/// The last path component, and the characters a pipe's name may not hold are
/// dropped: a pipe's name is a flat namespace and a `/` in it would make the
/// name mean something else entirely.
#[cfg(windows)]
fn pipe_suffix(configured: &str) -> String {
    let name = Path::new(configured)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| configured.to_string());
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if cleaned.is_empty() {
        "emuterra".to_string()
    } else {
        cleaned
    }
}

/// The current user's SID, or a name that says it could not be read.
#[cfg(windows)]
fn user_sid_or_unknown() -> String {
    crate::windows::user_sid().unwrap_or_else(|| "unknown-user".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_override_is_the_default() {
        let endpoint = Endpoint::resolve("", Path::new("/run/user/1000/emuterra.sock"));
        #[cfg(not(windows))]
        {
            assert_eq!(
                endpoint,
                Endpoint::Unix(PathBuf::from("/run/user/1000/emuterra.sock"))
            );
        }
        #[cfg(windows)]
        {
            assert!(endpoint
                .pipe_name()
                .is_some_and(|n| n.contains("emuterra-")));
        }
    }

    #[test]
    fn an_override_is_the_endpoint() {
        let endpoint = Endpoint::resolve("/tmp/other.sock", Path::new("/default.sock"));
        #[cfg(not(windows))]
        {
            assert_eq!(endpoint, Endpoint::Unix(PathBuf::from("/tmp/other.sock")));
        }
        #[cfg(windows)]
        {
            assert_eq!(
                endpoint.pipe_name(),
                Some(r"\\.\pipe\emuterra-other.sock"),
                "the override is the suffix of the pipe's name"
            );
        }
    }

    #[test]
    fn an_endpoint_describes_itself() {
        let endpoint = Endpoint::resolve("/tmp/x.sock", Path::new("/default.sock"));
        assert!(!endpoint.describe().is_empty());
    }

    // ── the namespace ─────────────────────────────────────────────────────

    /// Two namespaces are two endpoints: a test in one of them cannot see
    /// what runs in the other.
    #[test]
    fn two_namespaces_are_two_endpoints() {
        let socket = Path::new("/tmp/default.sock");
        let one = Endpoint::resolve_in("/tmp/x.sock", socket, Some("one"));
        let other = Endpoint::resolve_in("/tmp/x.sock", socket, Some("other"));
        assert_ne!(one, other, "a namespace is a different endpoint");
    }

    /// **No namespace is the machine's own name** — the name the product has
    /// always used, so the window and the command line find each other.
    #[test]
    fn no_namespace_is_the_machines_own_name() {
        let socket = Path::new("/tmp/default.sock");
        let machine = Endpoint::resolve_in("", socket, None);
        #[cfg(windows)]
        {
            let name = machine.pipe_name().expect("a pipe");
            assert!(name.starts_with(r"\\.\pipe\emuterra-"), "{name}");
            assert!(!name.contains("emuterra-emuterra"), "{name}");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(machine, Endpoint::Unix(PathBuf::from("/tmp/default.sock")));
        }
    }

    /// A namespace is a name: only what a name may hold survives it.
    #[test]
    fn a_namespace_is_cleaned() {
        assert_eq!(namespace_of(None), None);
        assert_eq!(namespace_of(Some("")), None);
        assert_eq!(namespace_of(Some("   ")), None);
        assert_eq!(namespace_of(Some("///")), None);
        assert_eq!(namespace_of(Some(" tests-1 ")), Some("tests-1".to_string()));
        assert_eq!(
            namespace_of(Some("a b/c")),
            Some("abc".to_string()),
            "a character a name may not hold is dropped, not kept"
        );
    }

    /// The namespace of **this** process: none, unless the environment says
    /// one — and then the cleaned one.
    #[test]
    fn the_process_namespace_comes_from_the_environment() {
        // The variable is read at the call, and this test does not set it:
        // the product never sets it, so the answer is the machine's own.
        if std::env::var(NAMESPACE_ENV).is_err() {
            assert_eq!(namespace(), None);
        }
    }
}
