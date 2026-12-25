//! Folder level (spec section 4.4): one operation across the hosts of a
//! folder, previewed first and then run host by host.
//!
//! * The hosts are the caller's (the same set `key status --group` uses).
//! * By default the account per host is the connection's own account; with
//!   [`GroupAccount::Named`] an account is named for every host: the
//!   connection's own when it is that account, the named account when the
//!   connection is root, and `needs-root` for any other connection. An account
//!   that does not exist is `no-such-account` and is never created.
//! * **Preview** connects to each host (at most `parallel` at a time) and only
//!   reads. **Run** executes the previewed plan: each host is opened again,
//!   re-read and re-checked by [`apply_edit`] with the hash the preview saw, so
//!   a host that changed since is skipped with the reason.
//! * The lock-out rules are applied per host and never overridden for the whole
//!   folder; a host that fails does not stop the others.
//!
//! Connecting is behind [`HostConnector`], so the plan logic is tested without
//! a network and the product plugs in the real connect.

use std::sync::Mutex;

use crate::remote_keys::accounts::{
    key_locations, lookup_account, valid_account_name, who_am_i, Account, Identity,
};
use crate::remote_keys::edit::{plan_add, plan_remove, EditError, PublicKeyLine};
use crate::remote_keys::lockout::{self, LockoutContext, SecondConnection};
use crate::remote_keys::remote::{
    apply_edit, read_account_file, EditRequest, Operation, RemoteShell,
};
use crate::remote_keys::{ErrorKind, RemoteKeysError};

/// An open connection to one host of the folder.
pub trait HostSession {
    /// The command runner and the second-connection prover, as two borrows of
    /// the session.
    fn parts(&mut self) -> (&mut dyn RemoteShell, &mut dyn SecondConnection);
    /// Lock-out inputs for the account the connection is logged in as
    /// (`connected_as_target` is set by this module).
    fn lockout_context(&self) -> LockoutContext;
}

/// Opens connections to hosts by alias, with the host's normal resolution,
/// host-key verifier and credentials.
pub trait HostConnector: Sync {
    /// Connects to `alias`.
    fn open(&self, alias: &str) -> Result<Box<dyn HostSession>, RemoteKeysError>;
}

/// The one change a folder run makes on every host.
#[derive(Clone, Debug)]
pub enum GroupOp {
    /// Add this key.
    Add(PublicKeyLine),
    /// Remove the key with this fingerprint.
    Remove(String),
}

/// Which account a folder run edits on each host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupAccount {
    /// The account each host connects as (the default).
    Connected,
    /// Another account, by name; it is never created.
    Named(String),
}

impl GroupAccount {
    /// The account named, when one is.
    pub fn name(&self) -> Option<&str> {
        match self {
            GroupAccount::Connected => None,
            GroupAccount::Named(name) => Some(name),
        }
    }

    /// Whether the name is one this program will send to a server.
    pub fn is_valid(&self) -> bool {
        match self {
            GroupAccount::Connected => true,
            GroupAccount::Named(name) => valid_account_name(name),
        }
    }
}

/// A consequence of a folder edit that does not stop it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupWarning {
    /// The removal leaves another account with no key (it may use a password).
    LastKeyOfAccount,
}

impl GroupWarning {
    /// A stable name, for `--json`.
    pub fn as_str(self) -> &'static str {
        match self {
            GroupWarning::LastKeyOfAccount => "last-key-of-account",
        }
    }
}

/// What happens, or happened, on one host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Preview: the key will be added.
    WillAdd,
    /// Preview: the key will be removed.
    WillRemove,
    /// The key is already accepted: nothing to do.
    AlreadyPresent,
    /// The key is not accepted: nothing to do.
    NotPresent,
    /// The lock-out rules refuse the removal on this host.
    WouldLockOut(String),
    /// The host could not be reached.
    Unreachable(String),
    /// The host failed for another reason.
    Failed(String),
    /// Run: the key was added and verified.
    Added,
    /// Run: the key was removed and verified.
    Removed,
    /// Run: the file changed since the preview; the host was skipped.
    SkippedChanged,
    /// Preview: the named account does not exist on this host (never created).
    NoSuchAccount,
    /// Preview: the named account can only be edited by a root connection.
    NeedsRoot,
    /// Run: the connection's identity or the target account changed since the
    /// preview; the host was skipped.
    SkippedIdentity,
}

impl Outcome {
    /// A stable name, for `--json` and the dialog.
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::WillAdd => "will-add",
            Outcome::WillRemove => "will-remove",
            Outcome::AlreadyPresent => "already-present",
            Outcome::NotPresent => "not-present",
            Outcome::WouldLockOut(_) => "skipped-would-lock-out",
            Outcome::Unreachable(_) => "unreachable",
            Outcome::Failed(_) => "failed",
            Outcome::Added => "added",
            Outcome::Removed => "removed",
            Outcome::SkippedChanged => "skipped-changed",
            Outcome::NoSuchAccount => "no-such-account",
            Outcome::NeedsRoot => "needs-root",
            Outcome::SkippedIdentity => "skipped-identity-changed",
        }
    }

    /// Whether a run has something to do for this preview outcome.
    pub fn is_actionable(&self) -> bool {
        matches!(self, Outcome::WillAdd | Outcome::WillRemove)
    }
}

/// One host of the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostEntry {
    /// The host's alias.
    pub host: String,
    /// The account edited (or the one asked for), empty when unreachable.
    pub account: String,
    /// The account the connection was logged in as, empty when unreachable.
    pub connected_as: String,
    /// The user id of the target account the preview saw, for the run's
    /// re-check.
    pub account_uid: Option<u32>,
    /// The file that would be edited.
    pub file: Option<String>,
    /// The hash of the file the preview saw (`None`: the file did not exist).
    pub expected_sha256: Option<String>,
    /// The outcome.
    pub outcome: Outcome,
    /// A consequence to tell the person about, when there is one.
    pub warning: Option<GroupWarning>,
}

/// The previewed plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupPlan {
    /// One entry per host, in the order the hosts were given.
    pub entries: Vec<HostEntry>,
}

fn failure(host: &str, error: RemoteKeysError) -> HostEntry {
    let outcome = match &error.kind {
        ErrorKind::Connect => Outcome::Unreachable(error.to_string()),
        ErrorKind::LockOut(r) => Outcome::WouldLockOut(r.to_string()),
        _ => Outcome::Failed(error.to_string()),
    };
    HostEntry {
        host: host.to_string(),
        account: String::new(),
        connected_as: String::new(),
        account_uid: None,
        file: None,
        expected_sha256: None,
        outcome,
        warning: None,
    }
}

fn with_failure(base: &HostEntry, error: RemoteKeysError) -> HostEntry {
    let outcome = match &error.kind {
        ErrorKind::Connect => Outcome::Unreachable(error.to_string()),
        ErrorKind::LockOut(r) => Outcome::WouldLockOut(r.to_string()),
        _ => Outcome::Failed(error.to_string()),
    };
    HostEntry {
        outcome,
        warning: None,
        ..base.clone()
    }
}

enum Resolved {
    Account {
        account: Account,
        connected_as_target: bool,
    },
    NoSuchAccount,
    NeedsRoot,
}

fn resolve_account(
    shell: &mut dyn RemoteShell,
    identity: &Identity,
    target: &GroupAccount,
) -> Result<Resolved, RemoteKeysError> {
    match target {
        GroupAccount::Connected => Ok(Resolved::Account {
            account: Account::from_identity(identity, 0),
            connected_as_target: true,
        }),
        GroupAccount::Named(name) => {
            if !valid_account_name(name) {
                return Err(RemoteKeysError::refused(
                    crate::remote_keys::Step::Check,
                    crate::remote_keys::Refusal::AccountName,
                ));
            }
            if identity.name == *name {
                return Ok(Resolved::Account {
                    account: Account::from_identity(identity, 0),
                    connected_as_target: true,
                });
            }
            if identity.is_root() {
                return Ok(match lookup_account(shell, name)? {
                    // Another name of the same user (`toor` beside `root`) is the
                    // connection's own account: its file is the one that lets
                    // this person in, so the lock-out refusal holds.
                    Some(account) => Resolved::Account {
                        connected_as_target: account.uid == identity.uid
                            || account.home == identity.home,
                        account,
                    },
                    None => Resolved::NoSuchAccount,
                });
            }
            Ok(Resolved::NeedsRoot)
        }
    }
}

/// The file of the account an edit goes to: the first of its files that is
/// inside the home, else the first; read-only keys (a command) are not files.
pub fn target_file(
    shell: &mut dyn RemoteShell,
    account: &Account,
) -> Result<crate::remote_keys::accounts::KeyFileSpec, RemoteKeysError> {
    let locations = key_locations(shell, account)?;
    locations
        .files
        .iter()
        .find(|f| f.inside_home)
        .or(locations.files.first())
        .cloned()
        .ok_or_else(|| {
            RemoteKeysError::refused(
                crate::remote_keys::Step::Check,
                crate::remote_keys::Refusal::ManagedByCommand,
            )
        })
}

fn warning_of(warnings: &[lockout::Warning]) -> Option<GroupWarning> {
    warnings
        .iter()
        .any(|w| matches!(w, lockout::Warning::OtherAccountMayUsePassword))
        .then_some(GroupWarning::LastKeyOfAccount)
}

fn preview_host(
    connector: &dyn HostConnector,
    host: &str,
    op: &GroupOp,
    target: &GroupAccount,
) -> HostEntry {
    let mut session = match connector.open(host) {
        Ok(s) => s,
        Err(e) => return failure(host, e),
    };
    let identity = match who_am_i(session.parts().0) {
        Ok(i) => i,
        Err(e) => return failure(host, e),
    };
    let mut entry = HostEntry {
        host: host.to_string(),
        account: target.name().unwrap_or_default().to_string(),
        connected_as: identity.name.clone(),
        account_uid: None,
        file: None,
        expected_sha256: None,
        outcome: Outcome::NotPresent,
        warning: None,
    };
    let resolved = match resolve_account(session.parts().0, &identity, target) {
        Ok(r) => r,
        Err(e) => return with_failure(&entry, e),
    };
    let (account, connected_as_target) = match resolved {
        Resolved::Account {
            account,
            connected_as_target,
        } => (account, connected_as_target),
        Resolved::NoSuchAccount => {
            entry.outcome = Outcome::NoSuchAccount;
            return entry;
        }
        Resolved::NeedsRoot => {
            entry.outcome = Outcome::NeedsRoot;
            return entry;
        }
    };
    entry.account = account.name.clone();
    entry.account_uid = Some(account.uid);
    let result = (|| -> Result<(), RemoteKeysError> {
        let spec = target_file(session.parts().0, &account)?;
        entry.file = Some(spec.path.clone());
        let file = read_account_file(session.parts().0, &account, &spec)?;
        entry.expected_sha256 = file.sha256.clone();
        let planned = match op {
            GroupOp::Add(key) => plan_add(&file.parsed, key),
            GroupOp::Remove(fp) => plan_remove(&file.parsed, std::slice::from_ref(fp)),
        };
        match planned {
            Err(EditError::AlreadyPresent(_)) => entry.outcome = Outcome::AlreadyPresent,
            Err(EditError::NotPresent(_)) => entry.outcome = Outcome::NotPresent,
            Err(other) => entry.outcome = Outcome::Failed(other.to_string()),
            Ok(edit) => {
                let mut context = session.lockout_context();
                context.connected_as_target = connected_as_target;
                let removed: Vec<String> =
                    edit.removed.iter().map(|r| r.fingerprint.clone()).collect();
                let verdict = lockout::check(
                    &context,
                    &removed,
                    &edit.remaining_fingerprints(),
                    session.parts().1,
                );
                match (verdict, op) {
                    (Err(refusal), _) => entry.outcome = Outcome::WouldLockOut(refusal.to_string()),
                    (Ok(_), GroupOp::Add(_)) => entry.outcome = Outcome::WillAdd,
                    (Ok(warnings), GroupOp::Remove(_)) => {
                        entry.outcome = Outcome::WillRemove;
                        entry.warning = warning_of(&warnings);
                    }
                }
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => entry,
        Err(e) => with_failure(&entry, e),
    }
}

/// Reads every host (at most `parallel` at a time) and builds the plan.
/// Nothing is written. An account name that fails validation opens no
/// connection.
pub fn preview(
    connector: &dyn HostConnector,
    hosts: &[String],
    op: &GroupOp,
    target: &GroupAccount,
    parallel: usize,
) -> GroupPlan {
    if !target.is_valid() {
        let error = RemoteKeysError::refused(
            crate::remote_keys::Step::Check,
            crate::remote_keys::Refusal::AccountName,
        );
        let entries = hosts
            .iter()
            .map(|host| {
                let mut entry = failure(host, error.clone());
                entry.account = target.name().unwrap_or_default().to_string();
                entry
            })
            .collect();
        return GroupPlan { entries };
    }
    let slots: Mutex<Vec<Option<HostEntry>>> = Mutex::new(vec![None; hosts.len()]);
    let next = Mutex::new(0usize);
    std::thread::scope(|scope| {
        for _ in 0..parallel.clamp(1, hosts.len().max(1)) {
            scope.spawn(|| loop {
                let index = {
                    let mut n = next.lock().unwrap_or_else(|e| e.into_inner());
                    let i = *n;
                    *n += 1;
                    i
                };
                let Some(host) = hosts.get(index) else { break };
                let entry = preview_host(connector, host, op, target);
                slots.lock().unwrap_or_else(|e| e.into_inner())[index] = Some(entry);
            });
        }
    });
    let entries = slots
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .zip(hosts)
        .map(|(entry, host)| {
            entry.unwrap_or_else(|| {
                failure(
                    host,
                    RemoteKeysError::server(
                        crate::remote_keys::Step::Read,
                        "the preview did not finish",
                    ),
                )
            })
        })
        .collect();
    GroupPlan { entries }
}

/// Executes the previewed plan host by host. `observer` is told about each
/// host as soon as it is done. Hosts whose preview outcome needs no action are
/// reported unchanged and never opened.
pub fn run(
    connector: &dyn HostConnector,
    plan: &GroupPlan,
    op: &GroupOp,
    target: &GroupAccount,
    keep_backups: usize,
    now_unix: i64,
    observer: &mut dyn FnMut(&HostEntry),
) -> GroupPlan {
    let mut done = Vec::new();
    for entry in &plan.entries {
        let result = if entry.outcome.is_actionable() {
            run_host(connector, entry, op, target, keep_backups, now_unix)
        } else {
            entry.clone()
        };
        observer(&result);
        done.push(result);
    }
    GroupPlan { entries: done }
}

fn run_host(
    connector: &dyn HostConnector,
    entry: &HostEntry,
    op: &GroupOp,
    target: &GroupAccount,
    keep_backups: usize,
    now_unix: i64,
) -> HostEntry {
    if !target.is_valid() {
        return with_failure(
            entry,
            RemoteKeysError::refused(
                crate::remote_keys::Step::Check,
                crate::remote_keys::Refusal::AccountName,
            ),
        );
    }
    let mut session = match connector.open(&entry.host) {
        Ok(s) => s,
        Err(e) => return with_failure(entry, e),
    };
    let identity: Identity = match who_am_i(session.parts().0) {
        Ok(i) => i,
        Err(e) => return with_failure(entry, e),
    };
    if identity.name != entry.connected_as {
        return HostEntry {
            outcome: Outcome::SkippedIdentity,
            warning: None,
            ..entry.clone()
        };
    }
    let resolved = match resolve_account(session.parts().0, &identity, target) {
        Ok(r) => r,
        Err(e) => return with_failure(entry, e),
    };
    let (account, connected_as_target) = match resolved {
        Resolved::Account {
            account,
            connected_as_target,
        } => (account, connected_as_target),
        Resolved::NoSuchAccount | Resolved::NeedsRoot => {
            return HostEntry {
                outcome: Outcome::SkippedIdentity,
                warning: None,
                ..entry.clone()
            }
        }
    };
    if account.name != entry.account || Some(account.uid) != entry.account_uid {
        return HostEntry {
            outcome: Outcome::SkippedIdentity,
            warning: None,
            ..entry.clone()
        };
    }
    let spec = match target_file(session.parts().0, &account) {
        Ok(s) => s,
        Err(e) => return with_failure(entry, e),
    };
    if entry.file.as_deref() != Some(spec.path.as_str()) {
        return HostEntry {
            outcome: Outcome::SkippedIdentity,
            warning: None,
            ..entry.clone()
        };
    }
    let mut context = session.lockout_context();
    context.connected_as_target = connected_as_target;
    let operation = match op {
        GroupOp::Add(key) => Operation::Add(key.clone()),
        GroupOp::Remove(fp) => Operation::Remove(vec![fp.clone()]),
    };
    let request = EditRequest {
        account: &account,
        file: &spec,
        expected_sha256: entry.expected_sha256.as_deref(),
        operation,
        lockout: &context,
        keep_backups,
        now_unix,
    };
    let (shell, second) = session.parts();
    let (outcome, warning) = match apply_edit(shell, &identity, request, second) {
        Ok(report) => {
            let fingerprints: Vec<String> = if let Some(fp) = &report.added {
                vec![fp.clone()]
            } else {
                report
                    .removed
                    .iter()
                    .map(|r| r.fingerprint.clone())
                    .collect()
            };
            let operation = match op {
                GroupOp::Add(_) => "add",
                GroupOp::Remove(_) => "remove",
            };
            crate::remote_keys::audit::record_edit(
                &entry.host,
                &account.name,
                &identity.name,
                operation,
                &fingerprints,
            );
            (
                match op {
                    GroupOp::Add(_) => Outcome::Added,
                    GroupOp::Remove(_) => Outcome::Removed,
                },
                warning_of(&report.warnings).or(entry.warning),
            )
        }
        Err(e) if e.kind == ErrorKind::Changed => (Outcome::SkippedChanged, entry.warning),
        Err(e) => return with_failure(entry, e),
    };
    HostEntry {
        outcome,
        warning,
        ..entry.clone()
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::*;

    struct Passwd(&'static str);
    impl RemoteShell for Passwd {
        fn exec(
            &mut self,
            _command: &str,
            _stdin: &[u8],
        ) -> std::io::Result<emuterra_sshcore::sync_session::ExecBytes> {
            Ok(emuterra_sshcore::sync_session::ExecBytes {
                stdout: self.0.as_bytes().to_vec(),
                stderr: Vec::new(),
                status: 0,
            })
        }
    }

    fn own(line: &'static str, name: &str) -> bool {
        let root = Identity {
            uid: 0,
            name: "root".into(),
            home: "/root".into(),
        };
        match resolve_account(&mut Passwd(line), &root, &GroupAccount::Named(name.into())) {
            Ok(Resolved::Account {
                connected_as_target,
                ..
            }) => connected_as_target,
            _ => panic!("the account resolves"),
        }
    }

    /// A second name of root, or an account that shares root's home, keeps the
    /// lock-out refusal of the connection's own account.
    #[test]
    fn another_name_of_the_connected_user_is_the_connections_own_account() {
        assert!(own("toor:x:0:0::/home/toor:/bin/sh\n", "toor"));
        assert!(own("backup:x:34:34::/root:/bin/sh\n", "backup"));
        assert!(!own("deploy:x:1001:1001::/home/deploy:/bin/sh\n", "deploy"));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;

    use super::*;
    use crate::remote_keys::lockout::NoSecondConnection;
    use crate::remote_keys::remote::local::LocalShell;
    use crate::remote_keys::Step;

    fn key(seed: u8, comment: &str) -> String {
        let mut raw = Vec::new();
        raw.extend_from_slice(&11u32.to_be_bytes());
        raw.extend_from_slice(b"ssh-ed25519");
        raw.extend_from_slice(&32u32.to_be_bytes());
        raw.extend_from_slice(&[seed; 32]);
        format!("ssh-ed25519 {} {comment}", STANDARD.encode(raw))
    }

    struct Session {
        shell: LocalShell,
        second: NoSecondConnection,
        own: Vec<String>,
    }

    impl HostSession for Session {
        fn parts(&mut self) -> (&mut dyn RemoteShell, &mut dyn SecondConnection) {
            (&mut self.shell, &mut self.second)
        }
        fn lockout_context(&self) -> LockoutContext {
            LockoutContext {
                possible_session_keys: self.own.clone(),
                ..Default::default()
            }
        }
    }

    /// Hosts are directories; "gone" is not in the map.
    struct Fake {
        homes: HashMap<String, PathBuf>,
    }

    impl HostConnector for Fake {
        fn open(&self, alias: &str) -> Result<Box<dyn HostSession>, RemoteKeysError> {
            match self.homes.get(alias) {
                Some(home) => Ok(Box::new(Session {
                    shell: LocalShell::at(home.clone()),
                    second: NoSecondConnection,
                    own: Vec::new(),
                })),
                None => Err(RemoteKeysError::new(
                    Step::Connect,
                    ErrorKind::Connect,
                    "connection refused",
                    crate::remote_keys::ServerFileState::Unchanged,
                )),
            }
        }
    }

    fn host(root: &std::path::Path, name: &str, content: &str) -> PathBuf {
        let home = root.join(name);
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::write(home.join(".ssh/authorized_keys"), content).unwrap();
        home
    }

    // -------------------------------------------------------------------
    // Another account (Addendum B): a scripted server with a chosen identity
    // and a chosen passwd table, over real files in a private directory.
    // -------------------------------------------------------------------

    use std::io;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use emuterra_sshcore::sync_session::ExecBytes;

    use crate::remote_keys::accounts::Identity;
    use crate::remote_keys::remote::RemoteShell;

    #[derive(Clone)]
    struct World {
        identity: Identity,
        passwd: HashMap<String, String>,
    }

    struct ScriptedShell {
        inner: LocalShell,
        world: World,
        commands: Arc<Mutex<Vec<String>>>,
    }

    impl RemoteShell for ScriptedShell {
        fn exec(&mut self, command: &str, stdin: &[u8]) -> io::Result<ExecBytes> {
            self.commands
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(command.to_string());
            if command.contains("$(id -u)") {
                let out = format!(
                    "{}\n{}\n{}\n",
                    self.world.identity.uid, self.world.identity.name, self.world.identity.home
                );
                return Ok(ExecBytes {
                    stdout: out.into_bytes(),
                    stderr: Vec::new(),
                    status: 0,
                });
            }
            if command.contains("getent passwd \"$n\"") {
                let name = String::from_utf8_lossy(stdin).trim().to_string();
                let line = self.world.passwd.get(&name).cloned().unwrap_or_default();
                return Ok(ExecBytes {
                    stdout: format!("{line}\n").into_bytes(),
                    stderr: Vec::new(),
                    status: 0,
                });
            }
            if command.contains("sshd -T") {
                return Ok(ExecBytes {
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                    status: 1,
                });
            }
            self.inner.exec(command, stdin)
        }
    }

    struct ScriptedSession {
        shell: ScriptedShell,
        second: NoSecondConnection,
        own: Vec<String>,
    }

    impl HostSession for ScriptedSession {
        fn parts(&mut self) -> (&mut dyn RemoteShell, &mut dyn SecondConnection) {
            (&mut self.shell, &mut self.second)
        }
        fn lockout_context(&self) -> LockoutContext {
            LockoutContext {
                possible_session_keys: self.own.clone(),
                ..Default::default()
            }
        }
    }

    /// Hosts are directories with a shared, mutable world; "gone" is not in
    /// the map. Every open is counted.
    struct ScriptedConnector {
        homes: HashMap<String, PathBuf>,
        world: Arc<Mutex<World>>,
        opens: Arc<AtomicUsize>,
        commands: Arc<Mutex<Vec<String>>>,
    }

    impl HostConnector for ScriptedConnector {
        fn open(&self, alias: &str) -> Result<Box<dyn HostSession>, RemoteKeysError> {
            self.opens.fetch_add(1, Ordering::SeqCst);
            let Some(home) = self.homes.get(alias) else {
                return Err(RemoteKeysError::new(
                    Step::Connect,
                    ErrorKind::Connect,
                    "connection refused",
                    crate::remote_keys::ServerFileState::Unchanged,
                ));
            };
            Ok(Box::new(ScriptedSession {
                shell: ScriptedShell {
                    inner: LocalShell::at(home.clone()),
                    world: self.world.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                    commands: Arc::clone(&self.commands),
                },
                second: NoSecondConnection,
                own: Vec::new(),
            }))
        }
    }

    fn current_ids() -> (u32, u32) {
        let id = |flag: &str| -> u32 {
            let out = std::process::Command::new("id")
                .arg(flag)
                .output()
                .expect("id runs");
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse()
                .expect("a numeric id")
        };
        (id("-u"), id("-g"))
    }

    fn passwd_line(name: &str, uid: u32, gid: u32, home: &std::path::Path, shell: &str) -> String {
        format!(
            "{name}:x:{uid}:{gid}:{name}:{}:{shell}",
            home.to_string_lossy()
        )
    }

    fn scoped_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "emuterra-rk-account-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn root_world(passwd: HashMap<String, String>) -> World {
        World {
            identity: Identity {
                uid: 0,
                name: "root".into(),
                home: "/root".into(),
            },
            passwd,
        }
    }

    fn connector_for(root: &std::path::Path, world: World) -> (ScriptedConnector, PathBuf) {
        let alias_home = root.join("ssh-home");
        std::fs::create_dir_all(&alias_home).unwrap();
        let mut homes = HashMap::new();
        homes.insert("alpha".to_string(), alias_home.clone());
        (
            ScriptedConnector {
                homes,
                world: Arc::new(Mutex::new(world)),
                opens: Arc::new(AtomicUsize::new(0)),
                commands: Arc::new(Mutex::new(Vec::new())),
            },
            alias_home,
        )
    }

    #[test]
    fn a_root_named_other_account_is_edited_with_its_owner_modes_and_only_its_file() {
        let root = scoped_root("other-root");
        let (uid, gid) = current_ids();
        let deploy_home = root.join("home-deploy");
        std::fs::create_dir_all(&deploy_home).unwrap();
        let own_home = root.join("home-root");
        std::fs::create_dir_all(own_home.join(".ssh")).unwrap();
        let own_key = key(5, "root-laptop");
        std::fs::write(
            own_home.join(".ssh/authorized_keys"),
            format!("{own_key}\n"),
        )
        .unwrap();
        let mut passwd = HashMap::new();
        passwd.insert(
            "deploy".to_string(),
            passwd_line("deploy", uid, gid, &deploy_home, "/bin/bash"),
        );
        let world = World {
            identity: Identity {
                uid: 0,
                name: "root".into(),
                home: own_home.to_string_lossy().into_owned(),
            },
            passwd,
        };
        let (connector, _) = connector_for(&root, world);
        let new_key = key(9, "deploy-new");
        let op = GroupOp::Add(PublicKeyLine::parse(&new_key).unwrap());
        let target = GroupAccount::Named("deploy".into());
        let hosts = vec!["alpha".to_string()];

        let plan = preview(&connector, &hosts, &op, &target, 1);
        let entry = &plan.entries[0];
        assert_eq!(entry.outcome, Outcome::WillAdd);
        assert_eq!(entry.account, "deploy");
        assert_eq!(entry.connected_as, "root");
        assert_eq!(entry.account_uid, Some(uid));
        assert_eq!(
            entry.file.as_deref(),
            Some(
                deploy_home
                    .join(".ssh/authorized_keys")
                    .to_string_lossy()
                    .as_ref()
            )
        );
        assert!(!deploy_home.join(".ssh").exists(), "preview wrote nothing");
        assert_eq!(connector.opens.load(Ordering::SeqCst), 1);

        let done = run(
            &connector,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome, Outcome::Added);
        let file = deploy_home.join(".ssh/authorized_keys");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("{new_key}\n")
        );
        let dir_meta = std::fs::metadata(deploy_home.join(".ssh")).unwrap();
        let file_meta = std::fs::metadata(&file).unwrap();
        use std::os::unix::fs::MetadataExt;
        assert_eq!(dir_meta.mode() & 0o777, 0o700);
        assert_eq!(file_meta.mode() & 0o777, 0o600);
        assert_eq!((file_meta.uid(), file_meta.gid()), (uid, gid));
        assert_eq!((dir_meta.uid(), dir_meta.gid()), (uid, gid));
        assert_eq!(
            std::fs::read_to_string(own_home.join(".ssh/authorized_keys")).unwrap(),
            format!("{own_key}\n"),
            "the connection's own account is untouched"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_account_is_never_created_and_the_run_never_opens_the_host() {
        let root = scoped_root("missing");
        let (connector, _) = connector_for(&root, root_world(HashMap::new()));
        let op = GroupOp::Add(PublicKeyLine::parse(&key(9, "ghost")).unwrap());
        let target = GroupAccount::Named("ghost".into());
        let hosts = vec!["alpha".to_string()];

        let plan = preview(&connector, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome, Outcome::NoSuchAccount);
        assert_eq!(plan.entries[0].outcome.as_str(), "no-such-account");
        assert_eq!(plan.entries[0].account, "ghost");
        assert_eq!(connector.opens.load(Ordering::SeqCst), 1);
        let before = connector
            .commands
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let done = run(
            &connector,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome, Outcome::NoSuchAccount);
        assert_eq!(
            connector.opens.load(Ordering::SeqCst),
            1,
            "run opened nothing"
        );
        assert_eq!(
            *connector.commands.lock().unwrap_or_else(|e| e.into_inner()),
            before,
            "run sent no command"
        );
        assert!(!root.join("home-ghost").exists());
        for command in before.iter() {
            assert!(
                !command.contains("mkdir") && !command.contains("cat >"),
                "nothing was written: {command}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_non_root_connection_gets_needs_root_and_nothing_is_read_for_the_other_account() {
        let root = scoped_root("needs-root");
        let (uid, gid) = current_ids();
        let deploy_home = root.join("home-deploy");
        let admin_home = root.join("home-admin");
        std::fs::create_dir_all(deploy_home.join(".ssh")).unwrap();
        std::fs::create_dir_all(admin_home.join(".ssh")).unwrap();
        let admin_key = key(4, "admin-only");
        let admin_file = admin_home.join(".ssh/authorized_keys");
        std::fs::write(&admin_file, format!("{admin_key}\n")).unwrap();
        let mut passwd = HashMap::new();
        passwd.insert(
            "admin".to_string(),
            passwd_line("admin", uid, gid, &admin_home, "/bin/bash"),
        );
        let world = World {
            identity: Identity {
                uid,
                name: "deploy".into(),
                home: deploy_home.to_string_lossy().into_owned(),
            },
            passwd,
        };
        let (connector, _) = connector_for(&root, world);
        let op = GroupOp::Remove(
            PublicKeyLine::parse(&admin_key)
                .unwrap()
                .fingerprint()
                .to_string(),
        );
        let target = GroupAccount::Named("admin".into());
        let hosts = vec!["alpha".to_string()];

        let plan = preview(&connector, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome, Outcome::NeedsRoot);
        assert_eq!(plan.entries[0].outcome.as_str(), "needs-root");
        assert_eq!(plan.entries[0].account, "admin");
        assert_eq!(plan.entries[0].connected_as, "deploy");
        assert_eq!(connector.opens.load(Ordering::SeqCst), 1);
        let commands = connector
            .commands
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        assert_eq!(commands.len(), 1, "only who_am_i ran: {commands:?}");
        for command in &commands {
            assert!(!command.contains("admin") && !command.contains("authorized_keys"));
        }
        assert_eq!(
            std::fs::read_to_string(&admin_file).unwrap(),
            format!("{admin_key}\n")
        );
        let done = run(
            &connector,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome, Outcome::NeedsRoot);
        assert_eq!(
            connector.opens.load(Ordering::SeqCst),
            1,
            "run opened nothing"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_named_account_that_is_the_connection_itself_keeps_the_lockout_refusal() {
        let root = scoped_root("own-named");
        let only = key(1, "only");
        let deploy_home = root.join("home-deploy");
        std::fs::create_dir_all(deploy_home.join(".ssh")).unwrap();
        let deploy_file = deploy_home.join(".ssh/authorized_keys");
        std::fs::write(&deploy_file, format!("{only}\n")).unwrap();
        let own_world = World {
            identity: Identity {
                uid: 1000,
                name: "deploy".into(),
                home: deploy_home.to_string_lossy().into_owned(),
            },
            passwd: HashMap::new(),
        };
        let (connector, _) = connector_for(&root, own_world);
        let fp = PublicKeyLine::parse(&only)
            .unwrap()
            .fingerprint()
            .to_string();
        let op = GroupOp::Remove(fp);
        let hosts = vec!["alpha".to_string()];
        let named_self = GroupAccount::Named("deploy".into());
        let plan = preview(&connector, &hosts, &op, &named_self, 1);
        assert_eq!(plan.entries[0].outcome.as_str(), "skipped-would-lock-out");
        assert_eq!(plan.entries[0].connected_as, "deploy");
        assert_eq!(plan.entries[0].account, "deploy");
        assert_eq!(
            std::fs::read_to_string(&deploy_file).unwrap(),
            format!("{only}\n")
        );

        // `root` named explicitly while connected as root is still the own
        // account: the last key is refused, not warned about.
        let root_home = root.join("home-root");
        std::fs::create_dir_all(root_home.join(".ssh")).unwrap();
        let root_file = root_home.join(".ssh/authorized_keys");
        std::fs::write(&root_file, format!("{only}\n")).unwrap();
        let world = World {
            identity: Identity {
                uid: 0,
                name: "root".into(),
                home: root_home.to_string_lossy().into_owned(),
            },
            passwd: HashMap::new(),
        };
        let (connector, _) = connector_for(&root, world);
        let named_root = GroupAccount::Named("root".into());
        let plan = preview(&connector, &hosts, &op, &named_root, 1);
        assert_eq!(plan.entries[0].outcome.as_str(), "skipped-would-lock-out");
        assert_eq!(plan.entries[0].connected_as, "root");
        assert_eq!(
            std::fs::read_to_string(&root_file).unwrap(),
            format!("{only}\n")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removing_the_last_key_of_another_account_is_a_warning_shown_in_preview_and_result() {
        let root = scoped_root("warn-other");
        let (uid, gid) = current_ids();
        let only = key(2, "deploy-only");
        let deploy_home = root.join("home-deploy");
        std::fs::create_dir_all(deploy_home.join(".ssh")).unwrap();
        let deploy_file = deploy_home.join(".ssh/authorized_keys");
        std::fs::write(&deploy_file, format!("{only}\n")).unwrap();
        let mut passwd = HashMap::new();
        passwd.insert(
            "deploy".to_string(),
            passwd_line("deploy", uid, gid, &deploy_home, "/bin/bash"),
        );
        let (connector, _) = connector_for(&root, root_world(passwd));
        let fp = PublicKeyLine::parse(&only)
            .unwrap()
            .fingerprint()
            .to_string();
        let fp_for_audit = fp.clone();
        let op = GroupOp::Remove(fp);
        let target = GroupAccount::Named("deploy".into());
        let hosts = vec!["alpha".to_string()];

        let plan = preview(&connector, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome, Outcome::WillRemove);
        assert_eq!(
            plan.entries[0].warning,
            Some(GroupWarning::LastKeyOfAccount)
        );
        assert_eq!(
            std::fs::read_to_string(&deploy_file).unwrap(),
            format!("{only}\n")
        );

        let captured = crate::remote_keys::audit::capture::capture(|| {
            let done = run(
                &connector,
                &plan,
                &op,
                &target,
                3,
                1_800_000_000,
                &mut |_| {},
            );
            assert_eq!(done.entries[0].outcome, Outcome::Removed);
            assert_eq!(
                done.entries[0].warning,
                Some(GroupWarning::LastKeyOfAccount)
            );
            assert_eq!(std::fs::read_to_string(&deploy_file).unwrap(), "");
        });
        assert!(
            captured.contains("host=alpha")
                && captured.contains("account=deploy")
                && captured.contains("connected_as=root")
                && captured.contains("operation=remove")
                && captured.contains(&format!("fingerprint={fp_for_audit}")),
            "{captured}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_identity_or_account_change_between_preview_and_run_is_skipped() {
        // Identity changed.
        let root = scoped_root("changed-identity");
        let (uid, gid) = current_ids();
        let deploy_home = root.join("home-deploy");
        std::fs::create_dir_all(&deploy_home).unwrap();
        let mut passwd = HashMap::new();
        passwd.insert(
            "deploy".to_string(),
            passwd_line("deploy", uid, gid, &deploy_home, "/bin/bash"),
        );
        let world = root_world(passwd.clone());
        let (connector, _) = connector_for(&root, world);
        let op = GroupOp::Add(PublicKeyLine::parse(&key(9, "new")).unwrap());
        let target = GroupAccount::Named("deploy".into());
        let hosts = vec!["alpha".to_string()];
        let plan = preview(&connector, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome, Outcome::WillAdd);

        {
            let mut w = connector.world.lock().unwrap_or_else(|e| e.into_inner());
            w.identity.name = "someone".into();
            w.identity.uid = uid;
        }
        let done = run(
            &connector,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome, Outcome::SkippedIdentity);
        assert_eq!(done.entries[0].outcome.as_str(), "skipped-identity-changed");
        assert!(!deploy_home.join(".ssh/authorized_keys").exists());

        // Account changed (same name, another uid/home): skipped too.
        let root2 = scoped_root("changed-account");
        let deploy_home_a = root2.join("home-deploy-a");
        let deploy_home_b = root2.join("home-deploy-b");
        std::fs::create_dir_all(&deploy_home_a).unwrap();
        let mut passwd_a = HashMap::new();
        passwd_a.insert(
            "deploy".to_string(),
            passwd_line("deploy", uid, gid, &deploy_home_a, "/bin/bash"),
        );
        let (connector2, _) = connector_for(&root2, root_world(passwd_a));
        let plan = preview(&connector2, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome, Outcome::WillAdd);
        {
            let mut w = connector2.world.lock().unwrap_or_else(|e| e.into_inner());
            w.passwd.insert(
                "deploy".to_string(),
                passwd_line("deploy", uid + 1, gid, &deploy_home_b, "/bin/bash"),
            );
        }
        let done = run(
            &connector2,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome, Outcome::SkippedIdentity);
        assert!(!deploy_home_a.join(".ssh/authorized_keys").exists());
        assert!(!deploy_home_b.join(".ssh/authorized_keys").exists());

        // The same uid, another home: the account's file would be elsewhere.
        let root3 = scoped_root("changed-home");
        let deploy_home_c = root3.join("home-deploy-c");
        let deploy_home_d = root3.join("home-deploy-d");
        std::fs::create_dir_all(&deploy_home_c).unwrap();
        let mut passwd_c = HashMap::new();
        passwd_c.insert(
            "deploy".to_string(),
            passwd_line("deploy", uid, gid, &deploy_home_c, "/bin/bash"),
        );
        let (connector3, _) = connector_for(&root3, root_world(passwd_c));
        let plan = preview(&connector3, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome, Outcome::WillAdd);
        {
            let mut w = connector3.world.lock().unwrap_or_else(|e| e.into_inner());
            w.passwd.insert(
                "deploy".to_string(),
                passwd_line("deploy", uid, gid, &deploy_home_d, "/bin/bash"),
            );
        }
        let done = run(
            &connector3,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome, Outcome::SkippedIdentity);
        assert!(!deploy_home_c.join(".ssh/authorized_keys").exists());
        assert!(!deploy_home_d.join(".ssh/authorized_keys").exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
        let _ = std::fs::remove_dir_all(&root3);
    }

    #[test]
    fn a_symlinked_ssh_of_another_account_is_refused_and_the_invalid_name_never_opens() {
        let root = scoped_root("symlink-other");
        let (uid, gid) = current_ids();
        let deploy_home = root.join("home-deploy");
        let real = root.join("real-ssh");
        std::fs::create_dir_all(&deploy_home).unwrap();
        std::fs::create_dir_all(&real).unwrap();
        let existing = key(3, "real-key");
        std::fs::write(real.join("authorized_keys"), format!("{existing}\n")).unwrap();
        std::os::unix::fs::symlink(&real, deploy_home.join(".ssh")).unwrap();
        let mut passwd = HashMap::new();
        passwd.insert(
            "deploy".to_string(),
            passwd_line("deploy", uid, gid, &deploy_home, "/bin/bash"),
        );
        let (connector, _) = connector_for(&root, root_world(passwd));
        let op = GroupOp::Add(PublicKeyLine::parse(&key(9, "new")).unwrap());
        let target = GroupAccount::Named("deploy".into());
        let hosts = vec!["alpha".to_string()];
        let plan = preview(&connector, &hosts, &op, &target, 1);
        assert_eq!(plan.entries[0].outcome.as_str(), "failed");
        assert!(
            matches!(&plan.entries[0].outcome, Outcome::Failed(d) if d.contains("symbolic link")),
            "{:?}",
            plan.entries[0].outcome
        );
        let opens = connector.opens.load(Ordering::SeqCst);
        let done = run(
            &connector,
            &plan,
            &op,
            &target,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        assert_eq!(done.entries[0].outcome.as_str(), "failed");
        assert_eq!(
            connector.opens.load(Ordering::SeqCst),
            opens,
            "run wrote nothing"
        );
        assert_eq!(
            std::fs::read_to_string(real.join("authorized_keys")).unwrap(),
            format!("{existing}\n")
        );

        // A name that fails validation never reaches the connector at all.
        let root3 = scoped_root("bad-name");
        let (connector3, _) = connector_for(&root3, root_world(HashMap::new()));
        let bad = GroupAccount::Named("Bad Name".into());
        let plan = preview(&connector3, &hosts, &op, &bad, 1);
        assert_eq!(plan.entries[0].outcome.as_str(), "failed");
        assert_eq!(connector3.opens.load(Ordering::SeqCst), 0);
        assert!(connector3
            .commands
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty());
        let done = run(&connector3, &plan, &op, &bad, 3, 1_800_000_000, &mut |_| {});
        assert_eq!(done.entries[0].outcome.as_str(), "failed");
        assert_eq!(connector3.opens.load(Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root3);
    }

    #[test]
    fn preview_then_run_adds_per_host_and_a_dead_host_stops_nobody() {
        let root = std::env::temp_dir().join(format!("emuterra-rk-group-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let keep = key(1, "keep");
        let a = host(&root, "alpha", &format!("{keep}\n"));
        let b = host(&root, "bravo", &format!("{keep}\n{}\n", key(9, "new")));
        let c = host(&root, "charlie", &format!("# empty\n{keep}"));
        let mut homes = HashMap::new();
        for (n, p) in [("alpha", &a), ("bravo", &b), ("charlie", &c)] {
            homes.insert(n.to_string(), p.clone());
        }
        let connector = Fake { homes };
        let hosts: Vec<String> = ["alpha", "gone", "bravo", "charlie"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let op = GroupOp::Add(PublicKeyLine::parse(&key(9, "new")).unwrap());

        let plan = preview(&connector, &hosts, &op, &GroupAccount::Connected, 2);
        let outcomes: Vec<&str> = plan.entries.iter().map(|e| e.outcome.as_str()).collect();
        assert_eq!(
            outcomes,
            ["will-add", "unreachable", "already-present", "will-add"]
        );
        // Preview wrote nothing.
        assert_eq!(
            std::fs::read_to_string(a.join(".ssh/authorized_keys")).unwrap(),
            format!("{keep}\n")
        );

        // charlie changes between preview and run.
        std::fs::write(c.join(".ssh/authorized_keys"), "# somebody edited this\n").unwrap();
        let mut seen = Vec::new();
        let done = run(
            &connector,
            &plan,
            &op,
            &GroupAccount::Connected,
            3,
            1_800_000_000,
            &mut |e| seen.push(e.host.clone()),
        );
        let outcomes: Vec<&str> = done.entries.iter().map(|e| e.outcome.as_str()).collect();
        assert_eq!(
            outcomes,
            ["added", "unreachable", "already-present", "skipped-changed"]
        );
        assert_eq!(seen, ["alpha", "gone", "bravo", "charlie"]);
        assert_eq!(
            std::fs::read_to_string(a.join(".ssh/authorized_keys")).unwrap(),
            format!("{keep}\n{}\n", key(9, "new"))
        );
        assert_eq!(
            std::fs::read_to_string(c.join(".ssh/authorized_keys")).unwrap(),
            "# somebody edited this\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_removal_that_would_lock_out_is_skipped_not_forced() {
        let root =
            std::env::temp_dir().join(format!("emuterra-rk-group-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let only = key(1, "only");
        let a = host(&root, "alpha", &format!("{only}\n"));
        let b = host(&root, "bravo", &format!("{only}\n{}\n", key(2, "other")));
        let mut homes = HashMap::new();
        homes.insert("alpha".to_string(), a.clone());
        homes.insert("bravo".to_string(), b.clone());
        let connector = Fake { homes };
        let fp = PublicKeyLine::parse(&only)
            .unwrap()
            .fingerprint()
            .to_string();
        let op = GroupOp::Remove(fp);
        let hosts = vec!["alpha".to_string(), "bravo".to_string()];
        let plan = preview(&connector, &hosts, &op, &GroupAccount::Connected, 4);
        let outcomes: Vec<&str> = plan.entries.iter().map(|e| e.outcome.as_str()).collect();
        assert_eq!(outcomes, ["skipped-would-lock-out", "will-remove"]);
        let done = run(
            &connector,
            &plan,
            &op,
            &GroupAccount::Connected,
            3,
            1_800_000_000,
            &mut |_| {},
        );
        let outcomes: Vec<&str> = done.entries.iter().map(|e| e.outcome.as_str()).collect();
        assert_eq!(outcomes, ["skipped-would-lock-out", "removed"]);
        assert_eq!(
            std::fs::read_to_string(a.join(".ssh/authorized_keys")).unwrap(),
            format!("{only}\n")
        );
        assert_eq!(
            std::fs::read_to_string(b.join(".ssh/authorized_keys")).unwrap(),
            format!("{}\n", key(2, "other"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
