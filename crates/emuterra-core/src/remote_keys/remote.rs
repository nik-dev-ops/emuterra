//! Reading and editing a remote authorized-keys file (spec section 4.2).
//!
//! Every edit is: **re-read and compare**, plan from the re-read bytes, check
//! the lock-out rules, back up, replace atomically, **read back and verify**,
//! restore on a mismatch, prune our own old backups. A step that fails stops
//! the edit and the error says what the server's file holds.
//!
//! The scripts below are fixed strings. Paths and names travel on standard
//! input, one per line, and are read with `read -r`; they are validated first
//! ([`crate::remote_keys::accounts::safe_path`]).

use std::io;

use emuterra_sshcore::sync_session::{ExecBytes, SyncSession};

use crate::remote_keys::accounts::{safe_path, valid_account_name, Account, Identity, KeyFileSpec};
use crate::remote_keys::edit::{
    plan_add, plan_remove, Edit, EditError, PublicKeyLine, RemovedLine,
};
use crate::remote_keys::lockout::{self, LockoutContext, SecondConnection};
use crate::remote_keys::parse::{civil_from_unix, sha256_hex, AuthorizedKeysFile};
use crate::remote_keys::{ErrorKind, Refusal, RemoteKeysError, ServerFileState, Step};

/// The most bytes of one file this program reads (4 MiB).
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;

/// Runs a command on the server. [`SyncSession`] is the product's
/// implementation; tests may supply their own.
pub trait RemoteShell {
    /// Runs `command` with `stdin` and collects its output and status.
    fn exec(&mut self, command: &str, stdin: &[u8]) -> io::Result<ExecBytes>;
}

impl RemoteShell for SyncSession {
    fn exec(&mut self, command: &str, stdin: &[u8]) -> io::Result<ExecBytes> {
        self.run_bytes(command, stdin)
    }
}

/// Runs a command and returns its output whatever its status.
pub(crate) fn run_status(
    shell: &mut dyn RemoteShell,
    step: Step,
    command: &str,
    stdin: &[u8],
) -> Result<ExecBytes, RemoteKeysError> {
    shell.exec(command, stdin).map_err(|e| {
        RemoteKeysError::new(
            step,
            ErrorKind::Connect,
            e.to_string(),
            ServerFileState::Unknown,
        )
    })
}

/// Runs a command that has to succeed.
pub(crate) fn run(
    shell: &mut dyn RemoteShell,
    step: Step,
    command: &str,
    stdin: &[u8],
) -> Result<ExecBytes, RemoteKeysError> {
    let out = run_status(shell, step, command, stdin)?;
    if out.status != 0 {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(RemoteKeysError::server(
            step,
            format!("exit {}: {}", out.status, stderr.trim()),
        ));
    }
    Ok(out)
}

/// What a file read found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileRead {
    /// The file does not exist.
    Missing,
    /// The file's bytes.
    Present(Vec<u8>),
}

const READ_SCRIPT: &str = r#"IFS= read -r p || exit 64
d=${p%/*}
if [ -L "$d" ] || [ -L "$p" ]; then exit 22; fi
if [ ! -e "$p" ]; then exit 21; fi
head -c 4194305 < "$p"
"#;

/// Reads `path` (a symbolic link or a link in its directory is refused).
pub fn read_key_file(
    shell: &mut dyn RemoteShell,
    step: Step,
    path: &str,
) -> Result<FileRead, RemoteKeysError> {
    if !safe_path(path) {
        return Err(RemoteKeysError::refused(step, Refusal::UnsafeArgument));
    }
    let out = run_status(shell, step, READ_SCRIPT, format!("{path}\n").as_bytes())?;
    match out.status {
        0 if out.stdout.len() > MAX_FILE_BYTES => {
            Err(RemoteKeysError::refused(step, Refusal::TooLarge))
        }
        0 => Ok(FileRead::Present(out.stdout)),
        21 => Ok(FileRead::Missing),
        22 => Err(RemoteKeysError::refused(step, Refusal::Symlink)),
        code => Err(RemoteKeysError::server(
            step,
            format!(
                "exit {code}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        )),
    }
}

/// A file as the dialog and the CLI show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFile {
    /// Where it is.
    pub spec: KeyFileSpec,
    /// `None` when the file does not exist.
    pub bytes: Option<Vec<u8>>,
    /// The SHA-256 of the bytes (the version the edit is checked against).
    pub sha256: Option<String>,
    /// The parsed file (an empty file when it does not exist).
    pub parsed: AuthorizedKeysFile,
    /// Facts `sshd` with `StrictModes yes` would object to.
    pub permission_issues: Vec<PermissionIssue>,
}

/// A permission fact that makes `sshd` ignore the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionIssue {
    /// The path (ours, not the server's text).
    pub path: String,
    /// What is wrong.
    pub kind: PermissionIssueKind,
}

/// What is wrong with a path's permissions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionIssueKind {
    /// Writable by the group or by everybody.
    WritableByOthers {
        /// The mode, octal digits as a number (`0o775` is `775`).
        mode: u32,
    },
    /// Owned by somebody other than the account or root.
    WrongOwner {
        /// The owner's uid.
        uid: u32,
    },
}

const STAT_SCRIPT: &str = r#"while IFS= read -r p; do
  s=$(stat -c '%u:%a' "$p" 2>/dev/null || stat -f '%u:%Lp' "$p" 2>/dev/null || echo '?')
  printf '%s\n' "$s"
done
"#;

/// Best-effort `StrictModes` check of the home, the directory and the file.
/// Any failure to look is "no issues": this reports, it never blocks.
pub fn permission_issues(
    shell: &mut dyn RemoteShell,
    account: &Account,
    spec: &KeyFileSpec,
) -> Vec<PermissionIssue> {
    let dir = spec
        .path
        .rsplit_once('/')
        .map(|(d, _)| d.to_string())
        .unwrap_or_default();
    let paths: Vec<String> = if spec.inside_home {
        vec![account.home.clone(), dir, spec.path.clone()]
    } else {
        vec![spec.path.clone()]
    };
    if !paths.iter().all(|p| safe_path(p)) {
        return Vec::new();
    }
    let stdin: String = paths.iter().map(|p| format!("{p}\n")).collect();
    let Ok(out) = run_status(shell, Step::Read, STAT_SCRIPT, stdin.as_bytes()) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut issues = Vec::new();
    for (path, line) in paths.iter().zip(text.lines()) {
        let Some((uid, mode)) = line.split_once(':') else {
            continue;
        };
        let (Ok(uid), Ok(mode)) = (uid.parse::<u32>(), u32::from_str_radix(mode, 8)) else {
            continue;
        };
        if mode & 0o022 != 0 {
            issues.push(PermissionIssue {
                path: path.clone(),
                kind: PermissionIssueKind::WritableByOthers {
                    mode: octal_digits(mode),
                },
            });
        }
        if uid != account.uid && uid != 0 {
            issues.push(PermissionIssue {
                path: path.clone(),
                kind: PermissionIssueKind::WrongOwner { uid },
            });
        }
    }
    issues
}

/// `0o775` as the number `775`, for display.
fn octal_digits(mode: u32) -> u32 {
    format!("{mode:o}").parse().unwrap_or(mode)
}

/// Reads one file of an account for display.
pub fn read_account_file(
    shell: &mut dyn RemoteShell,
    account: &Account,
    spec: &KeyFileSpec,
) -> Result<KeyFile, RemoteKeysError> {
    let read = read_key_file(shell, Step::Read, &spec.path)?;
    let (bytes, sha256) = match read {
        FileRead::Missing => (None, None),
        FileRead::Present(bytes) => {
            let hash = sha256_hex(&bytes);
            (Some(bytes), Some(hash))
        }
    };
    let parsed = AuthorizedKeysFile::parse(bytes.as_deref().unwrap_or_default())
        .map_err(|e| RemoteKeysError::server(Step::Read, e.to_string()))?;
    let permission_issues = if bytes.is_some() {
        permission_issues(shell, account, spec)
    } else {
        Vec::new()
    };
    Ok(KeyFile {
        spec: spec.clone(),
        bytes,
        sha256,
        parsed,
        permission_issues,
    })
}

/// What to do to the file.
#[derive(Clone, Debug)]
pub enum Operation {
    /// Remove every line of these fingerprints.
    Remove(Vec<String>),
    /// Append this key.
    Add(PublicKeyLine),
}

/// Everything an edit needs.
pub struct EditRequest<'a> {
    /// The account whose file is edited.
    pub account: &'a Account,
    /// The file.
    pub file: &'a KeyFileSpec,
    /// The SHA-256 of the file as the person saw it; `None` if it did not exist.
    pub expected_sha256: Option<&'a str>,
    /// The change.
    pub operation: Operation,
    /// Lock-out inputs.
    pub lockout: &'a LockoutContext,
    /// How many of our backups to keep (`ssh.remote_keys_backups`).
    pub keep_backups: usize,
    /// The current time, unix seconds (for the backup name).
    pub now_unix: i64,
}

/// What a finished edit did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditReport {
    /// Lines removed.
    pub removed: Vec<RemovedLine>,
    /// The fingerprint added.
    pub added: Option<String>,
    /// The backup file on the server, if the file existed before.
    pub backup: Option<String>,
    /// What the server's file holds.
    pub server_state: ServerFileState,
    /// Consequences to tell the person about.
    pub warnings: Vec<lockout::Warning>,
    /// The SHA-256 of the file now.
    pub new_sha256: String,
}

const BACKUP_SCRIPT: &str = r#"set -e
IFS= read -r p
IFS= read -r b
umask 077
if [ -e "$b" ]; then exit 23; fi
cp -p -- "$p" "$b"
chmod 600 -- "$b"
"#;

const WRITE_SCRIPT: &str = r#"set -e
IFS= read -r p
IFS= read -r r
IFS= read -r o
IFS= read -r n
d=${p%/*}
if [ -L "$d" ] || [ -L "$p" ]; then exit 22; fi
umask 077
if [ ! -d "$d" ]; then
  mkdir -- "$d"
  if [ "$o" != - ]; then chown "$o" -- "$d"; fi
  chmod 700 -- "$d"
fi
t="$p.emuterra-tmp-$r"
trap 'rm -f -- "$t"' EXIT
cat > "$t"
[ $(wc -c < "$t") -eq "$n" ] || { echo "the new file arrived incomplete; the old one is kept" >&2; exit 24; }
chmod 600 -- "$t"
if [ "$o" != - ]; then chown "$o" -- "$t"; fi
mv -f -- "$t" "$p"
trap - EXIT
"#;

/// What [`WRITE_SCRIPT`] takes on its standard input.
fn write_input(path: &str, suffix: &str, owner: &str, bytes: &[u8]) -> Vec<u8> {
    let mut input = format!("{path}\n{suffix}\n{owner}\n{}\n", bytes.len()).into_bytes();
    input.extend_from_slice(bytes);
    input
}

const RESTORE_SCRIPT: &str = r#"set -e
IFS= read -r p
IFS= read -r b
IFS= read -r r
IFS= read -r o
umask 077
t="$p.emuterra-tmp-$r"
trap 'rm -f -- "$t"' EXIT
cp -- "$b" "$t"
chmod 600 -- "$t"
if [ "$o" != - ]; then chown "$o" -- "$t"; fi
mv -f -- "$t" "$p"
trap - EXIT
"#;

const REMOVE_CREATED_SCRIPT: &str = r#"IFS= read -r p || exit 64
rm -f -- "$p"
"#;

const LIST_BACKUPS_SCRIPT: &str = r#"IFS= read -r p
for f in "$p".emuterra-*.bak; do
  if [ -f "$f" ] && [ ! -L "$f" ]; then printf '%s\n' "$f"; fi
done
"#;

const DELETE_LISTED_SCRIPT: &str = r#"while IFS= read -r f; do rm -f -- "$f"; done
"#;

/// `YYYYMMDDTHHMMSSZ` for a unix time.
pub(crate) fn timestamp(unix: i64) -> String {
    let (y, mo, d, h, mi, s) = civil_from_unix(unix);
    format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z")
}

fn random_hex() -> String {
    let mut bytes = [0u8; 4];
    // Entropy only avoids a name clash; the fallback is a fixed suffix, and a
    // clash is refused by the script (exit 23), never overwritten.
    if getrandom::fill(&mut bytes).is_err() {
        bytes = [0xab; 4];
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `candidate` is a backup this program made of `path`:
/// `<path>.emuterra-<YYYYMMDDTHHMMSSZ>-<8 hex>.bak`.
pub(crate) fn is_our_backup(path: &str, candidate: &str) -> bool {
    let Some(rest) = candidate
        .strip_prefix(path)
        .and_then(|r| r.strip_prefix(".emuterra-"))
    else {
        return false;
    };
    let Some(core) = rest.strip_suffix(".bak") else {
        return false;
    };
    let Some((stamp, hex)) = core.split_once('-') else {
        return false;
    };
    let stamp_ok = stamp.len() == 16
        && stamp.ends_with('Z')
        && stamp.as_bytes()[8] == b'T'
        && stamp[..8].bytes().all(|b| b.is_ascii_digit())
        && stamp[9..15].bytes().all(|b| b.is_ascii_digit());
    stamp_ok
        && hex.len() == 8
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn edit_failure(error: EditError) -> RemoteKeysError {
    // A key that was there when the person looked and is gone now is a
    // concurrent change; the others are the person's to fix.
    let kind = match &error {
        EditError::NotPresent(_) => ErrorKind::Changed,
        _ => ErrorKind::Edit(error),
    };
    RemoteKeysError::new(Step::Check, kind, "", ServerFileState::Unchanged)
}

/// An edit that passed every check and has not been written.
#[derive(Clone, Debug)]
pub struct PlannedEdit {
    /// The computed edit.
    pub edit: Edit,
    /// Consequences to tell the person about.
    pub warnings: Vec<lockout::Warning>,
    /// Whether the file exists now.
    pub file_exists: bool,
}

/// Every check of an edit, without writing: the rules of the program, the
/// re-read and compare, the plan computed from the re-read bytes and the
/// lock-out rules (a second connection, when one is needed, is made here).
/// `--dry-run` and the folder preview stop after this.
pub fn plan_edit(
    shell: &mut dyn RemoteShell,
    connected: &Identity,
    request: &EditRequest<'_>,
    second: &mut dyn SecondConnection,
) -> Result<PlannedEdit, RemoteKeysError> {
    let EditRequest {
        account,
        file,
        expected_sha256,
        operation,
        lockout: context,
        ..
    } = request;
    let path = file.path.as_str();

    // ── Check: rules of the program ────────────────────────────────────────
    if !connected.is_root() && account.name != connected.name {
        return Err(RemoteKeysError::refused(Step::Check, Refusal::NotRoot));
    }
    if !account.editable || !valid_account_name(&account.name) {
        return Err(RemoteKeysError::refused(Step::Check, Refusal::AccountName));
    }
    if !file.inside_home && !connected.is_root() {
        return Err(RemoteKeysError::refused(Step::Check, Refusal::OutsideHome));
    }
    if !safe_path(path) {
        return Err(RemoteKeysError::refused(
            Step::Check,
            Refusal::UnsafeArgument,
        ));
    }

    // ── Check: re-read and compare with what the person saw ────────────────
    let current = read_key_file(shell, Step::Check, path)?;
    let (current_bytes, current_hash) = match &current {
        FileRead::Missing => (Vec::new(), None),
        FileRead::Present(bytes) => (bytes.clone(), Some(sha256_hex(bytes))),
    };
    if current_hash.as_deref() != *expected_sha256 {
        return Err(RemoteKeysError::new(
            Step::Check,
            ErrorKind::Changed,
            "",
            ServerFileState::Unchanged,
        ));
    }

    // ── Check: plan from the re-read bytes ────────────────────────────────
    let old = AuthorizedKeysFile::parse(&current_bytes)
        .map_err(|e| RemoteKeysError::server(Step::Check, e.to_string()))?;
    let edit: Edit = match operation {
        Operation::Remove(fingerprints) => plan_remove(&old, fingerprints),
        Operation::Add(key) => plan_add(&old, key),
    }
    .map_err(edit_failure)?;
    if !edit.verify(&old) {
        return Err(RemoteKeysError::refused(
            Step::Check,
            Refusal::PlanInvariant,
        ));
    }

    // ── Check: lock-out ───────────────────────────────────────────────────
    let removed_fingerprints: Vec<String> =
        edit.removed.iter().map(|r| r.fingerprint.clone()).collect();
    let warnings = lockout::check(
        context,
        &removed_fingerprints,
        &edit.remaining_fingerprints(),
        second,
    )
    .map_err(|r| {
        RemoteKeysError::new(
            Step::Check,
            ErrorKind::LockOut(r),
            "",
            ServerFileState::Unchanged,
        )
    })?;
    Ok(PlannedEdit {
        edit,
        warnings,
        file_exists: current_hash.is_some(),
    })
}

/// Applies `request` to the server file. See the module documentation for the
/// order of the steps; nothing is written before every check has passed.
pub fn apply_edit(
    shell: &mut dyn RemoteShell,
    connected: &Identity,
    request: EditRequest<'_>,
    second: &mut dyn SecondConnection,
) -> Result<EditReport, RemoteKeysError> {
    let PlannedEdit {
        edit,
        warnings,
        file_exists,
    } = plan_edit(shell, connected, &request, second)?;
    let EditRequest {
        account,
        file,
        keep_backups,
        now_unix,
        ..
    } = request;
    let path = file.path.as_str();

    // ── Backup ─────────────────────────────────────────────────────────────
    let owner = if connected.is_root() {
        format!("{}:{}", account.uid, account.gid)
    } else {
        "-".to_string()
    };
    let backup = if file_exists {
        let name = format!(
            "{path}.emuterra-{}-{}.bak",
            timestamp(now_unix),
            random_hex()
        );
        let out = run_status(
            shell,
            Step::Backup,
            BACKUP_SCRIPT,
            format!("{path}\n{name}\n").as_bytes(),
        )?;
        if out.status != 0 {
            return Err(RemoteKeysError::new(
                Step::Backup,
                ErrorKind::Server,
                format!(
                    "exit {}: {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
                ServerFileState::Unchanged,
            ));
        }
        Some(name)
    } else {
        None
    };

    // ── Write ──────────────────────────────────────────────────────────────
    let suffix = random_hex();
    let stdin = write_input(path, &suffix, &owner, &edit.new_bytes);
    match shell.exec(WRITE_SCRIPT, &stdin) {
        Err(e) => {
            return Err(RemoteKeysError::new(
                Step::Write,
                ErrorKind::Connect,
                e.to_string(),
                ServerFileState::Unknown,
            ))
        }
        Ok(out) if out.status != 0 => {
            let kind = if out.status == 22 {
                ErrorKind::Refused(Refusal::Symlink)
            } else {
                ErrorKind::Server
            };
            return Err(RemoteKeysError::new(
                Step::Write,
                kind,
                format!(
                    "exit {}: {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
                ServerFileState::Unchanged,
            ));
        }
        Ok(_) => {}
    }

    // ── Verify ─────────────────────────────────────────────────────────────
    let verified = matches!(
        read_key_file(shell, Step::Verify, path),
        Ok(FileRead::Present(bytes)) if bytes == edit.new_bytes
    );
    if !verified {
        let restored = restore(shell, path, backup.as_deref(), &owner);
        return Err(RemoteKeysError::new(
            Step::Verify,
            ErrorKind::VerifyFailed,
            "",
            if restored {
                ServerFileState::RestoredFromBackup
            } else {
                ServerFileState::ChangedNotRestored
            },
        ));
    }

    // Pruning is housekeeping: its failure does not undo a verified edit.
    prune_backups(shell, path, keep_backups);

    Ok(EditReport {
        removed: edit.removed.clone(),
        added: edit.added.as_ref().map(|a| a.fingerprint().to_string()),
        backup,
        server_state: ServerFileState::ChangedAndVerified,
        warnings,
        new_sha256: sha256_hex(&edit.new_bytes),
    })
}

/// Puts the backup back (or removes the file we created). `true` on success.
fn restore(shell: &mut dyn RemoteShell, path: &str, backup: Option<&str>, owner: &str) -> bool {
    let out = match backup {
        Some(backup) => {
            let stdin = format!("{path}\n{backup}\n{}\n{owner}\n", random_hex());
            shell.exec(RESTORE_SCRIPT, stdin.as_bytes())
        }
        None => shell.exec(REMOVE_CREATED_SCRIPT, format!("{path}\n").as_bytes()),
    };
    matches!(out, Ok(o) if o.status == 0)
}

/// Deletes all but the newest `keep` backups this program made of `path`.
fn prune_backups(shell: &mut dyn RemoteShell, path: &str, keep: usize) {
    let Ok(listed) = run_status(
        shell,
        Step::Verify,
        LIST_BACKUPS_SCRIPT,
        format!("{path}\n").as_bytes(),
    ) else {
        return;
    };
    let mut ours: Vec<String> = String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|f| is_our_backup(path, f))
        .map(str::to_string)
        .collect();
    ours.sort();
    let surplus = ours.len().saturating_sub(keep.max(1));
    if surplus == 0 {
        return;
    }
    let stdin: String = ours[..surplus].iter().map(|f| format!("{f}\n")).collect();
    let _ = shell.exec(DELETE_LISTED_SCRIPT, stdin.as_bytes());
}

/// A [`RemoteShell`] that runs the commands with the **local** `/bin/sh` in a
/// directory of its own: the scripts above are real scripts run by a real
/// shell, which is what the tests are about. Unix only.
#[cfg(all(test, unix))]
pub(crate) mod local {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::*;

    /// Runs commands under a private `HOME`.
    pub struct LocalShell {
        pub home: std::path::PathBuf,
        /// Commands seen, for the tests that assert nothing was interpolated.
        pub seen: Vec<String>,
        /// Called after a command that wrote the file (tamper tests).
        pub after_write: Option<Box<dyn FnMut()>>,
        /// Whether the directory is removed on drop.
        pub owned: bool,
    }

    impl LocalShell {
        pub fn new(tag: &str) -> Self {
            let home = std::env::temp_dir().join(format!(
                "emuterra-rk-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir_all(&home).unwrap();
            Self {
                home,
                seen: Vec::new(),
                after_write: None,
                owned: true,
            }
        }

        /// A shell in a directory somebody else owns and removes.
        pub fn at(home: std::path::PathBuf) -> Self {
            Self {
                home,
                seen: Vec::new(),
                after_write: None,
                owned: false,
            }
        }

        pub fn path(&self, relative: &str) -> String {
            self.home.join(relative).to_string_lossy().into_owned()
        }
    }

    impl Drop for LocalShell {
        fn drop(&mut self) {
            if self.owned {
                let _ = std::fs::remove_dir_all(&self.home);
            }
        }
    }

    impl RemoteShell for LocalShell {
        fn exec(&mut self, command: &str, stdin: &[u8]) -> io::Result<ExecBytes> {
            self.seen.push(command.to_string());
            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg(command)
                .env("HOME", &self.home)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut input = child.stdin.take().expect("piped stdin");
            let bytes = stdin.to_vec();
            let writer = std::thread::spawn(move || {
                let _ = input.write_all(&bytes);
            });
            let output = child.wait_with_output()?;
            let _ = writer.join();
            if command.contains("cat > \"$t\"") && output.status.success() {
                if let Some(hook) = self.after_write.as_mut() {
                    hook();
                }
            }
            Ok(ExecBytes {
                stdout: output.stdout,
                stderr: output.stderr,
                status: output.status.code().unwrap_or(255) as u32,
            })
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;

    use super::local::LocalShell;
    use super::*;
    use crate::remote_keys::accounts::{key_locations, list_accounts, who_am_i};
    use crate::remote_keys::lockout::NoSecondConnection;

    fn key(seed: u8, comment: &str) -> String {
        let mut raw = Vec::new();
        raw.extend_from_slice(&11u32.to_be_bytes());
        raw.extend_from_slice(b"ssh-ed25519");
        raw.extend_from_slice(&32u32.to_be_bytes());
        raw.extend_from_slice(&[seed; 32]);
        format!("ssh-ed25519 {} {comment}", STANDARD.encode(raw))
    }

    fn fp_of(line: &str) -> String {
        PublicKeyLine::parse(line)
            .unwrap()
            .fingerprint()
            .to_string()
    }

    /// The account the tests are: whoever runs them, in the private home.
    fn setup(shell: &mut LocalShell) -> (Identity, Account, KeyFileSpec) {
        let mut me = who_am_i(shell).unwrap();
        me.home = shell.home.to_string_lossy().into_owned();
        me.name = "tester".to_string();
        let account = Account::from_identity(&me, 100);
        let spec = KeyFileSpec {
            path: shell.path(".ssh/authorized_keys"),
            inside_home: true,
        };
        (me, account, spec)
    }

    fn write_file(shell: &LocalShell, bytes: &[u8]) {
        let dir = shell.home.join(".ssh");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("authorized_keys"), bytes).unwrap();
    }

    fn file_bytes(shell: &LocalShell) -> Vec<u8> {
        std::fs::read(shell.home.join(".ssh/authorized_keys")).unwrap()
    }

    fn fixture() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"# keep me\r\n");
        b.extend_from_slice(format!("{}\r\n", key(1, "laptop@example")).as_bytes());
        b.extend_from_slice(
            format!(
                "from=\"192.0.2.0/24,198.51.100.9\",no-pty {}\r\n",
                key(2, "ci")
            )
            .as_bytes(),
        );
        b.extend_from_slice(b"not a key at all\r\n");
        b.extend_from_slice(key(3, "no newline").as_bytes());
        b
    }

    fn request<'a>(
        account: &'a Account,
        spec: &'a KeyFileSpec,
        hash: Option<&'a str>,
        operation: Operation,
        lockout: &'a LockoutContext,
    ) -> EditRequest<'a> {
        EditRequest {
            account,
            file: spec,
            expected_sha256: hash,
            operation,
            lockout,
            keep_backups: 2,
            now_unix: 1_800_000_000,
        }
    }

    fn own_context() -> LockoutContext {
        LockoutContext {
            connected_as_target: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_file_is_read_with_its_hash_and_a_missing_file_is_missing() {
        let mut shell = LocalShell::new("read");
        let (_, account, spec) = setup(&mut shell);
        let missing = read_account_file(&mut shell, &account, &spec).unwrap();
        assert_eq!((missing.bytes, missing.sha256), (None, None));
        write_file(&shell, &fixture());
        let file = read_account_file(&mut shell, &account, &spec).unwrap();
        assert_eq!(file.bytes.as_deref(), Some(fixture().as_slice()));
        assert_eq!(file.sha256, Some(sha256_hex(&fixture())));
        assert_eq!(file.parsed.keys().count(), 3);
        assert_eq!(file.parsed.unparsed_lines(), vec![4]);
    }

    #[test]
    fn a_symlinked_file_or_directory_is_refused_for_reading_and_writing() {
        let mut shell = LocalShell::new("symlink");
        let (me, account, spec) = setup(&mut shell);
        std::fs::create_dir_all(shell.home.join("real")).unwrap();
        std::fs::write(shell.home.join("real/authorized_keys"), key(1, "x")).unwrap();
        std::os::unix::fs::symlink(shell.home.join("real"), shell.home.join(".ssh")).unwrap();
        let err = read_account_file(&mut shell, &account, &spec).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Refused(Refusal::Symlink));
        let context = own_context();
        let add = Operation::Add(PublicKeyLine::parse(&key(9, "n")).unwrap());
        let err = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, None, add, &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Refused(Refusal::Symlink));
        assert_eq!(
            std::fs::read(shell.home.join("real/authorized_keys")).unwrap(),
            key(1, "x").into_bytes()
        );
    }

    #[test]
    fn add_then_remove_change_only_the_chosen_lines_and_keep_modes_and_backups() {
        let mut shell = LocalShell::new("roundtrip");
        let (me, account, spec) = setup(&mut shell);
        write_file(&shell, &fixture());
        let hash = sha256_hex(&fixture());
        let context = own_context();

        let new_key = key(9, "added@example");
        let add = Operation::Add(PublicKeyLine::parse(&new_key).unwrap());
        let report = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&hash), add, &context),
            &mut NoSecondConnection,
        )
        .unwrap();
        assert_eq!(report.server_state, ServerFileState::ChangedAndVerified);
        let mut expected = fixture();
        expected.extend_from_slice(b"\r\n");
        expected.extend_from_slice(new_key.as_bytes());
        expected.extend_from_slice(b"\r\n");
        assert_eq!(file_bytes(&shell), expected);
        // The backup is the old file, mode 0600.
        let backup = report.backup.unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), fixture());
        assert_eq!(
            std::fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(shell.home.join(".ssh/authorized_keys"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );

        // Remove the middle key: every other byte survives.
        let hash2 = sha256_hex(&expected);
        let remove = Operation::Remove(vec![fp_of(&key(2, "ci"))]);
        let report = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&hash2), remove, &context),
            &mut NoSecondConnection,
        )
        .unwrap();
        assert_eq!(report.removed.len(), 1);
        let mut after = Vec::new();
        after.extend_from_slice(b"# keep me\r\n");
        after.extend_from_slice(format!("{}\r\n", key(1, "laptop@example")).as_bytes());
        after.extend_from_slice(b"not a key at all\r\n");
        after.extend_from_slice(key(3, "no newline").as_bytes());
        after.extend_from_slice(b"\r\n");
        after.extend_from_slice(new_key.as_bytes());
        after.extend_from_slice(b"\r\n");
        assert_eq!(file_bytes(&shell), after);
    }

    #[test]
    fn the_first_key_of_an_account_creates_the_directory_with_mode_0700() {
        let mut shell = LocalShell::new("first");
        let (me, account, spec) = setup(&mut shell);
        let add = Operation::Add(PublicKeyLine::parse(&key(1, "first")).unwrap());
        let context = own_context();
        let report = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, None, add, &context),
            &mut NoSecondConnection,
        )
        .unwrap();
        assert_eq!(report.backup, None);
        let dir_mode = std::fs::metadata(shell.home.join(".ssh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(
            file_bytes(&shell),
            format!("{}\n", key(1, "first")).into_bytes()
        );
    }

    #[test]
    fn a_change_between_open_and_write_is_refused_and_nothing_is_written() {
        let mut shell = LocalShell::new("changed");
        let (me, account, spec) = setup(&mut shell);
        write_file(&shell, &fixture());
        let seen = sha256_hex(&fixture());
        let mut theirs = fixture();
        theirs.extend_from_slice(b"\n# somebody else was here\n");
        write_file(&shell, &theirs);
        let context = own_context();
        let remove = Operation::Remove(vec![fp_of(&key(1, "x"))]);
        let err = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&seen), remove, &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(
            (err.step, err.kind.clone()),
            (Step::Check, ErrorKind::Changed)
        );
        assert_eq!(err.server_state, ServerFileState::Unchanged);
        assert_eq!(file_bytes(&shell), theirs);
        // No backup was made either.
        assert_eq!(
            std::fs::read_dir(shell.home.join(".ssh")).unwrap().count(),
            1
        );
    }

    #[test]
    fn removing_the_last_key_of_the_connected_account_is_refused_before_any_write() {
        let mut shell = LocalShell::new("lockout");
        let (me, account, spec) = setup(&mut shell);
        let only = format!("{}\n", key(1, "only"));
        write_file(&shell, only.as_bytes());
        let hash = sha256_hex(only.as_bytes());
        let context = own_context();
        let remove = Operation::Remove(vec![fp_of(&key(1, "only"))]);
        let err = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&hash), remove, &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::LockOut(lockout::Refusal::LastKey));
        assert_eq!(file_bytes(&shell), only.as_bytes());
        assert_eq!(
            std::fs::read_dir(shell.home.join(".ssh")).unwrap().count(),
            1
        );
        // With the explicit confirmation it goes through.
        let confirmed = LockoutContext {
            allow_empty: true,
            ..own_context()
        };
        let remove = Operation::Remove(vec![fp_of(&key(1, "only"))]);
        apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&hash), remove, &confirmed),
            &mut NoSecondConnection,
        )
        .unwrap();
        assert!(file_bytes(&shell).is_empty());
    }

    #[test]
    fn a_write_that_does_not_read_back_is_restored_from_the_backup() {
        let mut shell = LocalShell::new("restore");
        let (me, account, spec) = setup(&mut shell);
        write_file(&shell, &fixture());
        let hash = sha256_hex(&fixture());
        let target = shell.home.join(".ssh/authorized_keys");
        // Something else rewrites the file right after our write.
        shell.after_write = Some(Box::new(move || {
            std::fs::write(&target, b"tampered\n").unwrap()
        }));
        let context = own_context();
        let add = Operation::Add(PublicKeyLine::parse(&key(9, "n")).unwrap());
        let err = apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&hash), add, &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(
            (err.step, err.kind.clone()),
            (Step::Verify, ErrorKind::VerifyFailed)
        );
        assert_eq!(err.server_state, ServerFileState::RestoredFromBackup);
        assert_eq!(file_bytes(&shell), fixture());
    }

    #[test]
    fn only_our_own_old_backups_are_pruned() {
        let mut shell = LocalShell::new("prune");
        let (me, account, spec) = setup(&mut shell);
        write_file(&shell, &fixture());
        let dir = shell.home.join(".ssh");
        for stamp in [
            "20200101T000000Z-aaaaaaaa",
            "20200102T000000Z-bbbbbbbb",
            "20200103T000000Z-cccccccc",
        ] {
            std::fs::write(
                dir.join(format!("authorized_keys.emuterra-{stamp}.bak")),
                b"old",
            )
            .unwrap();
        }
        std::fs::write(dir.join("authorized_keys.emuterra-notours.bak"), b"mine").unwrap();
        std::fs::write(dir.join("authorized_keys.bak"), b"theirs").unwrap();
        let hash = sha256_hex(&fixture());
        let context = own_context();
        let add = Operation::Add(PublicKeyLine::parse(&key(9, "n")).unwrap());
        apply_edit(
            &mut shell,
            &me,
            request(&account, &spec, Some(&hash), add, &context),
            &mut NoSecondConnection,
        )
        .unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        // keep_backups = 2: the new backup and the newest old one remain.
        assert!(names.contains(&"authorized_keys.bak".to_string()));
        assert!(names.contains(&"authorized_keys.emuterra-notours.bak".to_string()));
        assert!(!names
            .iter()
            .any(|n| n.contains("20200101") || n.contains("20200102")));
        assert!(names.iter().any(|n| n.contains("20200103")));
        assert_eq!(
            names
                .iter()
                .filter(|n| is_our_backup("authorized_keys", n))
                .count(),
            2
        );
    }

    #[test]
    fn another_account_needs_root_and_an_odd_name_is_never_edited() {
        let mut shell = LocalShell::new("rules");
        let (me, account, spec) = setup(&mut shell);
        let other = Account {
            name: "other".into(),
            ..account.clone()
        };
        let context = LockoutContext::default();
        let add = || Operation::Add(PublicKeyLine::parse(&key(9, "n")).unwrap());
        let err = apply_edit(
            &mut shell,
            &me,
            request(&other, &spec, None, add(), &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Refused(Refusal::NotRoot));
        let odd = Account {
            name: "Bad Name".into(),
            editable: false,
            ..account.clone()
        };
        let root = Identity {
            uid: 0,
            name: "root".into(),
            home: "/root".into(),
        };
        let err = apply_edit(
            &mut shell,
            &root,
            request(&odd, &spec, None, add(), &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Refused(Refusal::AccountName));
        let outside = KeyFileSpec {
            path: shell.path("etc/keys"),
            inside_home: false,
        };
        let err = apply_edit(
            &mut shell,
            &me,
            request(&account, &outside, None, add(), &context),
            &mut NoSecondConnection,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Refused(Refusal::OutsideHome));
    }

    #[test]
    fn hostile_server_text_is_never_interpolated_into_a_command() {
        let mut shell = LocalShell::new("inject");
        let (_, account, _) = setup(&mut shell);
        // An account name that is a command: refused before any command runs
        // that would carry it, and the defaults are used.
        let evil = Account {
            name: "a;touch pwned".into(),
            editable: false,
            ..account.clone()
        };
        let before = shell.seen.len();
        let locations = key_locations(&mut shell, &evil).unwrap();
        assert_eq!(shell.seen.len(), before);
        assert!(!locations.from_sshd);
        // A path with a newline or a control character is refused.
        let bad = KeyFileSpec {
            path: format!("{}\ntouch pwned", shell.path("x")),
            inside_home: true,
        };
        assert_eq!(
            read_account_file(&mut shell, &account, &bad)
                .unwrap_err()
                .kind,
            ErrorKind::Refused(Refusal::UnsafeArgument)
        );
        // A key comment full of shell syntax is data.
        let nasty = key(5, "$(touch pwned); `touch pwned` \"'");
        write_file(&shell, format!("{nasty}\n").as_bytes());
        let spec = KeyFileSpec {
            path: shell.path(".ssh/authorized_keys"),
            inside_home: true,
        };
        let file = read_account_file(&mut shell, &account, &spec).unwrap();
        assert_eq!(file.parsed.keys().count(), 1);
        assert!(!shell.home.join("pwned").exists());
        assert!(!std::path::Path::new("pwned").exists());
    }

    #[test]
    fn identity_accounts_and_locations_come_from_the_server() {
        let mut shell = LocalShell::new("who");
        let me = who_am_i(&mut shell).unwrap();
        assert!(!me.name.is_empty());
        assert_eq!(me.home, shell.home.to_string_lossy());
        let list = list_accounts(&mut shell, 1000).unwrap();
        assert!(
            list.accounts.iter().any(|a| a.name == "root"),
            "{:?}",
            list.accounts
        );
        let capped = list_accounts(&mut shell, 1).unwrap();
        assert_eq!(capped.accounts.len(), 1);
        assert_eq!(capped.hidden, list.accounts.len() - 1);
        let account = Account::from_identity(&me, 0);
        let locations = key_locations(&mut shell, &account).unwrap();
        assert!(!locations.files.is_empty());
    }

    #[test]
    fn group_writable_files_are_reported() {
        let mut shell = LocalShell::new("strict");
        let (_, account, spec) = setup(&mut shell);
        write_file(&shell, &fixture());
        std::fs::set_permissions(
            shell.home.join(".ssh/authorized_keys"),
            std::fs::Permissions::from_mode(0o664),
        )
        .unwrap();
        let file = read_account_file(&mut shell, &account, &spec).unwrap();
        assert!(file
            .permission_issues
            .iter()
            .any(|i| i.kind == PermissionIssueKind::WritableByOthers { mode: 664 }));
    }
}

#[cfg(test)]
mod write_script_tests {
    use super::{write_input, WRITE_SCRIPT};
    use crate::remote_keys::test_sh;

    #[test]
    fn cut_input_leaves_the_old_file_and_no_temporary() {
        let Some(sh) = test_sh::find() else { return };
        let home = tempfile::tempdir().expect("a home");
        let file = home.path().join("authorized_keys");
        std::fs::write(&file, b"old\n").expect("the old file");
        let new = b"first line\nsecond line\n";
        let input = write_input(&test_sh::posix(&file), "0a0b0c0d", "-", new);
        for kept in [input.len() - 1, input.len() - new.len() + 4] {
            let out = test_sh::run(&sh, home.path(), WRITE_SCRIPT, &input[..kept]);
            assert!(!out.status.success(), "{kept} bytes were accepted");
            assert_eq!(std::fs::read(&file).unwrap(), b"old\n");
            assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 1);
        }
        let out = test_sh::run(&sh, home.path(), WRITE_SCRIPT, &input);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(std::fs::read(&file).unwrap(), new);
    }
}
