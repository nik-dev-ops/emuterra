//! The **export** of a parallel run — the CSV and the JSON.
//!
//! ## What an export is
//!
//! An export is the **record** of a run, away from the run: a file a person
//! opens in a spreadsheet, or a script reads. It therefore carries **more**
//! than the table does — the whole output of every host and the count of the
//! bytes the capture left out — and it says the same things the table says.
//!
//! | Format | What it is |
//! |---|---|
//! | the **CSV** | one row per host, in the order the run ended in |
//! | the **JSON** | the command, and one object per host |
//!
//! ## The rules that are decisions
//!
//! * **The CSV quotes what RFC 4180 asks for.** A cell with a comma, a quote
//!   or a line break in it is quoted, and a quote inside a cell is doubled.
//!   The **quoting itself** is the session crate's own
//!   (`exporters::csv::quote`) — the same rule the export of the hosts uses —
//!   because a second answer to "how is a CSV cell quoted" is a second answer
//!   to "is this file the same everywhere".
//! * **A cell that starts with a formula sign is defused.** `=`, `+`, `-` and
//!   `@` are read by a spreadsheet as the start of a formula, and the output
//!   of a command is **not** a formula — it is text that somebody's command
//!   printed. Such a cell is prefixed with a quote, so the spreadsheet reads
//!   it as text. This is the **CSV-injection rule** and it is the reason the
//!   output of a run belongs in the export at all: without it, a run over
//!   hosts nobody controls could write into the spreadsheet of the person who
//!   asked for the export.
//! * **The count of the omitted bytes is in the export.** The capture keeps
//!   the head and the tail of a long output and says in its marker how many
//!   bytes it dropped in between — an export that carried half an output
//!   **without** the count would be a record that lies about its own size.
//! * **The JSON is written by hand.** The crate's own rule is that it depends
//!   on `emuterra-session` **only** — the rule is checked on the real
//!   manifest — and a JSON writer would be a package this crate does not
//!   name. So the document is written here, and the escaping it needs is
//!   tested.
//!
//! ## The count, read out of the marker
//!
//! The row carries the **text** of the capture and not the count beside it
//! (`TaskResult` holds the two streams as strings), so the count is read back
//! out of the marker the capture itself wrote — `… N bytes omitted …`. The
//! marker's two halves are the ones [`crate::capture::omitted_marker`]
//! writes, and a test in this module ties them together: a marker that
//! changed shape would leave the export counting nothing.
//!
//! A command whose **own output** contains that exact text would be counted
//! as if the capture had left those bytes out. The text is rare and the
//! consequence is a number in a file, not a wrong decision.
//!
//! ## Sans-IO
//!
//! Nothing here opens a socket, reads a clock, spawns a thread or touches a
//! file. An export is a function of the rows.

use crate::result::TaskResult;
use crate::views::{exit_of, reason_of};

/// The columns of the **CSV**, in their order.
///
/// The header names them, so a spreadsheet shows the columns and not the
/// letters — and the names are the ones the JSON uses, so a reader of one
/// format finds the same facts in the other.
pub const CSV_COLUMNS: [&str; 8] = [
    "host",
    "state",
    "exit",
    "duration_ms",
    "omitted_bytes",
    "reason",
    "stdout",
    "stderr",
];

/// The **CSV** — one row per host, in the order the run ended in.
///
/// The rows end with a CRLF, which is the line ending RFC 4180 names.
pub fn to_csv(results: &[TaskResult]) -> String {
    let mut out = String::new();
    out.push_str(&CSV_COLUMNS.join(","));
    out.push_str("\r\n");
    for result in results {
        let cells: Vec<String> = cells_of(result)
            .iter()
            .map(|cell| cell_value(cell))
            .collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

/// The **JSON** — the command, and one object per host.
///
/// The document is written by hand (see the module's own note) and is
/// pretty-printed, with a final newline, like the export of the hosts.
pub fn to_json(results: &[TaskResult], command: &str) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"command\": {},\n", json_string(command)));
    out.push_str("  \"hosts\": [\n");
    for (index, result) in results.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"host\": {},\n",
            json_string(result.alias())
        ));
        out.push_str(&format!(
            "      \"state\": {},\n",
            json_string(result.state.label())
        ));
        out.push_str(&format!(
            "      \"exit\": {},\n",
            match exit_of(&result.state) {
                Some(code) => code.to_string(),
                None => "null".to_string(),
            }
        ));
        out.push_str(&format!(
            "      \"duration_ms\": {},\n",
            result.duration.as_millis()
        ));
        out.push_str(&format!(
            "      \"omitted_bytes\": {},\n",
            omitted_bytes(result)
        ));
        out.push_str(&format!(
            "      \"reason\": {},\n",
            json_string(reason_of(&result.state))
        ));
        out.push_str(&format!(
            "      \"stdout\": {},\n",
            json_string(&result.stdout)
        ));
        out.push_str(&format!(
            "      \"stderr\": {}\n",
            json_string(&result.stderr)
        ));
        out.push_str("    }");
        if index + 1 < results.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// The cells of one row, in the order of [`CSV_COLUMNS`].
fn cells_of(result: &TaskResult) -> Vec<String> {
    vec![
        result.alias().to_string(),
        result.state.label().to_string(),
        match exit_of(&result.state) {
            Some(code) => code.to_string(),
            None => String::new(),
        },
        result.duration.as_millis().to_string(),
        omitted_bytes(result).to_string(),
        reason_of(&result.state).to_string(),
        result.stdout.clone(),
        result.stderr.clone(),
    ]
}

/// One cell: defused against the formula rule, and then quoted.
///
/// The **defusing** comes first: the quote the rule adds is part of the
/// cell, and a cell that is quoted first and defused afterwards would carry
/// the formula sign in front of the quote.
fn cell_value(cell: &str) -> String {
    emuterra_session::exporters::csv::quote(&defuse(cell))
}

/// The CSV-injection rule: a cell that starts with `=`, `+`, `-` or `@` is
/// prefixed with a quote, so that a spreadsheet reads it as text.
fn defuse(cell: &str) -> String {
    match cell.chars().next() {
        Some('=') | Some('+') | Some('-') | Some('@') => format!("'{cell}"),
        _ => cell.to_string(),
    }
}

/// How many bytes the capture left out of the two streams of this result.
fn omitted_bytes(result: &TaskResult) -> u64 {
    omitted_in(&result.stdout) + omitted_in(&result.stderr)
}

/// The two halves of the marker the capture writes around the count.
const OMITTED_MARKER_PREFIX: &str = "… ";
const OMITTED_MARKER_SUFFIX: &str = " bytes omitted …";

/// How many bytes the capture left out of this text.
///
/// The count is read out of the marker the capture wrote. A text that holds
/// no marker holds no omitted bytes.
fn omitted_in(text: &str) -> u64 {
    let mut total = 0u64;
    let mut rest = text;
    while let Some(start) = rest.find(OMITTED_MARKER_PREFIX) {
        let after = &rest[start + OMITTED_MARKER_PREFIX.len()..];
        let Some(end) = after.find(OMITTED_MARKER_SUFFIX) else {
            break;
        };
        // The count is the number the capture wrote; anything else is not it.
        if let Ok(count) = after[..end].parse::<u64>() {
            total += count;
        }
        rest = &after[end + OMITTED_MARKER_SUFFIX.len()..];
    }
    total
}

/// A JSON string literal, escaping the characters JSON requires and **nothing**
/// else.
///
/// Escaping every non-ASCII as `\u` would be correct and would make an
/// output unreadable in a file a person opens; not escaping the control
/// characters would make the file unparseable, which is worse. So: the
/// quote, the backslash, and the characters below `0x20`.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::omitted_marker;

    /// The marker the export reads the count out of is the one the **capture**
    /// writes.
    ///
    /// The two halves are written out here, so a capture that changed the
    /// shape of its marker would leave the export counting nothing — and this
    /// test is what says so.
    #[test]
    fn the_marker_is_the_one_the_capture_writes() {
        assert_eq!(
            omitted_marker(7),
            format!("{OMITTED_MARKER_PREFIX}7{OMITTED_MARKER_SUFFIX}"),
            "the export reads the count out of the capture's own marker"
        );
    }

    /// A text that holds the marker is counted, and a text that holds none is
    /// not.
    #[test]
    fn the_count_is_read_out_of_the_marker() {
        let marker = omitted_marker(4096);
        assert_eq!(
            omitted_in(&format!("head\n{marker}\ntail\n")),
            4096,
            "the marker carries the count"
        );
        assert_eq!(
            omitted_in("nothing was left out"),
            0,
            "and no marker is no count"
        );
        assert_eq!(
            omitted_in("… not a number bytes omitted …"),
            0,
            "a marker that holds no number is not a count"
        );
    }
}
