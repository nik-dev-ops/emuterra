//! `emt put` / `emt get` — the transfers — and `emt transfer
//! ls|pause|resume|cancel` — the queue.
//!
//! ## What it does
//!
//! The commands drive the **same** engine the window drives ([`emuterra_core::transfer`]): the
//! file is cut into chunks, the chunks are moved over SFTP, and the destination is replaced
//! **only** when the bytes are there and the verification passed.
//!
//! ## The two streams
//!
//! **Stdout is data** and **stderr is messages**. The progress of a transfer is a message — it
//! goes to stderr, as it happens — and the result is data: it goes to stdout, at the end. A
//! script that reads stdout gets the result and nothing else.
//!
//! ## The exit codes
//!
//! | Code | Meaning |
//! |---|---|
//! | 0 | every file made it |
//! | 2 | a usage fault — the arguments do not make sense |
//! | 3 | the server refused the credentials |
//! | 4 | the connection could not be opened |
//! | 5 | there is no such host, or no such task |
//! | 6 | **the transfer failed** — the bytes did not arrive, or the verification did not pass |
//! | 8 | the configuration or the journal is broken |
//!
//! The codes come from the **kind** of the failure and never from the English
//! of a message.
//!
//! ## The `trust` feature
//!
//! Every command here opens a connection, so every command here is behind the
//! `trust` feature — like `known-hosts` and `password`. The **default** build
//! does not have them at all: its help does not advertise `put`, and
//! `emt put` is an unknown subcommand. The shipped build has the feature
//! (`.github/workflows/release.yml`), and the default build's closure does not
//! move.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use emuterra_core::transfer::{Outcome, SftpStream, TransferReport, TransferRunner};
use emuterra_sshfs::RemotePath;
use emuterra_transfer::verify::Verify;

use crate::i18n;
use crate::progress;
use crate::{Ctx, Output, TransferAction, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// The exit code of a failed transfer.
pub const EXIT_TRANSFER_FAILED: u8 = 6;

/// The exit code of a connection that could not be opened.
const EXIT_CONNECT: u8 = 4;

/// The exit code of **refused credentials**.
pub const EXIT_AUTH: u8 = 3;

/// What the command is doing, as it happens.
///
/// The CLI's own type — the core's [`emuterra_core::transfer::Progress`] is
/// about the bytes, and this one is about what the **person** is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferProgress {
    /// A file's bytes are moving.
    File {
        /// The file's name.
        name: String,
        /// How many bytes are there.
        done: u64,
        /// How many bytes there are.
        total: u64,
    },
    /// A file is finished.
    Done {
        /// The file's name.
        name: String,
        /// Whether the file made it.
        ok: bool,
    },
    /// A message — the password prompt, the notes of the run.
    Note(String),
}

/// Where the progress goes.
///
/// A **shared, locked** sink and not a plain `&mut dyn FnMut`: the sink is
/// called from the runner's thread and the reader is somewhere else, and the
/// two want two different things (a terminal that shows each line as it
/// happens, and a test that reads the bytes afterwards).
pub type Progress = Arc<Mutex<dyn FnMut(TransferProgress) + Send>>;

/// The arguments of `emt put`.
#[derive(Debug, Clone)]
pub struct PutArgs<'a> {
    /// The local files — and the **last** one is `HOST:REMOTE`.
    pub paths: &'a [String],
    /// How far a file is verified — `None` means the settings' own level.
    pub verify: Option<&'a str>,
    /// How many files are in flight at once
    ///
    /// For this run only; replaces `transfer.parallel_files` and `transfer.max_files`.
    pub parallel: Option<usize>,
    /// Read the secrets from standard input instead of the terminal
    ///
    /// For the vault's master password and the host's password.
    pub stdin: bool,
    /// Run the SFTP server under `sudo` on the host (`--sudo`).
    pub sudo: bool,
}

/// The arguments of `emt get`.
#[derive(Debug, Clone)]
pub struct GetArgs<'a> {
    /// The remote files (`HOST:REMOTE`) — and the **last** one is the local
    /// directory.
    pub paths: &'a [String],
    /// How far a file is verified — `None` means the settings' own level.
    pub verify: Option<&'a str>,
    /// How many files are in flight at once
    ///
    /// For this run only; replaces `transfer.parallel_files` and `transfer.max_files`.
    pub parallel: Option<usize>,
    /// Read the secrets from standard input instead of the terminal
    ///
    /// For the vault's master password and the host's password.
    pub stdin: bool,
    /// Run the SFTP server under `sudo` on the host (`--sudo`).
    pub sudo: bool,
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, action: TransferAction) -> u8 {
    if matches!(action, TransferAction::Resume { .. }) {
        watch_interrupt();
    }
    output(ctx, action).print()
}

/// Set by the first progress event: the transfer has begun moving bytes.
static TRANSFER_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a Ctrl-C should say the "interrupted" note: only after the start.
fn interrupt_note(started: &std::sync::atomic::AtomicBool) -> bool {
    started.load(std::sync::atomic::Ordering::Relaxed)
}

/// Watches for Ctrl-C while a one-shot transfer runs.
///
/// Without it the process was killed by the signal with no word said, and the
/// person did not know the part file was kept on purpose (it is what a resume
/// continues from). The watcher says so and exits 130; the journal is written
/// atomically, so what it holds is whole.
///
/// It speaks only once the transfer has **started** (the first file event,
/// [`TRANSFER_STARTED`]): before that — at a password prompt, in the connect —
/// there is no part file and Ctrl-C just exits 130 quietly, as `ssh` does.
///
/// **Not started by the tests' seams** (`put_with`, `get_with`, the `*_output`
/// functions): they run inside the test harness, which must not exit.
fn watch_interrupt() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("interrupt".into())
            .spawn(|| {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                if runtime.block_on(tokio::signal::ctrl_c()).is_ok() {
                    if interrupt_note(&TRANSFER_STARTED) {
                        eprintln!("\n{}", crate::i18n::t("cmd.transfer.interrupted"));
                        // Give a `--json` tee (`main`) a moment to pass the line on.
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    std::process::exit(crate::EXIT_INTERRUPTED as i32);
                }
            });
    });
}

/// The command's output **without** printing it — the shape a test reads.
pub fn output(ctx: &Ctx, action: TransferAction) -> Output {
    let sink = printing_sink();
    output_with_sink(ctx, action, sink)
}

/// The progress, printed on stderr as it happens.
fn printing_sink() -> Progress {
    // The tracker is the command line's own: it counts the **moments** the
    // bytes arrived at, and the rate is what the bytes and the moments give.
    let mut tracker = progress::RateTracker::new();
    Arc::new(Mutex::new(move |event: TransferProgress| {
        // A `Note` is the password prompt too; only a file's bytes mean the
        // transfer has started.
        if !matches!(event, TransferProgress::Note(_)) {
            TRANSFER_STARTED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let line = format_event(&event, &mut tracker);
        eprint!("{line}");
    }))
}

/// The command's output, with the progress going somewhere else.
///
/// The seam a test uses: the **product** prints the progress on stderr, and a
/// test watches the events themselves — a test that could only read the
/// formatted line would be a test of the format.
pub fn output_with_sink(ctx: &Ctx, action: TransferAction, sink: Progress) -> Output {
    match action {
        // The three commands that read or write the journal need **no**
        // credential store at all, and the store is the OS keyring: a command
        // that has no business asking for a secret must not even look at it.
        TransferAction::Ls => into_output(list(ctx)),
        TransferAction::Pause { id, all } => {
            into_output(mark(ctx, id.as_deref(), all, JournalMark::Paused))
        }
        TransferAction::Cancel { id, all } => {
            into_output(mark(ctx, id.as_deref(), all, JournalMark::Cancelled))
        }
        TransferAction::Resume { id, all } => {
            let store = crate::store::selected(
                ctx,
                Arc::new(crate::store::TtyUnlocker::from_stdin_with(false)),
            )
            .store;
            into_output(resume(ctx, id.as_deref(), all, &store, &sink))
        }
        // The **sweep** reads the journal and touches no credential store: it
        // removes files on this machine and asks nobody for anything.
        TransferAction::Sweep => into_output(sweep(ctx)),
        TransferAction::Rm { id } => into_output(remove(ctx, Some(&id))),
        TransferAction::Clear => into_output(remove(ctx, None)),
    }
}

/// The result of a command, as an [`Output`].
fn into_output(result: Result<String, Fault>) -> Output {
    match result {
        Ok(stdout) => Output {
            stdout,
            stderr: String::new(),
            code: EXIT_OK,
        },
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output {
                stdout: String::new(),
                stderr: message,
                code,
            }
        }
    }
}

/// The command's output, with the **store** and the progress given.
///
/// The store is a seam because the product's store is the OS keyring, and a
/// test that wrote a secret into it would be a test that changes the world.
pub fn output_with_store_and_sink(
    ctx: &Ctx,
    action: TransferAction,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Output {
    let result = match action {
        TransferAction::Ls => list(ctx),
        TransferAction::Pause { id, all } => mark(ctx, id.as_deref(), all, JournalMark::Paused),
        TransferAction::Cancel { id, all } => mark(ctx, id.as_deref(), all, JournalMark::Cancelled),
        TransferAction::Resume { id, all } => resume(ctx, id.as_deref(), all, &store, &sink),
        TransferAction::Sweep => sweep(ctx),
        TransferAction::Rm { id } => remove(ctx, Some(&id)),
        TransferAction::Clear => remove(ctx, None),
    };
    match result {
        Ok(stdout) => Output {
            stdout,
            stderr: String::new(),
            code: EXIT_OK,
        },
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output {
                stdout: String::new(),
                stderr: message,
                code,
            }
        }
    }
}

/// Why the command did not do what it was asked.
pub(crate) enum Fault {
    /// The arguments do not make sense.
    Usage(String),
    /// The person asked for something that is not there.
    NotFound(String),
    /// The files could not be read or written.
    Config(String),
    /// The connection could not be opened.
    Connect(String),
    /// The **credentials** were refused.
    Auth(String),
    /// The transfer itself failed.
    Transfer(String),
}

impl Fault {
    /// The exit code and the message.
    ///
    /// The code comes from the **kind** of the failure and never from the
    /// English of the message.
    pub(crate) fn into_parts(self) -> (u8, String) {
        match self {
            Fault::Usage(message) => (EXIT_USAGE, message),
            Fault::NotFound(message) => (EXIT_NOT_FOUND, message),
            Fault::Config(message) => (EXIT_CONFIG, message),
            Fault::Connect(message) => (EXIT_CONNECT, message),
            Fault::Auth(message) => (EXIT_AUTH, message),
            Fault::Transfer(message) => (EXIT_TRANSFER_FAILED, message),
        }
    }
}

/// The files the command needs.
pub(crate) struct Files {
    /// The ssh config.
    pub(crate) ssh_config: PathBuf,
    /// The bookmarks: the saved hosts.
    pub(crate) bookmarks: Option<PathBuf>,
    /// The settings.
    pub(crate) settings: emuterra_session::Settings,
    /// The journal's file.
    pub(crate) journal: PathBuf,
}

/// Reads the files the command needs.
pub(crate) fn files(ctx: &Ctx) -> Result<Files, Fault> {
    let ssh_config = crate::resolve_ssh_config(ctx.ssh_config.as_deref())
        .map_err(|error| Fault::Config(format!("✗ {error}\n")))?;
    if ctx.settings_path.is_none() {
        return Err(Fault::Config(format!(
            "✗ {}\n",
            crate::i18n::t("cmd.transfer.no-settings-path")
        )));
    }
    // A `settings.toml` that cannot be read is **not** a fault here: the
    // schema's own defaults are the answer. `settings_lenient` handles that
    // case, but still returns profile errors; those must reach the caller.
    let settings = ctx
        .settings_lenient()
        .map_err(|error| Fault::Config(format!("✗ {error}\n")))?;
    let journal = emuterra_session::Paths::resolve().transfers_journal(&settings);
    Ok(Files {
        bookmarks: ctx.bookmarks_path.clone(),
        ssh_config,
        settings,
        journal,
    })
}

/// A `HOST:PATH` argument, read in the form it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostPath {
    /// The alias — the name of the host in the ssh config.
    pub host: String,
    /// The port, when the argument named one.
    pub port: Option<u16>,
    /// The path on the server.
    pub path: String,
}

/// Splits `HOST:PATH` into the alias, the port and the path.
///
/// The alias is the part **before the first colon**, and it must not hold a
/// slash. The forms that are **not** a `HOST:PATH` are refused, and each of
/// them is refused for a reason:
///
/// * a **Windows drive letter** (`C:\srv`, `C:/srv`) is a path of this
///   machine and not a host — the drive's letter is not a host's name;
/// * an **IPv6 literal** (`fe80::1:/srv`, `[::1]:/srv`) has more than one
///   colon, so "the part before the first colon" is not the host;
/// * a **port** is read in the `host:port:path` form, and the port is a
///   number of one to 65535 — a `host:port:path` whose middle part is not a
///   number is refused rather than read as a path with a colon in it.
///
/// A **Windows server's** path carries a drive's letter, and the drive's
/// letter is a colon of its own: `/C:/srv/logs` (the SFTP subsystem's own
/// form) and `C:/srv/logs` (the form a person types) are both a `HOST:PATH`
/// whose **path** holds a colon. A middle part that is a **single letter** —
/// with or without the slash of an absolute path in front of it — is that
/// path and not a port, so a file can be sent to a Windows server at all.
///
/// A path that is **not** a `HOST:PATH` at all is `None`, and the caller
/// treats it as a path of this machine — which is what a Windows path is.
pub fn split_host_path(text: &str) -> Option<HostPath> {
    let index = text.find(':')?;
    let host = &text[..index];
    let rest = &text[index + 1..];
    if host.is_empty()
        || host.contains('/')
        || host.contains('\\')
        || host.contains('[')
        || host.contains(']')
    {
        return None;
    }
    // A **Windows drive letter**: one letter, a colon, and then a path.
    if host.len() == 1
        && host
            .chars()
            .all(|character| character.is_ascii_alphabetic())
        && (rest.starts_with('/') || rest.starts_with('\\'))
    {
        return None;
    }
    // An **IPv6 literal**: the colon of the address, and then the colon of
    // the path.
    if rest.starts_with(':') {
        return None;
    }
    let (port, path) = match rest.split_once(':') {
        Some((maybe_port, path)) => {
            // A **Windows drive letter** in the path: the path of a Windows
            // server is `/C:/srv/logs` (the SFTP subsystem's own form) or
            // `C:/srv/logs` (the form a person types), and the drive's letter
            // is a colon of its own. The port form is `host:port:path`, so a
            // middle part that is a **single letter** — with or without the
            // slash of an absolute path in front of it — is never a port.
            let mut letters = maybe_port.chars().rev();
            let is_drive = letters
                .next()
                .is_some_and(|character| character.is_ascii_alphabetic())
                && letters.all(|character| character == '/' || character == '\\');
            if is_drive {
                (None, rest)
            } else if maybe_port.is_empty() {
                // The path is absolute (`/C:/srv/logs`): the colon of the
                // drive's letter is the **first** colon of the path.
                (None, rest)
            } else {
                let port = maybe_port.parse::<u16>().ok().filter(|port| *port != 0)?;
                if path.is_empty() {
                    return None;
                }
                (Some(port), path)
            }
        }
        None => (None, rest),
    };
    if path.is_empty() {
        return None;
    }
    Some(HostPath {
        host: host.to_string(),
        port,
        path: path.to_string(),
    })
}

/// The last component of a remote path.
///
/// A **trailing slash does not change it**: `/srv/project/` names `project`,
/// and a path that ends in a slash must not turn the tree's own name into
/// the empty string.
pub fn remote_name(path: &str) -> String {
    path.split('/')
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// The **root** of a copied tree on this machine.
///
/// One rule for **both** doors — `emt get` and the browser's `get`:
/// the tree lands **under its own name inside** the destination, the way
/// `scp -r` puts a folder into a destination. Two doors that answer the same
/// question differently are two answers to one question, and the suite
/// would then pin both of them instead of reconciling them.
///
/// The destination folder is made if it is not there — the tree's root is
/// made before its files, because a file cannot be written into a folder
/// that is not there.
pub fn tree_root(destination: &Path, remote: &str) -> PathBuf {
    let name = remote_name(remote);
    // The **merge** rule: the destination's own name is the
    // folder's own name, and the two sets of contents are merged into the
    // one folder instead of a folder of the same name inside it.
    if destination
        .file_name()
        .is_some_and(|own| own.to_string_lossy() == name)
    {
        return destination.to_path_buf();
    }
    destination.join(name)
}

/// Where a downloaded **file** lands when `get REMOTE DEST` named `DEST`.
///
/// As OpenSSH's `sftp` and `scp`: an existing local directory (or a path
/// written with a trailing separator) means "into it, under the remote
/// file's name"; anything else is the file's own new path.
pub(crate) fn file_destination(destination: &Path, argument: &str, name: &str) -> PathBuf {
    if destination.is_dir() || argument.ends_with('/') || argument.ends_with('\\') {
        destination.join(name)
    } else {
        destination.to_path_buf()
    }
}

/// Joins a remote directory and a name.
pub(crate) fn remote_join(directory: &str, name: &str) -> String {
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// Resolves relative transfer paths against the SFTP server's home directory.
///
/// SFTP paths do not pass through a shell, so the server does not expand the
/// `~` prefix. `REALPATH .` supplies the session's initial directory, which
/// OpenSSH sets to the authenticated user's home; ordinary relative paths are
/// based there as well.
fn resolve_remote_path(
    runner: &TransferRunner<SftpStream>,
    requested: &str,
) -> Result<String, Fault> {
    if requested.starts_with('/') {
        return Ok(requested.to_string());
    }

    let home = runner
        .realpath_remote(&RemotePath::from_text("."))
        .map_err(|error| Fault::Transfer(format!("✗ {error}\n")))?
        .to_string();
    let relative = if requested == "~" {
        ""
    } else if let Some(suffix) = requested.strip_prefix("~/") {
        suffix
    } else {
        requested
    };
    if relative.is_empty() {
        Ok(home)
    } else {
        Ok(remote_join(&home, relative))
    }
}

/// The alias of the arguments — the host of the **last** path.
///
/// The last path is the destination (`HOST:REMOTE`), and the alias is what
/// the report names.
fn alias_of(args: &PutArgs) -> String {
    args.paths
        .last()
        .and_then(|path| split_host_path(path))
        .map(|host_path| host_path.host)
        .unwrap_or_default()
}

/// The alias of the arguments of a `get`.
fn alias_of_get(args: &GetArgs) -> String {
    args.paths
        .first()
        .and_then(|path| split_host_path(path))
        .map(|host_path| host_path.host)
        .unwrap_or_default()
}

/// The verification level the person asked for.
///
/// `None` means the settings' own level (`transfer.verify`), and a name the
/// schema does not know is a **usage** fault: a level that does not exist is
/// not a level.
fn level_of(name: Option<&str>, settings: &emuterra_session::Settings) -> Result<Verify, Fault> {
    let Some(name) = name else {
        return Ok(emuterra_transfer::verify::Verifier::from_settings(settings).level());
    };
    if name == "settings" {
        return Ok(emuterra_transfer::verify::Verifier::from_settings(settings).level());
    }
    Verify::from_name(name).ok_or_else(|| {
        Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t_with("cmd.transfer.not-a-level", &[("name", name)]),
            crate::i18n::t_with(
                "cmd.transfer.levels-are",
                &[(
                    "levels",
                    &Verify::ALL
                        .iter()
                        .map(|level| level.name())
                        .collect::<Vec<_>>()
                        .join(", "),
                )],
            )
        ))
    })
}

/// The settings with the person's `--parallel` applied.
///
/// The number is the number of files that move **at the same time**: it is
/// the **floor** of the flight (`transfer.parallel_files`) and the **ceiling**
/// of it (`transfer.max_files`), so the queue moves exactly that many files
/// at once. It is applied to a **copy** of the settings: the person's own file
/// is not changed by a command that was run once.
fn settings_with_parallel(
    settings: &emuterra_session::Settings,
    parallel: Option<usize>,
) -> Result<emuterra_session::Settings, Fault> {
    let Some(parallel) = parallel else {
        return Ok(settings.clone());
    };
    if parallel == 0 {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t("cmd.transfer.parallel-zero"),
            crate::i18n::t("cmd.transfer.parallel-zero-how")
        )));
    }
    let mut copy = settings.clone();
    copy.set("transfer.max_files", &parallel.to_string())
        .map_err(|error| Fault::Config(format!("✗ {error}\n")))?;
    copy.set("transfer.parallel_files", &parallel.to_string())
        .map_err(|error| Fault::Config(format!("✗ {error}\n")))?;
    Ok(copy)
}

/// The way a `put` or `get` opens its channel: the mode, and — with `--sudo` —
/// the asker that reads the password on the terminal (echo off, never stored).
/// `--sudo` with an SCP-pinned host is refused, like `emt sftp --sudo --scp`.
fn sudo_way(
    ctx: &Ctx,
    files: &Files,
    alias: &str,
    sudo: bool,
    from_stdin: bool,
) -> Result<
    (
        emuterra_core::scp::SftpMode,
        Option<crate::cmd_sftp::CliSudoAsker>,
    ),
    Fault,
> {
    let mode = mode_for(ctx, files, alias, false);
    if !sudo {
        return Ok((mode, None));
    }
    if matches!(mode, emuterra_core::scp::SftpMode::Scp) {
        return Err(Fault::Usage(format!(
            "✗ {}\n",
            crate::i18n::t("cmd.sftp.sudo-host-is-scp")
        )));
    }
    Ok((mode, Some(crate::cmd_sftp::CliSudoAsker::new(from_stdin))))
}

/// `emt put LOCAL… HOST:REMOTE`.
pub fn put(ctx: &Ctx, args: &PutArgs) -> u8 {
    watch_interrupt();
    let store = crate::store::selected(
        ctx,
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(args.stdin)),
    )
    .store;
    put_with(ctx, args, store, printing_sink()).print()
}

/// `emt put` — the output, with the progress **collected** into stderr.
pub fn put_output(
    ctx: &Ctx,
    args: &PutArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
) -> Output {
    let collected = Arc::new(Mutex::new(String::new()));
    let sink = collecting_sink(Arc::clone(&collected));
    let mut out = put_with(ctx, args, store, sink);
    // The name is `lines` and not `progress`: the module of the same name is
    // in this file, and a local that shadows it is a trap for the next line.
    let lines = collected
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    out.stderr = format!("{lines}{}", out.stderr);
    out
}

/// `emt get` — the output, with the progress collected into stderr.
pub fn get_output(
    ctx: &Ctx,
    args: &GetArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
) -> Output {
    let collected = Arc::new(Mutex::new(String::new()));
    let sink = collecting_sink(Arc::clone(&collected));
    let mut out = get_with(ctx, args, store, sink);
    let lines = collected
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    out.stderr = format!("{lines}{}", out.stderr);
    out
}

/// The sink that collects the progress lines — the shape a test reads.
///
/// The tracker is the **same** one the printed sink uses: the rate is
/// measured from the samples of the bytes, and a test that read a different
/// arithmetic would not be reading the product's line.
fn collecting_sink(collected: Arc<Mutex<String>>) -> Progress {
    let mut tracker = progress::RateTracker::new();
    Arc::new(Mutex::new(move |event: TransferProgress| {
        let line = format_event(&event, &mut tracker);
        if let Ok(mut buffer) = collected.lock() {
            buffer.push_str(&line);
        }
    }))
}

/// `emt put` with the store and the progress given.
pub fn put_with(
    ctx: &Ctx,
    args: &PutArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Output {
    match put_inner(ctx, args, store, sink) {
        Ok(report) => {
            let stdout = summary(ctx.json, "put", &alias_of(args), &report);
            Output {
                stdout,
                stderr: String::new(),
                code: code_of(&report),
            }
        }
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output {
                stdout: String::new(),
                stderr: message,
                code,
            }
        }
    }
}

/// The exit code of a run: the transfer failed when a file did not make it.
fn code_of(report: &TransferReport) -> u8 {
    if report.all_done() {
        EXIT_OK
    } else {
        EXIT_TRANSFER_FAILED
    }
}

/// `emt put` — the work.
fn put_inner(
    ctx: &Ctx,
    args: &PutArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Result<TransferReport, Fault> {
    let files = files(ctx)?;
    if args.paths.len() < 2 {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t("cmd.transfer.need-destination"),
            crate::i18n::t("cmd.transfer.put-how")
        )));
    }
    let (locals, remote) = args.paths.split_at(args.paths.len() - 1);
    let destination = split_host_path(&remote[0]).ok_or_else(|| {
        Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t_with("cmd.transfer.not-a-destination", &[("name", &remote[0])]),
            crate::i18n::t("cmd.transfer.destination-how")
        ))
    })?;
    let alias = destination.host.clone();
    let requested_remote_path = destination.path.clone();
    let port = destination.port;
    let level = level_of(args.verify, &files.settings)?;
    let settings = settings_with_parallel(&files.settings, args.parallel)?;

    // The local sources: a **file** is a file, and a **folder** is a tree.
    // A folder is copied as a tree — every file of it is an ordinary task —
    // and it is not refused any more.
    let mut sources = Vec::new();
    for local in locals {
        let path = PathBuf::from(local);
        let metadata = std::fs::metadata(&path).map_err(|error| {
            Fault::NotFound(format!(
                "✗ {}\n",
                crate::i18n::t_with(
                    "cmd.transfer.local-unreadable",
                    &[("what", local), ("why", &error.to_string())]
                )
            ))
        })?;
        if metadata.is_dir() {
            sources.push(Source::Tree(path));
            continue;
        }
        let mtime = emuterra_core::transfer::mtime_of(&path);
        sources.push(Source::File(path, metadata.len(), mtime));
    }

    let (mode, sudo_asker) = sudo_way(ctx, &files, &alias, args.sudo, args.stdin)?;
    let mut runner = match open_with(
        &alias,
        port,
        &files,
        &settings,
        store,
        &sink,
        mode,
        sudo_asker
            .as_ref()
            .map(|asker| asker as &dyn emuterra_core::sftp_sudo::SudoAsker),
        args.stdin,
    )? {
        Opened::Sftp(runner) => *runner,
        Opened::Scp(conn) => {
            return scp_put(
                &conn,
                &sources_as_plan(&sources),
                &requested_remote_path,
                level,
                &sink,
            );
        }
    };
    let remote_path = resolve_remote_path(&runner, &requested_remote_path)?;
    let directory = remote_destination(&runner, &remote_path, sources.len())?;
    let mut transfers = Vec::new();
    let mut trees = Vec::new();
    for source in sources {
        let destination = match &source {
            Source::File(path, _, _) | Source::Tree(path) => {
                let name = path_name(path);
                match &directory {
                    Some(directory) => remote_join(directory, &name),
                    None => remote_path.clone(),
                }
            }
        };
        match source {
            Source::File(path, size, mtime) => {
                transfers.push(emuterra_core::transfer::TransferFile {
                    local: path,
                    remote: RemotePath::from_text(&destination),
                    size,
                    mtime,
                })
            }
            Source::Tree(path) => {
                // The **merge** rule: a folder copied into a folder
                // that is there already lands under its own name — unless
                // the destination's own name is the folder's name, and then
                // the two sets of contents are merged into the one folder.
                let name = path_name(&path);
                let root = match &directory {
                    Some(directory) => emuterra_core::copy::tree_destination(directory, &name)
                        .unwrap_or_else(|_| remote_join(directory, &name)),
                    None => destination.clone(),
                };
                trees.push(emuterra_core::transfer::TransferTree {
                    local: path,
                    remote: RemotePath::from_text(&root),
                    conflict: emuterra_core::transfer::conflict_rule(&settings),
                })
            }
        }
    }
    let request = emuterra_core::transfer::TransferRequest {
        session: alias.clone(),
        target: store_key(&alias, port, &files),
        direction: emuterra_core::transfer::Direction::Upload,
        files: transfers,
        trees,
        verify: level,
    };
    run_transfer(&mut runner, &request, &sink)
}

/// The sources of an upload as local path texts (SCP mode).
fn sources_as_plan(sources: &[Source]) -> Vec<(String, bool)> {
    sources
        .iter()
        .map(|source| match source {
            Source::File(path, _, _) => (path.to_string_lossy().into_owned(), false),
            Source::Tree(path) => (path.to_string_lossy().into_owned(), true),
        })
        .collect()
}

/// `emt put` over **SCP** (`sftp.mode`): the files run one by one.
///
/// The destination rule is the SFTP door's: a name ending in `/` or a remote
/// directory takes the sources under their own names; anything else is the
/// file's own new name and takes one source.
fn scp_put(
    conn: &ScpConn,
    sources: &[(String, bool)],
    remote_path: &str,
    level: Verify,
    sink: &Progress,
) -> Result<TransferReport, Fault> {
    use emuterra_core::sftp::{RemoteEntryKind, RemoteFiles};
    let directory = if remote_path.ends_with('/') {
        Some(remote_path.to_string())
    } else {
        let mut remote = emuterra_core::scp::ScpFiles::over(conn.channels.clone());
        match remote.stat(remote_path) {
            Ok(entry) if entry.kind == RemoteEntryKind::Directory => Some(remote_path.to_string()),
            _ => None,
        }
    };
    if directory.is_none() && sources.len() > 1 {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t_with(
                "cmd.transfer.remote-is-file",
                &[("what", remote_path), ("count", &sources.len().to_string())]
            ),
            crate::i18n::t("cmd.transfer.remote-is-file-how")
        )));
    }
    let plan: Vec<emuterra_core::transfer::QueuedTransfer> = sources
        .iter()
        .map(
            |(path, is_folder)| emuterra_core::transfer::QueuedTransfer {
                source: path.clone(),
                destination: match &directory {
                    Some(directory) => remote_join(directory, &path_name(Path::new(path))),
                    None => remote_path.to_string(),
                },
                is_folder: *is_folder,
                conflict: emuterra_core::transfer::ConflictRule::Overwrite,
            },
        )
        .collect();
    Ok(scp_report(
        conn,
        emuterra_core::transfer::Direction::Upload,
        &plan,
        level,
        sink,
    ))
}

/// `emt get` over **SCP**: the remote files and folders land in
/// `directory` under their own names.
fn scp_get(
    conn: &ScpConn,
    remotes: &[String],
    directory: &Path,
    level: Verify,
    sink: &Progress,
) -> TransferReport {
    let plan: Vec<emuterra_core::transfer::QueuedTransfer> = remotes
        .iter()
        .map(|path| emuterra_core::transfer::QueuedTransfer {
            source: path.clone(),
            destination: tree_root(directory, path).to_string_lossy().into_owned(),
            is_folder: false,
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        })
        .collect();
    scp_report(
        conn,
        emuterra_core::transfer::Direction::Download,
        &plan,
        level,
        sink,
    )
}

/// Runs a plan over SCP, one file at a time, and reports like the engine's
/// run does. Progress is reported at the start and the end of each file; the
/// bytes inside one SCP exchange are not counted. Verification beyond the size
/// is not available and the report says so.
pub(crate) fn scp_report(
    conn: &ScpConn,
    direction: emuterra_core::transfer::Direction,
    plan: &[emuterra_core::transfer::QueuedTransfer],
    level: Verify,
    sink: &Progress,
) -> TransferReport {
    use emuterra_core::scp::run::{plan as expand, run_job, VERIFY_NOTE};
    let mut report = TransferReport::default();
    let planned = expand(&conn.channels, direction, plan);
    for (index, reason) in &planned.refusals {
        report.files.push(emuterra_core::transfer::FileReport {
            name: plan
                .get(*index)
                .map(|t| t.source.clone())
                .unwrap_or_default(),
            outcome: Outcome::Failed(reason.clone()),
            done: 0,
            total: 0,
            verification: None,
        });
    }
    let say = |event: TransferProgress| {
        if let Ok(mut sink) = sink.lock() {
            sink(event);
        }
    };
    let mut backend =
        emuterra_core::scp::ScpBackend::new(conn.channels.clone()).with_settings(&conn.settings);
    for (i, job) in planned.jobs.iter().enumerate() {
        say(TransferProgress::File {
            name: job.name.clone(),
            done: 0,
            total: job.size,
        });
        let id = format!("cli-{}-{i}", std::process::id());
        let result = run_job(&mut backend, direction, job, &id);
        let ok = result.is_ok();
        if ok {
            say(TransferProgress::File {
                name: job.name.clone(),
                done: job.size,
                total: job.size,
            });
        }
        say(TransferProgress::Done {
            name: job.name.clone(),
            ok,
        });
        report.files.push(emuterra_core::transfer::FileReport {
            name: job.name.clone(),
            outcome: match result {
                Ok(()) => Outcome::Done,
                Err(reason) => Outcome::Failed(reason),
            },
            done: if ok { job.size } else { 0 },
            total: job.size,
            verification: None,
        });
    }
    if matches!(level, Verify::RemoteHash | Verify::Local | Verify::Full) {
        report.notes.push(VERIFY_NOTE.to_string());
    }
    report
}

/// What a source of an upload is: a **file** or a **folder**.
enum Source {
    /// A file, with its size and its modification time.
    File(PathBuf, u64, u64),
    /// A folder — copied as a **tree**.
    Tree(PathBuf),
}

/// The name of a local path — the part after the last separator.
fn path_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// The remote destination of an upload.
///
/// `None` means "the thing itself" — the remote path is the name of the file
/// or of the folder. `Some(directory)` means "a directory": the name of the
/// file or of the folder is joined onto it.
fn remote_destination(
    runner: &TransferRunner<SftpStream>,
    remote: &str,
    count: usize,
) -> Result<Option<String>, Fault> {
    if remote.ends_with('/') {
        return Ok(Some(remote.to_string()));
    }
    let path = RemotePath::from_text(remote);
    let is_directory = runner
        .stat_remote(&path)
        .and_then(|attrs| attrs.permissions)
        .map(|mode| mode & 0o170_000 == 0o040_000)
        .unwrap_or(false);
    if is_directory {
        return Ok(Some(remote.to_string()));
    }
    if count > 1 {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t_with(
                "cmd.transfer.remote-is-file",
                &[("what", remote), ("count", &count.to_string())]
            ),
            crate::i18n::t("cmd.transfer.remote-is-file-how")
        )));
    }
    Ok(None)
}

/// `emt get HOST:REMOTE… LOCAL`.
pub fn get(ctx: &Ctx, args: &GetArgs) -> u8 {
    watch_interrupt();
    let store = crate::store::selected(
        ctx,
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(args.stdin)),
    )
    .store;
    get_with(ctx, args, store, printing_sink()).print()
}

/// `emt get` with the store and the progress given.
pub fn get_with(
    ctx: &Ctx,
    args: &GetArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Output {
    match get_inner(ctx, args, store, sink) {
        Ok(report) => {
            let stdout = summary(ctx.json, "get", &alias_of_get(args), &report);
            Output {
                stdout,
                stderr: String::new(),
                code: code_of(&report),
            }
        }
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output {
                stdout: String::new(),
                stderr: message,
                code,
            }
        }
    }
}

/// `emt get` — the work.
fn get_inner(
    ctx: &Ctx,
    args: &GetArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Result<TransferReport, Fault> {
    let files = files(ctx)?;
    if args.paths.len() < 2 {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t("cmd.transfer.need-destination"),
            crate::i18n::t("cmd.transfer.get-how")
        )));
    }
    let (remotes, local) = args.paths.split_at(args.paths.len() - 1);
    let directory = PathBuf::from(&local[0]);
    if !directory.is_dir() {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t_with("cmd.transfer.local-not-a-directory", &[("what", &local[0])]),
            crate::i18n::t("cmd.transfer.local-not-a-directory-how")
        )));
    }
    let mut specs = Vec::new();
    for remote in remotes {
        let host_path = split_host_path(remote).ok_or_else(|| {
            Fault::Usage(format!(
                "✗ {}\n  {}\n",
                crate::i18n::t_with("cmd.transfer.not-a-remote-file", &[("name", remote)]),
                crate::i18n::t("cmd.transfer.remote-file-how")
            ))
        })?;
        specs.push((host_path.host, host_path.port, host_path.path));
    }
    let alias = specs[0].0.clone();
    let port = specs[0].1;
    if specs
        .iter()
        .any(|(other, other_port, _)| other != &alias || other_port != &port)
    {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t("cmd.transfer.different-hosts"),
            crate::i18n::t("cmd.transfer.different-hosts-how")
        )));
    }
    let level = level_of(args.verify, &files.settings)?;
    let settings = settings_with_parallel(&files.settings, args.parallel)?;

    let (mode, sudo_asker) = sudo_way(ctx, &files, &alias, args.sudo, args.stdin)?;
    let mut runner = match open_with(
        &alias,
        port,
        &files,
        &settings,
        store,
        &sink,
        mode,
        sudo_asker
            .as_ref()
            .map(|asker| asker as &dyn emuterra_core::sftp_sudo::SudoAsker),
        args.stdin,
    )? {
        Opened::Sftp(runner) => *runner,
        Opened::Scp(conn) => {
            let paths: Vec<String> = specs.iter().map(|(_, _, path)| path.clone()).collect();
            return Ok(scp_get(&conn, &paths, &directory, level, &sink));
        }
    };
    let mut transfers = Vec::new();
    let mut trees = Vec::new();
    for (_, _, requested_path) in &specs {
        let path = resolve_remote_path(&runner, requested_path)?;
        let remote = RemotePath::from_text(&path);
        let attrs = runner.stat_remote_result(&remote).map_err(|error| {
            // The server's own reason (`No such file`), not only "could not be read".
            let reason = match &error {
                emuterra_sshfs::SftpError::Status { message, .. } if !message.is_empty() => {
                    message.clone()
                }
                other => other.to_string(),
            };
            Fault::NotFound(format!(
                "✗ {}\n",
                crate::i18n::t_with(
                    "cmd.transfer.server-read-failed",
                    &[("what", &path), ("why", &reason)]
                )
            ))
        })?;
        let name = remote_name(&path);
        // A **folder** is copied as a **tree**: it lands in the local
        // directory under its own name, the way a file does.
        if attrs.permissions.unwrap_or(0) & 0o170_000 == 0o040_000 {
            trees.push(emuterra_core::transfer::TransferTree {
                remote,
                local: tree_root(&directory, &path),
                conflict: emuterra_core::transfer::conflict_rule(&settings),
            });
            continue;
        }
        transfers.push(emuterra_core::transfer::TransferFile {
            local: directory.join(&name),
            remote,
            size: attrs.size.unwrap_or(0),
            mtime: u64::from(attrs.mtime.unwrap_or(0)),
        });
    }
    let request = emuterra_core::transfer::TransferRequest {
        session: alias.clone(),
        target: store_key(&alias, port, &files),
        direction: emuterra_core::transfer::Direction::Download,
        files: transfers,
        trees,
        verify: level,
    };
    run_transfer(&mut runner, &request, &sink)
}

/// Opens the connection and the runner.
///
/// The **runner** is made before the files are gathered: the remote's size and
/// its modification time are asked of the runner's own client, so the command
/// does not open a second channel for the answer.
pub(crate) fn open_runner(
    alias: &str,
    port: Option<u16>,
    files: &Files,
    settings: &emuterra_session::Settings,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: &Progress,
) -> Result<TransferRunner<SftpStream>, Fault> {
    match open_by_mode(
        alias,
        port,
        files,
        settings,
        store,
        sink,
        emuterra_core::scp::SftpMode::Sftp,
    )? {
        Opened::Sftp(runner) => Ok(*runner),
        Opened::Scp(_) => Err(Fault::Connect(format!(
            "✗ {}\n",
            crate::i18n::t("cmd.transfer.no-sftp")
        ))),
    }
}

/// What a command opened: the engine's SFTP runner, or the SCP side.
pub(crate) enum Opened {
    /// SFTP — the runner of the engine.
    Sftp(Box<TransferRunner<SftpStream>>),
    /// SCP — exec channels on the session's own connection.
    Scp(ScpConn),
}

/// The SCP side of a command: the exec channels and what is worth saying.
pub(crate) struct ScpConn {
    /// The handle exec channels are opened through.
    pub channels: emuterra_core::transfer::SessionChannels,
    /// Keeps the connection up.
    _session: emuterra_core::transfer::SyncSession,
    /// The settings the transfers are bounded by.
    settings: Box<emuterra_session::Settings>,
}

/// The mode a command runs in: `--scp` forces SCP; otherwise the bookmark's
/// pin of the alias, else the `sftp.mode` setting.
pub(crate) fn mode_for(
    ctx: &Ctx,
    files: &Files,
    alias: &str,
    force_scp: bool,
) -> emuterra_core::scp::SftpMode {
    if force_scp {
        return emuterra_core::scp::SftpMode::Scp;
    }
    let pin = ctx.bookmarks_path.as_ref().and_then(|path| {
        let store = emuterra_session::bookmarks::BookmarkStore::new(path.clone());
        store
            .load()
            .ok()
            .and_then(|all| emuterra_session::bookmarks::sftp_pin(&all, alias))
    });
    emuterra_core::scp::SftpMode::resolve(
        files.settings.str_or_default("sftp.mode"),
        pin.as_deref(),
    )
}

/// [`open_runner`] by the **mode** (`sftp.mode`): the SFTP runner, or the SCP
/// side. A fall-back says so on the progress sink.
pub(crate) fn open_by_mode(
    alias: &str,
    port: Option<u16>,
    files: &Files,
    settings: &emuterra_session::Settings,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: &Progress,
    mode: emuterra_core::scp::SftpMode,
) -> Result<Opened, Fault> {
    open_with(alias, port, files, settings, store, sink, mode, None, false)
}

/// [`open_by_mode`] with the **sudo** way: `Some(asker)` runs the SFTP server
/// under `sudo` on an `exec` channel and the mode is not consulted — the
/// caller refuses `--scp` before this.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_with(
    alias: &str,
    port: Option<u16>,
    files: &Files,
    settings: &emuterra_session::Settings,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: &Progress,
    mode: emuterra_core::scp::SftpMode,
    sudo: Option<&dyn emuterra_core::sftp_sudo::SudoAsker>,
    from_stdin: bool,
) -> Result<Opened, Fault> {
    if !host_is_known(&files.ssh_config, files.bookmarks.as_deref(), alias) {
        return Err(Fault::NotFound(format!(
            "✗ {}\n  {}\n",
            crate::i18n::t_with("cmd.transfer.no-host", &[("name", alias)]),
            crate::i18n::t_with(
                "cmd.transfer.no-host-how",
                &[("where", &files.ssh_config.display().to_string())]
            )
        )));
    }
    let mut resolved =
        emuterra_core::resolve_host(alias, &files.ssh_config, files.bookmarks.as_deref());
    // The **port of the argument** wins over the config's own: the person
    // wrote it down, and the port is what the host key is checked against.
    if let Some(port) = port {
        resolved.port = port;
    }
    let policy = emuterra_core::password::policy_from_settings(&files.settings);
    let cache_idle = files
        .settings
        .num_or_default("ssh.password_cache_idle_s")
        .max(0.0) as u64;
    let cache = Arc::new(emuterra_core::password::SessionCache::new(
        std::time::Duration::from_secs(cache_idle),
    ));
    // The prompt goes to the **same** sink as the progress: it is a message,
    // and messages go to stderr.
    let asker_sink: Arc<Mutex<dyn FnMut(String) + Send>> = Arc::new(Mutex::new({
        let sink = Arc::clone(sink);
        move |line: String| {
            if let Ok(mut sink) = sink.lock() {
                sink(TransferProgress::Note(line));
            }
        }
    }));
    let asker = Arc::new(crate::cmd_key::TerminalAsker::new(
        alias,
        Box::new(std::io::stdin()),
        crate::store::stdin_is_a_terminal(),
        // `--stdin`: the password of the host comes from the pipe.
        from_stdin,
        policy.remembers_by_default(),
        asker_sink,
    ));
    let (source, outcome) = emuterra_core::password::KeyringPasswordSource::new(
        Arc::clone(&store),
        policy,
        cache,
        Arc::clone(&asker) as Arc<dyn emuterra_core::password::PasswordAsker>,
        // The CLI's verifier refuses every unknown or changed key, so no key
        // is ever confirmed here.
        Arc::new(|| false),
    );
    let store_known_hosts = files.settings.bool_or_default("ssh.store_known_hosts");
    let verifier = Arc::new(emuterra_core::host_key::KnownHostsVerifier::new(
        &resolved,
        store_known_hosts,
        Arc::new(emuterra_core::host_key::NoDecider),
    ));
    let legacy =
        emuterra_core::connect::LegacyRule::from_settings(settings, files.bookmarks.clone())
            .allows(alias);
    let opened_way = match sudo {
        Some(asker) => emuterra_core::transfer::open_remote_sudo(
            &resolved,
            Box::new(source),
            verifier.clone(),
            settings,
            Some(store.as_ref()),
            asker,
            legacy,
        ),
        None => emuterra_core::transfer::open_remote(
            &resolved,
            Box::new(source),
            verifier.clone(),
            settings,
            mode,
            legacy,
        ),
    };
    let way = opened_way.map_err(|error| match error {
        emuterra_core::transfer::TransferError::HostKey(detail)
            if matches!(
                verifier.last_refusal().map(|r| r.reason),
                Some(emuterra_core::host_key::RefusalReason::Changed { .. })
            ) =>
        {
            // A changed key is not an unknown one: no "add" is suggested,
            // because adding would trust the new key next to the old.
            Fault::Config(format!(
                "✗ {detail}\n  do not connect until the change is explained; \
                         if the server was reinstalled, check its new fingerprint \
                         with its owner first\n"
            ))
        }
        emuterra_core::transfer::TransferError::HostKey(detail) => Fault::Config(format!(
            "✗ the host key of {alias} was not accepted: {detail}\n  \
             compare it and add it: emt known-hosts add {alias}\n"
        )),
        // The **credentials were refused**.
        emuterra_core::transfer::TransferError::Auth(detail) => Fault::Auth(format!(
            "✗ the authentication of {alias} failed: {}\n",
            outcome.explain_auth(&detail)
        )),
        other => Fault::Connect(format!(
            "✗ {}\n",
            crate::i18n::fault_sentence(other.sentence(), &other.to_string())
        )),
    })?;
    let report = outcome.connected();
    crate::say_password_reports([report]);
    match way {
        emuterra_core::transfer::RemoteWay::Sftp { streams, mut notes } => {
            // The **lanes**: one channel per file that may be in flight, so
            // the files move at the same time.
            let mut streams = streams.into_iter();
            let Some(first) = streams.next() else {
                return Err(Fault::Connect(
                    "✗ the SFTP channel could not be opened\n".to_string(),
                ));
            };
            let mut runner = TransferRunner::new(settings, first).map_err(|error| {
                if sudo.is_some() {
                    // The channel closed before SFTP began: the password was
                    // refused, or sudo may not run the server. The sentence
                    // names no secret.
                    return Fault::Connect(
                        "✗ sudo did not start the SFTP server: the password was refused, \
                         or sudo may not run it\n"
                            .to_string(),
                    );
                }
                // A server that answered with **text** instead of SFTP has a
                // sentence of its own: the catalogue's row, in the reader's
                // language, with what the server sent.
                Fault::Connect(format!(
                    "✗ {}\n",
                    crate::i18n::fault_sentence(error.sentence(), &error.to_string())
                ))
            })?;
            for stream in streams {
                if let Err(error) = runner.add_lane(stream) {
                    notes.push(format!("the lane could not be opened: {error}"));
                    break;
                }
            }
            for note in notes {
                if let Ok(mut sink) = sink.lock() {
                    sink(TransferProgress::Note(note));
                }
            }
            Ok(Opened::Sftp(Box::new(runner.with_journal(&files.journal))))
        }
        emuterra_core::transfer::RemoteWay::Scp {
            channels,
            fell_back,
            session,
        } => {
            if let Ok(mut sink) = sink.lock() {
                sink(TransferProgress::Note(if fell_back {
                    "the server refused the SFTP subsystem: using SCP".to_string()
                } else {
                    "using SCP (sftp.mode)".to_string()
                }));
            }
            Ok(Opened::Scp(ScpConn {
                channels,
                settings: Box::new(settings.clone()),
                _session: session,
            }))
        }
    }
}

/// The store key of a host — `user@host:port`.
///
/// It is a **key**, and a key may be shown; a value never is.
pub(crate) fn store_key(alias: &str, port: Option<u16>, files: &Files) -> String {
    let mut resolved =
        emuterra_core::resolve_host(alias, &files.ssh_config, files.bookmarks.as_deref());
    if let Some(port) = port {
        resolved.port = port;
    }
    format!("{}@{}:{}", resolved.user, resolved.hostname, resolved.port)
}

/// Whether the **config knows the host**.
///
/// The alias is known when the config has a `Host` block that names it, or
/// when a block's pattern is a **wildcard** — a `Host *` block applies to
/// every host, exactly as OpenSSH's does. A name that is **an address**
/// (`user@host`, an IPv4 literal) is known as well: a person may name a
/// host the config does not know, and OpenSSH connects to it.
///
/// "Nothing found (no such host)". The connection is never dialled for it.
///
/// A **saved host** is known too, by its name or by the alias it covers.
pub(crate) fn host_is_known(
    config: &std::path::Path,
    bookmarks: Option<&std::path::Path>,
    alias: &str,
) -> bool {
    if alias.contains('@') || looks_like_an_address(alias) {
        return true;
    }
    if bookmarks.is_some_and(|path| emuterra_core::target::saved_host(alias, path).is_some()) {
        return true;
    }
    let (parsed, _) = emuterra_sshconf::IncludeLoader::parse(config);
    let opts = emuterra_sshconf::ResolveOpts::new(config.parent().unwrap_or(config));
    let scan = parsed.scan_all(&opts);
    scan.hosts.iter().any(|block| {
        block
            .patterns
            .iter()
            .any(|pattern| pattern == alias || pattern.contains('*') || pattern.contains('?'))
    })
}

/// Whether the name is an **address** — the four numbers of an IPv4 literal.
fn looks_like_an_address(alias: &str) -> bool {
    !alias.is_empty()
        && alias
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

/// Runs the transfer and answers the report.
///
/// The runner is **borrowed**, not taken: the `sftp` REPL keeps one runner
/// for the whole session — it browses with the runner's client and moves
/// files with the runner's engine, on **one** connection and **one**
/// authentication — so a runner that was given away by the first transfer
/// could not serve the second one.
///
/// The sink is called **on the runner's thread** — the runner's own callback,
/// not a channel and a reader — so a progress line is printed **in the order
/// the work happened**: the last line of a file's progress is printed before
/// the verification that decides whether the file is put in place, and before
/// the summary that follows the transfer. A progress line that could arrive
/// after the summary would be a line about a transfer that is already over.
pub(crate) fn run_transfer(
    runner: &mut TransferRunner<SftpStream>,
    request: &emuterra_core::transfer::TransferRequest,
    sink: &Progress,
) -> Result<TransferReport, Fault> {
    let event_sink = Arc::clone(sink);
    runner.set_progress(Box::new(move |event| {
        if let Ok(mut sink) = event_sink.lock() {
            sink(translate(&event));
        }
    }));
    let report = runner.run(request);
    runner.clear_progress();
    for file in &report.files {
        if let Ok(mut sink) = sink.lock() {
            sink(TransferProgress::File {
                name: file.name.clone(),
                done: file.done,
                total: file.total,
            });
            sink(TransferProgress::Done {
                name: file.name.clone(),
                ok: matches!(&file.outcome, Outcome::Done),
            });
        }
    }
    Ok(report)
}

/// The core's progress, in the CLI's words.
fn translate(event: &emuterra_core::transfer::Progress) -> TransferProgress {
    match event {
        emuterra_core::transfer::Progress::Started { name, total } => TransferProgress::File {
            name: name.clone(),
            done: 0,
            total: *total,
        },
        emuterra_core::transfer::Progress::Advanced { name, done, total } => {
            TransferProgress::File {
                name: name.clone(),
                done: *done,
                total: *total,
            }
        }
        emuterra_core::transfer::Progress::Finished { name, ok } => TransferProgress::Done {
            name: name.clone(),
            ok: *ok,
        },
    }
}

/// The progress, as a line for the terminal.
///
/// The **tracker** is what makes the line honest: it holds the samples of the
/// bytes that arrived, and the line says the rate and the time left only once
/// those samples are old enough to measure.
fn format_event(event: &TransferProgress, tracker: &mut progress::RateTracker) -> String {
    match event {
        TransferProgress::File { name, done, total } => {
            format!("  {}\n", tracker.line(name, *done, *total, Instant::now()))
        }
        TransferProgress::Done { name, ok } => {
            if *ok {
                format!("  ✓ {}\n", tracker.finished_line(name, Instant::now()))
            } else {
                format!(
                    "  ✗ {}\n",
                    i18n::t_with("command.progress.failed", &[("name", name)])
                )
            }
        }
        TransferProgress::Note(note) => {
            if note.ends_with('\n') {
                note.clone()
            } else {
                format!("{note}\n")
            }
        }
    }
}

/// The sentences of the folders a run refused to copy.
pub(crate) fn refused_folders(report: &TransferReport) -> Vec<String> {
    report
        .refused_trees
        .iter()
        .map(|tree| {
            crate::i18n::t_with(
                tree.message_key(),
                &[("destination", &tree.destination), ("reason", &tree.reason)],
            )
        })
        .collect()
}

/// The result of a run, as the person reads it or as JSON.
fn summary(json: bool, command: &str, alias: &str, report: &TransferReport) -> String {
    if json {
        let files: Vec<serde_json::Value> = report
            .files
            .iter()
            .map(|file| {
                serde_json::json!({
                    "name": file.name,
                    "state": state_of(&file.outcome),
                    "done": file.done,
                    "total": file.total,
                    "verification": file.verification.as_ref().map(|verification| {
                        serde_json::json!({
                            "level": verification.level.name(),
                            "passed": verification.passed,
                            "note": verification.note,
                            "detail": verification.detail,
                        })
                    }),
                })
            })
            .collect();
        return serde_json::to_string_pretty(&serde_json::json!({
            "command": command,
            "alias": alias,
            "files": files,
            "notes": report.notes,
            "refused_folders": refused_folders(report),
        }))
        .unwrap_or_default()
            + "\n";
    }
    let mut out = String::new();
    let done = report
        .files
        .iter()
        .filter(|file| matches!(file.outcome, Outcome::Done))
        .count();
    if report.all_done() {
        out.push_str(&format!(
            "✓ {}\n",
            crate::i18n::t_with(
                "cmd.transfer.moved",
                &[
                    ("what", command),
                    ("count", &done.to_string()),
                    (
                        "file",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.file.one",
                                "cmd.noun.file.few",
                                "cmd.noun.file.many",
                            ],
                            done,
                        ),
                    ),
                ],
            )
        ));
    } else {
        out.push_str(&format!(
            "✗ {}\n",
            crate::i18n::t_with(
                "cmd.transfer.moved-some",
                &[
                    ("what", command),
                    ("done", &done.to_string()),
                    ("count", &report.files.len().to_string()),
                    (
                        "file",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.file.one",
                                "cmd.noun.file.few",
                                "cmd.noun.file.many",
                            ],
                            report.files.len(),
                        ),
                    ),
                ],
            )
        ));
    }
    for file in report.failures() {
        match &file.outcome {
            Outcome::Failed(reason) => out.push_str(&format!("  ✗ {} — {reason}\n", file.name)),
            Outcome::Cancelled => out.push_str(&format!("  ✗ {} — cancelled\n", file.name)),
            Outcome::Done => {}
        }
    }
    for sentence in refused_folders(report) {
        out.push_str(&format!("  ✗ {sentence}\n"));
    }
    for note in &report.notes {
        out.push_str(&format!("  · {note}\n"));
    }
    out
}

/// The word a state is called by.
fn state_of(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::Failed(_) => "failed",
        Outcome::Cancelled => "cancelled",
    }
}

/// What a journal task is marked as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JournalMark {
    /// The task is paused — and can be started again.
    Paused,
    /// The task is cancelled — and cannot.
    Cancelled,
}

impl JournalMark {
    /// The state the task is put into.
    fn state(self) -> emuterra_transfer::journal::JournalState {
        match self {
            JournalMark::Paused => emuterra_transfer::journal::JournalState::Paused,
            JournalMark::Cancelled => emuterra_transfer::journal::JournalState::Cancelled,
        }
    }

    /// The word the state is called by.
    fn name(self) -> &'static str {
        match self {
            JournalMark::Paused => "paused",
            JournalMark::Cancelled => "cancelled",
        }
    }
}

/// `emt transfer ls` — the journal's tasks.
fn list(ctx: &Ctx) -> Result<String, Fault> {
    let files = files(ctx)?;
    let journal = read_journal(&files.journal)?;
    if ctx.json {
        let tasks: Vec<serde_json::Value> = journal
            .tasks()
            .iter()
            .map(|task| {
                serde_json::json!({
                    "id": task.id,
                    "alias": task.alias,
                    "state": journal_state_name(task.state),
                    "phase": journal_phase_name(task.phase),
                    "phase_done": task.phase_done.max(if task.phase == emuterra_transfer::journal::JournalPhase::Transferring { task.done_bytes() } else { 0 }),
                    "phase_total": task.phase_total.max(task.size),
                    "speed_bps": task.speed_bps,
                    "size": task.size,
                    "done": task.done_bytes(),
                    "local": task.local,
                    "remote": task.remote,
                })
            })
            .collect();
        return Ok(serde_json::to_string_pretty(&serde_json::json!({
            "tasks": tasks,
        }))
        .unwrap_or_default()
            + "\n");
    }
    if journal.tasks().is_empty() {
        return Ok("no transfers in the journal\n".to_string());
    }
    let mut out = String::new();
    for task in journal.tasks() {
        let state = if task.state == emuterra_transfer::journal::JournalState::Running {
            journal_phase_name(task.phase)
        } else {
            journal_state_name(task.state)
        };
        let phase_done = task.phase_done.max(
            if task.phase == emuterra_transfer::journal::JournalPhase::Transferring {
                task.done_bytes()
            } else {
                0
            },
        );
        out.push_str(&format!(
            "  {:<12} {:<8} {:>10}/{:<10} {:>10.1} MiB/s {}\n",
            state,
            task.alias,
            phase_done,
            task.phase_total.max(task.size),
            task.speed_bps as f64 / (1024.0 * 1024.0),
            task.id
        ));
    }
    Ok(out)
}

/// The word a journal state is called by.
fn journal_state_name(state: emuterra_transfer::journal::JournalState) -> &'static str {
    match state {
        emuterra_transfer::journal::JournalState::Queued => "queued",
        emuterra_transfer::journal::JournalState::Running => "running",
        emuterra_transfer::journal::JournalState::Paused => "paused",
        emuterra_transfer::journal::JournalState::Done => "done",
        emuterra_transfer::journal::JournalState::Failed => "failed",
        emuterra_transfer::journal::JournalState::Cancelled => "cancelled",
    }
}

fn journal_phase_name(phase: emuterra_transfer::journal::JournalPhase) -> &'static str {
    match phase {
        emuterra_transfer::journal::JournalPhase::Transferring => "transferring",
        emuterra_transfer::journal::JournalPhase::Verifying => "verifying",
    }
}

/// Reads the journal, and sweeps the part files it names.
///
/// The **sweep** is the housekeeping of every command of this group: a
/// transfer killed between the write and the rename leaves its part file next
/// to the destination, and the journal is what says which file that is. Only
/// the part files the journal can name are removed — the tasks that will not
/// be resumed — and a part file the journal cannot name is left alone.
fn read_journal(path: &std::path::Path) -> Result<emuterra_transfer::journal::Journal, Fault> {
    let journal = load_journal(path)?;
    emuterra_core::sweep::sweep_journal(&journal);
    Ok(journal)
}

/// Reads the journal file, without sweeping anything.
fn load_journal(path: &std::path::Path) -> Result<emuterra_transfer::journal::Journal, Fault> {
    use emuterra_transfer::journal::JournalError;
    match emuterra_transfer::journal::load(path, SystemTime::now()) {
        // A journal of another version is ignored (one note) and **kept**: a
        // newer build wrote it, and the writer refuses to replace it.
        Err(error @ JournalError::UnsupportedVersion { .. }) => {
            eprintln!(
                "{}",
                crate::i18n::t_with(
                    "cmd.transfer.journal-note",
                    &[
                        ("what", &path.display().to_string()),
                        ("why", &error.to_string()),
                    ],
                )
            );
            return Ok(emuterra_transfer::journal::Journal::new());
        }
        other => other,
    }
    .map_err(|error| {
        Fault::Config(format!(
            "✗ {}\n",
            crate::i18n::t_with(
                "cmd.transfer.journal-unreadable",
                &[
                    ("what", &path.display().to_string()),
                    ("why", &error.to_string()),
                ],
            )
        ))
    })
}

/// `emt transfer sweep` — the part files the transfers left behind.
fn sweep(ctx: &Ctx) -> Result<String, Fault> {
    let files = files(ctx)?;
    // The **shared** sweep: the same one the window runs at start-up.
    let report = emuterra_core::sweep::sweep_abandoned_part_files(&files.settings);
    if ctx.json {
        let removed: Vec<serde_json::Value> = report
            .removed
            .iter()
            .map(|path| serde_json::json!({ "path": path.to_string_lossy() }))
            .collect();
        let failed: Vec<serde_json::Value> = report
            .failed
            .iter()
            .map(|(path, reason)| {
                serde_json::json!({
                    "path": path.to_string_lossy(),
                    "reason": reason,
                })
            })
            .collect();
        return Ok(serde_json::to_string_pretty(&serde_json::json!({
            "removed": removed,
            "failed": failed,
        }))
        .unwrap_or_default()
            + "\n");
    }
    let mut out = String::new();
    for path in &report.removed {
        out.push_str(&format!("  removed  {}\n", path.display()));
    }
    for (path, reason) in &report.failed {
        out.push_str(&format!("  kept     {} ({reason})\n", path.display()));
    }
    if out.is_empty() {
        out.push_str("no abandoned part files\n");
    }
    Ok(out)
}

/// The journal's writer for the files of this run — the one code that
/// coordinates every writer.
fn journal_writer(
    path: &std::path::Path,
    settings: &emuterra_session::Settings,
) -> emuterra_transfer::journal::JournalSink {
    let interval = emuterra_transfer::journal::JournalSettings::from_settings(settings).interval;
    emuterra_transfer::journal::JournalSink::new(path.to_path_buf(), interval)
}

/// `emt transfer pause|cancel` — the journal is marked.
fn mark(ctx: &Ctx, id: Option<&str>, all: bool, mark: JournalMark) -> Result<String, Fault> {
    let files = files(ctx)?;
    if id.is_none() && !all {
        return Err(Fault::Usage(format!(
            "✗ a task is needed\n  emt transfer {} ID, or --all\n",
            mark.name()
        )));
    }
    // Reading the journal also **sweeps** the part files it names; the
    // marking itself is one coordinated transaction — read, decide and
    // replace under the journal's locks — so a command that marks while a
    // window's worker writes loses neither the worker's record nor the
    // mark.
    let _ = read_journal(&files.journal)?;
    let mut marked = 0usize;
    journal_writer(&files.journal, &files.settings)
        .transact(std::time::Instant::now(), true, |mut found| {
            let ids: Vec<String> = found.tasks().iter().map(|task| task.id.clone()).collect();
            for task_id in ids {
                let Some(task) = found.task_mut(&task_id) else {
                    continue;
                };
                let selected = all || id.map(|wanted| task.id == wanted).unwrap_or(false);
                if !selected {
                    continue;
                }
                task.state = mark.state();
                marked += 1;
            }
            (marked > 0).then_some(found)
        })
        .map_err(|error| {
            Fault::Config(format!(
                "✗ the journal {} could not be written: {error}\n",
                files.journal.display()
            ))
        })?;
    if marked == 0 {
        return Err(Fault::NotFound(
            "✗ there is no such task in the journal\n  \
             list the tasks: emt transfer ls\n"
                .to_string(),
        ));
    }
    Ok(if ctx.json {
        serde_json::to_string_pretty(&serde_json::json!({
            "action": mark.name(),
            "marked": marked,
        }))
        .unwrap_or_default()
            + "\n"
    } else {
        format!("✓ {marked} task(s) {}\n", mark.name())
    })
}

/// `emt transfer rm ID` (`Some`) and `emt transfer clear` (`None`) —
/// the window's *Remove* and *Clear finished*: finished tasks leave the
/// journal for good.
///
/// `rm` takes a done, failed or cancelled task and refuses one that can still
/// move; `clear` takes every done and cancelled task and leaves the failed
/// ones, as the dock does.
fn remove(ctx: &Ctx, id: Option<&str>) -> Result<String, Fault> {
    use emuterra_transfer::journal::JournalState;
    let files = files(ctx)?;
    let _ = read_journal(&files.journal)?;
    let mut removed = 0usize;
    let mut live = false;
    journal_writer(&files.journal, &files.settings)
        .transact(std::time::Instant::now(), true, |mut found| {
            let before = found.tasks.len();
            found.tasks.retain(|task| {
                let finished = match id {
                    Some(_) => matches!(
                        task.state,
                        JournalState::Done | JournalState::Failed | JournalState::Cancelled
                    ),
                    None => matches!(task.state, JournalState::Done | JournalState::Cancelled),
                };
                let selected = id.is_none_or(|wanted| task.id == wanted);
                if selected && !finished && id.is_some() {
                    live = true;
                }
                !(selected && finished)
            });
            removed = before - found.tasks.len();
            (removed > 0).then_some(found)
        })
        .map_err(|error| {
            Fault::Config(format!(
                "✗ the journal {} could not be written: {error}\n",
                files.journal.display()
            ))
        })?;
    if live {
        return Err(Fault::Usage(
            "✗ the transfer is not finished\n  \
             cancel it first: emt transfer cancel ID\n"
                .to_string(),
        ));
    }
    if removed == 0 && id.is_some() {
        return Err(Fault::NotFound(
            "✗ there is no such task in the journal\n  \
             list the tasks: emt transfer ls\n"
                .to_string(),
        ));
    }
    Ok(if ctx.json {
        serde_json::to_string_pretty(&serde_json::json!({
            "action": if id.is_some() { "rm" } else { "clear" },
            "removed": removed,
        }))
        .unwrap_or_default()
            + "\n"
    } else {
        format!("✓ {removed} task(s) removed\n")
    })
}

/// `emt transfer resume` — the paused tasks are run **here**.
fn resume(
    ctx: &Ctx,
    id: Option<&str>,
    all: bool,
    store: &Arc<dyn emuterra_secrets::SecretStore>,
    sink: &Progress,
) -> Result<String, Fault> {
    let files = files(ctx)?;
    if id.is_none() && !all {
        return Err(Fault::Usage(
            "✗ a task is needed\n  emt transfer resume ID, or --all\n".to_string(),
        ));
    }
    let journal = read_journal(&files.journal)?;
    let wanted: Vec<emuterra_transfer::journal::JournalTask> = journal
        .tasks()
        .iter()
        .filter(|task| {
            let selected = all || id.map(|wanted| task.id == wanted).unwrap_or(false);
            selected && task.state.is_resumable()
        })
        .cloned()
        .collect();
    if wanted.is_empty() {
        return Err(Fault::NotFound(
            "✗ there is no transfer to resume\n  \
             list the tasks: emt transfer ls\n"
                .to_string(),
        ));
    }
    // The tasks of **one** host at a time: a connection is per host, and the
    // journal may hold the tasks of several.
    let mut aliases: Vec<String> = Vec::new();
    for task in &wanted {
        if !aliases.contains(&task.alias) {
            aliases.push(task.alias.clone());
        }
    }
    let mut reports = Vec::new();
    for alias in aliases {
        let subset = subset_of(&wanted, &alias);
        let mut runner = open_runner(
            &alias,
            None,
            &files,
            &files.settings,
            Arc::clone(store),
            sink,
        )?;
        let report = resume_with(&mut runner, &subset, sink)?;
        reports.push((alias, report));
    }
    let failed = reports.iter().any(|(_, report)| !report.all_done());
    let mut out = String::new();
    for (alias, report) in &reports {
        out.push_str(&summary(ctx.json, "resume", alias, report));
    }
    if failed {
        return Err(Fault::Transfer(out));
    }
    Ok(out)
}

/// Runs the tasks of one host.
fn resume_with(
    runner: &mut TransferRunner<SftpStream>,
    subset: &emuterra_transfer::journal::Journal,
    sink: &Progress,
) -> Result<TransferReport, Fault> {
    let event_sink = Arc::clone(sink);
    runner.set_progress(Box::new(move |event| {
        if let Ok(mut sink) = event_sink.lock() {
            sink(translate(&event));
        }
    }));
    let report = runner.resume(subset);
    runner.clear_progress();
    for file in &report.files {
        if let Ok(mut sink) = sink.lock() {
            sink(TransferProgress::File {
                name: file.name.clone(),
                done: file.done,
                total: file.total,
            });
            sink(TransferProgress::Done {
                name: file.name.clone(),
                ok: matches!(&file.outcome, Outcome::Done),
            });
        }
    }
    Ok(report)
}

/// The journal's tasks of **one** host.
fn subset_of(
    wanted: &[emuterra_transfer::journal::JournalTask],
    alias: &str,
) -> emuterra_transfer::journal::Journal {
    let mut subset = emuterra_transfer::journal::Journal::new();
    for task in wanted {
        if task.alias == alias {
            subset.push(task.clone());
        }
    }
    subset
}

#[cfg(test)]
mod not_sftp_tests {
    /// The command line says the **same sentence** the window says.
    ///
    /// The row is the catalogue's and the sample is the server's own: a
    /// person who reads the shell's fault and the window's fault reads one
    /// fact twice, not two facts.
    #[test]
    fn a_server_that_answered_with_text_is_said_in_words() {
        let error = emuterra_core::transfer::TransferError::NotSftp {
            sample: "Mini welcome to the test server…".to_string(),
        };
        let sentence = crate::i18n::fault_sentence(error.sentence(), &error.to_string());
        assert!(
            sentence.contains("ForceCommand"),
            "the sentence names the usual cause: {sentence}"
        );
        assert!(
            sentence.contains("Mini welcome to the test server"),
            "the sentence shows what the server sent: {sentence}"
        );
    }
}

#[cfg(test)]
mod interrupt_tests {
    /// A refused folder fails the run and is said, even when no file had to
    /// move.
    #[test]
    fn a_refused_folder_fails_the_run_and_is_said() {
        let report = super::TransferReport {
            refused_trees: vec![emuterra_core::transfer::RefusedTree {
                destination: "/srv/docs".to_string(),
                reason: "permission denied".to_string(),
                source_unread: false,
            }],
            ..Default::default()
        };
        assert_eq!(super::code_of(&report), super::EXIT_TRANSFER_FAILED);
        let text = super::summary(false, "put", "web-1", &report);
        assert!(text.contains("/srv/docs"), "{text}");
        assert!(text.contains("(permission denied)"), "{text}");
    }

    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn ctrl_c_before_the_transfer_started_is_quiet() {
        let started = AtomicBool::new(false);
        assert!(!interrupt_note(&started), "a prompt is not a transfer");
        started.store(true, Ordering::Relaxed);
        assert!(interrupt_note(&started));
    }

    #[test]
    fn only_a_file_event_marks_the_start_not_the_password_prompt() {
        TRANSFER_STARTED.store(false, Ordering::Relaxed);
        let sink = printing_sink();
        (sink.lock().unwrap())(TransferProgress::Note("Password: ".to_string()));
        assert!(!TRANSFER_STARTED.load(Ordering::Relaxed));
        (sink.lock().unwrap())(TransferProgress::File {
            name: "a".to_string(),
            done: 1,
            total: 2,
        });
        assert!(TRANSFER_STARTED.load(Ordering::Relaxed));
        TRANSFER_STARTED.store(false, Ordering::Relaxed);
    }
}
