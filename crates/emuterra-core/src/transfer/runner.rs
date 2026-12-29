use super::*;

/// What a **lane** is told to do.
///
/// A lane is a channel with a thread of its own: the file that runs on it
/// moves its bytes while the other lanes move theirs, and the round trips of
/// the files overlap instead of queueing behind one another.
pub(super) enum Job {
    /// The backend has to know the task before it may do anything for it.
    Register { task: TaskId, spec: TransferSpec },
    /// The action to perform.
    Perform {
        action: Action,
        now: Instant,
        /// Set when the chunk is no longer wanted.
        stop: Arc<std::sync::atomic::AtomicBool>,
    },
}

/// What a lane says back.
pub(super) enum LaneMessage {
    /// Acknowledged bytes within a chunk that is still being written.
    Progress { task: TaskId, chunk: u64, done: u64 },
    /// The events of one action.
    Events {
        events: Vec<Event>,
        /// The notes the lane's backend has collected — the fallbacks and
        /// the refusals, in words.
        notes: Vec<String>,
    },
}

/// The least time between two partial-chunk progress messages for one task.
pub(super) const CHUNK_PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Makes a backend callback that sends coalesced progress to the engine.
/// Whether a file that is on **both** sides of a merged tree is left as it is
/// under `rule` — `existing` is the destination's modification time, when the
/// destination has the file, and `source` the source's.
pub(super) fn leaves_destination(rule: ConflictRule, existing: Option<&u64>, source: u64) -> bool {
    match (rule, existing) {
        (_, None) => false,
        (ConflictRule::Skip, Some(_)) => true,
        (ConflictRule::OverwriteIfNewer, Some(existing)) => source <= *existing,
        _ => false,
    }
}

pub(super) fn chunk_progress_callback(
    sender: mpsc::Sender<LaneMessage>,
    published: Arc<Mutex<BTreeMap<u64, Instant>>>,
    live_progress: Arc<Mutex<Option<LiveProgressSink>>>,
) -> Arc<dyn Fn(TaskId, u64, u64) + Send + Sync> {
    Arc::new(move |task, chunk, done| {
        let now = Instant::now();
        let should_send = {
            let mut published = published.lock().unwrap_or_else(|error| error.into_inner());
            if published
                .get(&task.0)
                .is_some_and(|last| now.duration_since(*last) < CHUNK_PROGRESS_EVERY)
            {
                false
            } else {
                published.insert(task.0, now);
                true
            }
        };
        if should_send {
            let observer = live_progress
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            if let Some(observer) = observer {
                observer(task, done);
            }
            let _ = sender.send(LaneMessage::Progress { task, chunk, done });
        }
    })
}

/// A **lane**: a channel with a thread of its own.
pub(super) struct Worker {
    /// The jobs the lane is told to do.
    pub(super) jobs: mpsc::Sender<Job>,
    /// The thread — kept so that the lane is joined when the runner is
    /// dropped.
    #[allow(dead_code, reason = "the handle is kept, not read")]
    pub(super) handle: Option<std::thread::JoinHandle<()>>,
    /// Cancels the lane's in-flight SFTP requests.
    pub(super) cancel: Arc<dyn Fn() + Send + Sync>,
}

/// The runner: the engine, the backend and the journal, driven together.
pub struct TransferRunner<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// The scheduler.
    pub(super) engine: Engine,
    /// The backend that moves the bytes.
    pub(super) backend: SftpBackend<S>,
    /// The settings the runner reads.
    pub(super) settings: Settings,
    /// The level the files are verified at.
    ///
    /// It is the **request's** level, not the settings': the command line's
    /// `--verify` must reach the verifier, and the settings are the default
    /// and not the answer.
    pub(super) verify: Verify,
    /// The level the **settings** chose — the default of a run.
    ///
    /// A resume has no request of its own (the journal carries no level), so
    /// it falls back to this one.
    pub(super) default_level: Verify,
    /// Where the progress goes.
    pub(super) progress: Option<ProgressSink>,
    /// What is known about the tasks, by the engine's identifier.
    pub(super) files: Arc<Mutex<BTreeMap<u64, FileInfo>>>,
    /// The bytes that were already reported, by the engine's identifier.
    pub(super) reported: BTreeMap<u64, (bool, u64)>,
    /// Recent byte samples, kept independently for transfer and verification.
    pub(super) phase_rates: Arc<Mutex<BTreeMap<u64, PhaseRate>>>,
    /// The verifier's shared state — its notes and its answers are read here.
    pub(super) verifier: Arc<Mutex<VerifierState<S>>>,
    /// The journal's file, when the runner writes one.
    pub(super) journal: Option<JournalFile>,
    /// The sentences the run had to say.
    pub(super) notes: Vec<String>,
    /// The folders that were not copied, until a report or a caller takes
    /// them.
    pub(super) refused_trees: Vec<RefusedTree>,
    /// The store key of the host — what the journal carries as the target.
    pub(super) target: String,
    /// The actions the engine asked for and the backend has not answered yet.
    ///
    /// **The runner's own**, and not a local of one loop: the window's queue
    /// drives the engine **one round at a time**, and a round that ended with
    /// actions still in flight would drop them.
    pub(super) pending: VecDeque<Action>,
    /// The engine's **synthetic** clock — the runner's, and never a wall clock
    /// the engine reads (the engine stays sans-IO).
    pub(super) clock: Instant,
    /// The **wall clock** of the run — the moment the runner was built.
    ///
    /// It is not the engine's clock: the engine's is synthetic and moves a
    /// millisecond at a time, and the **latency** the log records is the
    /// time the person waited.
    pub(super) started: Instant,
    /// The **lanes** — the channels the files run on.
    ///
    /// Every file that is in flight has a lane of its own, and every lane is
    /// a thread of its own: the files move at the same time instead of
    /// queueing behind one another. The runner's **own** channel is not one of
    /// them — it is the channel the checks on the destination travel on, so
    /// that a check does not wait behind the bytes of a file.
    pub(super) workers: Vec<Worker>,
    /// The stop flags of the tasks, shared with whoever presses.
    pub(super) stops: TransferStops,
    /// What the lanes say back.
    pub(super) messages: mpsc::Receiver<LaneMessage>,
    /// The handle of the lane's own end of the conversation.
    pub(super) sender: mpsc::Sender<LaneMessage>,
    /// The last partial-progress message sent for each live task.
    pub(super) progress_published: Arc<Mutex<BTreeMap<u64, Instant>>>,
    /// The observer for live row progress, shared with each backend lane.
    pub(super) live_progress: Arc<Mutex<Option<LiveProgressSink>>>,
    /// The **specs** of the tasks, by the engine's identifier.
    ///
    /// A task is registered with the lane that will run it, and the lane is
    /// known only when the task starts.
    pub(super) specs: BTreeMap<u64, TransferSpec>,
    /// The tasks that are registered with their lane already.
    pub(super) registered: BTreeSet<u64>,
    /// The actions the lanes have not answered yet.
    pub(super) outstanding: usize,
    /// The ceiling on the bytes that move (`transfer.speed_limit_kib`), shared
    /// with the queue's other runners when the window sets it.
    pub(super) speed: Arc<emuterra_transfer::SpeedLimit>,
}

/// A lister that goes on past a folder below the root that cannot be listed.
struct PartialLister<'a, L> {
    backend: &'a mut L,
    root: RemotePath,
    unreadable: Vec<String>,
}

impl<L: emuterra_sshfs::TreeLister> emuterra_sshfs::TreeLister for PartialLister<'_, L> {
    fn entries(
        &mut self,
        dir: &RemotePath,
    ) -> Result<Vec<(Vec<u8>, emuterra_sshfs::EntryFacts)>, emuterra_sshfs::BackendError> {
        match self.backend.entries(dir) {
            Err(error) if *dir != self.root => {
                self.unreadable
                    .push(format!("the folder {dir} could not be read: {error}"));
                Ok(Vec::new())
            }
            listed => listed,
        }
    }
}

impl<S> TransferRunner<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// A runner over one channel.
    ///
    /// The **handshake** happens here: the client says `INIT`, the server
    /// answers with its version, and only then are the bytes moved.
    pub fn new(settings: &Settings, stream: S) -> Result<Self, TransferError> {
        let mut backend = SftpBackend::new(settings).map_err(backend_error)?;
        backend.add_channel(stream).map_err(backend_error)?;
        let level = LevelVerifier::from_settings(settings);
        let verify = level.level();
        let chunk_bytes = settings.int_or_default("transfer.chunk_size_kb").max(1) as usize * 1024;
        // The verifier reads through the **backend's** runtime: the client's
        // reader and writer tasks live there, and a read on a runtime that
        // nobody drives would wait for ever.
        let runtime = backend.shared_runtime();
        let client = backend.client(0);
        let files: Arc<Mutex<BTreeMap<u64, FileInfo>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let state = Arc::new(Mutex::new(VerifierState {
            level,
            client: Some(client),
            runtime: Some(runtime),
            files: Arc::clone(&files),
            chunk_bytes,
            notes: Vec::new(),
            reports: BTreeMap::new(),
        }));
        let mut engine = Engine::new(settings);
        engine.set_verifier(Box::new(Hook {
            state: Arc::clone(&state),
        }));
        // The runner's own channel is **lane zero**: a driver with one
        // channel has one lane, and every file runs on it.
        engine.set_channel_count(1);
        let (sender, messages) = mpsc::channel();
        let progress_published = Arc::new(Mutex::new(BTreeMap::new()));
        let live_progress = Arc::new(Mutex::new(None));
        backend.set_progress_callback(Some(chunk_progress_callback(
            sender.clone(),
            Arc::clone(&progress_published),
            Arc::clone(&live_progress),
        )));
        Ok(Self {
            engine,
            backend,
            settings: settings.clone(),
            verify,
            default_level: verify,
            progress: None,
            files,
            reported: BTreeMap::new(),
            phase_rates: Arc::new(Mutex::new(BTreeMap::new())),
            verifier: state,
            journal: None,
            notes: Vec::new(),
            refused_trees: Vec::new(),
            target: String::new(),
            pending: VecDeque::new(),
            clock: Instant::now(),
            started: Instant::now(),
            workers: Vec::new(),
            stops: TransferStops::default(),
            messages,
            sender,
            progress_published,
            live_progress,
            specs: BTreeMap::new(),
            registered: BTreeSet::new(),
            outstanding: 0,
            speed: Arc::new(emuterra_transfer::SpeedLimit::new(
                u64::try_from(settings.int_or_default("transfer.speed_limit_kib")).unwrap_or(0),
            )),
        })
    }

    /// Shares the **speed limit** with the window: one ceiling for every
    /// runner that holds the same [`emuterra_transfer::SpeedLimit`].
    pub fn set_speed_limit(&mut self, limit: Arc<emuterra_transfer::SpeedLimit>) {
        self.speed = limit;
    }

    /// The speed limit this runner obeys.
    pub fn speed_limit(&self) -> Arc<emuterra_transfer::SpeedLimit> {
        Arc::clone(&self.speed)
    }

    /// How long the next chunk is to be **held back**, if the speed limit
    /// says so. Only a read counts: every chunk is read exactly once.
    pub(super) fn speed_wait(&self, action: &Action) -> Option<Duration> {
        match action {
            Action::Read { len, .. } => self.speed.wait_for(*len, Instant::now()),
            _ => None,
        }
    }

    /// Moves a **waiting** task one place up or down the queue.
    pub fn move_task(&mut self, id: TaskId, up: bool) -> bool {
        self.engine.move_queued(id, up)
    }

    /// Adds a **lane**: another channel, with a thread of its own.
    ///
    /// ## What a lane is for
    ///
    /// A file that is transferred on a channel of its own does not wait for
    /// the round trips of the file that is transferred before it: the queue
    /// moves `transfer.parallel_files` files at the same time, and the time
    /// they take is the time of the slowest one instead of the sum of all of
    /// them.
    ///
    /// ## The handshake happens **here**
    ///
    /// The channel is opened on the thread that asks for it, so a server
    /// that refuses the channel is refused **loudly**: the caller gets the
    /// error instead of a lane that never answers.
    ///
    /// ## The lane is dropped with the runner
    ///
    /// The thread ends when the runner's handle is dropped: the lane's jobs
    /// are sent over a channel, and the sender is the runner's.
    pub fn add_lane(&mut self, stream: S) -> Result<(), TransferError> {
        let mut backend = SftpBackend::new(&self.settings).map_err(backend_error)?;
        backend.add_channel(stream).map_err(backend_error)?;
        let cancel = backend.cancellation_handle();
        let (jobs, inbox) = mpsc::channel::<Job>();
        let sender = self.sender.clone();
        backend.set_progress_callback(Some(chunk_progress_callback(
            sender.clone(),
            Arc::clone(&self.progress_published),
            Arc::clone(&self.live_progress),
        )));
        let handle = std::thread::Builder::new()
            .name("emuterra-transfer-lane".into())
            .spawn(move || {
                let mut backend = backend;
                // How many of the lane's notes have been sent already: only
                // the **new** ones travel, so a note is not said twice.
                let mut sent = 0usize;
                while let Ok(job) = inbox.recv() {
                    match job {
                        Job::Register { task, spec } => backend.register(task, spec),
                        Job::Perform { action, now, stop } => {
                            let task = action_task(&action);
                            backend.set_stop_flag(Some(stop));
                            let events = guarded_perform(task, || backend.perform(action, now));
                            let all = backend.notes();
                            let fresh: Vec<String> = all[sent.min(all.len())..].to_vec();
                            sent = all.len();
                            if sender
                                .send(LaneMessage::Events {
                                    events,
                                    notes: fresh,
                                })
                                .is_err()
                            {
                                // The runner is gone: the lane has nothing to
                                // answer to.
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(|error| TransferError::Backend(error.to_string()))?;
        self.workers.push(Worker {
            jobs,
            handle: Some(handle),
            cancel,
        });
        self.engine.set_channel_count(self.lanes());
        Ok(())
    }

    /// How many **file lanes** the runner has.
    ///
    /// The number is the number of the workers: a driver with no lane has the
    /// runner's own channel, and one file at a time.
    pub fn lanes(&self) -> usize {
        self.workers.len().max(1)
    }

    /// Shares the **flight budget** with the engine: the ceiling of files
    /// in flight across all the hosts whose engines hold the same account.
    /// The engine still answers its own controller and its own per-host
    /// ceiling; the budget is the number it may not push past together with
    /// the others.
    pub fn set_flight_budget(&mut self, budget: Arc<emuterra_transfer::FlightBudget>) {
        self.engine.set_flight_budget(budget);
    }

    /// Shares the window's **memory account** with the engine's lanes: the
    /// ceiling of `transfer.max_memory_mb` is the window's one budget
    /// across all its hosts, not one budget per host. `Budget` is an
    /// account of the same shape as the flight budget: the `Grant`s it
    /// hands out return their bytes when they are dropped, so an engine
    /// that dies mid-buffer gives them back by itself.
    pub fn set_memory_budget(&mut self, budget: emuterra_transfer::Budget) {
        self.engine.set_budget(budget);
    }

    /// The progress goes here.
    pub fn with_progress(mut self, sink: ProgressSink) -> Self {
        self.progress = Some(sink);
        self
    }

    /// The progress goes here — and the runner is **kept**.
    ///
    /// [`TransferRunner::with_progress`] takes the runner by value, and a
    /// caller that wants to run a second batch over the **same** connection
    /// (the `sftp` REPL, which browses and then moves files) cannot give the
    /// runner away in between. So the progress is set and cleared instead.
    pub fn set_progress(&mut self, sink: ProgressSink) {
        self.progress = Some(sink);
    }

    /// Observes partial SFTP writes before their enclosing chunk completes.
    pub fn set_live_progress(&mut self, sink: LiveProgressSink) {
        *self
            .live_progress
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(sink);
    }

    /// The progress stops going here.
    ///
    /// Dropping the sink is what ends the reporting, so this is also how a
    /// consumer is told that there is nothing more coming.
    pub fn clear_progress(&mut self) {
        self.progress = None;
    }

    /// The SFTP client of the runner's channel.
    ///
    /// It is the **same** client the backend moves the bytes with, and it is
    /// public because the backend is this crate's SFTP layer: a caller that
    /// needs an operation the engine does not use — a listing, a symbolic
    /// link, a `chmod` — asks the client and not a second implementation of
    /// the protocol.
    ///
    /// The client is cheap to clone and every operation takes `&self`, so the
    /// REPL and the engine may share it: **one** connection, **one**
    /// authentication, **one** channel.
    pub fn sftp_client(&self) -> SftpClient<S> {
        self.backend.client(0)
    }

    /// Cancels every in-flight SFTP request of this runner, on its own channel
    /// and on every lane.
    ///
    /// The requests wake even when both request deadlines are disabled; a
    /// queue worker that is being stopped calls this before detaching its
    /// thread.
    pub fn cancel_pending(&self) {
        self.backend.cancel_pending();
        for worker in &self.workers {
            (worker.cancel)();
        }
    }

    /// A thread-safe handle that cancels every in-flight request of this
    /// runner, including the lanes added after it was made.
    pub fn cancellation_handle(&self) -> Arc<dyn Fn() + Send + Sync> {
        let mut cancels: Vec<Arc<dyn Fn() + Send + Sync>> =
            vec![self.backend.cancellation_handle()];
        for worker in &self.workers {
            cancels.push(Arc::clone(&worker.cancel));
        }
        Arc::new(move || {
            for cancel in &cancels {
                cancel();
            }
        })
    }

    /// Takes the stop flags from the caller, which can then stop a chunk
    /// while this runner's thread is busy with it.
    pub fn set_stops(&mut self, stops: TransferStops) {
        self.stops = stops;
    }

    /// The runtime the backend's work runs on — **shared**.
    ///
    /// The client's reader and writer tasks live on it, so an operation made
    /// on another runtime waits for a task that nobody is driving. A caller
    /// outside this crate drives it through this handle.
    pub fn shared_runtime(&self) -> Arc<tokio::runtime::Runtime> {
        self.backend.shared_runtime()
    }

    /// The journal is written to this file.
    ///
    /// The file is written through the journal's own atomic writer, at most
    /// once per `transfer.journal_interval_ms` for progress, with immediate
    /// writes when tasks are queued and when the run finishes.
    pub fn with_journal(mut self, path: &Path) -> Self {
        let interval =
            emuterra_transfer::journal::JournalSettings::from_settings(&self.settings).interval;
        self.journal = Some(JournalFile::new(path.to_path_buf(), interval));
        self
    }

    /// The level the files are verified at.
    pub fn level(&self) -> Verify {
        self.verify
    }

    /// The settings the runner reads.
    ///
    /// They are the **person's own** settings — the ones the command was
    /// started with — and a caller that needs the verification level asks
    /// here instead of keeping a second copy of the schema's defaults.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Sets the level the files are verified at.
    ///
    /// The level is a fact of the **run** and not of the runner: the command
    /// line's `--verify` must reach the verifier, and the settings file is
    /// the default and not the answer. The **algorithm** stays the one the
    /// settings chose — a level says how far the bytes are compared and not
    /// with what.
    pub(super) fn set_level(&mut self, level: Verify) {
        {
            let mut state = self
                .verifier
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.level = LevelVerifier::new(level, state.level.algo());
        }
        self.verify = level;
    }

    /// The attributes of a file on the server.
    ///
    /// The runner's **own** client — the one the backend made — so a caller
    /// that needs to know a file's size before it queues the transfer asks
    /// here and does not open a second channel for the answer.
    pub fn stat_remote(&self, path: &RemotePath) -> Option<Attrs> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.stat(path)).ok()
    }

    /// The attributes of a file on the server — **or the server's refusal**.
    ///
    /// The difference between "there is no such file" and "the server said
    /// no" is a difference a person can act on, so the refusal is kept and
    /// not flattened into `None`.
    pub fn stat_remote_result(&self, path: &RemotePath) -> Result<Attrs, SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.stat(path))
    }

    /// The entries of a directory on the server.
    pub fn list_remote(&self, path: &RemotePath) -> Result<Vec<NameEntry>, SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.listdir(path))
    }

    /// The canonical form of a path on the server.
    pub fn realpath_remote(&self, path: &RemotePath) -> Result<RemotePath, SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.realpath(path))
    }

    /// Makes a directory on the server.
    pub fn mkdir_remote(&self, path: &RemotePath, attrs: &Attrs) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.mkdir(path, attrs))
    }

    /// Makes an empty file on the server; a name that is taken is refused and
    /// never truncated (`CREAT | EXCL`).
    pub fn create_remote_file(&self, path: &RemotePath) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(async {
            let flags = emuterra_sshfs::OpenFlags::new(
                emuterra_sshfs::OpenFlags::WRITE
                    | emuterra_sshfs::OpenFlags::CREAT
                    | emuterra_sshfs::OpenFlags::EXCL,
            );
            let handle = client.open(path, flags, &Attrs::empty()).await?;
            client.close(&handle).await
        })
    }

    /// Removes a file on the server.
    pub fn remove_remote(&self, path: &RemotePath) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.remove(path))
    }

    /// Removes the remote partial file belonging to one journal task.
    pub fn remove_remote_part(
        &self,
        destination: &str,
        transfer_id: &str,
    ) -> Result<(), SftpError> {
        let path = RemotePath::from_text(&emuterra_transfer::engine::part_file_name(
            destination,
            transfer_id,
        ));
        match self.remove_remote(&path) {
            Err(SftpError::Status {
                code: emuterra_sshfs::StatusCode::NoSuchFile,
                ..
            }) => Ok(()),
            result => result,
        }
    }

    /// Removes a directory on the server.
    pub fn rmdir_remote(&self, path: &RemotePath) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.rmdir(path))
    }

    /// Moves a file on the server.
    ///
    /// The **overwriting** rename when the server offers it: the v3 `RENAME`
    /// refuses an existing target, and a move onto an existing file is a
    /// thing a person asks for.
    pub fn rename_remote(&self, old: &RemotePath, new: &RemotePath) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        if client.server().supports("posix-rename@openssh.com") {
            return self
                .backend
                .runtime()
                .block_on(client.posix_rename(old, new));
        }
        self.backend.runtime().block_on(client.rename(old, new))
    }

    /// Makes a symbolic link on the server.
    pub fn symlink_remote(&self, target: &RemotePath, link: &RemotePath) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        self.backend
            .runtime()
            .block_on(client.symlink(target, link))
    }

    /// The target of a symbolic link on the server.
    pub fn readlink_remote(&self, path: &RemotePath) -> Result<RemotePath, SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.readlink(path))
    }

    /// Sets the attributes of a file on the server — the `chmod` of the CLI.
    pub fn setstat_remote(&self, path: &RemotePath, attrs: &Attrs) -> Result<(), SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.setstat(path, attrs))
    }

    /// The capacity of the file system the server holds the path on.
    pub fn statvfs_remote(&self, path: &RemotePath) -> Result<StatVfs, SftpError> {
        let client = self.backend.client(0);
        self.backend.runtime().block_on(client.statvfs(path))
    }

    /// Whether the server offers an extension.
    pub fn supports_extension(&self, name: &str) -> bool {
        self.backend.client(0).server().supports(name)
    }

    /// The sentences the run had to say.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = self.notes.clone();
        {
            let verifier = self
                .verifier
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            notes.extend(verifier.notes.iter().cloned());
        }
        notes.extend(self.backend.notes().iter().cloned());
        notes
    }

    /// Takes the folders that were refused since the last call — what a
    /// caller that queues and steps has to tell the person.
    pub fn take_refused_trees(&mut self) -> Vec<RefusedTree> {
        std::mem::take(&mut self.refused_trees)
    }

    /// Moves the files of the request.
    pub fn run(&mut self, request: &TransferRequest) -> TransferReport {
        // `sftp.copy_mode = resume` on a command line: every file continues
        // its shorter destination (the window asks per file instead).
        if self.settings.str_or_default("sftp.copy_mode") == "resume" {
            let resume = request
                .files
                .iter()
                .map(|file| file.local.clone())
                .collect();
            return self.run_resuming(request, &resume);
        }
        // The report speaks of this run only.
        self.refused_trees.clear();
        self.enqueue(request);
        self.drive();
        self.report()
    }

    /// [`Self::run`], continuing the shorter destination of every file in
    /// `resume` (the [`ConflictRule::Resume`](super::ConflictRule::Resume) of
    /// a command line: `sftp.copy_mode = resume`).
    pub fn run_resuming(
        &mut self,
        request: &TransferRequest,
        resume: &std::collections::BTreeSet<std::path::PathBuf>,
    ) -> TransferReport {
        self.refused_trees.clear();
        self.enqueue_resuming(request, resume);
        self.drive();
        self.report()
    }

    /// Puts the request's files into the queue — and moves **nothing**.
    ///
    /// ## Why this is a separate door
    ///
    /// Because the window's queue is **steered**: a person queues a
    /// transfer, watches it, pauses it and cancels it, and the engine's own
    /// verbs answer — `pause`, `resume`, `cancel` and `snapshot()`. A runner
    /// that could only move bytes in a **batch** would make the window's
    /// rows a **second** answer to "how far along is this file", and the two
    /// answers drift the moment one of them is updated and the other is not.
    ///
    /// ## The record is written **before** the first byte moves
    ///
    /// The journal is the file the command line's `emt transfer ls`
    /// reads, and a window that was killed with a task in the queue has to
    /// leave that task behind: the write happens here, not only when a run
    /// ends.
    pub fn enqueue(&mut self, request: &TransferRequest) -> Vec<TaskId> {
        self.enqueue_resuming(request, &BTreeSet::new())
    }

    /// [`TransferRunner::enqueue`], where the files whose **local** path is in
    /// `resume` continue a **shorter destination** instead of replacing it.
    ///
    /// The destination's whole chunks are kept: the file is renamed to the
    /// transfer's own part file and its chunks are marked done, and the engine
    /// measures the part file before it trusts them. A destination that is
    /// not shorter than the source, or shorter than one chunk, or a part file
    /// that is in the way, is **replaced** as an ordinary copy would, and the
    /// run says so. The first bytes of the destination are **not** compared
    /// with the source: the verification at the end is what catches a
    /// destination that was not a prefix of it.
    pub fn enqueue_resuming(
        &mut self,
        request: &TransferRequest,
        resume: &BTreeSet<PathBuf>,
    ) -> Vec<TaskId> {
        self.target = request.target.clone();
        // The **level** is the request's own: the command line's `--verify`
        // must reach the verifier and not only the settings file. The
        // algorithm stays the one the settings chose.
        self.set_level(request.verify);
        // The **trees** are turned into ordinary files first, so a folder is
        // copied by the same code a single file is.
        let mut files: Vec<TransferFile> = request.files.clone();
        let (tree_files, mut refused, notes) = self.expand_trees(request);
        for note in notes {
            self.notes.push(note);
        }
        files.extend(tree_files);
        if matches!(request.direction, Direction::Download) {
            for file in &files {
                let parent = file.local.parent().unwrap_or_else(|| Path::new(""));
                if let Err(error) = emuterra_fsutil::check_no_link_below(parent, &file.local) {
                    refused.entry(file.local.clone()).or_insert_with(|| {
                        format!("{} was not written: {error}", file.local.display())
                    });
                }
            }
        }
        // **Two destinations that are one file.**
        //
        // A download's destination is on **this** machine, and this machine's
        // volume may answer `summary-A.txt` and `summary-a.txt` with the same
        // file — the ordinary NTFS case, and the way a folder pulled off a
        // case-sensitive server comes back one file short. The engine cannot see
        // it coming: each task writes into a part file of its own and the second
        // replace lands on the first and **wins**, so the run reported *two files
        // moved* about a directory that holds one, and whose bytes belong to
        // whichever task finished last.
        //
        // The runner therefore refuses the **later** name, before a byte moves,
        // in a sentence that carries both of them: a person who asked for two
        // files is told that one of them was not written, and is free to re-run
        // it under a name this volume can hold. Refusing the later one rather
        // than the pair keeps the ordinary case (two tasks with **identical**
        // destinations, which the queue has always carried as two transfers)
        // exactly as it was.
        //
        // The fold is a **question to the file system** and not a guess from the
        // operating system's name — a case-sensitive NTFS directory is a thing,
        // and an ext4 folds nothing — and it is asked only when the request
        // itself carries two names that differ by case alone.
        let folds = matches!(request.direction, Direction::Download) && volume_folds_case(&files);
        let mut folded: BTreeMap<String, String> = BTreeMap::new();
        let mut ids = Vec::with_capacity(files.len());
        for file in &files {
            let spec = TransferSpec {
                direction: request.direction.backend(),
                remote: file.remote.clone(),
                remote_display: file.remote.to_string(),
                local: file.local.clone(),
                local_display: file.local.to_string_lossy().into_owned(),
                size: file.size,
                mtime: file.mtime,
            };
            let (source, destination, source_side, destination_side) = match request.direction {
                Direction::Upload => (
                    spec.local_display.clone(),
                    spec.remote_display.clone(),
                    Side::Local,
                    Side::Remote,
                ),
                Direction::Download => (
                    spec.remote_display.clone(),
                    spec.local_display.clone(),
                    Side::Remote,
                    Side::Local,
                ),
            };
            let mut task = FileTask::new(source, destination, file.size)
                .with_session(request.session.clone())
                .with_sides(source_side, destination_side)
                .with_mtime(file.mtime);
            if resume.contains(&file.local) {
                if let Some((chunk_size, chunks)) = self.prepare_resume(request.direction, file) {
                    task = task.with_done_chunks(chunk_size, chunks);
                }
            }
            let id = self.engine.enqueue(task);
            // The **spec** is kept, and not registered yet: the lane a task
            // runs on is known when the task **starts**, and the task is
            // registered with that lane then (see `dispatch`).
            self.specs.insert(id.0, spec);
            self.remember(id, request, file);
            ids.push(id);
            if let Some(reason) = refused.remove(&file.local) {
                self.notes.push(reason.clone());
                self.pending.extend(self.engine.handle(
                    Event::Failed {
                        task: id,
                        chunk: None,
                        error: emuterra_transfer::engine::TransferError::Permanent(reason),
                    },
                    self.clock,
                ));
                continue;
            }
            if folds {
                let key = file.local.to_string_lossy().to_lowercase();
                if let Some(first) = folded.insert(key, file.local.display().to_string()) {
                    // The task is failed **at the queue**, before the backend is
                    // asked for anything: it is a row of the report and of the
                    // window's queue, and not a sentence in a log nobody reads.
                    let reason = format!(
                        "`{first}` and `{}` are one file on this volume, which does not tell a                          name apart by case: the second file was not written",
                        file.local.display()
                    );
                    self.notes.push(reason.clone());
                    // **Asked now, not at the next round.** The engine's own
                    // dispatch takes queued tasks in order, and an event that
                    // only reaches it on the following round loses to a task
                    // that has already been handed to a lane — the refusal
                    // would then arrive as a no-op and the file would land
                    // anyway. Handling the event here makes the second name
                    // fail before anything is written.
                    let refused = self.engine.handle(
                        Event::Failed {
                            task: id,
                            chunk: None,
                            error: emuterra_transfer::engine::TransferError::Permanent(reason),
                        },
                        self.clock,
                    );
                    self.pending.extend(refused);
                    continue;
                }
            }
        }
        // The **record first**: a window that is killed now leaves the tasks
        // behind, and a resume finds them. Queueing is not throttled by the
        // progress interval: an empty idle snapshot may have just been saved.
        self.write_journal(true);
        ids
    }

    /// Makes a **shorter destination** the part file of its own transfer, and
    /// answers the chunks that are in it (see [`TransferRunner::enqueue_resuming`]).
    ///
    /// `None` is "replace it": nothing is renamed and the run's notes say why.
    fn prepare_resume(
        &mut self,
        direction: Direction,
        file: &TransferFile,
    ) -> Option<(u64, Vec<u64>)> {
        let chunk_size = (self
            .settings
            .int_or_default("transfer.chunk_size_kb")
            .max(1) as u64)
            * 1024;
        let have = match direction {
            Direction::Download => std::fs::metadata(&file.local).ok().map(|m| m.len()),
            Direction::Upload => self.stat_remote(&file.remote).and_then(|attrs| attrs.size),
        }?;
        if have >= file.size {
            self.notes.push(format!(
                "{} is not shorter than its source, so it was replaced, not resumed",
                file.local.display()
            ));
            return None;
        }
        let whole = have / chunk_size;
        if whole == 0 {
            return None;
        }
        let (source, destination) = match direction {
            Direction::Upload => (
                file.local.to_string_lossy().into_owned(),
                file.remote.to_string(),
            ),
            Direction::Download => (
                file.remote.to_string(),
                file.local.to_string_lossy().into_owned(),
            ),
        };
        let part = emuterra_transfer::part_file_name(
            &destination,
            &emuterra_transfer::transfer_id(&destination, &source),
        );
        let renamed = match direction {
            Direction::Download => {
                let part_path =
                    emuterra_sshfs::path::local_write_path(&file.local, &destination, &part);
                if part_path.exists() {
                    Err("a part file of this transfer is already there".to_string())
                } else {
                    std::fs::rename(&file.local, &part_path).map_err(|error| error.to_string())
                }
            }
            Direction::Upload => {
                emuterra_sshfs::path::remote_write_path(&file.remote, &destination, &part).and_then(
                    |part_path| {
                        self.rename_remote(&file.remote, &part_path)
                            .map_err(|error| error.to_string())
                    },
                )
            }
        };
        match renamed {
            Ok(()) => Some((chunk_size, (0..whole).collect())),
            Err(reason) => {
                self.notes.push(format!(
                    "{} could not be resumed ({reason}), so it was replaced",
                    file.local.display()
                ));
                None
            }
        }
    }

    /// **One round** of the engine's work, and the record of it.
    ///
    /// The window's frame is the caller: it asks for a round, draws the
    /// rows the engine's snapshot holds and asks again. `now` is the
    /// **caller's** time — the engine never reads a clock of its own.
    ///
    /// It answers whether there is **still work to do**, so a caller can stop
    /// asking when the queue is empty.
    pub fn step(&mut self, now: Instant) -> bool {
        if now > self.clock {
            self.clock = now;
        }
        self.drive_round();
        // The **record** is written while the queue lives, and the journal's
        // own interval decides how often.
        self.write_journal(false);
        !self.engine.is_idle()
    }

    /// **One action** of the engine's work — the steerable grain.
    ///
    /// [`step`](Self::step) drives a whole round: it takes the engine's actions
    /// and follows every event to the next action before it returns. That is
    /// the right grain for a batch, and the wrong one for a **queue the person
    /// steers**: a pause sent while a round runs is read only after the round
    /// has finished, and a round that carries a whole file cannot be paused at
    /// all.
    ///
    /// So a front end that answers a pause between two chunks calls this: one
    /// action, its events, the journal's record, and the answer "is there more
    /// to do". The final snapshot is flushed when the last action makes the
    /// queue idle, even when the progress interval has not elapsed.
    pub fn step_one(&mut self, now: Instant) -> bool {
        let was_busy = !self.engine.is_idle() || !self.pending.is_empty() || self.outstanding > 0;
        if now > self.clock {
            self.clock = now;
        }
        if self.pending.is_empty() {
            let actions = self.engine.handle(Event::Tick, self.clock);
            self.pending.extend(actions);
        }
        if let Some(action) = self.pending.pop_front() {
            if let Some(wait) = self.speed_wait(&action) {
                // The speed limit holds the chunk back: it stays at the front
                // and the caller is told there is more to do, so a pause or a
                // cancel sent meanwhile lands within one slice.
                self.pending.push_front(action);
                std::thread::sleep(wait.min(Duration::from_millis(20)));
            } else {
                self.note_write_path(&action);
                self.dispatch(action);
            }
        }
        // The answers of the lanes that are already there are taken in; a
        // lane that is still working is waited for a little, so that a caller
        // that asks again and again does not spin on an empty queue.
        if self.pending.is_empty() && self.outstanding > 0 {
            self.wait_for_lanes(Duration::from_millis(5));
        } else {
            self.collect_lanes();
        }
        self.report_progress();
        let busy = !self.engine.is_idle() || !self.pending.is_empty() || self.outstanding > 0;
        if was_busy && !busy {
            self.flush_journal();
        } else {
            self.write_journal(false);
        }
        busy
    }

    /// Pauses a task — and the **journal** says so at once.
    ///
    /// The journal is the **one** answer: a task that is paused in the
    /// window is paused for the command line's `emt transfer ls` too,
    /// and a resume offers it.
    pub fn pause_task(&mut self, id: TaskId) -> bool {
        self.stops.stop(id);
        let paused = self.engine.pause(id);
        if paused {
            self.write_journal(true);
        } else {
            self.stops.reset(id);
        }
        paused
    }

    /// Starts a paused task again.
    pub fn resume_task(&mut self, id: TaskId) -> bool {
        self.stops.reset(id);
        let resumed = self.engine.resume(id);
        if resumed {
            self.write_journal(true);
        }
        resumed
    }

    /// Stops a task for good.
    pub fn cancel_task(&mut self, id: TaskId) -> bool {
        self.stops.stop(id);
        let cancelled = self.engine.cancel(id);
        if cancelled {
            self.write_journal(true);
        }
        cancelled
    }

    /// Removes a **finished** task from the queue **and** from the journal
    /// file, so neither a new transfer nor a restart brings its row back.
    ///
    /// A task that can still move is refused (`false`).
    pub fn forget_task(&mut self, id: TaskId) -> bool {
        // The journal's identity of the task is the id `journal_of` writes: the destination and the source.
        if !self.engine.forget(id) {
            return false;
        }
        let info = self
            .files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id.0);
        let journal_id = info.map(|info| {
            let (source, destination) = match info.direction {
                Direction::Upload => (
                    info.local.to_string_lossy().into_owned(),
                    info.remote.to_string(),
                ),
                Direction::Download => (
                    info.remote.to_string(),
                    info.local.to_string_lossy().into_owned(),
                ),
            };
            (
                emuterra_transfer::transfer_id(&destination, &source),
                self.target.clone(),
            )
        });
        self.phase_rates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id.0);
        self.specs.remove(&id.0);
        self.registered.remove(&id.0);
        self.reported.remove(&id.0);
        if let (Some((journal_id, target)), Some(writer)) = (journal_id, self.journal.as_mut()) {
            let removed = writer.transact(Instant::now(), true, |mut journal| {
                journal.remove_task(&journal_id, &target).map(|_| journal)
            });
            if let Err(error) = removed {
                self.notes
                    .push(format!("the journal could not be written: {error}"));
            }
        }
        true
    }

    /// Stops **every** task, and says which ones were stopped.
    ///
    /// The **ids** are the ones that were there, so the caller can tell the
    /// person what the answer did.
    pub fn cancel_all_tasks(&mut self) -> Vec<TaskId> {
        let ids: Vec<TaskId> = self.engine.task_ids().collect();
        let mut stopped = Vec::new();
        self.stops.stop_all();
        for id in &ids {
            if self.engine.cancel(*id) {
                stopped.push(*id);
            }
        }
        if !stopped.is_empty() {
            self.write_journal(true);
        }
        stopped
    }

    /// The engine's own view of the tasks — what the queue's rows are made
    /// of.
    pub fn snapshot(&self) -> Vec<TaskView> {
        self.engine.snapshot()
    }

    /// The views of the tasks `keep` answers for; none is built for the rest.
    pub fn snapshot_of(&self, keep: impl Fn(TaskId) -> bool) -> Vec<TaskView> {
        self.engine.snapshot_of(keep)
    }

    /// The two paths of a task and the facts of its source.
    pub fn task_file(&self, id: TaskId) -> Option<CopiedFile> {
        self.specs.get(&id.0).map(|spec| CopiedFile {
            local: spec.local.clone(),
            remote: spec.remote.to_string(),
            size: spec.size,
            mtime: spec.mtime,
        })
    }

    /// Why a finished task was not verified as asked, when it was not.
    pub fn verification_shortfall(&self, id: TaskId) -> Option<String> {
        let verifier = self
            .verifier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match verifier.reports.get(&id.0) {
            Some(report) if report.passed && report.level == self.verify => None,
            Some(report) => Some(
                report
                    .note
                    .clone()
                    .or_else(|| report.detail.clone())
                    .unwrap_or_else(|| report.level.name().to_string()),
            ),
            None if self.verify == Verify::Off => None,
            None => Some(Verify::Off.name().to_string()),
        }
    }

    /// Whether the engine still holds a task.
    pub fn has_task(&self, id: TaskId) -> bool {
        self.engine.task_ids().any(|held| held == id)
    }

    /// The identifiers of the tasks the engine holds.
    pub fn task_ids(&self) -> Vec<TaskId> {
        self.engine.task_ids().collect()
    }

    /// Each task's identifier with a number that changes when its view would.
    pub fn task_marks(&self) -> impl Iterator<Item = (TaskId, u64)> + '_ {
        self.engine.task_marks()
    }

    /// How many task views have been built — the cost of watching the queue.
    pub fn views_built(&self) -> u64 {
        self.engine.views_built()
    }

    /// The journal of the engine's current state — the file the command line
    /// reads.
    pub fn journal(&self) -> Journal {
        self.journal_of()
    }

    /// The files of the request's **trees** — a tree is a list of ordinary
    /// files.
    ///
    /// The **folders** are made before the files are written: a file cannot
    /// be written into a folder that is not there, and a copy of a tree that
    /// stops at the first missing folder is a copy of nothing.
    ///
    /// A tree that cannot be walked is a **note**, not a fault of the whole
    /// run: the other files of the request are still moved, and the note says
    /// why the tree is not there.
    pub(super) fn expand_trees(
        &mut self,
        request: &TransferRequest,
    ) -> (Vec<TransferFile>, BTreeMap<PathBuf, String>, Vec<String>) {
        let mut files: Vec<TransferFile> = Vec::new();
        let mut refused: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut notes: Vec<String> = Vec::new();
        // The folders this run has seen or made on the server.
        let mut known: BTreeSet<Vec<u8>> = BTreeSet::new();
        for tree in &request.trees {
            match request.direction {
                Direction::Upload => match walk_local_tree(&tree.local, self.max_depth()) {
                    Ok(local) => {
                        // The **merge**: the files that are already under the
                        // root on the server, asked before anything is made.
                        // Only a rule that keeps some of them needs them.
                        let existing = if tree.conflict == ConflictRule::Overwrite {
                            BTreeMap::new()
                        } else {
                            let wanted = local.files.iter().map(|file| file.relative.as_slice());
                            match self.remote_files_under(&tree.remote, wanted) {
                                Ok(existing) => existing,
                                Err(reason) => {
                                    self.refused_trees.push(RefusedTree {
                                        destination: tree.remote.to_string(),
                                        reason,
                                        source_unread: false,
                                    });
                                    continue;
                                }
                            }
                        };
                        // The tree's **root** is made on the server **before**
                        // its files: a file cannot be written into a folder
                        // that is not there, and SFTP v3 has no "mkdir -p" —
                        // a server creates no parents (OpenSSH's own
                        // `sftp-server` refuses an `open` in a folder that is
                        // not there), so the root is made **one level at a
                        // time**.
                        if let Err(error) = self.make_remote_folder(&tree.remote, &mut known) {
                            notes.push(format!(
                                "the folder {} could not be made on the server: {error}",
                                tree.remote
                            ));
                        }
                        for directory in &local.directories {
                            let path = join_remote_path(&tree.remote, directory);
                            if let Err(error) = self.make_remote_folder(&path, &mut known) {
                                if !already_there(&error) {
                                    notes.push(format!(
                                        "the folder {path} could not be made on the server: {error}"
                                    ));
                                }
                            }
                        }
                        for file in local.files {
                            let remote = join_remote_path(&tree.remote, &file.relative);
                            // A file that is on **both** sides follows the
                            // person's own conflict choice: the **skip**
                            // leaves the destination as it is, and the run
                            // says which file it did not copy.
                            if leaves_destination(
                                tree.conflict,
                                existing.get(&file.relative),
                                file.mtime,
                            ) {
                                notes.push(format!(
                                    "the file {remote} is there already, and it was left as it is"
                                ));
                                continue;
                            }
                            files.push(TransferFile {
                                local: file.path,
                                remote,
                                size: file.size,
                                mtime: file.mtime,
                            });
                        }
                        notes.extend(local.skipped);
                        self.refuse_unread(tree.remote.to_string(), local.unreadable);
                    }
                    Err(reason) => self.refuse_unread(tree.remote.to_string(), vec![reason]),
                },
                Direction::Download => match self.walk_source(&tree.remote) {
                    Ok((walk, mut unreadable)) => {
                        for skipped in &walk.skipped {
                            let sentence = format!(
                                "{} was not copied: {}",
                                String::from_utf8_lossy(&skipped.relative),
                                skipped.reason
                            );
                            // A part left out for its depth or the walk's
                            // bound is missing like one that was not readable.
                            if skipped.reason.starts_with("the tree is deeper")
                                || skipped.reason.starts_with("the walk stopped")
                            {
                                unreadable.push(sentence);
                            } else {
                                notes.push(sentence);
                            }
                        }
                        self.refuse_unread(tree.local.display().to_string(), unreadable);
                        // The **merge**: the files that are already under the
                        // root on this machine, asked before anything is made.
                        let existing = if tree.conflict == ConflictRule::Overwrite {
                            BTreeMap::new()
                        } else {
                            match local_files_under(&tree.local, self.max_depth()) {
                                Ok(existing) => existing,
                                Err(reason) => {
                                    self.refused_trees.push(RefusedTree {
                                        destination: tree.local.display().to_string(),
                                        reason,
                                        source_unread: false,
                                    });
                                    continue;
                                }
                            }
                        };
                        // The tree's **root** is made **before** its files: a
                        // file cannot be written into a folder that is not
                        // there, and a **flat** folder — one that holds files
                        // and no subfolder — has no subfolder whose creation
                        // would make the root as a side effect.
                        if let Err(error) = std::fs::create_dir_all(&tree.local) {
                            notes.push(format!(
                                "the folder {} could not be made: {error}",
                                tree.local.display()
                            ));
                        }
                        for directory in &walk.directories {
                            match local_path_of(&tree.local, &directory.relative) {
                                Ok(path) => {
                                    if let Err(error) = std::fs::create_dir_all(&path) {
                                        notes.push(format!(
                                            "the folder {} could not be made: {error}",
                                            path.display()
                                        ));
                                    }
                                }
                                Err((path, reason)) => notes.push(format!(
                                    "the folder {} could not be made: {reason}",
                                    path.display()
                                )),
                            }
                        }
                        for file in &walk.files {
                            let local = match local_path_of(&tree.local, &file.relative) {
                                Ok(path) => path,
                                Err((path, reason)) => {
                                    refused.insert(path.clone(), reason);
                                    files.push(TransferFile {
                                        local: path,
                                        remote: file.remote.clone(),
                                        size: file.size,
                                        mtime: file.mtime,
                                    });
                                    continue;
                                }
                            };
                            // A file that is on **both** sides follows the
                            // person's own conflict choice.
                            if leaves_destination(
                                tree.conflict,
                                existing.get(&file.relative),
                                file.mtime,
                            ) {
                                notes.push(format!(
                                    "the file {} is there already, and it was left as it is",
                                    local.display()
                                ));
                                continue;
                            }
                            files.push(TransferFile {
                                local,
                                remote: file.remote.clone(),
                                size: file.size,
                                mtime: file.mtime,
                            });
                        }
                    }
                    Err(error) => self.refuse_unread(
                        tree.local.display().to_string(),
                        vec![format!(
                            "the folder {} could not be read: {error}",
                            tree.remote
                        )],
                    ),
                },
            }
        }
        (files, refused, notes)
    }

    /// Records that the copy to `destination` lacks what `unreadable` names.
    fn refuse_unread(&mut self, destination: String, unreadable: Vec<String>) {
        if !unreadable.is_empty() {
            self.refused_trees.push(RefusedTree {
                destination,
                reason: unreadable.join("; "),
                source_unread: true,
            });
        }
    }

    /// Walks a tree on the server. A folder below `root` that cannot be
    /// listed is named in the second value and the rest is still walked.
    fn walk_source(
        &mut self,
        root: &RemotePath,
    ) -> Result<(emuterra_sshfs::Tree, Vec<String>), emuterra_sshfs::BackendError> {
        let follow = self.settings.bool_or_default("sftp.follow_symlinks");
        let depth = self.max_depth();
        let mut lister = PartialLister {
            backend: &mut self.backend,
            root: root.clone(),
            unreadable: Vec::new(),
        };
        let walk = emuterra_sshfs::walk_tree(&mut lister, root, follow, depth)?;
        Ok((walk, lister.unreadable))
    }

    /// The depth a copied tree may be — `transfer.max_depth`.
    pub(super) fn max_depth(&self) -> usize {
        self.settings.int_or_default("transfer.max_depth").max(1) as usize
    }

    /// Makes a folder on the server, **with its parents**.
    ///
    /// SFTP v3 has no `mkdir -p`: a `mkdir` whose parent is missing fails,
    /// exactly as it fails on OpenSSH's own `sftp-server` — the server does
    /// **not** create parents. A tree's root is therefore made **one level
    /// at a time**, and a folder that is **already there** is not a fault
    /// (SFTP v3 has no code for it, so the server's own sentence is the
    /// signal — the rule `already_there` states).
    ///
    /// `known` holds the folders already seen or made; they are not asked
    /// about again, and every folder found or made here joins it.
    pub(super) fn make_remote_folder(
        &mut self,
        path: &RemotePath,
        known: &mut BTreeSet<Vec<u8>>,
    ) -> Result<(), SftpError> {
        let bytes = path.as_bytes();
        let mut prefix: Vec<u8> = Vec::new();
        if bytes.first() == Some(&b'/') {
            prefix.push(b'/');
        }
        for component in bytes.split(|byte| *byte == b'/') {
            if component.is_empty() {
                continue;
            }
            if !prefix.is_empty() && !prefix.ends_with(b"/") {
                prefix.push(b'/');
            }
            prefix.extend_from_slice(component);
            let current = RemotePath::new(prefix.clone());
            // A folder that is already there is not made again: OpenSSH's
            // `sftp-server` answers a `mkdir` of one with the bare
            // `SSH_FX_FAILURE` ("Failure"), which no sentence can tell from
            // any other failure. So the folder is asked about first, and a
            // failed `mkdir` is forgiven only when a `stat` then shows a
            // directory.
            if known.contains(&prefix) {
                continue;
            }
            if self.remote_is_directory(&current) {
                known.insert(prefix.clone());
                continue;
            }
            if let Err(error) = self.mkdir_remote(&current, &Attrs::empty()) {
                let there = self.remote_is_directory(&current);
                if !already_there(&error) && !there {
                    return Err(error);
                }
                if !there {
                    continue;
                }
            }
            known.insert(prefix.clone());
        }
        Ok(())
    }

    /// Whether `path` exists on the server and is a directory.
    pub(super) fn remote_is_directory(&self, path: &RemotePath) -> bool {
        match self.stat_remote(path) {
            Some(attrs) => attrs
                .permissions
                .is_some_and(|mode| mode & 0o170_000 == 0o040_000),
            None => false,
        }
    }

    /// The files that are already under a remote root — the **merge**'s
    /// other side.
    ///
    /// The key is the path **below** the root, so it is the same key the
    /// walk of the source uses and the two are compared without a path
    /// being built twice. A root that is not there has no files. It is an
    /// error when the root cannot be walked, or when the walk left out
    /// something that one of the `wanted` paths would be written to or through.
    pub(super) fn remote_files_under<'a>(
        &mut self,
        root: &RemotePath,
        wanted: impl Iterator<Item = &'a [u8]>,
    ) -> Result<BTreeMap<Vec<u8>, u64>, String> {
        let walk = match self.backend.walk_tree(root) {
            Ok(walk) => walk,
            Err(error) => {
                return match self.stat_remote_result(root) {
                    Err(SftpError::Status {
                        code: emuterra_sshfs::StatusCode::NoSuchFile,
                        ..
                    }) => Ok(BTreeMap::new()),
                    _ => Err(error.to_string()),
                }
            }
        };
        let left_out: BTreeMap<&[u8], &str> = walk
            .skipped
            .iter()
            .map(|skipped| (skipped.relative.as_slice(), skipped.reason.as_str()))
            .collect();
        // A walk that ran out of its budget has dropped more than it names.
        if let Some(reason) = left_out
            .values()
            .find(|reason| reason.starts_with("the walk stopped"))
        {
            return Err((*reason).to_string());
        }
        for path in wanted {
            let ends = (0..path.len())
                .filter(|at| path[*at] == b'/')
                .chain([path.len()]);
            for end in ends {
                if let Some(reason) = left_out.get(&path[..end]) {
                    return Err(format!(
                        "{}: {reason}",
                        String::from_utf8_lossy(&path[..end])
                    ));
                }
            }
        }
        Ok(walk
            .files
            .into_iter()
            .map(|file| (file.relative, file.mtime))
            .collect())
    }

    /// Puts the tasks of a **journal** back into the queue and moves them.
    ///
    /// The rule is the journal's ([`emuterra_transfer::Journal::restore`]):
    /// which tasks are offered, which sources are refused and which chunks are
    /// still to do are decided there and nowhere else.
    pub fn resume(&mut self, journal: &Journal) -> TransferReport {
        // A resume carries **no level** of its own — the journal has no field
        // for one — so the level is the one the settings chose. A runner that
        // ran a request before would otherwise keep that request's level, and
        // the journal's task would be verified at a level nobody asked for.
        self.set_level(self.default_level);
        // The facts of every source are gathered **before** the engine is
        // asked, because the engine borrows itself while it restores and the
        // backend cannot be borrowed at the same time.
        let facts = self.source_facts_of(journal);
        let results = self.engine.restore(journal, |task| {
            facts
                .iter()
                .find(|(id, _)| id == &task.id)
                .map(|(_, facts)| *facts)
        });
        for result in results {
            let emuterra_transfer::RestoreResult::Resumed {
                id,
                journal_id,
                task,
            } = &result
            else {
                continue;
            };
            // A task the **person** paused stays paused when the program
            // starts again — but this is not a start: the person asked for
            // this transfer to be run, so it is run.
            if task.state == JournalState::Paused {
                self.stops.reset(*id);
                self.engine.resume(*id);
            }
            let Some(task) = journal.task(journal_id) else {
                continue;
            };
            let Some(spec) = spec_of_journal_task(task) else {
                continue;
            };
            // The report names the files it counts: a resumed task is one of
            // them (it used to be missing, and "0 file(s) moved" was printed
            // for a resume that had moved them).
            let direction = direction_of(task.direction);
            let name = match direction {
                Direction::Upload => task.remote.clone(),
                Direction::Download => task.local.clone(),
            };
            self.files
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(
                    id.0,
                    FileInfo {
                        name,
                        local: PathBuf::from(&task.local),
                        remote: RemotePath::from_text(&task.remote),
                        direction,
                        size: task.size,
                        mtime: u64::try_from(task.mtime).unwrap_or(0),
                        write_path: None,
                    },
                );
            self.specs.insert(id.0, spec);
            if self.target.is_empty() {
                self.target = task.target.clone();
            }
        }
        self.drive();
        self.report()
    }

    /// What the source of every task of the journal looks like **now**.
    ///
    /// The two facts a resume checks — the size and the modification time, in
    /// the units the journal recorded them.
    pub(super) fn source_facts_of(&self, journal: &Journal) -> Vec<(String, SourceFacts)> {
        let client = self.backend.client(0);
        // The **backend's** runtime: the client's reader and writer tasks live
        // there, and a read on a runtime nobody drives waits for ever.
        let runtime = self.backend.shared_runtime();
        let mut facts = Vec::new();
        for task in journal.tasks() {
            let direction = direction_of(task.direction);
            let measured = match direction {
                Direction::Upload => {
                    std::fs::metadata(&task.local)
                        .ok()
                        .map(|metadata| SourceFacts {
                            size: metadata.len(),
                            mtime: mtime_seconds(&metadata),
                        })
                }
                Direction::Download => {
                    let path = RemotePath::from_text(&task.remote);
                    runtime
                        .block_on(client.stat(&path))
                        .ok()
                        .map(|attrs| SourceFacts {
                            size: attrs.size.unwrap_or(0),
                            mtime: i64::from(attrs.mtime.unwrap_or(0)),
                        })
                }
            };
            if let Some(measured) = measured {
                facts.push((task.id.clone(), measured));
            }
        }
        facts
    }

    /// Remembers what is known about a task.
    pub(super) fn remember(&mut self, id: TaskId, request: &TransferRequest, file: &TransferFile) {
        let name = match request.direction {
            Direction::Upload => file.remote.to_string(),
            Direction::Download => file.local.to_string_lossy().into_owned(),
        };
        let info = FileInfo {
            name,
            local: file.local.clone(),
            remote: file.remote.clone(),
            direction: request.direction,
            size: file.size,
            mtime: file.mtime,
            write_path: None,
        };
        self.files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.0, info);
    }

    /// The loop: the engine is asked, the backend does, the answers go back.
    ///
    /// The clock is **synthetic**: the engine never reads one, so a backoff is
    /// waited out by moving the time and not by sleeping.
    pub(super) fn drive(&mut self) {
        let mut quiet = 0usize;
        let mut mark = self.engine.progress_mark();
        // The time the runner has **waited** for a lane without any progress:
        // the product's own stall window says when a lane that never answers
        // is a fault.
        let stall = Duration::from_millis(
            self.settings
                .int_or_default("transfer.timeout.stall_ms")
                .max(1000) as u64,
        );
        let mut waited = Duration::ZERO;
        loop {
            self.drive_round();
            if self.engine.is_idle() && self.outstanding == 0 {
                break;
            }
            if self.pending.is_empty() {
                // Nothing is happening: let the backoff of a waiting chunk pass.
                // A lane that is still working is waited for — the wait is the
                // **only** place the runner sleeps.
                let before = Instant::now();
                if !self.wait_for_lanes(Duration::from_millis(50)) {
                    self.clock += Duration::from_millis(50);
                }
                waited += before.elapsed();
                if waited > stall {
                    // A lane that never answers: every unfinished file fails,
                    // and the caller gets the normal failed result.
                    self.engine
                        .fail_stalled("the transfer stopped making progress", self.clock);
                    break;
                }
            }
            let now_mark = self.engine.progress_mark();
            if now_mark != mark {
                mark = now_mark;
                quiet = 0;
                waited = Duration::ZERO;
            } else {
                quiet += 1;
                if quiet > MAX_QUIET_ROUNDS {
                    // A backend that never answers: every unfinished file
                    // fails, and the caller gets the normal failed result.
                    self.engine
                        .fail_stalled("the transfer stopped making progress", self.clock);
                    break;
                }
            }
        }
        self.flush_journal();
    }

    /// **One round** of the loop: the engine is asked, the backend does, the
    /// answers go back.
    ///
    /// The round is a function of its own because the window's queue drives
    /// the engine **one round at a time**: a runner that could only move
    /// bytes in a batch would make the queue a second answer, and the queue's
    /// own rows would have to be kept up to date by hand.
    pub(super) fn drive_round(&mut self) {
        let mut actions = std::mem::take(&mut self.pending);
        actions.extend(self.engine.handle(Event::Tick, self.clock));
        loop {
            for action in actions.drain(..) {
                // A batch run has no caller to answer in between: it waits the
                // limit out here, in slices.
                while let Some(wait) = self.speed_wait(&action) {
                    std::thread::sleep(wait.min(Duration::from_millis(50)));
                }
                self.note_write_path(&action);
                self.dispatch(action);
            }
            // The answers of the lanes — and of the runner's own lane — may
            // bring new actions, and the round goes on until there is none.
            let _ = self.collect_lanes();
            actions = std::mem::take(&mut self.pending);
            if actions.is_empty() {
                break;
            }
        }
        self.report_progress();
        // Batch runs and stepped queue runs share this round: persist the
        // same bounded progress snapshots in either path.
        self.write_journal(false);
    }

    /// Sends an action to the lane that does the work.
    ///
    /// ## The lane of the action
    ///
    /// The engine gives every task a channel when the task starts, and the
    /// task keeps it: the bytes of a file always travel on the same channel.
    /// The action itself carries the channel for the reads and the writes;
    /// the other actions are looked up in the engine.
    ///
    /// ## The first action of a task registers it
    ///
    /// The backend has to know the task before it may do anything for it,
    /// and the lane is known only now — so the registration is sent to the
    /// lane **before** the action, and the lane does the two in the order it
    /// was told.
    pub(super) fn dispatch(&mut self, action: Action) {
        let task = action_task(&action);
        let channel = match &action {
            Action::Read { channel, .. } | Action::Write { channel, .. } => *channel,
            _ => self.engine.channel_of(task).unwrap_or(0),
        };
        let channel = channel.min(self.lanes().saturating_sub(1));
        let jobs = self.workers.get(channel).map(|worker| worker.jobs.clone());
        let Some(jobs) = jobs else {
            // There is no lane: the runner's own channel does the work — it is
            // slower and not wrong.
            self.register(task, None);
            self.backend.set_stop_flag(Some(self.stops.flag(task)));
            let events = self.backend.perform(action, self.clock);
            // The synchronous backend can report partial bytes through the
            // shared message channel while `perform` is running. Apply them
            // before its final `ChunkWritten` answer removes the in-flight
            // chunk, or those useful updates would arrive stale.
            self.collect_lanes();
            self.clock += Duration::from_millis(1);
            self.take_events(events);
            return;
        };
        self.register(task, Some(channel));
        if jobs
            .send(Job::Perform {
                action,
                now: self.clock,
                stop: self.stops.flag(task),
            })
            .is_ok()
        {
            self.outstanding += 1;
        } else {
            // **The lane is gone.** Its thread ended, so the action would be
            // dropped and the engine would wait for an answer that can never
            // come — the queue hangs with no error and no row state change.
            // The task fails with the error instead, and the queue keeps
            // moving: the other lanes' files are not this lane's fault.
            //
            // A task that is **already stopped** is not failed again: its
            // failure emits the part file's cleanup, and a cleanup sent to
            // the same dead lane would fail the task again and emit the same
            // cleanup — a loop. The part file stays as a killed run leaves
            // it, for a resume to find.
            let stopped = self.engine.task(task).is_some_and(|view| {
                matches!(
                    view.state,
                    FileState::Failed { .. } | FileState::Done { .. } | FileState::Cancelled
                )
            });
            if !stopped {
                let error = emuterra_transfer::engine::TransferError::Permanent(format!(
                    "the transfer lane {channel} is no longer running"
                ));
                self.notes.push(format!(
                    "the lane could not carry the task: the transfer lane {channel} is no longer running"
                ));
                self.pending.extend(self.engine.handle(
                    Event::Failed {
                        task,
                        chunk: None,
                        error,
                    },
                    self.clock,
                ));
            }
        }
    }

    /// Registers a task with the lane that runs it — once.
    ///
    /// `None` is the runner's own channel: a driver with no lane has one
    /// channel, and every file runs on it.
    pub(super) fn register(&mut self, task: TaskId, lane: Option<usize>) {
        if !self.registered.insert(task.0) {
            return;
        }
        let Some(spec) = self.specs.get(&task.0).cloned() else {
            return;
        };
        match lane.and_then(|lane| self.workers.get(lane)) {
            Some(worker) => {
                let _ = worker.jobs.send(Job::Register { task, spec });
            }
            None => self.backend.register(task, spec),
        }
    }

    /// The answers the lanes have given — and whether any of them came.
    pub(super) fn collect_lanes(&mut self) -> bool {
        let mut any = false;
        while let Ok(message) = self.messages.try_recv() {
            any = true;
            self.take_message(message);
        }
        any
    }

    /// Waits for a lane to answer — and says whether one did.
    pub(super) fn wait_for_lanes(&mut self, timeout: Duration) -> bool {
        match self.messages.recv_timeout(timeout) {
            Ok(message) => {
                self.take_message(message);
                true
            }
            Err(_) => false,
        }
    }

    /// Takes one answer of a lane into the engine.
    pub(super) fn take_message(&mut self, message: LaneMessage) {
        match message {
            LaneMessage::Progress { task, chunk, done } => {
                self.pending.extend(
                    self.engine
                        .handle(Event::ChunkProgress { task, chunk, done }, self.clock),
                );
            }
            LaneMessage::Events { events, notes } => {
                self.outstanding = self.outstanding.saturating_sub(1);
                self.notes.extend(notes);
                self.take_events(events);
                self.clock += Duration::from_millis(1);
            }
        }
    }

    /// Gives the answers of one action to the engine.
    ///
    /// An action may have nothing to say: a stopped chunk is neither done nor
    /// failed. The engine is still asked what comes next, because the removal
    /// of a cancelled file's part file waits for it and nothing else may call.
    fn take_events(&mut self, events: Vec<Event>) {
        if events.is_empty() {
            self.pending
                .extend(self.engine.handle(Event::Tick, self.clock));
        }
        for event in events {
            self.pending.extend(self.engine.handle(event, self.clock));
        }
    }

    /// Learns where the bytes of a task are written.
    ///
    /// The engine's write action names the path — the **part file** when the
    /// transfer is atomic — and the verification has to look at *that* file:
    /// the rename over the destination happens after the verification, so the
    /// destination does not hold the bytes yet.
    pub(super) fn note_write_path(&mut self, action: &Action) {
        let Action::Write { task, path, .. } = action else {
            return;
        };
        let mut files = self
            .files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(info) = files.get_mut(&task.0) {
            if info.write_path.is_none() {
                info.write_path = Some(path.clone());
            }
        }
    }

    /// Reports the progress, once per change.
    ///
    /// The sink is called **here**, on the thread that drives the transfer —
    /// see [`ProgressSink`] for why the order is the point.
    pub(super) fn report_progress(&mut self) {
        if self.progress.is_none() {
            return;
        }
        let mut events = Vec::new();
        for (id, done, total) in self.engine.progress_of_tasks() {
            match self.reported.get_mut(&id.0) {
                None => {
                    self.reported.insert(id.0, (true, done));
                    events.push((id, None, total));
                }
                Some(entry) if entry.1 != done => {
                    entry.1 = done;
                    events.push((id, Some(done), total));
                }
                Some(_) => {}
            }
        }
        for (id, done, total) in events {
            let name = self.name_of(id);
            if let Some(sink) = self.progress.as_mut() {
                sink(match done {
                    None => Progress::Started { name, total },
                    Some(done) => Progress::Advanced { name, done, total },
                });
            }
        }
    }

    /// The name of a task.
    pub(super) fn name_of(&self, id: TaskId) -> String {
        self.files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&id.0)
            .map(|info| info.name.clone())
            .unwrap_or_default()
    }

    /// Writes the journal — the whole snapshot of the engine.
    ///
    /// The write goes through the journal's own writer, which refuses the
    /// second write inside the interval; the last write of a run is a **flush**
    /// and happens whatever the interval says.
    pub(super) fn flush_journal(&mut self) {
        self.write_journal_with(true, true);
    }

    /// Writes the journal — the whole snapshot of the engine.
    ///
    /// The write goes through the journal's own writer, which refuses the
    /// second write inside the interval; the last write of a run is a **flush**
    /// and happens whatever the interval says.
    ///
    /// ## Why the runner writes it and not only the engine
    ///
    /// Because the engine's journal hook is called when the engine's own state
    /// changes, and a **queued** task is a change the person made in the
    /// window: the record of a window that was killed with a task in the queue
    /// has to be on the disk, and the record of a pause has to be there before
    /// the next round.
    pub(super) fn write_journal(&mut self, force: bool) {
        self.write_journal_with(force, false);
    }

    /// The write itself; `wait` is true only for the **end of a run**, where
    /// no transfer lane is left to hold, so the record may wait for the lock.
    pub(super) fn write_journal_with(&mut self, force: bool, wait: bool) {
        // The record is a copy of the whole queue: it is built only when the
        // writer will take it.
        if !self
            .journal
            .as_ref()
            .is_some_and(|writer| wait || writer.would_try(Instant::now(), force))
        {
            return;
        }
        let views = self.engine.snapshot();
        self.update_phase_rates(&views);
        let journal = self.journal_from(&views);
        // A runner with **no tasks** has no record to make: it must not
        // write an empty snapshot over the hosts it does not own, because
        // the journal is now the file of every engine that shares it.
        if journal.tasks().is_empty() {
            return;
        }
        let Some(writer) = &mut self.journal else {
            return;
        };
        // The **transaction** is the journal's own code: the throttle is
        // checked before the file is read, and the read, the merge and the
        // persisted replacement happen under one lock — the comment that once
        // claimed the whole read-merge-write was locked was false, and two
        // hosts finishing on the same millisecond are one file and not two
        // wishes.
        //
        // **The end of a run is not droppable.** It is the write that says
        // "this transfer is done and its record is on the disk", and the
        // try-only path answers `false` when another writer holds the lock past
        // its short wait — so under load (two panes, two workers, one file) the
        // final record was silently lost. The end-of-run flush therefore waits
        // for the lock (no lane is left to hold then); every other write stays
        // try-only, because a write during a run must never hold a lane.
        let written = if wait {
            writer.transact(Instant::now(), true, |found| {
                Some(emuterra_transfer::journal::merge_journal(&found, &journal))
            })
        } else {
            writer.try_transact(Instant::now(), force, |found| {
                Some(emuterra_transfer::journal::merge_journal(&found, &journal))
            })
        };
        if let Err(error) = written {
            self.notes
                .push(format!("the journal could not be written: {error}"));
        }
    }

    /// Samples how fast each task moves, for the journal's record.
    pub(super) fn update_phase_rates(&self, views: &[TaskView]) {
        let now = Instant::now();
        let mut rates = self
            .phase_rates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for view in views {
            let (phase, bytes) = if matches!(view.state, FileState::Verifying) {
                (
                    emuterra_transfer::journal::JournalPhase::Verifying,
                    view.verification_done,
                )
            } else {
                (
                    emuterra_transfer::journal::JournalPhase::Transferring,
                    view.done,
                )
            };
            let Some(sample) = rates.get_mut(&view.id.0) else {
                rates.insert(
                    view.id.0,
                    PhaseRate {
                        phase,
                        bytes,
                        sampled_at: now,
                        speed_bps: 0,
                    },
                );
                continue;
            };
            if sample.phase != phase {
                *sample = PhaseRate {
                    phase,
                    bytes,
                    sampled_at: now,
                    speed_bps: 0,
                };
            } else if bytes > sample.bytes {
                let elapsed = now.saturating_duration_since(sample.sampled_at);
                sample.speed_bps = if elapsed.is_zero() {
                    0
                } else {
                    (u128::from(bytes - sample.bytes) * 1_000_000_000 / elapsed.as_nanos())
                        .min(u128::from(u64::MAX)) as u64
                };
                sample.bytes = bytes;
                sample.sampled_at = now;
            } else if now.saturating_duration_since(sample.sampled_at) > Duration::from_secs(5) {
                sample.speed_bps = 0;
            }
        }
    }

    /// The journal of the engine's current state.
    pub(super) fn journal_of(&self) -> Journal {
        self.journal_from(&self.engine.snapshot())
    }

    /// The journal that records `views`.
    fn journal_from(&self, views: &[TaskView]) -> Journal {
        let rates = self
            .phase_rates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let files = self
            .files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut journal = Journal::new();
        for view in views {
            let Some(info) = files.get(&view.id.0) else {
                continue;
            };
            // The **id of the transfer** — the destination and the source,
            // joined (see `emuterra_transfer::transfer_id`).
            //
            // It is not the destination alone: two transfers in one run may
            // have the same destination, and the journal's id has to be
            // **unique inside the journal** — the part file's name carries
            // it, and two tasks with one id would share one part file and one
            // set of paths on a resume.
            let (source, destination) = match info.direction {
                Direction::Upload => (
                    info.local.to_string_lossy().into_owned(),
                    info.remote.to_string(),
                ),
                Direction::Download => (
                    info.remote.to_string(),
                    info.local.to_string_lossy().into_owned(),
                ),
            };
            let mut task = JournalTask::new(
                emuterra_transfer::transfer_id(&destination, &source),
                view.session.clone(),
                self.target.clone(),
            )
            .with_paths(
                info.local.to_string_lossy().into_owned(),
                info.remote.to_string(),
            )
            .with_source(
                info.size,
                i64::try_from(info.mtime).unwrap_or(0),
                view.chunk_size,
            )
            .with_state(journal_state(&view.state))
            .with_direction(journal_direction(info.direction));
            let phase = if matches!(view.state, FileState::Verifying) {
                emuterra_transfer::journal::JournalPhase::Verifying
            } else {
                emuterra_transfer::journal::JournalPhase::Transferring
            };
            task.phase = phase;
            task.phase_done = if phase == emuterra_transfer::journal::JournalPhase::Verifying {
                view.verification_done
            } else {
                view.done
            };
            task.phase_total = view.size;
            task.speed_bps = rates
                .get(&view.id.0)
                .filter(|sample| sample.phase == phase)
                .map_or(0, |sample| sample.speed_bps);
            for chunk in &view.done_chunks {
                task.mark_done(*chunk);
            }
            journal.push(task);
        }
        journal
    }

    /// The report of the run.
    pub(super) fn report(&self) -> TransferReport {
        // The notes are collected **first**: they lock the verifier's state,
        // and a lock that is taken twice is a deadlock waiting for the second
        // one.
        let notes = self.notes();
        let files = self
            .files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let verifier = self
            .verifier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut rows = Vec::new();
        for view in self.engine.snapshot() {
            let Some(info) = files.get(&view.id.0) else {
                continue;
            };
            let outcome = match &view.state {
                FileState::Done { .. } => Outcome::Done,
                FileState::Cancelled => Outcome::Cancelled,
                FileState::Failed { last_error, .. } => Outcome::Failed(last_error.to_string()),
                // A **paused** task is not a failed one: the bytes are still
                // there, the task can be started again, and the reason it
                // was paused is the sentence the person has to read.
                FileState::Paused { reason, .. } => {
                    Outcome::Failed(format!("the transfer was paused: {reason}"))
                }
                other => Outcome::Failed(format!("the transfer stopped: {other:?}")),
            };
            rows.push(FileReport {
                name: info.name.clone(),
                outcome,
                done: view.done,
                total: view.size,
                verification: verifier.reports.get(&view.id.0).cloned(),
            });
        }
        self.profile(&rows);
        TransferReport {
            files: rows,
            notes,
            refused_trees: self.refused_trees.clone(),
        }
    }

    /// The **profile** of the run — the latency and the throughput — into the
    /// log, when `log.profile_events` is on.
    ///
    /// The setting is off by default: the profile is a thing a person asks
    /// for when they are measuring, and a log that carries it always is a log
    /// nobody reads.
    ///
    /// The numbers are the run's own: the time the person waited and the
    /// bytes that moved in that time.
    pub(super) fn profile(&self, rows: &[FileReport]) {
        if !self.settings.bool_or_default("log.profile_events") {
            return;
        }
        let elapsed = self.started.elapsed();
        let bytes: u64 = rows.iter().map(|row| row.done).sum();
        let seconds = elapsed.as_secs_f64();
        let throughput = if seconds > 0.0 {
            bytes as f64 / seconds / 1024.0
        } else {
            0.0
        };
        tracing::info!(
            target: "emuterra.transfer",
            latency_ms = elapsed.as_millis() as u64,
            bytes,
            throughput_kib_s = throughput,
            files = rows.len(),
            "the transfer"
        );
    }
}
