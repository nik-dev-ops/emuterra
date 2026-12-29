//! The **parallel dialog** in the window.
//!
//! ## What this file is
//!
//! *Run on many hosts…* is the window's half of the parallel exec: the panel
//! that names the hosts, the command each of them will get, and the three
//! views of what the run said. The **model** of that panel is
//! [`crate::parallel_panel`] — the form, the preview and the results view —
//! and this file is the **wiring** around it:
//!
//! * the panel's **rows** ([`ParallelDialog::modal`]) and the results panel's
//!   rows ([`ParallelDialog::results_modal`]);
//! * the **seam** the run goes through ([`HostRunner`]) — the window owns no
//!   credential store and opens no socket of its own, so the caller hands over
//!   the runner;
//! * the **worker** ([`start`]) — the run happens on a thread and reports
//!   through a channel the event loop drains, the same shape as the
//!   **rotation**'s worker ([`crate::rotate_dialog`]);
//! * and the **driver** ([`drive`]) — the scheduler
//!   ([`emuterra_parallel::Scheduler`]) over the seam.
//!
//! ## The three rules this file keeps
//!
//! 1. **The preview is the command that will run.** The rows of the panel are
//!    the **crate's own** selection and token substitution, so what the person
//!    reads and what the scheduler is handed cannot differ.
//! 2. **A run over the threshold needs a second *Run*.** The threshold is
//!    `parallel.confirm_above` and it is the panel model's rule
//!    ([`crate::parallel_panel::needs_confirmation`]); this file only asks it.
//! 3. **A row opens the full output.** The table shows the five facts; the
//!    detail panel shows what the host actually said, in full.
//!
//! ## No number is written here
//!
//! Every count and every duration comes from `settings.toml` through the
//! schema: the form's own defaults, the ceiling (`parallel.max_hosts`) and the
//! options ([`emuterra_parallel::SchedulerOptions`]) are read by the
//! **caller** and handed over in [`ParallelSetup`] — the window owns no
//! settings of its own.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use emuterra_parallel::{
    CancelSignal, Hosts, OutputSink, RunError, Scheduler, SchedulerAction, SchedulerOptions,
    Stream, Target, TaskRequest, TaskResult,
};
use emuterra_session::tr;
use emuterra_session::tr_counted;

use crate::field::Field;
use crate::modal::{ListItem, Modal, ModalButton, ModalRow, Tone};
use crate::parallel_panel::{needs_confirmation, ParallelForm, Preview, ResultsView, ViewMode};

/// The panel's title.
pub const TITLE: &str = "parallel-dialog.title";
/// The label of the row that names the hosts.
pub const HOSTS_LABEL: &str = "parallel-dialog.hosts";
/// The label of the **host picker's** door — the *Choose…* button.
pub const CHOOSE_LABEL: &str = "parallel-dialog.choose";
/// The key of the **host picker's** door.
pub const CHOOSE: &str = "choose-hosts";
/// The label of the row that carries the command.
pub const COMMAND_LABEL: &str = "parallel-dialog.command";
/// The label of the row that carries the concurrency.
pub const PARALLEL_LABEL: &str = "parallel-dialog.parallel";
/// The label of the row that carries the timeout.
pub const TIMEOUT_LABEL: &str = "parallel-dialog.timeout";
/// The label of the row that carries the kill switch.
pub const KILL_LABEL: &str = "parallel-dialog.kill-on-failure";
/// The heading above the list of the hosts the run will reach.
pub const PREVIEW_HEADING: &str = "parallel-dialog.preview-heading";
/// The title of the results panel.
pub const RESULTS_TITLE: &str = "parallel-dialog.results-title";
/// The title of the panel that shows one host's whole output.
pub const DETAIL_TITLE: &str = "parallel-dialog.detail-title";
/// The *Run* button.
pub const RUN: &str = "run";
/// The *Cancel* button.
pub const CANCEL: &str = "cancel";
/// The *Cancel run* button — the **results** panel's own answer while a run
/// is going on.
pub const CANCEL_RUN: &str = "cancel-run";
/// The *Close* button of the results panel.
pub const CLOSE: &str = "close";
/// The button of the **detail** panel — it goes back to the results.
pub const BACK: &str = "back";
/// The *Retry* button of the results panel.
pub const RETRY: &str = "retry";
/// The sentence the status strip says when a run needs a second *Run*.
///
/// The **counted** rows of that sentence — *one*, *few* and *many* — are
/// [`CONFIRM_KEYS`].
pub const CONFIRM: &str = "parallel-dialog.confirm";

/// The **counted** rows of the confirmation sentence — *one*, *few* and
/// *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one host
/// is "1 host" and not "1 hosts".
pub const CONFIRM_KEYS: [&str; 3] = [
    "parallel-dialog.confirm-one",
    "parallel-dialog.confirm-few",
    "parallel-dialog.confirm-many",
];

/// The **counted** rows of the panel's title — *one*, *few* and *many*.
pub const TITLE_FOR_KEYS: [&str; 3] = [
    "parallel-dialog.title-for-one",
    "parallel-dialog.title-for-few",
    "parallel-dialog.title-for-many",
];

/// The **counted** rows of the over-the-ceiling refusal — *one*, *few* and
/// *many*.
pub const REFUSAL_TOO_MANY_KEYS: [&str; 3] = [
    "parallel-dialog.refusal-too-many-one",
    "parallel-dialog.refusal-too-many-few",
    "parallel-dialog.refusal-too-many-many",
];
/// The sentence for a **refused selection**: the names that are no host.
pub const REFUSAL_UNKNOWN: &str = "parallel-dialog.refusal-unknown";
/// The sentence for a refused selection that named **one** name that is no
/// host.
pub const REFUSAL_UNKNOWN_ONE: &str = "parallel-dialog.refusal-unknown-one";
/// The sentence for a selection that matched **no** host.
pub const REFUSAL_EMPTY: &str = "parallel-dialog.refusal-empty";
/// The sentence for a selection that is **over** the ceiling.
pub const REFUSAL_TOO_MANY: &str = "parallel-dialog.refusal-too-many";

/// The key of the row that names the hosts.
pub const HOSTS_FIELD: &str = "parallel-hosts";
/// The **place** of the count under the title — the form's **first** row.
///
/// The count is the panel's **secondary text**, and it is a help line that
/// carries no key, so its place is its name.
pub const HOSTS_COUNT_ROW: usize = 0;
/// The **place** of the hint under the hosts row — the form's fourth row (after the Choose button).
///
/// The hint is a [`ModalRow::Text`], and a `Text` row carries **no key**, so
/// its place is its name. The window updates it as the person types, and it
/// has to update **that** row and not every prose row the panel may grow.
pub const HOSTS_HINT_ROW: usize = 3;
/// The **hint** under the hosts row — the field's grammar, said where the
/// field is.
pub const HOSTS_HINT: &str = "parallel-dialog.hosts-hint";
/// The **hint** for a hosts row that holds a comma.
pub const HOSTS_COMMA_HINT: &str = "parallel-dialog.hosts-comma-hint";
/// The key of the row that carries the command.
pub const COMMAND_FIELD: &str = "parallel-command";
/// The key of the row that carries the concurrency.
pub const PARALLEL_FIELD: &str = "parallel-concurrency";
/// The key of the row that carries the timeout.
pub const TIMEOUT_FIELD: &str = "parallel-timeout";
/// The key of the row that carries the kill switch.
pub const KILL_FIELD: &str = "parallel-kill-on-failure";
/// The key of the list of the hosts the run will reach.
pub const PREVIEW_LIST: &str = "parallel-preview";
/// The key of the list of the rows of a run.
pub const RESULTS_LIST: &str = "parallel-results";
/// The key of the row that switches between the three views.
pub const MODES_FIELD: &str = "parallel-mode";

/// How often the driver looks at the channel of the running tasks.
///
/// The driver is a **poller**, not an event loop: it sleeps a moment between
/// the rounds, and the moment is short enough that a person watching the
/// table sees the rows arrive as they finish.
const POLL: Duration = Duration::from_millis(5);

/// What the caller hands the window so that the dialog can run.
///
/// ## Why the caller and not the window
///
/// Because the window owns no settings and reads no files: the form's
/// defaults, the ceiling on a selection and the scheduler's options are all
/// **settings**, and the caller that read them hands them over — the same
/// arrangement as [`crate::app::TerminalApp::with_connect_defaults`].
#[derive(Debug, Clone)]
pub struct ParallelSetup {
    /// The form the dialog starts with: the selector, the command, the
    /// concurrency, the timeout and the kill switch.
    pub form: ParallelForm,
    /// The most hosts one selection may hold — `parallel.max_hosts`.
    pub max_hosts: usize,
    /// The scheduler's own options — `parallel.collect_stdout` and
    /// `parallel.output_limit_bytes`.
    pub options: SchedulerOptions,
}

impl ParallelSetup {
    /// The setup of a window that was told nothing: the **schema's** own
    /// defaults, read through the session crate's default settings.
    ///
    /// A fallback and not the real thing: the person's own `settings.toml` is
    /// read by the caller, and this is what a window nobody wired up gets.
    pub fn from_defaults() -> Self {
        let settings = emuterra_session::Settings::default();
        Self {
            form: ParallelForm::from_settings(&settings),
            max_hosts: settings.int_or_default("parallel.max_hosts").max(1) as usize,
            options: SchedulerOptions::from_settings(&settings),
        }
    }
}

/// The runner over the hosts of a run.
///
/// ## The seam, and why it is the window's
///
/// The window owns no credential store and opens no socket, so the **runner**
/// is the caller's: the window asks it to run one command on one host, and
/// the caller answers with the SSH stack it already has ([`SshHostRunner`])
/// or with something else entirely — a test's fake, or a runner over a fleet
/// of containers.
///
/// The method is **blocking**, and that is deliberate: the run happens on the
/// worker's thread, and a future would need a runtime in this crate's
/// closure for a call the worker makes from a thread of its own.
pub trait HostRunner: Send + Sync {
    /// Runs one command on one host.
    ///
    /// The output goes to the sink as it arrives, the cancel signal says
    /// whether the task should stop, and the answer is the host's **exit
    /// status** — or the reason the task could not run at all.
    fn run(
        &self,
        request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError>;
}

/// The SSH runner, as the window's seam.
///
/// ## The adapter and not a second runner
///
/// [`emuterra_core::parallel::SshRunner`] runs one command on one host and
/// owns the runtime it runs it on; the window's seam is **blocking**, and the
/// runner's own blocking door is [`run_blocking`]. The adapter is three lines
/// and it is here so that the window and the command line cannot disagree
/// about what a task is.
pub struct SshHostRunner {
    /// The runner of the core crate.
    runner: emuterra_core::parallel::SshRunner,
}

impl SshHostRunner {
    /// The runner over the core crate's own SSH runner.
    pub fn new(runner: emuterra_core::parallel::SshRunner) -> Self {
        Self { runner }
    }
}

impl HostRunner for SshHostRunner {
    fn run(
        &self,
        request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        self.runner.run_blocking(request, sink, cancel)
    }
}

/// The job a worker runs: the hosts, the command and the options.
///
/// The command is the **template** — the tokens are substituted per host by
/// the scheduler, so the command the runner is handed is the command the
/// preview showed.
#[derive(Debug, Clone)]
pub struct ParallelJob {
    /// The hosts the run reaches.
    pub targets: Vec<Target>,
    /// The command, with its tokens still in it.
    pub command: String,
    /// The options the scheduler runs with.
    pub options: SchedulerOptions,
}

/// What the worker says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParallelEvent {
    /// The rows that are done so far.
    Progress(Vec<TaskResult>),
    /// The run is over, and these are its rows.
    Finished(Vec<TaskResult>),
}

/// The worker: the thread that runs the job and the channel it reports through.
///
/// The window **drains** it — [`ParallelWorker::drain`] — and the worker
/// never reaches into the window.
pub struct ParallelWorker {
    /// The channel the worker reports through.
    rx: Receiver<ParallelEvent>,
    /// The thread, kept so that it is **joined** when the worker is dropped.
    handle: Option<JoinHandle<()>>,
    /// The flag the person sets to stop the run.
    ///
    /// It is the **run's** own flag and not the scheduler's: the scheduler
    /// does not know about threads, and the driver — which does — is the one
    /// that asks the scheduler to cancel everything.
    cancel: Arc<AtomicBool>,
}

impl ParallelWorker {
    /// Builds the worker around a channel and a thread.
    pub fn new(
        rx: Receiver<ParallelEvent>,
        handle: JoinHandle<()>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            rx,
            handle: Some(handle),
            cancel,
        }
    }

    /// **Stops the run** — every target, and the queued ones never start.
    ///
    /// The answer comes back at once: the flag is set and the driver sees it
    /// on its next round, so a person who pressed the button is not left
    /// waiting for a host that does not answer.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Whether the run has been asked to stop.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Takes everything the worker has said so far.
    ///
    /// Returns whether anything arrived, so the window knows to redraw.
    pub fn drain(&mut self, results: &mut Vec<TaskResult>, done: &mut bool) -> bool {
        let mut any = false;
        loop {
            match self.rx.try_recv() {
                Ok(event) => {
                    any = true;
                    match event {
                        ParallelEvent::Progress(rows) => *results = rows,
                        ParallelEvent::Finished(rows) => {
                            *results = rows;
                            *done = true;
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        any
    }

    /// Waits for the run to finish, for a caller that has nothing else to do —
    /// a **test**, mostly.
    pub fn wait(&mut self, results: &mut Vec<TaskResult>) {
        while let Ok(event) = self.rx.recv() {
            match event {
                ParallelEvent::Progress(rows) => *results = rows,
                ParallelEvent::Finished(rows) => {
                    *results = rows;
                    return;
                }
            }
        }
    }
}

impl Drop for ParallelWorker {
    fn drop(&mut self) {
        // The thread is **detached** rather than joined: joining it here would
        // block the window's closing on a host that may take seconds, and the
        // channel is dropped with the worker, so the worker's next send fails
        // and it ends.
        self.handle.take();
    }
}

/// Starts the run on a **worker thread** and hands back the worker.
///
/// The worker never touches the window: it reports through the channel and
/// nothing else, and the window drains it every frame.
///
/// The **cancel flag** is the run's own: the person who presses *Cancel run*
/// sets it, and the driver — which owns the threads — is what asks the
/// scheduler to stop every task.
pub fn start(runner: Arc<dyn HostRunner>, job: ParallelJob) -> ParallelWorker {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let handle = std::thread::spawn(move || {
        let results = drive(&runner, &job, &tx, &flag);
        let _ = tx.send(ParallelEvent::Finished(results));
    });
    ParallelWorker::new(rx, handle, cancel)
}

/// What a running task says to the driver.
enum TaskEvent {
    /// The task wrote to one of its streams.
    Output {
        alias: String,
        stream: Stream,
        bytes: Vec<u8>,
    },
    /// The task ended.
    Finished {
        alias: String,
        outcome: Result<u32, RunError>,
    },
}

/// The sink that carries a task's output to the driver.
struct ChannelSink {
    /// Where the events go.
    tx: Sender<TaskEvent>,
    /// The host the output belongs to.
    alias: String,
}

impl OutputSink for ChannelSink {
    fn stdout(&mut self, bytes: &[u8]) {
        let _ = self.tx.send(TaskEvent::Output {
            alias: self.alias.clone(),
            stream: Stream::Stdout,
            bytes: bytes.to_vec(),
        });
    }

    fn stderr(&mut self, bytes: &[u8]) {
        let _ = self.tx.send(TaskEvent::Output {
            alias: self.alias.clone(),
            stream: Stream::Stderr,
            bytes: bytes.to_vec(),
        });
    }
}

/// The signal that says whether a task should stop.
struct FlagSignal {
    /// The flag the driver sets.
    flag: Arc<AtomicBool>,
}

impl CancelSignal for FlagSignal {
    fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }
}

/// Runs the job and answers the rows.
///
/// ## The scheduler decides; the driver obeys
///
/// The scheduler ([`emuterra_parallel::Scheduler`]) is the model: it says
/// which tasks may start, when a task is over, and what a failure does to the
/// others. This function is the **driver**: it starts the tasks the scheduler
/// hands out, feeds it what they said, and does what its cancel actions ask.
///
/// ## The tasks run on **threads**
///
/// One thread per task, and **at most `concurrency` of them at a time** — the
/// scheduler hands out no more than that, so the number of threads is bounded
/// by the setting and not by the size of the fleet.
///
/// ## A cancelled task is **not waited for**
///
/// A task past its deadline is cancelled: the scheduler has already given its
/// row the word `timeout`, and the thread that is still inside the runner is
/// left to end on its own. The driver does not join it, because a join would
/// make the window wait for a host that does not answer.
///
/// ## The person's **cancel** stops **every** target
///
/// The `cancel` flag is the run's own: when it is set, the scheduler is asked
/// to cancel everything — the running tasks are told to stop and the queued
/// ones never start — and every row of a task that did not finish says
/// `cancelled`.
pub fn drive(
    runner: &Arc<dyn HostRunner>,
    job: &ParallelJob,
    tx: &Sender<ParallelEvent>,
    cancel: &AtomicBool,
) -> Vec<TaskResult> {
    let mut scheduler = Scheduler::new(job.targets.clone(), job.command.clone(), job.options);
    let started = Instant::now();
    let (events_tx, events_rx) = channel::<TaskEvent>();
    // The cancel flag of every task that is running, by the host's alias.
    let mut flags: HashMap<String, Arc<AtomicBool>> = HashMap::new();

    loop {
        // **The person stopped the run**: every task is cancelled and the
        // queued ones never start. It is asked **first**, so a run that is
        // stopped before it began starts nothing at all.
        if cancel.load(Ordering::Relaxed) {
            let actions = scheduler.cancel_all();
            stop_tasks(&actions, &flags);
            let _ = tx.send(ParallelEvent::Progress(scheduler.results()));
            break;
        }
        // **What may start now.**
        for task in scheduler.next_batch(started.elapsed()) {
            let alias = task.target.alias().to_string();
            let flag = Arc::new(AtomicBool::new(false));
            flags.insert(alias.clone(), Arc::clone(&flag));
            let events = events_tx.clone();
            let request = TaskRequest {
                target: task.target.clone(),
                command: task.command.clone(),
                missing_tokens: task.missing_tokens.clone(),
            };
            // The runner is behind an `Arc`, so the thread may hold it.
            let runner = Arc::clone(runner);
            std::thread::spawn(move || {
                let mut sink = ChannelSink {
                    tx: events.clone(),
                    alias: alias.clone(),
                };
                let signal = FlagSignal { flag };
                let outcome = runner.run(request, &mut sink, &signal);
                let _ = events.send(TaskEvent::Finished { alias, outcome });
            });
        }

        // **What the tasks have said.**
        let mut said_something = false;
        while let Ok(event) = events_rx.try_recv() {
            said_something = true;
            match event {
                TaskEvent::Output {
                    alias,
                    stream,
                    bytes,
                } => scheduler.on_output(&alias, stream, &bytes),
                TaskEvent::Finished { alias, outcome } => {
                    let actions = match outcome {
                        Ok(code) => scheduler.on_exit(&alias, code, started.elapsed()),
                        Err(error) => scheduler.on_error(&alias, error, started.elapsed()),
                    };
                    stop_tasks(&actions, &flags);
                }
            }
        }

        // **The clock**: a task past its deadline is cancelled.
        let actions = scheduler.tick(started.elapsed());
        stop_tasks(&actions, &flags);

        if said_something {
            let _ = tx.send(ParallelEvent::Progress(scheduler.results()));
        }

        if scheduler.is_finished() {
            break;
        }
        std::thread::sleep(POLL);
    }

    scheduler.results()
}

/// Sets the cancel flag of every task the scheduler wants stopped.
fn stop_tasks(actions: &[SchedulerAction], flags: &HashMap<String, Arc<AtomicBool>>) {
    for action in actions {
        let SchedulerAction::Cancel { alias, .. } = action;
        if let Some(flag) = flags.get(alias) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

/// The window's half of the parallel run: the panel's state.
#[derive(Debug, Clone)]
pub struct ParallelDialog {
    /// The form: the selector, the command, the concurrency, the timeout and
    /// the kill switch.
    form: ParallelForm,
    /// The hosts the selection runs over.
    hosts: Hosts,
    /// The text of the row that names the hosts.
    ///
    /// **The text and not the selector**, because the row is what the person
    /// types and the selector is what the text means.
    hosts_text: String,
    /// The preview, when the selection is one the run may use.
    preview: Option<Preview>,
    /// Why there is no preview.
    refusal: Option<String>,
    /// The rows of the run, when it has any.
    results: Option<ResultsView>,
    /// Each host and its command that the person was asked about, for a run
    /// over the threshold.
    confirmed: Option<Vec<(String, String)>>,
    /// Whether a run is **going on** right now.
    ///
    /// The results panel's own answer: while the run is going on the panel
    /// offers **Cancel run** and nothing else, and when it is over the panel
    /// offers *Close* and *Retry* (QA5C).
    running: bool,
    /// Which of the three views the results are shown in.
    mode: ViewMode,
}

impl ParallelDialog {
    /// The dialog over a form and a list of hosts.
    ///
    /// The preview is computed at once, so the panel never shows a form whose
    /// list of hosts is out of date.
    pub fn new(form: ParallelForm, hosts: Hosts) -> Self {
        let mut dialog = Self {
            form,
            hosts,
            hosts_text: String::new(),
            preview: None,
            refusal: None,
            results: None,
            confirmed: None,
            running: false,
            mode: ViewMode::Table,
        };
        dialog.refresh();
        dialog
    }

    /// The form the dialog is filled in with.
    pub fn form(&self) -> &ParallelForm {
        &self.form
    }

    /// The preview, when the selection is one the run may use.
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    /// The rows of the run, when it has any.
    pub fn results(&self) -> Option<&ResultsView> {
        self.results.as_ref()
    }

    /// Why there is no preview — the selection's own refusal.
    ///
    /// The sentence is the **dialog's own** (see [`ParallelDialog::refusal_of`]),
    /// and not the library's raw `Display`: the library says *"the selection
    /// names 1 that match no host"*, which is true and hard to read, and it
    /// does not say **how many hosts matched** and **which** — the two facts
    /// the person has to act on.
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// The sentence that says why the selection is refused.
    ///
    /// ## The four refusals, in the panel's own words
    ///
    /// * a name that is **no host** — the names are named, one by one;
    /// * a selection that matched **no** host — the count is zero and the
    ///   text says so;
    /// * a selection **over** the ceiling — the count and the ceiling are both
    ///   named, because "too many" without the number is not actionable.
    ///
    /// The **comma** is the case the person meets first: `loop,loop` is one
    /// alias with a comma in it, and the person meant two. The sentence names
    /// the alias that is no host, and the **hint** under the field says that
    /// the aliases are separated by spaces — so the answer and the grammar are
    /// both where the field is.
    fn refusal_of(error: &emuterra_parallel::SelectError) -> String {
        match error {
            emuterra_parallel::SelectError::Unknown { names } => {
                if names.len() == 1 {
                    tr!(REFUSAL_UNKNOWN_ONE, "name" => &names[0])
                } else {
                    tr!(REFUSAL_UNKNOWN, "names" => &names.join(", "))
                }
            }
            emuterra_parallel::SelectError::Empty => tr!(REFUSAL_EMPTY),
            emuterra_parallel::SelectError::TooMany { count, max } => {
                let text = count.to_string();
                tr_counted!(
                    REFUSAL_TOO_MANY_KEYS,
                    *count,
                    "count" => &text,
                    "max" => &max.to_string()
                )
            }
        }
    }

    /// The **hint** under the hosts row — the field's grammar.
    ///
    /// The row takes the aliases **separated by spaces**, or a query with a
    /// field prefix. The hint says so, with an example of each, because a
    /// field whose grammar is not written down is a field a person guesses
    /// at — and the guess they make here (`a,b`) is refused.
    ///
    /// The hint is **always the grammar** (or the comma's advice): it is the
    /// field's own label, and a hint that changed with the text would stop
    /// being a hint. The reason a selection is **refused** is said in the
    /// list below it, which is where the list that is empty would have been.
    pub fn hosts_hint(&self) -> String {
        if self.hosts_text.contains(',') {
            tr!(HOSTS_COMMA_HINT)
        } else {
            tr!(HOSTS_HINT)
        }
    }

    /// Whether a run is **going on** right now.
    ///
    /// The panel's own answer, and the window's own too: the run is started
    /// and ended by the window, and the panel is told which of the two it is
    /// in.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Says that a run is going on — or that it is over.
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
    }

    /// Which of the three views the results are shown in.
    pub fn mode(&self) -> ViewMode {
        self.mode
    }

    /// Show another of the three views.
    pub fn set_mode(&mut self, mode: ViewMode) {
        self.mode = mode;
        if let Some(results) = self.results.as_mut() {
            results.set_mode(mode);
        }
    }

    /// The next of the three views, as the switcher does.
    pub fn next_mode(&mut self) {
        let mode = self.mode.next();
        self.set_mode(mode);
    }

    /// Takes the values of the panel's rows and applies them.
    ///
    /// The values are the panel's own ([`Modal::submit`]), so the window does
    /// not have to know which row holds what.
    pub fn apply(&mut self, values: &[(String, String)]) {
        for (key, value) in values {
            match key.as_str() {
                HOSTS_FIELD => self.hosts_text = value.clone(),
                COMMAND_FIELD => self.form.set_command(value.clone()),
                PARALLEL_FIELD => {
                    if let Ok(number) = value.trim().parse::<usize>() {
                        self.form.set_concurrency(number);
                    }
                }
                TIMEOUT_FIELD => {
                    if let Ok(number) = value.trim().parse::<u64>() {
                        self.form.set_timeout(Duration::from_millis(number));
                    }
                }
                KILL_FIELD => self.form.set_kill_on_failure(value == "true"),
                MODES_FIELD => {
                    let mode = match value.as_str() {
                        "stream" => ViewMode::Stream,
                        "unified" => ViewMode::Unified,
                        _ => ViewMode::Table,
                    };
                    self.set_mode(mode);
                }
                _ => {}
            }
        }
        self.refresh();
    }

    /// Recomputes the preview from the form and the hosts.
    ///
    /// The selection is the **crate's own**, so the ceiling, the empty refusal
    /// and the unknown-name refusal are the ones `emt run` has.
    fn refresh(&mut self) {
        self.form.set_selector(self.selector());
        match self.form.preview(&self.hosts) {
            Ok(preview) => {
                self.preview = Some(preview);
                self.refusal = None;
            }
            Err(error) => {
                self.preview = None;
                self.refusal = Some(Self::refusal_of(&error));
            }
        }
    }

    /// The selector the hosts row means.
    ///
    /// ## The rule, and why it is one rule
    ///
    /// The row takes **aliases** — the names of the hosts, separated by
    /// spaces — and a **query** when the text holds a field prefix
    /// (`user:`, `group:`, `port:`, `host:`). The query is the sidebar's own
    /// ([`emuterra_session::filter::parse_query`]), so the same text means the
    /// same hosts here and in the sidebar.
    fn selector(&self) -> emuterra_parallel::Selector {
        let text = self.hosts_text.trim();
        if text.is_empty() {
            return emuterra_parallel::Selector::Aliases(Vec::new());
        }
        let is_query = text.split_whitespace().any(|word| {
            let prefix = word
                .split_once(':')
                .map(|(prefix, _)| prefix.to_ascii_lowercase());
            matches!(prefix.as_deref(), Some("user" | "group" | "port" | "host"))
        });
        if is_query {
            emuterra_parallel::Selector::Filter(emuterra_session::filter::parse_query(text))
        } else {
            emuterra_parallel::Selector::Aliases(
                text.split_whitespace().map(str::to_string).collect(),
            )
        }
    }

    /// Whether the run needs a second *Run*.
    ///
    /// The threshold is the panel model's rule and not a second copy of it.
    pub fn needs_confirmation(&self) -> bool {
        match self.preview.as_ref() {
            Some(preview) => needs_confirmation(preview.len(), self.form.confirm_above()),
            None => false,
        }
    }

    /// Says *Run* once more, and answers whether the run may start.
    ///
    /// `true` when the run may start, and `false` when the person has to say
    /// *Run* again — which happens once, and only for a run over the
    /// threshold.
    pub fn confirm(&mut self) -> bool {
        if !self.needs_confirmation() {
            return true;
        }
        let asked = self.preview.as_ref().map(|preview| {
            preview
                .rows()
                .into_iter()
                .map(|(alias, command)| (alias.to_string(), command.to_string()))
                .collect()
        });
        if self.confirmed == asked {
            return true;
        }
        self.confirmed = asked;
        false
    }

    /// The job the run is: the hosts, the command and the options.
    ///
    /// `None` when there is no preview — a run over no host is a run that
    /// succeeded at nothing.
    pub fn job(&self, options: SchedulerOptions) -> Option<ParallelJob> {
        let preview = self.preview.as_ref()?;
        Some(ParallelJob {
            targets: preview.targets.clone(),
            command: self.form.command().to_string(),
            options: SchedulerOptions {
                concurrency: self.form.concurrency(),
                timeout: self.form.timeout(),
                kill_on_failure: self.form.kill_on_failure(),
                collect_stdout: options.collect_stdout,
                output_limit_bytes: options.output_limit_bytes,
            },
        })
    }

    /// Takes the rows of a run and shows them.
    pub fn set_results(&mut self, results: Vec<TaskResult>) {
        let mut view = ResultsView::new(results);
        view.set_mode(self.mode);
        self.results = Some(view);
    }

    /// The panel of the **form**: the hosts, the command and the preview.
    pub fn modal(&self) -> Modal {
        let count = self.preview.as_ref().map_or_else(
            || {
                self.hosts_text
                    .split_whitespace()
                    .filter(|host| !host.trim().is_empty())
                    .count()
            },
            Preview::len,
        );
        let mut rows = vec![
            // The **count** of the hosts, as the panel's own secondary line
            // under the title.
            ModalRow::Help(tr_counted!(
                TITLE_FOR_KEYS,
                count,
                "count" => &count.to_string()
            )),
            ModalRow::Input {
                key: HOSTS_FIELD.to_string(),
                label: tr!(HOSTS_LABEL),
                field: Field::with_text(&self.hosts_text),
            },
            // The **host picker's** door: the Hosts field gets a *Choose…*
            // button, and the button opens the checklist of every saved host —
            // grouped by folder, with a filter and a *Select all* for every
            // group. The hosts the person ticks fill the field, and the field
            // is still a field: typing into it still works.
            //
            // The button **trails the Hosts field** (the *Browse…* idiom of the
            // Install key form), so it stands in the field column and not in
            // the label column.
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CHOOSE, tr!(CHOOSE_LABEL)).trailing()],
                selected: 0,
            },
            // The **hint** under the hosts row: the field's grammar, said where
            // the field is. A field whose grammar is not written down is a
            // field a person guesses at — and the guess (`a,b`) is refused with
            // a sentence that does not say what to type instead.
            //
            // It is the form's **second** row — right under the field — and it
            // is a **help line**: it is drawn at the **field's** x and wrapped
            // to the field's width, and not at the label column's x where it
            // stood under the *label*.
            ModalRow::Help(self.hosts_hint()),
            ModalRow::Input {
                key: COMMAND_FIELD.to_string(),
                label: tr!(COMMAND_LABEL),
                field: Field::with_text(self.form.command()),
            },
            ModalRow::Input {
                key: PARALLEL_FIELD.to_string(),
                label: tr!(PARALLEL_LABEL),
                field: Field::with_text(&self.form.concurrency().to_string()),
            },
            ModalRow::Input {
                key: TIMEOUT_FIELD.to_string(),
                label: tr!(TIMEOUT_LABEL),
                field: Field::with_text(&self.form.timeout().as_millis().to_string()),
            },
            ModalRow::Choice {
                key: KILL_FIELD.to_string(),
                label: tr!(KILL_LABEL),
                selected: self.form.kill_on_failure(),
            },
            // The preview is a section of the panel: a 14 px semibold header.
            ModalRow::Heading(tr!(PREVIEW_HEADING)),
        ];
        // "0 hosts" on top of an empty preview list says it twice: the
        // row stays (the hint's row index is fixed) but has no text and no line.
        if count == 0 {
            rows[0] = ModalRow::Help(String::new());
        }
        // The **list** of the hosts the run will reach. When the selection is
        // refused it is **empty**, and its own empty text says why — the
        // reason is where the list is.
        rows.push(self.preview_row());
        let can_run = self
            .preview
            .as_ref()
            .is_some_and(|preview| !preview.is_empty());
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                // **Run** is the action the panel exists for; it is disabled
                // until a host is selected, and the status says why.
                if can_run {
                    ModalButton::new(RUN, tr!("button-run")).primary()
                } else {
                    ModalButton::new(RUN, tr!("button-run"))
                        .primary()
                        .disabled()
                },
            ],
            selected: 1,
        });
        let mut modal =
            Modal::new(tr!(TITLE), rows).with_purpose(crate::modal::ModalPurpose::Parallel);
        if !can_run {
            modal.footer_status = Some(
                self.refusal
                    .clone()
                    .filter(|why| !why.is_empty())
                    .unwrap_or_else(|| tr!("parallel-dialog.nothing-to-run")),
            );
        }
        modal
    }

    /// The list of the hosts the run will reach.
    ///
    /// The list is **live**: it is the crate's own selection, so it answers
    /// as the person types, and it is empty **only** when the selection is
    /// refused — in which case the refusal is the row's own **empty** text,
    /// so the reason a person sees is the reason they get.
    pub fn preview_row(&self) -> ModalRow {
        let items: Vec<ListItem> = match self.preview.as_ref() {
            Some(preview) => preview
                .rows()
                .into_iter()
                .map(|(alias, command)| ListItem::new(alias, command))
                .collect(),
            None => Vec::new(),
        };
        let empty = self.refusal.clone().unwrap_or_default();
        ModalRow::list_with_empty(PREVIEW_LIST, items, empty)
    }

    /// The panel of the **results**: the rows of the run and the detail.
    pub fn results_modal(&self) -> Modal {
        let mut rows: Vec<ModalRow> = Vec::new();
        // The **switcher** of the three views: the table, the stream and the
        // unified transcript — the same three the command line prints.
        rows.push(
            ModalRow::select(
                MODES_FIELD,
                &tr!("parallel-dialog.mode"),
                vec![
                    crate::modal::SelectOption::new("table", tr!("parallel-dialog.mode-table")),
                    crate::modal::SelectOption::new("stream", tr!("parallel-dialog.mode-stream")),
                    crate::modal::SelectOption::new("unified", tr!("parallel-dialog.mode-unified")),
                ],
                self.mode.label(),
            )
            .unwrap_or_else(|_| ModalRow::Text(tr!("parallel-dialog.mode"))),
        );
        match self.results.as_ref() {
            Some(results) if !results.results().is_empty() => match self.mode {
                // The **table**: one row per host, and a row opens the whole
                // output of that host.
                ViewMode::Table => {
                    let items: Vec<ListItem> = results
                        .rows()
                        .iter()
                        .map(|row| ListItem::new(row.host.clone(), row.state.clone()))
                        .collect();
                    rows.push(ModalRow::list(RESULTS_LIST, items));
                }
                // The **stream** and the **unified** view are the crate's own
                // text — the same bytes `emt run --stream` prints.
                ViewMode::Stream | ViewMode::Unified => {
                    rows.push(ModalRow::Text(results.text()));
                }
            },
            None => {
                rows.push(ModalRow::InfoBar {
                    tone: Tone::Warning,
                    text: tr!("parallel-dialog.running"),
                });
            }
            // A run that has **no rows yet** is a run that is still going on.
            Some(_) => {
                rows.push(ModalRow::InfoBar {
                    tone: Tone::Warning,
                    text: tr!("parallel-dialog.running"),
                });
            }
        }
        rows.push(ModalRow::Buttons {
            buttons: if self.running {
                // While the run is going on the panel offers **one** answer:
                // *Cancel run*. *Close* would hide a run that is still going,
                // and *Retry* is a run that is over (QA5C).
                //
                // The button is a **Secondary** and not a **Danger**: stopping
                // a run is not destroying anything, and the danger colour
                // would say that it is.
                vec![ModalButton::new(
                    CANCEL_RUN,
                    tr!("parallel-dialog.cancel-run"),
                )]
            } else {
                vec![
                    // The foot's **order** is the window's one rule: the **primary** first,
                    // then the secondary actions, right-aligned — `button_paint_order`, the
                    // Windows order.
                    ModalButton::new(CLOSE, tr!("button-close")),
                    // **Retry** is the action the panel exists for: the panel is
                    // opened because a run failed.
                    ModalButton::new(RETRY, tr!("parallel-dialog.retry")).primary(),
                ]
            },
            selected: 0,
        });
        let mut modal =
            Modal::new(tr!(RESULTS_TITLE), rows).with_purpose(crate::modal::ModalPurpose::Parallel);
        if let Some(results) = self.results.as_ref().filter(|r| !r.results().is_empty()) {
            modal.footer_status = Some(tr!(
                "parallel-dialog.footer-hosts",
                "count" => &results.results().len().to_string()
            ));
        }
        modal
    }

    /// The panel that shows one host's **whole** output.
    pub fn detail_modal(&self, index: usize) -> Option<Modal> {
        let results = self.results.as_ref()?;
        let result = results.detail(index)?;
        let mut text = String::new();
        if !result.stdout.is_empty() {
            text.push_str(&result.stdout);
        }
        if !result.stderr.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&result.stderr);
        }
        let rows = vec![
            ModalRow::Text(text),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(BACK, tr!("button-close"))],
                selected: 0,
            },
        ];
        Some(Modal::new(tr!(DETAIL_TITLE), rows).with_purpose(crate::modal::ModalPurpose::Parallel))
    }
}
