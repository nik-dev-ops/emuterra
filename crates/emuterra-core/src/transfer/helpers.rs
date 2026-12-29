use super::*;

/// The transfer spec of a journal task — the two paths and the direction.
pub(super) fn spec_of_journal_task(task: &JournalTask) -> Option<TransferSpec> {
    let direction = direction_of(task.direction);
    let remote = RemotePath::from_text(&task.remote);
    let local = PathBuf::from(&task.local);
    let mtime = u64::try_from(task.mtime).unwrap_or(0);
    let mut spec = match direction {
        Direction::Upload => TransferSpec::upload(local, remote, task.size, mtime),
        Direction::Download => TransferSpec::download(remote, local, task.size, mtime),
    };
    spec.remote_display = task.remote.clone();
    spec.local_display = task.local.clone();
    Some(spec)
}

/// The task an action belongs to.
///
/// Every action of the engine names the task it is for — the lane that does
/// the work is the task's own lane.
/// Runs one lane job so a panic inside it still answers the runner.
///
/// A lane that died mid-job never sent its `LaneMessage::Events`, so the
/// runner's `outstanding` count never reached zero and the queue stayed busy
/// for ever. The panic becomes a permanent failure of the task.
pub(super) fn guarded_perform<F>(task: TaskId, perform: F) -> Vec<Event>
where
    F: FnOnce() -> Vec<Event>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(perform)) {
        Ok(events) => events,
        Err(_) => vec![Event::Failed {
            task,
            chunk: None,
            error: emuterra_transfer::engine::TransferError::Permanent(
                "the transfer lane panicked while working on this file".to_string(),
            ),
        }],
    }
}

pub(super) fn action_task(action: &Action) -> TaskId {
    match action {
        Action::Read { task, .. }
        | Action::Write { task, .. }
        | Action::Stat { task, .. }
        | Action::Measure { task, .. }
        | Action::AtomicReplace { task, .. }
        | Action::Cleanup { task, .. } => *task,
    }
}

/// The modification time of a file, in seconds since the epoch.
///
/// The same unit the journal and the engine use — and the same unit the
/// SFTP protocol carries.
pub fn mtime_seconds(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_secs() as i64)
        .unwrap_or(0)
}

/// The modification time of a file on this machine, in seconds.
pub fn mtime_of(path: &Path) -> u64 {
    std::fs::metadata(path)
        .ok()
        .map(|metadata| u64::try_from(mtime_seconds(&metadata)).unwrap_or(0))
        .unwrap_or(0)
}

/// The request of an **upload of one file**.
///
/// ## Why the request is built here
///
/// Because the path on the server is **bytes** and the bytes' type lives in
/// the layer that knows about the server's paths. A front end that had to
/// name it would need an edge to that layer — and the window must not grow
/// one for a single path.
///
/// ## The level is the **settings'** own
///
/// The command line's `--verify` names the level of its own run; a window
/// has no command line, so the level is the one the schema holds
/// (`transfer.verify`) — the same default the command line uses when the
/// flag is absent.
pub fn upload_request(
    session: &str,
    target: &str,
    local: PathBuf,
    remote: &str,
    size: u64,
    mtime: u64,
    settings: &Settings,
) -> TransferRequest {
    TransferRequest {
        session: session.to_string(),
        target: target.to_string(),
        direction: Direction::Upload,
        files: vec![TransferFile {
            local,
            remote: RemotePath::from_text(remote),
            size,
            mtime,
        }],
        trees: Vec::new(),
        verify: LevelVerifier::from_settings(settings).level(),
    }
}

/// One transfer the **Files tab** planned — the two paths as the panes hold
/// them, and whether the source is a folder.
///
/// It is not a request yet: a planned folder is a
/// **tree** and a planned file is a **file**, and only this layer knows how
/// the two become one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedTransfer {
    /// The path the bytes are read from.
    pub source: String,
    /// The path the bytes are written to.
    pub destination: String,
    /// Whether the source is a folder — the request then carries a **tree**.
    pub is_folder: bool,
    /// What happens to a file that is on **both** sides of the tree.
    ///
    /// A **file** is not merged with anything, and the rule is only read
    /// for a **tree**.
    pub conflict: ConflictRule,
}

/// The **merge** rule the settings' `sftp.copy_mode` names.
///
/// The command line has no question to ask, so a mode that asks answers
/// itself: a copy replaces what is there, which is what a copy has always
/// done. The **skip** is the one mode that changes the copy, and it changes
/// it in the only way that can be carried without a person: the files that
/// are on **both** sides are left as they are, and the files that are only
/// in the source are added.
pub fn conflict_rule(settings: &Settings) -> ConflictRule {
    match settings.str_or_default("sftp.copy_mode") {
        "skip" => ConflictRule::Skip,
        "newer" => ConflictRule::OverwriteIfNewer,
        "resume" => ConflictRule::Resume,
        _ => ConflictRule::Overwrite,
    }
}

/// What a plan became.
#[derive(Debug, Clone)]
pub struct QueuedRequest {
    /// The request the runner takes.
    pub request: TransferRequest,
    /// The transfers that never became tasks — their **index in the plan**,
    /// and the reason a person can read.
    ///
    /// A refused transfer does not stop the others: the plan is what the
    /// person asked for and one unreadable path is one row's sentence.
    pub refusals: Vec<(usize, String)>,
    /// The files whose **shorter destination** is continued instead of
    /// replaced ([`ConflictRule::Resume`]): hand it to
    /// [`TransferRunner::enqueue_resuming`].
    pub resume: BTreeSet<PathBuf>,
}

/// The request of a **plan the Files tab made**.
///
/// ## Why the request is built here
///
/// For the reason [`upload_request`] is: the path on the server is **bytes**
/// and the **size** of a download's source can only be read through the
/// runner's own SFTP client. A front end that did both would grow an edge to
/// the SSH crate and a second rule for "what a folder is".
///
/// ## A download's source is measured **now**
///
/// The engine plans a file's chunks from the size it is given, and a size of
/// zero is a file with nothing to move — so a source that cannot be measured
/// is a **refusal** and not a task that reports success without a byte.
///
/// The level is the settings' own: a window has no `--verify` flag.
pub fn queued_request<S>(
    runner: &TransferRunner<S>,
    session: &str,
    target: &str,
    direction: Direction,
    plan: &[QueuedTransfer],
    settings: &Settings,
) -> QueuedRequest
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut files: Vec<TransferFile> = Vec::new();
    let mut trees: Vec<TransferTree> = Vec::new();
    let mut refusals: Vec<(usize, String)> = Vec::new();
    let mut resume: BTreeSet<PathBuf> = BTreeSet::new();
    for (index, transfer) in plan.iter().enumerate() {
        match direction {
            Direction::Upload => {
                let local = PathBuf::from(&transfer.source);
                let metadata = match std::fs::metadata(&local) {
                    Ok(metadata) => metadata,
                    Err(error) => {
                        refusals.push((
                            index,
                            format!("{} could not be read: {error}", transfer.source),
                        ));
                        continue;
                    }
                };
                if transfer.is_folder {
                    if !metadata.is_dir() {
                        refusals.push((index, format!("{} is not a folder", transfer.source)));
                        continue;
                    }
                    trees.push(TransferTree {
                        remote: RemotePath::from_text(&transfer.destination),
                        local,
                        conflict: transfer.conflict,
                    });
                    continue;
                }
                if !metadata.is_file() {
                    refusals.push((index, format!("{} is not a file", transfer.source)));
                    continue;
                }
                if transfer.conflict == ConflictRule::Resume {
                    resume.insert(local.clone());
                }
                files.push(TransferFile {
                    remote: RemotePath::from_text(&transfer.destination),
                    size: metadata.len(),
                    mtime: mtime_of(&local),
                    local,
                });
            }
            Direction::Download => {
                let remote = RemotePath::from_text(&transfer.source);
                let attrs = match runner.stat_remote_result(&remote) {
                    Ok(attrs) => attrs,
                    Err(error) => {
                        refusals.push((
                            index,
                            format!(
                                "{} could not be read on the server: {error}",
                                transfer.source
                            ),
                        ));
                        continue;
                    }
                };
                let is_directory = attrs.permissions.unwrap_or(0) & 0o170_000 == 0o040_000;
                let local = PathBuf::from(&transfer.destination);
                if transfer.is_folder || is_directory {
                    trees.push(TransferTree {
                        remote,
                        local,
                        conflict: transfer.conflict,
                    });
                    continue;
                }
                if transfer.conflict == ConflictRule::Resume {
                    resume.insert(local.clone());
                }
                files.push(TransferFile {
                    size: attrs.size.unwrap_or(0),
                    mtime: u64::from(attrs.mtime.unwrap_or(0)),
                    remote,
                    local,
                });
            }
        }
    }
    QueuedRequest {
        request: TransferRequest {
            session: session.to_string(),
            target: target.to_string(),
            direction,
            files,
            trees,
            verify: LevelVerifier::from_settings(settings).level(),
        },
        refusals,
        resume,
    }
}

// ---------------------------------------------------------------------------
// The walk of a local folder
// ---------------------------------------------------------------------------

/// One file of a local folder.
pub(super) struct LocalFile {
    /// The path below the root, as **bytes** — the name the server is given.
    pub(super) relative: Vec<u8>,
    /// The path of the file on this machine.
    pub(super) path: PathBuf,
    /// The size of the file.
    pub(super) size: u64,
    /// The modification time, in seconds since the epoch.
    pub(super) mtime: u64,
}

/// What a local folder holds.
#[derive(Default)]
pub(super) struct LocalTree {
    /// The files, in the order the walk found them.
    pub(super) files: Vec<LocalFile>,
    /// The folders, as the path below the root.
    pub(super) directories: Vec<Vec<u8>>,
    /// The entries that were not copied, and why.
    pub(super) skipped: Vec<String>,
    /// The folders and entries below the root that could not be read: the
    /// copy is incomplete without them.
    pub(super) unreadable: Vec<String>,
}

/// Walks a folder of this machine.
///
/// The rules are the ones of the **sync** module's local walk, and they are
/// the same for the same reason: a name of the file system cannot hold a
/// separator, so it is safe by construction — and a **symbolic link** is not
/// copied, because the file system follows one side of it and the other side
/// does not, and a copy that followed one would copy a tree that may loop.
pub(super) fn walk_local_tree(root: &Path, max_depth: usize) -> Result<LocalTree, String> {
    let mut tree = LocalTree::default();
    // The stack, not a recursion: a deep folder does not put a hundred frames
    // on the stack, and the depth is bounded anyway.
    let mut stack: Vec<(PathBuf, Vec<u8>, usize)> = vec![(root.to_path_buf(), Vec::new(), 0)];
    while let Some((directory, prefix, depth)) = stack.pop() {
        let unread = |error: std::io::Error| {
            format!(
                "the folder {} could not be read: {error}",
                directory.display()
            )
        };
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if depth == 0 => return Err(unread(error)),
            Err(error) => {
                tree.unreadable.push(unread(error));
                continue;
            }
        };
        let mut names: Vec<(Vec<u8>, PathBuf)> = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => {
                    names.push((entry.file_name().as_encoded_bytes().to_vec(), entry.path()));
                }
                Err(error) => {
                    tree.unreadable.push(unread(error));
                    break;
                }
            }
        }
        names.sort();
        for (name, path) in names {
            let relative = join_relative(&prefix, &name);
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    tree.unreadable
                        .push(format!("{} could not be read: {error}", path.display()));
                    continue;
                }
            };
            if metadata.file_type().is_symlink() {
                tree.skipped.push(format!(
                    "{} is a symbolic link, and a link is not copied",
                    path.display()
                ));
                continue;
            }
            if metadata.is_dir() {
                if depth + 1 > max_depth {
                    tree.unreadable.push(format!(
                        "the tree is deeper than {max_depth} levels, so {} was not copied",
                        path.display()
                    ));
                    continue;
                }
                tree.directories.push(relative.clone());
                stack.push((path, relative, depth + 1));
                continue;
            }
            tree.files.push(LocalFile {
                relative,
                size: metadata.len(),
                mtime: mtime_of(&path),
                path,
            });
        }
    }
    Ok(tree)
}

/// The files that are already under a local root — the **merge**'s other
/// side on this machine.
///
/// The key is the path **below** the root, exactly as the remote walk's key
/// is, so the two are compared without a path being built twice. A root that
/// is not there has no files. A root that is there and cannot be read
/// completely is an error: which files it holds is then unknown.
pub(super) fn local_files_under(
    root: &Path,
    max_depth: usize,
) -> Result<BTreeMap<Vec<u8>, u64>, String> {
    if let Err(error) = std::fs::symlink_metadata(root) {
        if error.kind() == std::io::ErrorKind::NotFound {
            return Ok(BTreeMap::new());
        }
    }
    let tree = walk_local_tree(root, max_depth)?;
    // What cannot be read cannot be compared, so the rule cannot be kept.
    if let Some(reason) = tree.unreadable.first() {
        return Err(reason.clone());
    }
    Ok(tree
        .files
        .into_iter()
        .map(|file| (file.relative, file.mtime))
        .collect())
}

/// Joins a name onto a path **below** a root.
pub(super) fn join_relative(prefix: &[u8], name: &[u8]) -> Vec<u8> {
    if prefix.is_empty() {
        return name.to_vec();
    }
    let mut out = prefix.to_vec();
    out.push(b'/');
    out.extend_from_slice(name);
    out
}

/// Joins a relative path onto a remote path.
pub(super) fn join_remote_path(base: &RemotePath, relative: &[u8]) -> RemotePath {
    let mut bytes = base.as_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(relative);
    RemotePath::new(bytes)
}

/// The path of a name **below** a root, on this machine.
///
/// The name is **bytes** and it comes from the server: a name this machine
/// cannot hold is **refused with the reason** — never mangled into a
/// different name. An existing symbolic link or Windows reparse point below
/// the root is refused too: a download must not follow a link out of the
/// folder the person chose.
pub(super) fn local_path_of(root: &Path, relative: &[u8]) -> Result<PathBuf, (PathBuf, String)> {
    let mut path = root.to_path_buf();
    for component in relative.split(|byte| *byte == b'/') {
        if component.is_empty() {
            continue;
        }
        let name = emuterra_sshfs::backend::local_os_name(component).map_err(|reason| {
            (
                path.clone(),
                format!("the name of a file of the tree cannot be used here: {reason}"),
            )
        })?;
        path.push(name);
    }
    emuterra_fsutil::check_no_link_below(root, &path).map_err(|error| {
        (
            path.clone(),
            format!("the path cannot be used here: {error}"),
        )
    })?;
    Ok(path)
}

/// Whether a refusal says that the folder is **already there**.
///
/// SFTP v3 has no code for it, so the server's own sentence is the signal —
/// the same rule the backend applies to a file that is already there.
pub(super) fn already_there(error: &SftpError) -> bool {
    match error {
        SftpError::Status { message, .. } => {
            let lower = message.to_ascii_lowercase();
            lower.contains("exist") || lower.contains("already there")
        }
        _ => false,
    }
}
