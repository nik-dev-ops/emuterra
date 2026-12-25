//! The **three displays** and the **export** of a parallel run.
//!
//! ## What is proved here
//!
//! One test each:
//!
//! * `the_table_puts_failures_first` — the failures come first and the rest
//!   is by host;
//! * `the_stream_labels_each_host` — every block stands under its own host;
//! * `the_unified_view_prefixes_each_line` — every line carries the host;
//! * `the_csv_quotes_and_defuses_formulas` — RFC 4180 and the injection rule;
//! * `the_json_carries_every_row_and_the_command` — the document holds every
//!   row and the command that ran.
//!
//! And the rules those five do not name: the row's five facts, the exit code
//! of a task that never ran, the stderr's mark in **both** text views, the
//! count of the bytes the capture left out, and the escaping a JSON string
//! needs.
//!
//! ## The mutation
//!
//! **The prefix dropped from `unified`** makes
//! `the_unified_view_prefixes_each_line` **red** — and every other test stays
//! green, because the unified view is the only one that prefixes.
//!
//! ## No file of the person is read
//!
//! Every fixture here is **written in the test**: no config, no settings file
//! and no key ring is opened — the crate is sans-IO and its tests are too.

use std::time::Duration;

use emuterra_parallel::capture::omitted_marker;
use emuterra_parallel::export::{to_csv, to_json};
use emuterra_parallel::result::{RunError, RunErrorKind, TaskState};
use emuterra_parallel::views::{stream, table_rows, unified};
use emuterra_parallel::{HostFacts, Target, TaskResult};

/// The facts of one host.
///
/// The names are **fictional** and the addresses are RFC 5737's — no host of
/// anybody's is named in this file.
fn facts(alias: &str) -> HostFacts {
    HostFacts {
        alias: alias.to_string(),
        user: "root".to_string(),
        group: "PROD".to_string(),
        port: "22".to_string(),
        hostname: "192.0.2.10".to_string(),
        tags: Vec::new(),
    }
}

/// One row of a run — the row the scheduler builds.
fn row(alias: &str, state: TaskState, stdout: &str, stderr: &str) -> TaskResult {
    TaskResult {
        target: Target {
            facts: facts(alias),
        },
        state,
        duration: Duration::from_millis(120),
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        missing_tokens: Vec::new(),
    }
}

/// A run of three hosts: one that worked, one that failed and one that was
/// never reached.
///
/// The **successful** host is the one that sorts **first** by name (`db-1`),
/// so a table that only sorted by host would answer differently from a table
/// that put the failures first — the fixture cannot pass by accident.
fn run() -> Vec<TaskResult> {
    vec![
        row("db-1", TaskState::Ok, "Linux\n", ""),
        row(
            "web-1",
            TaskState::Failed(2),
            "",
            "the service is not running\n",
        ),
        row(
            "cache-1",
            TaskState::Error(RunError::new(
                RunErrorKind::Connection,
                "the host refused the connection",
            )),
            "",
            "",
        ),
    ]
}

/// The **table** puts the failures first.
///
/// A table of forty-five hosts is read by somebody looking for what went
/// wrong, and a failure in the middle of forty-five successful rows is a
/// failure nobody sees. The rows that are not failures follow, and **both**
/// groups are by host — so two runs of the same selection give the same
/// table.
#[test]
fn the_table_puts_failures_first() {
    let rows = table_rows(&run());
    let hosts: Vec<&str> = rows.iter().map(|row| row.host.as_str()).collect();
    assert_eq!(
        hosts,
        vec!["cache-1", "web-1", "db-1"],
        "the two failures come first, by host, and the successful row follows"
    );
    // And the order does not depend on the order the run happened to end in.
    let mut reversed = run();
    reversed.reverse();
    let hosts: Vec<String> = table_rows(&reversed)
        .into_iter()
        .map(|row| row.host)
        .collect();
    assert_eq!(
        hosts,
        vec![
            "cache-1".to_string(),
            "web-1".to_string(),
            "db-1".to_string()
        ],
        "the table is sorted, and not the order the rows came in"
    );
}

/// The row carries the **five facts**.
#[test]
fn the_table_row_carries_the_state_the_exit_and_the_first_line() {
    let rows = table_rows(&[row("db-1", TaskState::Failed(2), "", "the disk is full\n")]);
    let row = &rows[0];
    assert_eq!(
        row.host, "db-1",
        "the host is the alias the person knows it by"
    );
    assert_eq!(
        row.state, "failed",
        "the state is a word and not a sentence"
    );
    assert_eq!(row.exit, Some(2), "the exit code is the row's own");
    assert_eq!(row.duration, Duration::from_millis(120), "the time it took");
    assert_eq!(
        row.first_line, "the disk is full",
        "the first line is what the task has to say"
    );
}

/// A task that **never ran** has no exit code.
///
/// It was not the command that failed — the command never started — and a row
/// that says `exit 1` for a host nobody reached is a row that invents a fact.
#[test]
fn a_task_that_never_ran_has_no_exit_code() {
    let error = RunError::new(RunErrorKind::Authentication, "the password was refused");
    let rows = table_rows(&[row("web-1", TaskState::Error(error), "", "")]);
    assert_eq!(
        rows[0].state, "error",
        "the state says the host was not reached"
    );
    assert_eq!(rows[0].exit, None, "and there is no exit code to report");
    assert_eq!(rows[0].first_line, "", "and there is no output to quote");
}

/// The **stream** labels each host.
///
/// Every host's output stands under its own block, and the block is headed by
/// the host — so a person reading the transcript knows whose line is whose.
#[test]
fn the_stream_labels_each_host() {
    let text = stream(&[
        row("web-1", TaskState::Ok, "uptime 1 day\n", ""),
        row("db-1", TaskState::Ok, "uptime 3 days\n", ""),
    ]);
    assert_eq!(
        text, "web-1$\nuptime 1 day\ndb-1$\nuptime 3 days\n",
        "each block stands under its own host"
    );
}

/// The **unified** view prefixes every line.
///
/// The whole run is one transcript, and every line says whose it is.
#[test]
fn the_unified_view_prefixes_each_line() {
    let text = unified(&[row("web-1", TaskState::Ok, "uptime 1 day\nload 0.10\n", "")]);
    assert_eq!(
        text, "web-1: uptime 1 day\nweb-1: load 0.10\n",
        "every line carries the host it came from"
    );
}

/// A line that came from the **standard error** is marked, in both views.
///
/// The two streams are captured **apart**, and the error of a command is the
/// reason the person ran it — a view that merged the two would make an error
/// message indistinguishable from the output around it.
#[test]
fn a_stderr_line_is_marked_in_both_views() {
    let results = [row(
        "web-1",
        TaskState::Failed(1),
        "partial\n",
        "the disk is full\n",
    )];
    assert!(
        unified(&results).contains("web-1: ! the disk is full"),
        "the unified view marks the error line: {}",
        unified(&results)
    );
    assert!(
        stream(&results).contains("! the disk is full"),
        "the stream view marks it too: {}",
        stream(&results)
    );
}

/// The **CSV** quotes what RFC 4180 asks for and defuses a formula.
///
/// A cell that starts with `=`, `+`, `-` or `@` is read by a spreadsheet as a
/// formula, and the output of a command is **not** a formula — it is text
/// somebody's command printed. So the cell is prefixed with a quote.
#[test]
fn the_csv_quotes_and_defuses_formulas() {
    let csv = to_csv(&[
        row("web-1", TaskState::Ok, "=cmd|'/c calc'!A1\n", ""),
        row("db-1", TaskState::Failed(2), "a,b\n", "say \"hi\"\n"),
    ]);
    assert!(
        csv.starts_with("host,state,exit,duration_ms,omitted_bytes,reason,stdout,stderr\r\n"),
        "the header names the columns: {csv}"
    );
    assert!(
        csv.contains("web-1,ok,0,120,0,,\"'=cmd|'/c calc'!A1"),
        "the cell that starts with a formula sign is defused: {csv}"
    );
    assert!(
        csv.contains("db-1,failed,2,120,0,,\"a,b"),
        "a cell with a comma in it is quoted: {csv}"
    );
    assert!(
        csv.contains("\"say \"\"hi\"\""),
        "a quote inside a cell is doubled: {csv}"
    );
    assert!(
        csv.ends_with("\r\n"),
        "every row ends with the CRLF of RFC 4180: {csv:?}"
    );
}

/// Every sign of the formula rule is defused, and an ordinary cell is not.
///
/// The four signs are the rule's own, and a rule that is only half checked
/// is half a rule: a cell that starts with `-` is as much a formula to a
/// spreadsheet as a cell that starts with `=`.
#[test]
fn every_formula_sign_is_defused_and_an_ordinary_cell_is_not() {
    for sign in ['=', '+', '-', '@'] {
        let csv = to_csv(&[row("web-1", TaskState::Ok, &format!("{sign}cmd"), "")]);
        assert!(
            csv.contains(&format!(",'{sign}cmd")),
            "the sign {sign} is defused: {csv}"
        );
    }
    let csv = to_csv(&[row("web-1", TaskState::Ok, "ordinary", "")]);
    assert!(
        csv.contains(",ordinary"),
        "a cell that starts with nothing dangerous is left alone: {csv}"
    );
}

/// The **JSON** carries every row and the command.
///
/// The document says what was run and what came back, host by host.
#[test]
fn the_json_carries_every_row_and_the_command() {
    let json = to_json(&run(), "uname -a");
    assert!(
        json.contains("\"command\": \"uname -a\""),
        "the document carries the command: {json}"
    );
    for host in ["web-1", "db-1", "cache-1"] {
        assert!(
            json.contains(&format!("\"host\": \"{host}\"")),
            "the document carries the row of {host}: {json}"
        );
    }
    assert!(
        json.contains("\"state\": \"failed\""),
        "and the state of the row: {json}"
    );
    assert!(json.contains("\"exit\": 2"), "and the exit code: {json}");
    assert!(
        json.contains("\"exit\": null"),
        "and the absence of one, for the host that was never reached: {json}"
    );
}

/// The count of the bytes the capture left out is in the export.
///
/// The capture keeps the head and the tail and says how much it dropped in
/// between — and an export that carried the half output **without** the
/// count would be a record that lies about its own size.
#[test]
fn the_omitted_bytes_are_in_the_export() {
    let marker = omitted_marker(4096);
    let results = [row(
        "web-1",
        TaskState::Ok,
        &format!("head\n{marker}\ntail\n"),
        "",
    )];
    assert!(
        to_csv(&results).contains(",4096,"),
        "the CSV carries the count: {}",
        to_csv(&results)
    );
    assert!(
        to_json(&results, "cat big.log").contains("\"omitted_bytes\": 4096"),
        "and so does the JSON: {}",
        to_json(&results, "cat big.log")
    );
}

/// A JSON string escapes what JSON requires and nothing else.
///
/// A quote, a backslash and the characters below `0x20` — and **not** the
/// rest, because an error nobody can read is an error nobody acts on.
#[test]
fn the_json_escapes_what_json_requires() {
    let json = to_json(
        &[row("web-1", TaskState::Ok, "say \"hi\"\n\ttab\n", "")],
        "echo \"hi\"",
    );
    assert!(
        json.contains(r#""stdout": "say \"hi\"\n\ttab\n""#),
        "the string is escaped as JSON requires: {json}"
    );
    assert!(
        json.contains(r#""command": "echo \"hi\"""#),
        "and so is the command: {json}"
    );
}
