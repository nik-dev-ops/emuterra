//! `emt sync` and `emt diff` — the folder comparison and the sync.
//!
//! ## What the two commands are
//!
//! * `emt sync SRC DST [--delete] [--dry-run] [--checksum] [--json]` —
//!   one **way** copy of a folder: the source is the truth and the
//!   destination is made to match it.
//! * `emt diff A B [--checksum] [--json]` — the **comparison** alone:
//!   what differs between two folders, and nothing is written.
//! * `emt diff --text A B` — the **text** diff of two files, in the
//!   unified form `diff -u` prints, and the exit code `diff` gives: **1**
//!   when they differ.
//!
//! ## The rules the two commands keep
//!
//! * **A sync never deletes without being told.** The removals are in the
//!   plan only with `--delete`, and there is **no setting** that turns them
//!   on. Without the flag the files that are only on the destination are
//!   **left alone**.
//! * **A dry run writes nothing** — not a file, not a directory, not the
//!   destination folder itself. It prints the plan and stops.
//! * **The comparison is one comparison.** The window's folder diff and this
//!   command use the same function (`emuterra_transfer::compare`), so the
//!   plan a person approves in the window and the plan a script runs are the
//!   same plan.
//! * **Two remote sides are not built.** One side is `HOST:PATH` and the
//!   other is a folder of this machine; the command refuses the pair with a
//!   sentence that says so.
//!
//! ## The two streams and the exit codes
//!
//! **Stdout is data** and **stderr is messages**. The plan of a dry run and
//! the list of the differences are data; the progress of the copies and the
//! reasons a copy failed are messages.
//!
//! | Code | Meaning |
//! |---|---|
//! | 0 | the folders are the same, or the sync did what it was asked |
//! | 1 | **the two folders differ** — the answer of `diff`, like `diff(1)` |
//! | 2 | a usage fault — the arguments do not make sense |
//! | 3 | the server refused the credentials |
//! | 4 | the connection could not be opened |
//! | 5 | there is no such file or folder, and no such host |
//! | 6 | **the sync failed** — a copy did not make it |
//! | 8 | the configuration is broken |
//!
//! ## The `trust` feature
//!
//! A sync may open a connection, so the commands are behind the `trust`
//! feature — like `put`, `get`, `sftp` and `transfer`. The **default** build
//! does not have them at all: its help does not advertise them, and the
//! parser calls them unknown.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use emuterra_core::sync::{Folder, Sync, SyncError, SyncOptions, SyncReport};
use emuterra_sshfs::RemotePath;
use emuterra_transfer::compare::{Difference, SyncPlan};
use emuterra_transfer::textdiff::{self, DiffOutcome, DiffSettings};
use emuterra_transfer::verify::Verifier;

use crate::cmd_transfer::{self, Progress};
use crate::i18n;
use crate::progress;
use crate::{Ctx, Output, EXIT_CONFIG, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// The exit code of a sync whose copies did not make it.
const EXIT_TRANSFER_FAILED: u8 = cmd_transfer::EXIT_TRANSFER_FAILED;

/// The arguments of `emt sync`.
#[derive(Debug, Clone)]
pub struct SyncArgs {
    /// The source folder — the truth
    pub source: String,
    /// The destination folder — what is made to match
    pub destination: String,
    /// Remove what is only on the destination
    pub delete: bool,
    /// Print the plan and write nothing
    pub dry_run: bool,
    /// Compare the content, and not only the size and the time
    pub checksum: bool,
    /// Read the password of the host from standard input
    pub stdin: bool,
}

/// The arguments of `emt diff`.
#[derive(Debug, Clone)]
pub struct DiffArgs {
    /// The left-hand side.
    pub left: String,
    /// The right-hand side.
    pub right: String,
    /// Compare the content, and not only the size and the time
    pub checksum: bool,
    /// Compare two **files** as text, and not two folders.
    pub text: bool,
    /// Read the password of the host from standard input
    pub stdin: bool,
}

/// One side of a command: a path on this machine or on a server.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Endpoint {
    /// A path of this machine.
    Local(PathBuf),
    /// A path of a server — the alias and the path.
    Remote {
        /// The alias from the ssh config.
        alias: String,
        /// The port, when the argument named one.
        port: Option<u16>,
        /// The path on the server.
        path: String,
    },
}

impl Endpoint {
    /// The alias, when the side is a server.
    fn alias(&self) -> Option<&str> {
        match self {
            Endpoint::Local(_) => None,
            Endpoint::Remote { alias, .. } => Some(alias),
        }
    }

    /// The port of the side, when the argument named one.
    fn port(&self) -> Option<u16> {
        match self {
            Endpoint::Local(_) => None,
            Endpoint::Remote { port, .. } => *port,
        }
    }

    /// Whether the side is a server.
    fn is_remote(&self) -> bool {
        self.alias().is_some()
    }

    /// The side as the core's folder.
    fn folder(&self) -> Folder {
        match self {
            Endpoint::Local(path) => Folder::Local(path.clone()),
            Endpoint::Remote { path, .. } => Folder::Remote(RemotePath::from_text(path)),
        }
    }

    /// The side as a person reads it.
    fn display(&self) -> String {
        match self {
            Endpoint::Local(path) => path.to_string_lossy().into_owned(),
            Endpoint::Remote { alias, port, path } => match port {
                Some(port) => format!("{alias}:{port}:{path}"),
                None => format!("{alias}:{path}"),
            },
        }
    }
}

/// Why a command did not do what it was asked.
#[derive(Debug)]
enum Fault {
    /// The arguments do not make sense.
    Usage(String),
    /// The path is not there.
    NotFound(String),
    /// The connection could not be opened.
    Connect(String),
    /// The **credentials** were refused.
    Auth(String),
    /// The configuration is broken.
    Config(String),
    /// The copy did not make it.
    Transfer(String),
    /// The server refused, or the local side failed.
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
            Fault::Transfer(message) => (EXIT_TRANSFER_FAILED, message),
            Fault::General(message) => (EXIT_GENERAL, message),
        }
    }
}

/// `emt sync` — runs the command and prints what it produced.
pub fn run_sync(ctx: &Ctx, args: &SyncArgs) -> u8 {
    let store = crate::store::selected(
        ctx,
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(args.stdin)),
    )
    .store;
    sync_output(ctx, args, store, printing_sink()).print()
}

/// The progress of a sync, printed on stderr as it happens.
fn printing_sink() -> Progress {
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

/// `emt sync` — the output, with the store and the progress given.
///
/// The store is a seam because the product's store is the OS keyring, and a
/// test that wrote a secret into it would be a test that changes the world.
pub fn sync_output(
    ctx: &Ctx,
    args: &SyncArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Output {
    match execute(ctx, args, store, sink) {
        Ok(output) => output,
        Err(fault) => {
            let (code, message) = fault.into_parts();
            // **One** marker per line, one newline: the faults of this command
            // are written with the marker in them (`✗ ✗ the source is not
            // there`), so `fault_line` is the one place
            // that decides.
            let message = crate::cmd_sftp::fault_line(&message);
            Output::fault(message, code)
        }
    }
}

/// `emt sync` — the work.
fn execute(
    ctx: &Ctx,
    args: &SyncArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
    sink: Progress,
) -> Result<Output, Fault> {
    let files = cmd_transfer::files(ctx).map_err(transfer_fault)?;
    let source = endpoint(&args.source)?;
    let destination = endpoint(&args.destination)?;
    if source.is_remote() && destination.is_remote() {
        return Err(Fault::Usage(
            "✗ two remote sides are not supported\n  \
             one side is HOST:PATH and the other is a folder of this machine\n"
                .to_string(),
        ));
    }

    let mut sync = Sync::new(Verifier::from_settings(&files.settings).algo());
    if let Some(alias) = source.alias().or_else(|| destination.alias()) {
        let port = source.port().or_else(|| destination.port());
        let runner = cmd_transfer::open_runner(alias, port, &files, &files.settings, store, &sink)
            .map_err(transfer_fault)?;
        sync = sync
            .with_runner(runner)
            .with_identity(alias, &cmd_transfer::store_key(alias, port, &files));
    }

    let options = SyncOptions {
        delete: args.delete,
        checksum: args.checksum,
        dry_run: args.dry_run,
    };
    let report = sync
        .run(&source.folder(), &destination.folder(), &options)
        .map_err(sync_fault)?;

    let mut out = Output {
        stdout: summary(ctx.json, &source, &destination, &report),
        stderr: String::new(),
        code: EXIT_OK,
    };
    // The **notes are messages** and the result is data: they go to stderr,
    // and the result to stdout.
    for note in &report.notes {
        out.stderr.push_str(&format!("  · {note}\n"));
    }
    for link in &report.skipped_links {
        out.stderr
            .push_str(&format!("  · the symbolic link {link} was not copied\n"));
    }
    if !report.all_done() {
        for failure in &report.failures {
            out.stderr.push_str(&format!("  ✗ {failure}\n"));
        }
        out.code = EXIT_TRANSFER_FAILED;
    }
    Ok(out)
}

/// `emt diff` — runs the command and prints what it produced.
pub fn run_diff(ctx: &Ctx, args: &DiffArgs) -> u8 {
    let store = crate::store::selected(
        ctx,
        Arc::new(crate::store::TtyUnlocker::from_stdin_with(args.stdin)),
    )
    .store;
    diff_output(ctx, args, store).print()
}

/// `emt diff` — the output, with the store given.
pub fn diff_output(
    ctx: &Ctx,
    args: &DiffArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
) -> Output {
    match diff_execute(ctx, args, store) {
        Ok(output) => output,
        Err(fault) => {
            let (code, message) = fault.into_parts();
            Output::fault(crate::cmd_sftp::fault_line(&message), code)
        }
    }
}

/// `emt diff` — the work.
fn diff_execute(
    ctx: &Ctx,
    args: &DiffArgs,
    store: Arc<dyn emuterra_secrets::SecretStore>,
) -> Result<Output, Fault> {
    let files = cmd_transfer::files(ctx).map_err(transfer_fault)?;
    let left = endpoint(&args.left)?;
    let right = endpoint(&args.right)?;
    if left.is_remote() && right.is_remote() {
        return Err(Fault::Usage(
            "✗ two remote sides are not supported\n  \
             one side is HOST:PATH and the other is a folder of this machine\n"
                .to_string(),
        ));
    }

    let mut sync = Sync::new(Verifier::from_settings(&files.settings).algo());
    if let Some(alias) = left.alias().or_else(|| right.alias()) {
        let port = left.port().or_else(|| right.port());
        let runner = cmd_transfer::open_runner(
            alias,
            port,
            &files,
            &files.settings,
            store,
            &progress_sink(),
        )
        .map_err(transfer_fault)?;
        sync = sync.with_runner(runner);
    }

    if args.text {
        return text_diff(ctx, &files, &sync, &left, &right);
    }
    folder_diff(ctx, &sync, &left, &right, args.checksum)
}

/// The **text** diff of two files.
///
/// The **bound** is applied **while the files are read**: a file that is
/// above `sftp.diff_text_max_kb` is refused **without being read**, so the
/// comparison of two huge files costs two round trips and no memory. The
/// refusal is the one the comparison itself would have given — the same
/// sentence and the same exit code.
fn text_diff(
    ctx: &Ctx,
    files: &cmd_transfer::Files,
    sync: &Sync,
    left: &Endpoint,
    right: &Endpoint,
) -> Result<Output, Fault> {
    let settings = DiffSettings::from_settings(&files.settings);
    let limit = settings.max_text_bytes;
    let left_bytes = read_file(sync, left, limit)?;
    let right_bytes = read_file(sync, right, limit)?;
    match textdiff::diff_bytes(&left_bytes, &right_bytes, &settings) {
        DiffOutcome::Text(hunks) => {
            if hunks.is_empty() {
                return Ok(Output::data(
                    if ctx.json {
                        "{\n  \"command\": \"diff\",\n  \"text\": true,\n  \"equal\": true\n}\n"
                            .to_string()
                    } else {
                        "the two files are the same\n".to_string()
                    },
                    EXIT_OK,
                ));
            }
            let text = textdiff::unified(
                &left.display(),
                &right.display(),
                &hunks,
                textdiff::DEFAULT_CONTEXT,
            );
            if ctx.json {
                let document = serde_json::json!({
                    "command": "diff",
                    "text": true,
                    "equal": false,
                    "unified": text,
                });
                return Ok(Output::data(
                    serde_json::to_string_pretty(&document).unwrap_or_default() + "\n",
                    1,
                ));
            }
            Ok(Output::data(text, 1))
        }
        DiffOutcome::Binary => {
            let note = textdiff::binary_note(&left.display(), &right.display());
            if ctx.json {
                let document = serde_json::json!({
                    "command": "diff",
                    "text": true,
                    "equal": false,
                    "binary": true,
                });
                return Ok(Output::data(
                    serde_json::to_string_pretty(&document).unwrap_or_default() + "\n",
                    1,
                ));
            }
            Ok(Output::data(format!("{note}\n"), 1))
        }
        DiffOutcome::TooLarge { side, size, limit } => {
            let note = textdiff::too_large_note(size, limit);
            let _ = side;
            Err(Fault::Usage(format!("✗ {note}\n")))
        }
        DiffOutcome::TooDifferent { cap } => {
            let note = textdiff::too_different_note(cap);
            Err(Fault::Usage(format!("✗ {note}\n")))
        }
    }
}

/// The **folder** diff of two folders.
fn folder_diff(
    ctx: &Ctx,
    sync: &Sync,
    left: &Endpoint,
    right: &Endpoint,
    checksum: bool,
) -> Result<Output, Fault> {
    if let Endpoint::Local(path) = left {
        if path.is_file() {
            return Err(Fault::Usage(format!(
                "✗ {} is a file\n  two files are compared with --text\n",
                path.display()
            )));
        }
    }
    if let Endpoint::Local(path) = right {
        if path.is_file() {
            return Err(Fault::Usage(format!(
                "✗ {} is a file\n  two files are compared with --text\n",
                path.display()
            )));
        }
    }
    let comparison = sync
        .compare(&left.folder(), &right.folder(), checksum, false)
        .map_err(sync_fault)?;
    let differences: Vec<&Difference> = comparison
        .differences
        .iter()
        .filter(|difference| !difference.is_same())
        .collect();
    // The **notes** of the walks: a name that was refused and a link that
    // was not copied. They are said here as well, because a comparison that
    // silently left a name out would be a comparison that hid something.
    let mut notes: Vec<String> = comparison.source.notes.clone();
    notes.extend(comparison.destination.notes.clone());
    if ctx.json {
        let rows: Vec<serde_json::Value> = differences
            .iter()
            .map(|difference| difference_json(difference))
            .collect();
        let document = serde_json::json!({
            "command": "diff",
            "left": left.display(),
            "right": right.display(),
            "equal": differences.is_empty(),
            "differences": rows,
            "notes": notes,
        });
        return Ok(Output::data(
            serde_json::to_string_pretty(&document).unwrap_or_default() + "\n",
            if differences.is_empty() { EXIT_OK } else { 1 },
        ));
    }
    // The **notes are messages** and the differences are data: the notes go
    // to stderr and the differences to stdout, and the exit code still
    // answers the one question the command was asked.
    let mut stderr = String::new();
    for note in &notes {
        stderr.push_str(&format!("  · {note}\n"));
    }
    let mut stdout = String::new();
    if differences.is_empty() {
        stdout.push_str("the two folders are the same\n");
    } else {
        for difference in &differences {
            stdout.push_str(&format!("{}\n", describe_difference(difference)));
        }
    }
    Ok(Output {
        stdout,
        stderr,
        code: if differences.is_empty() { EXIT_OK } else { 1 },
    })
}

/// The bytes of a file of either side — and **not more than the limit**.
///
/// The limit is the bound of the comparison, and a file that is above it is
/// refused **without being read**: the size is asked for and the reading
/// never starts.
fn read_file(sync: &Sync, endpoint: &Endpoint, limit: u64) -> Result<Vec<u8>, Fault> {
    match endpoint {
        Endpoint::Local(path) => emuterra_core::sync::read_local(path, limit).map_err(local_fault),
        Endpoint::Remote { path, .. } => sync
            .read_remote_file(&RemotePath::from_text(path), limit)
            .map_err(sync_fault),
    }
}

/// One difference, as JSON.
fn difference_json(difference: &Difference) -> serde_json::Value {
    let path = String::from_utf8_lossy(difference.path()).into_owned();
    match difference {
        Difference::OnlyLeft { kind, .. } => serde_json::json!({
            "path": path,
            "kind": "only-left",
            "type": kind_name(*kind),
        }),
        Difference::OnlyRight { kind, .. } => serde_json::json!({
            "path": path,
            "kind": "only-right",
            "type": kind_name(*kind),
        }),
        Difference::KindDiffers { left, right, .. } => serde_json::json!({
            "path": path,
            "kind": "kind-differs",
            "left": kind_name(*left),
            "right": kind_name(*right),
        }),
        Difference::Size { left, right, .. } => serde_json::json!({
            "path": path,
            "kind": "size",
            "left": left,
            "right": right,
        }),
        Difference::Mtime { left, right, .. } => serde_json::json!({
            "path": path,
            "kind": "mtime",
            "left": left,
            "right": right,
        }),
        Difference::Hash { left, right, .. } => serde_json::json!({
            "path": path,
            "kind": "hash",
            "left": String::from_utf8_lossy(left),
            "right": String::from_utf8_lossy(right),
        }),
        Difference::Same { .. } => serde_json::json!({
            "path": path,
            "kind": "same",
        }),
    }
}

/// One difference, as a person reads it.
fn describe_difference(difference: &Difference) -> String {
    let path = String::from_utf8_lossy(difference.path());
    match difference {
        Difference::OnlyLeft { kind, .. } => {
            format!("only in the left: {path} ({})", kind_name(*kind))
        }
        Difference::OnlyRight { kind, .. } => {
            format!("only in the right: {path} ({})", kind_name(*kind))
        }
        Difference::KindDiffers { left, right, .. } => {
            format!(
                "the kinds differ: {path} ({} and {})",
                kind_name(*left),
                kind_name(*right)
            )
        }
        Difference::Size { left, right, .. } => {
            format!("the size differs: {path} ({left} and {right} bytes)")
        }
        Difference::Mtime { left, right, .. } => {
            format!("the time differs: {path} ({left} and {right})")
        }
        Difference::Hash { .. } => format!("the content differs: {path}"),
        Difference::Same { .. } => format!("the same: {path}"),
    }
}

/// The name of a kind.
fn kind_name(kind: emuterra_transfer::dircache::EntryKind) -> &'static str {
    match kind {
        emuterra_transfer::dircache::EntryKind::File => "file",
        emuterra_transfer::dircache::EntryKind::Directory => "directory",
        emuterra_transfer::dircache::EntryKind::Symlink => "symlink",
        emuterra_transfer::dircache::EntryKind::Other => "other",
    }
}

/// The result of a sync, as a person reads it — or as JSON.
fn summary(json: bool, source: &Endpoint, destination: &Endpoint, report: &SyncReport) -> String {
    if json {
        let document = serde_json::json!({
            "command": "sync",
            "source": source.display(),
            "destination": destination.display(),
            "dry_run": report.dry_run,
            "copied": report.copied,
            "removed": report.removed,
            "skipped_links": report.skipped_links,
            "differences": report.differences.iter().map(difference_json).collect::<Vec<_>>(),
            "plan": plan_json(&report.plan),
            "notes": report.notes,
            "failures": report.failures,
        });
        return serde_json::to_string_pretty(&document).unwrap_or_default() + "\n";
    }
    let mut text = String::new();
    if report.dry_run {
        // The **plan**, and the fact that nothing was written — the two are
        // one sentence, because a plan that reads like a result is a lie.
        text.push_str("the plan — nothing was written\n");
        for copy in &report.plan.copies {
            text.push_str(&format!("  + {}\n", String::from_utf8_lossy(&copy.path)));
        }
        for removal in &report.plan.removals {
            text.push_str(&format!("  - {}\n", String::from_utf8_lossy(&removal.path)));
        }
        for conflict in &report.plan.conflicts {
            text.push_str(&format!(
                "  ! {} — the kinds differ; nothing was done about it\n",
                String::from_utf8_lossy(conflict.path())
            ));
        }
        return text;
    }
    if report.copied.is_empty() && report.removed.is_empty() {
        text.push_str("the two folders are the same — nothing was written\n");
    } else {
        text.push_str(&format!(
            "✓ sync — {} copied, {} removed\n",
            report.copied.len(),
            report.removed.len()
        ));
    }
    for copied in &report.copied {
        text.push_str(&format!("  + {copied}\n"));
    }
    for removed in &report.removed {
        text.push_str(&format!("  - {removed}\n"));
    }
    text
}

/// The plan, as JSON.
fn plan_json(plan: &SyncPlan) -> serde_json::Value {
    serde_json::json!({
        "delete": plan.delete,
        "copies": plan.copies.iter().map(|copy| serde_json::json!({
            "path": String::from_utf8_lossy(&copy.path),
            "type": kind_name(copy.kind),
        })).collect::<Vec<_>>(),
        "removals": plan.removals.iter().map(|removal| serde_json::json!({
            "path": String::from_utf8_lossy(&removal.path),
            "type": kind_name(removal.kind),
        })).collect::<Vec<_>>(),
        "conflicts": plan.conflicts.iter().map(difference_json).collect::<Vec<_>>(),
    })
}

/// The endpoint of a command: `HOST:PATH` or a path of this machine.
fn endpoint(argument: &str) -> Result<Endpoint, Fault> {
    match cmd_transfer::split_host_path(argument) {
        Some(host_path) => Ok(Endpoint::Remote {
            alias: host_path.host,
            port: host_path.port,
            path: host_path.path,
        }),
        None => {
            if argument.is_empty() {
                return Err(Fault::Usage(
                    "✗ a path is needed\n  \
                     emt sync SOURCE DESTINATION\n"
                        .to_string(),
                ));
            }
            Ok(Endpoint::Local(PathBuf::from(argument)))
        }
    }
}

/// The transfer command's fault, as this command's fault.
fn transfer_fault(fault: cmd_transfer::Fault) -> Fault {
    let (code, message) = fault.into_parts();
    match code {
        EXIT_USAGE => Fault::Usage(message),
        EXIT_NOT_FOUND => Fault::NotFound(message),
        crate::EXIT_CONNECT => Fault::Connect(message),
        crate::cmd_transfer::EXIT_AUTH => Fault::Auth(message),
        EXIT_CONFIG => Fault::Config(message),
        EXIT_TRANSFER_FAILED => Fault::Transfer(message),
        _ => Fault::General(message),
    }
}

/// The core's fault, as this command's fault.
fn sync_fault(error: SyncError) -> Fault {
    match error {
        SyncError::Local(detail) => Fault::General(format!("✗ the local side failed: {detail}\n")),
        SyncError::Remote(detail) => Fault::General(format!("✗ the server failed: {detail}\n")),
        SyncError::Transfer(detail) => Fault::Transfer(format!("✗ {detail}\n")),
        // It is its own answer and not a general failure, because it is the
        // failure that would otherwise empty the destination.
        SyncError::SourceMissing { path } => {
            Fault::NotFound(format!("✗ the source is not there: {path}\n"))
        }
        // The destination holds the source: a **usage** fault — the two
        // folders cannot be one inside the other.
        SyncError::DestinationHoldsSource {
            source,
            destination,
        } => Fault::Usage(format!(
            "✗ the destination holds the source\n  the source is {source} and the \
             destination is {destination}\n"
        )),
        // The file is **above the bound**: the sentence is the one the
        // comparison itself gives, and the code is the one it gives — a
        // usage fault, because the file is too big for this comparison.
        SyncError::TooLarge { size, limit } => {
            Fault::Usage(format!("✗ {}\n", textdiff::too_large_note(size, limit)))
        }
    }
}

/// The local side's fault, as this command's fault.
///
/// A file that cannot be read is **not found** — the exit code `5` — and the
/// message names the path and the reason, the way it always did.
fn local_fault(error: SyncError) -> Fault {
    match error {
        SyncError::Local(detail) => Fault::NotFound(format!("✗ {detail}\n")),
        SyncError::TooLarge { size, limit } => {
            Fault::Usage(format!("✗ {}\n", textdiff::too_large_note(size, limit)))
        }
        other => sync_fault(other),
    }
}

/// The progress of the copies — nothing is printed, but the sink is the
/// runner's own.
fn progress_sink() -> Progress {
    Arc::new(Mutex::new(|_: cmd_transfer::TransferProgress| {}))
}
