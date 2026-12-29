//! `emt run` — one command on many hosts, from the shell.
//!
//! ## What it is
//!
//! ```text
//! emt run [ALIAS…] [--group G] [--filter Q] [--targets FILE]
//!              [-J HOP] [--parallel N] [--timeout S] [--kill-on-failure]
//!              [--dry-run] [--stream|--unified|--json|--csv] -- CMD…
//! ```
//!
//! The **selection** is one of the four ways to name hosts — the aliases on
//! the command line, a group, the sidebar's query, or a file of aliases — and
//! the **command** is what follows `--`. Everything between the two is the
//! parallel exec's own model: [`emuterra_parallel`] selects the hosts, fills
//! the tokens (`%h`, `%u`, `%p`, `%n`, `%d`, `%%`) and schedules them; this
//! module is the **driver** the model asks for.
//!
//! ## The driver, and why it is threads
//!
//! The scheduler is a **model**: it decides how many tasks run at once, which one is overdue and
//! what a failure does to the others, and it never spawns a thread. The driver is here, in the
//! command, because this is the program that has a person at a terminal and no event loop.
//!
//! The command line has **no runtime of its own**, and the SSH runner owns the one runtime every
//! host connects on ([`emuterra_core::SshRunner`]). So a task is a **thread** — at most
//! `--parallel` of them at any moment, never one per host — and each thread calls the runner's
//! blocking door. The events (a chunk of output, a task that ended) come back over one channel, and
//! the main thread is the one that talks to the scheduler.
//!
//! ## A parallel run never asks a person
//!
//! The provider is the core crate's own — [`emuterra_core::parallel::run_provider`] over
//! [`emuterra_core::parallel::NonInteractiveProvider`]: the credential store and the session cache,
//! the agent, and **nobody**. A host whose password is not saved fails its own row with the
//! sentence that names `emt secret set`, an untrusted host key fails its row with `emt
//! known-hosts add`, and the other hosts keep running. Forty-five prompts are not a feature. The
//! **window** builds the same provider through the same function, so the window and the command line cannot
//! disagree about how a host is reached.
//!
//! ## The exit codes
//!
//! | Code | Meaning |
//! |---|---|
//! | `0` | every host ran its command and exited `0` |
//! | `1` | at least one host failed, was not reached or timed out — the rows say which |
//! | `2` | a usage fault — no command, two selections, two display modes |
//! | `5` | the selection named nothing — no such alias, an empty group, a filter that matched nobody |
//! | `130` | interrupted — the shell's report of the signal that ended the run |
//!
//! The **interrupt** is the shell's own: the command installs no signal handler (a handler needs a
//! signal facility this build does not carry, and `unsafe` is forbidden here), so `Ctrl+C` ends the
//! process the way it ends any other, and `$?` is `130`. The rows are **not** printed then — a
//! partial summary needs a cancel flag the signal sets, and that is the window's driver where the
//! event loop already owns one.
//!
//!
//! ## The dry run
//!
//! `--dry-run` fills the tokens for every host and prints the host and the
//! command it would run — and it **dials nothing**, builds no runner and reads
//! no credential.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use emuterra_core::parallel::{RunProvider, SshRunner};
use emuterra_core::password::SessionCache;
use emuterra_parallel::{
    export::{to_csv, to_json},
    stream, substitute, unified, CancelSignal, Candidate, HostFacts, Hosts, OutputSink, RunError,
    Scheduler, SchedulerAction, SchedulerOptions, SelectError, Selector, Stream, Target,
    TaskRequest,
};
use emuterra_secrets::SecretStore;
use emuterra_session::filter::parse_query;
use emuterra_session::Settings;

use crate::cmd_exec::{exit_style, own_code};
use crate::{Ctx, EXIT_CONFIG, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// How long the driver waits for an event before it asks the scheduler about
/// the deadlines.
///
/// A tenth of a second is short enough for a timeout to be noticed at the
/// second it is due and long enough that an idle run costs nothing. The
/// runner's own cancel poll is the same size, for the same reason.
const POLL: Duration = Duration::from_millis(100);

/// The display of a run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// One block per host, under `host$` — the default.
    #[default]
    Stream,
    /// One transcript, every line prefixed `host: `.
    Unified,
    /// The record export writes.
    Json,
    /// The record as a spreadsheet.
    Csv,
}

impl Mode {
    /// The mode as a word — for a message and for a test.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Stream => "stream",
            Mode::Unified => "unified",
            Mode::Json => "json",
            Mode::Csv => "csv",
        }
    }
}

/// The arguments of `emt run`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunArgs {
    /// The aliases, named one by one.
    pub aliases: Vec<String>,
    /// A bookmark group — the folder path.
    pub group: Option<String>,
    /// The sidebar's own query.
    pub filter: Option<String>,
    /// A file of aliases, one per line.
    pub targets_file: Option<PathBuf>,
    /// The **jump host** (`-J`), the same word `emt ssh -J` and
    /// `emt exec -J` take.
    ///
    /// It is a `ProxyJump` directive on the **command line**, so it applies to
    /// **every** host of the run and **replaces** the `ProxyJump` of the
    /// hosts' own configuration — the one layer and one order the resolution
    /// has. Without it a run still follows the config's chain: the flag names
    /// the hop, it does not turn the chain on.
    pub jump_host: Option<String>,
    /// How many hosts run at once
    ///
    /// The default is `parallel.default_parallel`.
    pub parallel: Option<usize>,
    /// The deadline of one host, in **seconds**.
    ///
    /// The global `--timeout` is in milliseconds (it is the connect's and the
    /// IPC's bound); this flag is this command's own deadline, in the unit the
    /// plan's usage gives it. When it is absent the global flag's milliseconds
    /// are used, and when that is absent too the settings' own
    /// `parallel.default_timeout_ms`.
    pub timeout_s: Option<u64>,
    /// Stop the queued and running hosts at the first failure.
    ///
    /// The **flag turns the setting on**; it does not turn it off, for the
    /// same reason `--yes` cannot turn a confirmation off in reverse: a flag
    /// that means "on" in the command line and "off" somewhere else is two
    /// flags wearing one name.
    pub kill_on_failure: bool,
    /// Fill the tokens and print the commands; run nothing.
    pub dry_run: bool,
    /// The display.
    pub mode: Mode,
    /// The command, as the words after `--`.
    pub command: Vec<String>,
}

/// What the command produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOutput {
    /// What goes to stdout — the run's data.
    pub stdout: String,
    /// What goes to stderr — the notes and the faults.
    pub stderr: String,
    /// The exit code of the run.
    pub code: u8,
}

impl RunOutput {
    /// A fault: a message on stderr and a code.
    fn fault(message: impl Into<String>, code: u8) -> Self {
        Self {
            stdout: String::new(),
            stderr: message.into(),
            code,
        }
    }

    /// Writes the two streams where they belong and returns the code.
    pub fn print(&self) -> u8 {
        if !self.stdout.is_empty() {
            let mut out = std::io::stdout();
            let _ = out.write_all(self.stdout.as_bytes());
            let _ = out.flush();
        }
        if !self.stderr.is_empty() {
            let mut err = std::io::stderr();
            let _ = err.write_all(self.stderr.as_bytes());
            let _ = err.flush();
        }
        self.code
    }
}

/// The seams of the command — what a test chooses.
///
/// The store is a seam because the product's store is the OS keyring, and a
/// test that wrote a secret into it would be a test that changes the world.
/// The **runner** is not a seam: the honest proof of "the run reaches every
/// host" is a run over the in-process SSH fixture, which is a real key
/// exchange, a real `exec` request and a real exit status — not a fake that
/// says what the command wanted to hear.
pub struct Seams {
    /// The credential store.
    pub store: Arc<dyn SecretStore>,
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, args: &RunArgs) -> u8 {
    // A **dry run** reads no credential and dials nothing, so it opens **no
    // store**: a command that only prints a list has no business asking the
    // operating system's keychain for anything.
    let store: Arc<dyn SecretStore> = if args.dry_run {
        Arc::new(emuterra_secrets::MemoryStore::new())
    } else {
        crate::store::selected(ctx, Arc::new(crate::store::TtyUnlocker::from_stdin())).store
    };
    let seams = Seams { store };
    output_with(ctx, args, &seams).print()
}

/// Runs the command and hands back what it produced — the shape a test reads.
pub fn output_with(ctx: &Ctx, args: &RunArgs, seams: &Seams) -> RunOutput {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => return RunOutput::fault(format!("✗ {error}\n"), error.exit_code()),
    };
    let style = exit_style(&settings);

    // **The command is required**: `run` without a command is `emt ssh`
    // to every host, which is not a thing that can exist.
    if args.command.is_empty() {
        return RunOutput::fault(
            "✗ `run` needs a command\n  emt run [ALIAS…] -- CMD…\n",
            own_code(&style, EXIT_USAGE),
        );
    }

    // The **jump host**: a hop that names nothing is a fault of the same shape
    // `emt ssh -J` and `emt exec -J` answer — the flag carries a
    // host, and an empty word is no host. Refused **before** the selection, so
    // an `-J ""` dials nothing on any platform.
    if args
        .jump_host
        .as_deref()
        .is_some_and(|jump| jump.trim().is_empty())
    {
        return RunOutput::fault(
            "✗ the jump host may not be empty\n  -J names a host of the ssh config, or user@host[:port]\n",
            own_code(&style, EXIT_USAGE),
        );
    }

    // The **display**: one at most. `--json` is the CLI's global flag (there
    // cannot be a second `--json` in one command tree), so it arrives in the
    // context and not in the arguments.
    let mode = args.mode;
    if ctx.json && mode != Mode::Json {
        return RunOutput::fault(
            format!(
                "✗ `--json` and `--{}` cannot be combined\n  both are the run's display\n",
                mode.label()
            ),
            own_code(&style, EXIT_USAGE),
        );
    }

    // The **selection**: exactly one way of naming the hosts.
    let selector = match selector_of(args, &style) {
        Ok(selector) => selector,
        Err(fault) => return fault,
    };

    // The **hosts**: the ssh config's own list, resolved the way the listing
    // and the sidebar resolve them — one answer to "what are this host's
    // values".
    let config_path = match ctx
        .ssh_config
        .clone()
        .map(Ok)
        .unwrap_or_else(|| crate::resolve_ssh_config(None))
    {
        Ok(path) => path,
        Err(message) => {
            return RunOutput::fault(format!("✗ {message}\n"), own_code(&style, EXIT_CONFIG))
        }
    };
    let (cfg, opts) = crate::load_ssh_config(&config_path);
    let parallel = emuterra_parallel::ParallelSettings::from_settings(&settings);
    let (all, stands_for) = candidates(&cfg, &opts, ctx.bookmarks_path.as_deref());
    let hosts = Hosts::new(all, parallel.max_hosts);
    let selector = match selector {
        Selector::Aliases(names) => {
            let mut wanted: Vec<String> = Vec::with_capacity(names.len());
            for name in names {
                let name = stands_for.get(&name).cloned().unwrap_or(name);
                if !wanted.contains(&name) {
                    wanted.push(name);
                }
            }
            Selector::Aliases(wanted)
        }
        other => other,
    };

    let filter_mode = emuterra_session::filter::mode_from_settings(&settings);
    let targets = match emuterra_parallel::select_with_mode(&selector, &hosts, filter_mode) {
        Ok(targets) => targets,
        Err(error) => {
            let code = match error {
                SelectError::Empty | SelectError::Unknown { .. } => EXIT_NOT_FOUND,
                SelectError::TooMany { .. } => EXIT_USAGE,
            };
            return RunOutput::fault(
                format!("✗ {}\n{}", refusal(&error), advice_for(&error)),
                own_code(&style, code),
            );
        }
    };

    // The **command**: the words joined, the way OpenSSH sends them — the
    // server's own shell reads the line (`emt exec` does the same).
    let command = args.command.join(" ");

    // The **dry run**: the substitution for every host and **no dial** at all.
    if args.dry_run {
        return dry_run(args, &targets, &command);
    }

    let options = options_of(args, &settings, ctx.timeout);

    let cache = Arc::new(SessionCache::new(Duration::from_secs(
        settings
            .num_or_default("ssh.password_cache_idle_s")
            .max(0.0) as u64,
    )));
    // The **provider** and the **weak algorithms** are the core crate's own
    // answers: the window builds the same two, and a second answer to either
    // would be a run that reaches a host differently depending on which
    // front-end started it.
    let provider: Arc<dyn RunProvider> =
        emuterra_core::parallel::run_provider(Arc::clone(&seams.store), cache, &settings);
    let legacy =
        emuterra_core::connect::LegacyRule::from_settings(&settings, ctx.bookmarks_path.clone());
    // The **jump host** is a directive of the command line, in the shape the
    // session's own `-J` gives it (`cmd_exec::command_line`, `cmd_ssh`): the
    // chain is then read by the core's one resolution and dialled by its one
    // chain code, so a run reaches a host through a hop exactly as `emt
    // exec -J` reaches one host.
    let mut command_line = Vec::new();
    if let Some(jump) = &args.jump_host {
        command_line.push(("ProxyJump".to_string(), jump.clone()));
    }
    let runner = match SshRunner::over_hosts(&config_path, ctx.bookmarks_path.clone(), provider) {
        Ok(runner) => runner
            .with_legacy_rule(legacy)
            .with_command_line(command_line),
        Err(error) => {
            return RunOutput::fault(format!("✗ {error}\n"), own_code(&style, EXIT_GENERAL))
        }
    };

    let mut stderr = String::new();
    if !ctx.quiet {
        stderr.push_str(&format!(
            "emuterra: {} host{}, {} at a time\n",
            targets.len(),
            if targets.len() == 1 { "" } else { "s" },
            options.concurrency.max(1),
        ));
    }

    let results = drive(
        Arc::new(runner),
        targets,
        &command,
        options,
        ctx.quiet,
        &mut stderr,
    );

    let data = match mode {
        Mode::Stream => stream(&results),
        Mode::Unified => unified(&results),
        Mode::Json => to_json(&results, &command),
        Mode::Csv => to_csv(&results),
    };
    let code = if results.iter().all(|row| row.state.is_ok()) {
        EXIT_OK
    } else {
        // A run with one failed host is **one** answer for a script: `1` —
        // the rows say which host and why (`--json` is the machine's answer,
        // the stream is the person's).
        EXIT_GENERAL
    };
    RunOutput {
        stdout: data,
        stderr,
        code,
    }
}

/// The selector the arguments name — and the fault of naming none or two.
fn selector_of(args: &RunArgs, style: &crate::cmd_exec::ExitStyle) -> Result<Selector, RunOutput> {
    let named: Vec<&str> = [
        (!args.aliases.is_empty()).then_some("the aliases"),
        args.group.as_ref().map(|_| "--group"),
        args.filter.as_ref().map(|_| "--filter"),
        args.targets_file.as_ref().map(|_| "--targets"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if named.len() > 1 {
        return Err(RunOutput::fault(
            format!(
                "✗ one selection at a time: {}\n  a run either names its hosts, or names a group, a filter or a file\n",
                named.join(", ")
            ),
            own_code(style, EXIT_USAGE),
        ));
    }
    if let Some(path) = &args.targets_file {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                return Err(RunOutput::fault(
                    format!(
                        "✗ the targets file {} could not be read: {error}\n",
                        path.display()
                    ),
                    own_code(style, EXIT_NOT_FOUND),
                ))
            }
        };
        let aliases: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_string)
            .collect();
        if aliases.is_empty() {
            return Err(RunOutput::fault(
                format!(
                    "✗ the targets file {} names no host\n  one alias per line, and `#` starts a comment\n",
                    path.display()
                ),
                own_code(style, EXIT_NOT_FOUND),
            ));
        }
        return Ok(Selector::Aliases(aliases));
    }
    if let Some(group) = &args.group {
        return Ok(Selector::Group(group.clone()));
    }
    if let Some(query) = &args.filter {
        return Ok(Selector::Filter(parse_query(query)));
    }
    if !args.aliases.is_empty() {
        return Ok(Selector::Aliases(args.aliases.clone()));
    }
    Err(RunOutput::fault(
        "✗ the selection names no host\n  emt run [ALIAS…] -- CMD…\n  \
           emt run --group GROUP -- CMD…\n  emt run --filter QUERY -- CMD…\n  \
           emt run --targets FILE -- CMD…\n",
        own_code(style, EXIT_NOT_FOUND),
    ))
}

/// The refusal itself, in the command's own voice.
///
/// [`SelectError`]'s `Display` is the **library's** sentence — it says "the
/// selection names 1 that match no host", which is true and hard to read. The
/// person typed an alias, so the command says exactly that: which alias is
/// not a host. The counts and the ceiling keep their own sentences, because
/// there the number is the point.
fn refusal(error: &SelectError) -> String {
    match error {
        SelectError::Unknown { names } if names.len() == 1 => {
            format!("there is no host named {}", names[0])
        }
        SelectError::Unknown { names } => {
            format!("there are no hosts named {}", names.join(", "))
        }
        other => other.to_string(),
    }
}

/// The sentence a refused selection is followed by.
fn advice_for(error: &SelectError) -> &'static str {
    match error {
        SelectError::Empty => {
            "  the selection matched no saved host and no host of the ssh config\n  \
             `emt hosts --all` lists the aliases\n"
        }
        SelectError::Unknown { .. } => {
            "  `emt hosts --all` lists the aliases\n  \
             a typo must not leave part of the fleet untouched, so it is refused\n"
        }
        SelectError::TooMany { .. } => "  narrow the selection, or raise `parallel.max_hosts`\n",
    }
}

/// The options of the run: the settings, the flags and the global timeout.
///
/// **The flags win over the settings**, because a person who typed one meant
/// it; the settings are what the person did not type.
fn options_of(
    args: &RunArgs,
    settings: &Settings,
    global_timeout_ms: Option<u64>,
) -> SchedulerOptions {
    let mut options = SchedulerOptions::from_settings(settings);
    if let Some(parallel) = args.parallel {
        options.concurrency = parallel.max(1);
    }
    if args.kill_on_failure {
        options.kill_on_failure = true;
    }
    if let Some(seconds) = args.timeout_s {
        options.timeout = Duration::from_secs(seconds);
    } else if let Some(milliseconds) = global_timeout_ms {
        // The global flag is the connect's bound and is in **milliseconds**;
        // it is honoured here rather than ignored, because a flag that is
        // silently ignored is a flag the person believes is in force.
        options.timeout = Duration::from_millis(milliseconds);
    }
    options
}

/// The **dry run** — every host and the command it would run, and nothing
/// dialled.
fn dry_run(args: &RunArgs, targets: &[Target], command: &str) -> RunOutput {
    let mut lines: Vec<(String, String)> = Vec::with_capacity(targets.len());
    for target in targets {
        let (filled, _missing) = substitute(command, &target.facts);
        lines.push((target.alias().to_string(), filled));
    }
    if args.mode == Mode::Json {
        let hosts: Vec<serde_json::Value> = lines
            .iter()
            .map(|(host, command)| serde_json::json!({ "host": host, "command": command }))
            .collect();
        let document = serde_json::json!({ "command": command, "dry_run": true, "hosts": hosts });
        return RunOutput {
            stdout: format!(
                "{}\n",
                serde_json::to_string_pretty(&document).unwrap_or_default()
            ),
            stderr: String::new(),
            code: EXIT_OK,
        };
    }
    let mut stdout = String::new();
    for (host, command) in &lines {
        stdout.push_str(host);
        stdout.push_str(": ");
        stdout.push_str(command);
        stdout.push('\n');
    }
    RunOutput {
        stdout,
        stderr: String::new(),
        code: EXIT_OK,
    }
}

/// Every host the selection can name — the ssh config's and the saved ones — and
/// the config names a saved host stands in for.
///
/// The facts are the **same five** the sidebar's filter and `emt hosts`
/// match against, and they are built the same way: the alias, the resolved
/// user, the resolved host name, the resolved port and the group's **path**.
fn candidates(
    cfg: &emuterra_sshconf::ParsedConfig,
    opts: &emuterra_sshconf::ResolveOpts,
    bookmarks: Option<&std::path::Path>,
) -> (Vec<Candidate>, BTreeMap<String, String>) {
    let mut all = config_candidates(cfg, opts);
    let mut stands_for = BTreeMap::new();
    // A bookmarks file that cannot be read selects no saved host; the hosts of
    // the config are still there, and a name that matches nothing is refused.
    let saved = bookmarks
        .and_then(|path| {
            emuterra_session::bookmarks::BookmarkStore::new(path.to_path_buf())
                .load()
                .ok()
        })
        .unwrap_or_default();
    for bookmark in &saved {
        let alias = bookmark.alias.as_deref().map_or("", str::trim);
        let config_name = if alias.is_empty() {
            bookmark.name.as_str()
        } else {
            alias
        };
        let from_config = all
            .iter()
            .position(|candidate| candidate.facts.alias == config_name);
        let resolved = emuterra_core::target::resolve_bookmark_with(bookmark, cfg, opts);
        // The folder of the sidebar. A saved host outside every folder keeps the
        // group the config gives it.
        let folder = bookmark.group.clone().filter(|group| !group.is_empty());
        let group = folder
            .or_else(|| from_config.map(|at| all[at].facts.group.clone()))
            .unwrap_or_default();
        let candidate = Candidate::closed(HostFacts {
            alias: bookmark.name.clone(),
            user: resolved.user,
            group,
            port: resolved.port.to_string(),
            hostname: resolved.hostname,
            tags: bookmark.tags.clone(),
        });
        // One host is one row: the saved host stands in for the config's, and the
        // config's own name still selects it.
        match from_config {
            Some(at) => {
                stands_for.insert(config_name.to_string(), bookmark.name.clone());
                all[at] = candidate;
            }
            None => all.push(candidate),
        }
    }
    (all, stands_for)
}

/// The hosts of the ssh config.
fn config_candidates(
    cfg: &emuterra_sshconf::ParsedConfig,
    opts: &emuterra_sshconf::ResolveOpts,
) -> Vec<Candidate> {
    cfg.scan_all(opts)
        .hosts
        .iter()
        .flat_map(|block| {
            block
                .patterns
                .iter()
                .filter(|pattern| is_concrete_alias(pattern))
                .map(move |alias| (block, alias))
        })
        .map(|(block, alias)| {
            let resolved = emuterra_sshconf::resolve_with(cfg, alias, opts);
            Candidate::closed(HostFacts {
                alias: alias.clone(),
                user: resolved.user,
                group: block
                    .group
                    .as_ref()
                    .filter(|group| !group.is_empty())
                    .map(|group| {
                        group
                            .0
                            .join(&emuterra_session::bookmarks::FOLDER_SEPARATOR.to_string())
                    })
                    .unwrap_or_default(),
                port: resolved.port.to_string(),
                hostname: resolved.hostname,
                tags: Vec::new(),
            })
        })
        .collect()
}

/// Whether a `Host` pattern is a host's name and not a pattern.
///
/// `Host *` and `Host ?x` are patterns, not aliases, and the negations `!foo`
/// exclude rather than add — the same rule `emt hosts` applies.
fn is_concrete_alias(pattern: &str) -> bool {
    !pattern.is_empty()
        && !pattern.starts_with('!')
        && !pattern.contains('*')
        && !pattern.contains('?')
        && !pattern.contains('[')
}

/// What a task reported, as the note on stderr.
fn state_word(code: u32) -> String {
    if code == 0 {
        "ok".to_string()
    } else {
        format!("failed (exit {code})")
    }
}

/// The message a task's output is carried on.
enum Event {
    /// A chunk of one host's output.
    Output {
        /// The host.
        alias: String,
        /// Which stream it came on.
        stream: Stream,
        /// The bytes, as they arrived.
        bytes: Vec<u8>,
    },
    /// The task is over — or could not run at all.
    Done {
        /// The host.
        alias: String,
        /// The exit status, or the reason the task never ran.
        result: Result<u32, RunError>,
    },
}

/// Where a task's output goes: to the channel the driver reads.
struct Forward {
    /// The host the output belongs to.
    alias: String,
    /// The channel to the driver.
    tx: mpsc::Sender<Event>,
}

impl OutputSink for Forward {
    fn stdout(&mut self, bytes: &[u8]) {
        let _ = self.tx.send(Event::Output {
            alias: self.alias.clone(),
            stream: Stream::Stdout,
            bytes: bytes.to_vec(),
        });
    }

    fn stderr(&mut self, bytes: &[u8]) {
        let _ = self.tx.send(Event::Output {
            alias: self.alias.clone(),
            stream: Stream::Stderr,
            bytes: bytes.to_vec(),
        });
    }
}

/// The cancel flag of one task, as the runner asks for it.
struct Flag(Arc<AtomicBool>);

impl CancelSignal for Flag {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Drives the scheduler over the runner: start what may start, collect what
/// ends, and tell the scheduler the time.
///
/// The threads are bounded by the scheduler's concurrency — a thread per
/// **running** task and never one per host — and every one of them is joined
/// before this returns, so no task outlives the run.
fn drive(
    runner: Arc<SshRunner>,
    targets: Vec<Target>,
    command: &str,
    options: SchedulerOptions,
    quiet: bool,
    stderr: &mut String,
) -> Vec<emuterra_parallel::TaskResult> {
    let mut scheduler = Scheduler::new(targets, command, options);
    let (tx, rx) = mpsc::channel::<Event>();
    let started = Instant::now();
    let mut flags: HashMap<String, Arc<AtomicBool>> = HashMap::new();
    let mut threads: Vec<std::thread::JoinHandle<()>> = Vec::new();

    loop {
        let now = started.elapsed();
        for action in scheduler.tick(now) {
            stop(&flags, action);
        }
        for task in scheduler.next_batch(now) {
            let alias = task.target.alias().to_string();
            let flag = Arc::new(AtomicBool::new(false));
            flags.insert(alias.clone(), Arc::clone(&flag));
            let runner = Arc::clone(&runner);
            let tx = tx.clone();
            threads.push(std::thread::spawn(move || {
                let mut sink = Forward {
                    alias: alias.clone(),
                    tx: tx.clone(),
                };
                let request = TaskRequest {
                    target: task.target,
                    command: task.command,
                    missing_tokens: task.missing_tokens,
                };
                let result = runner.run_blocking(request, &mut sink, &Flag(flag));
                let _ = tx.send(Event::Done { alias, result });
            }));
        }

        if scheduler.is_finished() {
            break;
        }

        match rx.recv_timeout(POLL) {
            Ok(Event::Output {
                alias,
                stream,
                bytes,
            }) => scheduler.on_output(&alias, stream, &bytes),
            Ok(Event::Done { alias, result }) => {
                let at = started.elapsed();
                let actions = match result {
                    Ok(code) => {
                        if !quiet {
                            stderr.push_str(&format!("  {alias}: {}\n", state_word(code)));
                        }
                        scheduler.on_exit(&alias, code, at)
                    }
                    Err(error) => {
                        if !quiet {
                            stderr.push_str(&format!("  {alias}: {error}\n"));
                        }
                        scheduler.on_error(&alias, error, at)
                    }
                };
                for action in actions {
                    stop(&flags, action);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // The channel cannot disconnect while this thread holds a sender;
            // if it ever does, the run ends with the rows it has.
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    drop(tx);
    for thread in threads {
        let _ = thread.join();
    }
    scheduler.results()
}

/// Tells one task to stop.
fn stop(flags: &HashMap<String, Arc<AtomicBool>>, action: SchedulerAction) {
    let SchedulerAction::Cancel { alias, .. } = action;
    if let Some(flag) = flags.get(&alias) {
        flag.store(true, Ordering::Relaxed);
    }
}
