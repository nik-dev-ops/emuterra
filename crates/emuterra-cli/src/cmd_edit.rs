//! `emt edit HOST:PATH` — the edit of a remote file.
//!
//! ## What it does
//!
//! The file on the server is fetched into a **private copy** on this machine.
//!
//! ## The rules it keeps
//!
//! * **The private copy is removed** when the edit ends, unless it holds a
//!   change that did not reach the server: then it is kept and named.
//! * **A remote change is never overwritten silently**: when the server's
//!   file changed since the download, the command asks — *overwrite*, *save
//!   as …* or *discard*.
//! * **The editor is a program**: `sftp.editor` names it and `--editor` names
//!   it for one run. An **empty** setting means the operating system's own
//!   opener — and the command line cannot wait for *that*, so it says so and
//!   waits for the person to say that the edit is done.
//!
//! ## The two streams
//!
//! **Stdout is data** and **stderr is messages**. What the command did is
//! data; the questions it asks and the reasons it failed are messages.
//!
//! ## The `trust` feature
//!
//! The command opens a connection, so it is behind the `trust` feature — like
//! `put`, `get`, `sftp` and `sync`. The **default** build does not have it at
//! all.

use std::io::BufRead;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_core::edit::{
    ConflictChoice, EditFault, EditOpener, EditProcess, EditRemote, EditSession, EditSettings,
    RunnerRemote, SaveOutcome,
};

use crate::cmd_transfer::{self, Files, Progress};
use crate::i18n;
use crate::progress;
use crate::{Ctx, Output, EXIT_CONFIG, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// The **sentence** a fault is drawn as — the catalogue's.
///
/// The core's fault says **what** happened and carries the data; the row it
/// names (`EditFault::sentence`) is the one the window says too, so the window and
/// the command line cannot disagree about the fact.
fn fault_sentence(fault: &EditFault) -> String {
    match fault.sentence() {
        Some((key, arguments)) => {
            let arguments: Vec<(&str, &str)> = arguments
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            i18n::t_with(key, &arguments)
        }
        // The front end's own sentence — already the catalogue's.
        None => fault.to_string(),
    }
}

/// The exit code of a **failed** edit — the transfer's own code.
const EXIT_TRANSFER_FAILED: u8 = cmd_transfer::EXIT_TRANSFER_FAILED;

/// The arguments of `emt edit`.
#[derive(Debug, Clone)]
pub struct EditArgs {
    /// The file — `HOST:PATH`
    pub target: String,
    /// The editor's program — `None` means the settings' own.
    pub editor: Option<String>,
    /// Read the password of the host from standard input
    pub stdin: bool,
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, args: &EditArgs) -> u8 {
    let store = crate::store::selected(
        ctx,
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(args.stdin)),
    )
    .store;
    output(ctx, args, store).print()
}

/// The command's output, with the **store** given.
///
/// The store is a seam because the product's store is the OS keyring, and a
/// test that wrote a secret into it would be a test that changes the world.
pub fn output(ctx: &Ctx, args: &EditArgs, store: Arc<dyn emuterra_secrets::SecretStore>) -> Output {
    match execute(ctx, args, store) {
        Ok(output) => output,
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output::fault(format!("✗ {message}\n"), code)
        }
    }
}

/// Why the command did not do what it was asked.
#[derive(Debug)]
enum Fault {
    /// The arguments do not make sense.
    Usage(String),
    /// The file, or the host, is not there.
    NotFound(String),
    /// The connection could not be opened.
    Connect(String),
    /// The **credentials** were refused.
    Auth(String),
    /// The configuration is broken.
    Config(String),
    /// The edit did not make it.
    Edit(String),
    /// Anything else.
    General(String),
}

impl Fault {
    /// The exit code and the message.
    fn into_parts(self) -> (u8, String) {
        match self {
            Fault::Usage(message) => (EXIT_USAGE, message),
            Fault::NotFound(message) => (EXIT_NOT_FOUND, message),
            Fault::Connect(message) => (crate::EXIT_CONNECT, message),
            Fault::Auth(message) => (crate::cmd_transfer::EXIT_AUTH, message),
            Fault::Config(message) => (EXIT_CONFIG, message),
            Fault::Edit(message) => (EXIT_TRANSFER_FAILED, message),
            Fault::General(message) => (EXIT_GENERAL, message),
        }
    }
}

/// The work.
fn execute(
    ctx: &Ctx,
    args: &EditArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
) -> Result<Output, Fault> {
    let files: Files = cmd_transfer::files(ctx).map_err(transfer_fault)?;
    let Some(host_path) = cmd_transfer::split_host_path(&args.target) else {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            i18n::t_with("command.edit.not-a-host-file", &[("path", &args.target)]),
            i18n::t("command.edit.usage-hint")
        )));
    };
    if host_path.path.is_empty() {
        return Err(Fault::Usage(format!(
            "✗ {}\n  {}\n",
            i18n::t("command.edit.empty-path"),
            i18n::t("command.edit.usage-hint")
        )));
    }

    let sink = progress_sink();
    let runner = cmd_transfer::open_runner(
        &host_path.host,
        host_path.port,
        &files,
        &files.settings,
        store,
        &sink,
    )
    .map_err(transfer_fault)?;
    let target = cmd_transfer::store_key(&host_path.host, host_path.port, &files);
    let mut remote = RunnerRemote::new(runner, &host_path.host, &target);

    let edit_settings = EditSettings::from_settings(&files.settings);
    let program = args
        .editor
        .clone()
        .unwrap_or_else(|| edit_settings.editor.clone());
    let poll = Duration::from_millis(edit_settings.poll_ms);

    // The **private copy** — under the cache directory, and removed when the
    // edit ends.
    let root = emuterra_session::Paths::resolve().cache.join("edit");
    std::fs::create_dir_all(&root).map_err(|error| {
        Fault::Config(format!(
            "✗ {}\n",
            i18n::t_with(
                "edit.cache-directory-failed",
                &[
                    ("path", &root.display().to_string()),
                    ("error", &error.to_string()),
                ]
            )
        ))
    })?;

    let session = EditSession::begin(&mut remote, &host_path.path, &root)
        .map_err(|error| Fault::Edit(format!("✗ {error}\n")))?;

    let mut opener = ProcessOpener::new();
    let mut process = opener
        .open(&program, session.path())
        .map_err(|error| Fault::Edit(format!("✗ {error}\n")))?;

    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut uploaded = 0u64;

    run_edit(
        session,
        &mut remote,
        process.as_mut(),
        poll,
        &mut ask_conflict,
        &mut |line| eprintln!("{line}"),
        &mut stdout,
        &mut stderr,
        &mut uploaded,
    )?;

    if uploaded == 0 {
        stdout.push_str(&format!("{}\n", i18n::t("command.edit.not-changed")));
    } else {
        stdout.push_str(&format!(
            "✓ {}\n",
            crate::i18n::t_counted(
                [
                    "command.edit.uploaded.one",
                    "command.edit.uploaded.few",
                    "command.edit.uploaded.many",
                ],
                uploaded as usize,
                &[("count", &uploaded.to_string())],
            )
        ));
    }
    Ok(Output {
        stdout,
        stderr,
        code: EXIT_OK,
    })
}

/// The edit, from the open editor to the removal of the private copy.
#[allow(clippy::too_many_arguments, reason = "the seams a test replaces")]
fn run_edit(
    mut session: EditSession,
    remote: &mut dyn EditRemote,
    process: &mut dyn EditProcess,
    poll: Duration,
    ask: &mut dyn FnMut(&mut String) -> Result<ConflictChoice, Fault>,
    report: &mut dyn FnMut(&str),
    stdout: &mut String,
    stderr: &mut String,
    uploaded: &mut u64,
) -> Result<(), Fault> {
    let copy = session.path().display().to_string();
    // The failures of a save that have been told, so each is told once.
    let mut told = String::new();
    // The **loop**: the copy is looked at every `sftp.edit_poll_ms`, and a
    // save is uploaded at once.
    let work = (|| -> Result<(), Fault> {
        loop {
            if process.finished() {
                break;
            }
            std::thread::sleep(poll);
            let outcome = match session.save(remote) {
                Ok(outcome) => outcome,
                Err(error) => {
                    // The editor is still open: the save is tried again.
                    let line = i18n::t_with(
                        "edit.save-failed",
                        &[("reason", &fault_sentence(&error)), ("path", &copy)],
                    );
                    if line != told {
                        report(&line);
                        told = line;
                    }
                    continue;
                }
            };
            told.clear();
            match outcome {
                SaveOutcome::Uploaded => {
                    *uploaded += 1;
                    stderr.push_str(&format!("  · {}\n", i18n::t("command.edit.save-uploaded")));
                }
                SaveOutcome::Nothing => {}
                SaveOutcome::Conflict { .. } => {
                    let choice = ask(stderr)?;
                    answer(&mut session, remote, choice, stdout, stderr, uploaded)?;
                }
                SaveOutcome::SavedAs { path } => {
                    stdout.push_str(&format!(
                        "{}\n",
                        i18n::t_with("command.edit.saved-as", &[("path", &path)])
                    ));
                }
                SaveOutcome::Discarded => {}
            }
        }

        // The **last** save — the one the editor made as it ended.
        let outcome = session
            .save(remote)
            .map_err(|error| Fault::Edit(format!("✗ {}\n", fault_sentence(&error))))?;
        match outcome {
            SaveOutcome::Uploaded => {
                *uploaded += 1;
                stderr.push_str(&format!("  · {}\n", i18n::t("command.edit.save-uploaded")));
            }
            SaveOutcome::Conflict { .. } => {
                let choice = ask(stderr)?;
                answer(&mut session, remote, choice, stdout, stderr, uploaded)?;
            }
            SaveOutcome::SavedAs { path } => {
                stdout.push_str(&format!(
                    "{}\n",
                    i18n::t_with("command.edit.saved-as", &[("path", &path)])
                ));
            }
            SaveOutcome::Nothing | SaveOutcome::Discarded => {}
        }
        Ok(())
    })();

    // The private copy goes away with the edit, unless it holds a change the
    // server does not have: then it is the only one, and it stays.
    if !matches!(session.has_save(), Ok(false)) {
        let reason = match work {
            Err(fault) => fault.into_parts().1,
            Ok(()) => String::new(),
        };
        return Err(Fault::Edit(format!(
            "{reason}✗ {}\n",
            i18n::t_with("edit.copy-kept", &[("path", &copy)])
        )));
    }
    let cleaned = session.finish();
    work?;
    cleaned.map_err(|error| Fault::Edit(format!("✗ {}\n", fault_sentence(&error))))
}

/// The **answer** to the conflict — and what it did.
fn answer(
    session: &mut EditSession,
    remote: &mut dyn EditRemote,
    choice: ConflictChoice,
    stdout: &mut String,
    stderr: &mut String,
    uploaded: &mut u64,
) -> Result<(), Fault> {
    let outcome = session
        .resolve(remote, &choice)
        .map_err(|error| Fault::Edit(format!("✗ {}\n", fault_sentence(&error))))?;
    match outcome {
        SaveOutcome::Uploaded => {
            *uploaded += 1;
            stderr.push_str(&format!("  · {}\n", i18n::t("command.edit.save-uploaded")));
        }
        SaveOutcome::SavedAs { path } => {
            *uploaded += 1;
            stdout.push_str(&format!(
                "{}\n",
                i18n::t_with("command.edit.saved-as", &[("path", &path)])
            ));
        }
        SaveOutcome::Discarded => {
            stderr.push_str(&format!("  · {}\n", i18n::t("command.edit.save-discarded")));
        }
        other => {
            stderr.push_str(&format!(
                "  · {}\n",
                i18n::t_with(
                    "command.edit.save-not-uploaded",
                    &[("outcome", &format!("{other:?}"))]
                )
            ));
        }
    }
    Ok(())
}

/// The **conflict** question — asked on the terminal.
///
/// *overwrite*, *save as …* and *discard*.
fn ask_conflict(stderr: &mut String) -> Result<ConflictChoice, Fault> {
    read_conflict(&mut std::io::stdin().lock(), stderr)
}

/// The answer to the conflict question, read from `input`.
fn read_conflict(input: &mut dyn BufRead, stderr: &mut String) -> Result<ConflictChoice, Fault> {
    stderr.push_str(&format!(
        "{}\n  {}? ",
        i18n::t("command.edit.conflict-question"),
        i18n::t("command.edit.conflict-choices")
    ));
    let mut line = String::new();
    let read = input.read_line(&mut line).map_err(|error| {
        Fault::General(format!(
            "✗ {}\n",
            i18n::t_with(
                "command.edit.answer-not-read",
                &[("error", &error.to_string())]
            )
        ))
    })?;
    // Nothing is written and nothing is thrown away without an answer: the
    // fault ends the command, which keeps the copy.
    let unanswered = || Fault::Edit(format!("✗ {}\n", i18n::t("command.edit.no-answer")));
    if read == 0 {
        return Err(unanswered());
    }
    match line.trim().to_ascii_lowercase().as_str() {
        "overwrite" | "o" => Ok(ConflictChoice::Overwrite),
        "save as" | "save-as" | "s" => {
            stderr.push_str(&format!("{} ", i18n::t("command.edit.new-name")));
            let mut name = String::new();
            let read = input.read_line(&mut name).map_err(|error| {
                Fault::General(format!(
                    "✗ {}\n",
                    i18n::t_with(
                        "command.edit.answer-not-read",
                        &[("error", &error.to_string())]
                    )
                ))
            })?;
            if read == 0 || name.trim().is_empty() {
                return Err(unanswered());
            }
            Ok(ConflictChoice::SaveAs(name.trim().to_string()))
        }
        "discard" | "d" => Ok(ConflictChoice::Discard),
        _ => Err(unanswered()),
    }
}

/// The **editor** — a program of this machine.
///
/// ## The empty program
///
/// The empty program is the operating system's own opener, and it is the
/// platform's own program that opens a file: `xdg-open`, `open` and
/// `ShellExecuteW` all take a **path**.
struct ProcessOpener;

impl ProcessOpener {
    fn new() -> ProcessOpener {
        ProcessOpener
    }
}

impl EditOpener for ProcessOpener {
    fn open(&mut self, program: &str, file: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
        let mut command = if program.is_empty() {
            // A type the system would run is never handed to its opener.
            emuterra_core::edit::refuse_launcher_for_system_opener(file)?;
            // Not `cmd /c start`: a command line is parsed by a **shell**, and the copy's
            // name began as a name a server chose (the window's own opener,
            // `ShellExecuteW`, is documented in `urls.rs` for the same reason).
            // `explorer` takes the path as one argument and opens it with whatever
            // handles it; it parses nothing.
            let mut command = std::process::Command::new(system_opener_program());
            command.arg(file);
            command
        } else {
            let mut command = std::process::Command::new(program);
            command.arg(file);
            command
        };
        let child = command.spawn().map_err(|error| EditFault::Editor {
            program: program.to_string(),
            error: error.to_string(),
        })?;
        Ok(Box::new(Process { child: Some(child) }))
    }
}

/// The program that opens a file on this machine.
#[cfg(target_os = "windows")]
fn system_opener_program() -> &'static str {
    "explorer"
}

/// The program that opens a file on this machine.
#[cfg(target_os = "macos")]
fn system_opener_program() -> &'static str {
    "open"
}

/// The program that opens a file on this machine.
#[cfg(all(unix, not(target_os = "macos")))]
fn system_opener_program() -> &'static str {
    "xdg-open"
}

/// The **process** of the editor.
struct Process {
    /// The child — `None` once it has been waited for.
    child: Option<std::process::Child>,
}

impl EditProcess for Process {
    fn finished(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        match child.try_wait() {
            Ok(Some(_)) => {
                self.child = None;
                true
            }
            Ok(None) => false,
            Err(_) => {
                self.child = None;
                true
            }
        }
    }
}

/// The runner's fault, as this command's fault.
fn transfer_fault(fault: cmd_transfer::Fault) -> Fault {
    let (code, message) = fault.into_parts();
    match code {
        EXIT_USAGE => Fault::Usage(message),
        EXIT_NOT_FOUND => Fault::NotFound(message),
        crate::EXIT_CONNECT => Fault::Connect(message),
        crate::cmd_transfer::EXIT_AUTH => Fault::Auth(message),
        EXIT_CONFIG => Fault::Config(message),
        EXIT_TRANSFER_FAILED => Fault::Edit(message),
        _ => Fault::General(message),
    }
}

/// The progress, printed on stderr as it happens.
fn progress_sink() -> Progress {
    // The tracker is the command line's own: it counts the **moments** the
    // bytes arrived at, and the rate is what the bytes and the moments give.
    let mut tracker = progress::RateTracker::new();
    Arc::new(Mutex::new(move |event: cmd_transfer::TransferProgress| {
        let line = format!("  {}\n", describe(&event, &mut tracker));
        eprint!("{line}");
    }))
}

/// The progress, in one line.
///
/// The **tracker** is what makes the line honest: it holds the samples of the
/// bytes that arrived, and the line says the rate and the time left only once
/// those samples are old enough to measure.
fn describe(event: &cmd_transfer::TransferProgress, tracker: &mut progress::RateTracker) -> String {
    match event {
        cmd_transfer::TransferProgress::File { name, done, total } => {
            tracker.line(name, *done, *total, Instant::now())
        }
        cmd_transfer::TransferProgress::Done { name, ok } => {
            if *ok {
                format!("✓ {name}")
            } else {
                format!(
                    "✗ {}",
                    i18n::t_with("command.progress.failed", &[("name", name)])
                )
            }
        }
        cmd_transfer::TransferProgress::Note(note) => note.trim_end().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_core::edit::FileStamp;
    use std::path::PathBuf;

    /// A remote that holds one file and refuses the first `refused` uploads.
    struct Remote {
        file: PathBuf,
        refused: u32,
    }

    impl EditRemote for Remote {
        fn stat(&mut self, _: &str) -> Result<FileStamp, EditFault> {
            FileStamp::of(&self.file)
        }
        fn download(&mut self, _: &str, local: &Path) -> Result<(), EditFault> {
            std::fs::copy(&self.file, local).expect("copy");
            Ok(())
        }
        fn upload(&mut self, local: &Path, _: &str) -> Result<(), EditFault> {
            if self.refused > 0 {
                self.refused -= 1;
                return Err(EditFault::Remote {
                    detail: "network down".to_string(),
                });
            }
            std::fs::copy(local, &self.file).expect("copy");
            Ok(())
        }
    }

    /// An editor that saves on its first look and ends after `looks` of them.
    struct Editor {
        copy: PathBuf,
        looks: u32,
    }

    impl EditProcess for Editor {
        fn finished(&mut self) -> bool {
            if self.looks == 0 {
                return true;
            }
            self.looks -= 1;
            std::fs::write(&self.copy, b"first\nchanged\n").expect("save");
            false
        }
    }

    /// Runs one edit; `(result, the copy, the file on the server, the reports)`.
    fn edit(refused: u32, looks: u32) -> (Result<(), Fault>, bool, PathBuf, String, Vec<String>) {
        let temp = tempfile::tempdir().expect("temp");
        let file = temp.path().join("a.txt");
        std::fs::write(&file, b"first\n").expect("file");
        let mut remote = Remote { file, refused };
        let session =
            EditSession::begin(&mut remote, "/a.txt", &temp.path().join("cache")).expect("begin");
        let copy = session.path().to_path_buf();
        std::fs::write(&copy, b"first\nchanged\n").expect("save");
        let mut editor = Editor {
            copy: copy.clone(),
            looks,
        };
        let mut reports = Vec::new();
        let (mut stdout, mut stderr, mut uploaded) = (String::new(), String::new(), 0);
        let result = run_edit(
            session,
            &mut remote,
            &mut editor,
            Duration::ZERO,
            &mut |_| Ok(ConflictChoice::Discard),
            &mut |line| reports.push(line.to_string()),
            &mut stdout,
            &mut stderr,
            &mut uploaded,
        );
        let server = std::fs::read_to_string(&remote.file).expect("read");
        (result, copy.exists(), copy, server, reports)
    }

    #[test]
    fn a_failed_last_save_keeps_the_copy_and_names_it() {
        let (result, kept, copy, _, _) = edit(u32::MAX, 0);
        assert!(kept, "the unsaved copy is gone");
        let (code, message) = result.expect_err("a fault").into_parts();
        assert_eq!(code, EXIT_TRANSFER_FAILED);
        assert!(
            message.contains(&copy.display().to_string()),
            "the message does not name the copy: {message}"
        );
    }

    #[test]
    fn a_failed_save_with_the_editor_open_is_reported_and_tried_again() {
        let (result, kept, copy, server, reports) = edit(1, 3);
        assert!(result.is_ok(), "{:?}", result.map_err(Fault::into_parts));
        assert_eq!(server, "first\nchanged\n");
        assert!(!kept, "a saved copy is removed");
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(
            reports[0].contains(&copy.display().to_string()),
            "{reports:?}"
        );
    }

    /// Only the word *discard* throws the person's change away: no answer at
    /// all, or one that is none of the choices, is a fault, and a fault keeps
    /// the copy.
    #[test]
    fn an_unanswered_conflict_does_not_discard() {
        for input in ["", "\n", "owerwrite\n", "save as\n"] {
            let answer = read_conflict(&mut input.as_bytes(), &mut String::new());
            assert!(answer.is_err(), "{input:?} was taken as an answer");
        }
        let answer = read_conflict(&mut "discard\n".as_bytes(), &mut String::new());
        assert!(matches!(answer, Ok(ConflictChoice::Discard)));
    }
}
