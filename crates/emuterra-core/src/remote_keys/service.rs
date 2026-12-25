//! The server-keys **service**: one open connection to one host, a
//! snapshot of what an account accepts, and the edits, all as plain data.
//!
//! The command line composes the same pieces itself (it prints text); the
//! window needs the same thing as **values** a view model can hold, so it is
//! here, once, and nothing re-derives how a host is read or how an edit is
//! checked.
//!
//! Everything that comes from the server (comments, options, paths, names) is
//! already sanitised for display in these values; the raw key line of a row is
//! kept only as far as it is a public key line a person may copy.

use std::sync::Arc;

use emuterra_session::bookmarks::Bookmark;

use crate::key_scope;
use crate::remote_keys::accounts::{
    count_keys, key_locations, list_accounts, lookup_account, valid_account_name, who_am_i,
    Account, Identity, KeyLocations,
};
use crate::remote_keys::edit::{PublicKeyLine, RemovedLine};
use crate::remote_keys::group::{HostConnector, HostSession};
use crate::remote_keys::host::{scan_local_keys, ConnectInput, Connection};
use crate::remote_keys::lockout;
use crate::remote_keys::parse::{sanitise_for_display, KeyFlag, LineContent};
use crate::remote_keys::remote::{
    apply_edit, plan_edit, read_account_file, EditRequest, KeyFile, Operation,
};
use crate::remote_keys::{ErrorKind, RemoteKeysError, ServerFileState, Step};

/// The longest text of a comment or an options field shown in a row.
const SHOWN_CHARS: usize = 200;

/// Builds the inputs of one connection to `alias`: the host's normal
/// resolution, credentials and verifier. The window supplies it; it is called
/// once per connection (a folder run connects to many hosts).
pub type InputFactory = dyn Fn(&str) -> Result<ConnectInput, RemoteKeysError> + Send + Sync;

/// The limits of the feature, from the settings (the three server-keys settings of the ssh group).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most accounts listed for root.
    pub max_accounts: usize,
    /// How many of our backups stay on the server.
    pub backups: usize,
    /// How many hosts a folder preview reads at once.
    pub parallel: usize,
}

impl Limits {
    /// The limits the settings name.
    pub fn from_settings(settings: &emuterra_session::Settings) -> Self {
        let read = |key: &str| settings.num_or_default(key).max(1.0) as usize;
        Self {
            max_accounts: read("ssh.remote_keys_max_accounts"),
            backups: read("ssh.remote_keys_backups"),
            parallel: read("ssh.remote_keys_parallel"),
        }
    }
}

/// Opens connections for a folder run through an [`InputFactory`].
pub struct FactoryConnector {
    factory: Arc<InputFactory>,
}

impl FactoryConnector {
    /// A connector over `factory`.
    pub fn new(factory: Arc<InputFactory>) -> Self {
        Self { factory }
    }
}

impl HostConnector for FactoryConnector {
    fn open(&self, alias: &str) -> Result<Box<dyn HostSession>, RemoteKeysError> {
        let input = (self.factory)(alias)?;
        Connection::open(input).map(|c| Box::new(c) as Box<dyn HostSession>)
    }
}

/// The hosts of the folder `path` and its sub-folders, by alias, in the
/// bookmarks' order — the same set `emt key remote --group` uses.
pub fn folder_hosts(bookmarks: &[Bookmark], path: &str) -> Vec<String> {
    let path = path.trim_matches('/');
    let mut hosts: Vec<String> = Vec::new();
    for bookmark in bookmarks {
        let Some(folder) = key_scope::folder_of(bookmark) else {
            continue;
        };
        if folder == path || folder.starts_with(&format!("{path}/")) {
            let alias = key_scope::alias_of(bookmark);
            if !hosts.contains(&alias) {
                hosts.push(alias);
            }
        }
    }
    hosts
}

/// One key of an account, ready to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRow {
    /// `SHA256:...`
    pub fingerprint: String,
    /// `ssh-ed25519`, `ssh-rsa`, ... (sanitised).
    pub key_type: String,
    /// The size in bits where the key has one.
    pub bits: Option<u32>,
    /// The comment (sanitised, may be empty).
    pub comment: String,
    /// The options field (sanitised, may be empty).
    pub options: String,
    /// The whole line, sanitised, for the clipboard.
    pub line: String,
    /// The line is a `cert-authority`: it trusts certificates.
    pub cert_authority: bool,
    /// Facts about the key worth a badge.
    pub flags: Vec<KeyFlag>,
    /// The name of the key of this machine with the same public half.
    pub local_name: Option<String>,
    /// The connection authenticated with this key (or may have: see
    /// [`Snapshot::session_key_exact`]).
    pub session_key: bool,
}

/// One file that holds keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSnapshot {
    /// The path (sanitised).
    pub path: String,
    /// The hash the edit is compared against; `None` when the file is missing.
    pub sha256: Option<String>,
    /// The keys, in the file's order.
    pub keys: Vec<KeyRow>,
    /// 1-based numbers of the lines that are not a key and not blank or comment.
    pub unparsed: Vec<usize>,
    /// Permission problems `sshd` with `StrictModes` would act on (paths).
    pub permission_paths: Vec<String>,
    /// Why the file could not be read.
    pub error: Option<String>,
}

/// An account in the account list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountEntry {
    /// The login name (sanitised).
    pub name: String,
    /// Whether the account can be edited.
    pub editable: bool,
    /// How many keys it accepts in sshd's default files; `None` when not
    /// counted (only a root connection counts, for the account select) or
    /// when the server would not say.
    pub keys: Option<usize>,
}

/// What one account accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSnapshot {
    /// The login name (sanitised).
    pub name: String,
    /// Whether the account can be edited.
    pub editable: bool,
    /// The command the keys come from, when `sshd` takes them from one
    /// (read-only).
    pub managed_by: Option<String>,
    /// The file an edit goes to; `None` when the keys come from a command.
    pub target: Option<FileSnapshot>,
    /// Keys in the account's other files (they count as keys that remain).
    pub other_keys: usize,
}

/// A host as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// The alias.
    pub host: String,
    /// The account the connection is logged in as (sanitised).
    pub connected_as: String,
    /// Whether that is root.
    pub is_root: bool,
    /// The accounts: only the connection's own when it is not root.
    pub accounts: Vec<AccountEntry>,
    /// Accounts the limit left out.
    pub hidden: usize,
    /// The account shown.
    pub current: AccountSnapshot,
    /// Whether [`KeyRow::session_key`] is exact. `false` when the connection
    /// could not say which key it used (an agent): every key of this machine
    /// the host would have tried is then marked.
    pub session_key_exact: bool,
}

/// A key of this machine, for the add form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalKeyInfo {
    /// The key's short name.
    pub name: String,
    /// `SHA256:...`
    pub fingerprint: String,
    /// The public key line.
    pub public_line: String,
}

/// One change to ask for.
#[derive(Clone, Debug)]
pub struct EditCall {
    /// The account whose file is edited.
    pub account: String,
    /// The hash the person saw (`None`: the file was missing).
    pub expected_sha256: Option<String>,
    /// The change.
    pub operation: Operation,
    /// The person ticked *I have another way in*.
    pub allow_empty: bool,
    /// Check everything, write nothing.
    pub dry_run: bool,
}

/// What an edit did (or, for a dry run, would do).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditResult {
    /// Lines removed.
    pub removed: Vec<RemovedLine>,
    /// The fingerprint added.
    pub added: Option<String>,
    /// The backup on the server.
    pub backup: Option<String>,
    /// What the server's file holds.
    pub server_state: ServerFileState,
    /// Consequences to tell the person.
    pub warnings: Vec<lockout::Warning>,
    /// A dry run.
    pub dry_run: bool,
}

/// An open connection, who we are on it, and the limits.
pub struct Remote {
    conn: Connection,
    me: Identity,
    host: String,
    limits: Limits,
}

fn shown(text: &str) -> String {
    sanitise_for_display(text, SHOWN_CHARS)
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Remote {
    /// Connects to `alias` and asks who we are.
    pub fn open(
        factory: &InputFactory,
        alias: &str,
        limits: Limits,
    ) -> Result<Self, RemoteKeysError> {
        let mut conn = Connection::open(factory(alias)?)?;
        let me = who_am_i(conn.shell())?;
        Ok(Self {
            conn,
            me,
            host: alias.to_string(),
            limits,
        })
    }

    /// Whether the connection is root.
    pub fn is_root(&self) -> bool {
        self.me.is_root()
    }

    /// The keys of this machine.
    pub fn local_keys(&self) -> Vec<LocalKeyInfo> {
        self.conn
            .local_keys()
            .iter()
            .map(|k| LocalKeyInfo {
                name: shown(&k.name),
                fingerprint: k.fingerprint.clone(),
                public_line: k.public_line.clone(),
            })
            .collect()
    }

    fn account(
        &mut self,
        name: Option<&str>,
    ) -> Result<(Account, Vec<Account>, usize), RemoteKeysError> {
        let own = Account::from_identity(&self.me, 0);
        if let Some(wanted) = name {
            if !valid_account_name(wanted) {
                return Err(RemoteKeysError::refused(
                    Step::Check,
                    crate::remote_keys::Refusal::AccountName,
                ));
            }
        }
        if !self.me.is_root() {
            if name.is_some_and(|n| n != self.me.name) {
                return Err(RemoteKeysError::refused(
                    Step::Check,
                    crate::remote_keys::Refusal::NotRoot,
                ));
            }
            return Ok((own.clone(), vec![own], 0));
        }
        let list = list_accounts(self.conn.shell(), self.limits.max_accounts)?;
        let mut accounts = list.accounts;
        // The connection's own account is always offered, even when the
        // listing did not include it.
        if !accounts.iter().any(|a| a.name == own.name) {
            accounts.insert(0, own.clone());
        }
        let wanted = name.unwrap_or(&self.me.name);
        if let Some(current) = accounts.iter().find(|a| a.name == wanted).cloned() {
            return Ok((current, accounts, list.hidden));
        }
        let Some(found) = lookup_account(self.conn.shell(), wanted)? else {
            return Err(RemoteKeysError::server(
                Step::Read,
                format!("no account {}", shown(wanted)),
            ));
        };
        accounts.push(found.clone());
        Ok((found, accounts, list.hidden))
    }

    /// Reads the host: the account list and one account's keys. `account` is
    /// the account to show (root only); `None` is the connection's own.
    pub fn snapshot(&mut self, account: Option<&str>) -> Result<Snapshot, RemoteKeysError> {
        let (current, accounts, hidden) = self.account(account)?;
        let now = now_unix();
        let locations = key_locations(self.conn.shell(), &current)?;
        let session = self
            .conn
            .lockout_context(true, false, Vec::new())
            .possible_session_keys;
        let session_key_exact = self.conn.session_key_exact();
        let target_spec = crate::remote_keys::group::target_file(self.conn.shell(), &current).ok();
        let mut target = None;
        let mut other_keys = 0;
        for spec in &locations.files {
            let is_target = target_spec.as_ref().is_some_and(|t| t.path == spec.path);
            match read_account_file(self.conn.shell(), &current, spec) {
                Ok(file) if is_target => {
                    target = Some(self.file_snapshot(&file, &session, now));
                }
                Ok(file) => other_keys += file.parsed.keys().count(),
                Err(error) if is_target => {
                    target = Some(FileSnapshot {
                        path: shown(&spec.path),
                        sha256: None,
                        keys: Vec::new(),
                        unparsed: Vec::new(),
                        permission_paths: Vec::new(),
                        error: Some(error.to_string()),
                    });
                }
                Err(_) => {}
            }
        }
        let KeyLocations { command, .. } = locations;
        // The select shows each account's key count: one read for all of them,
        // and the shown account's own number is the exact one.
        let counts = if self.me.is_root() && accounts.len() > 1 {
            count_keys(self.conn.shell(), &accounts)
        } else {
            vec![None; accounts.len()]
        };
        let exact = target
            .as_ref()
            .filter(|t| t.error.is_none())
            .map(|t| t.keys.len() + other_keys);
        Ok(Snapshot {
            host: shown(&self.host),
            connected_as: shown(&self.me.name),
            is_root: self.me.is_root(),
            accounts: accounts
                .iter()
                .zip(counts)
                .map(|(a, counted)| AccountEntry {
                    name: shown(&a.name),
                    editable: a.editable,
                    keys: if a.name == current.name {
                        exact.or(counted)
                    } else {
                        counted
                    },
                })
                .collect(),
            hidden,
            session_key_exact,
            current: AccountSnapshot {
                name: shown(&current.name),
                editable: current.editable,
                managed_by: command.map(|c| shown(&c)),
                target,
                other_keys,
            },
        })
    }

    fn file_snapshot(&self, file: &KeyFile, session: &[String], now: i64) -> FileSnapshot {
        let mut keys = Vec::new();
        for line in file.parsed.lines() {
            let LineContent::Key(entry) = &line.content else {
                continue;
            };
            let raw = String::from_utf8_lossy(&line.raw);
            keys.push(KeyRow {
                fingerprint: entry.fingerprint.clone(),
                key_type: shown(&entry.key_type),
                bits: entry.bits,
                comment: shown(&entry.comment),
                options: shown(&entry.options),
                line: sanitise_for_display(raw.trim_end_matches(['\r', '\n']), 4096),
                cert_authority: entry.is_cert_authority(),
                flags: entry.flags(now),
                local_name: self
                    .conn
                    .local_keys()
                    .iter()
                    .find(|k| k.fingerprint == entry.fingerprint)
                    .map(|k| shown(&k.name)),
                session_key: session.contains(&entry.fingerprint),
            });
        }
        FileSnapshot {
            path: shown(&file.spec.path),
            sha256: file.sha256.clone(),
            keys,
            unparsed: file.parsed.unparsed_lines(),
            permission_paths: file
                .permission_issues
                .iter()
                .map(|i| shown(&i.path))
                .collect(),
            error: None,
        }
    }

    /// Makes (or, for a dry run, checks) one edit. Every rule of the
    /// feature applies: re-read and compare, lock-out, backup, verify.
    pub fn edit(&mut self, call: EditCall) -> Result<EditResult, RemoteKeysError> {
        let host = self.host.clone();
        let connected_as = self.me.name.clone();
        let operation_name = match &call.operation {
            Operation::Add(_) => "add",
            Operation::Remove(_) => "remove",
        };
        let (account, _, _) = self.account(Some(&call.account))?;
        let spec = crate::remote_keys::group::target_file(self.conn.shell(), &account)?;
        // The keys of the account's other files count as keys that remain.
        let locations = key_locations(self.conn.shell(), &account)?;
        let mut elsewhere = Vec::new();
        for other in locations.files.iter().filter(|f| f.path != spec.path) {
            if let Ok(read) = read_account_file(self.conn.shell(), &account, other) {
                elsewhere.extend(read.parsed.fingerprints());
            }
        }
        let context =
            self.conn
                .lockout_context(account.name == self.me.name, call.allow_empty, elsewhere);
        let request = EditRequest {
            account: &account,
            file: &spec,
            expected_sha256: call.expected_sha256.as_deref(),
            operation: call.operation,
            lockout: &context,
            keep_backups: self.limits.backups,
            now_unix: now_unix(),
        };
        let me = self.me.clone();
        let (shell, second) = self.conn.split();
        if call.dry_run {
            let planned = plan_edit(shell, &me, &request, second)?;
            return Ok(EditResult {
                removed: planned.edit.removed.clone(),
                added: planned
                    .edit
                    .added
                    .as_ref()
                    .map(|a| a.fingerprint().to_string()),
                backup: None,
                server_state: ServerFileState::Unchanged,
                warnings: planned.warnings,
                dry_run: true,
            });
        }
        let report = apply_edit(shell, &me, request, second)?;
        let fingerprints: Vec<String> = if let Some(fp) = &report.added {
            vec![fp.clone()]
        } else {
            report
                .removed
                .iter()
                .map(|r| r.fingerprint.clone())
                .collect()
        };
        crate::remote_keys::audit::record_edit(
            &host,
            &account.name,
            &connected_as,
            operation_name,
            &fingerprints,
        );
        Ok(EditResult {
            removed: report.removed,
            added: report.added,
            backup: report.backup.map(|b| shown(&b)),
            server_state: report.server_state,
            warnings: report.warnings,
            dry_run: false,
        })
    }
}

/// The keys of this machine without a connection (the add form of a folder
/// run has no host to ask).
pub fn local_keys_of(key_dir: &std::path::Path, identity_files: &[String]) -> Vec<LocalKeyInfo> {
    scan_local_keys(key_dir, identity_files)
        .into_iter()
        .map(|k| LocalKeyInfo {
            name: shown(&k.name),
            fingerprint: k.fingerprint,
            public_line: k.public_line,
        })
        .collect()
}

/// Parses a pasted or chosen public key line for the add form.
pub fn parse_public_key(
    text: &str,
    options: &str,
) -> Result<PublicKeyLine, crate::remote_keys::edit::KeyInputError> {
    let key = PublicKeyLine::parse(text)?;
    if options.trim().is_empty() {
        Ok(key)
    } else {
        key.with_options(options.trim())
    }
}

/// A connection failure as an error with the person's words (used by the
/// windows when their own factory cannot build an input).
pub fn connect_failure(detail: impl AsRef<str>) -> RemoteKeysError {
    RemoteKeysError::new(
        Step::Connect,
        ErrorKind::Connect,
        detail,
        ServerFileState::Unchanged,
    )
}
