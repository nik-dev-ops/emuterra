//! The **three displays** of a parallel run — the table, the stream and the unified view.
//!
//! ## What a display is
//!
//! A display is **text and decisions**: a function of the rows of a run. The CLI's `--stream` and
//! `--unified` and the window's views are the **same bytes**, because both call the functions here
//! — a second renderer would be a second answer to "what does this run look like".
//!
//! | Display | What it is |
//! |---|---|
//! | the **table** | one row per host: the host, the state, the exit code, the time it took and the first line of what it said |
//! | the **stream** | one block per host, under `host$`, with the output as it came |
//! | the **unified** | every line prefixed with `host: `, so the whole run is one transcript |
//!
//! ## The rules that are decisions
//!
//! * **The table puts the failures first.** A table of forty-five hosts is
//!   read by somebody looking for what went wrong, and a failure in the
//!   middle of forty-five successful rows is a failure nobody sees. The rows
//!   that are **not** failures follow, and **both** groups are by host, so
//!   two runs of the same selection give the same table.
//! * **The two text views keep the order of the run.** The selection's order
//!   is the order the person named the hosts in, and a transcript that
//!   reordered itself would not be comparable with the transcript of the run
//!   before it. The **table** is the one that sorts, because a table is a
//!   summary and a transcript is a record.
//! * **A line that came from the standard error is marked.** The two streams are captured
//!   **apart**, and the error of a command is the reason the person ran it: a view that merged the
//!   two would make an error message indistinguishable from the output around it.
//! * **The stderr comes after the stdout of the same host.** The two streams
//!   are captured apart, so the order **between** them is not known — and a
//!   view that invented an order would be showing something that never
//!   happened.
//! * **A task that never ran has no exit code.** It was not the command that
//!   failed — the command never started — and a row that reports an exit
//!   code for a host nobody reached invents a fact.
//!
//! ## The **first line**
//!
//! The row quotes the **first line** of what the task has to say: the first
//! line of its standard output, or — when the standard output said nothing
//! — the first line of its standard error. A blank line is not a line of
//! output, so the first line that is not blank is the one that is quoted.
//!
//! ## Sans-IO
//!
//! Nothing here opens a socket, reads a clock, spawns a thread or touches a
//! file. A display is a function of the rows.

use std::time::Duration;

use crate::result::{TaskResult, TaskState};

/// The mark that says a line came from the **standard error**.
///
/// The same mark in both text views, so the two views agree on which line is
/// an error: `! ` before the line — `web-1: ! the disk is full` in the
/// unified view, and `! the disk is full` under the host's block in the
/// stream view.
pub const STDERR_MARKER: &str = "! ";

/// One row of the **table**.
///
/// Five facts, and nothing else: a row is a summary a
/// person reads, and the whole output is one click away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// The host the task ran on — the **alias**, the name the person knows the
    /// host by.
    pub host: String,
    /// How the task ended, as a word: `ok`, `failed`, `error`, `timeout` or
    /// `cancelled`.
    pub state: String,
    /// The exit code — `0` for a task that succeeded, the code for a task
    /// that failed, and **none** for a task that never ran.
    pub exit: Option<u32>,
    /// How long the task took.
    pub duration: Duration,
    /// The first line of what the task had to say.
    pub first_line: String,
}

/// The rows of the **table** — the failures first, then the rest, both by
/// host.
///
/// The order does not depend on the order the run happened to end in: the
/// rows are sorted, so two runs of the same selection give the same table.
pub fn table_rows(results: &[TaskResult]) -> Vec<TableRow> {
    let mut rows: Vec<(u8, TableRow)> = results
        .iter()
        .map(|result| (rank(result), table_row(result)))
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.host.cmp(&b.1.host)));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// The **stream** — one block per host, under `host$`.
///
/// The output as it came, host by host. The standard error of a host follows
/// its standard output, and every line of it is marked.
pub fn stream(results: &[TaskResult]) -> String {
    let mut out = String::new();
    for result in results {
        out.push_str(result.alias());
        out.push_str("$\n");
        push_lines(&mut out, &result.stdout, false);
        push_lines(&mut out, &result.stderr, true);
    }
    out
}

/// The **unified** view — every line prefixed with `host: `.
///
/// The whole run is one transcript, and the line of the standard error is
/// marked so that it cannot be read as the output around it.
pub fn unified(results: &[TaskResult]) -> String {
    let mut out = String::new();
    for result in results {
        let host = result.alias();
        for (text, is_stderr) in [(&result.stdout, false), (&result.stderr, true)] {
            for line in text.lines() {
                out.push_str(host);
                out.push_str(": ");
                if is_stderr {
                    out.push_str(STDERR_MARKER);
                }
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// One row of the table.
fn table_row(result: &TaskResult) -> TableRow {
    TableRow {
        host: result.alias().to_string(),
        state: result.state.label().to_string(),
        exit: exit_of(&result.state),
        duration: result.duration,
        first_line: first_line(result),
    }
}

/// Where the row sits in the table: a failure comes **first**.
fn rank(result: &TaskResult) -> u8 {
    if result.state.is_ok() {
        1
    } else {
        0
    }
}

/// The exit code of a task — and **none** for a task that never ran.
pub(crate) fn exit_of(state: &TaskState) -> Option<u32> {
    match state {
        TaskState::Ok => Some(0),
        TaskState::Failed(code) => Some(*code),
        TaskState::Error(_) | TaskState::Timeout | TaskState::Cancelled => None,
    }
}

/// The reason a task could not run — the sentence — and nothing for the rows
/// that have no reason.
pub(crate) fn reason_of(state: &TaskState) -> &str {
    match state {
        TaskState::Error(error) => &error.message,
        _ => "",
    }
}

/// The first line of what the task had to say.
fn first_line(result: &TaskResult) -> String {
    first_line_of(&result.stdout)
        .or_else(|| first_line_of(&result.stderr))
        .unwrap_or_default()
}

/// The first line of a text that is not blank.
fn first_line_of(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

/// The lines of one stream — the standard error's marked.
fn push_lines(out: &mut String, text: &str, is_stderr: bool) {
    for line in text.lines() {
        if is_stderr {
            out.push_str(STDERR_MARKER);
        }
        out.push_str(line);
        out.push('\n');
    }
}
