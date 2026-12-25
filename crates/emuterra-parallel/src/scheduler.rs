//! The **scheduler** of a parallel run.
//!
//! ## What the scheduler decides
//!
//! * **How many tasks run at once** — `parallel.default_parallel` hosts at a
//!   time.
//! * **When a task is over** — a task past `parallel.default_timeout_ms` is
//!   **cancelled**: the channel is closed, the remote command is **not**
//!   killed, and the row says `timeout`.
//! * **What one host's failure does to the others** — nothing, unless
//!   `parallel.kill_on_failure` says so, in which case the **queued** and the
//!   **running** tasks are cancelled and their rows say `cancelled`.
//! * **What an interrupt does** — everything: the running tasks are cancelled
//!   and the queued ones never start, and every row of a task that did not
//!   finish says so.
//!
//! ## The shape: a **model** and a **driver**
//!
//! The scheduler is a **pure state machine**: it never opens a socket, never
//! spawns a thread and never reads a clock — the **time is an argument**
//! everywhere a time is needed, so a test can hand it a synthetic clock and
//! get the same answer every run.
//!
//! The **driver** is what actually runs the tasks: it asks the scheduler what
//! may start ([`Scheduler::next_batch`]), it tells the scheduler what
//! happened ([`Scheduler::on_output`], [`Scheduler::on_exit`],
//! [`Scheduler::on_error`]), it gives the scheduler the time
//! ([`Scheduler::tick`]) and it acts on what the scheduler asks
//! ([`SchedulerAction::Cancel`]).
//!
//! **Why the driver is not here.** The crate's own rules — checked on the
//! real manifest and on the crate's own sources — say that this crate depends
//! on `emuterra-session` **only** and that it reads no clock, no thread, no
//! socket and no file. A scheduler that *ran* the tasks itself would need a
//! runtime in this crate's closure, and the rules the crate is checked
//! against say that it must not have one. The rules worth testing here — how
//! many run at once, the timeout, the isolation of one dead host — are the
//! scheduler's, and they are tested here over a fake driver.
//!
//! ## The seams the driver uses
//!
//! * [`HostRunner`] — one command on one host;
//! * [`OutputSink`] — where the command's output goes;
//! * [`CancelSignal`] — how a running task is told to stop.
//!
//! ## Sans-IO
//!
//! Nothing here opens a socket, reads a clock, spawns a thread or touches a
//! file.

use std::collections::VecDeque;
use std::time::Duration;

use emuterra_session::Settings;

use crate::capture::{Capture, Stream};
use crate::result::{RunError, TaskResult, TaskState};
use crate::targets::Target;
use crate::tokens::{substitute, MissingToken};
use crate::ParallelSettings;

/// Where a running task's output goes.
///
/// The capture of a task implements it, and so does anything that forwards the
/// output elsewhere (the driver's own channel, for instance).
pub trait OutputSink {
    /// The command wrote to its standard output.
    fn stdout(&mut self, bytes: &[u8]);
    /// The command wrote to its standard error.
    fn stderr(&mut self, bytes: &[u8]);
}

/// The way a running task is told to stop.
///
/// The **driver** owns the token — it is the thing that can watch for a
/// `Ctrl+C` — and the crate holds no shared mutable state of its own, because
/// a crate that cannot share a flag cannot be checked for sharing one.
pub trait CancelSignal {
    /// Whether the task should stop.
    fn is_cancelled(&self) -> bool;
}

/// One task: one host, one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRequest {
    /// The host the command runs on.
    pub target: Target,
    /// The command, with the tokens already substituted.
    pub command: String,
    /// The tokens the substitution could not fill in.
    pub missing_tokens: Vec<MissingToken>,
}

/// The runner over real hosts.
///
/// The crate itself never calls it — see the module's own note on why the
/// driver is not here.
pub trait HostRunner {
    /// Run one command on one host.
    ///
    /// The future ends when the command ends, when it fails, or when the
    /// cancel signal says to stop. The output goes to the sink as it
    /// arrives, so a task that prints a megabyte does not hold it in memory
    /// before the row is built.
    ///
    /// The `async fn` in a trait is deliberate, and
    /// the lint it trips is allowed **with a reason**: the future is awaited
    /// by the driver, which owns the runtime, and this crate must not have
    /// one.
    #[allow(async_fn_in_trait)]
    async fn run(
        &self,
        request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError>;
}

/// Why a task was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReason {
    /// The task was past its deadline.
    Timeout,
    /// Another host failed and `parallel.kill_on_failure` said so.
    Failure,
    /// The person interrupted the run.
    Interrupted,
}

impl CancelReason {
    /// The reason as a **word**.
    pub fn label(self) -> &'static str {
        match self {
            CancelReason::Timeout => "timeout",
            CancelReason::Failure => "failure",
            CancelReason::Interrupted => "interrupted",
        }
    }
}

/// What the scheduler asks the driver to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchedulerAction {
    /// **Stop the task.** The channel is closed; the remote command is **not**
    /// killed.
    Cancel {
        /// The alias of the task to stop.
        alias: String,
        /// Why it is being stopped.
        reason: CancelReason,
    },
}

/// The settings the scheduler reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerOptions {
    /// How many tasks run at once — `parallel.default_parallel`.
    pub concurrency: usize,
    /// How long a task may take — `parallel.default_timeout_ms`. **Zero**
    /// means no timeout.
    pub timeout: Duration,
    /// Whether the first failure cancels the others —
    /// `parallel.kill_on_failure`.
    pub kill_on_failure: bool,
    /// Whether the stdout is captured — `parallel.collect_stdout`.
    pub collect_stdout: bool,
    /// The cap on one stream of one task — `parallel.output_limit_bytes`.
    /// **Zero** means no limit.
    pub output_limit_bytes: usize,
}

impl SchedulerOptions {
    /// The options as the settings say.
    ///
    /// ## The keys and their **first** readers
    ///
    /// * `parallel.default_timeout_ms`;
    /// * `parallel.kill_on_failure`;
    /// * `parallel.collect_stdout`;
    /// * `parallel.output_limit_bytes`.
    ///
    /// The **concurrency** is not read here: `parallel.default_parallel` is
    /// read by [`ParallelSettings`], and a key with two readers is two
    /// answers to one question.
    ///
    /// ## No copy of a default
    ///
    /// A key that is absent from the file falls back to the **schema's own**
    /// default. A literal written beside the read would be a second copy of a
    /// number whose only home is `crates/emuterra-session/src/defaults/`.
    pub fn from_settings(settings: &Settings) -> Self {
        let parallel = ParallelSettings::from_settings(settings);
        Self {
            concurrency: parallel.default_parallel,
            timeout: Duration::from_millis(milliseconds(settings, "parallel.default_timeout_ms")),
            kill_on_failure: settings.bool_or_default("parallel.kill_on_failure"),
            collect_stdout: settings.bool_or_default("parallel.collect_stdout"),
            output_limit_bytes: bytes(settings, "parallel.output_limit_bytes"),
        }
    }
}

/// A number of milliseconds out of the settings, never negative.
fn milliseconds(settings: &Settings, key: &str) -> u64 {
    settings.int_or_default(key).max(0) as u64
}

/// A number of bytes out of the settings, never negative.
fn bytes(settings: &Settings, key: &str) -> usize {
    settings.int_or_default(key).max(0) as usize
}

/// A task that has been handed to the driver and has not finished.
struct Running {
    /// The position of the task in the selection — the rows keep it.
    index: usize,
    /// The host.
    target: Target,
    /// The tokens the substitution could not fill in.
    missing_tokens: Vec<MissingToken>,
    /// When the task started — the time is an **argument**.
    started_at: Duration,
    /// What the task printed.
    capture: Capture,
}

/// A task the driver is to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskStart {
    /// The host.
    pub target: Target,
    /// The command, with the tokens substituted for **this** host.
    pub command: String,
    /// The tokens the substitution could not fill in.
    pub missing_tokens: Vec<MissingToken>,
}

/// The scheduler of a parallel run.
///
/// It holds the **targets**, the **command**, the **options** and the state
/// of every task: the queue, the running tasks and the rows that are done.
pub struct Scheduler {
    /// The command, with the tokens not yet substituted — the substitution
    /// is **per host**.
    command: String,
    /// The options.
    options: SchedulerOptions,
    /// The tasks that have not started.
    queue: VecDeque<(usize, Target)>,
    /// The tasks that are running.
    running: Vec<Running>,
    /// The rows that are done, by the position of the task.
    rows: Vec<Option<TaskResult>>,
    /// Whether the run was stopped — by a failure or by an interrupt.
    stopped: bool,
}

impl Scheduler {
    /// A scheduler over these targets and this command.
    ///
    /// The **order** of the targets is the order of the rows: a person who
    /// wrote `db-1 web-1` means that order, and the same selection always
    /// gives the same rows in the same order.
    pub fn new(
        targets: Vec<Target>,
        command: impl Into<String>,
        options: SchedulerOptions,
    ) -> Self {
        let mut queue = VecDeque::new();
        let mut rows = Vec::with_capacity(targets.len());
        for (index, target) in targets.into_iter().enumerate() {
            queue.push_back((index, target));
            rows.push(None);
        }
        Self {
            command: command.into(),
            options,
            queue,
            running: Vec::new(),
            rows,
            stopped: false,
        }
    }

    /// The options the scheduler runs with.
    pub fn options(&self) -> &SchedulerOptions {
        &self.options
    }

    /// The tasks that may start **now**.
    ///
    /// At most `concurrency` tasks are in flight at any moment: the running
    /// ones and the ones handed out here are counted together, so a task
    /// that is running holds its place until it is done.
    ///
    /// The **time** is an argument — it is the moment the tasks start, and it
    /// is what the deadline is measured from.
    pub fn next_batch(&mut self, now: Duration) -> Vec<TaskStart> {
        if self.stopped {
            return Vec::new();
        }
        let mut batch = Vec::new();
        while self.running.len() < self.options.concurrency.max(1) {
            let Some((index, target)) = self.queue.pop_front() else {
                break;
            };
            let (command, missing_tokens) = substitute(&self.command, &target.facts);
            batch.push(TaskStart {
                target: target.clone(),
                command: command.clone(),
                missing_tokens: missing_tokens.clone(),
            });
            self.running.push(Running {
                index,
                target,
                missing_tokens,
                started_at: now,
                capture: Capture::new(self.options.output_limit_bytes, self.options.collect_stdout),
            });
        }
        batch
    }

    /// The task wrote to one of its streams.
    ///
    /// An alias that is not running is **ignored**: a task that was cancelled
    /// at its deadline may still report its exit afterwards, and that exit
    /// must not replace the row that says `timeout`.
    pub fn on_output(&mut self, alias: &str, stream: Stream, bytes: &[u8]) {
        let Some(task) = self
            .running
            .iter_mut()
            .find(|task| task.target.alias() == alias)
        else {
            return;
        };
        match stream {
            Stream::Stdout => task.capture.push_stdout(bytes),
            Stream::Stderr => task.capture.push_stderr(bytes),
        }
    }

    /// The task ended with this exit code.
    ///
    /// A **non-zero** code is a failure, and — with `parallel.kill_on_failure`
    /// on — it cancels the queued and the running tasks. The task that failed
    /// keeps its own row.
    pub fn on_exit(&mut self, alias: &str, code: u32, at: Duration) -> Vec<SchedulerAction> {
        let state = if code == 0 {
            TaskState::Ok
        } else {
            TaskState::Failed(code)
        };
        self.finish(alias, state, at)
    }

    /// The task could not run at all.
    ///
    /// An **error** is a failure like a non-zero exit: a host that could not
    /// be reached is not a host that succeeded.
    pub fn on_error(&mut self, alias: &str, error: RunError, at: Duration) -> Vec<SchedulerAction> {
        self.finish(alias, TaskState::Error(error), at)
    }

    /// Finish a task and build its row.
    fn finish(&mut self, alias: &str, state: TaskState, at: Duration) -> Vec<SchedulerAction> {
        let Some(position) = self
            .running
            .iter()
            .position(|task| task.target.alias() == alias)
        else {
            return Vec::new();
        };
        let task = self.running.remove(position);
        let duration = at.saturating_sub(task.started_at);
        let failed = !state.is_ok();
        self.rows[task.index] = Some(TaskResult {
            target: task.target,
            state,
            duration,
            stdout: task.capture.stdout(),
            stderr: task.capture.stderr(),
            missing_tokens: task.missing_tokens,
        });
        if !failed {
            return Vec::new();
        }
        // A failure: with `kill_on_failure` on, the others stop.
        if self.options.kill_on_failure {
            return self.stop_everything(CancelReason::Failure);
        }
        Vec::new()
    }

    /// Give the scheduler the time and ask what it wants done.
    ///
    /// A task past its deadline is **cancelled**: the row says `timeout` and
    /// the driver is told to close the channel. The remote command is **not**
    /// killed — the connection goes, the command does not.
    pub fn tick(&mut self, now: Duration) -> Vec<SchedulerAction> {
        if self.options.timeout.is_zero() {
            return Vec::new();
        }
        let overdue: Vec<String> = self
            .running
            .iter()
            .filter(|task| now.saturating_sub(task.started_at) >= self.options.timeout)
            .map(|task| task.target.alias().to_string())
            .collect();
        let mut actions = Vec::new();
        for alias in overdue {
            let Some(position) = self
                .running
                .iter()
                .position(|task| task.target.alias() == alias)
            else {
                continue;
            };
            let task = self.running.remove(position);
            let duration = now.saturating_sub(task.started_at);
            self.rows[task.index] = Some(TaskResult {
                target: task.target,
                state: TaskState::Timeout,
                duration,
                stdout: task.capture.stdout(),
                stderr: task.capture.stderr(),
                missing_tokens: task.missing_tokens,
            });
            actions.push(SchedulerAction::Cancel {
                alias,
                reason: CancelReason::Timeout,
            });
        }
        actions
    }

    /// Cancel everything — the person's interrupt.
    ///
    /// The running tasks are cancelled and the queued ones never start, and
    /// **every** row of a task that did not finish says `cancelled`.
    pub fn cancel_all(&mut self) -> Vec<SchedulerAction> {
        self.stop_everything(CancelReason::Interrupted)
    }

    /// Stop the run: cancel what runs, and refuse to start what is queued.
    fn stop_everything(&mut self, reason: CancelReason) -> Vec<SchedulerAction> {
        self.stopped = true;
        let mut actions = Vec::new();
        for task in std::mem::take(&mut self.running) {
            actions.push(SchedulerAction::Cancel {
                alias: task.target.alias().to_string(),
                reason,
            });
            self.rows[task.index] = Some(TaskResult {
                target: task.target,
                state: TaskState::Cancelled,
                duration: Duration::ZERO,
                stdout: task.capture.stdout(),
                stderr: task.capture.stderr(),
                missing_tokens: task.missing_tokens,
            });
        }
        for (index, target) in std::mem::take(&mut self.queue) {
            self.rows[index] = Some(TaskResult {
                target,
                state: TaskState::Cancelled,
                duration: Duration::ZERO,
                stdout: String::new(),
                stderr: String::new(),
                missing_tokens: Vec::new(),
            });
        }
        actions
    }

    /// How many tasks are running.
    pub fn running_count(&self) -> usize {
        self.running.len()
    }

    /// How many tasks have not started.
    pub fn queued_count(&self) -> usize {
        self.queue.len()
    }

    /// Whether every task has ended.
    pub fn is_finished(&self) -> bool {
        self.running.is_empty() && self.queue.is_empty()
    }

    /// The rows that are done — in the order of the targets.
    pub fn results(&self) -> Vec<TaskResult> {
        self.rows.iter().flatten().cloned().collect()
    }
}
