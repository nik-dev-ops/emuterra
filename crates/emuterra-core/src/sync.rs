//! The **folder comparison** and the **sync**.
//!
//! ## What this module is
//!
//! Two folders are compared with **one** function, and a sync is that
//! comparison plus a **direction**:
//!
//! * the **comparison** is [`emuterra_transfer::compare`] — pure, and in the
//!   crate that owns it, because the window's folder diff and this command must
//!   answer the same question;
//! * the **plan** is [`emuterra_transfer::compare::SyncPlan`] — the copies and
//!   the removals, **before** anything is written;
//! * this module is the **walking** and the **doing**: it reads two trees (one
//!   on this machine, one on a server), hands them to the comparison, and
//!   carries the plan out.
//!
//! ## The rules, and where each one is
//!
//! * **A sync is one way and never deletes by default.** The removals are in the
//!   plan only when the caller asked for them (`--delete`, the window's ticked
//!   box). There is **no setting** that turns them on.
//!   `SyncPlan::from(differences, direction, delete)`.
//! * **The plan is shown before it runs.** `--dry-run` prints it and writes
//!   nothing; the window's panel shows it and asks.
//! * **A file and a directory of one name are a *kind difference*, not a
//!   copy.** The comparison reports it and this module does **not** act on it:
//!   turning a directory into a file is a removal *and* a copy, and the
//!   removal needs the explicit delete flag.
//! * **A file whose size differs is different, whatever its time says.** The
//!   comparison's criteria are one at a time (`By::Time`, `By::Size`,
//!   `By::Hash`), and a sync has to notice a file that grew even when
//!   somebody touched its time back — so the size is checked as well. This is
//!   the one rule this module adds to the comparison, and it is written down
//!   here rather than hidden in it.
//! * **A symbolic link is not copied.** A link is followed by the file system
//!   on one side and by nothing on the other, and a sync that followed one
//!   would copy a tree that may loop. The links are **counted** and reported,
//!   and the folder's own rules (`sftp.follow_symlinks`) are not applied.
//! * **Two remote sides are not built.** A copy from one server to another
//!   needs two connections and a decision about which one is the source of
//!   the truth; the command takes "either side `HOST:PATH` or local", and
//!   the command refuses the pair with a sentence that says so.
//!
//! ## Where the bytes go
//!
//! A copy between this machine and a server goes through **the runner** — the
//! same engine, the same chunking, the same verification and the same atomic
//! replace as `emt put` and `emt get`. A copy between two folders of
//! this machine is a plain file copy, because there is no protocol involved and
//! no destination to protect.
//!
//! ## The remote side
//!
//! The remote side is the runner's **own** client: the one the engine moves the
//! bytes with.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use emuterra_sshfs::{local_name_problem, Attrs, NameTarget, OpenFlags, RemotePath, SftpClient};
use emuterra_transfer::compare::{
    compare, By, Difference, Direction, Node, RemovalAction, SyncPlan, Tree,
};
use emuterra_transfer::dircache::EntryKind;
use emuterra_transfer::verify::{ChecksumAlgo, Hasher};

use crate::transfer::{
    Direction as RunDirection, SftpStream, TransferFile, TransferRequest, TransferRunner,
};

/// The buffer a file is read in, when it is read to be hashed.
const READ_BUFFER: usize = 64 * 1024;

/// One side of a comparison or a sync: a **folder**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Folder {
    /// A folder on this machine.
    Local(PathBuf),
    /// A folder on a server.
    Remote(RemotePath),
}

impl Folder {
    /// The folder as a person reads it.
    pub fn display(&self) -> String {
        match self {
            Folder::Local(path) => path.to_string_lossy().into_owned(),
            Folder::Remote(path) => path.to_string(),
        }
    }

    /// A folder **on a server**, from the path as a person reads it.
    ///
    /// The window does not know the SFTP crate's types: a front end that had
    /// to name `RemotePath` to ask a question about a folder on a server has
    /// learned something it has no business knowing. The **bytes** of a remote
    /// name are the server's own, and this constructor keeps them — it does
    /// not turn the path into text and back.
    pub fn remote(path: &str) -> Folder {
        Folder::Remote(RemotePath::from_text(path))
    }
}

/// Where a thing really is.
///
/// A walk knows the **relative** path of every thing it found, and this is
/// where each of them is — on this machine or on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// On this machine.
    Local(PathBuf),
    /// On the server.
    Remote(RemotePath),
}

impl Place {
    /// The place as a person reads it.
    pub fn display(&self) -> String {
        match self {
            Place::Local(path) => path.to_string_lossy().into_owned(),
            Place::Remote(path) => path.to_string(),
        }
    }
}

/// A folder, walked.
#[derive(Debug, Default)]
pub struct Walk {
    /// Every thing in the folder, by its path **relative to the root**.
    ///
    /// The paths are **bytes** and are separated by `/`, because a remote name
    /// is bytes and the two sides of a comparison have to be comparable.
    pub nodes: BTreeMap<Vec<u8>, Node>,
    /// Where each of them really is.
    pub places: BTreeMap<Vec<u8>, Place>,
    /// The sentences the walk had to say — a name that was **refused**, a
    /// symbolic link that was not copied.
    ///
    /// They are **notes** and not failures: a server that sends a name that
    /// is not a name is refused for **that name**, and the rest of the folder
    /// is still walked.
    pub notes: Vec<String>,
    /// The symbolic links that were **not** copied.
    pub skipped_links: Vec<String>,
    /// The relative paths the folder holds and the walk left out: the links
    /// and the refused names. They are not in [`Walk::nodes`], and a removal
    /// must not take their absence there for their absence in the folder.
    pub left_out: BTreeSet<Vec<u8>>,
}

impl Walk {
    /// The tree the comparison is made of.
    pub fn tree(&self) -> Tree {
        let mut tree = Tree::new();
        for (path, node) in &self.nodes {
            tree.insert(path, node.clone());
        }
        tree
    }

    /// How many things the folder holds.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the folder holds nothing.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// What a sync should do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncOptions {
    /// Remove what is only on the **destination**.
    ///
    /// It is a **flag** and not a setting: the removals are the one
    /// destructive thing a sync can do, and they are asked for every time.
    pub delete: bool,
    /// Compare the **content** and not only the size and the time.
    pub checksum: bool,
    /// Write nothing — print the plan and stop.
    pub dry_run: bool,
}

/// What a comparison found.
#[derive(Debug)]
pub struct Comparison {
    /// Every difference, in path order.
    pub differences: Vec<Difference>,
    /// The plan that follows the differences.
    pub plan: SyncPlan,
    /// The source, walked.
    pub source: Walk,
    /// The destination, walked.
    pub destination: Walk,
}

/// What a sync did.
#[derive(Debug)]
pub struct SyncReport {
    /// Whether the run wrote nothing — the plan and nothing else.
    pub dry_run: bool,
    /// Every difference the comparison found.
    pub differences: Vec<Difference>,
    /// The plan that was carried out (or that would have been).
    pub plan: SyncPlan,
    /// The files that were copied.
    pub copied: Vec<String>,
    /// The things that were removed.
    pub removed: Vec<String>,
    /// The symbolic links that were **not** copied.
    pub skipped_links: Vec<String>,
    /// The sentences the run had to say.
    pub notes: Vec<String>,
    /// What did not work.
    pub failures: Vec<String>,
}

impl SyncReport {
    /// Whether everything the plan asked for was done.
    pub fn all_done(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Why a sync could not do what it was asked.
#[derive(Debug)]
pub enum SyncError {
    /// The local side could not be read or written.
    Local(String),
    /// The server refused, or could not be reached.
    Remote(String),
    /// The bytes did not arrive.
    Transfer(String),
    /// The **source** is not there.
    ///
    /// Its own variant and not a string, because this is the failure that
    /// **destroys** things when it is not caught: a source that is read as an
    /// **empty** folder makes every path of the destination "only on the
    /// right", and `--delete` then removes the whole destination. **a source
    /// that does not exist is a fault, not an empty folder** — and the rule
    /// is the same on both sides, so the remote walk answers with this
    /// variant too.
    SourceMissing {
        /// The source, as a person reads it.
        path: String,
    },
    /// The **destination holds the source** — the destination is the source's
    /// own folder, or a folder above it.
    ///
    /// The destination's listing then holds the source, and the removals of
    /// the plan would take the source away again. The refusal is **before**
    /// any write, so the source is still there when the command says no.
    DestinationHoldsSource {
        /// The source, as a person reads it.
        source: String,
        /// The destination, as a person reads it.
        destination: String,
    },
    /// The file is **above the bound** the caller gave.
    ///
    /// Its own variant and not a string: the answer to "the file is too
    /// large" is a **size** and a **limit**, and the front end that has to
    /// print the sentence needs both — and it needs to know that the file
    /// was **not read**, which is the whole point of the bound.
    TooLarge {
        /// The size of the file, in bytes.
        size: u64,
        /// The bound it is above, in bytes.
        limit: u64,
    },
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncError::Local(detail) => write!(f, "the local side failed: {detail}"),
            SyncError::Remote(detail) => write!(f, "the server failed: {detail}"),
            SyncError::Transfer(detail) => write!(f, "the transfer failed: {detail}"),
            SyncError::SourceMissing { path } => {
                write!(f, "the source is not there: {path}")
            }
            SyncError::DestinationHoldsSource {
                source,
                destination,
            } => write!(
                f,
                "the destination holds the source: the source is {source} and the \
                 destination is {destination}"
            ),
            SyncError::TooLarge { size, limit } => write!(
                f,
                "the file is {size} bytes, and the limit is {limit} bytes"
            ),
        }
    }
}

impl std::error::Error for SyncError {}

/// The engine that carries a sync out.
///
/// It holds the **runner** when one of the two sides is a server, and nothing
/// else: the comparison is the transfer crate's, and the plan is its plan.
pub struct Sync {
    /// The runner of the remote side — `None` when both sides are local.
    runner: Option<TransferRunner<SftpStream>>,
    /// The algorithm the checksums are taken with.
    algo: ChecksumAlgo,
    /// The alias of the host — what the journal carries.
    alias: String,
    /// The store key of the host — `user@host:port`.
    ///
    /// A **key** may be shown; a value never is.
    target: String,
}

impl Sync {
    /// A sync between two folders of this machine.
    pub fn new(algo: ChecksumAlgo) -> Self {
        Self {
            runner: None,
            algo,
            alias: String::new(),
            target: String::new(),
        }
    }

    /// A sync with a server on one of its sides.
    pub fn with_runner(mut self, runner: TransferRunner<SftpStream>) -> Self {
        self.runner = Some(runner);
        self
    }

    /// The name of the host the journal carries.
    pub fn with_identity(mut self, alias: &str, target: &str) -> Self {
        self.alias = alias.to_string();
        self.target = target.to_string();
        self
    }

    /// The client and the runtime of the remote side.
    ///
    /// They are the **runner's own**: the client the engine moves the bytes
    /// with and the runtime that drives it. A second connection for a listing
    /// would be a second authentication for one operation.
    fn remote(&self) -> Option<(SftpClient<SftpStream>, Arc<tokio::runtime::Runtime>)> {
        self.runner
            .as_ref()
            .map(|runner| (runner.sftp_client(), runner.shared_runtime()))
    }

    /// Walks a folder.
    pub fn walk(&self, folder: &Folder, checksum: bool) -> Result<Walk, SyncError> {
        match folder {
            Folder::Local(root) => walk_local(root, checksum, self.algo),
            Folder::Remote(root) => {
                let (client, runtime) = self.remote().ok_or_else(|| {
                    SyncError::Remote("there is no connection to the server".to_string())
                })?;
                walk_remote(root, &client, &runtime, checksum, self.algo, false)
            }
        }
    }

    /// Walks the **source** of a comparison.
    ///
    /// The difference from [`Sync::walk`] is the **missing root**: a
    /// destination that is not there yet is normal — the sync makes it — but
    /// a **source** that is not there is a **fault**. Answering with an
    /// empty walk would make every path of the destination "only on the
    /// right", and `--delete` would then remove the whole destination: one
    /// typo in the path would delete the folder.
    fn walk_source(&self, folder: &Folder, checksum: bool) -> Result<Walk, SyncError> {
        match folder {
            Folder::Local(root) => {
                if !root.exists() {
                    return Err(SyncError::SourceMissing {
                        path: root.display().to_string(),
                    });
                }
                walk_local(root, checksum, self.algo)
            }
            Folder::Remote(root) => {
                let (client, runtime) = self.remote().ok_or_else(|| {
                    SyncError::Remote("there is no connection to the server".to_string())
                })?;
                walk_remote(root, &client, &runtime, checksum, self.algo, true)
            }
        }
    }

    /// Compares two folders and answers the plan.
    ///
    /// The **source** is the left-hand side and the **destination** the
    /// right-hand one, and the removals — the only destructive part — are in
    /// the plan only when `delete` says so.
    pub fn compare(
        &self,
        source: &Folder,
        destination: &Folder,
        checksum: bool,
        delete: bool,
    ) -> Result<Comparison, SyncError> {
        let source_walk = self.walk_source(source, checksum)?;
        let destination_walk = self.walk(destination, checksum)?;
        let by = if checksum { By::Hash } else { By::Time };
        let differences = differences(&source_walk.tree(), &destination_walk.tree(), by);
        let mut plan = SyncPlan::from(&differences, Direction::LeftToRight, delete);
        let folds_case =
            matches!(destination, Folder::Local(_)) && cfg!(any(windows, target_os = "macos"));
        keep_what_the_source_holds(&mut plan.removals, &source_walk, folds_case);
        Ok(Comparison {
            differences,
            plan,
            source: source_walk,
            destination: destination_walk,
        })
    }

    /// The bytes of a file **inside** a folder — on either side.
    ///
    /// It is what the text diff reads: the two files of a pair, whatever side
    /// each of them is on. The **limit** is the bound of the comparison: a
    /// file that is above it is refused **without being read**.
    pub fn read_in(&self, folder: &Folder, path: &[u8], limit: u64) -> Result<Vec<u8>, SyncError> {
        match folder {
            Folder::Local(root) => {
                let Some(relative) = relative_local_path(path, NameTarget::ThisMachine) else {
                    return Err(SyncError::Local(
                        "the path is not a safe name and was refused".to_string(),
                    ));
                };
                read_local(&root.join(relative), limit)
            }
            Folder::Remote(root) => {
                let (client, runtime) = self.remote().ok_or_else(|| {
                    SyncError::Remote("there is no connection to the server".to_string())
                })?;
                read_remote(&join_remote(root, path), &client, &runtime, limit)
            }
        }
    }

    /// The bytes of a file **on the server** — the whole path, not a path
    /// inside a folder.
    ///
    /// The **limit** is the bound of the comparison, and a file that is above
    /// it is refused **without being read**.
    pub fn read_remote_file(&self, path: &RemotePath, limit: u64) -> Result<Vec<u8>, SyncError> {
        let (client, runtime) = self
            .remote()
            .ok_or_else(|| SyncError::Remote("there is no connection to the server".to_string()))?;
        read_remote(path, &client, &runtime, limit)
    }

    /// Compares two folders and carries the plan out.
    pub fn run(
        &mut self,
        source: &Folder,
        destination: &Folder,
        options: &SyncOptions,
    ) -> Result<SyncReport, SyncError> {
        // **The guards come before anything is written**.
        //
        // The destination that **holds the source** is refused: the
        // destination's own listing then holds the source, and the removals
        // of the plan would take the source away again. The refusal is here,
        // before the comparison and before the first write, so the source is
        // still there when the command says no.
        if destination_holds_source(source, destination) {
            return Err(SyncError::DestinationHoldsSource {
                source: source.display(),
                destination: destination.display(),
            });
        }
        let comparison = self.compare(source, destination, options.checksum, options.delete)?;
        let mut report = SyncReport {
            dry_run: options.dry_run,
            differences: comparison.differences,
            plan: comparison.plan.clone(),
            copied: Vec::new(),
            removed: Vec::new(),
            skipped_links: Vec::new(),
            notes: Vec::new(),
            failures: Vec::new(),
        };
        // The **notes of both walks**: a name that was refused and a link that
        // was not copied are said once, and the run carries on with the rest
        // of the folder.
        report.notes.extend(comparison.source.notes.iter().cloned());
        report
            .notes
            .extend(comparison.destination.notes.iter().cloned());
        report
            .skipped_links
            .extend(comparison.source.skipped_links.iter().cloned());
        report
            .skipped_links
            .extend(comparison.destination.skipped_links.iter().cloned());

        // **A dry run writes nothing** — not the destination folder, not a
        // file, not a directory. The plan is the answer and the plan is
        // enough.
        if options.dry_run {
            return Ok(report);
        }

        self.make_destination(destination)?;
        let destination_root = match destination {
            Folder::Local(root) => Some(root.as_path()),
            Folder::Remote(_) => None,
        };

        // The **directories first**: a file that is copied into a directory
        // that does not exist yet fails.
        //
        // The plan is copied out of the report first: the loop borrows it, and
        // the report is written to inside the loop.
        let planned_copies = report.plan.copies.clone();
        let planned_removals = report.plan.removals.clone();
        for action in &planned_copies {
            if action.kind != EntryKind::Directory {
                continue;
            }
            let Some(destination_path) = destination_place(destination, &action.path) else {
                report.failures.push(format!(
                    "{}: the path is not a safe name and was refused",
                    display_path(&action.path)
                ));
                continue;
            };
            if let Err(error) = self.make_directory(destination_root, &destination_path) {
                report
                    .failures
                    .push(format!("{}: {error}", display_path(&action.path)));
            }
        }

        // The **files**: one transfer for the whole batch, when one of the
        // sides is a server, and plain copies when both are local.
        let mut copies: Vec<FileCopy> = Vec::new();
        for action in planned_copies
            .iter()
            .filter(|action| action.kind == EntryKind::File)
        {
            let Some(source_place) = comparison.source.places.get(&action.path).cloned() else {
                continue;
            };
            let Some(destination_place) = destination_place(destination, &action.path) else {
                report.failures.push(format!(
                    "{}: the path is not a safe name and was refused",
                    display_path(&action.path)
                ));
                continue;
            };
            if let (Place::Local(local), Some(root)) = (&destination_place, destination_root) {
                if let Err(error) = emuterra_fsutil::check_no_link_below(root, local) {
                    report
                        .failures
                        .push(format!("{}: {error}", display_path(&action.path)));
                    continue;
                }
            }
            let size = comparison
                .source
                .nodes
                .get(&action.path)
                .map(|node| node.size)
                .unwrap_or(0);
            let mtime = comparison
                .source
                .nodes
                .get(&action.path)
                .map(|node| node.mtime_secs.max(0) as u64)
                .unwrap_or(0);
            copies.push(FileCopy {
                path: action.path.clone(),
                source: source_place,
                destination: destination_place,
                size,
                mtime,
            });
        }
        self.copy_files(&copies, destination_root, &mut report);

        // The **removals**: files before their directories, and only when the
        // plan was asked to delete.
        for action in &planned_removals {
            let Some(destination_path) = destination_place(destination, &action.path) else {
                report.failures.push(format!(
                    "{}: the path is not a safe name and was refused",
                    display_path(&action.path)
                ));
                continue;
            };
            if let (Place::Local(local), Some(root)) = (&destination_path, destination_root) {
                if let Err(error) = emuterra_fsutil::check_no_link_below(root, local) {
                    report
                        .failures
                        .push(format!("{}: {error}", display_path(&action.path)));
                    continue;
                }
            }
            match self.remove(&destination_path, action.kind) {
                Ok(()) => report.removed.push(display_path(&action.path)),
                Err(error) => report
                    .failures
                    .push(format!("{}: {error}", display_path(&action.path))),
            }
        }

        Ok(report)
    }

    /// Makes the destination folder, when it is not there.
    fn make_destination(&self, destination: &Folder) -> Result<(), SyncError> {
        match destination {
            Folder::Local(root) => std::fs::create_dir_all(root)
                .map_err(|error| SyncError::Local(format!("{}: {error}", root.display()))),
            Folder::Remote(root) => {
                let (client, runtime) = self.remote().ok_or_else(|| {
                    SyncError::Remote("there is no connection to the server".to_string())
                })?;
                make_remote_directory(root, &client, &runtime)
            }
        }
    }

    /// Makes a directory on the destination side.
    fn make_directory(&self, root: Option<&Path>, place: &Place) -> Result<(), SyncError> {
        match place {
            Place::Local(path) => {
                if let Some(root) = root {
                    emuterra_fsutil::check_no_link_below(root, path).map_err(|error| {
                        SyncError::Local(format!("{}: {error}", path.display()))
                    })?;
                }
                std::fs::create_dir_all(path)
                    .map_err(|error| SyncError::Local(format!("{}: {error}", path.display())))
            }
            Place::Remote(path) => {
                let (client, runtime) = self.remote().ok_or_else(|| {
                    SyncError::Remote("there is no connection to the server".to_string())
                })?;
                make_remote_directory(path, &client, &runtime)
            }
        }
    }

    /// Removes a thing on the destination side.
    fn remove(&self, place: &Place, kind: EntryKind) -> Result<(), SyncError> {
        match place {
            Place::Local(path) => {
                let result = if kind == EntryKind::Directory {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
                result.map_err(|error| SyncError::Local(format!("{}: {error}", path.display())))
            }
            Place::Remote(path) => {
                let (client, runtime) = self.remote().ok_or_else(|| {
                    SyncError::Remote("there is no connection to the server".to_string())
                })?;
                let result = if kind == EntryKind::Directory {
                    runtime.block_on(client.rmdir(path))
                } else {
                    runtime.block_on(client.remove(path))
                };
                result.map_err(|error| SyncError::Remote(error.to_string()))
            }
        }
    }

    /// Copies the files of the plan.
    fn copy_files(
        &mut self,
        copies: &[FileCopy],
        destination_root: Option<&Path>,
        report: &mut SyncReport,
    ) {
        if copies.is_empty() {
            return;
        }
        // Both sides on this machine: a plain copy — there is no protocol and
        // no destination to protect.
        if copies.iter().all(|copy| {
            matches!(&copy.source, Place::Local(_)) && matches!(&copy.destination, Place::Local(_))
        }) {
            for copy in copies {
                match copy_local(&copy.source, &copy.destination, destination_root) {
                    Ok(()) => report.copied.push(display_path(&copy.path)),
                    Err(error) => report
                        .failures
                        .push(format!("{}: {error}", display_path(&copy.path))),
                }
            }
            return;
        }

        // One of the sides is a server: the bytes go through **the runner**,
        // the same engine `emt put` and `emt get` use.
        let Some(runner) = self.runner.as_ref() else {
            report.failures.push(
                "the transfer could not run: there is no connection to the server".to_string(),
            );
            return;
        };
        let mut files = Vec::new();
        // The paths of the files, in the order they are queued — the report's
        // rows come back in that order, and a row that cannot be matched to a
        // path would be a row about nothing.
        let mut paths: Vec<Vec<u8>> = Vec::new();
        let mut direction = RunDirection::Upload;
        for copy in copies {
            let (local, remote, way) = match (&copy.source, &copy.destination) {
                (Place::Local(local), Place::Remote(remote)) => {
                    (local.clone(), remote.clone(), RunDirection::Upload)
                }
                (Place::Remote(remote), Place::Local(local)) => {
                    (local.clone(), remote.clone(), RunDirection::Download)
                }
                _ => {
                    report.failures.push(format!(
                        "{}: two remote sides are not supported",
                        display_path(&copy.path)
                    ));
                    continue;
                }
            };
            direction = way;
            files.push(TransferFile {
                local,
                remote,
                size: copy.size,
                mtime: copy.mtime,
            });
            paths.push(copy.path.clone());
        }
        if files.is_empty() {
            return;
        }
        let request = TransferRequest {
            session: self.alias.clone(),
            target: self.target.clone(),
            direction,
            files,
            trees: Vec::new(),
            verify: emuterra_transfer::verify::Verifier::from_settings(runner.settings()).level(),
        };
        let runner = self.runner.as_mut().expect("the runner is there");
        let transfer_report = runner.run(&request);
        for (index, file) in transfer_report.files.iter().enumerate() {
            let name = paths
                .get(index)
                .map(|path| display_path(path))
                .unwrap_or_else(|| file.name.clone());
            match &file.outcome {
                crate::transfer::Outcome::Done => report.copied.push(name),
                crate::transfer::Outcome::Failed(reason) => {
                    report.failures.push(format!("{name}: {reason}"))
                }
                crate::transfer::Outcome::Cancelled => {
                    report.failures.push(format!("{name}: it was cancelled"))
                }
            }
        }
        report.notes.extend(transfer_report.notes);
    }
}

/// The **remote side** of a sync — a folder on a server and the runner.
///
/// ## What it is
///
/// The core's [`Sync`] with the **runner** of the server's side, and nothing
/// else: the comparison is the transfer crate's, the plan is its plan, and the
/// bytes move through the **same engine** `emt put` and `emt get`
/// use — the chunking, the verification and the atomic replace included.
///
/// ## Why it is a type of its own
///
/// Because a front end that wants to reach a server must not name the SFTP
/// crate's types: the window's panel and the command line's `emt sync`
/// share **one** implementation, and the window's panel must
/// be able to hold a sync that is **over the server** without knowing what a
/// server's stream is.
///
/// ## Where the work happens
///
/// **Not** on the event loop: the comparison walks two trees and the run moves
/// bytes, and both are the network's. A caller that holds this type on a
/// thread of its own asks it questions and reads the answers later.
pub struct RemoteSync {
    /// The core's sync — the comparison, the plan and the run.
    sync: Sync,
}

impl RemoteSync {
    /// A sync with a server on one of its sides.
    ///
    /// The **runner** is the engine's own: the client the bytes move with and
    /// the runtime that drives it are the runner's, and a second connection
    /// for a listing would be a second authentication for one operation.
    pub fn new(runner: TransferRunner<SftpStream>, algo: ChecksumAlgo) -> RemoteSync {
        RemoteSync {
            sync: Sync::new(algo).with_runner(runner),
        }
    }

    /// The **plan** of a comparison — and nothing written.
    ///
    /// The **source** is the truth and the **destination** is what is made to
    /// match it, and the removals are in the plan only when `delete` says so.
    pub fn compare_plan(
        &self,
        source: &Folder,
        destination: &Folder,
        checksum: bool,
        delete: bool,
    ) -> Result<SyncPlan, SyncError> {
        Ok(self
            .sync
            .compare(source, destination, checksum, delete)?
            .plan)
    }

    /// Carries the plan out.
    pub fn run(
        &mut self,
        source: &Folder,
        destination: &Folder,
        options: &SyncOptions,
    ) -> Result<SyncReport, SyncError> {
        self.sync.run(source, destination, options)
    }

    /// The bytes of a file **inside** a folder — on either side.
    ///
    /// The **limit** is the bound of the comparison, and a file that is above
    /// it is refused **without being read**.
    pub fn read(&self, folder: &Folder, path: &[u8], limit: u64) -> Result<Vec<u8>, SyncError> {
        self.sync.read_in(folder, path, limit)
    }
}

/// One file the plan copies.
#[derive(Debug, Clone)]
struct FileCopy {
    /// The path, relative to the root of the source.
    path: Vec<u8>,
    /// Where the bytes are.
    source: Place,
    /// Where the bytes go.
    destination: Place,
    /// How many bytes there are.
    size: u64,
    /// The source's modification time, in seconds.
    mtime: u64,
}

/// The differences of two trees, with the **size** checked as well.
///
/// The comparison's criteria are one at a time, and a sync has to notice a
/// file that grew even when somebody touched its time back — so a pair the
/// comparison called *the same* is checked once more for its size.
fn differences(left: &Tree, right: &Tree, by: By) -> Vec<Difference> {
    let mut differences = compare(left, right, by);
    for difference in &mut differences {
        if let Difference::Same { path } = difference {
            let path = path.clone();
            let (Some(l), Some(r)) = (left.get(&path), right.get(&path)) else {
                continue;
            };
            if l.size != r.size {
                *difference = Difference::Size {
                    path,
                    left: l.size,
                    right: r.size,
                };
            }
        }
    }
    differences
}

/// Takes out of `removals` what the source holds although the two trees do
/// not show it.
///
/// What the walk left out (a link, a refused name) stays on the destination
/// with everything below it. With `folds_case`, a disk that does not tell
/// names apart by case, a path the source holds in another case names the very
/// file that was just copied.
fn keep_what_the_source_holds(removals: &mut Vec<RemovalAction>, source: &Walk, folds_case: bool) {
    removals.retain(|removal| !is_at_or_below(&removal.path, &source.left_out));
    if folds_case {
        let held: BTreeSet<Vec<u8>> = source.nodes.keys().map(|path| fold_case(path)).collect();
        let left_out: BTreeSet<Vec<u8>> =
            source.left_out.iter().map(|path| fold_case(path)).collect();
        removals.retain(|removal| {
            let path = fold_case(&removal.path);
            !held.contains(&path) && !is_at_or_below(&path, &left_out)
        });
    }
}

/// Whether `path` is one of `held`, or lies below one of them.
fn is_at_or_below(path: &[u8], held: &BTreeSet<Vec<u8>>) -> bool {
    held.contains(path)
        || path
            .iter()
            .enumerate()
            .any(|(at, byte)| *byte == b'/' && held.contains(&path[..at]))
}

/// A path with the case of its names taken away.
fn fold_case(path: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(path).to_lowercase().into_bytes()
}

/// The path of a thing, as a person reads it.
fn display_path(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// The place of a thing on the destination side — or `None` when the path
/// would leave the folder.
///
/// The relative path is built from the **names of the walk**, and every name
/// of a listing is checked to be a single safe component (see
/// [`is_safe_component`]). The check is **repeated here**, because this is
/// the place where a path is **joined** under a root: a path with a `..` in
/// it would take the copy out of the folder the person named, and a path
/// with a separator in it would make a folder of it.
fn destination_place(destination: &Folder, path: &[u8]) -> Option<Place> {
    match destination {
        Folder::Local(root) => {
            let relative = relative_local_path(path, NameTarget::ThisMachine)?;
            Some(Place::Local(root.join(relative)))
        }
        Folder::Remote(root) => {
            relative_path(path)?;
            Some(Place::Remote(join_remote(root, path)))
        }
    }
}

/// A relative path to be **written on this machine**: every piece must be one
/// safe component **and** a name the local file system can hold. A name from a
/// server may carry `C:x` (a drive-relative path), `a:b` (an alternate data
/// stream), a device name or a trailing dot; the one shared rule is
/// `emuterra_sshfs::local_name_problem`.
fn relative_local_path(path: &[u8], target: NameTarget) -> Option<PathBuf> {
    for part in path.split(|byte| *byte == b'/') {
        if !part.is_empty() && local_name_problem(part, target).is_some() {
            return None;
        }
    }
    relative_path(path)
}

/// A relative path, as a path of this machine — or `None` when a piece of it
/// is not a name.
fn relative_path(path: &[u8]) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.split(|byte| *byte == b'/') {
        if part.is_empty() {
            continue;
        }
        if !is_safe_component(part) {
            return None;
        }
        out.push(os_string(part));
    }
    Some(out)
}

/// Whether a name may be used as **one component** of a path.
///
/// The rules are the ones a path has on the machine the name will be used
/// on:
///
/// * a name is never empty, never `.` and never `..` — the two of them mean
///   "here" and "the folder above", and a **server** is not this program and
///   may send either;
/// * a name never holds a **separator** — `/` on every machine, and `\` on
///   Windows, where it is a separator too;
/// * a name never holds a **NUL**, which no path can carry.
///
/// The `\` is refused **only on Windows**, because on Unix it is an ordinary
/// character of an ordinary name and refusing it would refuse a file that is
/// really there.
fn is_safe_component(name: &[u8]) -> bool {
    if name.is_empty() || name == b"." || name == b".." {
        return false;
    }
    if name.contains(&b'/') || name.contains(&0) {
        return false;
    }
    if cfg!(windows) && name.contains(&b'\\') {
        return false;
    }
    true
}

/// The sentence a refused name gets.
///
/// It **names** the name and the reason, because a server that sends one is
/// a server a person has to know about.
fn refused_name(name: &[u8], reason: &str) -> String {
    format!(
        "the name {} was refused: {reason}",
        String::from_utf8_lossy(name)
    )
}

/// A piece of a name, as a name of this machine.
fn os_string(bytes: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(bytes.to_vec())
    }
    #[cfg(not(unix))]
    {
        OsString::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// A remote path and a relative path, joined.
fn join_remote(root: &RemotePath, path: &[u8]) -> RemotePath {
    let mut bytes = root.as_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(path);
    RemotePath::new(bytes)
}

/// Copies a file on this machine, and keeps its time.
fn copy_local(source: &Place, destination: &Place, root: Option<&Path>) -> Result<(), SyncError> {
    let (Place::Local(source), Place::Local(destination)) = (source, destination) else {
        return Err(SyncError::Local(
            "the copy is not between two folders of this machine".to_string(),
        ));
    };
    if let Some(root) = root {
        emuterra_fsutil::check_no_link_below(root, destination)
            .map_err(|error| SyncError::Local(format!("{}: {error}", destination.display())))?;
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| SyncError::Local(format!("{}: {error}", parent.display())))?;
        if let Some(root) = root {
            emuterra_fsutil::check_no_link_below(root, destination)
                .map_err(|error| SyncError::Local(format!("{}: {error}", destination.display())))?;
        }
    }
    let mut input = std::fs::File::open(source)
        .map_err(|error| SyncError::Local(format!("{}: {error}", source.display())))?;
    let mut output = emuterra_fsutil::open_write_no_follow(destination, true, true)
        .map_err(|error| SyncError::Local(format!("{}: {error}", destination.display())))?;
    std::io::copy(&mut input, &mut output)
        .map_err(|error| SyncError::Local(format!("{}: {error}", destination.display())))?;
    // The **time** (and permission) travels with the file: a copy whose time
    // is the copy's own would be copied again by the next sync.
    if let Ok(metadata) = std::fs::metadata(source) {
        let _ = output.set_permissions(metadata.permissions());
        if let Ok(modified) = metadata.modified() {
            let _ = output.set_modified(modified);
        }
    }
    Ok(())
}

/// Whether the **destination holds the source** — the destination is the
/// source's own folder, or a folder above it.
///
/// The check is **lexical** — the two paths are normalised (`.` and `..` are
/// resolved) and compared — and not a walk of the file system: the refusal
/// has to happen **before** anything is read, and a path that does not exist
/// yet (the destination usually does not) cannot be canonicalised.
///
/// One side on a server and the other on this machine is **never** a case of
/// this: a server's folder cannot hold a folder of this machine, and the
/// other way round.
pub fn destination_holds_source(source: &Folder, destination: &Folder) -> bool {
    match (source, destination) {
        (Folder::Local(source), Folder::Local(destination)) => path_holds(destination, source),
        (Folder::Remote(source), Folder::Remote(destination)) => remote_holds(destination, source),
        _ => false,
    }
}

/// Whether the folder holds the other one — the other one is it, or is
/// under it.
fn path_holds(folder: &Path, other: &Path) -> bool {
    let folder = normalize(folder);
    let other = normalize(other);
    if folder == other {
        return true;
    }
    // `Path::starts_with` compares **components**, so `/srv/data` does not
    // hold `/srv/database` — a prefix of the bytes would.
    other.starts_with(&folder)
}

/// The path with its `.` and `..` resolved.
///
/// Lexical and not a canonicalisation: the path does not have to exist, and
/// a symlink in the middle of it must not turn the comparison into a walk of
/// the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether the remote folder holds the other one.
fn remote_holds(folder: &RemotePath, other: &RemotePath) -> bool {
    let folder = folder.as_bytes();
    let other = other.as_bytes();
    if folder == other {
        return true;
    }
    // The separator matters: `/srv/data` does not hold `/srv/database`.
    let mut prefix = folder.to_vec();
    if !prefix.ends_with(b"/") {
        prefix.push(b'/');
    }
    other.starts_with(&prefix)
}

/// The failure of a listing.
///
/// The **root** of the source that is not there is a **fault** and not a
/// remote failure: the source does not exist, and the answer has to be the
/// same one the local side gives — "the source is not there" — and not "the
/// server failed".
fn listing_error(
    error: &emuterra_sshfs::SftpError,
    missing_is_fault: bool,
    root: &RemotePath,
) -> SyncError {
    if missing_is_fault {
        if let emuterra_sshfs::SftpError::Status {
            code: emuterra_sshfs::StatusCode::NoSuchFile,
            ..
        } = error
        {
            return SyncError::SourceMissing {
                path: root.to_string(),
            };
        }
    }
    SyncError::Remote(error.to_string())
}

/// Walks a folder of this machine.
fn walk_local(root: &Path, checksum: bool, algo: ChecksumAlgo) -> Result<Walk, SyncError> {
    let mut walk = Walk::default();
    if !root.exists() {
        return Ok(walk);
    }
    walk_local_directory(root, &mut Vec::new(), &mut walk, checksum, algo)?;
    Ok(walk)
}

/// Walks one directory of this machine.
fn walk_local_directory(
    root: &Path,
    prefix: &mut Vec<u8>,
    walk: &mut Walk,
    checksum: bool,
    algo: ChecksumAlgo,
) -> Result<(), SyncError> {
    let entries = std::fs::read_dir(root)
        .map_err(|error| SyncError::Local(format!("{}: {error}", root.display())))?;
    let mut names: Vec<(Vec<u8>, PathBuf)> = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| SyncError::Local(format!("{}: {error}", root.display())))?;
        let name = entry.file_name();
        names.push((
            os_string(name.as_encoded_bytes())
                .as_encoded_bytes()
                .to_vec(),
            entry.path(),
        ));
    }
    names.sort();
    for (name, path) in names {
        // A name of the file system is safe by construction — it cannot hold
        // a separator and it cannot be `.` or `..` — and the check is made
        // anyway, because the **relative path** of this walk is joined under
        // the destination's root and a piece that is not a name would take
        // the copy out of it.
        if !is_safe_component(&name) {
            walk.notes
                .push(refused_name(&name, "it is not a name of a file"));
            walk.left_out.insert(relative_of(prefix, &name));
            continue;
        }
        let relative = relative_of(prefix, &name);
        // A **symbolic link** is not copied: a link is followed by the file
        // system on one side and by nothing on the other, and a sync that
        // followed one would copy a tree that may loop.
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| SyncError::Local(format!("{}: {error}", path.display())))?;
        if metadata.file_type().is_symlink() {
            walk.skipped_links.push(display_path(&relative));
            walk.left_out.insert(relative);
            continue;
        }
        if metadata.is_dir() {
            // A **directory's time is not compared**: it changes whenever
            // anything is written into it, so two folders that hold the same
            // files would differ by the time of every folder in them.
            walk.nodes.insert(relative.clone(), Node::directory(0));
            walk.places
                .insert(relative.clone(), Place::Local(path.clone()));
            prefix.extend_from_slice(&name);
            prefix.push(b'/');
            walk_local_directory(&path, prefix, walk, checksum, algo)?;
            prefix.pop();
            prefix.truncate(prefix.len() - name.len());
        } else {
            let mut node = Node::file(metadata.len(), mtime_seconds(&metadata));
            if checksum {
                if let Some(hash) = hash_local(&path, algo) {
                    node = node.with_hash(hash);
                }
            }
            walk.nodes.insert(relative.clone(), node);
            walk.places.insert(relative, Place::Local(path));
        }
    }
    Ok(())
}

/// The path of `name` inside the folder the walk is at (`prefix`).
fn relative_of(prefix: &[u8], name: &[u8]) -> Vec<u8> {
    let mut bytes = prefix.to_vec();
    if !bytes.is_empty() && !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(name);
    bytes
}

/// The modification time of a file, in seconds since the epoch.
fn mtime_seconds(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_secs() as i64)
        .unwrap_or(0)
}

/// The hash of a file of this machine — the digest, in hex.
fn hash_local(path: &Path, algo: ChecksumAlgo) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = std::io::BufReader::new(file);
    let mut hasher = Hasher::new(algo);
    let mut buffer = vec![0u8; READ_BUFFER];
    loop {
        let read = std::io::Read::read(&mut reader, &mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hasher.finish().hex().as_bytes().to_vec())
}

/// What a walk of a server's folder needs — the four things every directory
/// of the walk needs.
///
/// It is a **struct** and not four more arguments: the walk of a directory
/// has a caller (the root), a place to put what it finds, the path it is at
/// and the four facts of the walk itself, and eight arguments is one too
/// many for a function whose job is to read a folder.
struct RemoteWalk<'a> {
    /// When the walk began: the wall-clock budget counts from here.
    started: std::time::Instant,
    /// The client — the runner's own.
    client: &'a SftpClient<SftpStream>,
    /// The runtime that drives it.
    runtime: &'a Arc<tokio::runtime::Runtime>,
    /// Whether the content is compared and not only the size and the time.
    checksum: bool,
    /// The algorithm the checksums are taken with.
    algo: ChecksumAlgo,
    /// Whether a **missing** folder is a fault.
    ///
    /// It is the **root** that is missing that matters: the **source** that
    /// is not there is a fault and the **destination** that is not there yet
    /// is normal — the sync makes it.
    missing_is_fault: bool,
}

/// Walks a folder of the server.
fn walk_remote(
    root: &RemotePath,
    client: &SftpClient<SftpStream>,
    runtime: &Arc<tokio::runtime::Runtime>,
    checksum: bool,
    algo: ChecksumAlgo,
    missing_is_fault: bool,
) -> Result<Walk, SyncError> {
    let mut walk = Walk::default();
    let context = RemoteWalk {
        started: std::time::Instant::now(),
        client,
        runtime,
        checksum,
        algo,
        missing_is_fault,
    };
    walk_remote_directory(root, &mut Vec::new(), &mut walk, &context)?;
    Ok(walk)
}

/// Most entries one remote walk may collect.
const REMOTE_WALK_MAX_ENTRIES: usize = 1_000_000;
/// Deepest level one remote walk may descend to.
const REMOTE_WALK_MAX_DEPTH: usize = 64;
/// Longest one remote walk may take.
const REMOTE_WALK_MAX_TIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Walks one directory of the server.
fn walk_remote_directory(
    root: &RemotePath,
    prefix: &mut Vec<u8>,
    walk: &mut Walk,
    context: &RemoteWalk<'_>,
) -> Result<(), SyncError> {
    // The walk stops with an **error** (never a silent truncation: a
    // half-read source makes a `--delete` destroy the destination) at a total
    // bound of entries, depth and time.
    if walk.nodes.len() >= REMOTE_WALK_MAX_ENTRIES
        || prefix.iter().filter(|byte| **byte == b'/').count() >= REMOTE_WALK_MAX_DEPTH
        || context.started.elapsed() >= REMOTE_WALK_MAX_TIME
    {
        return Err(SyncError::Remote(format!(
            "the folder is too large to walk: more than {REMOTE_WALK_MAX_ENTRIES} entries,              {REMOTE_WALK_MAX_DEPTH} levels or {} minutes",
            REMOTE_WALK_MAX_TIME.as_secs() / 60
        )));
    }
    let entries = context
        .runtime
        .block_on(context.client.listdir(root))
        .map_err(|error| listing_error(&error, context.missing_is_fault, root))?;
    let mut names: Vec<(Vec<u8>, emuterra_sshfs::NameEntry)> = entries
        .into_iter()
        .map(|entry| (entry.name.as_bytes().to_vec(), entry))
        .collect();
    names.sort_by(|left, right| left.0.cmp(&right.0));
    for (name, entry) in names {
        // **A name of a server is not trusted.** It is bytes, it comes from
        // the other end, and a name with a separator in it — or a name of
        // `..` — would take the copy **out of the folder the person named**
        // when the relative path is joined under the destination's root. So
        // every name is checked to be **one safe component** before it is
        // used, and a name that is not one is **refused** — with a note, and
        // the rest of the folder is still walked.
        if !is_safe_component(&name) {
            walk.notes
                .push(refused_name(&name, "it is not a name of a file"));
            walk.left_out.insert(relative_of(prefix, &name));
            continue;
        }
        let relative = relative_of(prefix, &name);
        let permissions = entry.attrs.permissions.unwrap_or(0);
        let kind = kind_of(permissions);
        let path = join_remote(root, &name);
        if kind == EntryKind::Symlink {
            // A symbolic link is not copied — the same rule the local side has.
            walk.skipped_links.push(display_path(&relative));
            walk.left_out.insert(relative);
            continue;
        }
        if kind == EntryKind::Directory {
            // The same rule as the local side: a directory's time is not
            // compared.
            walk.nodes.insert(relative.clone(), Node::directory(0));
            walk.places
                .insert(relative.clone(), Place::Remote(path.clone()));
            prefix.extend_from_slice(&name);
            prefix.push(b'/');
            walk_remote_directory(&path, prefix, walk, context)?;
            prefix.pop();
            prefix.truncate(prefix.len() - name.len());
        } else {
            let mut node = Node::file(
                entry.attrs.size.unwrap_or(0),
                i64::from(entry.attrs.mtime.unwrap_or(0)),
            );
            if context.checksum {
                if let Some(hash) =
                    hash_remote(&path, context.client, context.runtime, context.algo)
                {
                    node = node.with_hash(hash);
                }
            }
            walk.nodes.insert(relative.clone(), node);
            walk.places.insert(relative, Place::Remote(path));
        }
    }
    Ok(())
}

/// Makes a directory on the server — and **does not fail** when it is there.
///
/// The destination of a sync is very often a folder that is already there,
/// and a command that refused to start because of it would refuse the
/// ordinary case.
fn make_remote_directory(
    path: &RemotePath,
    client: &SftpClient<SftpStream>,
    runtime: &Arc<tokio::runtime::Runtime>,
) -> Result<(), SyncError> {
    if let Ok(attributes) = runtime.block_on(client.stat(path)) {
        if attributes.permissions.unwrap_or(0) & 0o170_000 == 0o040_000 {
            return Ok(());
        }
    }
    runtime
        .block_on(client.mkdir(path, &Attrs::empty()))
        .map_err(|error| SyncError::Remote(error.to_string()))
}

/// The kind of a thing, from the type bits of its mode.
fn kind_of(permissions: u32) -> EntryKind {
    match permissions & 0o170_000 {
        0o040_000 => EntryKind::Directory,
        0o120_000 => EntryKind::Symlink,
        0o100_000 => EntryKind::File,
        _ => EntryKind::Other,
    }
}

/// The hash of a file of the server — the digest, in hex.
///
/// The file is read **in chunks** and the hasher is updated with every
/// chunk: **the whole file is never in memory**. The digest of a file of
/// any size costs one buffer, and a file of a size nobody would want in
/// memory is still hashed.
///
/// It is the reason this function does not go through [`read_remote`]: that
/// one answers with the **bytes** and so it has to hold them all.
fn hash_remote(
    path: &RemotePath,
    client: &SftpClient<SftpStream>,
    runtime: &Arc<tokio::runtime::Runtime>,
    algo: ChecksumAlgo,
) -> Option<Vec<u8>> {
    let handle = runtime
        .block_on(client.open(path, OpenFlags::new(OpenFlags::READ), &Attrs::empty()))
        .ok()?;
    let mut hasher = Hasher::new(algo);
    let mut offset = 0u64;
    loop {
        let chunk = runtime
            .block_on(client.read(&handle, offset, READ_BUFFER))
            .ok()?;
        if chunk.is_empty() {
            break;
        }
        hasher.update(&chunk);
        offset += chunk.len() as u64;
    }
    let _ = runtime.block_on(client.close(&handle));
    Some(hasher.finish().hex().as_bytes().to_vec())
}

/// A file that is read in **bounded** pieces.
///
/// It is a **trait** so that the rule of the bound can be checked against a
/// reader that yields an endless stream and that **records the size of every
/// request**. The fixture server serves **real files**, and a real file
/// cannot grow between the size that was asked for and the read that follows
/// it — so the cases the rule exists for (a missing size and a stale one)
/// are checked here, where the reader is the test's own.
pub trait BoundedReader {
    /// The size of the file, when it is known.
    ///
    /// `None` is the **missing** case: the server did not say, and the read
    /// has to be bounded without it.
    fn size(&self) -> Option<u64>;

    /// The file is opened for reading.
    fn open(&mut self) -> Result<(), String>;

    /// The next piece of the file — **at most** `request` bytes.
    ///
    /// An empty answer is the end of the file.
    fn read_at(&mut self, offset: u64, request: usize) -> Result<Vec<u8>, String>;

    /// The file is closed.
    ///
    /// It is called on **every** path out of the read — the refusal as well
    /// as the end — so a handle is never left open.
    fn close(&mut self);
}

/// The size of the next read: the **remaining allowance** and **one probe
/// byte**.
///
/// The probe byte is what detects the overflow: a file that grew after the
/// size was asked for is one byte over the allowance, and the read asks for
/// exactly that byte — so the reader never asks for more than it may keep
/// and never buffers more than the bound and a byte.
///
/// The request is also capped at [`READ_BUFFER`], so a read is never a
/// request for a whole file.
pub fn read_request_size(remaining: u64) -> usize {
    remaining.saturating_add(1).min(READ_BUFFER as u64) as usize
}

/// The bytes of a file — and **not more than the limit**.
///
/// Three rules, and each one is a decision:
///
/// * **The size is asked for first.** A file that is over the bound is
///   refused **without being read** — one round trip and no memory — and the
///   file is not even opened.
/// * **The read asks for the remaining allowance and one probe byte.** A
///   reader never asks for more than it may keep, so a file whose size was
///   **missing** or **stale** cannot fill the buffer: the refusal comes as
///   soon as the probe byte proves the file is over the bound, and **before**
///   the bytes over the bound are appended.
/// * **The file is closed on every path** — the refusal as well as the end.
pub fn read_bounded<R: BoundedReader>(reader: &mut R, limit: u64) -> Result<Vec<u8>, SyncError> {
    // The **size first**: the fast refusal, and the file is not opened.
    if let Some(size) = reader.size() {
        if size > limit {
            return Err(SyncError::TooLarge { size, limit });
        }
    }
    reader.open().map_err(SyncError::Remote)?;
    let mut bytes: Vec<u8> = Vec::new();
    let mut offset = 0u64;
    loop {
        let remaining = limit.saturating_sub(bytes.len() as u64);
        let request = read_request_size(remaining);
        let chunk = match reader.read_at(offset, request) {
            Ok(chunk) => chunk,
            Err(detail) => {
                reader.close();
                return Err(SyncError::Remote(detail));
            }
        };
        if chunk.is_empty() {
            break;
        }
        if bytes.len() as u64 + chunk.len() as u64 > limit {
            // **Before** the bytes are appended: the buffer never holds more
            // than the bound, and the stream was consumed at most the bound
            // and a byte.
            let size = bytes.len() as u64 + chunk.len() as u64;
            reader.close();
            return Err(SyncError::TooLarge { size, limit });
        }
        bytes.extend_from_slice(&chunk);
        offset += chunk.len() as u64;
    }
    reader.close();
    Ok(bytes)
}

/// A file of the server, as a [`BoundedReader`].
struct SftpReader<'a> {
    /// The client the file is read through.
    client: &'a SftpClient<SftpStream>,
    /// The runtime the client is driven on.
    runtime: &'a Arc<tokio::runtime::Runtime>,
    /// The path of the file.
    path: RemotePath,
    /// The handle of the open file — `None` before it is opened and after it
    /// is closed.
    ///
    /// It is an **opaque** handle: the bytes the server sent, kept as they
    /// are.
    handle: Option<emuterra_sshfs::Handle>,
}

impl<'a> SftpReader<'a> {
    /// The reader of a file — it opens **nothing** yet.
    ///
    /// The file is opened by [`BoundedReader::open`], and that is **after**
    /// the size was asked for: an oversized file costs one round trip (the
    /// `STAT`) and is never opened.
    fn new(
        client: &'a SftpClient<SftpStream>,
        runtime: &'a Arc<tokio::runtime::Runtime>,
        path: &RemotePath,
    ) -> Self {
        Self {
            client,
            runtime,
            path: path.clone(),
            handle: None,
        }
    }
}

impl BoundedReader for SftpReader<'_> {
    fn size(&self) -> Option<u64> {
        self.runtime
            .block_on(self.client.stat(&self.path))
            .ok()
            .and_then(|attributes| attributes.size)
    }

    fn open(&mut self) -> Result<(), String> {
        if self.handle.is_some() {
            return Ok(());
        }
        let handle = self
            .runtime
            .block_on(self.client.open(
                &self.path,
                OpenFlags::new(OpenFlags::READ),
                &Attrs::empty(),
            ))
            .map_err(|error| error.to_string())?;
        self.handle = Some(handle);
        Ok(())
    }

    fn read_at(&mut self, offset: u64, request: usize) -> Result<Vec<u8>, String> {
        let handle = self
            .handle
            .as_ref()
            .ok_or_else(|| "the file is closed".to_string())?;
        self.runtime
            .block_on(self.client.read(handle, offset, request))
            .map_err(|error| error.to_string())
    }

    fn close(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = self.runtime.block_on(self.client.close(&handle));
        }
    }
}

/// The bytes of a file of the server — and **not more than the limit**.
///
/// The bound is the rule of [`read_bounded`]: the **size is asked for
/// first** (an oversized file is refused without being read), the read asks
/// for the **remaining allowance and one probe byte**, and the file is
/// closed on every path.
pub fn read_remote(
    path: &RemotePath,
    client: &SftpClient<SftpStream>,
    runtime: &Arc<tokio::runtime::Runtime>,
    limit: u64,
) -> Result<Vec<u8>, SyncError> {
    let mut reader = SftpReader::new(client, runtime, path);
    read_bounded(&mut reader, limit)
}

/// The bytes of a file of this machine — and **not more than the limit**.
///
/// The **size is asked for first**: a file that is over the bound is refused
/// **without being read**, so an oversized file costs no memory at all.
///
/// The file itself is then **streamed**: at most `limit + 1` bytes are read
/// from it, and the byte over the bound is the refusal — so a file that grew
/// after the size was asked for cannot fill the buffer.
pub fn read_local(path: &Path, limit: u64) -> Result<Vec<u8>, SyncError> {
    if let Ok(metadata) = std::fs::metadata(path) {
        if metadata.len() > limit {
            return Err(SyncError::TooLarge {
                size: metadata.len(),
                limit,
            });
        }
    }
    let file = std::fs::File::open(path)
        .map_err(|error| SyncError::Local(format!("{}: {error}", path.display())))?;
    let reader = std::io::BufReader::new(file);
    let mut bytes: Vec<u8> = Vec::new();
    // **At most `limit + 1` bytes** are read from the file: the byte over
    // the bound is the proof that the file is too big, and it is the last
    // byte that is read.
    {
        use std::io::Read;
        let mut limited = reader.take(limit.saturating_add(1));
        limited
            .read_to_end(&mut bytes)
            .map_err(|error| SyncError::Local(format!("{}: {error}", path.display())))?;
    }
    if bytes.len() as u64 > limit {
        return Err(SyncError::TooLarge {
            size: bytes.len() as u64,
            limit,
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    //! The rules of the module, as tests.
    //!
    //! They are **unit** tests because the rules are about **paths**: a name
    //! that is not a name is refused, and a relative path that would leave
    //! the folder is never made into a place. The fixture server cannot
    //! produce such a name — it serves **real files**, and no file system
    //! holds a name with a separator in it — so the rule is checked here,
    //! where the names are the input.

    use super::*;
    use emuterra_transfer::compare::Side;

    /// The destination that **holds the source** is the one that is refused.
    ///
    /// The check is lexical and it is a **pure** function, so it is checked
    /// here: the paths are the input, and a path that does not exist (the
    /// destination usually does not) cannot be canonicalised.
    #[test]
    fn the_destination_that_holds_the_source_is_the_one_that_is_refused() {
        let source = Folder::Local(PathBuf::from("/srv/data/child"));
        // The destination is the **parent** of the source: it holds it.
        assert!(destination_holds_source(
            &source,
            &Folder::Local(PathBuf::from("/srv/data"))
        ));
        // The destination **is** the source.
        assert!(destination_holds_source(
            &source,
            &Folder::Local(PathBuf::from("/srv/data/child"))
        ));
        // A **sibling** holds nothing of the source.
        assert!(!destination_holds_source(
            &source,
            &Folder::Local(PathBuf::from("/srv/other"))
        ));
        // A name that **starts** with the name of the destination is not
        // inside it: `/srv/data` does not hold `/srv/database`.
        assert!(!destination_holds_source(
            &Folder::Local(PathBuf::from("/srv/database")),
            &Folder::Local(PathBuf::from("/srv/data"))
        ));
        // The `..` and the `.` are resolved before the comparison.
        assert!(destination_holds_source(
            &Folder::Local(PathBuf::from("/srv/data/child")),
            &Folder::Local(PathBuf::from("/srv/data/other/.."))
        ));
        // One side on a server and the other here: the server's folder cannot
        // hold a folder of this machine.
        assert!(!destination_holds_source(
            &source,
            &Folder::Remote(RemotePath::from_text("/srv/data"))
        ));
    }

    /// The remote folders are compared by their **bytes**.
    #[test]
    fn a_remote_folder_holds_the_folder_under_it() {
        assert!(destination_holds_source(
            &Folder::Remote(RemotePath::from_text("/srv/data/child")),
            &Folder::Remote(RemotePath::from_text("/srv/data"))
        ));
        assert!(!destination_holds_source(
            &Folder::Remote(RemotePath::from_text("/srv/data/child")),
            &Folder::Remote(RemotePath::from_text("/srv/database"))
        ));
    }

    /// A name is one component of a path and nothing else.
    #[test]
    fn a_name_that_is_not_a_name_is_refused() {
        assert!(is_safe_component(b"app.log"));
        assert!(
            is_safe_component(b"caf\xFF-1.log"),
            "a bad byte is still a name"
        );
        // The two of them mean "here" and "the folder above".
        assert!(!is_safe_component(b""));
        assert!(!is_safe_component(b"."));
        assert!(!is_safe_component(b".."));
        // A separator would make a folder of the name.
        assert!(!is_safe_component(b"a/b"));
        assert!(!is_safe_component(b"/etc/passwd"));
        // A NUL is in no path.
        assert!(!is_safe_component(b"a\0b"));
    }

    /// A name a Windows machine cannot hold never becomes a local
    /// path, whatever platform the test runs on.
    #[test]
    fn a_windows_hostile_name_never_becomes_a_local_path() {
        for name in [
            "C:evil.txt",
            "a:b",
            "x.txt:stream",
            "NUL",
            "CON.txt",
            "name.",
            "name ",
            "a\\b",
            "a*b",
            "..",
            "a/../b",
        ] {
            assert!(
                relative_local_path(name.as_bytes(), NameTarget::Windows).is_none(),
                "{name} must be refused"
            );
        }
        assert!(relative_local_path(b"dir/app.log", NameTarget::Windows).is_some());
    }

    /// The `\` is a separator **on Windows** and an ordinary character
    /// everywhere else.
    #[cfg(windows)]
    #[test]
    fn a_backslash_is_refused_on_windows() {
        assert!(!is_safe_component(b"a\\b"));
    }

    #[cfg(not(windows))]
    #[test]
    fn a_backslash_is_an_ordinary_character_on_unix() {
        assert!(is_safe_component(b"a\\b"));
    }

    /// A relative path that would leave the folder never becomes a place.
    #[test]
    fn a_traversal_never_becomes_a_place() {
        let root = Folder::Local(PathBuf::from("/tmp/destination"));
        assert!(
            destination_place(&root, b"../escaped").is_none(),
            "a path that climbs out of the folder is refused"
        );
        assert!(
            destination_place(&root, b"sub/../../escaped").is_none(),
            "a path that climbs out of the folder is refused"
        );
        assert!(
            destination_place(&root, b"a/b").is_some(),
            "an ordinary path is a place"
        );
    }

    /// The refusal is a **note**, and it names the name and the reason.
    #[test]
    fn a_refused_name_is_a_note_that_names_it() {
        let note = refused_name(b"../escaped", "it is not a name of a file");
        assert!(note.contains(".."), "the note names the name: {note}");
        assert!(
            note.contains("not a name of a file"),
            "the note names the reason: {note}"
        );
    }

    /// A reader that yields an **endless** stream and records every request.
    ///
    /// It is the reader the fixture server cannot be: it serves real files,
    /// and a real file cannot grow between the size that was asked for and
    /// the read that follows it. This one can — and it says how much was
    /// asked for every time.
    struct Endless {
        /// The size the server would report — `None` is the **missing**
        /// case, and a small one is the **stale** case.
        reported: Option<u64>,
        /// The size of every request that was made.
        requests: Vec<usize>,
        /// Whether the file was closed.
        closed: bool,
    }

    impl Endless {
        /// A reader whose size is **missing**.
        fn missing() -> Self {
            Self {
                reported: None,
                requests: Vec::new(),
                closed: false,
            }
        }

        /// A reader whose size is **stale**: it says ten bytes and the file
        /// is endless.
        fn stale() -> Self {
            Self {
                reported: Some(10),
                requests: Vec::new(),
                closed: false,
            }
        }
    }

    impl BoundedReader for Endless {
        fn size(&self) -> Option<u64> {
            self.reported
        }

        fn open(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn read_at(&mut self, _offset: u64, request: usize) -> Result<Vec<u8>, String> {
            self.requests.push(request);
            // The stream never ends: it always gives what was asked for.
            Ok(vec![b'x'; request])
        }

        fn close(&mut self) {
            self.closed = true;
        }
    }

    /// The size of the next read is the **remaining allowance and a probe
    /// byte** — and never more than one buffer.
    #[test]
    fn a_read_asks_for_the_remaining_allowance_and_one_probe_byte() {
        assert_eq!(read_request_size(0), 1, "the probe byte");
        assert_eq!(read_request_size(10), 11);
        assert_eq!(read_request_size(1_000), 1_001);
        assert_eq!(
            read_request_size(READ_BUFFER as u64),
            READ_BUFFER,
            "a read is never bigger than the buffer"
        );
        assert_eq!(
            read_request_size(READ_BUFFER as u64 + 10),
            READ_BUFFER,
            "a read is never bigger than the buffer"
        );
        assert_eq!(
            read_request_size(u64::MAX),
            READ_BUFFER,
            "the allowance never overflows into a huge request"
        );
    }

    /// An endless stream is refused, and **at most `limit + 1` bytes** of it
    /// are consumed.
    ///
    /// The size is **missing** here: the reader cannot refuse the file by
    /// its size, so the bound has to hold while the bytes are read.
    #[test]
    fn an_endless_stream_is_refused_after_the_bound_and_a_byte() {
        let mut reader = Endless::missing();
        let error = read_bounded(&mut reader, 1_024).expect_err("the endless stream");
        match error {
            SyncError::TooLarge { size, limit } => {
                assert_eq!(limit, 1_024);
                assert!(
                    size <= 1_025,
                    "the refusal names the size that was read: {size}"
                );
            }
            other => panic!("the file is too large: {other:?}"),
        }
        let consumed: usize = reader.requests.iter().sum();
        assert!(
            consumed <= 1_025,
            "the stream was consumed at most limit + 1 bytes: {consumed}"
        );
        assert!(
            reader.requests.iter().all(|request| *request <= 1_025),
            "no request asked for more than the allowance and a byte: {:?}",
            reader.requests
        );
        assert!(reader.closed, "the file was closed on the refusal");
    }

    /// The same, with a size that is **stale**: it says the file is small
    /// and the file is endless.
    #[test]
    fn a_stale_size_does_not_open_the_buffer() {
        let mut reader = Endless::stale();
        let error = read_bounded(&mut reader, 1_024).expect_err("the endless stream");
        match error {
            SyncError::TooLarge { limit, .. } => assert_eq!(limit, 1_024),
            other => panic!("the file is too large: {other:?}"),
        }
        let consumed: usize = reader.requests.iter().sum();
        assert!(
            consumed <= 1_025,
            "the stream was consumed at most limit + 1 bytes: {consumed}"
        );
        assert!(reader.closed, "the file was closed on the refusal");
    }

    /// A file that is **over** the bound is refused **without being read**.
    #[test]
    fn a_file_over_the_bound_is_refused_without_being_read() {
        let mut reader = Endless {
            reported: Some(4_096),
            requests: Vec::new(),
            closed: false,
        };
        let error = read_bounded(&mut reader, 1_024).expect_err("the file is too large");
        match error {
            SyncError::TooLarge { size, limit } => {
                assert_eq!(size, 4_096);
                assert_eq!(limit, 1_024);
            }
            other => panic!("the file is too large: {other:?}"),
        }
        assert!(
            reader.requests.is_empty(),
            "the file was not read: {:?}",
            reader.requests
        );
    }

    /// A reader that sends **more than it was asked for**.
    ///
    /// The server is the other end and it is not ours: a chunk that is
    /// bigger than the request must not be taken as if it were the size the
    /// reader asked for. The bound holds whatever the server sends.
    struct Greedy {
        /// How much bigger than the request every chunk is.
        extra: usize,
        /// The size of every request that was made.
        requests: Vec<usize>,
    }

    impl BoundedReader for Greedy {
        fn size(&self) -> Option<u64> {
            // The size is **missing** — the server did not say.
            None
        }

        fn open(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn read_at(&mut self, _offset: u64, request: usize) -> Result<Vec<u8>, String> {
            self.requests.push(request);
            Ok(vec![b'x'; request + self.extra])
        }

        fn close(&mut self) {}
    }

    /// A server that sends more than it was asked for does not fill the
    /// buffer.
    #[test]
    fn a_server_that_sends_more_than_it_was_asked_for_is_refused() {
        let mut reader = Greedy {
            extra: 4_096,
            requests: Vec::new(),
        };
        let error = read_bounded(&mut reader, 1_024).expect_err("the file is too large");
        match error {
            SyncError::TooLarge { size, limit } => {
                assert_eq!(limit, 1_024);
                assert!(
                    size > 1_024,
                    "the refusal names the size that the server sent: {size}"
                );
            }
            other => panic!("the file is too large: {other:?}"),
        }
        let consumed: usize = reader.requests.iter().sum();
        assert!(
            consumed <= 1_025,
            "the reader asked for at most limit + 1 bytes: {consumed}"
        );
    }

    /// A file of this machine that **never ends** is refused at the bound.
    ///
    /// `/dev/zero` is a stream that has no end: a reader that does not stop
    /// at the bound would read for ever, and the test would never finish.
    #[cfg(unix)]
    #[test]
    fn a_local_reader_that_never_ends_is_stopped_at_the_bound() {
        let path = Path::new("/dev/zero");
        if !path.exists() {
            eprintln!("skipped: there is no /dev/zero on this machine");
            return;
        }
        let error = read_local(path, 1_024).expect_err("the endless file");
        match error {
            SyncError::TooLarge { size, limit } => {
                assert_eq!(limit, 1_024);
                assert!(size <= 1_025, "at most limit + 1 bytes were read: {size}");
            }
            other => panic!("the file is too large: {other:?}"),
        }
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("emuterra-sync-links-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    fn make_dir_link(target: &Path, link: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    #[cfg(windows)]
    fn make_dir_link(target: &Path, link: &Path) {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .unwrap();
        assert!(status.success(), "the junction is created");
    }

    /// A local directory link under the destination cannot redirect a sync
    /// download outside the chosen folder; the other files still copy.
    #[test]
    fn a_local_symlink_directory_cannot_redirect_a_download() {
        let scratch = Scratch::new("dir-redirect");
        let source = scratch.0.join("source");
        let destination = scratch.0.join("destination");
        let outside = scratch.0.join("outside");
        std::fs::create_dir_all(source.join("docs")).unwrap();
        std::fs::write(source.join("docs").join("file.txt"), b"from the tree").unwrap();
        std::fs::write(source.join("keep.txt"), b"kept").unwrap();
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        make_dir_link(&outside, &destination.join("docs"));

        let mut sync = Sync::new(ChecksumAlgo::Blake3);
        let report = sync
            .run(
                &Folder::Local(source),
                &Folder::Local(destination.clone()),
                &SyncOptions::default(),
            )
            .unwrap();

        assert!(
            !outside.join("file.txt").exists(),
            "nothing is written through the link"
        );
        assert!(
            !report.failures.is_empty(),
            "the refused entry is reported: {:?}",
            report.failures
        );
        assert_eq!(
            std::fs::read(destination.join("keep.txt")).unwrap(),
            b"kept",
            "the other files of the same plan are still copied"
        );
    }

    /// A local file link as the final component is refused too, and the file it
    /// points at is untouched.
    #[cfg(unix)]
    #[test]
    fn a_local_symlink_file_cannot_redirect_a_download() {
        let scratch = Scratch::new("file-redirect");
        let source = scratch.0.join("source");
        let destination = scratch.0.join("destination");
        let outside = scratch.0.join("outside");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("file.txt"), b"new bytes").unwrap();
        std::fs::write(source.join("keep.txt"), b"kept").unwrap();
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("victim.txt");
        std::fs::write(&victim, b"untouched").unwrap();
        std::os::unix::fs::symlink(&victim, destination.join("file.txt")).unwrap();

        let mut sync = Sync::new(ChecksumAlgo::Blake3);
        let report = sync
            .run(
                &Folder::Local(source),
                &Folder::Local(destination.clone()),
                &SyncOptions::default(),
            )
            .unwrap();

        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        assert!(!report.failures.is_empty(), "the link is refused");
        assert_eq!(
            std::fs::read(destination.join("keep.txt")).unwrap(),
            b"kept"
        );
    }

    /// A source link is left out of the copy, so what the destination holds
    /// at and under its path is not "only on the destination".
    #[test]
    fn delete_leaves_what_the_source_holds_as_a_link() {
        let scratch = Scratch::new("left-out-link");
        let source = scratch.0.join("source");
        let destination = scratch.0.join("destination");
        let elsewhere = scratch.0.join("elsewhere");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        make_dir_link(&elsewhere, &source.join("data"));
        std::fs::create_dir_all(destination.join("data")).unwrap();
        std::fs::write(destination.join("data").join("own.txt"), b"own").unwrap();
        std::fs::write(destination.join("database"), b"stale").unwrap();

        let mut sync = Sync::new(ChecksumAlgo::Blake3);
        let report = sync
            .run(
                &Folder::Local(source),
                &Folder::Local(destination.clone()),
                &SyncOptions {
                    delete: true,
                    ..SyncOptions::default()
                },
            )
            .unwrap();

        assert!(destination.join("data").join("own.txt").exists());
        assert!(!destination.join("database").exists(), "{report:?}");
        assert_eq!(report.skipped_links, vec!["data".to_string()]);
    }

    /// Where the destination does not tell names apart by case, a path the
    /// source holds in another case is the same file and is not removed.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn delete_keeps_a_file_that_differs_from_the_source_only_by_case() {
        let scratch = Scratch::new("case-only");
        let source = scratch.0.join("source");
        let destination = scratch.0.join("destination");
        std::fs::create_dir_all(source.join("Docs")).unwrap();
        std::fs::write(source.join("Readme"), b"new readme").unwrap();
        std::fs::write(source.join("Docs").join("A.txt"), b"new a").unwrap();
        std::fs::create_dir_all(destination.join("docs")).unwrap();
        std::fs::write(destination.join("readme"), b"old").unwrap();
        std::fs::write(destination.join("docs").join("a.txt"), b"old").unwrap();
        std::fs::write(destination.join("docs").join("extra.txt"), b"stale").unwrap();

        let mut sync = Sync::new(ChecksumAlgo::Blake3);
        let report = sync
            .run(
                &Folder::Local(source),
                &Folder::Local(destination.clone()),
                &SyncOptions {
                    delete: true,
                    ..SyncOptions::default()
                },
            )
            .unwrap();

        assert_eq!(
            std::fs::read(destination.join("Readme")).ok().as_deref(),
            Some(&b"new readme"[..]),
            "{report:?}"
        );
        assert_eq!(
            std::fs::read(destination.join("Docs").join("A.txt"))
                .ok()
                .as_deref(),
            Some(&b"new a"[..]),
            "{report:?}"
        );
        assert!(!destination.join("docs").join("extra.txt").exists());
        assert!(report.failures.is_empty(), "{report:?}");
    }

    /// A name the walk refused is held by the source all the same: neither it
    /// nor what lies below it is removed. Not every file system can hold such
    /// a name, so the walk is written by hand.
    #[test]
    fn removals_at_and_below_a_refused_name_are_withheld() {
        let mut source = Walk::default();
        source.left_out.insert(b"docs/..\\up".to_vec());
        let removal = |path: &[u8]| RemovalAction {
            path: path.to_vec(),
            kind: EntryKind::File,
            side: Side::Right,
        };
        for folds_case in [false, true] {
            let mut removals = vec![
                removal(b"docs/..\\up"),
                removal(b"docs/..\\up/below"),
                removal(b"docs/..\\upper"),
                removal(b"docs/stale"),
            ];
            keep_what_the_source_holds(&mut removals, &source, folds_case);
            assert_eq!(
                removals,
                vec![removal(b"docs/..\\upper"), removal(b"docs/stale")]
            );
        }
    }
}
