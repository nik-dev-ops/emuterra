//! `emt key remote list|add|remove` — the keys a server accepts.
//!
//! The work is `emuterra_core::remote_keys`; this module is the shell's half:
//! the arguments, the connection with the host's normal credentials, and the
//! words. Every operation the window offers is here: list, add, remove,
//! another account as root, a folder, `--dry-run`, `--json`.
//!
//! Text from the server (comments, options, paths, commands) is **untrusted**:
//! it is sanitised before it is shown and never reaches a command.
//!
//! A folder run (`--group`) previews every host first and then (unless
//! `--dry-run`) executes only that plan host by host. A host that fails or
//! would be locked out does not stop the others, and the exit code is `1` when
//! any host failed or was unreachable.

use std::io::Read;
use std::sync::Arc;

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::key_scope;
use emuterra_core::password::{PasswordAsker, SessionCache};
use emuterra_core::remote_keys::accounts::{
    key_locations, list_accounts, lookup_account, valid_account_name, who_am_i, Account, Identity,
    KeyLocations,
};
use emuterra_core::remote_keys::edit::{KeyInputError, PublicKeyLine, RemovedLine};
use emuterra_core::remote_keys::group::{
    self, GroupAccount, GroupOp, GroupPlan, HostConnector, HostEntry, HostSession, Outcome,
};
use emuterra_core::remote_keys::host::{ConnectInput, Connection, VerifierFactory};
use emuterra_core::remote_keys::parse::{sanitise_for_display, KeyEntry, KeyFlag};
use emuterra_core::remote_keys::remote::{
    apply_edit, plan_edit, read_account_file, EditRequest, KeyFile, Operation,
};
use emuterra_core::remote_keys::{ErrorKind, RemoteKeysError, ServerFileState, Step};
use emuterra_secrets::SecretStore;
use emuterra_sshconf::ResolvedHost;
use serde_json::{json, Value};

use crate::cmd_key::trust::{
    context_or_message, is_a_host_of_the_config, Context, Progress, TerminalAsker,
};
use crate::{
    Ctx, Output, RemoteKeyAction, EXIT_CONFIG, EXIT_CONNECT, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK,
    EXIT_USAGE,
};

/// Where a password or passphrase may be read from.
pub struct Credentials {
    /// The bytes.
    pub input: Box<dyn Read + Send>,
    /// Whether that place is a terminal.
    pub is_terminal: bool,
    /// Whether the person said `--stdin`.
    pub from_stdin: bool,
}

/// A refusal or failure: the exit code and the message.
struct Fault {
    code: u8,
    message: String,
}

impl Fault {
    fn usage(message: String) -> Self {
        Self {
            code: EXIT_USAGE,
            message,
        }
    }
}

fn t(key: &str, args: &[(&str, &str)]) -> String {
    crate::i18n::t_with(key, args)
}

fn shown(text: &str) -> String {
    sanitise_for_display(text, 200)
}

fn fault_of(error: &RemoteKeysError) -> Fault {
    let code = match &error.kind {
        ErrorKind::Connect => EXIT_CONNECT,
        ErrorKind::Refused(_) | ErrorKind::LockOut(_) | ErrorKind::Edit(_) => EXIT_USAGE,
        _ => EXIT_GENERAL,
    };
    Fault {
        code,
        message: format!("✗ {error}\n"),
    }
}

/// Everything a command needs about this machine.
struct Env<'a> {
    ctx: &'a Ctx,
    files: Context,
    store: Arc<dyn SecretStore>,
    progress: Progress,
}

/// Runs the command.
pub fn execute(
    ctx: &Ctx,
    action: &RemoteKeyAction,
    progress: &Progress,
    store: Arc<dyn SecretStore>,
    credentials: Credentials,
) -> Output {
    let result = (|| {
        let files = context_or_message(ctx).map_err(|message| Fault {
            code: EXIT_CONFIG,
            message,
        })?;
        let env = Env {
            ctx,
            files,
            store,
            progress: Arc::clone(progress),
        };
        run(&env, action, credentials)
    })();
    match result {
        Ok((stdout, code)) => Output {
            stdout,
            stderr: String::new(),
            code,
        },
        Err(fault) => Output {
            stdout: String::new(),
            stderr: fault.message,
            code: fault.code,
        },
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn setting(env: &Env<'_>, key: &str) -> usize {
    env.files.settings.num_or_default(key).max(1.0) as usize
}

// ---------------------------------------------------------------------------
// Connecting
// ---------------------------------------------------------------------------

fn open(
    env: &Env<'_>,
    alias: &str,
    credentials: Option<Credentials>,
) -> Result<Connection, RemoteKeysError> {
    let credentials = credentials.unwrap_or(Credentials {
        input: Box::new(std::io::empty()),
        is_terminal: false,
        from_stdin: false,
    });
    let unchanged = ServerFileState::Unchanged;
    let resolved = emuterra_core::resolve_host(
        alias,
        &env.files.ssh_config,
        Some(&env.files.bookmarks.path),
    );
    // A host that has no key on this machine uses a password, and the store
    // has to be unlocked before it can answer.
    if emuterra_core::connect::existing_identity_files(&resolved.identity_files).is_empty() {
        env.store.prepare().map_err(|e| {
            RemoteKeysError::new(Step::Connect, ErrorKind::Connect, e.to_string(), unchanged)
        })?;
    }
    let policy = emuterra_core::password::policy_from_settings(&env.files.settings);
    let cache_idle = env
        .files
        .settings
        .num_or_default("ssh.password_cache_idle_s")
        .max(0.0) as u64;
    let cache = Arc::new(SessionCache::new(std::time::Duration::from_secs(
        cache_idle,
    )));
    let asker = Arc::new(TerminalAsker::new(
        alias,
        credentials.input,
        credentials.is_terminal,
        credentials.from_stdin,
        false,
        Arc::clone(&env.progress),
    ));
    let (source, outcome) = emuterra_core::password::KeyringPasswordSource::new(
        Arc::clone(&env.store),
        policy,
        cache,
        Arc::clone(&asker) as Arc<dyn PasswordAsker>,
        Arc::new(|| false),
    );
    let store_known_hosts = env.files.settings.bool_or_default("ssh.store_known_hosts");
    let verifier: Arc<VerifierFactory> = Arc::new(move |resolved: &ResolvedHost| {
        Arc::new(KnownHostsVerifier::new(
            resolved,
            store_known_hosts,
            Arc::new(NoDecider),
        )) as Arc<dyn emuterra_core::rotate::HostKeyVerifier>
    });
    let input = ConnectInput {
        resolved,
        passwords: Box::new(source),
        passphrases: Some(Box::new(
            emuterra_core::passphrase::KeyringPassphraseSource::new(
                Arc::clone(&env.store),
                policy,
                Arc::new(crate::passphrase::TtyPassphrase::from_stdin_with(
                    credentials.from_stdin,
                )),
            ),
        )),
        verifier,
        key_dir: key_scope::key_dir_of(&env.files.ssh_config),
        legacy_algorithms: emuterra_core::connect::LegacyRule::from_settings(
            &env.files.settings,
            Some(env.files.bookmarks.path.clone()),
        )
        .allows(alias),
    };
    match Connection::open(input) {
        Ok(connection) => {
            crate::say_password_reports([outcome.connected()]);
            Ok(connection)
        }
        Err(error) => {
            outcome.failed();
            // The asker refused because there is no terminal: say that, it is
            // more useful than "could not connect".
            match asker.refusal() {
                Some(refusal) => Err(RemoteKeysError::new(
                    Step::Connect,
                    ErrorKind::Connect,
                    refusal,
                    unchanged,
                )),
                None => Err(error),
            }
        }
    }
}

/// The connector of a folder run: no terminal to ask in, so a host that needs
/// a password needs a saved one.
struct Connector<'a, 'b> {
    env: &'a Env<'b>,
}

impl HostConnector for Connector<'_, '_> {
    fn open(&self, alias: &str) -> Result<Box<dyn HostSession>, RemoteKeysError> {
        open(self.env, alias, None).map(|c| Box::new(c) as Box<dyn HostSession>)
    }
}

// ---------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------

fn run(
    env: &Env<'_>,
    action: &RemoteKeyAction,
    credentials: Credentials,
) -> Result<(String, u8), Fault> {
    let need_target = || Fault::usage(t("cmd.key-remote.need-target", &[]) + "\n");
    match action {
        RemoteKeyAction::List {
            host,
            group,
            user,
            all_users,
            ..
        } => {
            checked_user(user.as_deref())?;
            match (host, group) {
                (Some(host), None) => {
                    list_host(env, host, user.as_deref(), *all_users, credentials)
                }
                (None, Some(path)) => list_group(env, path, user.as_deref()),
                _ => Err(need_target()),
            }
        }
        RemoteKeyAction::Add {
            host,
            group,
            key,
            vault,
            line,
            options,
            user,
            dry_run,
            ..
        } => {
            let key = key_to_add(
                env,
                key.as_deref(),
                vault.as_deref(),
                line.as_deref(),
                options.as_deref(),
            )?;
            checked_user(user.as_deref())?;
            match (host, group) {
                (Some(host), None) => edit_host(
                    env,
                    host,
                    user.as_deref(),
                    EditKind::Add(key),
                    false,
                    *dry_run,
                    credentials,
                ),
                (None, Some(path)) => {
                    edit_group(env, path, GroupOp::Add(key), *dry_run, user.as_deref())
                }
                _ => Err(need_target()),
            }
        }
        RemoteKeyAction::Remove {
            host,
            group,
            fingerprint,
            user,
            allow_empty,
            dry_run,
            ..
        } => {
            for fp in fingerprint {
                if !valid_fingerprint(fp) {
                    return Err(Fault::usage(
                        t("cmd.key-remote.bad-fingerprint", &[("value", &shown(fp))]) + "\n",
                    ));
                }
            }
            checked_user(user.as_deref())?;
            match (host, group) {
                (Some(host), None) => edit_host(
                    env,
                    host,
                    user.as_deref(),
                    EditKind::Remove(fingerprint.clone()),
                    *allow_empty,
                    *dry_run,
                    credentials,
                ),
                (None, Some(path)) => {
                    if fingerprint.len() != 1 {
                        return Err(Fault::usage(
                            t("cmd.key-remote.group-one-fingerprint", &[]) + "\n",
                        ));
                    }
                    edit_group(
                        env,
                        path,
                        GroupOp::Remove(fingerprint[0].clone()),
                        *dry_run,
                        user.as_deref(),
                    )
                }
                _ => Err(need_target()),
            }
        }
    }
}

fn checked_user(user: Option<&str>) -> Result<(), Fault> {
    if let Some(name) = user {
        if !valid_account_name(name) {
            return Err(Fault::usage(
                t(
                    "cmd.key-remote.bad-account-name",
                    &[("account", &shown(name))],
                ) + "\n",
            ));
        }
    }
    Ok(())
}

fn valid_fingerprint(text: &str) -> bool {
    text.strip_prefix("SHA256:").is_some_and(|rest| {
        rest.len() == 43
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
    })
}

/// The key to add, from exactly one of the three sources.
fn key_to_add(
    env: &Env<'_>,
    file: Option<&std::path::Path>,
    vault: Option<&str>,
    line: Option<&str>,
    options: Option<&str>,
) -> Result<PublicKeyLine, Fault> {
    let text = match (file, vault, line) {
        (Some(path), None, None) => read_public_file(path)?,
        (None, Some(name), None) => {
            if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
                return Err(Fault::usage(
                    t("cmd.key-remote.bad-key-name", &[("name", &shown(name))]) + "\n",
                ));
            }
            let file = if name.ends_with(".pub") {
                name.to_string()
            } else {
                format!("{name}.pub")
            };
            read_public_file(&key_scope::key_dir_of(&env.files.ssh_config).join(file))?
        }
        (None, None, Some(line)) => line.to_string(),
        _ => return Err(Fault::usage(t("cmd.key-remote.need-source", &[]) + "\n")),
    };
    let key = PublicKeyLine::parse(&text).map_err(key_fault)?;
    match options {
        Some(options) => key.with_options(options).map_err(key_fault),
        None => Ok(key),
    }
}

fn key_fault(error: KeyInputError) -> Fault {
    Fault::usage(t("cmd.key-remote.key-refused", &[("why", &error.to_string())]) + "\n")
}

fn read_public_file(path: &std::path::Path) -> Result<String, Fault> {
    let meta = std::fs::metadata(path).map_err(|e| unreadable(path, &e.to_string()))?;
    if meta.len() > 64 * 1024 {
        return Err(unreadable(path, "too large"));
    }
    let text = std::fs::read_to_string(path).map_err(|e| unreadable(path, &e.to_string()))?;
    // A private key file is refused; a public file may have a leading blank or
    // comment line.
    if text.contains("PRIVATE KEY") {
        return Err(key_fault(KeyInputError::PrivateKey));
    }
    Ok(text
        .lines()
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .unwrap_or_default()
        .to_string())
}

fn unreadable(path: &std::path::Path, why: &str) -> Fault {
    Fault {
        code: EXIT_NOT_FOUND,
        message: t(
            "cmd.key-remote.unreadable",
            &[("path", &path.display().to_string()), ("why", why)],
        ) + "\n",
    }
}

fn check_host(env: &Env<'_>, alias: &str) -> Result<(), Fault> {
    if is_a_host_of_the_config(alias, &env.files) {
        return Ok(());
    }
    Err(Fault {
        code: EXIT_NOT_FOUND,
        message: t("cmd.key-remote.not-a-host", &[("host", &shown(alias))]) + "\n",
    })
}

/// The hosts of a folder and its sub-folders, by alias, in the bookmarks'
/// order.
fn folder_hosts(env: &Env<'_>, path: &str) -> Result<Vec<String>, Fault> {
    let path = path.trim_matches('/');
    let bookmarks = env.files.bookmarks.load().map_err(|e| Fault {
        code: EXIT_CONFIG,
        message: format!("✗ {e}\n"),
    })?;
    let mut hosts: Vec<String> = Vec::new();
    for bookmark in &bookmarks {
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
    if hosts.is_empty() {
        return Err(Fault {
            code: EXIT_NOT_FOUND,
            message: t("cmd.key-remote.no-hosts", &[("path", &shown(path))]) + "\n",
        });
    }
    Ok(hosts)
}

// ---------------------------------------------------------------------------
// list
// ---------------------------------------------------------------------------

struct HostView {
    host: String,
    connected_as: String,
    accounts: Vec<AccountView>,
    hidden: usize,
    error: Option<String>,
}

struct AccountView {
    account: Account,
    command: Option<String>,
    files: Vec<FileView>,
}

struct FileView {
    path: String,
    sha256: Option<String>,
    keys: Vec<KeyView>,
    unparsed: Vec<usize>,
    issues: Vec<String>,
    error: Option<String>,
}

struct KeyView {
    entry: KeyEntry,
    flags: Vec<KeyFlag>,
    local: Option<String>,
    session: bool,
}

fn accounts_of(
    env: &Env<'_>,
    conn: &mut Connection,
    me: &Identity,
    user: Option<&str>,
    all: bool,
) -> Result<(Vec<Account>, usize), Fault> {
    let own = Account::from_identity(me, 0);
    if user.is_none() && !all {
        return Ok((vec![own], 0));
    }
    if let Some(name) = user {
        checked_user(Some(name))?;
        if name == me.name {
            return Ok((vec![own], 0));
        }
        if !me.is_root() {
            return Err(Fault::usage(t("cmd.key-remote.needs-root", &[]) + "\n"));
        }
        let found = lookup_account(conn.shell(), name).map_err(|e| fault_of(&e))?;
        return found.map(|a| (vec![a], 0)).ok_or_else(|| Fault {
            code: EXIT_NOT_FOUND,
            message: t(
                "cmd.key-remote.no-such-account",
                &[("account", &shown(name))],
            ) + "\n",
        });
    }
    if !me.is_root() {
        return Err(Fault::usage(t("cmd.key-remote.needs-root", &[]) + "\n"));
    }
    let list = list_accounts(conn.shell(), setting(env, "ssh.remote_keys_max_accounts"))
        .map_err(|e| fault_of(&e))?;
    Ok((list.accounts, list.hidden))
}

fn view_account(conn: &mut Connection, account: &Account, now: i64) -> Result<AccountView, Fault> {
    let locations: KeyLocations = key_locations(conn.shell(), account).map_err(|e| fault_of(&e))?;
    let mut files = Vec::new();
    for spec in &locations.files {
        let view = match read_account_file(conn.shell(), account, spec) {
            Ok(file) => file_view(conn, &file, now),
            Err(error) => FileView {
                path: shown(&spec.path),
                sha256: None,
                keys: Vec::new(),
                unparsed: Vec::new(),
                issues: Vec::new(),
                error: Some(error.to_string()),
            },
        };
        files.push(view);
    }
    Ok(AccountView {
        account: account.clone(),
        command: locations.command.map(|c| shown(&c)),
        files,
    })
}

fn file_view(conn: &Connection, file: &KeyFile, now: i64) -> FileView {
    let session_keys = conn
        .lockout_context(true, false, Vec::new())
        .possible_session_keys;
    let keys = file
        .parsed
        .keys()
        .map(|(_, entry)| KeyView {
            flags: entry.flags(now),
            local: conn
                .local_keys()
                .iter()
                .find(|k| k.fingerprint == entry.fingerprint)
                .map(|k| shown(&k.name)),
            session: session_keys.contains(&entry.fingerprint),
            entry: entry.clone(),
        })
        .collect();
    FileView {
        path: shown(&file.spec.path),
        sha256: file.sha256.clone(),
        keys,
        unparsed: file.parsed.unparsed_lines(),
        issues: file
            .permission_issues
            .iter()
            .map(|i| t("cmd.key-remote.permission", &[("path", &shown(&i.path))]))
            .collect(),
        error: None,
    }
}

fn host_view(
    env: &Env<'_>,
    host: &str,
    user: Option<&str>,
    all: bool,
    credentials: Option<Credentials>,
) -> Result<HostView, Fault> {
    let mut conn = open(env, host, credentials).map_err(|e| fault_of(&e))?;
    let me = who_am_i(conn.shell()).map_err(|e| fault_of(&e))?;
    let (accounts, hidden) = accounts_of(env, &mut conn, &me, user, all)?;
    let now = now_unix();
    let mut views = Vec::new();
    for account in &accounts {
        views.push(view_account(&mut conn, account, now)?);
    }
    Ok(HostView {
        host: host.to_string(),
        connected_as: shown(&me.name),
        accounts: views,
        hidden,
        error: None,
    })
}

fn list_host(
    env: &Env<'_>,
    host: &str,
    user: Option<&str>,
    all: bool,
    credentials: Credentials,
) -> Result<(String, u8), Fault> {
    check_host(env, host)?;
    let view = host_view(env, host, user, all, Some(credentials))?;
    Ok((render_views(env.ctx.json, &[view]), EXIT_OK))
}

fn list_group(env: &Env<'_>, path: &str, user: Option<&str>) -> Result<(String, u8), Fault> {
    let hosts = folder_hosts(env, path)?;
    let mut views = Vec::new();
    let mut failed = false;
    for host in &hosts {
        match host_view(env, host, user, false, None) {
            Ok(view) => views.push(view),
            Err(fault) => {
                failed = true;
                views.push(HostView {
                    host: host.clone(),
                    connected_as: String::new(),
                    accounts: Vec::new(),
                    hidden: 0,
                    error: Some(shown(fault.message.trim_start_matches("✗ ").trim())),
                });
            }
        }
    }
    Ok((
        render_views(env.ctx.json, &views),
        if failed { EXIT_GENERAL } else { EXIT_OK },
    ))
}

fn flag_text(flag: &KeyFlag) -> String {
    match flag {
        KeyFlag::Dsa => t("cmd.key-remote.flag-dsa", &[]),
        KeyFlag::RsaShort(bits) => t(
            "cmd.key-remote.flag-rsa-short",
            &[("bits", &bits.to_string())],
        ),
        KeyFlag::EcdsaP256 => t("cmd.key-remote.flag-ecdsa-p256", &[]),
        KeyFlag::Expired => t("cmd.key-remote.flag-expired", &[]),
    }
}

fn render_views(json: bool, views: &[HostView]) -> String {
    if json {
        let hosts: Vec<Value> = views.iter().map(view_json).collect();
        return serde_json::to_string_pretty(&json!({ "hosts": hosts })).unwrap_or_default() + "\n";
    }
    let mut out = String::new();
    for view in views {
        if let Some(error) = &view.error {
            out.push_str(&t(
                "cmd.key-remote.host-error",
                &[("host", &shown(&view.host)), ("error", error)],
            ));
            out.push('\n');
            continue;
        }
        out.push_str(&t(
            "cmd.key-remote.host-line",
            &[("host", &shown(&view.host)), ("user", &view.connected_as)],
        ));
        out.push('\n');
        for account in &view.accounts {
            let count: usize = account.files.iter().map(|f| f.keys.len()).sum();
            out.push_str(&t(
                "cmd.key-remote.account-line",
                &[
                    ("account", &shown(&account.account.name)),
                    ("count", &count.to_string()),
                ],
            ));
            out.push('\n');
            if !account.account.editable {
                out.push_str(&t("cmd.key-remote.read-only-account", &[]));
                out.push('\n');
            }
            if let Some(command) = &account.command {
                out.push_str(&t("cmd.key-remote.managed", &[("command", command)]));
                out.push('\n');
            }
            for file in &account.files {
                if let Some(error) = &file.error {
                    out.push_str(&format!("  {}  {}\n", file.path, shown(error)));
                    continue;
                }
                out.push_str(&format!("  {}\n", file.path));
                if file.keys.is_empty() && file.unparsed.is_empty() {
                    out.push_str(&format!("    {}\n", t("cmd.key-remote.no-keys", &[])));
                }
                for key in &file.keys {
                    out.push_str(&format!("    {}\n", key_line(key)));
                }
                if !file.unparsed.is_empty() {
                    let lines: Vec<String> = file
                        .unparsed
                        .iter()
                        .take(20)
                        .map(usize::to_string)
                        .collect();
                    out.push_str(&format!(
                        "    {}\n",
                        t(
                            "cmd.key-remote.unparsed",
                            &[
                                ("count", &file.unparsed.len().to_string()),
                                ("lines", &lines.join(", "))
                            ]
                        )
                    ));
                }
                for issue in &file.issues {
                    out.push_str(&format!("    {issue}\n"));
                }
            }
        }
        if view.hidden > 0 {
            out.push_str(&t(
                "cmd.key-remote.more-accounts",
                &[("count", &view.hidden.to_string())],
            ));
            out.push('\n');
        }
    }
    out
}

fn key_line(key: &KeyView) -> String {
    let entry = &key.entry;
    let kind = if entry.is_cert_authority() {
        t("cmd.key-remote.ca", &[])
    } else {
        shown(&entry.key_type)
    };
    let bits = entry.bits.map(|b| format!(" {b}")).unwrap_or_default();
    let mut parts = vec![format!("{kind}{bits}"), entry.fingerprint.clone()];
    parts.push(if entry.comment.is_empty() {
        t("cmd.key-remote.no-comment", &[])
    } else {
        shown(&entry.comment)
    });
    if !entry.options.is_empty() {
        parts.push(shown(&entry.options));
    }
    let mut marks: Vec<String> = key.flags.iter().map(flag_text).collect();
    if key.session {
        marks.push(t("cmd.key-remote.session-key", &[]));
    }
    match &key.local {
        Some(name) => marks.push(t("cmd.key-remote.your-key", &[("name", name)])),
        None => marks.push(t("cmd.key-remote.unknown-key", &[])),
    }
    parts.push(format!("[{}]", marks.join("; ")));
    parts.join("  ")
}

fn view_json(view: &HostView) -> Value {
    let accounts: Vec<Value> = view
        .accounts
        .iter()
        .map(|a| {
            let files: Vec<Value> = a
                .files
                .iter()
                .map(|f| {
                    let keys: Vec<Value> = f
                        .keys
                        .iter()
                        .map(|k| {
                            json!({
                                "type": shown(&k.entry.key_type),
                                "bits": k.entry.bits,
                                "fingerprint": k.entry.fingerprint,
                                "comment": shown(&k.entry.comment),
                                "options": shown(&k.entry.options),
                                "cert_authority": k.entry.is_cert_authority(),
                                "flags": k.flags.iter().map(|f| f.as_str()).collect::<Vec<_>>(),
                                "known_locally": k.local.is_some(),
                                "local_name": k.local,
                                "session_key": k.session,
                            })
                        })
                        .collect();
                    json!({
                        "path": f.path,
                        "sha256": f.sha256,
                        "keys": keys,
                        "unparsed_lines": f.unparsed,
                        "permission_issues": f.issues,
                        "error": f.error.as_ref().map(|e| shown(e)),
                    })
                })
                .collect();
            json!({
                "account": shown(&a.account.name),
                "uid": a.account.uid,
                "editable": a.account.editable,
                "managed_by_command": a.command,
                "files": files,
            })
        })
        .collect();
    json!({
        "host": shown(&view.host),
        "connected_as": view.connected_as,
        "accounts": accounts,
        "accounts_not_shown": view.hidden,
        "error": view.error,
    })
}

// ---------------------------------------------------------------------------
// add / remove
// ---------------------------------------------------------------------------

enum EditKind {
    Add(PublicKeyLine),
    Remove(Vec<String>),
}

fn fingerprints_of(removed: &[RemovedLine]) -> Vec<String> {
    removed.iter().map(|r| r.fingerprint.clone()).collect()
}

fn edit_host(
    env: &Env<'_>,
    host: &str,
    user: Option<&str>,
    kind: EditKind,
    allow_empty: bool,
    dry_run: bool,
    credentials: Credentials,
) -> Result<(String, u8), Fault> {
    check_host(env, host)?;
    let mut conn = open(env, host, Some(credentials)).map_err(|e| fault_of(&e))?;
    let me = who_am_i(conn.shell()).map_err(|e| fault_of(&e))?;
    let (accounts, _) = accounts_of(env, &mut conn, &me, user, false)?;
    let account = accounts
        .into_iter()
        .next()
        .ok_or_else(|| Fault::usage(String::new()))?;
    let spec = group::target_file(conn.shell(), &account).map_err(|e| fault_of(&e))?;
    let file = read_account_file(conn.shell(), &account, &spec).map_err(|e| fault_of(&e))?;
    // The keys of the account's other files count as keys that remain.
    let locations = key_locations(conn.shell(), &account).map_err(|e| fault_of(&e))?;
    let mut elsewhere = Vec::new();
    for other in locations.files.iter().filter(|f| f.path != spec.path) {
        if let Ok(read) = read_account_file(conn.shell(), &account, other) {
            elsewhere.extend(read.parsed.fingerprints());
        }
    }
    let context = conn.lockout_context(account.name == me.name, allow_empty, elsewhere);
    let operation = match &kind {
        EditKind::Add(key) => Operation::Add(key.clone()),
        EditKind::Remove(fps) => Operation::Remove(fps.clone()),
    };
    let request = EditRequest {
        account: &account,
        file: &spec,
        expected_sha256: file.sha256.as_deref(),
        operation,
        lockout: &context,
        keep_backups: setting(env, "ssh.remote_keys_backups"),
        now_unix: now_unix(),
    };
    let (shell, second) = conn.split();
    let (removed, added, backup, state, warnings) = if dry_run {
        let planned = plan_edit(shell, &me, &request, second).map_err(|e| fault_of(&e))?;
        (
            fingerprints_of(&planned.edit.removed),
            planned
                .edit
                .added
                .as_ref()
                .map(|a| a.fingerprint().to_string()),
            None,
            ServerFileState::Unchanged,
            planned.warnings,
        )
    } else {
        let report = apply_edit(shell, &me, request, second).map_err(|e| fault_of(&e))?;
        let fingerprints: Vec<String> = if let Some(fp) = &report.added {
            vec![fp.clone()]
        } else {
            fingerprints_of(&report.removed)
        };
        let operation = match &kind {
            EditKind::Add(_) => "add",
            EditKind::Remove(_) => "remove",
        };
        emuterra_core::remote_keys::audit::record_edit(
            host,
            &account.name,
            &me.name,
            operation,
            &fingerprints,
        );
        (
            fingerprints_of(&report.removed),
            report.added.clone(),
            report.backup,
            report.server_state,
            report.warnings,
        )
    };
    let warn: Vec<String> = warnings
        .iter()
        .map(|_| {
            t(
                "cmd.key-remote.warn-other-account",
                &[("account", &shown(&account.name))],
            )
        })
        .collect();
    if env.ctx.json {
        let value = json!({
            "host": shown(host),
            "account": shown(&account.name),
            "file": shown(&spec.path),
            "operation": if added.is_some() { "add" } else { "remove" },
            "dry_run": dry_run,
            "added": added,
            "removed": removed,
            "backup": backup.as_deref().map(shown),
            "server_state": state.as_str(),
            "warnings": warn,
        });
        return Ok((
            serde_json::to_string_pretty(&value).unwrap_or_default() + "\n",
            EXIT_OK,
        ));
    }
    let mut out = String::new();
    let account_name = shown(&account.name);
    let host_name = shown(host);
    let path = shown(&spec.path);
    let place = |fingerprint: &str, key: &str| {
        t(
            key,
            &[
                ("account", &account_name),
                ("host", &host_name),
                ("path", &path),
                ("fingerprint", fingerprint),
            ],
        )
    };
    if let Some(fp) = &added {
        let key = if dry_run {
            "cmd.key-remote.dry-add"
        } else {
            "cmd.key-remote.added"
        };
        out.push_str(&place(fp, key));
        out.push('\n');
    }
    for fp in &removed {
        let key = if dry_run {
            "cmd.key-remote.dry-remove"
        } else {
            "cmd.key-remote.removed"
        };
        out.push_str(&place(fp, key));
        out.push('\n');
    }
    if let Some(backup) = &backup {
        out.push_str(&t("cmd.key-remote.backup", &[("path", &shown(backup))]));
        out.push('\n');
    }
    for line in warn {
        out.push_str(&line);
        out.push('\n');
    }
    Ok((out, EXIT_OK))
}

fn edit_group(
    env: &Env<'_>,
    path: &str,
    op: GroupOp,
    dry_run: bool,
    user: Option<&str>,
) -> Result<(String, u8), Fault> {
    checked_user(user)?;
    let target = match user {
        Some(name) => GroupAccount::Named(name.to_string()),
        None => GroupAccount::Connected,
    };
    let hosts = folder_hosts(env, path)?;
    let connector = Connector { env };
    let plan = group::preview(
        &connector,
        &hosts,
        &op,
        &target,
        setting(env, "ssh.remote_keys_parallel"),
    );
    let result = if dry_run {
        plan
    } else {
        let mut sink = |entry: &HostEntry| {
            if let Ok(mut progress) = env.progress.lock() {
                progress(format!(
                    "  {}  {}",
                    shown(&entry.host),
                    outcome_text(&entry.outcome)
                ));
            }
        };
        group::run(
            &connector,
            &plan,
            &op,
            &target,
            setting(env, "ssh.remote_keys_backups"),
            now_unix(),
            &mut sink,
        )
    };
    Ok((
        render_plan(env.ctx.json, &result, dry_run),
        plan_exit_code(&result),
    ))
}

/// A failed or unreachable host makes the command fail. A skipped host does
/// not — unless no host could be acted on and at least one needs root or has
/// no such account.
fn plan_exit_code(plan: &GroupPlan) -> u8 {
    let failed = plan
        .entries
        .iter()
        .any(|e| matches!(e.outcome, Outcome::Unreachable(_) | Outcome::Failed(_)));
    let acted = plan.entries.iter().any(|e| {
        matches!(
            e.outcome,
            Outcome::WillAdd | Outcome::WillRemove | Outcome::Added | Outcome::Removed
        )
    });
    let blocked = plan
        .entries
        .iter()
        .any(|e| matches!(e.outcome, Outcome::NeedsRoot | Outcome::NoSuchAccount));
    if failed || (!acted && blocked) {
        EXIT_GENERAL
    } else {
        EXIT_OK
    }
}

fn outcome_text(outcome: &Outcome) -> String {
    match outcome {
        Outcome::WillAdd => t("cmd.key-remote.outcome-will-add", &[]),
        Outcome::WillRemove => t("cmd.key-remote.outcome-will-remove", &[]),
        Outcome::AlreadyPresent => t("cmd.key-remote.outcome-already-present", &[]),
        Outcome::NotPresent => t("cmd.key-remote.outcome-not-present", &[]),
        Outcome::WouldLockOut(d) => t(
            "cmd.key-remote.outcome-skipped-would-lock-out",
            &[("detail", &shown(d))],
        ),
        Outcome::Unreachable(d) => t(
            "cmd.key-remote.outcome-unreachable",
            &[("detail", &shown(d))],
        ),
        Outcome::Failed(d) => t("cmd.key-remote.outcome-failed", &[("detail", &shown(d))]),
        Outcome::Added => t("cmd.key-remote.outcome-added", &[]),
        Outcome::Removed => t("cmd.key-remote.outcome-removed", &[]),
        Outcome::SkippedChanged => t("cmd.key-remote.outcome-skipped-changed", &[]),
        Outcome::NoSuchAccount => t("cmd.key-remote.outcome-no-such-account", &[]),
        Outcome::NeedsRoot => t("cmd.key-remote.outcome-needs-root", &[]),
        Outcome::SkippedIdentity => t("cmd.key-remote.outcome-skipped-identity", &[]),
    }
}

fn render_plan(json: bool, plan: &GroupPlan, dry_run: bool) -> String {
    if json {
        let hosts: Vec<Value> = plan
            .entries
            .iter()
            .map(|e| {
                let detail = match &e.outcome {
                    Outcome::WouldLockOut(d) | Outcome::Unreachable(d) | Outcome::Failed(d) => {
                        Some(shown(d))
                    }
                    _ => None,
                };
                json!({
                    "host": shown(&e.host),
                    "account": shown(&e.account),
                    "connected_as": shown(&e.connected_as),
                    "file": e.file.as_deref().map(shown),
                    "outcome": e.outcome.as_str(),
                    "detail": detail,
                    "warning": e.warning.map(|w| w.as_str()),
                })
            })
            .collect();
        return serde_json::to_string_pretty(&json!({ "dry_run": dry_run, "hosts": hosts }))
            .unwrap_or_default()
            + "\n";
    }
    let mut out = String::new();
    for e in &plan.entries {
        let warning = e
            .warning
            .map(|_| format!("  ({})", t("cmd.key-remote.warning-last-key", &[])))
            .unwrap_or_default();
        out.push_str(&format!(
            "{}  {}  {}{}\n",
            shown(&e.host),
            if e.account.is_empty() {
                "-".to_string()
            } else {
                shown(&e.account)
            },
            outcome_text(&e.outcome),
            warning
        ));
    }
    out
}
