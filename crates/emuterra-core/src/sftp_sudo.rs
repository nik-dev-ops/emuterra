//! **SFTP through `sudo`**.
//!
//! The browser's SFTP channel is opened a second way: an `exec` channel runs
//! the server's `sftp-server` under `sudo` and speaks SFTP on its stdio. The
//! terminal is not touched, and no second authentication happens: the channel
//! rides the session's own connection.
//!
//! ## The two steps
//!
//! 1. [`prepare`] — on a worker thread: find the server program (the setting
//!    `sftp.sudo_server_paths`) and ask `sudo -n true` whether a password is
//!    needed. Nothing secret has been sent yet.
//! 2. [`open_stream`] — once the person has answered the secret prompt (when
//!    there is one): open the `exec` channel and send the password **once**,
//!    as the first line of its stdin (`sudo -S -p ''`).
//!
//! ## The secret rules
//!
//! The password is a [`Secret`]; it is in no command line, no error, no `Debug`
//! output and no status line (the errors below carry the **server's** sentence
//! and a path, never what the person typed). It is stored only by a caller that
//! was told `remember` and only under [`sudo_key`].

use emuterra_secrets::{Secret, SecretKey};
use emuterra_sshcore::sudo_sftp::{self as words, SudoCheck};
use emuterra_sshcore::sync_session::SessionChannels;
use emuterra_sshcore::ChannelStream;

/// Why the sudo channel could not be had. Every variant's sentence is safe to
/// show: it holds the server's own words and a path, never a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SudoError {
    /// No `sftp-server` was found at any of the paths.
    NoServer(Vec<String>),
    /// `sudo` refused the account, or is not installed; the server's words.
    Refused(String),
    /// The person declined to type the password.
    Declined,
    /// The channel could not be opened or written.
    Channel(String),
    /// The channel opened and then closed before SFTP started: the password
    /// was refused or `sudo` may not run the server.
    DidNotStart(String),
    /// SCP sessions have no sudo.
    NeedsSftp,
}

impl SudoError {
    /// The sentence the person reads (the real reason, not a code).
    pub fn reason(&self) -> String {
        match self {
            SudoError::NoServer(paths) => format!(
                "no sftp-server program was found on the server (tried {})",
                paths.join(", ")
            ),
            SudoError::Refused(why) => format!("sudo refused: {why}"),
            SudoError::Declined => "the sudo password was not given".to_string(),
            SudoError::Channel(detail) => format!("the sudo channel failed: {detail}"),
            SudoError::DidNotStart(path) => format!(
                "sudo did not start {path}: the password was refused, or sudo may not run it"
            ),
            SudoError::NeedsSftp => "sudo needs SFTP".to_string(),
        }
    }
}

impl std::fmt::Display for SudoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason())
    }
}

impl std::error::Error for SudoError {}

/// What [`prepare`] found out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SudoPrepared {
    /// The `sftp-server` program that will run under `sudo`.
    pub server_path: String,
    /// Whether `sudo` wants a password (the person is asked).
    pub needs_password: bool,
}

/// The answer to the sudo password question.
pub struct SudoAnswer {
    /// What the person typed.
    pub password: Secret,
    /// Whether *Remember* was ticked: only then is the password stored.
    pub remember: bool,
}

impl std::fmt::Debug for SudoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SudoAnswer")
            .field("password", &"<redacted>")
            .field("remember", &self.remember)
            .finish()
    }
}

/// Whoever asks the person for the sudo password: the window's secret prompt,
/// the CLI's hidden terminal reader, or a test.
pub trait SudoAsker: Send + Sync {
    /// Asks for the password of `user` for sudo on `host`. `None` = declined.
    fn ask(&self, host: &str, user: &str) -> Option<SudoAnswer>;
}

/// The password for the sudo channel: a remembered one when the store has it,
/// else the answer of `asker` — stored only when *Remember* was ticked.
///
/// `None` is a declined prompt. A store that cannot be read or written is not
/// an error here: the person is asked, and the password is simply not kept.
pub fn password_for(
    store: Option<&dyn emuterra_secrets::SecretStore>,
    key: &SecretKey,
    asker: &dyn SudoAsker,
    host: &str,
    user: &str,
) -> Option<Secret> {
    password_with(store, key, asker, host, user, true)
}

/// [`password_for`], with the choice of reading a remembered password first.
fn password_with(
    store: Option<&dyn emuterra_secrets::SecretStore>,
    key: &SecretKey,
    asker: &dyn SudoAsker,
    host: &str,
    user: &str,
    use_kept: bool,
) -> Option<Secret> {
    if use_kept {
        if let Some(Ok(Some(kept))) = store.map(|s| s.get(key)) {
            return Some(kept);
        }
    }
    let answer = asker.ask(host, user)?;
    if answer.password.is_empty() {
        return None;
    }
    if answer.remember {
        if let Some(store) = store {
            let _ = store.set(key, &answer.password);
        }
    }
    Some(answer.password)
}

/// The server paths of the setting `sftp.sudo_server_paths`.
pub fn configured_paths(settings: &emuterra_session::Settings) -> Vec<String> {
    settings
        .str_or_default("sftp.sudo_server_paths")
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Step one: finds the server program and asks whether a password is needed.
///
/// **Blocks** until the two commands have ended: call it from a worker.
pub fn prepare(
    channels: &SessionChannels,
    configured_paths: &[String],
) -> Result<SudoPrepared, SudoError> {
    let paths = words::probe_paths(configured_paths);
    let probe = channels
        .run_bytes(&words::probe_command(&paths), &[])
        .map_err(|error| SudoError::Channel(error.to_string()))?;
    let found = String::from_utf8_lossy(&probe.stdout);
    let server_path = found
        .lines()
        .map(str::trim)
        .find(|line| words::valid_server_path(line))
        .map(str::to_string);
    let Some(server_path) = server_path.filter(|_| probe.status == 0) else {
        return Err(SudoError::NoServer(paths));
    };
    let check = channels
        .run_bytes(words::CHECK_COMMAND, &[])
        .map_err(|error| SudoError::Channel(error.to_string()))?;
    let stderr = String::from_utf8_lossy(&check.stderr);
    match words::classify_check(Some(check.status), &stderr) {
        SudoCheck::NoPasswordNeeded => Ok(SudoPrepared {
            server_path,
            needs_password: false,
        }),
        SudoCheck::NeedsPassword => Ok(SudoPrepared {
            server_path,
            needs_password: true,
        }),
        SudoCheck::Refused(why) => Err(SudoError::Refused(why)),
    }
}

/// Step two: opens the `exec` channel that runs the server under `sudo`.
///
/// `password` is required when [`SudoPrepared::needs_password`] is `true`; it
/// is written **once**, as the first line of stdin, and not kept. **Blocks**
/// until the channel is open and the line is queued.
pub fn open_stream(
    channels: &SessionChannels,
    prepared: &SudoPrepared,
    password: Option<&Secret>,
) -> Result<ChannelStream, SudoError> {
    let with_password = prepared.needs_password;
    if with_password && password.is_none() {
        return Err(SudoError::Declined);
    }
    let command = words::server_command(&prepared.server_path, with_password)
        .ok_or_else(|| SudoError::Channel("the server path is not usable".to_string()))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| SudoError::Channel(format!("no runtime: {error}")))?;
    runtime.block_on(async {
        use tokio::io::AsyncWriteExt;
        let mut stream = channels
            .open_exec(&command)
            .await
            .map_err(|error| SudoError::Channel(error.to_string()))?;
        if let (true, Some(password)) = (with_password, password) {
            // One line, written once. The buffer is zeroized when it drops.
            let mut line = emuterra_sshcore::Secret::new(password.expose()).zeroizing();
            line.push('\n');
            stream
                .write_all(line.as_bytes())
                .await
                .map_err(|error| SudoError::Channel(error.to_string()))?;
            stream
                .flush()
                .await
                .map_err(|error| SudoError::Channel(error.to_string()))?;
        }
        Ok(stream)
    })
}

/// Starts the SFTP client over the sudo channel.
///
/// A channel that closes before the SFTP handshake is the sign of a refused
/// password (or a `sudo` that may not run the server): the error says so in
/// those words and carries the **path**, not the protocol's detail.
pub async fn start_client(
    stream: ChannelStream,
    settings: &emuterra_session::Settings,
    prepared: &SudoPrepared,
) -> Result<crate::sftp::SftpSession, SudoError> {
    let config = emuterra_sshfs::ClientConfig::from_settings(settings);
    match emuterra_sshfs::SftpClient::start(stream, config).await {
        Ok((client, _server)) => Ok(client),
        Err(_) => Err(SudoError::DidNotStart(prepared.server_path.clone())),
    }
}

/// Opens the browser's lister through `sudo`: the whole of step one and two.
///
/// **Blocks** — call it from a worker. A remembered password that `sudo`
/// refuses is **forgotten** and the person is asked once more; a password the
/// person typed and `sudo` refused is not stored (nothing was) and the error
/// says so.
pub fn open_lister(
    channels: &SessionChannels,
    settings: &emuterra_session::Settings,
    identity: (&str, u16, &str),
    store: Option<&dyn emuterra_secrets::SecretStore>,
    asker: &dyn SudoAsker,
) -> Result<crate::sftp::BoxedLister, SudoError> {
    let (host, port, user) = identity;
    let prepared = prepare(channels, &configured_paths(settings))?;
    let key = SecretKey::sudo(host, port, user);
    let mut use_kept = true;
    for attempt in 0..2 {
        let password = if prepared.needs_password {
            Some(
                password_with(store, &key, asker, host, user, use_kept)
                    .ok_or(SudoError::Declined)?,
            )
        } else {
            None
        };
        let stream = open_stream(channels, &prepared, password.as_ref())?;
        let config = emuterra_sshfs::ClientConfig::from_settings(settings);
        match crate::sftp::lister_from_stream(stream, config) {
            Ok(lister) => return Ok(lister),
            Err(_) if prepared.needs_password && attempt == 0 && use_kept => {
                // The remembered password may be out of date: forget it and ask.
                if let Some(store) = store {
                    if matches!(store.get(&key), Ok(Some(_))) {
                        let _ = store.delete(&key);
                        use_kept = false;
                        continue;
                    }
                }
                return Err(SudoError::DidNotStart(prepared.server_path.clone()));
            }
            Err(_) => return Err(SudoError::DidNotStart(prepared.server_path.clone())),
        }
    }
    Err(SudoError::DidNotStart(prepared.server_path.clone()))
}
