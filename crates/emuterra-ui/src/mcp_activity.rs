//! The **MCP activity** of this window.
//!
//! ## What is kept here
//!
//! * the **in-flight calls**: a tab driven by MCP wears the agent badge while a
//!   call on it is running and for `ai.mcp.badge_linger_ms` after;
//! * the **last 200 calls**: the time, the tool, the session or host, the
//!   outcome and — for an `Execute` tool — the exact command text;
//! * the read-only **AI agent activity** panel (`View → AI agent activity`).
//!
//! ## What does not cross
//!
//! The event carries the exact text of an `Execute` tool only. This module
//! sanitises it to one line, caps it and applies the product's **redaction**
//! (`emuterra_ai::redact::redact`, the same rules the model's context uses), so
//! a pasted `password=…` or a bearer token never reaches the panel or the
//! window's own labels.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use emuterra_session::tr;

use crate::modal::{ListItem, Modal, ModalButton, ModalRow};

/// The most calls the activity list keeps.
pub const MAX_RECORDS: usize = 200;

/// The key of the panel's list.
pub const LIST_KEY: &str = "mcp-activity";

/// The key of the panel's close button.
pub const CLOSE_KEY: &str = "mcp-activity-close";

/// The most characters of an `Execute` tool's text the panel shows.
pub const MAX_TEXT_CHARS: usize = 200;

/// How a tool call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The call was allowed and succeeded.
    Allowed,
    /// The gate or the person refused it.
    Refused,
    /// The call failed (bad arguments or a fault).
    Error,
}

impl Outcome {
    /// The word on the wire and in tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Allowed => "allowed",
            Outcome::Refused => "refused",
            Outcome::Error => "error",
        }
    }

    /// The outcome of that word.
    pub fn parse(word: &str) -> Option<Outcome> {
        match word {
            "allowed" => Some(Outcome::Allowed),
            "refused" => Some(Outcome::Refused),
            "error" => Some(Outcome::Error),
            _ => None,
        }
    }

    /// The word the panel shows.
    pub fn label(self) -> String {
        match self {
            Outcome::Allowed => tr!("mcp-activity.outcome-allowed"),
            Outcome::Refused => tr!("mcp-activity.outcome-refused"),
            Outcome::Error => tr!("mcp-activity.outcome-error"),
        }
    }
}

/// One finished tool call, as the activity list holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// When the call finished, in seconds since the Unix epoch.
    pub time_secs: u64,
    /// The tool's name.
    pub tool: String,
    /// The session or host the call named.
    pub target: Option<String>,
    /// How it ended.
    pub outcome: Outcome,
    /// The exact text of an `Execute` tool, sanitised and redacted.
    pub text: Option<String>,
    /// The command rule's verdict and rule (`asked: destructive (rm)`).
    pub note: Option<String>,
}

impl Record {
    /// The row's label: the time and the tool.
    pub fn label(&self) -> String {
        format!("{}  {}", hms(self.time_secs), self.tool)
    }

    /// The row's detail: the target, the outcome and the text.
    pub fn detail(&self) -> String {
        let target = self
            .target
            .clone()
            .unwrap_or_else(|| tr!("mcp-activity.no-target"));
        let outcome = self.outcome.label();
        let head = tr!(
            "mcp-activity.detail",
            "target" => target.as_str(),
            "outcome" => outcome.as_str()
        );
        let head = match self.note.as_deref().filter(|note| !note.is_empty()) {
            Some(note) => tr!(
                "mcp-activity.with-note",
                "head" => head.as_str(),
                "note" => note
            ),
            None => head,
        };
        match self.text.as_deref().filter(|text| !text.is_empty()) {
            Some(text) => tr!(
                "mcp-activity.with-text",
                "head" => head.as_str(),
                "text" => text
            ),
            None => head,
        }
    }
}

/// One tab's or session's live badge mark.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    /// The session or host string the call names.
    target: Option<String>,
    /// The tool in flight or lingering.
    tool: String,
    /// Whether the call is still running.
    in_flight: bool,
    /// When the badge goes away after the call ended.
    linger_until: Option<Instant>,
}

/// The window's MCP activity: the marks and the last 200 calls.
#[derive(Debug, Default, Clone)]
pub struct ActivityLog {
    records: VecDeque<Record>,
    marks: Vec<Mark>,
}

impl ActivityLog {
    /// A log with no calls.
    pub fn new() -> ActivityLog {
        ActivityLog::default()
    }

    /// A call started on `session` or `host`.
    pub fn started(
        &mut self,
        _now: Instant,
        tool: &str,
        session: Option<&str>,
        host: Option<&str>,
        _linger: Duration,
    ) {
        let target = target_key(session, host);
        if let Some(mark) = self.marks.iter_mut().find(|mark| mark.target == target) {
            mark.tool = tool.to_string();
            mark.in_flight = true;
            mark.linger_until = None;
        } else {
            self.marks.push(Mark {
                target,
                tool: tool.to_string(),
                in_flight: true,
                linger_until: None,
            });
        }
    }

    /// A call finished; it is recorded and its badge lingers for `linger`.
    #[allow(clippy::too_many_arguments, reason = "the event's own fields")]
    pub fn finished(
        &mut self,
        now_secs: u64,
        now: Instant,
        tool: &str,
        session: Option<&str>,
        host: Option<&str>,
        outcome: Outcome,
        text: Option<&str>,
        linger: Duration,
    ) {
        self.finished_with_note(
            now_secs, now, tool, session, host, outcome, text, None, linger,
        );
    }

    /// [`ActivityLog::finished`] with the command rule's verdict and rule.
    #[allow(clippy::too_many_arguments, reason = "the event's own fields")]
    pub fn finished_with_note(
        &mut self,
        now_secs: u64,
        now: Instant,
        tool: &str,
        session: Option<&str>,
        host: Option<&str>,
        outcome: Outcome,
        text: Option<&str>,
        note: Option<&str>,
        linger: Duration,
    ) {
        let target = target_key(session, host);
        let linger_until = Some(now + linger);
        if let Some(mark) = self.marks.iter_mut().find(|mark| mark.target == target) {
            mark.tool = tool.to_string();
            mark.in_flight = false;
            mark.linger_until = linger_until;
        } else {
            self.marks.push(Mark {
                target: target.clone(),
                tool: tool.to_string(),
                in_flight: false,
                linger_until,
            });
        }
        self.records.push_back(Record {
            time_secs: now_secs,
            tool: tool.to_string(),
            target,
            outcome,
            text: text.map(sanitize_text).filter(|text| !text.is_empty()),
            note: note.map(sanitize_text).filter(|note| !note.is_empty()),
        });
        while self.records.len() > MAX_RECORDS {
            self.records.pop_front();
        }
    }

    /// Drops the marks whose linger is over; answers whether anything went.
    pub fn prune(&mut self, now: Instant) -> bool {
        let before = self.marks.len();
        self.marks
            .retain(|mark| mark.in_flight || mark.linger_until.is_some_and(|until| now < until));
        self.marks.len() != before
    }

    /// The tool a tab with these ids wears a badge for, if any.
    pub fn badge_tool(&self, now: Instant, ids: &[u64]) -> Option<&str> {
        for mark in &self.marks {
            let live = mark.in_flight || mark.linger_until.is_some_and(|until| now < until);
            if !live {
                continue;
            }
            let Some(target) = &mark.target else {
                continue;
            };
            if target.parse::<u64>().is_ok_and(|id| ids.contains(&id)) {
                return Some(mark.tool.as_str());
            }
        }
        None
    }

    /// The first call that is **in flight**, for the status strip.
    pub fn in_flight(&self) -> Option<(String, String)> {
        self.marks.iter().find_map(|mark| {
            (mark.in_flight)
                .then(|| {
                    mark.target
                        .as_ref()
                        .map(|target| (mark.tool.clone(), target.clone()))
                })
                .flatten()
        })
    }

    /// The calls, oldest first.
    pub fn records(&self) -> &VecDeque<Record> {
        &self.records
    }

    /// The read-only **AI agent activity** panel, newest first.
    pub fn modal(&self) -> Modal {
        let items: Vec<ListItem> = self
            .records
            .iter()
            .rev()
            .map(|record| ListItem::new(record.label(), record.detail()))
            .collect();
        let rows = vec![
            ModalRow::list_with_empty(LIST_KEY, items, tr!("mcp-activity.empty")),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CLOSE_KEY, tr!("mcp-activity.close")).primary()],
                selected: 0,
            },
        ];
        let mut modal =
            Modal::new(tr!("mcp-activity.title"), rows).with_help_kind("mcp-activity-modal");
        // How many calls the log holds is the footer's status.
        if !self.records.is_empty() {
            modal.footer_status = Some(tr!(
                "mcp-activity.footer-status",
                "count" => &self.records.len().to_string()
            ));
        }
        modal
    }
}

/// Changes that belong to no tab: the last mark remembers them until the next
/// event.
fn target_key(session: Option<&str>, host: Option<&str>) -> Option<String> {
    session
        .filter(|value| !value.trim().is_empty())
        .or_else(|| host.filter(|value| !value.trim().is_empty()))
        .map(str::to_string)
}

/// One line, redacted, capped.
pub fn sanitize_text(text: &str) -> String {
    let redacted = emuterra_ai::redact::redact(text);
    let mut out = String::new();
    let mut count = 0usize;
    let mut previous_space = false;
    for ch in redacted.chars() {
        let mapped = if ch.is_control() { ' ' } else { ch };
        if mapped == ' ' {
            if previous_space {
                continue;
            }
            previous_space = true;
        } else {
            previous_space = false;
        }
        if count >= MAX_TEXT_CHARS {
            out.push('…');
            break;
        }
        out.push(mapped);
        count += 1;
    }
    out.trim().to_string()
}

/// `seconds` since the Unix epoch as `HH:MM:SS` (UTC).
pub fn hms(seconds: u64) -> String {
    let day = seconds % 86_400;
    let hours = day / 3_600;
    let minutes = (day % 3_600) / 60;
    let secs = day % 60;
    format!("{hours:02}:{minutes:02}:{secs:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list shows the command rule's verdict and rule next to the call.
    #[test]
    fn a_row_shows_the_verdict_and_the_rule() {
        let mut log = ActivityLog::new();
        log.finished_with_note(
            1,
            Instant::now(),
            "run_command",
            None,
            Some("web-1"),
            Outcome::Refused,
            Some("DROP DATABASE prod"),
            Some("refused: deny (DROP DATABASE)"),
            Duration::from_millis(10),
        );
        let detail = log.records().back().expect("a record").detail();
        assert!(detail.contains("refused: deny (DROP DATABASE)"), "{detail}");
        assert!(detail.contains("web-1"), "{detail}");
        assert!(detail.contains("DROP DATABASE prod"), "{detail}");
    }

    #[test]
    fn the_log_keeps_only_the_last_two_hundred_calls() {
        let now = Instant::now();
        let mut log = ActivityLog::new();
        for n in 0..250u64 {
            log.finished(
                n,
                now,
                "read_output",
                Some("3"),
                None,
                Outcome::Allowed,
                None,
                Duration::from_millis(10),
            );
        }
        assert_eq!(log.records().len(), MAX_RECORDS);
        assert_eq!(log.records().front().expect("first").time_secs, 50);
        assert_eq!(log.records().back().expect("last").time_secs, 249);
    }

    #[test]
    fn the_badge_is_live_in_flight_and_for_the_linger_after() {
        let start = Instant::now();
        let linger = Duration::from_millis(500);
        let mut log = ActivityLog::new();
        log.started(start, "read_output", Some("3"), None, linger);
        assert_eq!(log.badge_tool(start, &[3]), Some("read_output"));
        assert_eq!(log.in_flight(), Some(("read_output".into(), "3".into())));
        let finished = start + Duration::from_millis(100);
        log.finished(
            1,
            finished,
            "read_output",
            Some("3"),
            None,
            Outcome::Allowed,
            None,
            linger,
        );
        assert_eq!(log.in_flight(), None);
        assert_eq!(log.badge_tool(finished, &[3]), Some("read_output"));
        let after = finished + linger;
        assert_eq!(log.badge_tool(after, &[3]), None);
        assert!(log.prune(after));
        assert!(log.marks.is_empty());
    }

    #[test]
    fn the_text_is_one_line_redacted_and_capped() {
        let text = format!("password=hunter2 token=abc\nline2\t{}", "x".repeat(400));
        let cleaned = sanitize_text(&text);
        assert!(!cleaned.contains("hunter2"), "{cleaned}");
        assert!(!cleaned.contains('\n'), "{cleaned}");
        assert!(!cleaned.contains('\t'), "{cleaned}");
        assert!(cleaned.contains("«redacted»"), "{cleaned}");
        assert!(cleaned.chars().count() <= MAX_TEXT_CHARS + 1, "{cleaned}");
    }

    #[test]
    fn the_panel_lists_the_calls_newest_first_and_says_when_empty() {
        let log = ActivityLog::new();
        let modal = log.modal();
        assert_eq!(modal.title, tr!("mcp-activity.title"));
        assert!(modal.rows[0].text().contains(&tr!("mcp-activity.empty")));

        let now = Instant::now();
        let mut log = ActivityLog::new();
        log.finished(
            60,
            now,
            "run_in_session",
            Some("3"),
            None,
            Outcome::Allowed,
            Some("echo hi"),
            Duration::from_millis(0),
        );
        log.finished(
            120,
            now,
            "read_output",
            Some("3"),
            None,
            Outcome::Refused,
            None,
            Duration::from_millis(0),
        );
        let modal = log.modal();
        let ModalRow::List { items, .. } = &modal.rows[0] else {
            panic!("the panel's first row is a list");
        };
        assert_eq!(items.len(), 2, "both calls are listed");
        assert!(items[0].label.contains("read_output"), "{}", items[0].label);
        assert!(
            items[1].label.contains("run_in_session"),
            "{}",
            items[1].label
        );
        assert!(items[1].detail.contains("echo hi"), "{}", items[1].detail);
    }
}
