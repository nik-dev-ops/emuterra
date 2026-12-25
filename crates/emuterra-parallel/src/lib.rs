//! `emuterra-parallel` — the **model** of the parallel exec.
//!
//! ## What "sans-IO" means here, precisely
//!
//! The crate is a **model**: the selection of the hosts, the token
//! substitution, the scheduler, the output capture and the displays are text
//! and decisions. It never opens a socket, never spawns a thread, never sleeps
//! and never reads the clock — the time is an argument wherever a time is
//! needed, so a test can hand it a fake clock and get the same answer every
//! run.
//!
//! The runner over a real host is **not** here: it lives in `emuterra-core`,
//! where the SSH stack is, and it comes over a `HostRunner` trait. A crate that
//! depended on `russh` could not be tested without a host, and the rules worth
//! testing here are exactly the ones that do not need one.
//!
//! ## What is in this crate today
//!
//! * [`targets`] — the **selection** ([`Selector`], [`select`]) and the
//!   ceiling it is held to (`parallel.max_hosts`).
//! * [`tokens`] — the **token substitution** ([`substitute`]) of `%h`, `%u`,
//!   `%p`, `%n`, `%d` and `%%`.
//! * [`scheduler`] — the **scheduler** ([`Scheduler`]), the **seams** the
//!   driver uses ([`HostRunner`], [`OutputSink`], [`CancelSignal`]) and the
//!   **options** the settings give it ([`SchedulerOptions`]).
//! * [`capture`] — the **output capture** ([`Capture`]): stdout and stderr
//!   apart, the head and the tail of a long output.
//! * [`result`] — the **row** of one host's task ([`TaskResult`],
//!   [`TaskState`], [`RunError`]).
//! * [`views`] — the **three displays** ([`table_rows`], [`stream`],
//!   [`unified`]): the table's rows, the stream and the unified view.
//! * [`export`] — the **export** ([`to_csv`], [`to_json`]): the record of a
//!   run, away from the run.
//! * [`ParallelSettings`] — the `parallel.*` keys this crate reads, and their
//!   **first** product readers.
//!
//! ## The rules, and where each one comes from
//!
//! * **The filter is the sidebar's query.** `emuterra_session::filter` is the
//!   one ranking rule; a copy of it here would be a second answer to "which
//!   host does this query mean", and `emt hosts --filter` would answer
//!   differently from the run it starts.
//! * **The glob is the config's own.** `emuterra_session::glob_matches` is
//!   `emuterra-sshconf`'s, so a template means what the same pattern means in
//!   `~/.ssh/config`.
//! * **The facts are the sidebar's facts.** [`HostFacts`] is reused, not
//!   copied, for the same reason as the filter.
//! * **No number is written here.** Every count comes from `settings.toml`
//!   through the schema, and this crate holds no copy of a default that could
//!   drift away from it.
//! * **The scheduler is a model and the driver is the runner.** The crate never
//!   opens a socket and never reads a clock: the time is an argument wherever a
//!   time is needed, so a test hands it a synthetic clock and gets the same
//!   answer every run.
//! * **The displays and the export are text, and the JSON is written by
//!   hand.** The crate's own rule names no package beyond the session crate,
//!   and a JSON writer would be one — so the document is written in
//!   [`export`], its escaping is tested, and the CSV cell is quoted by the
//!   session crate's own rule.

pub mod capture;
pub mod export;
pub mod result;
pub mod scheduler;
pub mod targets;
pub mod tokens;
pub mod views;

pub use capture::{Capture, Stream};
pub use emuterra_session::filter::{FilterMode, HostFacts, Query};
pub use export::{to_csv, to_json};
pub use result::{RunError, RunErrorKind, TaskResult, TaskState};
pub use scheduler::{
    CancelReason, CancelSignal, HostRunner, OutputSink, Scheduler, SchedulerAction,
    SchedulerOptions, TaskRequest, TaskStart,
};
pub use targets::{
    facts_held, reset_facts_held, select, select_with_mode, Candidate, Hosts, SelectError,
    Selector, Target,
};
pub use tokens::{substitute, MissingToken};
pub use views::{stream, table_rows, unified, TableRow};

use emuterra_session::Settings;

/// The `parallel.*` keys this crate reads.
///
/// ## The keys and their **first** readers
///
/// * `parallel.default_parallel` — how many hosts run at once;
/// * `parallel.max_hosts` — the ceiling on a selection.
///
/// ## No copy of a default
///
/// A key that is absent from the file falls back to the **schema's own**
/// default, read through [`Settings::int_or_default`]. A literal written beside
/// the read would be a second copy of a number whose only home is
/// `crates/emuterra-session/src/defaults/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParallelSettings {
    /// `parallel.default_parallel` — how many hosts run at once.
    pub default_parallel: usize,
    /// `parallel.max_hosts` — the most hosts one selection may hold.
    pub max_hosts: usize,
}

impl ParallelSettings {
    /// Reads the keys out of the settings.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            default_parallel: unsigned(settings.int_or_default("parallel.default_parallel")),
            max_hosts: unsigned(settings.int_or_default("parallel.max_hosts")),
        }
    }
}

/// A count the schema may have refused as negative.
///
/// A negative count is not a count, and a ceiling of `-1` would refuse every
/// selection — so it is read as the smallest number that means something.
fn unsigned(value: i64) -> usize {
    if value < 1 {
        1
    } else {
        value as usize
    }
}
