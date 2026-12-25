//! The states a file browser can be in, as **data**: what a failed listing says
//! and how long a listing has been waited for (Files redesign, part 1 and 2).
//!
//! The sidebar's browser and the Files page's remote pane are one component in
//! two places, so they read **one** model here. Nothing in this module draws:
//! the painter reads a [`StateBlock`] and a [`LoadPhase`], and the tests read
//! the same values.
//!
//! ## Why a fault is classified and not only printed
//!
//! A denied folder, a server that went quiet and a server that does not speak
//! SFTP are three different facts with three different remedies. The window used
//! to say *"the remote listing of /srv could not be read"* for all of them and
//! dropped the [`SftpFault`] on the way; the block names the fact, says what to
//! do, and keeps the server's own words one click away as **Details**.

use std::time::{Duration, Instant};

use emuterra_core::sftp::SftpFault;

/// Milliseconds since the first call: the clock the load bar's segment travels
/// by. The bar is decoration, so it reads the wall clock and no test depends on
/// its position.
pub fn animation_ms() -> u128 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis()
}

/// A listing that has not answered for this long gets the load bar.
pub const BAR_AFTER: Duration = Duration::from_millis(300);
/// A listing with **no old rows** to show gets skeleton rows after this long.
pub const SKELETON_AFTER: Duration = Duration::from_secs(1);
/// A listing that has not answered for this long says who it is waiting for,
/// and offers **Cancel**.
pub const SLOW_AFTER: Duration = Duration::from_secs(10);

/// How far a listing that was asked for has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoadPhase {
    /// Nothing is being waited for.
    #[default]
    Idle,
    /// Asked for less than [`BAR_AFTER`] ago: the old rows are dimmed (the
    /// click was heard) and nothing else moves.
    Quiet,
    /// The 2 px load bar runs.
    Bar,
    /// Waited for [`SLOW_AFTER`] or more: *"Still waiting for host"* and Cancel.
    Slow,
}

impl LoadPhase {
    /// The phase after `elapsed` of waiting.
    pub fn after(elapsed: Duration) -> LoadPhase {
        if elapsed >= SLOW_AFTER {
            LoadPhase::Slow
        } else if elapsed >= BAR_AFTER {
            LoadPhase::Bar
        } else {
            LoadPhase::Quiet
        }
    }

    /// The phase of a listing asked for at `started`, read at `now`.
    pub fn of(started: Option<Instant>, now: Instant) -> LoadPhase {
        match started {
            Some(at) => LoadPhase::after(now.saturating_duration_since(at)),
            None => LoadPhase::Idle,
        }
    }

    /// Whether a listing asked for at `started` shows **skeleton rows** at
    /// `now`: only after [`SKELETON_AFTER`], and the caller asks only when there
    /// are no old rows to keep on the screen.
    pub fn skeleton_visible(started: Option<Instant>, now: Instant) -> bool {
        started.is_some_and(|at| now.saturating_duration_since(at) >= SKELETON_AFTER)
    }

    /// Whether the rows on the screen are the **old** ones and are drawn dimmed.
    pub fn dims_rows(self) -> bool {
        self != LoadPhase::Idle
    }

    /// Whether the 2 px load bar runs.
    pub fn shows_bar(self) -> bool {
        matches!(self, LoadPhase::Bar | LoadPhase::Slow)
    }

    /// Whether the pane says it is **still waiting** and offers Cancel.
    pub fn is_slow(self) -> bool {
        self == LoadPhase::Slow
    }
}

/// What kind of failure a listing had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultClass {
    /// The server refused the folder.
    Denied,
    /// The server never answered, or stopped answering.
    Unreachable,
    /// The server answered with text and not with SFTP.
    NotSftp,
    /// Anything else.
    Other,
}

/// The class of `fault`.
pub fn classify(fault: &SftpFault) -> FaultClass {
    match fault {
        SftpFault::Timeout(_) => FaultClass::Unreachable,
        SftpFault::NotSftp { .. } => FaultClass::NotSftp,
        SftpFault::Refused(detail) => {
            let text = detail.to_lowercase();
            let denied = [
                "denied",
                "permission",
                "not permitted",
                "forbidden",
                "access",
            ]
            .iter()
            .any(|word| text.contains(word));
            if denied {
                FaultClass::Denied
            } else {
                FaultClass::Other
            }
        }
        SftpFault::Other(_) => FaultClass::Other,
    }
}

/// A listing that failed, said the way a person can act on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateBlock {
    /// Which of the failures it is.
    pub class: FaultClass,
    /// What could not be done: *"Cannot open /srv/data"*.
    pub title: String,
    /// Why, in the window's language.
    pub reason: String,
    /// What to do next.
    pub remedy: String,
    /// The server's own words, whole: shown in **Details** and copied by
    /// **Copy details**. Never cut.
    pub details: String,
}

impl StateBlock {
    /// The block of `fault`, for the folder `path` on `host`.
    pub fn from_fault(fault: &SftpFault, path: &str, host: Option<&str>) -> StateBlock {
        let class = classify(fault);
        let host_word = host
            .map(str::trim)
            .filter(|host| !host.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| emuterra_session::tr!("state-block.this-server"));
        let (title, remedy) = match class {
            FaultClass::Denied => (
                emuterra_session::tr!("state-block.title-denied", "path" => path),
                emuterra_session::tr!("state-block.remedy-denied"),
            ),
            FaultClass::Unreachable => (
                emuterra_session::tr!("state-block.title-unreachable", "host" => &host_word),
                emuterra_session::tr!("state-block.remedy-unreachable"),
            ),
            FaultClass::NotSftp => (
                emuterra_session::tr!("state-block.title-not-sftp", "host" => &host_word),
                emuterra_session::tr!("state-block.remedy-not-sftp"),
            ),
            FaultClass::Other => (
                emuterra_session::tr!("state-block.title-other", "path" => path),
                emuterra_session::tr!("state-block.remedy-other"),
            ),
        };
        let mut details = fault.sentence();
        details.push('\n');
        details.push_str(&emuterra_session::tr!("state-block.details-path", "path" => path));
        details.push('\n');
        details.push_str(&emuterra_session::tr!("state-block.details-host", "host" => &host_word));
        StateBlock {
            class,
            title,
            reason: crate::sftp_pane::fault_sentence(fault),
            remedy,
            details,
        }
    }
}

/// The line the status row shows while a listing is slow.
pub fn still_waiting(host: Option<&str>) -> String {
    let host_word = host
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| emuterra_session::tr!("state-block.this-server"));
    emuterra_session::tr!("state-block.still-waiting", "host" => &host_word)
}

/// Which surface a state block stands on — and so which listing its buttons act
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSurface {
    /// The sidebar's Files tab.
    Sidebar,
    /// The Files page's remote pane.
    PageRemote,
}

/// A button of a state block or of the slow-listing row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateButton {
    /// List the folder again.
    Retry,
    /// Show or hide the server's own words.
    Details,
    /// Copy the server's own words.
    Copy,
    /// Stop waiting for the listing.
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_core::sftp::TimeoutKind;

    #[test]
    fn the_phases_follow_the_clock() {
        assert_eq!(LoadPhase::after(Duration::from_millis(0)), LoadPhase::Quiet);
        assert_eq!(
            LoadPhase::after(Duration::from_millis(299)),
            LoadPhase::Quiet
        );
        assert_eq!(LoadPhase::after(Duration::from_millis(300)), LoadPhase::Bar);
        assert_eq!(
            LoadPhase::after(Duration::from_millis(9_999)),
            LoadPhase::Bar
        );
        assert_eq!(LoadPhase::after(Duration::from_secs(10)), LoadPhase::Slow);
    }

    #[test]
    fn the_skeleton_waits_a_second_and_never_without_a_request() {
        let now = Instant::now();
        assert!(!LoadPhase::skeleton_visible(None, now));
        assert!(!LoadPhase::skeleton_visible(Some(now), now));
        assert!(!LoadPhase::skeleton_visible(
            Some(now),
            now + Duration::from_millis(999)
        ));
        assert!(LoadPhase::skeleton_visible(
            Some(now),
            now + Duration::from_secs(1)
        ));
    }

    #[test]
    fn nothing_asked_is_idle_and_dims_nothing() {
        let now = Instant::now();
        assert_eq!(LoadPhase::of(None, now), LoadPhase::Idle);
        assert!(!LoadPhase::Idle.dims_rows());
        assert!(LoadPhase::Quiet.dims_rows());
        assert!(!LoadPhase::Quiet.shows_bar());
        assert!(LoadPhase::Bar.shows_bar());
        assert!(LoadPhase::Slow.shows_bar() && LoadPhase::Slow.is_slow());
        assert!(!LoadPhase::Bar.is_slow());
    }

    #[test]
    fn a_listing_asked_in_the_future_is_quiet_not_a_panic() {
        let now = Instant::now();
        let later = now + Duration::from_secs(5);
        assert_eq!(LoadPhase::of(Some(later), now), LoadPhase::Quiet);
    }

    #[test]
    fn faults_map_to_their_class() {
        assert_eq!(
            classify(&SftpFault::Timeout(TimeoutKind::Connect)),
            FaultClass::Unreachable
        );
        assert_eq!(
            classify(&SftpFault::Timeout(TimeoutKind::Idle)),
            FaultClass::Unreachable
        );
        assert_eq!(
            classify(&SftpFault::NotSftp {
                sample: "hi".into()
            }),
            FaultClass::NotSftp
        );
        assert_eq!(
            classify(&SftpFault::Refused("Permission denied".into())),
            FaultClass::Denied
        );
        assert_eq!(
            classify(&SftpFault::Refused("No such file".into())),
            FaultClass::Other
        );
        assert_eq!(classify(&SftpFault::Other("x".into())), FaultClass::Other);
    }

    #[test]
    fn the_block_names_the_cause_the_remedy_and_keeps_the_raw_text_whole() {
        let raw = "Permission denied on /srv/data: the policy of demo-1 forbids listing \
                   this folder for the account that connected, and it says so at length";
        let block = StateBlock::from_fault(
            &SftpFault::Refused(raw.to_string()),
            "/srv/data",
            Some("demo-1"),
        );
        assert_eq!(block.class, FaultClass::Denied);
        assert!(block.title.contains("/srv/data"), "{}", block.title);
        assert!(!block.remedy.is_empty());
        assert!(block.details.contains(raw), "the server's words are whole");
        assert!(block.details.contains("demo-1"));
        for text in [&block.title, &block.reason, &block.remedy, &block.details] {
            assert!(
                !text.contains('…') || text.contains(raw),
                "no ellipsis: {text}"
            );
            assert!(!text.contains("refresh_key"), "no setting name: {text}");
        }
    }

    #[test]
    fn a_missing_host_is_called_the_server() {
        let block = StateBlock::from_fault(&SftpFault::Timeout(TimeoutKind::Connect), "/srv", None);
        assert_eq!(block.class, FaultClass::Unreachable);
        assert!(block
            .title
            .contains(&emuterra_session::tr!("state-block.this-server")));
        assert!(still_waiting(Some("demo-1")).contains("demo-1"));
        assert!(
            still_waiting(Some("  ")).contains(&emuterra_session::tr!("state-block.this-server"))
        );
    }
}
