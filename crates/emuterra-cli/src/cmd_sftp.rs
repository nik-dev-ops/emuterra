//! `emt sftp` — the **REPL** and the one-shot commands.
//!
//! ## What it is
//!
//! Two shapes of one command:
//!
//! * `emt sftp HOST` — a **REPL**: it reads one command per line from
//!   the terminal (or from a pipe) and runs each one on the **same** session.
//! * `emt sftp HOST <cmd> [args]` — **one shot**: the command runs and the
//!   program exits.
//!
//! `--batch FILE` runs the lines of a file, and stops at the **first**
//! failure — a batch that keeps going after a failure is a batch that hides
//! it.
//!
//! ## The commands
//!
//! `ls [-a] [-l]`, `cd`, `lcd`, `pwd`, `get`, `put`, `mkdir`, `rm`, `rmdir`,
//! `mv`, `chmod MODE PATH`, `stat`, `ln -s`, `readlink`, `df`.
//!
//! ## One connection, one authentication
//!
//! The session is **one** runner: the listing, the `mkdir` and the transfer all ride the
//! **same** SFTP channel, so the person is asked for the password **once**. The runner's own
//! client is the one the REPL asks for a listing, and the runner's own runtime is the one that
//! drives it.
//!
//! ## The two streams
//!
//! **Stdout is data** and **stderr is messages**. The result of a command is data; the prompt,
//! the progress of a transfer and the reason a command failed are messages.
//!
//! ## The exit codes
//!
//! | Code | Meaning |
//! |---|---|
//! | 0 | every command that was asked for worked |
//! | 1 | the server refused the operation |
//! | 2 | a usage fault — an unknown command, a missing argument |
//! | 3 | the server refused the credentials |
//! | 4 | the connection could not be opened |
//! | 5 | there is no such file, or no such host |
//! | 6 | **the transfer failed** — the bytes did not arrive, or the verification did not pass |
//! | 8 | the configuration is broken |
//!
//! The codes come from the **kind** of the failure and never from the English
//! of a message.
//!
//! ## The `trust` feature
//!
//! The command opens a connection, so it is behind the `trust` feature — like
//! `put`, `get` and `known-hosts`. The **default** build does not have it at
//! all: its help does not advertise `sftp`, and `emt sftp` is an unknown
//! subcommand.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use emuterra_core::transfer::{Direction, SftpStream, TransferRunner};
use emuterra_sshfs::{Attrs, CopyWay, NameEntry, RemotePath, SftpClient, SftpError, StatusCode};

use crate::cmd_transfer::{self, Files, Progress, TransferProgress};
use crate::i18n;
use crate::progress;

mod compare;
mod scp_side;
mod sudo_asker;
use crate::{Ctx, Output, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
pub(crate) use sudo_asker::CliSudoAsker;

/// The exit code of a failed transfer.
pub const EXIT_TRANSFER_FAILED: u8 = cmd_transfer::EXIT_TRANSFER_FAILED;

/// The arguments of `emt sftp`.
#[derive(Debug, Clone)]
pub struct SftpArgs {
    /// The host — an alias from the ssh config
    pub host: String,
    /// The one-shot command and its arguments — empty for the REPL.
    pub command: Vec<String>,
    /// A file of commands to run, one per line.
    pub batch: Option<PathBuf>,
    /// Read the password of the host from standard input
    pub stdin: bool,
    /// Force SCP for this session (`sftp.mode = scp`, whatever the setting or
    /// the bookmark's pin say).
    pub scp: bool,
    /// Run the SFTP server under `sudo` on the host (`--sudo`).
    pub sudo: bool,
}

/// Why a command did not do what it was asked.
#[derive(Debug)]
enum Fault {
    /// The command does not make sense.
    Usage(String),
    /// The file, or the host, is not there.
    NotFound(String),
    /// The connection could not be opened.
    Connect(String),
    /// The **credentials** were refused.
    Auth(String),
    /// The configuration is broken.
    Config(String),
    /// The server refused the operation.
    Remote(String),
    /// The bytes did not arrive, or the verification did not pass.
    TransferFailed(String),
}

impl Fault {
    /// The exit code and the message.
    fn into_parts(self) -> (u8, String) {
        match self {
            Fault::Usage(message) => (EXIT_USAGE, message),
            Fault::NotFound(message) => (EXIT_NOT_FOUND, message),
            Fault::Connect(message) => (crate::EXIT_CONNECT, message),
            Fault::Auth(message) => (crate::cmd_transfer::EXIT_AUTH, message),
            Fault::Config(message) => (crate::EXIT_CONFIG, message),
            Fault::Remote(message) => (EXIT_GENERAL, message),
            Fault::TransferFailed(message) => (EXIT_TRANSFER_FAILED, message),
        }
    }
}

/// The session the commands run in.
///
/// One **runner**: the listing and the transfer ride the same channel, so
/// the person is asked for the password once.
struct Session {
    /// The runner — the engine, the backend and the journal.
    runner: TransferRunner<SftpStream>,
    /// The files the command reads — the config, the settings, the journal.
    files: Files,
    /// The alias of the host.
    alias: String,
    /// Where the remote commands start: the remembered folder, or the
    /// server's own working directory.
    remote_dir: String,
    /// Where a `get` puts a file that was not given a name.
    local_dir: PathBuf,
}

/// What the commands run against: the SFTP session, or the SCP one.
enum Backend {
    Sftp(Box<Session>),
    Scp(Box<scp_side::ScpSession>),
}

/// The line a fault is printed as: one cross, one newline, whatever the
/// message already carries (the transfer layer's own messages start with `✗`).
pub(crate) fn fault_line(message: &str) -> String {
    let text = message.trim_end_matches('\n');
    let text = text.strip_prefix("✗ ").unwrap_or(text);
    format!("✗ {text}\n")
}

thread_local! {
    /// Set by [`summary`] when a transfer did not make it whole, so a one-shot
    /// or batch run can exit non-zero.
    static TRANSFER_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Takes (and clears) the failed-transfer flag.
fn take_transfer_failed() -> bool {
    TRANSFER_FAILED.with(|flag| flag.replace(false))
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, args: &SftpArgs) -> u8 {
    let store = crate::store::selected(
        ctx,
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(args.stdin)),
    )
    .store;
    // **Not `stdin.lock()`**: the lock would be held for the whole run, and the
    // password asker (`--stdin`) reads the same standard input while the session
    // opens — a deadlock. `Stdin` locks per read, and the byte-wise password
    // reader and this reader share its one internal buffer.
    let mut input = std::io::BufReader::new(std::io::stdin());
    output_with_store(ctx, args, store, &mut input).print()
}

/// The command's output, with the **store** given.
///
/// The store is a seam because the product's store is the OS keyring, and a
/// test that wrote a secret into it would be a test that changes the world.
pub fn output_with_store(
    ctx: &Ctx,
    args: &SftpArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    input: &mut dyn BufRead,
) -> Output {
    match execute(ctx, args, store, input) {
        Ok(output) => output,
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output::fault(fault_line(&message), code)
        }
    }
}

/// The work: the one-shot command, the batch file, or the REPL.
fn execute(
    ctx: &Ctx,
    args: &SftpArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    input: &mut dyn BufRead,
) -> Result<Output, Fault> {
    let mut session = open_session(ctx, args, &store)?;
    let mut stdout = String::new();
    let mut stderr = String::new();

    // The **one shot**: one command, and the program is done.
    if !args.command.is_empty() {
        let words: Vec<String> = args.command.clone();
        take_transfer_failed();
        return match dispatch(ctx, &mut session, &words) {
            Ok(text) => Ok(Output {
                stdout: text,
                stderr,
                code: if take_transfer_failed() {
                    EXIT_TRANSFER_FAILED
                } else {
                    EXIT_OK
                },
            }),
            Err(fault) => {
                let (code, message) = fault.into_parts();
                Ok(Output {
                    stdout,
                    stderr: fault_line(&message),
                    code,
                })
            }
        };
    }

    // The **batch**: every line of the file, and the **first** failure stops
    // it.
    if let Some(path) = &args.batch {
        let text = std::fs::read_to_string(path).map_err(|error| {
            Fault::Config(crate::i18n::t_with(
                "cmd.sftp.batch-unreadable",
                &[
                    ("path", &path.display().to_string()),
                    ("error", &error.to_string()),
                ],
            ))
        })?;
        for line in text.lines() {
            let words = split_line(line);
            if words.is_empty() || words[0].starts_with('#') {
                continue;
            }
            match dispatch(ctx, &mut session, &words) {
                Ok(text) => {
                    stdout.push_str(&text);
                    if take_transfer_failed() {
                        return Ok(Output {
                            stdout,
                            stderr,
                            code: EXIT_TRANSFER_FAILED,
                        });
                    }
                }
                Err(fault) => {
                    let (code, message) = fault.into_parts();
                    stderr.push_str(&fault_line(&message));
                    return Ok(Output {
                        stdout,
                        stderr,
                        code,
                    });
                }
            }
        }
        return Ok(Output {
            stdout,
            stderr,
            code: EXIT_OK,
        });
    }

    // The **REPL**: one command per line, and the session stays open.
    loop {
        stderr.push_str("sftp> ");
        let mut line = String::new();
        let read = input.read_line(&mut line).map_err(|error| {
            Fault::Config(crate::i18n::t_with(
                "cmd.sftp.input-unreadable",
                &[("error", &error.to_string())],
            ))
        })?;
        if read == 0 {
            break;
        }
        let words = split_line(line.trim_end_matches(['\r', '\n']));
        if words.is_empty() || words[0].starts_with('#') {
            continue;
        }
        if words[0] == "quit" || words[0] == "exit" {
            break;
        }
        match dispatch(ctx, &mut session, &words) {
            Ok(text) => stdout.push_str(&text),
            Err(fault) => {
                let (_, message) = fault.into_parts();
                stderr.push_str(&fault_line(&message));
            }
        }
    }
    Ok(Output {
        stdout,
        stderr,
        code: EXIT_OK,
    })
}

/// Opens the session — one connection, one authentication.
///
/// By the mode (`--scp`, the bookmark's pin, `sftp.mode`): the SFTP runner, or
/// the SCP side when the mode says so or `auto` was refused the subsystem.
fn open_session(
    ctx: &Ctx,
    args: &SftpArgs,
    store: &Arc<dyn emuterra_secrets::SecretStore>,
) -> Result<Backend, Fault> {
    let files: Files = cmd_transfer::files(ctx).map_err(transfer_fault)?;
    let sink = progress_sink();
    if args.sudo && args.scp {
        return Err(Fault::Usage(format!(
            "✗ {}\n",
            crate::i18n::t("cmd.sftp.sudo-with-scp")
        )));
    }
    let mode = cmd_transfer::mode_for(ctx, &files, &args.host, args.scp);
    if args.sudo && matches!(mode, emuterra_core::scp::SftpMode::Scp) {
        return Err(Fault::Usage(format!(
            "✗ {}\n",
            crate::i18n::t("cmd.sftp.sudo-host-is-scp")
        )));
    }
    let sudo_asker = args.sudo.then(|| sudo_asker::CliSudoAsker::new(args.stdin));
    let opened = cmd_transfer::open_with(
        &args.host,
        None,
        &files,
        &files.settings,
        Arc::clone(store),
        &sink,
        mode,
        sudo_asker
            .as_ref()
            .map(|asker| asker as &dyn emuterra_core::sftp_sudo::SudoAsker),
        args.stdin,
    )
    .map_err(transfer_fault)?;
    let local_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // The start directory: the **remembered** folder of the bookmark, and the
    // server's own working directory when there is none.
    let remembered = if is_a_bookmark(ctx, &args.host) {
        remembered_folder(&args.host)
    } else {
        None
    };
    match opened {
        cmd_transfer::Opened::Sftp(runner) => {
            let runner = *runner;
            let remote_dir = remembered.unwrap_or_else(|| server_cwd(&runner));
            Ok(Backend::Sftp(Box::new(Session {
                runner,
                files,
                alias: args.host.clone(),
                remote_dir,
                local_dir,
            })))
        }
        cmd_transfer::Opened::Scp(conn) => {
            let remote_dir = remembered.unwrap_or_else(|| scp_side::server_cwd(&conn.channels));
            Ok(Backend::Scp(Box::new(scp_side::ScpSession {
                conn,
                files,
                alias: args.host.clone(),
                remote_dir,
                local_dir,
                sink,
            })))
        }
    }
}

/// Runs one command against whichever side the session has.
fn dispatch(ctx: &Ctx, backend: &mut Backend, words: &[String]) -> Result<String, Fault> {
    match backend {
        Backend::Sftp(session) => run_command(ctx, session, words),
        Backend::Scp(session) => scp_side::run(ctx, session, words),
    }
}

/// The sink the progress goes to — **stderr**, as the design says.
fn progress_sink() -> Progress {
    // The tracker is the command line's own: it counts the **moments** the
    // bytes arrived at, and the rate is what the bytes and the moments give.
    let mut tracker = progress::RateTracker::new();
    Arc::new(Mutex::new(move |event: TransferProgress| {
        let line = format!("  {}\n", describe(&event, &mut tracker));
        eprint!("{line}");
    }))
}

/// The runner's fault, as this command's fault.
fn transfer_fault(fault: cmd_transfer::Fault) -> Fault {
    let (code, message) = fault.into_parts();
    match code {
        EXIT_USAGE => Fault::Usage(message),
        EXIT_NOT_FOUND => Fault::NotFound(message),
        crate::EXIT_CONNECT => Fault::Connect(message),
        crate::cmd_transfer::EXIT_AUTH => Fault::Auth(message),
        crate::EXIT_CONFIG => Fault::Config(message),
        EXIT_TRANSFER_FAILED => Fault::TransferFailed(message),
        _ => Fault::Remote(message),
    }
}

/// The server's own working directory.
fn server_cwd(runner: &TransferRunner<SftpStream>) -> String {
    runner
        .realpath_remote(&RemotePath::from_text("."))
        .map(|path| path.to_string())
        .unwrap_or_else(|_| "/".to_string())
}

/// The folder that is remembered for a host.
///
/// The remembered folder lives in `sftp_state.toml` in the **data** directory,
/// one entry per bookmark alias. The file is written by the window's side tab;
/// this reader is the CLI's half of it, and the two halves read the same file.
///
/// The reader is **tolerant** on purpose: the file's shape is the window's
/// business, and a CLI that refused a shape it did not know would answer
/// "there is no remembered folder" to a file that has one. So both shapes are
/// read: a `[folders]` table, and the alias at the top level.
fn remembered_folder(alias: &str) -> Option<String> {
    let path = emuterra_session::Paths::resolve()
        .data
        .join("sftp_state.toml");
    let text = std::fs::read_to_string(path).ok()?;
    let document: toml::Value = toml::from_str(&text).ok()?;
    let entry = document
        .get("folders")
        .and_then(|folders| folders.get(alias))
        .or_else(|| document.get(alias));
    let entry = entry?.as_str()?;
    if entry.is_empty() {
        None
    } else {
        Some(entry.to_string())
    }
}

/// Whether the host is one of the person's **bookmarks**.
///
/// The remembered folder is a fact about a bookmark, so a host that is only in
/// the ssh config has none — and the CLI asks the bookmark store, which is the
/// only thing that knows.
fn is_a_bookmark(ctx: &Ctx, alias: &str) -> bool {
    let Some(path) = &ctx.bookmarks_path else {
        return false;
    };
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        path.clone(),
        settings_path_of(ctx),
    );
    let Ok(bookmarks) = store.load() else {
        return false;
    };
    bookmarks
        .iter()
        .any(|bookmark| bookmark.alias.as_deref() == Some(alias))
}

/// The path of the settings file — the bookmark store's lock policy reads it.
fn settings_path_of(ctx: &Ctx) -> PathBuf {
    ctx.settings_path
        .clone()
        .unwrap_or_else(|| emuterra_session::Paths::resolve().settings_file())
}

/// The commands the REPL knows — and the **catalogue row** that says what each
/// one does.
const COMMANDS: &[(&str, &str)] = &[
    ("ls", "cmd.sftp.ls.about"),
    ("cd", "cmd.sftp.cd.about"),
    ("lcd", "cmd.sftp.lcd.about"),
    ("pwd", "cmd.sftp.pwd.about"),
    ("get", "cmd.sftp.get.about"),
    ("put", "cmd.sftp.put.about"),
    ("mkdir", "cmd.sftp.mkdir.about"),
    ("touch", "cmd.sftp.touch.about"),
    ("rm", "cmd.sftp.rm.about"),
    ("rmdir", "cmd.sftp.rmdir.about"),
    ("mv", "cmd.sftp.mv.about"),
    ("cp", "cmd.sftp.cp.about"),
    ("chmod", "cmd.sftp.chmod.about"),
    ("stat", "cmd.sftp.stat.about"),
    ("ln", "cmd.sftp.ln.about"),
    ("readlink", "cmd.sftp.readlink.about"),
    ("df", "cmd.sftp.df.about"),
    ("compare", "cmd.sftp.compare.about"),
    ("help", "cmd.sftp.help.about"),
    ("quit", "cmd.sftp.quit.about"),
];

/// Runs one command.
fn run_command(ctx: &Ctx, session: &mut Session, words: &[String]) -> Result<String, Fault> {
    let name = words[0].as_str();
    let args = &words[1..];
    match name {
        "ls" => ls(ctx, session, args),
        "cd" => cd(session, args),
        "lcd" => lcd(session, args),
        "pwd" => pwd(ctx, session),
        "get" => get(ctx, session, args),
        "put" => put(ctx, session, args),
        "mkdir" => mkdir(session, args),
        "touch" => touch(session, args),
        "rm" => rm(session, args),
        "rmdir" => rmdir(session, args),
        "mv" => mv(session, args),
        "cp" => cp(ctx, session, args),
        "chmod" => chmod(session, args),
        "stat" => stat(ctx, session, args),
        "ln" => ln(session, args),
        "readlink" => readlink(ctx, session, args),
        "df" => df(ctx, session, args),
        "compare" => compare(ctx, session, args),
        "help" => Ok(help()),
        other => Err(Fault::Usage(format!(
            "{}\n{}",
            crate::i18n::t_with("cmd.sftp.unknown-command", &[("command", other)]),
            help()
        ))),
    }
}

/// The help — the list of the commands.
fn help() -> String {
    let mut text = format!("{}\n", crate::i18n::t("cmd.sftp.help-title"));
    for (name, key) in COMMANDS {
        text.push_str(&format!("  {name:<10} {}\n", crate::i18n::t(key)));
    }
    text
}

/// Splits a line into words.
///
/// A word may be quoted with `"` — a path with a space in it is one word —
/// and a word may be empty (`""` is an empty word).
fn split_line(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for character in line.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            character if character.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            character => {
                current.push(character);
                started = true;
            }
        }
    }
    if started {
        words.push(current);
    }
    words
}

/// A remote path, resolved against the session's directory.
fn remote_path(session: &Session, argument: &str) -> String {
    if argument.starts_with('/') {
        argument.to_string()
    } else if argument.is_empty() {
        session.remote_dir.clone()
    } else {
        format!("{}/{}", session.remote_dir.trim_end_matches('/'), argument)
    }
}

/// A local path, resolved against the session's directory.
fn local_path(session: &Session, argument: &str) -> PathBuf {
    let path = Path::new(argument);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        session.local_dir.join(path)
    }
}

/// `ls [-a] [-l] [PATH]`.
fn ls(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    // The hidden files are shown when the settings say so (`sftp.hidden_files`)
    // and `-a` shows them whatever the settings say — the flag is the person
    // asking, and a flag that is ignored is worse than no flag.
    let mut show_hidden = session.files.settings.bool_or_default("sftp.hidden_files");
    let mut long = false;
    let mut target = String::new();
    for argument in args {
        match argument.as_str() {
            "-a" | "-A" => show_hidden = true,
            "-l" => long = true,
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(Fault::Usage(format!(
                    "{}\n  {}\n",
                    crate::i18n::t_with("cmd.sftp.ls-option", &[("option", other)]),
                    crate::i18n::t("cmd.sftp.ls-options-hint")
                )))
            }
            other => target = other.to_string(),
        }
    }
    let path = remote_path(session, &target);
    let entries = session
        .runner
        .list_remote(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    let mut visible: Vec<&NameEntry> = Vec::new();
    for entry in &entries {
        if !show_hidden && entry.name.as_bytes().starts_with(b".") {
            continue;
        }
        visible.push(entry);
    }
    if ctx.json {
        let rows: Vec<serde_json::Value> = visible.iter().map(|entry| entry_json(entry)).collect();
        let document = serde_json::json!({
            "command": "ls",
            "path": path,
            "entries": rows,
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    if long {
        let mut text = String::new();
        for entry in &visible {
            text.push_str(&format!(
                "{} {:>10} {:<8} {:<8} {}\n",
                mode_string(entry.attrs.permissions.unwrap_or(0)),
                entry.attrs.size.unwrap_or(0),
                entry.attrs.uid.unwrap_or(0),
                entry.attrs.gid.unwrap_or(0),
                crate::display_safe::display_name(&entry.name.to_string())
            ));
        }
        Ok(text)
    } else {
        let mut text = String::new();
        for entry in &visible {
            text.push_str(&format!(
                "{}\n",
                crate::display_safe::display_name(&entry.name.to_string())
            ));
        }
        Ok(text)
    }
}

/// `compare LOCAL REMOTE`: marks what differs between a local and a remote
/// folder, by name, size and modified time — the Files page's *Compare*.
fn compare(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let (local, remote) = compare::two_arguments(args)?;
    let show_hidden = session.files.settings.bool_or_default("sftp.hidden_files");
    let path = remote_path(session, &remote);
    let entries = session
        .runner
        .list_remote(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    let items: Vec<compare::RemoteItem> = entries
        .iter()
        .map(|entry| compare::RemoteItem {
            name: entry.name.to_string(),
            is_dir: kind_of(entry.attrs.permissions.unwrap_or(0)) == "directory",
            size: entry.attrs.size.unwrap_or(0),
            mtime: i64::from(entry.attrs.mtime.unwrap_or(0)),
        })
        .collect();
    compare::report(
        ctx,
        &local_path(session, &local),
        &path,
        &items,
        show_hidden,
    )
}

/// One entry, as JSON.
fn entry_json(entry: &NameEntry) -> serde_json::Value {
    let permissions = entry.attrs.permissions.unwrap_or(0);
    serde_json::json!({
        "name": entry.name.to_string(),
        "size": entry.attrs.size.unwrap_or(0),
        "permissions": permissions,
        "mode": mode_string(permissions),
        "uid": entry.attrs.uid,
        "gid": entry.attrs.gid,
        "mtime": entry.attrs.mtime,
        "type": kind_of(permissions),
    })
}

/// The kind of a thing, from the type bits of its mode.
fn kind_of(permissions: u32) -> &'static str {
    match permissions & 0o170_000 {
        0o040_000 => "directory",
        0o120_000 => "symlink",
        0o100_000 => "file",
        _ => "other",
    }
}

/// The mode of a thing, as the letters `ls -l` prints — the **shared**
/// rule, the one the window's properties panel prints too.
fn mode_string(permissions: u32) -> String {
    emuterra_core::mode::mode_string(permissions)
}

/// `cd PATH`.
fn cd(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "cd", "PATH")?;
    let path = remote_path(session, &argument);
    let attributes = session
        .runner
        .stat_remote_result(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    let permissions = attributes.permissions.unwrap_or(0);
    if permissions & 0o170_000 != 0o040_000 {
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with("cmd.sftp.not-a-directory", &[("path", &path)])
        )));
    }
    let canonical = session
        .runner
        .realpath_remote(&RemotePath::from_text(&path))
        .map(|path| path.to_string())
        .unwrap_or(path);
    session.remote_dir = canonical;
    Ok(String::new())
}

/// `lcd PATH`.
fn lcd(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "lcd", "PATH")?;
    let path = local_path(session, &argument);
    if !path.is_dir() {
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with(
                "cmd.sftp.not-a-directory",
                &[("path", &path.display().to_string())]
            )
        )));
    }
    session.local_dir = path;
    Ok(String::new())
}

/// `pwd`.
fn pwd(ctx: &Ctx, session: &mut Session) -> Result<String, Fault> {
    if ctx.json {
        let document = serde_json::json!({
            "command": "pwd",
            "path": session.remote_dir,
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    Ok(format!("{}\n", session.remote_dir))
}

/// The one argument of a command.
fn one_argument(args: &[String], command: &str, what: &str) -> Result<String, Fault> {
    match args.len() {
        1 => Ok(args[0].clone()),
        0 => Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t_with(
                "cmd.sftp.needs-argument",
                &[("command", command), ("what", what)]
            ),
            crate::i18n::t_with(
                "cmd.sftp.usage-hint",
                &[("command", command), ("what", what)]
            )
        ))),
        _ => Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t_with(
                "cmd.sftp.takes-one-argument",
                &[("command", command), ("what", what)]
            ),
            crate::i18n::t_with(
                "cmd.sftp.usage-hint",
                &[("command", command), ("what", what)]
            )
        ))),
    }
}

/// `mkdir PATH`.
fn mkdir(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "mkdir", "PATH")?;
    let path = remote_path(session, &argument);
    session
        .runner
        .mkdir_remote(&RemotePath::from_text(&path), &Attrs::empty())
        .map_err(sftp_fault)?;
    Ok(format!("✓ {path}\n"))
}

/// `touch PATH`: an empty file, refused when the name is taken (the window's
/// *New file*).
fn touch(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "touch", "PATH")?;
    let path = remote_path(session, &argument);
    session
        .runner
        .create_remote_file(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    Ok(format!("✓ {path}\n"))
}

/// `rm [-r --yes] PATH`.
///
/// `-r` removes a **folder with everything in it**: the same walk
/// (`emuterra_core::sftp::remove_tree`) the window's *Delete* runs — links
/// are unlinked and never followed, an entry the server refuses is named and
/// the rest still goes. It needs `--yes` (or `-y`): the window asks first and
/// a command line that removes a tree on a typo does not.
fn rm(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let mut recursive = false;
    let mut yes = false;
    let mut rest: Vec<String> = Vec::new();
    for word in args {
        match word.as_str() {
            "-r" | "-R" | "--recursive" => recursive = true,
            "-y" | "--yes" => yes = true,
            _ => rest.push(word.clone()),
        }
    }
    let argument = one_argument(&rest, "rm", "PATH")?;
    let path = remote_path(session, &argument);
    if recursive {
        if !yes {
            return Err(Fault::Usage(format!(
                "{}\n",
                crate::i18n::t_with("cmd.sftp.rm-needs-yes", &[("path", &path)])
            )));
        }
        return rm_recursive(session, &path);
    }
    session
        .runner
        .remove_remote(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    Ok(format!("✓ {path}\n"))
}

/// The recursive remove: the report is the command's answer, and a remove
/// that left entries behind exits 1 with one line per entry.
fn rm_recursive(session: &mut Session, path: &str) -> Result<String, Fault> {
    let client = session.runner.sftp_client();
    let runtime = session.runner.shared_runtime();
    // The entry itself is looked at **without** following a link: `rm -r`
    // of a link to a folder removes the link.
    let remote = RemotePath::from_text(path);
    let attributes = runtime
        .block_on(client.lstat(&remote))
        .map_err(sftp_fault)?;
    let is_directory = attributes.permissions.unwrap_or(0) & 0o170_000 == 0o040_000;
    let mut files = emuterra_core::sftp::SftpDirectoryLister::with_shared_runtime(client, runtime);
    let report = emuterra_core::sftp::remove_tree(&mut files, path, is_directory);
    if report.is_complete() {
        return Ok(format!(
            "{}\n",
            crate::i18n::t_with(
                "cmd.sftp.rm-done",
                &[("path", path), ("removed", &report.removed.to_string())]
            )
        ));
    }
    let mut message = crate::i18n::t_with(
        "cmd.sftp.rm-incomplete",
        &[
            ("path", path),
            ("removed", &report.removed.to_string()),
            ("failed", &report.failures.len().to_string()),
        ],
    );
    for failure in &report.failures {
        message.push_str("\n  ");
        message.push_str(&failure.sentence());
    }
    Err(Fault::Remote(message))
}

/// `rmdir PATH`.
fn rmdir(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "rmdir", "PATH")?;
    let path = remote_path(session, &argument);
    session
        .runner
        .rmdir_remote(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    Ok(format!("✓ {path}\n"))
}

/// `mv OLD NEW`.
fn mv(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    if args.len() != 2 {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.mv-needs-two"),
            crate::i18n::t("cmd.sftp.mv-usage")
        )));
    }
    let old = remote_path(session, &args[0]);
    let new = remote_path(session, &args[1]);
    session
        .runner
        .rename_remote(&RemotePath::from_text(&old), &RemotePath::from_text(&new))
        .map_err(sftp_fault)?;
    Ok(format!(
        "{}\n",
        crate::i18n::t_with("cmd.sftp.moved", &[("old", &old), ("new", &new)])
    ))
}

/// `cp SRC… DST` — the **copy** of the pane's `Ctrl+C`/`Ctrl+V`.
///
/// The same operation the **Files tab** does: *copy entries into a
/// destination folder*. The window copies between its two panes and the
/// command line copies on the server — and the rule that decides **where**
/// a copied entry lands is [`emuterra_core::copy`]'s, so the two cannot
/// disagree.
///
/// A **name** that may not become a path component is **refused with a
/// reason** and the copy is not made: a name is data, never a command and
/// never a fragment of one.
fn cp(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    if args.len() < 2 {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.cp-needs-two"),
            crate::i18n::t("cmd.sftp.cp-usage")
        )));
    }
    if args.len() == 2 {
        if let Some(text) = cp_to_new_name(ctx, session, &args[0], &args[1])? {
            return Ok(text);
        }
    }
    let destination = remote_path(session, args.last().expect("destination"));
    let sources: Vec<String> = args[..args.len() - 1]
        .iter()
        .map(|argument| remote_path(session, argument))
        .collect();
    // The **plan** is the shared rule's: the destination of every source is
    // the folder with the source's own name.
    let plan = emuterra_core::copy::plan_into(&sources, &destination);
    if plan.is_empty() {
        let note = plan
            .refusal_note()
            .unwrap_or_else(|| crate::i18n::t("cmd.sftp.nothing-copied"));
        return Err(Fault::Usage(format!("{note}\n")));
    }

    let mut copies: Vec<(String, String, u64, Option<CopyWay>)> = Vec::new();
    let mut refusals = plan.refusals.clone();
    for pair in &plan.pairs {
        let source = RemotePath::from_text(&pair.source);
        let attributes = session
            .runner
            .stat_remote_result(&source)
            .map_err(sftp_fault)?;
        let is_directory = attributes.permissions.unwrap_or(0) & 0o170_000 == 0o040_000;
        let target = RemotePath::from_text(&pair.destination);
        let (bytes, way) = if is_directory {
            (copy_tree(session, &source, &target)?, None)
        } else {
            let (bytes, way) = copy_file(session, &source, &target)?;
            (bytes, Some(way))
        };
        copies.push((pair.source.clone(), pair.destination.clone(), bytes, way));
    }
    refusals.dedup();

    if ctx.json {
        let rows: Vec<serde_json::Value> = copies
            .iter()
            .map(|(source, destination, bytes, way)| {
                serde_json::json!({
                    "source": source,
                    "destination": destination,
                    "bytes": bytes,
                    "way": way.map(way_word),
                })
            })
            .collect();
        let document = serde_json::json!({
            "command": "cp",
            "copies": rows,
            "refused": refusals,
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }

    let mut text = String::new();
    for (source, destination, bytes, way) in &copies {
        text.push_str(&format!(
            "{}\n",
            crate::i18n::t_with(
                "cmd.sftp.copied",
                &[
                    ("source", source),
                    ("destination", destination),
                    ("bytes", &bytes.to_string()),
                    (
                        "how",
                        &match way {
                            Some(way) => format!(", {}", way_sentence(*way)),
                            None => String::new(),
                        },
                    ),
                ]
            )
        ));
    }
    for reason in &refusals {
        text.push_str(&format!("✗ {reason}\n"));
    }
    Ok(text)
}

/// The word the JSON carries for how a file was copied.
fn way_word(way: CopyWay) -> &'static str {
    match way {
        CopyWay::OnServer => "server",
        CopyWay::ThroughClient => "client",
    }
}

/// The sentence the text output carries for how a file was copied.
fn way_sentence(way: CopyWay) -> String {
    match way {
        CopyWay::OnServer => crate::i18n::t("cmd.sftp.copied-on-server"),
        CopyWay::ThroughClient => crate::i18n::t("cmd.sftp.copied-through-client"),
    }
}

/// `cp SRC DST` where `DST` is **not** an existing folder and `SRC` is a
/// file: `DST` is the name of the copy — the CLI's half of the window's
/// *Duplicate*. An existing file is refused, as *Duplicate* refuses it.
/// `None` means the usual rule (copy into a folder) applies.
fn cp_to_new_name(
    ctx: &Ctx,
    session: &Session,
    src: &str,
    dst: &str,
) -> Result<Option<String>, Fault> {
    let source = remote_path(session, src);
    let destination = remote_path(session, dst);
    let target = RemotePath::from_text(&destination);
    if let Ok(attributes) = session.runner.stat_remote_result(&target) {
        if attributes.permissions.unwrap_or(0) & 0o170_000 == 0o040_000 {
            return Ok(None);
        }
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with(
                "cmd.sftp.destination-there",
                &[("destination", &destination)]
            )
        )));
    }
    let from = RemotePath::from_text(&source);
    let attributes = session
        .runner
        .stat_remote_result(&from)
        .map_err(sftp_fault)?;
    if attributes.permissions.unwrap_or(0) & 0o170_000 == 0o040_000 {
        return Ok(None);
    }
    let (bytes, way) = copy_file(session, &from, &target)?;
    if ctx.json {
        let document = serde_json::json!({
            "command": "cp",
            "copies": [{
                "source": source,
                "destination": destination,
                "bytes": bytes,
                "way": way_word(way),
            }],
            "refused": Vec::<String>::new(),
        });
        return Ok(Some(
            serde_json::to_string_pretty(&document).unwrap_or_default() + "\n",
        ));
    }
    Ok(Some(format!(
        "{}\n",
        crate::i18n::t_with(
            "cmd.sftp.copied-with-way",
            &[
                ("source", &source),
                ("destination", &destination),
                ("bytes", &bytes.to_string()),
                ("how", &way_sentence(way)),
            ]
        )
    )))
}

/// The bytes of one file, from the server to the server.
///
/// The copy rides the **runner's own client** — the one the listing and the
/// other commands use — so there is **one** connection and **one**
/// authentication, and no second implementation of the protocol.
fn copy_file(
    session: &Session,
    source: &RemotePath,
    destination: &RemotePath,
) -> Result<(u64, CopyWay), Fault> {
    let client = session.runner.sftp_client();
    let runtime = session.runner.shared_runtime();
    runtime
        .block_on(copy_file_over(&client, source, destination))
        .map_err(sftp_fault)
}

/// The copy of one file, over the client's own protocol — the **one** rule
/// the window's *Duplicate* uses too (`copy_remote_file`: `copy-data` when the
/// server advertises it, the bytes through the client otherwise).
async fn copy_file_over(
    client: &SftpClient<SftpStream>,
    source: &RemotePath,
    destination: &RemotePath,
) -> Result<(u64, CopyWay), SftpError> {
    let way = emuterra_sshfs::copy_remote_file(client, source, destination).await?;
    let size = client.stat(destination).await?.size.unwrap_or(0);
    Ok((size, way))
}

/// A folder is copied as a **tree** — the same rule the window's `F5` has.
///
/// Every name is checked by the shared rule before it becomes a path
/// component, so a name a server sent cannot take the copy out of the
/// folder the person named.
fn copy_tree(
    session: &Session,
    source: &RemotePath,
    destination: &RemotePath,
) -> Result<u64, Fault> {
    let client = session.runner.sftp_client();
    let runtime = session.runner.shared_runtime();
    runtime
        .block_on(copy_tree_over(&client, source, destination))
        .map_err(Fault::Usage)
}

/// The copy of a tree, over the client's own protocol.
///
/// The recursion is **boxed**, because an `async fn` that calls itself needs
/// the indirection — the future of a call is not a finite size.
fn copy_tree_over<'a>(
    client: &'a SftpClient<SftpStream>,
    source: &'a RemotePath,
    destination: &'a RemotePath,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<u64, String>> + 'a>> {
    Box::pin(copy_tree_inner(client, source, destination))
}

/// The body of the tree's copy.
async fn copy_tree_inner(
    client: &SftpClient<SftpStream>,
    source: &RemotePath,
    destination: &RemotePath,
) -> Result<u64, String> {
    let mut total: u64 = 0;
    // The folder itself: it is made when it is not there, and a folder that
    // is there is not a fault — the copy goes into it.
    if client.stat(destination).await.is_err() {
        client
            .mkdir(destination, &Attrs::empty())
            .await
            .map_err(|error| error.to_string())?;
    }
    let entries = client
        .listdir(source)
        .await
        .map_err(|error| error.to_string())?;
    for entry in entries {
        let name = entry.name.to_string();
        // The folder itself and the one above it are **not** entries: a
        // listing may carry them (the fixture's server does) and copying
        // them would copy the tree into itself.
        if name == "." || name == ".." {
            continue;
        }
        let child_source = emuterra_core::copy::destination_path(&source.to_string(), &name)?;
        let child_destination =
            emuterra_core::copy::destination_path(&destination.to_string(), &name)?;
        let child_source = RemotePath::from_text(&child_source);
        let child_destination = RemotePath::from_text(&child_destination);
        let is_directory = entry.attrs.permissions.unwrap_or(0) & 0o170_000 == 0o040_000;
        if is_directory {
            total += copy_tree_over(client, &child_source, &child_destination).await?;
        } else {
            total += copy_file_over(client, &child_source, &child_destination)
                .await
                .map_err(|error| error.to_string())?
                .0;
        }
    }
    Ok(total)
}

/// `chmod MODE PATH`.
///
/// The mode is **octal** (`644`, `0755`) or **symbolic** (`u+x`, `go-w`,
/// `a=rwx`) — the two forms `chmod(1)` has, because a person who writes one
/// of them means it.
fn chmod(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    if args.len() != 2 {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.chmod-needs-two"),
            crate::i18n::t("cmd.sftp.chmod-usage")
        )));
    }
    let path = remote_path(session, &args[1]);
    let attributes = session
        .runner
        .stat_remote_result(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    let current = attributes.permissions.unwrap_or(0);
    let is_directory = current & 0o170_000 == 0o040_000;
    let permissions = parse_mode(&args[0], current & 0o7777, is_directory)?;
    let mut wanted = Attrs::empty();
    wanted.permissions = Some((current & 0o170_000) | (permissions & 0o7777));
    session
        .runner
        .setstat_remote(&RemotePath::from_text(&path), &wanted)
        .map_err(sftp_fault)?;
    Ok(format!(
        "{}\n",
        crate::i18n::t_with(
            "cmd.sftp.chmod-done",
            &[
                ("path", &path),
                ("mode", &mode_string(wanted.permissions.unwrap_or(0))),
            ]
        )
    ))
}

/// The permissions a `chmod MODE` gives — the rule the **window's** permission
/// editor shares.
///
/// ## Why this is public
///
/// Because the window's panel and this command must answer the same
/// question the same way, and a test that proves it has to reach **both**
/// sides. The rule itself lives in [`emuterra_core::mode`]; this is the
/// command line's own door to it.
pub fn chmod_permissions(spec: &str, current: u32, is_directory: bool) -> Result<u32, String> {
    emuterra_core::mode::parse_mode(spec, current, is_directory).map_err(|error| error.message)
}

/// The new permissions of a `chmod` — the **shared** rule.
///
/// The rule lives in [`emuterra_core::mode`], because the window's permission
/// editor must answer the same as this command. Reading the octal digits as decimal — makes
/// `chmod_accepts_octal_and_symbolic` red.
fn parse_mode(spec: &str, current: u32, is_directory: bool) -> Result<u32, Fault> {
    emuterra_core::mode::parse_mode(spec, current, is_directory)
        .map_err(|error| Fault::Usage(error.message))
}

/// `stat PATH`.
fn stat(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "stat", "PATH")?;
    let path = remote_path(session, &argument);
    let attributes = session
        .runner
        .stat_remote_result(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    let permissions = attributes.permissions.unwrap_or(0);
    if ctx.json {
        let document = serde_json::json!({
            "command": "stat",
            "path": path,
            "size": attributes.size.unwrap_or(0),
            "permissions": permissions,
            "mode": mode_string(permissions),
            "uid": attributes.uid,
            "gid": attributes.gid,
            "mtime": attributes.mtime,
            "type": kind_of(permissions),
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    let mut text = format!("  path:  {path}\n");
    text.push_str(&format!("  type:  {}\n", kind_of(permissions)));
    text.push_str(&format!("  mode:  {}\n", mode_string(permissions)));
    text.push_str(&format!("  size:  {}\n", attributes.size.unwrap_or(0)));
    text.push_str(&format!(
        "  owner: {}:{}\n",
        attributes.uid.unwrap_or(0),
        attributes.gid.unwrap_or(0)
    ));
    text.push_str(&format!("  mtime: {}\n", attributes.mtime.unwrap_or(0)));
    Ok(text)
}

/// `ln -s TARGET LINK`.
fn ln(session: &mut Session, args: &[String]) -> Result<String, Fault> {
    if args.len() != 3 || args[0] != "-s" {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.ln-symbolic"),
            crate::i18n::t("cmd.sftp.ln-usage")
        )));
    }
    let target = args[1].clone();
    let link = remote_path(session, &args[2]);
    session
        .runner
        .symlink_remote(
            &RemotePath::from_text(&target),
            &RemotePath::from_text(&link),
        )
        .map_err(sftp_fault)?;
    Ok(format!(
        "{}\n",
        crate::i18n::t_with("cmd.sftp.ln-done", &[("link", &link), ("target", &target)])
    ))
}

/// `readlink PATH`.
fn readlink(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "readlink", "PATH")?;
    let path = remote_path(session, &argument);
    let target = session
        .runner
        .readlink_remote(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    if ctx.json {
        let document = serde_json::json!({
            "command": "readlink",
            "path": path,
            "target": target.to_string(),
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    Ok(format!("{}\n", target))
}

/// `df [PATH]`.
fn df(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    let path = match args.first() {
        Some(argument) => remote_path(session, argument),
        None => session.remote_dir.clone(),
    };
    let numbers = session
        .runner
        .statvfs_remote(&RemotePath::from_text(&path))
        .map_err(sftp_fault)?;
    if ctx.json {
        let document = serde_json::json!({
            "command": "df",
            "path": path,
            "block_size": numbers.block_size,
            "blocks": numbers.blocks,
            "blocks_free": numbers.blocks_free,
            "blocks_available": numbers.blocks_available,
            "files": numbers.files,
            "files_free": numbers.files_free,
            "files_available": numbers.files_available,
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    let used = numbers.blocks.saturating_sub(numbers.blocks_free);
    let capacity = used
        .checked_mul(100)
        .map(|scaled| scaled.checked_div(numbers.blocks).unwrap_or_default())
        .unwrap_or_default();
    Ok(format!(
        "  filesystem  {block_size:>12} bytes per block, {blocks:>10} blocks, \
         {used:>10} used, {free:>10} free, {available:>10} available, {capacity}% used\n",
        block_size = numbers.block_size,
        blocks = numbers.blocks,
        used = used,
        free = numbers.blocks_free,
        available = numbers.blocks_available,
        capacity = capacity
    ))
}

/// `get REMOTE [LOCAL]` — through the transfer runner.
fn get(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    if args.is_empty() {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.get-needs-file"),
            crate::i18n::t("cmd.sftp.get-usage")
        )));
    }
    let remote = remote_path(session, &args[0]);
    let remote_bytes = RemotePath::from_text(&remote);
    let attributes = session
        .runner
        .stat_remote_result(&remote_bytes)
        .map_err(sftp_fault)?;
    let name = cmd_transfer::remote_name(&remote);
    // The **destination**: the folder the thing lands in.
    let destination = match args.get(1) {
        Some(argument) => local_path(session, argument),
        None => session.local_dir.clone(),
    };
    // A **file** lands at the destination itself when one was named, and
    // under its own name in the local folder when none was.
    let local = match args.get(1) {
        Some(argument) => cmd_transfer::file_destination(&destination, argument, &name),
        None => destination.join(&name),
    };
    // A **folder** is copied as a **tree** and it lands **under its own
    // name inside** the destination — **one rule for both doors**
    // (`emt get` and this one): the way `scp -r` puts a folder into a
    // destination.
    if attributes.permissions.unwrap_or(0) & 0o170_000 == 0o040_000 {
        let tree = emuterra_core::transfer::TransferTree {
            remote: remote_bytes,
            local: cmd_transfer::tree_root(&destination, &remote),
            conflict: emuterra_core::transfer::conflict_rule(&session.files.settings),
        };
        let report = transfer_tree(session, Direction::Download, vec![tree])?;
        return Ok(summary(ctx, "get", &session.alias, &report));
    }
    let file = emuterra_core::transfer::TransferFile {
        local,
        remote: remote_bytes,
        size: attributes.size.unwrap_or(0),
        mtime: u64::from(attributes.mtime.unwrap_or(0)),
    };
    let report = transfer(session, Direction::Download, vec![file])?;
    Ok(summary(ctx, "get", &session.alias, &report))
}

/// Whether a remote path is a **folder** that is there already.
///
/// The **merge** rule asks it: a folder that is copied into a folder
/// lands under its own name, and a folder whose name is the destination's
/// own name is merged into it.
fn remote_is_folder(session: &mut Session, path: &str) -> bool {
    session
        .runner
        .stat_remote_result(&RemotePath::from_text(path))
        .is_ok_and(|attrs| attrs.permissions.unwrap_or(0) & 0o170_000 == 0o040_000)
}

/// `put LOCAL [REMOTE]` — through the transfer runner.
fn put(ctx: &Ctx, session: &mut Session, args: &[String]) -> Result<String, Fault> {
    if args.is_empty() {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.put-needs-file"),
            crate::i18n::t("cmd.sftp.put-usage")
        )));
    }
    let local = local_path(session, &args[0]);
    let metadata = std::fs::metadata(&local).map_err(|error| {
        Fault::NotFound(crate::i18n::t_with(
            "cmd.sftp.local-unreadable",
            &[
                ("path", &local.display().to_string()),
                ("error", &error.to_string()),
            ],
        ))
    })?;
    let name = local
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| local.to_string_lossy().into_owned());
    let remote = match args.get(1) {
        Some(argument) => remote_path(session, argument),
        None => format!("{}/{}", session.remote_dir.trim_end_matches('/'), name),
    };
    // A **folder** is copied as a **tree**.
    if metadata.is_dir() {
        // The **merge** rule: a folder copied into a folder that is
        // there already lands under its own name — unless the destination's
        // own name is the folder's name, and then the two sets of contents
        // are merged into the one folder.
        let root = if remote_is_folder(session, &remote) {
            emuterra_core::copy::tree_destination(&remote, &name).unwrap_or_else(|_| remote.clone())
        } else {
            remote.clone()
        };
        let tree = emuterra_core::transfer::TransferTree {
            local,
            remote: RemotePath::from_text(&root),
            conflict: emuterra_core::transfer::conflict_rule(&session.files.settings),
        };
        let report = transfer_tree(session, Direction::Upload, vec![tree])?;
        return Ok(summary(ctx, "put", &session.alias, &report));
    }
    // A **file** into a folder that is there already keeps its own name: the
    // folder is the destination, not the file's own new name. The rule is the
    // one `emt put` follows, and the one the SCP side follows.
    let remote = if remote_is_folder(session, &remote) {
        cmd_transfer::remote_join(&remote, &name)
    } else {
        remote
    };
    let file = emuterra_core::transfer::TransferFile {
        local: local.clone(),
        remote: RemotePath::from_text(&remote),
        size: metadata.len(),
        mtime: emuterra_core::transfer::mtime_of(&local),
    };
    let report = transfer(session, Direction::Upload, vec![file])?;
    Ok(summary(ctx, "put", &session.alias, &report))
}

/// Moves the files, through the transfer runner.
fn transfer(
    session: &mut Session,
    direction: Direction,
    files: Vec<emuterra_core::transfer::TransferFile>,
) -> Result<emuterra_core::transfer::TransferReport, Fault> {
    transfer_with(session, direction, files, Vec::new())
}

/// Moves the **trees**, through the transfer runner.
///
/// A tree is a list of ordinary files, so the **same** request and the
/// **same** engine run move it.
fn transfer_tree(
    session: &mut Session,
    direction: Direction,
    trees: Vec<emuterra_core::transfer::TransferTree>,
) -> Result<emuterra_core::transfer::TransferReport, Fault> {
    transfer_with(session, direction, Vec::new(), trees)
}

/// Moves the files and the trees, through the transfer runner.
fn transfer_with(
    session: &mut Session,
    direction: Direction,
    files: Vec<emuterra_core::transfer::TransferFile>,
    trees: Vec<emuterra_core::transfer::TransferTree>,
) -> Result<emuterra_core::transfer::TransferReport, Fault> {
    let sink = progress_sink();
    let request = emuterra_core::transfer::TransferRequest {
        session: session.alias.clone(),
        target: cmd_transfer::store_key(&session.alias, None, &session.files),
        direction,
        files,
        trees,
        verify: emuterra_transfer::verify::Verifier::from_settings(&session.files.settings).level(),
    };
    cmd_transfer::run_transfer(&mut session.runner, &request, &sink).map_err(transfer_fault)
}

/// The result of a transfer, as the person reads it.
fn summary(
    ctx: &Ctx,
    command: &str,
    alias: &str,
    report: &emuterra_core::transfer::TransferReport,
) -> String {
    if ctx.json {
        let files: Vec<serde_json::Value> = report
            .files
            .iter()
            .map(|file| {
                serde_json::json!({
                    "name": file.name,
                    "state": match file.outcome {
                        emuterra_core::transfer::Outcome::Done => "done",
                        emuterra_core::transfer::Outcome::Cancelled => "cancelled",
                        emuterra_core::transfer::Outcome::Failed(_) => "failed",
                    },
                    "done": file.done,
                    "total": file.total,
                })
            })
            .collect();
        let document = serde_json::json!({
            "command": command,
            "alias": alias,
            "files": files,
            "notes": report.notes,
            "refused_folders": cmd_transfer::refused_folders(report),
        });
        return serde_json::to_string_pretty(&document).unwrap_or_default() + "\n";
    }
    let mut text = String::new();
    if !report.all_done() {
        TRANSFER_FAILED.with(|flag| flag.set(true));
    }
    if report.all_done() {
        text.push_str(&format!(
            "{}\n",
            crate::i18n::t_with("cmd.sftp.all-done", &[("command", command)])
        ));
    } else {
        text.push_str(&format!(
            "{}\n",
            crate::i18n::t_with(
                "cmd.sftp.some-failed",
                &[
                    ("command", command),
                    (
                        "done",
                        &(report.files.len() - report.failures().len()).to_string()
                    ),
                    ("total", &report.files.len().to_string()),
                ]
            )
        ));
    }
    for file in report.failures() {
        match &file.outcome {
            emuterra_core::transfer::Outcome::Failed(reason) => text.push_str(&format!(
                "  {}\n",
                crate::i18n::t_with(
                    "cmd.sftp.file-failed",
                    &[("name", &file.name), ("reason", reason)]
                )
            )),
            emuterra_core::transfer::Outcome::Cancelled => text.push_str(&format!(
                "  {}\n",
                crate::i18n::t_with("cmd.sftp.file-cancelled", &[("name", &file.name)])
            )),
            emuterra_core::transfer::Outcome::Done => {}
        }
    }
    for sentence in cmd_transfer::refused_folders(report) {
        text.push_str(&format!("  {sentence}\n"));
    }
    text
}

/// The progress of a transfer, in one line.
///
/// The **tracker** is what makes the line honest: it holds the samples of the
/// bytes that arrived, and the line says the rate and the time left only once
/// those samples are old enough to measure.
fn describe(event: &TransferProgress, tracker: &mut progress::RateTracker) -> String {
    match event {
        TransferProgress::File { name, done, total } => {
            tracker.line(name, *done, *total, Instant::now())
        }
        TransferProgress::Done { name, ok } => {
            if *ok {
                format!("✓ {name}")
            } else {
                format!(
                    "✗ {}",
                    i18n::t_with("command.progress.failed", &[("name", name)])
                )
            }
        }
        TransferProgress::Note(note) => note.trim_end().to_string(),
    }
}

/// The server's refusal, as this command's fault.
fn sftp_fault(error: SftpError) -> Fault {
    match &error {
        SftpError::Status {
            code: StatusCode::NoSuchFile,
            ..
        } => Fault::NotFound(error.to_string()),
        // A server that answered with **text** instead of SFTP has a sentence
        // of its own: the catalogue's row, in the reader's language.
        _ => Fault::Remote(crate::i18n::fault_sentence(
            emuterra_core::sftp::fault_of_ref(&error).row(),
            &error.to_string(),
        )),
    }
}

#[cfg(test)]
mod fault_line_tests {
    use super::fault_line;

    #[test]
    fn a_fault_line_carries_one_cross() {
        assert_eq!(
            fault_line("✗ the transfer could not run\n"),
            "✗ the transfer could not run\n"
        );
        assert_eq!(fault_line("plain"), "✗ plain\n");
    }
}
