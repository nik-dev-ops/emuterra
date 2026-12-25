//! The parallel panel's **model**, as tests.
//!
//! ## What is proved here
//!
//! One test each:
//!
//! 1. `the_preview_lists_every_host_and_its_command`
//! 2. `a_run_above_the_threshold_needs_confirmation`
//! 3. `zero_means_always_confirm`
//! 4. `the_three_modes_render_the_crates_text`
//! 5. `the_selected_rows_can_be_retried`
//!
//! And the rules those five do not name: the form's numbers are the schema's
//! (`the_form_reads_its_numbers_from_the_schema`), the filter text is the
//! sidebar's own query (`a_filter_text_names_the_hosts_the_sidebar_would`), and
//! a click on a table row opens that host's output (`a_row_opens_its_own_output`).
//!
//! ## The mutation
//!
//! **`>=` instead of `>` at the threshold** (`needs_confirmation`) makes
//! `a_run_above_the_threshold_needs_confirmation` **red** — and every other test
//! stays green, because a run of *exactly* the threshold's hosts is the only case
//! the two comparisons disagree on that the other tests do not already fix.
//!
//! ## No host of anybody's is named here
//!
//! The aliases are `web-1`, `db-1`, `cache-1` and `app-1`; the addresses are
//! RFC 5737's. Nothing connects anywhere: the model opens no socket at all.

use std::time::Duration;

use emuterra_parallel::result::{RunError, RunErrorKind, TaskState};
use emuterra_parallel::{HostFacts, Selector, Target, TaskResult};
use emuterra_session::Settings;
use emuterra_ui::parallel_panel::{
    needs_confirmation, ParallelForm, Preview, ResultsView, ViewMode,
};

/// The facts of one host — a fictional alias at an RFC 5737 address.
fn facts(alias: &str, hostname: &str, user: &str, port: &str) -> HostFacts {
    HostFacts {
        alias: alias.to_string(),
        user: user.to_string(),
        group: "PROD/EU".to_string(),
        port: port.to_string(),
        hostname: hostname.to_string(),
        tags: Vec::new(),
    }
}

/// The four hosts every test of the preview may choose from.
fn hosts() -> Vec<HostFacts> {
    vec![
        facts("web-1", "192.0.2.10", "deploy", "22"),
        facts("db-1", "192.0.2.11", "root", "2222"),
        facts("cache-1", "192.0.2.12", "deploy", "22"),
        facts("app-1", "192.0.2.13", "deploy", "22"),
    ]
}

/// The host list the selection runs over, with the ceiling the settings carry.
fn host_list() -> emuterra_parallel::Hosts {
    emuterra_parallel::Hosts::new(
        hosts()
            .into_iter()
            .map(emuterra_parallel::Candidate::closed)
            .collect(),
        500,
    )
}

/// A form over the named aliases and a command.
fn form(aliases: &[&str], command: &str) -> ParallelForm {
    let mut form = ParallelForm::from_settings(&Settings::default());
    form.set_selector(Selector::Aliases(
        aliases.iter().map(|a| a.to_string()).collect(),
    ));
    form.set_command(command);
    form
}

/// A settings file written into a fresh temporary directory, and the settings
/// loaded from it.
///
/// Every test that varies a setting writes its **own** file: nothing of the
/// developer's machine is read, and the crate's tests stay as sans-IO as the
/// crate.
fn settings_from(text: &str) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, text).expect("the file is written");
    Settings::load(&path).expect("the file loads")
}

/// The form over the aliases, with the threshold from a settings file.
fn form_with_threshold(aliases: &[&str], confirm_above: usize) -> ParallelForm {
    let text = format!("[parallel]\nconfirm_above = {confirm_above}\n");
    let settings = settings_from(&text);
    let mut form = ParallelForm::from_settings(&settings);
    form.set_selector(Selector::Aliases(
        aliases.iter().map(|a| a.to_string()).collect(),
    ));
    form.set_command("echo %h");
    form
}

/// One row of a run.
fn row(alias: &str, hostname: &str, state: TaskState, stdout: &str, stderr: &str) -> TaskResult {
    TaskResult {
        target: Target {
            facts: facts(alias, hostname, "deploy", "22"),
        },
        state,
        duration: Duration::from_millis(1500),
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        missing_tokens: Vec::new(),
    }
}

/// The preview of a form over the four hosts.
fn preview_of(form: &ParallelForm) -> Preview {
    form.preview(&host_list())
        .expect("the four hosts are selected")
}

#[test]
fn the_preview_lists_every_host_and_its_command() {
    let preview = preview_of(&form(&["web-1", "db-1"], "uptime on %h as %u:%p"));

    assert_eq!(preview.len(), 2, "one row per host");
    assert!(!preview.is_empty());
    assert_eq!(
        preview.rows(),
        vec![
            ("web-1", "uptime on 192.0.2.10 as deploy:22"),
            ("db-1", "uptime on 192.0.2.11 as root:2222"),
        ],
        "the preview shows the substituted command, host by host, in the order the person named them"
    );
    assert_eq!(
        preview.command_for("db-1"),
        Some("uptime on 192.0.2.11 as root:2222"),
        "the command of one host is the same command"
    );
    assert_eq!(
        preview.command_for("cache-1"),
        None,
        "a host the selection did not choose has no command"
    );
    // Two hosts is below the schema's threshold, so it is one *Run*.
    assert!(!preview.needs_confirmation);
}

#[test]
fn a_run_above_the_threshold_needs_confirmation() {
    // Three is exactly the threshold: a run the person planned. Above it is the
    // filter that matched the fleet.
    let at_the_threshold = form_with_threshold(&["web-1", "db-1", "cache-1"], 3);
    assert!(
        !preview_of(&at_the_threshold).needs_confirmation,
        "a run of exactly the threshold's hosts is not asked twice"
    );

    let above = form_with_threshold(&["web-1", "db-1", "cache-1", "app-1"], 3);
    assert!(
        preview_of(&above).needs_confirmation,
        "one host more than the threshold is asked twice"
    );

    // The rule itself, both sides of the comparison and nothing between them.
    assert!(!needs_confirmation(3, 3));
    assert!(needs_confirmation(4, 3));
}

#[test]
fn zero_means_always_confirm() {
    for count in 1..=4 {
        let aliases: Vec<&str> = ["web-1", "db-1", "cache-1", "app-1"]
            .into_iter()
            .take(count)
            .collect();
        let preview = preview_of(&form_with_threshold(&aliases, 0));
        assert_eq!(preview.len(), count);
        assert!(
            preview.needs_confirmation,
            "a threshold of zero asks even for {count} host(s)"
        );
    }
    assert!(needs_confirmation(1, 0), "the rule itself says so too");
    // And the schema's default is not zero: a single host is not a question.
    let settings = Settings::default();
    let form = ParallelForm::from_settings(&settings);
    assert_eq!(form.confirm_above(), 10, "the default is the schema's");
}

#[test]
fn the_three_modes_render_the_crates_text() {
    let results = vec![
        row(
            "web-1",
            "192.0.2.10",
            TaskState::Ok,
            "load 1.0\nload 1.1",
            "",
        ),
        row(
            "db-1",
            "192.0.2.11",
            TaskState::Failed(1),
            "",
            "no space left on device",
        ),
        row(
            "cache-1",
            "192.0.2.12",
            TaskState::Error(RunError::new(
                RunErrorKind::HostKey,
                "the host key is not trusted",
            )),
            "",
            "",
        ),
    ];
    let mut view = ResultsView::new(results.clone());

    // The table, the failures first and both groups by host.
    assert_eq!(view.mode(), ViewMode::Table, "a run opens in the table");
    let table = view.text();
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 3, "one line per host");
    assert!(
        lines[0].starts_with("cache-1\terror\t-\t"),
        "the first line is the first failure: {:?}",
        lines[0]
    );
    assert!(
        lines[1].starts_with("db-1\tfailed\t1\t"),
        "the second is the other failure, by host: {:?}",
        lines[1]
    );
    assert!(
        lines[2].starts_with("web-1\tok\t0\t1500ms\tload 1.0"),
        "then the host that succeeded, with its first line: {:?}",
        lines[2]
    );
    assert_eq!(
        view.rows(),
        emuterra_parallel::table_rows(&results).as_slice(),
        "the rows are the crate's own table rows"
    );

    // The two text views are the crate's bytes, not a second renderer.
    view.set_mode(ViewMode::Stream);
    assert_eq!(view.text(), emuterra_parallel::stream(&results));
    view.next_mode();
    assert_eq!(view.mode(), ViewMode::Unified);
    assert_eq!(view.text(), emuterra_parallel::unified(&results));
    view.next_mode();
    assert_eq!(view.mode(), ViewMode::Table, "the switcher cycles");
    // The label is what the switcher says.
    assert_eq!(ViewMode::Table.label(), "table");
    assert_eq!(ViewMode::Stream.label(), "stream");
    assert_eq!(ViewMode::Unified.label(), "unified");
}

#[test]
fn the_selected_rows_can_be_retried() {
    let results = vec![
        row("web-1", "192.0.2.10", TaskState::Ok, "done", ""),
        row("db-1", "192.0.2.11", TaskState::Failed(2), "", "refused"),
        row(
            "cache-1",
            "192.0.2.12",
            TaskState::Error(RunError::new(
                RunErrorKind::Connection,
                "the host did not answer",
            )),
            "",
            "",
        ),
    ];
    let mut view = ResultsView::new(results);

    // Nothing selected, nothing to retry.
    assert_eq!(view.selected(), None);
    assert!(view.retry_selected().is_empty());

    // The table is failures first: `cache-1`, `db-1`, then `web-1`.
    view.select(1);
    assert_eq!(view.selected(), Some(1));
    let retry = view.retry_selected();
    assert_eq!(retry.len(), 1, "one row, one retry");
    assert_eq!(retry[0].alias(), "db-1", "the row that was selected");
    assert_eq!(
        retry[0].facts.hostname, "192.0.2.11",
        "with the facts it ran with"
    );

    // A row that succeeded is not retried: that is a new run, not a retry.
    view.select(2);
    assert!(
        view.retry_selected().is_empty(),
        "a command that exited 0 already did what it was asked"
    );

    // A row that is not there selects nothing.
    view.select(99);
    assert_eq!(view.selected(), None);
    assert!(view.retry_selected().is_empty());

    // The other failure is retried just as well.
    view.select(0);
    assert_eq!(view.retry_selected()[0].alias(), "cache-1");
}

#[test]
fn the_form_reads_its_numbers_from_the_schema() {
    let spec = emuterra_session::defaults::spec_for("parallel.confirm_above")
        .expect("the key is in the schema");
    assert_eq!(spec.default, "10");
    assert_eq!(spec.min, Some(0.0), "zero is a value, and it means always");
    assert_eq!(spec.max, Some(100000.0));

    // A settings object with no file gives the schema's own values.
    let settings = Settings::default();
    let form = ParallelForm::from_settings(&settings);
    assert_eq!(form.concurrency(), 4, "the default is the schema's");
    assert_eq!(form.timeout(), Duration::from_secs(30));
    assert!(!form.kill_on_failure());
    assert_eq!(form.confirm_above(), 10);
    assert!(
        form.command().is_empty(),
        "the person's command starts empty"
    );
    assert_eq!(
        form.selector(),
        &Selector::Aliases(Vec::new()),
        "and so does the selection"
    );

    // A file that says otherwise is honoured.
    let loaded = settings_from(
        "[parallel]\ndefault_parallel = 3\ndefault_timeout_ms = 1500\nkill_on_failure = true\nconfirm_above = 2\n",
    );
    let form = ParallelForm::from_settings(&loaded);
    assert_eq!(form.concurrency(), 3, "the file is read");
    assert_eq!(form.timeout(), Duration::from_millis(1500));
    assert!(form.kill_on_failure());
    assert_eq!(form.confirm_above(), 2);

    // The form's own setters are the form's, and a concurrency of zero is one.
    let mut form = ParallelForm::from_settings(&settings);
    form.set_concurrency(0);
    assert_eq!(form.concurrency(), 1, "a run that starts nothing is no run");
    form.set_timeout(Duration::ZERO);
    assert_eq!(form.timeout(), Duration::ZERO, "zero is no timeout");
    form.set_kill_on_failure(true);
    assert!(form.kill_on_failure());
}

#[test]
fn a_filter_text_names_the_hosts_the_sidebar_would() {
    // The query language is the sidebar's; the panel only hands the text over.
    let mut form = ParallelForm::from_settings(&Settings::default());
    form.set_filter_text("user:deploy");
    form.set_command("echo %n");
    let preview = preview_of(&form);

    assert_eq!(
        preview
            .rows()
            .iter()
            .map(|(host, _)| *host)
            .collect::<Vec<_>>(),
        vec!["web-1", "cache-1", "app-1"],
        "the deploy hosts, in the host list's order"
    );
    assert_eq!(preview.command_for("web-1"), Some("echo web-1"));
    assert!(matches!(form.selector(), Selector::Filter(_)));
}

#[test]
fn a_row_opens_its_own_output() {
    let results = vec![
        row("web-1", "192.0.2.10", TaskState::Ok, "load 1.0", ""),
        row("db-1", "192.0.2.11", TaskState::Failed(1), "", "refused"),
    ];
    let view = ResultsView::new(results);

    // The table sorts, so the first row is `db-1` — and the detail of that row
    // is `db-1`'s own output, not the first result's.
    let detail = view.detail(0).expect("the first row has a result");
    assert_eq!(detail.alias(), "db-1");
    assert_eq!(detail.stderr, "refused");

    let detail = view.detail(1).expect("the second row has a result");
    assert_eq!(detail.alias(), "web-1");
    assert_eq!(detail.stdout, "load 1.0");
    assert!(
        view.detail(2).is_none(),
        "a row that is not there has no output"
    );
    assert_eq!(view.results().len(), 2, "the run's own order is kept");
}
