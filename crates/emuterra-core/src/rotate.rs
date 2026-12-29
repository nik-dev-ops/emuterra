//! The key rotation — the design's five steps, in order, and **none of them
//! can lock the person out**.
//!
//! ## Two entry points, one set of steps
//!
//! [`rotate`] **replaces** the key a host uses; [`install`] gives a key to a
//! host that **uses a password** and has none. They share steps 1, 2, 3 and 5
//! through one set of functions (`step_key`, `step_append`, `step_verify`,
//! `step_point_at`), so a rule about one of those steps cannot be true for one
//! entry point and false for the other. `install`'s step 4 is **skipped**.
//!
//! Which key step 1 produces — the folder's shared key, a key of the host's
//! own, or a file the person chose — is [`crate::key_scope`]'s answer, made
//! **before** the run and handed in as [`RotationPlan::key`].
//!
//! ## The five steps
//!
//! 1. **generate** a new key pair (Ed25519 by default — `ssh.keygen_type`),
//!    private key `0600`, next to the old one;
//! 2. **append** the new public key to the server's `~/.ssh/authorized_keys`,
//!    the way `ssh-copy-id` does;
//! 3. **verify** — open a **second** connection with **only** the new key; the
//!    rotation continues only if it authenticates;
//! 4. **remove** the old key's line from the server's `authorized_keys` — an
//!    exact match on the key type and the base64, never a pattern;
//! 5. **point at** the new key: the bookmark's `IdentityFile` override (the
//!    person's `~/.ssh/config` is never edited), and the old private key is
//!    renamed `*.retired-<date>` rather than deleted — unless something else
//!    can still use it.
//!
//! ## The rule the whole module exists for
//!
//! **Step 4 never runs unless step 3 proved the new key works.** A rotation
//! that removes the old key before it has seen the new one authenticate is a
//! rotation that can leave the person outside their own server, and there is
//! no way back from that except the console. So the order is not a
//! convenience: it is the difference between a rotation and an outage.
//!
//! **And step 4 never runs when there is nowhere to point at.** The host is
//! pointed at the new key in step 5, through the bookmark's `IdentityFile`
//! override — so a rotation with **no** target would remove the old key from
//! the server and leave the host with nothing. That is the same outage
//! reached by a different road, and it is why the target is asked about
//! *before* the old key is touched rather than after.
//!
//! ## The failure is a **value**, not a sentence
//!
//! [`RotationErrorKind`] says which kind of failure it was — the server
//! **refused** the new key, or the server could not be **reached** — because
//! the CLI's exit code for the two is different and a caller that had to
//! match on the English would have an English contract.
//!
//! ## Why the edit is computed on the client
//!
//! The **server** side reads `authorized_keys` and writes it back; the **edit
//! itself** — which lines go, which stay — is computed here, on the client,
//! where the old key's identity is known exactly. A `sed` on the server would
//! be a pattern, and a pattern over a file of keys is how the wrong line gets
//! removed.
//!
//! The script the server runs has exactly one job: an **atomic replace**. It
//! writes the bytes it was given into a temporary file in the same directory,
//! gives it the mode the old file had, and renames it over the target. A
//! reader sees the old content or the new one, never half of either.
//!
//! ## What the caller has to bring
//!
//! * the **resolution** of the host — one resolution per rotation, so the
//!   verifier and the connect agree about what the host is;
//! * the **credentials** for the first connection (step 2) — the current key
//!   and, for a host that asks for one, the password;
//! * the **host-key policy**: a verifier per connect, because the policy is
//!   the caller's and not this crate's;
//! * The **bookmark** the new key is recorded in.
//!
//! ## The cost
//!
//! Two connections, and therefore two parked runtime threads (see
//! [`crate::connect`]). The rotation is an operation a person does once.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_secrets::Secret;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::keygen;

/// The kind of key a rotation generates — the values of `ssh.keygen_type`.
///
/// **Re-exported** for the reason [`HostKeyVerifier`] is: the CLI is two edges
/// above `emuterra-sshcore` and must not name it, and
/// `RotationPlan` carries this type.
pub use emuterra_sshcore::keygen::KeyType;
use emuterra_sshcore::{authorized_keys, PublicKey};

/// The two types a caller of [`rotate`] has to name, **re-exported**.
///
/// ## Why they are re-exported and not asked for by name
///
/// "A crate two edges below must not be named by a crate two edges above it,
/// not even for a `use`". The CLI is two edges above `emuterra-sshcore` — it
/// goes through `emuterra-core` — so it cannot write
/// `emuterra_sshcore::HostKeyVerifier`, and it would have to for the verifier
/// the rotation takes.
///
/// A **re-export** is the way out that keeps the rule: the CLI names
/// `emuterra_core::rotate::HostKeyVerifier`, the dependency graph still has
/// one edge from the CLI to `emuterra-core`, and the closure does not move.
/// The alternative — a second edge from the CLI to `emuterra-sshcore` — is the
/// thing the rule forbids.
pub use emuterra_sshcore::{HostKeyVerifier, PasswordSource};

pub use crate::key_scope::{KeyChoice, KeyHold, KeyScope, KeyTarget};

use crate::connect::{connect, connect_exec, WindowSize};

/// The command that reads the server's `authorized_keys`.
///
/// It **always** succeeds: a file that is not there is an empty file and not a
/// failure, because the first rotation of a host has nothing to read. The
/// path is the server's own `HOME`, so the command is the same on every
/// server and the answer comes back in the command's output.
const READ_AUTHORIZED_KEYS: &str = r#"f="$HOME/.ssh/authorized_keys"
if [ -f "$f" ]; then cat "$f"; fi
"#;

/// The command that replaces the server's `authorized_keys` with what is on
/// its standard input.
///
/// Its only job is the **atomic replace**: the content was computed on the
/// client, and the server writes exactly those bytes into a temporary file in
/// the same directory, gives it the mode the old file had, and renames it
/// over the target.
///
/// The first line of the input is the number of bytes that follow. A channel
/// that ends in the middle of the write can still end `cat` with success, so
/// the file replaces the old one only when `wc -c` finds that many.
///
/// An `authorized_keys` that is a symbolic link stays one: the links are
/// followed with `readlink` and the file at the end is replaced.
///
/// The mode and the owner are read with `stat`, in the GNU spelling and then in
/// the BSD one, and `600` is the mode when there is no file yet — the one
/// OpenSSH itself uses for the file.
const WRITE_AUTHORIZED_KEYS: &str = r#"set -e
IFS= read -r n
d="$HOME/.ssh"
f="$d/authorized_keys"
mkdir -p "$d"
chmod 700 "$d"
i=0
while [ -L "$f" ]; do
  i=$((i+1))
  if [ "$i" -gt 16 ]; then echo "too many symbolic links: $f" >&2; exit 25; fi
  l=$(readlink "$f")
  case $l in
    /*) f=$l ;;
    *) f=${f%/*}/$l ;;
  esac
done
m=$(stat -c %a "$f" 2>/dev/null || stat -f %Lp "$f" 2>/dev/null || echo 600)
o=$(stat -c %u:%g "$f" 2>/dev/null || stat -f %u:%g "$f" 2>/dev/null || :)
t="${f%/*}/.authorized_keys.$$.tmp"
umask 077
trap 'rm -f "$t"' EXIT
trap 'exit 1' HUP INT TERM
cat > "$t"
[ $(wc -c < "$t") -eq "$n" ] || { echo "the new file arrived incomplete; the old one is kept" >&2; exit 24; }
if [ -n "$o" ]; then chown "$o" "$t" 2>/dev/null || :; fi
chmod "$m" "$t"
mv "$t" "$f"
trap - EXIT
"#;

/// What [`WRITE_AUTHORIZED_KEYS`] takes on its standard input.
fn write_input(content: &[u8]) -> Vec<u8> {
    let mut input = format!("{}\n", content.len()).into_bytes();
    input.extend_from_slice(content);
    input
}

/// The five steps of a rotation, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// 1 — the new key pair is generated.
    Generate,
    /// 2 — the new public key is appended to the server's `authorized_keys`.
    Append,
    /// 3 — a second connection with only the new key has to authenticate.
    Verify,
    /// 4 — the old key's line is removed from the server's `authorized_keys`.
    RemoveOld,
    /// 5 — the host is pointed at the new key and the old one is retired.
    PointAt,
}

impl Step {
    /// The name of the step, as the report and the error carry it.
    pub fn as_str(self) -> &'static str {
        match self {
            Step::Generate => "generate",
            Step::Append => "append",
            Step::Verify => "verify",
            Step::RemoveOld => "remove-old",
            Step::PointAt => "point-at",
        }
    }

    /// The number of the step, starting at 1.
    pub fn number(self) -> u8 {
        match self {
            Step::Generate => 1,
            Step::Append => 2,
            Step::Verify => 3,
            Step::RemoveOld => 4,
            Step::PointAt => 5,
        }
    }
}

/// What a step did, why it did not run, or what stopped it — as a value, so
/// that each front end words it in its own language. [`std::fmt::Display`] is
/// the command line's English.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepNote {
    /// The key of step 1 is ready.
    KeyReady {
        /// Generated, reused or chosen.
        origin: KeyOrigin,
        /// Whose key it is.
        whose: KeyTarget,
        /// The private key.
        path: PathBuf,
        /// Its `SHA256:` fingerprint.
        fingerprint: String,
    },
    /// The new key's line was there before.
    KeyAlreadyOnServer,
    /// The new key's line was added.
    KeyAdded,
    /// The new key logged in on a second connection.
    KeyAuthenticated,
    /// The old key stays: the host cannot be pointed at the new one.
    KeptWithoutBookmark,
    /// The old key's line was not there.
    OldKeyNotOnServer,
    /// The old key's line was removed.
    OldKeyRemoved,
    /// The person asked to keep the old key.
    OldKeyToBeKept,
    /// An install has no old key.
    NoOldKeyToRemove,
    /// No bookmark was named.
    NoBookmarkNamed,
    /// The host now uses this key.
    HostUses(PathBuf),
    /// A rotation of a host with no private key.
    NoKeyToReplace {
        /// The host.
        alias: String,
    },
    /// The key being replaced cannot be read.
    OldKeyUnreadable(String),
    /// An install on a host that has a key.
    HostHasKey {
        /// The key it has.
        current: PathBuf,
        /// The host.
        alias: String,
    },
    /// The chosen key is the one in use.
    ChosenKeyInUse(PathBuf),
    /// The chosen key is not there.
    ChosenKeyMissing(PathBuf),
    /// The public half of a key cannot be had.
    PublicKeyUnreadable {
        /// The private key.
        path: PathBuf,
        /// Why.
        problem: String,
    },
    /// The key has no `authorized_keys` line.
    NoPublicLine(PathBuf),
    /// The connect of step 2 failed.
    Unreachable(String),
    /// The new key did not log in.
    NotAuthenticated(String),
    /// The server's `authorized_keys` could not be read.
    ReadFailed(String),
    /// The command that reads it failed.
    ReadExit {
        /// Its exit status.
        status: u32,
        /// What it said.
        stderr: String,
    },
    /// The server's `authorized_keys` could not be written.
    WriteFailed(String),
    /// The command that writes it failed.
    WriteExit {
        /// Its exit status.
        status: u32,
        /// What it said.
        stderr: String,
    },
    /// The words of a library or the system, passed on as they are.
    Other(String),
}

impl From<String> for StepNote {
    fn from(text: String) -> Self {
        StepNote::Other(text)
    }
}

impl From<&str> for StepNote {
    fn from(text: &str) -> Self {
        StepNote::Other(text.to_string())
    }
}

impl std::fmt::Display for StepNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StepNote::KeyReady {
                origin,
                whose,
                path,
                fingerprint,
            } => {
                write!(f, "{} ", origin.as_str())?;
                match whose {
                    KeyTarget::Folder(folder) => write!(f, "the key of the folder {folder}")?,
                    KeyTarget::File(_) => f.write_str("the chosen key")?,
                    KeyTarget::Own => f.write_str("a key of the host's own")?,
                }
                write!(f, ": {} ({fingerprint})", path.display())
            }
            StepNote::KeyAlreadyOnServer => f.write_str("the new key was already on the server"),
            StepNote::KeyAdded => {
                f.write_str("the new key was added to the server's authorized_keys")
            }
            StepNote::KeyAuthenticated => {
                f.write_str("the new key authenticated on a second connection")
            }
            StepNote::KeptWithoutBookmark => {
                f.write_str("the host cannot be pointed at the new key, so the old key was kept")
            }
            StepNote::OldKeyNotOnServer => f.write_str("the old key was not on the server"),
            StepNote::OldKeyRemoved => {
                f.write_str("the old key was removed from the server's authorized_keys")
            }
            StepNote::OldKeyToBeKept => f.write_str("the old key was to be kept"),
            StepNote::NoOldKeyToRemove => f.write_str(INSTALL_SKIPS_REMOVAL),
            StepNote::NoBookmarkNamed => {
                f.write_str("no bookmark was named, so the host was not pointed at the new key")
            }
            StepNote::HostUses(path) => write!(f, "the host now uses {}", path.display()),
            StepNote::NoKeyToReplace { alias } => write!(
                f,
                "the host has no private key to replace; a host that uses a password gets \
                 its first key with an install (emt key install {alias}, or Install key...)"
            ),
            StepNote::OldKeyUnreadable(problem) => write!(
                f,
                "the key that is being replaced cannot be read, so its line on the server \
                 cannot be identified: {problem}"
            ),
            StepNote::HostHasKey { current, alias } => write!(
                f,
                "the host already has a private key ({}); a key is replaced with a \
                 rotation, not an install: emt key rotate {alias}, or Rotate key...",
                current.display()
            ),
            StepNote::ChosenKeyInUse(path) => write!(
                f,
                "{} is the key the host already uses; choose another key, or `group` / \
                 `host` for a new one",
                path.display()
            ),
            StepNote::ChosenKeyMissing(path) => {
                write!(f, "the chosen key {} does not exist", path.display())
            }
            StepNote::PublicKeyUnreadable { path, problem } => write!(
                f,
                "the public half of {} cannot be read or derived: {problem}",
                path.display()
            ),
            StepNote::NoPublicLine(path) => {
                write!(f, "{} has no authorized_keys line", path.display())
            }
            StepNote::Unreachable(problem) => {
                write!(f, "the server could not be reached: {problem}")
            }
            StepNote::NotAuthenticated(problem) => {
                write!(f, "the new key did not authenticate: {problem}")
            }
            StepNote::ReadFailed(problem) => {
                write!(
                    f,
                    "the server's authorized_keys could not be read: {problem}"
                )
            }
            StepNote::ReadExit { status, stderr } => write!(
                f,
                "the server's authorized_keys could not be read: the command exited with \
                 {status}: {stderr}"
            ),
            StepNote::WriteFailed(problem) => write!(
                f,
                "the server's authorized_keys could not be written: {problem}"
            ),
            StepNote::WriteExit { status, stderr } => write!(
                f,
                "the server's authorized_keys could not be written: the command exited with \
                 {status}: {stderr}"
            ),
            StepNote::Other(text) => f.write_str(text),
        }
    }
}

/// What one step did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepResult {
    /// The step ran and did what it says.
    Done {
        /// A sentence about what it did — for a status bar.
        detail: StepNote,
    },
    /// The step was not needed, and this is why.
    Skipped {
        /// Why the step was not needed.
        reason: StepNote,
    },
    /// The step failed.
    Failed {
        /// What went wrong.
        detail: StepNote,
    },
}

/// Which of the two keys the server's `authorized_keys` holds.
///
/// The state is a **fact about the server**, and it is what a person needs
/// when a rotation stops half way: "the new key is on the server and the old
/// one is still there" is the difference between "try again" and "you are
/// still locked in".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerState {
    /// Nothing was read yet.
    Unknown,
    /// The file holds neither key.
    Neither,
    /// Only the old key is there.
    OldKeyOnly,
    /// Both keys are there.
    BothKeys,
    /// Only the new key is there.
    NewKeyOnly,
    /// The new key is there and there never was an old one — an
    /// [`install`]: the password still works beside it.
    NewKeyBesidePassword,
}

impl ServerState {
    /// The sentence the error carries.
    pub fn as_str(self) -> &'static str {
        match self {
            ServerState::Unknown => "the server's authorized_keys was not read",
            ServerState::Neither => "the server's authorized_keys holds neither key",
            ServerState::OldKeyOnly => "the server's authorized_keys holds only the old key",
            ServerState::BothKeys => {
                "the server's authorized_keys holds both the old and the new key"
            }
            ServerState::NewKeyOnly => "the server's authorized_keys holds only the new key",
            ServerState::NewKeyBesidePassword => {
                "the server's authorized_keys holds the new key, and the password still works"
            }
        }
    }
}

/// What the local files hold, as far as the rotation knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesState {
    /// Nothing was written.
    Untouched,
    /// The new private key is on disk; the old one is where it was.
    NewKeyWritten,
    /// The new private key is on disk and the old one was renamed.
    OldKeyRetired,
}

impl FilesState {
    /// The sentence the error carries.
    pub fn as_str(self) -> &'static str {
        match self {
            FilesState::Untouched => "no file was written",
            FilesState::NewKeyWritten => {
                "the new private key was written and the old one was left where it was"
            }
            FilesState::OldKeyRetired => {
                "the new private key was written and the old one was renamed"
            }
        }
    }
}

/// What the rotation was asked to do.
pub struct RotationPlan {
    /// The kind of key to generate (`ssh.keygen_type`).
    pub key_type: KeyType,
    /// The passphrase of the new private key, if it has one.
    pub passphrase: Option<Secret>,
    /// Whether the old key's line is removed from the server (step 4).
    ///
    /// `false` leaves the old key working, which is the safe half of a
    /// rotation and the right choice for a key that is shared with something
    /// else.
    pub remove_old: bool,
    /// **Which key** step 1 produces — the answer of
    /// [`crate::key_scope::effective_key`].
    pub key: KeyTarget,
}

/// Where the rotation records the new identity file (step 5).
///
/// The **bookmark** is the product's answer: the person's `~/.ssh/config` is
/// never edited, and the bookmark's `IdentityFile` override is what points the
/// host at the new key.
pub trait IdentityTarget {
    /// Point the host at `identity` as its private key.
    fn point_at(&mut self, identity: &Path) -> Result<(), String>;

    /// The **other** hosts whose bookmark still points at `identity`.
    ///
    /// A key a folder shares is retired only when **nobody** points at it any
    /// more: a folder that is rotated one host at a time keeps the old key
    /// working for the hosts that are not rotated yet. The default answers
    /// "nobody", which is right for a target that is not a store of
    /// bookmarks.
    fn others_using(&self, identity: &Path) -> Result<Vec<String>, String> {
        let _ = identity;
        Ok(Vec::new())
    }

    /// Why something other than a saved host keeps `identity` in place.
    fn held_by(&self, identity: &Path) -> Option<KeyHold> {
        let _ = identity;
        None
    }
}

/// The **bookmark** that records the new key (step 5).
///
/// ## Why it is here and not in the window and the command line
///
/// Because both of them have to point the host at the new key the **same**
/// way, and a second implementation of "write the bookmark's `IdentityFile`"
/// is a second answer to one question. The window and the CLI both use this
/// one, so the two cannot drift — and the store is `emuterra-session`'s,
/// which this crate already reads.
pub struct BookmarkTarget {
    store: emuterra_session::bookmarks::BookmarkStore,
    name: String,
    ssh_config: PathBuf,
}

impl BookmarkTarget {
    /// The bookmark named `name` in `store`, on a machine whose ssh config is
    /// `ssh_config`.
    pub fn new(
        store: emuterra_session::bookmarks::BookmarkStore,
        name: &str,
        ssh_config: &Path,
    ) -> Self {
        Self {
            store,
            name: name.to_string(),
            ssh_config: ssh_config.to_path_buf(),
        }
    }
}

impl std::fmt::Debug for BookmarkTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BookmarkTarget")
            .field("name", &self.name)
            .finish()
    }
}

impl IdentityTarget for BookmarkTarget {
    fn point_at(&mut self, identity: &Path) -> Result<(), String> {
        let mut all = self.store.load().map_err(|e| e.to_string())?;
        let Some(bookmark) = all.iter_mut().find(|b| b.name == self.name) else {
            return Err(format!("there is no bookmark named `{}`", self.name));
        };
        bookmark.identity_file = Some(identity.to_string_lossy().into_owned());
        self.store
            .upsert(bookmark.clone())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn others_using(&self, identity: &Path) -> Result<Vec<String>, String> {
        let all = self.store.load().map_err(|e| e.to_string())?;
        Ok(all
            .into_iter()
            .filter(|b| b.name != self.name)
            .filter(|b| {
                b.identity_file()
                    .is_some_and(|file| crate::key_scope::same_key_file(file, identity))
            })
            .map(|b| b.name)
            .collect())
    }

    fn held_by(&self, identity: &Path) -> Option<KeyHold> {
        let folders = match self.store.folders() {
            Ok(folders) => folders,
            Err(e) => return Some(KeyHold::Unreadable(e.to_string())),
        };
        let chose: Vec<String> = folders
            .into_iter()
            .filter(|folder| {
                folder
                    .identity_file
                    .as_deref()
                    .is_some_and(|file| crate::key_scope::same_key_file(file, identity))
            })
            .map(|folder| folder.path)
            .collect();
        if !chose.is_empty() {
            return Some(KeyHold::FolderKey(chose));
        }
        crate::key_scope::config_hold(&self.ssh_config, identity)
    }
}

/// Everything the rotation needs from its caller.
pub struct RotationContext<'a> {
    /// The host, resolved **once** — the resolution the rotation works from.
    pub resolved: &'a ResolvedHost,
    /// The credentials of the first connection (step 2): the current key and,
    /// for a host that asks for one, the password.
    pub passwords: Box<dyn PasswordSource>,
    /// The design: the passphrase source for the two connections.
    ///
    /// `None` means nobody is asked: a host whose key is encrypted then fails
    /// with a **named** error instead of a question nobody can answer.
    pub passphrases: Option<Box<dyn emuterra_sshcore::PassphraseSource>>,
    /// The host-key verifier of a connect.
    pub verifier: &'a dyn Fn(&ResolvedHost) -> Arc<dyn HostKeyVerifier>,
    /// Where the new private key is written — `~/.ssh` in the product.
    pub key_dir: PathBuf,
    /// The private key that is being replaced.
    ///
    /// `None` means "the one the resolution names": the first `IdentityFile`
    /// that exists on disk. The caller's answer wins, because the bookmark's
    /// override is the file that is really in use.
    pub old_identity: Option<PathBuf>,
    /// Whether the host is offered the legacy algorithms
    /// ([`crate::connect::LegacyRule`]).
    pub legacy_algorithms: bool,
    /// Where the new identity file is recorded (step 5).
    ///
    /// An **owned** box and not a borrow: the context holds a borrow of the
    /// resolution and of the verifier as well, and tying all three to one
    /// lifetime would make the caller hold the resolution alive for as long as
    /// it held the target — a rule nobody would guess.
    pub target: Option<Box<dyn IdentityTarget>>,
}

/// **What kind** of failure stopped the rotation.
///
/// ## Why the step is not enough
///
/// The step says **where** the rotation stopped and the detail says **what**
/// happened, and neither of them says which of the two things a caller has to
/// tell apart happened: the server **refused** the new key (an authentication
/// failure) or the server could not be **reached** (a connection failure).
///
/// A caller that has to tell those apart by reading the detail — by matching on
/// English — has an English contract, and the CLI's exit code for the two is
/// different. So the distinction is a **value**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationErrorKind {
    /// Something on **this** machine went wrong: the key could not be
    /// generated, or the key that is being replaced could not be read.
    Local,
    /// The server could not be **reached**.
    Connect,
    /// The server **refused** the new key: it did not authenticate.
    Authentication,
    /// The server's `authorized_keys` could not be read or rewritten.
    Server,
    /// The host could not be **pointed at** the new key.
    Bookmark,
    /// The run was **refused** before anything happened: an install on a host
    /// that already has a key, a rotation of a host that has none, a key
    /// chosen that is the key in use. A usage fault, not a failure.
    Refused,
}

impl RotationErrorKind {
    /// The name the CLI prints and the tests read.
    pub fn as_str(self) -> &'static str {
        match self {
            RotationErrorKind::Local => "local",
            RotationErrorKind::Connect => "connect",
            RotationErrorKind::Authentication => "authentication",
            RotationErrorKind::Server => "server",
            RotationErrorKind::Bookmark => "bookmark",
            RotationErrorKind::Refused => "refused",
        }
    }
}

/// Why a rotation stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RotationError {
    /// The step that stopped.
    pub step: Step,
    /// **Which kind** of failure it was — the machine-readable half of the
    /// story, so a caller never has to read the detail to tell an
    /// authentication refusal from a connection failure.
    pub kind: RotationErrorKind,
    /// What went wrong.
    pub detail: StepNote,
    /// What the server's `authorized_keys` holds.
    pub server_state: ServerState,
    /// What the local files hold.
    pub files_state: FilesState,
}

impl RotationError {
    fn new(
        step: Step,
        kind: RotationErrorKind,
        detail: impl Into<StepNote>,
        server_state: ServerState,
        files_state: FilesState,
    ) -> Self {
        Self {
            step,
            kind,
            detail: detail.into(),
            server_state,
            files_state,
        }
    }
}

impl std::fmt::Display for RotationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the rotation stopped at step {} ({}): {}; {}; {}",
            self.step.number(),
            self.step.as_str(),
            self.detail,
            self.server_state.as_str(),
            self.files_state.as_str()
        )
    }
}

impl std::error::Error for RotationError {}

/// What a finished rotation did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RotationReport {
    /// The host the rotation was for.
    pub alias: String,
    /// The new private key.
    pub new_identity: PathBuf,
    /// The new key's `authorized_keys` line.
    pub public_line: String,
    /// The new key's `SHA256:` fingerprint.
    pub fingerprint_sha256: String,
    /// The old private key, renamed — `None` when there was none to retire.
    pub retired_identity: Option<PathBuf>,
    /// Whether step 1 **generated** the key, **reused** the folder's key, or
    /// **used** a file the person chose.
    pub key_origin: KeyOrigin,
    /// The other hosts whose bookmark still points at the **old** key — why it
    /// was not retired. Empty when nobody does.
    pub old_key_still_used_by: Vec<String>,
    /// Why the old key file keeps its name apart from those hosts.
    pub old_key_kept_for: Option<KeyHold>,
    /// What each step did, in order.
    pub steps: Vec<(Step, StepResult)>,
    /// The state the server is in.
    pub server_state: ServerState,
    /// The state the local files are in.
    pub files_state: FilesState,
}

/// Where the key of step 1 came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOrigin {
    /// A new key pair was generated.
    Generated,
    /// The folder's existing key was **reused** — the second host of a folder.
    Reused,
    /// A key file the person chose.
    Chosen,
}

impl KeyOrigin {
    /// The word step 1's detail starts with.
    pub fn as_str(self) -> &'static str {
        match self {
            KeyOrigin::Generated => "generated",
            KeyOrigin::Reused => "reused",
            KeyOrigin::Chosen => "chosen",
        }
    }
}

/// The key step 1 produced.
struct NewKey {
    private_path: PathBuf,
    public_key: PublicKey,
    public_line: String,
    fingerprint_sha256: String,
    origin: KeyOrigin,
}

/// What has happened so far, and the observer that is told about it.
struct Progress<'o> {
    steps: Vec<(Step, StepResult)>,
    server_state: ServerState,
    files_state: FilesState,
    observer: &'o dyn Fn(Step, StepResult),
}

impl Progress<'_> {
    /// One step finished.
    fn record(&mut self, step: Step, result: StepResult) {
        (self.observer)(step, result.clone());
        self.steps.push((step, result));
    }

    /// An error with the states as they are now — nothing is recorded.
    fn error(
        &self,
        step: Step,
        kind: RotationErrorKind,
        detail: impl Into<StepNote>,
    ) -> RotationError {
        RotationError::new(step, kind, detail, self.server_state, self.files_state)
    }

    /// A step that **failed**: recorded, and returned as the error.
    fn fail(&mut self, step: Step, kind: RotationErrorKind, detail: StepNote) -> RotationError {
        self.record(
            step,
            StepResult::Failed {
                detail: detail.clone(),
            },
        );
        self.error(step, kind, detail)
    }
}

/// Runs the rotation.
///
/// The `observer` is told about every step as it happens, so a window can
/// show the five steps one by one — and it is called from the thread that
/// runs the rotation, which is **not** the window's thread.
pub fn rotate(
    alias: &str,
    plan: &RotationPlan,
    mut context: RotationContext<'_>,
    observer: &dyn Fn(Step, StepResult),
) -> Result<RotationReport, RotationError> {
    let mut progress = Progress {
        steps: Vec::new(),
        server_state: ServerState::Unknown,
        files_state: FilesState::Untouched,
        observer,
    };

    // The key that is being replaced. It has to be known **before** anything is
    // written: its identity is what tells the old key's line from every other
    // line on the server, and a rotation that cannot tell them apart would
    // remove the wrong one.
    let Some(old_identity) = old_identity_of(&context) else {
        return Err(progress.error(
            Step::Generate,
            RotationErrorKind::Refused,
            StepNote::NoKeyToReplace {
                alias: alias.to_string(),
            },
        ));
    };
    let old_public = keygen::public_key_of(&old_identity).map_err(|e| {
        progress.error(
            Step::Generate,
            RotationErrorKind::Local,
            StepNote::OldKeyUnreadable(e.to_string()),
        )
    })?;

    // ── Step 1: the new key ────────────────────────────────────────────────
    let new_key = step_key(alias, plan, &context, Some(&old_identity), &mut progress)?;

    // ── Step 2: the server's authorized_keys ───────────────────────────────
    // The connection is made with **the key that is being replaced** and with
    // nothing else.
    //
    // The resolution may name several keys, and the caller's `old_identity` —
    // the bookmark's own `IdentityFile` override, which is the file that is
    // really in use — may not even be one of them. Connecting with the whole
    // list would authenticate with *a* key and then remove *another* one from
    // the server, and the rotation would be about a key it never used.
    let mut with_old = context.resolved.clone();
    with_old.identity_files = vec![old_identity.to_string_lossy().into_owned()];
    with_old.identities_only = true;
    let passwords = std::mem::replace(
        &mut context.passwords,
        Box::new(emuterra_sshcore::NoPassword),
    );
    let passphrases = context.passphrases.take();
    let mut session = step_append(
        &with_old,
        AppendCredentials {
            passwords,
            passphrases,
            legacy_algorithms: context.legacy_algorithms,
        },
        context.verifier,
        &new_key,
        Some(&old_public),
        ServerState::BothKeys,
        &mut progress,
    )?;

    // ── Step 3: the new key, on its own, on a new connection ──────────────
    // The rule the whole module exists for: **nothing is removed before this
    // has succeeded.**
    step_verify(&context, &new_key, &mut progress)?;

    // ── Step 4: the old key's line ─────────────────────────────────────────
    //
    // **The old key is not removed when there is nowhere to point at.** The
    // host is pointed at the new key in step 5, through the bookmark's
    // `IdentityFile` override — and a rotation that removed the old key from
    // the server with **no** bookmark to replace it would leave the host with
    // no working key at all. That is the one outcome the whole module exists
    // to prevent, and it is reached not by a failure but by a **missing
    // argument**: the caller that named no target would have got it silently.
    //
    // So step 4 asks first, and the answer is a skipped step with the reason
    // on it — visible, and not a failure: the new key *is* on the server, and
    // the old one still works.
    let remove_result = if plan.remove_old && context.target.is_none() {
        StepResult::Skipped {
            reason: StepNote::KeptWithoutBookmark,
        }
    } else if plan.remove_old {
        // The **same** connection as step 2: the file is read again, because
        // what is on the server now is what matters and not what this
        // program wrote a minute ago.
        let current = read_authorized_keys(
            &mut session,
            Step::RemoveOld,
            progress.server_state,
            progress.files_state,
        )?;
        // The edit is computed **here**, on the client, where the old key's
        // identity is known exactly: the server is only asked to replace the
        // file with what this decides.
        let wanted = authorized_keys::remove(&current, &old_public);
        if wanted == current {
            StepResult::Skipped {
                reason: StepNote::OldKeyNotOnServer,
            }
        } else {
            write_authorized_keys(
                &mut session,
                &wanted,
                Step::RemoveOld,
                progress.server_state,
                progress.files_state,
            )?;
            StepResult::Done {
                detail: StepNote::OldKeyRemoved,
            }
        }
    } else {
        StepResult::Skipped {
            reason: StepNote::OldKeyToBeKept,
        }
    };
    // **The state follows what actually happened** and not what was asked for:
    // the old key is gone from the server only when it was really removed.
    let old_key_removed = matches!(remove_result, StepResult::Done { .. });
    progress.record(Step::RemoveOld, remove_result);
    progress.server_state = if old_key_removed {
        ServerState::NewKeyOnly
    } else {
        ServerState::BothKeys
    };
    drop(session);

    // ── Step 5: the host, and the old key ──────────────────────────────────
    // The host is pointed at the new key **first**: the old private key is
    // renamed only after the bookmark knows where the new one is, so a failure
    // in between leaves a working key behind.
    step_point_at(&mut context, &new_key, &mut progress)?;

    // The old private key is **renamed**, never deleted: a key somebody used
    // for years is not this program's to throw away, and the name says when
    // it was retired.
    //
    // **Only when the old key stopped working on the server.** A key that was
    // kept on the server on purpose is still the key in use, and renaming it
    // would leave the config's `IdentityFile` pointing at a file that is not
    // there — which is exactly the kind of step that locks a person out.
    //
    // The same rule covers the case where step 4 was **skipped** because there
    // was nowhere to point at: the old key is still the key in use, so it is
    // not renamed either.
    //
    // **And only when no other bookmark still points at it**: a folder's
    // shared key is rotated one host at a time, and the hosts that are not
    // rotated yet still use the old one — on **their** servers, where it was
    // never removed.
    let Retirement {
        retired,
        still_used_by,
        kept_for,
    } = retire_old_key(&old_identity, old_key_removed, context.target.as_deref());
    progress.files_state = if retired.is_some() {
        FilesState::OldKeyRetired
    } else if new_key.origin == KeyOrigin::Generated {
        FilesState::NewKeyWritten
    } else {
        FilesState::Untouched
    };

    Ok(RotationReport {
        alias: alias.to_string(),
        new_identity: new_key.private_path,
        public_line: new_key.public_line,
        fingerprint_sha256: new_key.fingerprint_sha256,
        retired_identity: retired,
        key_origin: new_key.origin,
        old_key_still_used_by: still_used_by,
        old_key_kept_for: kept_for,
        steps: progress.steps,
        server_state: progress.server_state,
        files_state: progress.files_state,
    })
}

/// What became of the old private key file.
struct Retirement {
    retired: Option<PathBuf>,
    still_used_by: Vec<String>,
    kept_for: Option<KeyHold>,
}

/// Renames the old private key when it may be renamed.
fn retire_old_key(
    old_identity: &Path,
    old_key_removed: bool,
    target: Option<&dyn IdentityTarget>,
) -> Retirement {
    let (still_used_by, unread) = match target.map(|t| t.others_using(old_identity)) {
        Some(Ok(users)) => (users, None),
        Some(Err(problem)) => (Vec::new(), Some(KeyHold::Unreadable(problem))),
        None => (Vec::new(), None),
    };
    // A key that stays on the server stays the key in use: nothing to explain.
    let kept_for = if old_key_removed {
        unread
            .or_else(|| {
                crate::key_scope::has_default_name(old_identity).then_some(KeyHold::DefaultName)
            })
            .or_else(|| target.and_then(|t| t.held_by(old_identity)))
    } else {
        None
    };
    let retired = if old_key_removed && still_used_by.is_empty() && kept_for.is_none() {
        retire(old_identity, &keygen::date_stamp())
    } else {
        None
    };
    Retirement {
        retired,
        still_used_by,
        kept_for,
    }
}

/// The reason step 4 of an [`install`] gives.
pub const INSTALL_SKIPS_REMOVAL: &str = "there is no old key to remove; the password stays valid";

/// **Installs** a key on a host that authenticates with a password — the
/// `ssh-copy-id` case.
///
/// The same five rows as [`rotate`], and steps 1, 2, 3 and 5 are the **same**
/// functions: step 2 connects with the **password** (the context's
/// `passwords` — the store first, the person on a miss), step 3 proves the
/// new key on a second connection that may use **only** that key, and step 4
/// is skipped with [`INSTALL_SKIPS_REMOVAL`].
///
/// ## The refusal
///
/// A host that already has a private key is **refused** — with a sentence
/// pointing at [`rotate`] — unless that key **is** the key this install would
/// put there (the folder's key, or the file that was chosen): then the run is
/// a repeat, and a repeat changes nothing that worked.
pub fn install(
    alias: &str,
    plan: &RotationPlan,
    mut context: RotationContext<'_>,
    observer: &dyn Fn(Step, StepResult),
) -> Result<RotationReport, RotationError> {
    let mut progress = Progress {
        steps: Vec::new(),
        server_state: ServerState::Unknown,
        files_state: FilesState::Untouched,
        observer,
    };

    let current = old_identity_of(&context);
    if let Some(current) = &current {
        let would_install = match &plan.key {
            KeyTarget::Own => None,
            KeyTarget::File(path) => Some(path.clone()),
            KeyTarget::Folder(folder) => {
                crate::key_scope::current_folder_key(&context.key_dir, folder, plan.key_type)
            }
        };
        let repeat = would_install
            .as_deref()
            .is_some_and(|key| crate::key_scope::same_path(key, current));
        if !repeat {
            return Err(progress.error(
                Step::Generate,
                RotationErrorKind::Refused,
                StepNote::HostHasKey {
                    current: current.clone(),
                    alias: alias.to_string(),
                },
            ));
        }
    }

    // ── Step 1: the key ─────────────────────────────────────────────────────
    // An install **reuses** the folder's key whenever there is one: there is
    // no old key to move away from.
    let new_key = step_key(alias, plan, &context, None, &mut progress)?;

    // ── Step 2: with the password ──────────────────────────────────────────
    // **No** identity file: a host that uses a password has none, and a
    // config that names a file this machine does not have must not stop the
    // connect before the password is asked for.
    let mut with_password = context.resolved.clone();
    with_password.identity_files = Vec::new();
    with_password.identities_only = true;
    let passwords = std::mem::replace(
        &mut context.passwords,
        Box::new(emuterra_sshcore::NoPassword),
    );
    let passphrases = context.passphrases.take();
    let session = step_append(
        &with_password,
        AppendCredentials {
            passwords,
            passphrases,
            legacy_algorithms: context.legacy_algorithms,
        },
        context.verifier,
        &new_key,
        None,
        ServerState::NewKeyBesidePassword,
        &mut progress,
    )?;
    drop(session);

    // ── Step 3: only the new key ──────────────────────────────────────────
    step_verify(&context, &new_key, &mut progress)?;

    progress.record(
        Step::RemoveOld,
        StepResult::Skipped {
            reason: StepNote::NoOldKeyToRemove,
        },
    );

    // ── Step 5: the host ────────────────────────────────────────────────────
    step_point_at(&mut context, &new_key, &mut progress)?;

    if new_key.origin != KeyOrigin::Generated {
        progress.files_state = FilesState::Untouched;
    }
    Ok(RotationReport {
        alias: alias.to_string(),
        new_identity: new_key.private_path,
        public_line: new_key.public_line,
        fingerprint_sha256: new_key.fingerprint_sha256,
        retired_identity: None,
        key_origin: new_key.origin,
        old_key_still_used_by: Vec::new(),
        old_key_kept_for: None,
        steps: progress.steps,
        server_state: progress.server_state,
        files_state: progress.files_state,
    })
}

/// **Step 1** — the key the host will use: generated, reused, or chosen.
///
/// `current` is the key the host uses today (`None` for an install). A
/// rotation never "moves" a host to the key it already uses: a folder key
/// that is the current one is **replaced** by a new folder key (the shared
/// key is rotated), and a chosen file that is the current one is refused.
fn step_key(
    alias: &str,
    plan: &RotationPlan,
    context: &RotationContext<'_>,
    current: Option<&Path>,
    progress: &mut Progress<'_>,
) -> Result<NewKey, RotationError> {
    let is_current = |path: &Path| current.is_some_and(|c| crate::key_scope::same_path(c, path));
    let (existing, stem) = match &plan.key {
        KeyTarget::File(path) => {
            if is_current(path) {
                return Err(progress.error(
                    Step::Generate,
                    RotationErrorKind::Refused,
                    StepNote::ChosenKeyInUse(path.clone()),
                ));
            }
            if !path.is_file() {
                return Err(progress.error(
                    Step::Generate,
                    RotationErrorKind::Local,
                    StepNote::ChosenKeyMissing(path.clone()),
                ));
            }
            (Some((path.clone(), KeyOrigin::Chosen)), String::new())
        }
        KeyTarget::Folder(folder) => {
            match crate::key_scope::current_folder_key(&context.key_dir, folder, plan.key_type) {
                Some(key) if !is_current(&key) => (Some((key, KeyOrigin::Reused)), String::new()),
                _ => (
                    None,
                    crate::key_scope::next_folder_key_stem(&context.key_dir, folder, plan.key_type),
                ),
            }
        }
        KeyTarget::Own => (
            None,
            unique_stem(
                &context.key_dir,
                &format!(
                    "{alias}_{}_{}",
                    plan.key_type.as_str(),
                    keygen::date_stamp()
                ),
            ),
        ),
    };

    let new_key = match existing {
        Some((private_path, origin)) => {
            let public_key = keygen::public_key_of(&private_path).map_err(|e| {
                progress.error(
                    Step::Generate,
                    RotationErrorKind::Local,
                    StepNote::PublicKeyUnreadable {
                        path: private_path.clone(),
                        problem: e.to_string(),
                    },
                )
            })?;
            let public_line = authorized_keys::line_of(&public_key).ok_or_else(|| {
                progress.error(
                    Step::Generate,
                    RotationErrorKind::Local,
                    StepNote::NoPublicLine(private_path.clone()),
                )
            })?;
            let fingerprint_sha256 =
                emuterra_sshcore::HostKeyEntry::new(public_key.clone()).fingerprint_sha256;
            NewKey {
                private_path,
                public_key,
                public_line,
                fingerprint_sha256,
                origin,
            }
        }
        None => {
            let generated = keygen::generate(
                &context.key_dir,
                &stem,
                plan.key_type,
                plan.passphrase.as_ref().map(|pass| pass.expose()),
            )
            .map_err(|e| progress.error(Step::Generate, RotationErrorKind::Local, e.to_string()))?;
            progress.files_state = FilesState::NewKeyWritten;
            NewKey {
                private_path: generated.private_path,
                public_key: generated.public_key,
                public_line: generated.public_line,
                fingerprint_sha256: generated.fingerprint_sha256,
                origin: KeyOrigin::Generated,
            }
        }
    };
    progress.record(
        Step::Generate,
        StepResult::Done {
            detail: StepNote::KeyReady {
                origin: new_key.origin,
                whose: plan.key.clone(),
                path: new_key.private_path.clone(),
                fingerprint: new_key.fingerprint_sha256.clone(),
            },
        },
    );
    Ok(new_key)
}

/// **Step 2** — connect with `connect_as` and append the new key's line.
///
/// Returns the session, because a rotation's step 4 edits the file again on
/// the **same** connection. `after` is the state the server is in once the
/// line is there.
/// The credentials of the rotation's first connection.
///
/// ## Why they are one struct
///
/// Because they are **one decision** — "how does this rotation authenticate"
/// — and the function that uses them takes them together.
struct AppendCredentials {
    passwords: Box<dyn PasswordSource>,
    /// The design: the passphrase of an **encrypted** key. `None` means
    /// nobody is asked: a key that is encrypted then fails with a named
    /// error.
    passphrases: Option<Box<dyn emuterra_sshcore::PassphraseSource>>,
    /// Whether the host is offered the legacy algorithms.
    legacy_algorithms: bool,
}

fn step_append(
    connect_as: &ResolvedHost,
    credentials: AppendCredentials,
    verifier: &dyn Fn(&ResolvedHost) -> Arc<dyn HostKeyVerifier>,
    new_key: &NewKey,
    old_public: Option<&PublicKey>,
    after: ServerState,
    progress: &mut Progress<'_>,
) -> Result<emuterra_sshcore::sync_session::SyncSession, RotationError> {
    let mut session = connect_exec(
        connect_as,
        credentials.passwords,
        verifier(connect_as),
        None,
        crate::connect::ConnectOptions {
            passphrases: credentials.passphrases,
            legacy_algorithms: credentials.legacy_algorithms,
            ..Default::default()
        },
    )
    .map_err(|e| {
        progress.error(
            Step::Append,
            RotationErrorKind::Connect,
            StepNote::Unreachable(e.to_string()),
        )
    })?;

    let current = read_authorized_keys(
        &mut session,
        Step::Append,
        progress.server_state,
        progress.files_state,
    )?;
    progress.server_state = server_state_of(&current, old_public, &new_key.public_key);

    let wanted = authorized_keys::append(&current, &new_key.public_line);
    let result = if wanted == current {
        StepResult::Done {
            detail: StepNote::KeyAlreadyOnServer,
        }
    } else {
        write_authorized_keys(
            &mut session,
            &wanted,
            Step::Append,
            progress.server_state,
            progress.files_state,
        )?;
        StepResult::Done {
            detail: StepNote::KeyAdded,
        }
    };
    progress.record(Step::Append, result);
    progress.server_state = after;
    Ok(session)
}

/// **Step 3** — a **second** connection that may use **only** the new key:
/// no other identity, no password, no agent, and a key-only policy.
///
/// A verification that could fall back to the password would prove nothing —
/// the password works already — so the policy is forced to `KeyOnly` even for
/// a host whose config prefers the password.
fn step_verify(
    context: &RotationContext<'_>,
    new_key: &NewKey,
    progress: &mut Progress<'_>,
) -> Result<(), RotationError> {
    let mut only_new = context.resolved.clone();
    only_new.identity_files = vec![new_key.private_path.to_string_lossy().into_owned()];
    only_new.identities_only = true;
    only_new.pubkey_auth = true;
    only_new.auth = emuterra_sshconf::AuthPolicy::KeyOnly;
    match connect(
        &only_new,
        WindowSize::default(),
        Box::new(emuterra_sshcore::NoPassword),
        (context.verifier)(&only_new),
        None,
        crate::connect::ConnectOptions {
            legacy_algorithms: context.legacy_algorithms,
            ..Default::default()
        },
    ) {
        Ok(session) => {
            drop(session);
            progress.record(
                Step::Verify,
                StepResult::Done {
                    detail: StepNote::KeyAuthenticated,
                },
            );
            Ok(())
        }
        Err(e) => Err(progress.fail(
            Step::Verify,
            RotationErrorKind::Authentication,
            StepNote::NotAuthenticated(e.to_string()),
        )),
    }
}

/// **Step 5** — the bookmark's `IdentityFile` override points at the new key.
fn step_point_at(
    context: &mut RotationContext<'_>,
    new_key: &NewKey,
    progress: &mut Progress<'_>,
) -> Result<(), RotationError> {
    let result = match context.target.as_mut() {
        None => StepResult::Skipped {
            reason: StepNote::NoBookmarkNamed,
        },
        Some(target) => match target.point_at(&new_key.private_path) {
            Ok(()) => StepResult::Done {
                detail: StepNote::HostUses(new_key.private_path.clone()),
            },
            Err(detail) => {
                return Err(progress.fail(
                    Step::PointAt,
                    RotationErrorKind::Bookmark,
                    detail.into(),
                ))
            }
        },
    };
    progress.record(Step::PointAt, result);
    Ok(())
}

/// The private key that is being replaced.
///
/// The caller's answer wins; without one, the resolution's first
/// `IdentityFile` that exists on disk is the one — the same file the connect
/// uses.
fn old_identity_of(context: &RotationContext<'_>) -> Option<PathBuf> {
    if let Some(path) = &context.old_identity {
        return Some(path.clone());
    }
    crate::connect::existing_identity_files(&context.resolved.identity_files)
        .into_iter()
        .next()
}

/// Reads the server's `authorized_keys`.
///
/// The file is read **again** before every edit, and not remembered from the
/// last edit: what is on the server now is what matters, and not what this
/// program wrote a minute ago.
fn read_authorized_keys(
    session: &mut emuterra_sshcore::sync_session::SyncSession,
    step: Step,
    server_state: ServerState,
    files_state: FilesState,
) -> Result<String, RotationError> {
    let read = session.run(READ_AUTHORIZED_KEYS, &[]).map_err(|e| {
        RotationError::new(
            step,
            RotationErrorKind::Server,
            StepNote::ReadFailed(e.to_string()),
            server_state,
            files_state,
        )
    })?;
    if read.status != 0 {
        return Err(RotationError::new(
            step,
            RotationErrorKind::Server,
            StepNote::ReadExit {
                status: read.status,
                stderr: read.stderr.trim().to_string(),
            },
            server_state,
            files_state,
        ));
    }
    Ok(read.stdout)
}

/// Writes the server's `authorized_keys` — with the bytes the client computed.
///
/// The command's only job is the atomic replace; the **content** was decided
/// here.
fn write_authorized_keys(
    session: &mut emuterra_sshcore::sync_session::SyncSession,
    content: &str,
    step: Step,
    server_state: ServerState,
    files_state: FilesState,
) -> Result<(), RotationError> {
    let write = session
        .run(WRITE_AUTHORIZED_KEYS, &write_input(content.as_bytes()))
        .map_err(|e| {
            RotationError::new(
                step,
                RotationErrorKind::Server,
                StepNote::WriteFailed(e.to_string()),
                server_state,
                files_state,
            )
        })?;
    if write.status != 0 {
        return Err(RotationError::new(
            step,
            RotationErrorKind::Server,
            StepNote::WriteExit {
                status: write.status,
                stderr: write.stderr.trim().to_string(),
            },
            server_state,
            files_state,
        ));
    }
    Ok(())
}

/// What the server's file holds, read out of its content. `old_public` is
/// `None` for an install, which has no old key.
fn server_state_of(
    content: &str,
    old_public: Option<&PublicKey>,
    new_public: &PublicKey,
) -> ServerState {
    let has = |key: &PublicKey| {
        content
            .lines()
            .any(|line| authorized_keys::line_is_key(line, key))
    };
    let has_new = has(new_public);
    let Some(old_public) = old_public else {
        return if has_new {
            ServerState::NewKeyBesidePassword
        } else {
            ServerState::Neither
        };
    };
    match (has(old_public), has_new) {
        (true, true) => ServerState::BothKeys,
        (true, false) => ServerState::OldKeyOnly,
        (false, true) => ServerState::NewKeyOnly,
        (false, false) => ServerState::Neither,
    }
}

/// A file name in `dir` that is **not taken yet**.
///
/// ## Why the name has to be unique
///
/// The second one would overwrite the first, and the first is the key the host
/// is using: the bookmark points at it, and the server accepts it. So a second
/// rotation on the same day would silently destroy the key the person is using
/// — a lock-out caused by a file name, and the kind of defect this module
/// exists to prevent.
fn unique_stem(dir: &Path, stem: &str) -> String {
    let mut name = stem.to_string();
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{stem}-{n}");
        n += 1;
    }
    name
}

/// Renames the old private key to `*.retired-<date>`.
///
/// **Renamed, never deleted**: the key is somebody's, and the name says when
/// it stopped being used. `None` when there is nothing to retire — the file is
/// already gone, or it was never there.
///
/// The name is **unique** for the same reason [`unique_stem`] gives: a second
/// retirement on the same day would otherwise rename over the first retired
/// key, and `rename` replaces the file it is given — so the first retired key
/// would be **destroyed**.
fn retire(identity: &Path, date: &str) -> Option<PathBuf> {
    if !identity.exists() {
        return None;
    }
    let mut name = identity.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".retired-{date}"));
    let stem = name.to_string_lossy().into_owned();
    let dir = identity.parent().unwrap_or(Path::new("."));
    let retired = identity.with_file_name(unique_stem(dir, &stem));
    std::fs::rename(identity, &retired).ok()?;
    Some(retired)
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_session::bookmarks::{Bookmark, BookmarkStore};

    /// A directory with a key file, an ssh config of `config` and one bookmark,
    /// `web-1`. `{key}` in `config` is the key's path.
    fn retire_in(key_name: &str, config: Option<&str>) -> (tempfile::TempDir, Retirement, PathBuf) {
        let dir = tempfile::tempdir().expect("a directory");
        let key = dir.path().join(key_name);
        std::fs::write(&key, "key").expect("the key");
        let config_path = dir.path().join("config");
        if let Some(config) = config {
            let written = key.to_string_lossy().replace('\\', "/");
            std::fs::write(&config_path, config.replace("{key}", &written)).expect("the config");
        }
        let store = BookmarkStore::with_settings(
            dir.path().join("bookmarks.toml"),
            dir.path().join("settings.toml"),
        );
        store
            .upsert(Bookmark {
                name: "web-1".to_string(),
                ..Default::default()
            })
            .expect("the bookmark");
        let target = BookmarkTarget::new(store, "web-1", &config_path);
        let retirement = retire_old_key(&key, true, Some(&target));
        (dir, retirement, key)
    }

    #[test]
    fn a_key_the_ssh_config_names_keeps_its_name() {
        for config in [
            "Host web-1\n IdentityFile \"{key}\"\n",
            "Host *\n IdentityFile \"{key}\"\n",
            "IdentityFile \"{key}\"\n",
            "Match host db\n IdentityFile \"{key}\"\n",
        ] {
            let (_dir, retirement, key) = retire_in("work_key", Some(config));
            assert!(key.exists(), "renamed although named by: {config}");
            assert!(retirement.retired.is_none());
        }
    }

    #[test]
    fn a_key_with_a_default_name_keeps_its_name() {
        let (_dir, retirement, key) = retire_in("id_ed25519", None);
        assert!(key.exists(), "a default identity file was renamed");
        assert!(retirement.retired.is_none());
    }

    #[test]
    fn a_key_a_folder_chose_keeps_its_name() {
        let dir = tempfile::tempdir().expect("a directory");
        let key = dir.path().join("team_key");
        std::fs::write(&key, "key").expect("the key");
        let store = BookmarkStore::with_settings(
            dir.path().join("bookmarks.toml"),
            dir.path().join("settings.toml"),
        );
        store
            .set_folder_key(
                "WEB/EU",
                Some(emuterra_session::bookmarks::FolderKey::File(
                    key.to_string_lossy().into_owned(),
                )),
            )
            .expect("the folder's key");
        let target = BookmarkTarget::new(store, "web-1", &dir.path().join("config"));
        let retirement = retire_old_key(&key, true, Some(&target));
        assert!(key.exists(), "the folder's chosen key was renamed");
        assert!(retirement.retired.is_none());
        assert_eq!(
            retirement.kept_for,
            Some(KeyHold::FolderKey(vec!["WEB/EU".to_string()]))
        );
    }

    #[test]
    fn a_key_nothing_else_names_is_retired() {
        let (_dir, retirement, key) =
            retire_in("work_key", Some("Host web-1\n HostName 192.0.2.10\n"));
        assert!(!key.exists());
        assert!(retirement.retired.is_some());
    }
}

#[cfg(test)]
mod write_script_tests {
    use std::path::Path;

    use super::{write_input, WRITE_AUTHORIZED_KEYS};
    use crate::remote_keys::test_sh;

    const OLD: &[u8] = b"ssh-ed25519 AAAAold one\n";
    const NEW: &[u8] = b"ssh-ed25519 AAAAold one\nssh-ed25519 AAAAnew two\n";

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("the directory")
            .map(|e| {
                e.expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn complete_input_replaces_the_file() {
        let Some(sh) = test_sh::find() else { return };
        let home = tempfile::tempdir().expect("a home");
        let ssh = home.path().join(".ssh");
        for before in [None, Some(OLD)] {
            if let Some(before) = before {
                std::fs::write(ssh.join("authorized_keys"), before).expect("the old file");
            }
            let out = test_sh::run(&sh, home.path(), WRITE_AUTHORIZED_KEYS, &write_input(NEW));
            assert!(out.status.success(), "{out:?}");
            assert_eq!(std::fs::read(ssh.join("authorized_keys")).unwrap(), NEW);
            assert_eq!(names(&ssh), ["authorized_keys"]);
        }
    }

    #[test]
    fn cut_input_leaves_the_old_file_and_no_temporary() {
        let Some(sh) = test_sh::find() else { return };
        let home = tempfile::tempdir().expect("a home");
        let ssh = home.path().join(".ssh");
        std::fs::create_dir(&ssh).expect("the directory");
        std::fs::write(ssh.join("authorized_keys"), OLD).expect("the old file");
        let input = write_input(NEW);
        for kept in [0, 2, input.len() - NEW.len() + 10, input.len() - 1] {
            let out = test_sh::run(&sh, home.path(), WRITE_AUTHORIZED_KEYS, &input[..kept]);
            assert!(!out.status.success(), "{kept} bytes were accepted");
            assert_eq!(std::fs::read(ssh.join("authorized_keys")).unwrap(), OLD);
            assert_eq!(names(&ssh), ["authorized_keys"]);
        }
    }

    #[test]
    fn a_linked_file_stays_a_link_and_its_target_is_written() {
        let Some(sh) = test_sh::find() else { return };
        let home = tempfile::tempdir().expect("a home");
        let made = test_sh::run(
            &sh,
            home.path(),
            "cd \"$HOME\" && mkdir .ssh real && printf 'old\\n' > real/keys \\
             && ln -s ../real/keys .ssh/middle && ln -s middle .ssh/authorized_keys \\
             && [ -L .ssh/authorized_keys ]",
            b"",
        );
        if !made.status.success() {
            eprintln!("skipped: this shell cannot make links");
            return;
        }
        let out = test_sh::run(&sh, home.path(), WRITE_AUTHORIZED_KEYS, &write_input(NEW));
        assert!(out.status.success(), "{out:?}");
        let still = test_sh::run(
            &sh,
            home.path(),
            "[ -L \"$HOME/.ssh/authorized_keys\" ] && [ -L \"$HOME/.ssh/middle\" ]",
            b"",
        );
        assert!(still.status.success(), "the link was replaced by a file");
        assert_eq!(std::fs::read(home.path().join("real/keys")).unwrap(), NEW);
        assert_eq!(names(&home.path().join("real")), ["keys"]);
    }
}
