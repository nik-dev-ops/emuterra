//! The parallel panel's **model**.
//!
//! ## What this is, and what it is not
//!
//! *Run on many hosts…* opens a dialog with a selector, a command, how many
//! hosts run at once, a timeout and the kill switch. Before it runs anything it
//! shows the person **the hosts and the command each of them will get**, and a
//! run over enough hosts needs a **second** *Run*. When it is over, the same
//! panel shows the three views of the run — the table, the stream and the
//! unified transcript — and offers a retry of the rows that did not succeed.
//!
//! This module is the **model** of that dialog, exactly as `tunnel_panel.rs` is
//! the model of the *Tools* side tab: the form, the preview, the view's mode
//! and selection, the retry. It draws nothing, it opens no socket, it spawns no
//! thread and it reads no clock. Everything here is a function of its
//! arguments, so every rule is a test with no display server and no host.
//!
//! ## The three rules the model keeps
//!
//! 1. **The preview is the command that will run, not the template.** The
//!    command is substituted per host with the **crate's own** substitution, so
//!    what the dialog shows and what the scheduler is handed cannot differ. A
//!    preview built from the template would show `echo %h` and run `echo web-1`.
//! 2. **The threshold is `>` and not `>=`, and `0` means always.** The setting
//!    is a number of hosts **above** which a second *Run* is asked for
//!    (`parallel.confirm_above`, see the settings). A run of exactly that many
//!    hosts is a run the person planned; one host more is the filter that
//!    matched the fleet. `0` is the schema's way of saying *always ask*, so the
//!    comparison would otherwise never ask.
//! 3. **A retry is offered for the rows that did not succeed.** The retry is
//!    the word the panel uses, and retrying a host whose command exited `0` is
//!    a **second run** of a command that already did what it was asked — the
//!    person who wants that starts a run, and the person who saw three failures
//!    in forty-five rows gets exactly three.
//!
//! ## The three views are the crate's text
//!
//! The table, the stream and the unified view are
//! [`emuterra_parallel::table_rows`], [`emuterra_parallel::stream`] and
//! [`emuterra_parallel::unified`] — the **same bytes** `emt run --stream`
//! and `emt run --unified` print. A second renderer in the window would be
//! a second answer to "what does this run look like", and the two would drift.
//!
//! ## No number is written here
//!
//! Every count and duration comes from `settings.toml` through the schema:
//! `parallel.default_parallel`, `parallel.default_timeout_ms`,
//! `parallel.kill_on_failure` and `parallel.confirm_above`. The keys this module
//! is the **first reader** of are named beside [`ParallelForm::from_settings`].

use std::time::Duration;

use emuterra_parallel::views::{stream, table_rows, unified, TableRow};
use emuterra_parallel::{
    select, substitute, Hosts, ParallelSettings, SelectError, Selector, Target, TaskResult,
};
use emuterra_session::filter::parse_query;
use emuterra_session::Settings;

/// The form the dialog is filled in with.
///
/// | Field | What it is | Where its default comes from |
/// |---|---|---|
/// | [`Self::selector`] | which hosts | the person's choice; starts as the aliases they typed |
/// | [`Self::command`] | what to run | the person's command |
/// | [`Self::concurrency`] | how many hosts at once | `parallel.default_parallel` |
/// | [`Self::timeout`] | how long one task may take | `parallel.default_timeout_ms` (`0` = none) |
/// | [`Self::kill_on_failure`] | stop the rest after one failure | `parallel.kill_on_failure` |
///
/// The confirmation threshold is **not** a field: it is a setting and not a
/// choice of the moment, so [`Self::confirm_above`] reads it and there is no
/// setter to disagree with the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParallelForm {
    selector: Selector,
    command: String,
    concurrency: usize,
    timeout: Duration,
    kill_on_failure: bool,
    confirm_above: usize,
}

impl ParallelForm {
    /// The form the settings say.
    ///
    /// ## The keys and their **first** readers
    ///
    /// * `parallel.confirm_above` — this module is its **first** reader;
    /// * `parallel.default_parallel`, `parallel.default_timeout_ms` and
    ///   `parallel.kill_on_failure` are read here as the form's starting
    ///   values, beside the readers the scheduler and the crate already have.
    ///
    /// ## No copy of a default
    ///
    /// A key that is absent from the file falls back to the **schema's own**
    /// default, read through [`Settings::int_or_default`] and
    /// [`Settings::bool_or_default`]. A literal written beside the read would be
    /// a second copy of a number whose only home is
    /// `crates/emuterra-session/src/defaults/`.
    pub fn from_settings(settings: &Settings) -> Self {
        let parallel = ParallelSettings::from_settings(settings);
        Self {
            selector: Selector::Aliases(Vec::new()),
            command: String::new(),
            concurrency: parallel.default_parallel,
            timeout: Duration::from_millis(at_least_zero(
                settings.int_or_default("parallel.default_timeout_ms"),
            ) as u64),
            kill_on_failure: settings.bool_or_default("parallel.kill_on_failure"),
            confirm_above: at_least_zero(settings.int_or_default("parallel.confirm_above")),
        }
    }

    /// The hosts the form names.
    pub fn selector(&self) -> &Selector {
        &self.selector
    }

    /// The command, with its tokens still in it.
    pub fn command(&self) -> &str {
        &self.command
    }

    /// How many hosts run at once.
    pub fn concurrency(&self) -> usize {
        self.concurrency
    }

    /// How long one task may take. **Zero** means no timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Whether the first failure stops the rest.
    pub fn kill_on_failure(&self) -> bool {
        self.kill_on_failure
    }

    /// The number of hosts **above** which the run needs a second *Run*.
    ///
    /// `0` means **always** — see the module's rule 2.
    pub fn confirm_above(&self) -> usize {
        self.confirm_above
    }

    /// Name the hosts another way.
    pub fn set_selector(&mut self, selector: Selector) {
        self.selector = selector;
    }

    /// Select the hosts by the **sidebar's own query**.
    ///
    /// The text is parsed by [`emuterra_session::filter::parse_query`] — the
    /// one query language the sidebar, `emt hosts --filter` and
    /// `emt run --filter` all speak. A second parser here would be a
    /// second answer to "which host does this query mean".
    pub fn set_filter_text(&mut self, text: &str) {
        self.selector = Selector::Filter(parse_query(text));
    }

    /// Set the command. Its tokens are filled in per host by [`Self::preview`].
    pub fn set_command(&mut self, command: impl Into<String>) {
        self.command = command.into();
    }

    /// Set how many hosts run at once.
    ///
    /// A concurrency of zero is not a concurrency — a run that starts nothing
    /// would report forty-five rows that never ran — so it is read as **one**.
    pub fn set_concurrency(&mut self, concurrency: usize) {
        self.concurrency = concurrency.max(1);
    }

    /// Set how long one task may take. **Zero** means no timeout.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Set whether the first failure stops the rest.
    pub fn set_kill_on_failure(&mut self, kill: bool) {
        self.kill_on_failure = kill;
    }

    /// The hosts and the command **each of them will get**, before anything
    /// runs.
    ///
    /// The selection is the crate's own ([`emuterra_parallel::select`]), so the
    /// ceiling (`parallel.max_hosts`), the empty refusal and the unknown-name
    /// refusal are the ones the CLI's `emt run` has — the dialog cannot
    /// promise a run the command would refuse, or refuse one it would run.
    pub fn preview(&self, hosts: &Hosts) -> Result<Preview, SelectError> {
        let targets = select(&self.selector, hosts)?;
        let commands = targets
            .iter()
            .map(|target| substitute(&self.command, &target.facts).0)
            .collect();
        let needs_confirmation = needs_confirmation(targets.len(), self.confirm_above);
        Ok(Preview {
            targets,
            commands,
            needs_confirmation,
        })
    }
}

/// Whether a run of `hosts` needs a second *Run*.
///
/// The threshold is **above**, not **at**, and `0` means **always** (the
/// module's rule 2). Written as a free function because it is one rule with two
/// readers — the form's preview and, later, the dialog's *Run* button.
pub fn needs_confirmation(hosts: usize, confirm_above: usize) -> bool {
    confirm_above == 0 || hosts > confirm_above
}

/// What the dialog shows before it runs: every host, its command, and whether
/// the person has to say *Run* twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// The hosts the selection chose, in the selection's order.
    pub targets: Vec<Target>,
    /// The command of each host, **substituted**, in the same order as
    /// [`Self::targets`].
    pub commands: Vec<String>,
    /// Whether a second *Run* is needed — [`needs_confirmation`].
    pub needs_confirmation: bool,
}

impl Preview {
    /// How many hosts the run would reach.
    pub fn len(&self) -> usize {
        self.targets.len()
    }

    /// Whether the run would reach no host at all.
    ///
    /// The selection refuses an empty one, so this is `false` for every preview
    /// that exists — it is here so that a caller's `if preview.is_empty()` is a
    /// question rather than a lint.
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// The host and its command, one pair per row, in the selection's order.
    pub fn rows(&self) -> Vec<(&str, &str)> {
        self.targets
            .iter()
            .zip(&self.commands)
            .map(|(target, command)| (target.alias(), command.as_str()))
            .collect()
    }

    /// The command a host will get, or `None` when it is not in the preview.
    pub fn command_for(&self, alias: &str) -> Option<&str> {
        let index = self.targets.iter().position(|t| t.alias() == alias)?;
        self.commands.get(index).map(String::as_str)
    }
}

/// Which of the three displays the panel is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// One row per host: the host, its state, its exit code, its time and the
    /// first line of what it said.
    Table,
    /// One block per host, under `host$`.
    Stream,
    /// Every line prefixed with `host: `.
    Unified,
}

impl ViewMode {
    /// The mode as a **word**, for the switcher and for a test.
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Table => "table",
            ViewMode::Stream => "stream",
            ViewMode::Unified => "unified",
        }
    }

    /// The next mode, in the order the switcher cycles them.
    pub fn next(self) -> Self {
        match self {
            ViewMode::Table => ViewMode::Stream,
            ViewMode::Stream => ViewMode::Unified,
            ViewMode::Unified => ViewMode::Table,
        }
    }
}

/// The rows of a run, the mode they are shown in, and the selected row.
///
/// A view is built **from the rows of a run** and never from a command: it
/// cannot start anything, and a drawing that changed it would be a drawing that
/// ran a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultsView {
    mode: ViewMode,
    results: Vec<TaskResult>,
    rows: Vec<TableRow>,
    selected: Option<usize>,
}

impl ResultsView {
    /// A view of a run's rows, showing the table.
    ///
    /// The table is the mode a run opens in: it is the one that says which hosts
    /// failed, and a person who ran forty-five commands is looking for those.
    /// The rows are [`table_rows`]'s own — the failures first, then by host — so
    /// the view and `emt run`'s summary cannot disagree.
    pub fn new(results: Vec<TaskResult>) -> Self {
        Self {
            mode: ViewMode::Table,
            rows: table_rows(&results),
            results,
            selected: None,
        }
    }

    /// The mode being shown.
    pub fn mode(&self) -> ViewMode {
        self.mode
    }

    /// Show another mode.
    pub fn set_mode(&mut self, mode: ViewMode) {
        self.mode = mode;
    }

    /// Move to the next mode, as the switcher does.
    pub fn next_mode(&mut self) {
        self.mode = self.mode.next();
    }

    /// The rows of the run, in the table's order.
    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }

    /// The run's own rows, in the order the run finished them.
    pub fn results(&self) -> &[TaskResult] {
        &self.results
    }

    /// The selected row, as an index into [`Self::rows`].
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Select a row, by its index in [`Self::rows`].
    ///
    /// An index past the last row selects **nothing**: a selection that names a
    /// row that is not there is a selection the window cannot draw. The
    /// selection is a row of the **table** in every mode, because the table is
    /// the one list of rows all three views describe.
    pub fn select(&mut self, index: usize) {
        self.selected = if index < self.rows.len() {
            Some(index)
        } else {
            None
        };
    }

    /// The text of the mode being shown.
    ///
    /// The stream and the unified view are the crate's own functions, byte for
    /// byte; the table is its [`TableRow`]s written one per line, so that the
    /// window's table is a rendering of the same five facts and not a second
    /// summary.
    pub fn text(&self) -> String {
        match self.mode {
            ViewMode::Table => self.table_text(),
            ViewMode::Stream => stream(&self.results),
            ViewMode::Unified => unified(&self.results),
        }
    }

    /// The row of the run a table row stands for — what a click on the row opens.
    ///
    /// The table sorts and the run does not, so the row's index is not the
    /// result's index; the host is the fact both of them hold.
    pub fn detail(&self, index: usize) -> Option<&TaskResult> {
        let row = self.rows.get(index)?;
        self.results
            .iter()
            .find(|result| result.alias() == row.host)
    }

    /// The hosts a retry would run on — the selected row, when it did not
    /// succeed (the module's rule 3).
    ///
    /// At most one target, because the panel selects one row. A retry of a row
    /// that succeeded, of no row, or of a row that is not there is **no work**,
    /// and the caller draws no button for it.
    pub fn retry_selected(&self) -> Vec<Target> {
        let Some(index) = self.selected else {
            return Vec::new();
        };
        let Some(result) = self.detail(index) else {
            return Vec::new();
        };
        if result.state.is_ok() {
            return Vec::new();
        }
        vec![result.target.clone()]
    }

    /// The hosts of every row that did not succeed, in the table's order.
    pub fn retry_failed(&self) -> Vec<Target> {
        (0..self.rows.len())
            .filter_map(|index| self.detail(index))
            .filter(|result| !result.state.is_ok())
            .map(|result| result.target.clone())
            .collect()
    }

    /// The table's five facts, one row per line.
    fn table_text(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            out.push_str(&row.host);
            out.push('\t');
            out.push_str(&row.state);
            out.push('\t');
            out.push_str(
                &row.exit
                    .map_or_else(|| "-".to_string(), |code| code.to_string()),
            );
            out.push('\t');
            out.push_str(&duration_text(row.duration));
            out.push('\t');
            out.push_str(&row.first_line);
            out.push('\n');
        }
        out
    }
}

/// A duration as the table's fourth fact, in whole milliseconds.
///
/// Milliseconds and not seconds: the run's own budget is measured in
/// milliseconds, and a column that rounded a fast host to `0.0s` would hide the
/// difference between "the command answered" and "the connection was refused".
fn duration_text(duration: Duration) -> String {
    format!("{}ms", duration.as_millis())
}

/// A count out of the settings that may not be negative.
fn at_least_zero(value: i64) -> usize {
    value.max(0) as usize
}
