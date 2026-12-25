//! The **scheduler** and the **output capture** of a parallel run.
//!
//! ## What is proved here
//!
//! One test each:
//!
//! * `no_more_than_the_concurrency_runs_at_once` — `parallel.default_parallel`
//!   hosts at a time;
//! * `a_timed_out_task_is_cancelled_and_the_row_says_timeout` — the deadline
//!   is a cancel and the row says `timeout`;
//! * `one_dead_host_does_not_stop_the_others` — one host's failure is one
//!   row;
//! * `kill_on_failure_cancels_the_queued_and_the_running` —
//!   `parallel.kill_on_failure` stops the rest;
//! * `an_interrupt_cancels_everything_and_every_row_says_so` — `Ctrl+C`;
//! * `the_capture_keeps_the_head_and_the_tail` — the output limit is the
//!   first half and the last half;
//! * `collect_stdout_off_keeps_stderr_and_the_status` —
//!   `parallel.collect_stdout = false`.
//!
//! And the rules around them: the settings are read out of the schema, the
//! rows keep the order of the targets, the command is substituted **per
//! host**, the streams are kept apart, and a task that was cancelled is not
//! replaced by the exit it reports afterwards.
//!
//! ## The fake driver
//!
//! The scheduler is a **model**: the driver is what runs the tasks. The
//! [`Fleet`] below is that driver — it starts what the scheduler offers,
//! feeds the output, reports the exits and the errors, gives the scheduler
//! the time and acts on the cancels the scheduler asks for.
//!
//! **Nothing here connects to a host and nothing sleeps.** The clock is
//! synthetic: the driver counts its own steps, so every run is the same run.

use std::time::Duration;

use emuterra_parallel::capture::{omitted_marker, Stream};
use emuterra_parallel::result::{RunError, RunErrorKind, TaskState};
use emuterra_parallel::scheduler::{CancelReason, Scheduler, SchedulerAction, SchedulerOptions};
use emuterra_parallel::{Capture, HostFacts, Target, TaskResult};
use emuterra_session::defaults::spec_for;
use emuterra_session::Settings;

/// What one host of the fake fleet does.
struct FakeHost {
    /// The exit code — `None` means the task **never finishes**.
    exit: Option<u32>,
    /// The task could not run at all.
    error: Option<String>,
    /// What it writes to stdout.
    stdout: Vec<u8>,
    /// What it writes to stderr.
    stderr: Vec<u8>,
    /// How long it takes.
    takes: Duration,
}

impl FakeHost {
    /// A host that finishes with this code after this long.
    fn exits(code: u32, takes: Duration) -> Self {
        Self {
            exit: Some(code),
            error: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
            takes,
        }
    }

    /// A host that never finishes.
    fn hangs() -> Self {
        Self {
            exit: None,
            error: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
            takes: Duration::ZERO,
        }
    }

    /// A host that could not be reached.
    fn unreachable(reason: &str) -> Self {
        Self {
            exit: None,
            error: Some(reason.to_string()),
            stdout: Vec::new(),
            stderr: Vec::new(),
            takes: Duration::ZERO,
        }
    }

    /// The host writes this to stdout.
    fn with_stdout(mut self, text: &str) -> Self {
        self.stdout = text.as_bytes().to_vec();
        self
    }

    /// The host writes this to stderr.
    fn with_stderr(mut self, text: &str) -> Self {
        self.stderr = text.as_bytes().to_vec();
        self
    }
}

/// A task the fake driver is running.
struct Pending {
    alias: String,
    /// When it finishes — `None` means it never does.
    due: Option<Duration>,
    /// The code it exits with.
    code: Option<u32>,
    /// What it writes.
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// The fake driver: it plays the driver's part over the scheduler.
struct Fleet {
    options: SchedulerOptions,
    command: String,
    hosts: Vec<(String, FakeHost)>,
    step: Duration,
    /// The step at which the person interrupts the run.
    interrupt_at: Option<usize>,
    /// The most tasks that were in flight at once — the instrument of the
    /// concurrency.
    max_in_flight: usize,
    in_flight: usize,
    /// The aliases in the order they were started.
    started: Vec<String>,
    /// The command each task ran.
    commands: Vec<(String, String)>,
    /// The cancels the scheduler asked for.
    cancels: Vec<(String, CancelReason)>,
}

impl Fleet {
    /// A fleet over these hosts, with these options.
    fn new(options: SchedulerOptions, hosts: Vec<(&str, FakeHost)>) -> Self {
        Self {
            options,
            command: "uptime".to_string(),
            hosts: hosts
                .into_iter()
                .map(|(alias, host)| (alias.to_string(), host))
                .collect(),
            step: Duration::from_secs(1),
            interrupt_at: None,
            max_in_flight: 0,
            in_flight: 0,
            started: Vec::new(),
            commands: Vec::new(),
            cancels: Vec::new(),
        }
    }

    /// The command the tasks run.
    fn command(mut self, command: &str) -> Self {
        self.command = command.to_string();
        self
    }

    /// The person interrupts the run at this step.
    fn interrupt_at(mut self, step: usize) -> Self {
        self.interrupt_at = Some(step);
        self
    }

    /// The host of this alias.
    fn host_of(&self, alias: &str) -> &FakeHost {
        self.hosts
            .iter()
            .find(|(name, _)| name == alias)
            .map(|(_, host)| host)
            .unwrap_or_else(|| panic!("there is no host {alias} in the fleet"))
    }

    /// Run the fleet and hand back what the driver saw.
    fn run(mut self) -> Run {
        let targets: Vec<Target> = self.hosts.iter().map(|(alias, _)| target(alias)).collect();
        let mut scheduler = Scheduler::new(targets, &self.command, self.options);
        let mut pending: Vec<Pending> = Vec::new();
        let mut now = Duration::ZERO;

        for step in 0..64usize {
            // 1. Start what the scheduler offers.
            for start in scheduler.next_batch(now) {
                let alias = start.target.alias().to_string();
                self.started.push(alias.clone());
                self.commands.push((alias.clone(), start.command.clone()));
                self.in_flight += 1;
                self.max_in_flight = self.max_in_flight.max(self.in_flight);
                let host = self.host_of(&alias);
                if let Some(reason) = &host.error {
                    let error = RunError::new(RunErrorKind::Connection, reason.clone());
                    let actions = scheduler.on_error(&alias, error, now);
                    self.act(&mut pending, actions);
                    self.in_flight -= 1;
                    continue;
                }
                pending.push(Pending {
                    alias,
                    due: host.exit.map(|_| now + host.takes),
                    code: host.exit,
                    stdout: host.stdout.clone(),
                    stderr: host.stderr.clone(),
                });
            }

            // 2. The clock moves.
            now += self.step;

            // 3. The scheduler is asked what it wants done at this time.
            let actions = scheduler.tick(now);
            self.act(&mut pending, actions);

            // 4. The tasks whose time came end.
            let mut done: Vec<Pending> = Vec::new();
            let mut kept: Vec<Pending> = Vec::new();
            for task in pending {
                match task.due {
                    Some(due) if due <= now => done.push(task),
                    _ => kept.push(task),
                }
            }
            pending = kept;
            for task in done {
                if !task.stdout.is_empty() {
                    scheduler.on_output(&task.alias, Stream::Stdout, &task.stdout);
                }
                if !task.stderr.is_empty() {
                    scheduler.on_output(&task.alias, Stream::Stderr, &task.stderr);
                }
                let code = task.code.unwrap_or(0);
                let actions = scheduler.on_exit(&task.alias, code, now);
                self.act(&mut pending, actions);
                self.in_flight -= 1;
            }

            // 5. The person interrupts.
            if self.interrupt_at == Some(step) {
                let actions = scheduler.cancel_all();
                self.act(&mut pending, actions);
                break;
            }

            if scheduler.is_finished() {
                break;
            }
        }

        Run {
            rows: scheduler.results(),
            max_in_flight: self.max_in_flight,
            started: self.started,
            commands: self.commands,
            cancels: self.cancels,
        }
    }

    /// Act on what the scheduler asked: close the channel of the task.
    fn act(&mut self, pending: &mut Vec<Pending>, actions: Vec<SchedulerAction>) {
        for action in actions {
            let SchedulerAction::Cancel { alias, reason } = action;
            self.cancels.push((alias.clone(), reason));
            if let Some(position) = pending.iter().position(|task| task.alias == alias) {
                pending.remove(position);
                self.in_flight -= 1;
            }
        }
    }
}

/// What the fake driver saw.
struct Run {
    /// The rows, in the order of the targets.
    rows: Vec<TaskResult>,
    /// The most tasks in flight at once.
    max_in_flight: usize,
    /// The aliases in the order they were started.
    started: Vec<String>,
    /// The command each task ran.
    commands: Vec<(String, String)>,
    /// The cancels the scheduler asked for.
    cancels: Vec<(String, CancelReason)>,
}

impl Run {
    /// The row of this alias.
    fn row(&self, alias: &str) -> &TaskResult {
        self.rows
            .iter()
            .find(|row| row.alias() == alias)
            .unwrap_or_else(|| panic!("there is no row for {alias}"))
    }
}

/// The target of a host of the fake fleet.
fn target(alias: &str) -> Target {
    Target {
        facts: HostFacts {
            alias: alias.to_string(),
            user: "root".to_string(),
            group: "PROD".to_string(),
            port: "22".to_string(),
            hostname: "192.0.2.10".to_string(),
            tags: Vec::new(),
        },
    }
}

/// The options a test uses: two at a time, no timeout, the output collected.
fn options() -> SchedulerOptions {
    SchedulerOptions {
        concurrency: 2,
        timeout: Duration::ZERO,
        kill_on_failure: false,
        collect_stdout: true,
        output_limit_bytes: 1024,
    }
}

/// No more than the concurrency runs at once.
///
/// The **instrument** is the driver's own count of the tasks in flight, and
/// the control is the same fleet with a ceiling that fits every host — a
/// counter that never moved would pass the first half of the test.
#[test]
fn no_more_than_the_concurrency_runs_at_once() {
    let hosts = vec![
        ("web-1", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-2", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-3", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-4", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-5", FakeHost::exits(0, Duration::from_secs(2))),
    ];
    let run = Fleet::new(options(), hosts).run();
    assert_eq!(
        run.max_in_flight, 2,
        "at most two hosts run at once, and the instrument counted the most"
    );
    assert_eq!(run.rows.len(), 5, "every host has a row");
    assert!(
        run.rows.iter().all(|row| row.state == TaskState::Ok),
        "and every row is a success: {:?}",
        run.rows.iter().map(|row| &row.state).collect::<Vec<_>>()
    );

    // The **control**: with a ceiling that fits every host, all five are in
    // flight at once — so the counter is not stuck at one.
    let hosts = vec![
        ("web-1", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-2", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-3", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-4", FakeHost::exits(0, Duration::from_secs(2))),
        ("web-5", FakeHost::exits(0, Duration::from_secs(2))),
    ];
    let mut wide = options();
    wide.concurrency = 5;
    let run = Fleet::new(wide, hosts).run();
    assert_eq!(
        run.max_in_flight, 5,
        "with a ceiling of five, five hosts are in flight — the instrument moves"
    );
}

/// A task past its deadline is **cancelled**, and the row says `timeout`.
///
/// The remote command is **not** killed: the connection goes and the
/// command does not, so the row says what happened to the *task*.
#[test]
fn a_timed_out_task_is_cancelled_and_the_row_says_timeout() {
    let mut opts = options();
    opts.concurrency = 2;
    opts.timeout = Duration::from_secs(2);
    let hosts = vec![
        ("web-1", FakeHost::hangs()),
        ("web-2", FakeHost::exits(0, Duration::from_secs(1))),
    ];
    let run = Fleet::new(opts, hosts).run();
    assert_eq!(
        run.row("web-1").state,
        TaskState::Timeout,
        "the task that never ended is a timeout"
    );
    assert!(
        run.cancels
            .iter()
            .any(|(alias, reason)| alias == "web-1" && *reason == CancelReason::Timeout),
        "and the driver was told to cancel it: {:?}",
        run.cancels
    );
    assert_eq!(
        run.row("web-2").state,
        TaskState::Ok,
        "the other host finished and says so"
    );
}

/// One dead host does not stop the others.
///
/// A host that could not be reached is **one row**, and the rest of the
/// fleet is untouched — a run that stopped at the first dead host would
/// leave the other machines alone, and the person would not know which.
#[test]
fn one_dead_host_does_not_stop_the_others() {
    let hosts = vec![
        ("web-1", FakeHost::unreachable("the connection was refused")),
        ("web-2", FakeHost::exits(0, Duration::from_secs(1))),
        ("web-3", FakeHost::exits(0, Duration::from_secs(1))),
    ];
    let run = Fleet::new(options(), hosts).run();
    match &run.row("web-1").state {
        TaskState::Error(error) => assert_eq!(error.kind, RunErrorKind::Connection),
        other => panic!("the dead host is an error row: {other:?}"),
    }
    assert_eq!(
        run.row("web-2").state,
        TaskState::Ok,
        "the other host ran and finished"
    );
    assert_eq!(
        run.row("web-3").state,
        TaskState::Ok,
        "and so did the third"
    );
}

/// `kill_on_failure` cancels the **queued** and the **running** tasks.
///
/// One host fails; the host that is running is cancelled and the host that
/// is still queued never starts. Every row says so.
#[test]
fn kill_on_failure_cancels_the_queued_and_the_running() {
    let mut opts = options();
    opts.concurrency = 2;
    opts.kill_on_failure = true;
    let hosts = vec![
        ("web-1", FakeHost::exits(1, Duration::from_secs(1))),
        ("web-2", FakeHost::hangs()),
        ("web-3", FakeHost::exits(0, Duration::from_secs(1))),
    ];
    let run = Fleet::new(opts, hosts).run();
    assert_eq!(
        run.row("web-1").state,
        TaskState::Failed(1),
        "the host that failed keeps its own row"
    );
    assert_eq!(
        run.row("web-2").state,
        TaskState::Cancelled,
        "the host that was running is cancelled"
    );
    assert_eq!(
        run.row("web-3").state,
        TaskState::Cancelled,
        "and the host that was queued never starts"
    );
    assert!(
        !run.started.contains(&"web-3".to_string()),
        "the queued host was never started: {:?}",
        run.started
    );
    assert!(
        run.cancels
            .iter()
            .any(|(alias, reason)| alias == "web-2" && *reason == CancelReason::Failure),
        "and the driver was told to stop it: {:?}",
        run.cancels
    );
}

/// An interrupt cancels everything, and every row says so.
#[test]
fn an_interrupt_cancels_everything_and_every_row_says_so() {
    let hosts = vec![
        ("web-1", FakeHost::hangs()),
        ("web-2", FakeHost::hangs()),
        ("web-3", FakeHost::exits(0, Duration::from_secs(60))),
    ];
    let run = Fleet::new(options(), hosts).interrupt_at(1).run();
    assert_eq!(run.rows.len(), 3, "every host has a row");
    for row in &run.rows {
        assert_eq!(
            row.state,
            TaskState::Cancelled,
            "the row of {} says so",
            row.alias()
        );
    }
    assert!(
        run.cancels
            .iter()
            .all(|(_, reason)| *reason == CancelReason::Interrupted),
        "and every cancel says why: {:?}",
        run.cancels
    );
}

/// The capture keeps the **head** and the **tail**.
///
/// The output of a command is captured into `parallel.output_limit_bytes` as
/// the first half and the last half, with a marker that says **how many**
/// bytes were left out.
#[test]
fn the_capture_keeps_the_head_and_the_tail() {
    let mut capture = Capture::new(20, true);
    let text: String = (0..100u8)
        .map(|number| (b'a' + number % 26) as char)
        .collect();
    capture.push_stdout(text.as_bytes());
    let kept = capture.stdout();
    assert!(
        kept.starts_with(&text[..10]),
        "the first half is kept: {kept:?}"
    );
    assert!(
        kept.ends_with(&text[text.len() - 10..]),
        "the last half is kept: {kept:?}"
    );
    assert!(
        kept.contains(&omitted_marker(80)),
        "and the marker says how many bytes were left out: {kept:?}"
    );
    assert_eq!(
        capture.omitted_stdout(),
        80,
        "the omitted bytes are counted, and the count is exact"
    );
    assert!(
        !kept.contains(&text[10..20]),
        "the middle is gone: {kept:?}"
    );
}

/// `collect_stdout = false` keeps the stderr and the status.
///
/// The stdout of a command that prints a megabyte is not held in memory for
/// nothing — but the error output and the exit code are the reason the
/// person ran it.
#[test]
fn collect_stdout_off_keeps_stderr_and_the_status() {
    let mut opts = options();
    opts.collect_stdout = false;
    let hosts = vec![(
        "web-1",
        FakeHost::exits(2, Duration::from_secs(1))
            .with_stdout("a lot of output")
            .with_stderr("permission denied"),
    )];
    let run = Fleet::new(opts, hosts).run();
    let row = run.row("web-1");
    assert_eq!(row.state, TaskState::Failed(2), "the status is kept");
    assert_eq!(row.stdout, "", "the stdout is not captured at all");
    assert_eq!(row.stderr, "permission denied", "and the stderr is");
}

/// The two streams are kept **apart**.
#[test]
fn the_streams_are_kept_apart() {
    let mut capture = Capture::new(1024, true);
    capture.push_stdout(b"out");
    capture.push_stderr(b"err");
    assert_eq!(capture.stdout(), "out");
    assert_eq!(capture.stderr(), "err");
}

/// An output that fits is kept whole — there is no marker in it.
#[test]
fn a_short_output_is_kept_whole() {
    let mut capture = Capture::new(1024, true);
    capture.push_stdout(b"hello");
    assert_eq!(capture.stdout(), "hello");
    assert_eq!(capture.omitted_stdout(), 0);
}

/// A **non-zero** exit is a failed row, and the exit code is carried.
#[test]
fn a_non_zero_exit_is_a_failed_row() {
    let hosts = vec![("web-1", FakeHost::exits(3, Duration::from_secs(1)))];
    let run = Fleet::new(options(), hosts).run();
    assert_eq!(run.row("web-1").state, TaskState::Failed(3));
}

/// The rows keep the order of the targets.
///
/// A person who wrote `db-1 web-1` means that order.
#[test]
fn the_rows_are_in_the_order_of_the_targets_were_given() {
    let hosts = vec![
        ("web-1", FakeHost::exits(0, Duration::from_secs(1))),
        ("db-1", FakeHost::exits(0, Duration::from_secs(1))),
        ("web-2", FakeHost::exits(0, Duration::from_secs(1))),
    ];
    let run = Fleet::new(options(), hosts).run();
    let aliases: Vec<&str> = run.rows.iter().map(|row| row.alias()).collect();
    assert_eq!(
        aliases,
        vec!["web-1", "db-1", "web-2"],
        "the rows are in the order of the targets"
    );
}

/// The command is substituted **per host**, and a token that could not be
/// filled in is reported in the row.
///
/// The command the driver was given is the substituted one, so the driver
/// runs the command the person meant — and the row says which token it could
/// not fill in.
#[test]
fn the_command_is_substituted_for_each_host_and_the_missing_token_is_reported() {
    let hosts = vec![(
        "web-1",
        FakeHost::exits(0, Duration::from_secs(1)).with_stdout("done"),
    )];
    let run = Fleet::new(options(), hosts)
        .command("ssh %u@%h -p %p # %Z")
        .run();
    assert_eq!(
        run.commands[0].1, "ssh root@192.0.2.10 -p 22 # %Z",
        "the driver runs the substituted command, and an unknown token stays"
    );
    assert_eq!(
        run.row("web-1").missing_tokens,
        vec![emuterra_parallel::MissingToken::Unknown('Z')],
        "and the row says which token it could not fill in"
    );
    assert_eq!(
        run.row("web-1").stdout,
        "done",
        "the task ran and its output is in the row"
    );
}

/// A task that was cancelled is **not** replaced by the exit it reports
/// afterwards.
///
/// The deadline cancels the task; the host may still answer a moment later,
/// and that answer must not turn the row that says `timeout` into a row that
/// says `ok`.
#[test]
fn a_cancelled_task_is_not_replaced_by_its_own_late_exit() {
    let mut opts = options();
    opts.concurrency = 1;
    opts.timeout = Duration::from_secs(1);
    let hosts = vec![("web-1", FakeHost::hangs())];
    let run = Fleet::new(opts, hosts).run();
    assert_eq!(run.row("web-1").state, TaskState::Timeout);
    // The driver reports the exit afterwards — the scheduler must ignore it.
    let mut scheduler = Scheduler::new(vec![target("web-1")], "uptime", opts);
    let _ = scheduler.next_batch(Duration::ZERO);
    let _ = scheduler.tick(Duration::from_secs(5));
    scheduler.on_exit("web-1", 0, Duration::from_secs(6));
    let rows = scheduler.results();
    assert_eq!(
        rows[0].state,
        TaskState::Timeout,
        "the late exit does not replace the timeout: {:?}",
        rows[0].state
    );
}

/// The keys this crate reads are the schema's, and their **first** readers.
#[test]
fn the_settings_are_read_from_the_schema() {
    assert_eq!(
        spec_for("parallel.default_timeout_ms")
            .expect("the key is in the schema")
            .default,
        "30000"
    );
    assert_eq!(
        spec_for("parallel.kill_on_failure")
            .expect("the key is in the schema")
            .default,
        "false"
    );
    assert_eq!(
        spec_for("parallel.collect_stdout")
            .expect("the key is in the schema")
            .default,
        "true"
    );
    assert_eq!(
        spec_for("parallel.output_limit_bytes")
            .expect("the key is in the schema")
            .default,
        "1048576"
    );
    // And a settings object with no file gives the schema's own defaults.
    let settings = Settings::default();
    let read = SchedulerOptions::from_settings(&settings);
    assert_eq!(
        read.timeout,
        Duration::from_secs(30),
        "the default is the schema's"
    );
    assert!(!read.kill_on_failure, "and so is this one");
    assert!(read.collect_stdout, "and this one");
    assert_eq!(read.output_limit_bytes, 1_048_576, "and this one");
    assert_eq!(read.concurrency, 4, "the concurrency is the schema's too");
    // A file that says otherwise is honoured.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "[parallel]\ndefault_timeout_ms = 1500\nkill_on_failure = true\ncollect_stdout = false\noutput_limit_bytes = 64\n",
    )
    .expect("the file is written");
    let loaded = Settings::load(&path).expect("the file loads");
    let read = SchedulerOptions::from_settings(&loaded);
    assert_eq!(
        read.timeout,
        Duration::from_millis(1500),
        "the file is read"
    );
    assert!(read.kill_on_failure);
    assert!(!read.collect_stdout);
    assert_eq!(read.output_limit_bytes, 64);
}
