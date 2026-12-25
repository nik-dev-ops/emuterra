use super::*;

/// What the runner knows about one task.
#[derive(Debug, Clone)]
pub(super) struct FileInfo {
    /// The name the report and the journal carry.
    pub(super) name: String,
    /// The path on this machine.
    pub(super) local: PathBuf,
    /// The path on the server.
    pub(super) remote: RemotePath,
    /// Which way the bytes move.
    pub(super) direction: Direction,
    /// The size of the source.
    pub(super) size: u64,
    /// The source's modification time, in seconds.
    pub(super) mtime: u64,
    /// Where the bytes are written — the **part file** when the transfer is
    /// atomic, and the destination itself otherwise.
    ///
    /// It is learned from the engine's own write actions: the engine names the
    /// part file after the destination and the task's identifier, and a second
    /// implementation of that naming here would be a second answer to "where
    /// are the bytes".
    pub(super) write_path: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) struct PhaseRate {
    pub(super) phase: emuterra_transfer::journal::JournalPhase,
    pub(super) bytes: u64,
    pub(super) sampled_at: Instant,
    pub(super) speed_bps: u64,
}

/// The verifier's state — shared with the engine's hook.
pub(super) struct VerifierState<S> {
    /// The level and the algorithm.
    pub(super) level: LevelVerifier,
    /// The client, for the reads that go back to the server.
    pub(super) client: Option<SftpClient<S>>,
    /// The runtime the reads run on — the **backend's** runtime.
    ///
    /// The client's reader and writer tasks live there, so a read that is made
    /// anywhere else would wait for a task that nobody is driving.
    pub(super) runtime: Option<Arc<tokio::runtime::Runtime>>,
    /// What is known about the tasks.
    pub(super) files: Arc<Mutex<BTreeMap<u64, FileInfo>>>,
    /// The size of one chunk — the read buffer, and not a constant of its own.
    pub(super) chunk_bytes: usize,
    /// The sentences the verification had to say.
    pub(super) notes: Vec<String>,
    /// What each task's verification answered.
    pub(super) reports: BTreeMap<u64, VerificationReport>,
}

/// The engine's `Verifier` hook, for each verification level.
pub(super) struct Hook<S> {
    /// The state the hook works on.
    pub(super) state: Arc<Mutex<VerifierState<S>>>,
}

impl<S> emuterra_transfer::Verifier for Hook<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn verify(
        &mut self,
        task: &TaskView,
        _actions: &mut Vec<Action>,
    ) -> Result<Verification, emuterra_transfer::TransferError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Nothing is compared at the `off` level, and the facts are not even
        // gathered: a level that compares nothing must not cost a round trip.
        if state.level.level() == Verify::Off {
            return Ok(Verification::Passed);
        }
        let info = state
            .files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&task.id.0)
            .cloned();
        let Some(info) = info else {
            return Ok(Verification::Passed);
        };
        let facts = facts_for(&mut state, &info);
        let answer = state.level.verify(&facts);
        if let Some(note) = &answer.note {
            state.notes.push(note.clone());
        }
        match answer.outcome {
            VerifyOutcome::AtomicReplace => {
                state.reports.insert(
                    task.id.0,
                    VerificationReport {
                        level: answer.effective,
                        passed: true,
                        note: answer.note,
                        detail: None,
                    },
                );
                Ok(Verification::Passed)
            }
            VerifyOutcome::Verifying => Ok(Verification::Passed),
            VerifyOutcome::Failed {
                source,
                destination,
                sizes,
            } => {
                let detail = mismatch_detail(source, destination, sizes);
                state.reports.insert(
                    task.id.0,
                    VerificationReport {
                        level: answer.effective,
                        passed: false,
                        note: answer.note,
                        detail: Some(detail.clone()),
                    },
                );
                Ok(Verification::Mismatch { detail })
            }
        }
    }
}

/// The sentence a mismatch gets.
pub(super) fn mismatch_detail(
    source: Option<Checksum>,
    destination: Option<Checksum>,
    sizes: Option<(u64, u64)>,
) -> String {
    if let Some((source, destination)) = sizes {
        return format!("the sizes differ: {source} bytes and {destination} bytes");
    }
    match (source, destination) {
        (Some(source), Some(destination)) => {
            format!(
                "the hashes differ: {} and {}",
                source.hex(),
                destination.hex()
            )
        }
        _ => "the two sides do not match".to_string(),
    }
}

/// The facts the comparison is made of.
pub(super) fn facts_for<S>(state: &mut VerifierState<S>, info: &FileInfo) -> VerificationFacts
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut facts = VerificationFacts {
        finished: true,
        source_size: info.size,
        destination_is_local: info.direction.destination_is_local(),
        ..VerificationFacts::default()
    };
    // The **destination** is where the bytes are: the part file when the
    // transfer is atomic, and the destination itself otherwise. The engine
    // renames the part file over the destination **after** this answer, so
    // this is the only place the bytes are to be looked at.
    //
    // The path is the **real** one — the bytes of the name and not its
    // escaped display: a name that is not valid UTF-8 is a name whose
    // display is a path that does not exist, and a verification that looks
    // at a file that is not there verifies nothing.
    let (destination_size, destination_hash) = match info.direction {
        Direction::Upload => {
            let Some(path) = real_remote_path(state, info) else {
                facts.destination_size = 0;
                return facts;
            };
            let size = stat_remote(state, &path)
                .and_then(|attrs| attrs.size)
                .unwrap_or(0);
            let hash = if state.level.reads_destination_back() {
                hash_remote(state, &path, state.chunk_bytes, info.size)
            } else {
                None
            };
            (size, hash)
        }
        Direction::Download => {
            let path = real_local_path(info);
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let hash = if state.level.hashes_in_flight() {
                hash_local(&path, state.level.algo(), state.chunk_bytes)
            } else {
                None
            };
            (size, hash)
        }
    };
    facts.destination_size = destination_size;
    facts.destination_hash = destination_hash;

    // The **source** is hashed only when the level compares hashes: the
    // `length` level has nothing to hash.
    if state.level.hashes_in_flight() || state.level.reads_destination_back() {
        facts.source_hash = match info.direction {
            Direction::Upload => hash_local(&info.local, state.level.algo(), state.chunk_bytes),
            Direction::Download => hash_remote(state, &info.remote, state.chunk_bytes, info.size),
        };
    }
    facts
}

/// The **real** path of the file the bytes are written to, on the server.
///
/// The engine's path is a **string** and a remote name is **bytes**: the
/// display of a name that is not valid UTF-8 escapes the bad bytes, so the
/// escaped text names a file that is not there. The suffix the engine added
/// (the part file's name) is taken off the display and put on the **bytes**,
/// and the file that is really there is the one that is measured.
pub(super) fn real_remote_path<S>(
    state: &mut VerifierState<S>,
    info: &FileInfo,
) -> Option<RemotePath>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let display = info.remote.to_string();
    let action_path = info.write_path.clone().unwrap_or_else(|| display.clone());
    match emuterra_sshfs::path::remote_write_path(&info.remote, &display, &action_path) {
        Ok(path) => Some(path),
        Err(reason) => {
            state.notes.push(format!(
                "the destination of '{}' could not be found: {reason}",
                info.name
            ));
            None
        }
    }
}

/// The **real** path of the file the bytes are written to, on this machine.
///
/// The same rule as [`real_remote_path`]: the engine's path is a string and a
/// local name may hold bytes that are not text.
pub(super) fn real_local_path(info: &FileInfo) -> PathBuf {
    let display = info.local.to_string_lossy().into_owned();
    let action_path = info.write_path.clone().unwrap_or_else(|| display.clone());
    emuterra_sshfs::path::local_write_path(&info.local, &display, &action_path)
}

/// The attributes of a file on the server.
pub(super) fn stat_remote<S>(state: &VerifierState<S>, path: &RemotePath) -> Option<Attrs>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let client = state.client.as_ref()?;
    let runtime = state.runtime.as_ref()?;
    runtime.block_on(client.stat(path)).ok()
}

/// The hash of a file on the server — read back through the client.
pub(super) fn hash_remote<S>(
    state: &VerifierState<S>,
    path: &RemotePath,
    buffer: usize,
    expected_size: u64,
) -> Option<Checksum>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let client = state.client.as_ref()?;
    let runtime = state.runtime.as_ref()?;
    let handle = runtime
        .block_on(client.open(path, OpenFlags::new(OpenFlags::READ), &Attrs::empty()))
        .ok()?;
    let mut hasher = Hasher::new(state.level.algo());
    let mut offset = 0u64;
    let request_bytes = client.config().max_read_bytes.max(1);
    let depth = client.config().pipeline_depth.max(1);
    // Keep the readback window inside both the caller's hash buffer and the
    // client's configured request window. In particular, a larger depth can
    // never turn verification into an unbounded whole-file allocation.
    let window_bytes = buffer
        .max(request_bytes)
        .min(request_bytes.saturating_mul(depth));
    let batch_depth = window_bytes.div_ceil(request_bytes).clamp(1, depth);
    let mut reached_short_read = false;
    while offset < expected_size {
        let batch_start = offset;
        let remaining = expected_size.saturating_sub(batch_start);
        let requests = remaining
            .div_ceil(request_bytes as u64)
            .min(batch_depth as u64) as usize;
        let mut batch = runtime.block_on(async {
            let mut reads = tokio::task::JoinSet::new();
            for index in 0..requests {
                let client = client.clone();
                let handle = handle.clone();
                let request_offset =
                    batch_start.saturating_add((index.saturating_mul(request_bytes)) as u64);
                let request_len = usize::try_from(expected_size.saturating_sub(request_offset))
                    .unwrap_or(usize::MAX)
                    .min(request_bytes);
                reads.spawn(async move {
                    let bytes = client.read(&handle, request_offset, request_len).await;
                    (request_offset, bytes)
                });
            }
            let mut results = Vec::with_capacity(requests);
            while let Some(result) = reads.join_next().await {
                results.push(result.ok()?);
            }
            Some(results)
        })?;
        batch.sort_by_key(|(request_offset, _)| *request_offset);

        let mut reached_eof = false;
        for (request_offset, result) in batch {
            let bytes = result.ok()?;
            if bytes.is_empty() {
                reached_eof = true;
                break;
            }
            hasher.update(&bytes);
            offset = request_offset.saturating_add(bytes.len() as u64);
            let request_len = usize::try_from(expected_size.saturating_sub(request_offset))
                .unwrap_or(usize::MAX)
                .min(request_bytes);
            if bytes.len() < request_len {
                // Some servers return a short data packet before EOF. Finish
                // this read in order, as the transfer backend does, rather
                // than hashing overlapping out-of-order responses.
                reached_short_read = true;
                break;
            }
        }
        if reached_eof {
            break;
        }
        if reached_short_read {
            // A short read may shift the next offset away from the batch grid;
            // keep the fallback sequential so no byte can be skipped.
            let request_len = usize::try_from(expected_size.saturating_sub(offset))
                .unwrap_or(usize::MAX)
                .min(request_bytes);
            let bytes = runtime
                .block_on(client.read(&handle, offset, request_len))
                .ok()?;
            if bytes.is_empty() {
                break;
            }
            hasher.update(&bytes);
            offset = offset.saturating_add(bytes.len() as u64);
            if bytes.len() == request_len {
                reached_short_read = false;
            }
            continue;
        }
    }
    let _ = runtime.block_on(client.close(&handle));
    Some(hasher.finish())
}

/// The hash of a file on this machine.
pub(super) fn hash_local(path: &Path, algo: ChecksumAlgo, buffer: usize) -> Option<Checksum> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = std::io::BufReader::new(file);
    let mut hasher = Hasher::new(algo);
    let mut buffer = vec![0u8; buffer.max(1)];
    loop {
        let read = std::io::Read::read(&mut reader, &mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hasher.finish())
}

/// Whether the volume these destinations land on **folds case**, and the
/// request that makes the question worth asking.
///
/// Two of the request's own destinations have to fold together before anything
/// is asked, so an ordinary run pays nothing; the answer then comes from the
/// file system — a probe name is created in the destination's own directory and
/// looked for under the other case. A directory the probe cannot be written into
/// answers **no**: the transfer will meet that fault in its own sentence, and
/// this one does not guess on top of it.
pub(super) fn volume_folds_case(files: &[TransferFile]) -> bool {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut directory: Option<&Path> = None;
    for file in files {
        let key = file.local.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            directory = file.local.parent();
        }
    }
    let Some(directory) = directory.filter(|path| !path.as_os_str().is_empty()) else {
        return false;
    };
    let mixed = format!("CaseProbe-{}-MiXeD.emuterra", std::process::id());
    let probe = directory.join(&mixed);
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let answer = directory.join(mixed.to_lowercase()).exists();
            let _ = std::fs::remove_file(&probe);
            answer
        }
        Err(_) => false,
    }
}

/// The journal's direction for a flow.
///
/// ## The names agree, and this is still the one crossing
///
/// `emuterra_sshfs`'s `Upload` is **this machine to the server**, and the
/// journal's [`TransferDirection::ToServer`] is the same fact written with
/// the destination in its name. The journal's value is the one that makes
/// [`emuterra_transfer::Engine::restore`] rebuild the same task, and the
/// journal's **wire strings** are the format's own — `"download"` for
/// [`TransferDirection::ToServer`] — so the mapping is written out here and
/// nowhere else.
pub(super) fn journal_direction(direction: Direction) -> TransferDirection {
    match direction {
        Direction::Upload => TransferDirection::ToServer,
        Direction::Download => TransferDirection::ToLocal,
    }
}

/// The runner's direction for a journal task.
pub(super) fn direction_of(direction: TransferDirection) -> Direction {
    match direction {
        TransferDirection::ToServer => Direction::Upload,
        TransferDirection::ToLocal => Direction::Download,
    }
}

/// The journal's state for an engine state.
pub(super) fn journal_state(state: &FileState) -> JournalState {
    match state {
        FileState::Queued { .. } => JournalState::Queued,
        FileState::Paused { .. } => JournalState::Paused,
        FileState::Done { .. } => JournalState::Done,
        FileState::Failed { .. } => JournalState::Failed,
        FileState::Cancelled => JournalState::Cancelled,
        // The moments of a transfer — hashing, verifying, replacing — are
        // "running" as far as the journal is concerned: the task was not
        // finished when the journal was written.
        _ => JournalState::Running,
    }
}
