//! The **badge tooltip's** delay — a picture of a fact, and the fact is what the
//! tooltip says.
//!
//! ## Why this is its own module
//!
//! Because the delay is a **rule** and a rule that lives inside an event handler
//! is a rule no test can reach. The pointer's motion arrives through
//! [`crate::app::TerminalApp::on_pointer_moved`], and the tooltip is drawn
//! through [`crate::app::TerminalApp::tooltip`] — two places, and a delay
//! written twice would be two answers to "how long does a person have to rest
//! on a badge".
//!
//! ## Why the clock is an argument
//!
//! Because the window's own clock is [`std::time::Instant`], and a test cannot
//! move it — so a test that waited for the delay would be a test that sleeps.
//! Here the time is **handed over**, exactly as
//! [`crate::menu_bar::tooltip_due`] does for the sidebar edge's tooltip, and
//! every rule below is a test with no sleep in it.
//!
//! ## The three rules
//!
//! 1. **The delay is the delay** — `ui.tooltip_delay_ms`, the **same setting**
//!    the sidebar edge's tooltip uses. A second timeout would be a second
//!    answer to "how long is a hover".
//! 2. **A different badge restarts it** — the pointer moving from one badge to
//!    the next is a new question, and the new badge's sentence has to wait for
//!    its own delay. A tooltip that changed halfway through the delay would be
//!    a sentence about a badge the pointer was never resting on.
//! 3. **Leaving clears it** — the clock is the pointer's, and a pointer that
//!    is not on a badge has no tooltip. This is also what keeps a **stale**
//!    tooltip away: there is nothing left to draw.

use std::time::{Duration, Instant};

/// Which badge the pointer is over: the row's index in the **visible** tree and
/// the badge's own index in that row.
///
/// ## Why the two indices and not the badge itself
///
/// Because a badge is a **picture of a fact** and two hosts can carry the same
/// fact, so the badge alone does not say *which* one the pointer is on. The
/// row's index says which row, and the badge's index says which badge in it.
pub type BadgeHit = (usize, usize);

/// The pointer's hover over a badge, and the clock its tooltip counts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadgeTooltip {
    /// The badge the pointer is over, or `None` when it is over none.
    hovered: Option<BadgeHit>,
    /// When the pointer **arrived** on it.
    since: Option<Instant>,
    /// Whether the tooltip for this hover has already been asked for.
    ///
    /// ## Why this is here
    ///
    /// Because the window asks for a frame when the tooltip becomes due, and a
    /// window that asked for a frame on **every** tick would repaint for ever
    /// while the pointer rested on a badge. The tooltip is drawn once and stays
    /// drawn; the pointer's leaving is a **hover change**, and that is what
    /// asks for the frame that takes it away.
    shown: bool,
}

impl Default for BadgeTooltip {
    fn default() -> Self {
        Self::new()
    }
}

impl BadgeTooltip {
    /// A pointer that is over no badge.
    pub fn new() -> Self {
        Self {
            hovered: None,
            since: None,
            shown: false,
        }
    }

    /// The pointer moved: onto `badge`, or off every badge.
    ///
    /// ## The rule
    ///
    /// The clock restarts **only when the badge changes**. A pointer that
    /// slides inside one badge does not restart the delay — the delay is
    /// about the badge, not about the last pixel the pointer was on — and a
    /// pointer that moves to a **different** badge does restart it, because the
    /// sentence about to appear is about that other badge.
    pub fn moved(&mut self, badge: Option<BadgeHit>, now: Instant) {
        if badge == self.hovered {
            return;
        }
        self.hovered = badge;
        self.since = badge.map(|_| now);
        self.shown = false;
    }

    /// The badge the pointer is over.
    pub fn hovered(&self) -> Option<BadgeHit> {
        self.hovered
    }

    /// Whether the pointer is over a badge at all.
    pub fn is_hovering(&self) -> bool {
        self.hovered.is_some()
    }

    /// Whether the tooltip is **due** — the pointer has rested for the delay.
    ///
    /// The delay is the **setting's** (`ui.tooltip_delay_ms`) and not a
    /// constant here: the same number the sidebar edge's tooltip waits for.
    pub fn due(&self, now: Instant, delay_ms: u64) -> bool {
        match self.since {
            Some(since) => now.duration_since(since) >= Duration::from_millis(delay_ms),
            None => false,
        }
    }

    /// How long until the tooltip is due — `None` when there is nothing to wait
    /// for.
    ///
    /// `None` once the tooltip has been asked for: the wait is over, and a
    /// deadline of zero would wake the window for ever.
    pub fn until_due(&self, now: Instant, delay_ms: u64) -> Option<Duration> {
        if self.shown {
            return None;
        }
        let since = self.since?;
        Some(Duration::from_millis(delay_ms).saturating_sub(now.duration_since(since)))
    }

    /// The tooltip has **become** due — `true` **once** per hover.
    ///
    /// The window asks for a frame exactly when this answers `true`, so a
    /// pointer resting on a badge costs one frame and not a frame per tick.
    pub fn take_due(&mut self, now: Instant, delay_ms: u64) -> bool {
        if self.shown {
            return false;
        }
        if self.due(now, delay_ms) {
            self.shown = true;
            true
        } else {
            false
        }
    }
}
