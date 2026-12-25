use super::*;

/// What a click on the chrome is reported as: the hit, and the **name** of the
/// session under the cursor when the hit was a tree row.
pub type ClickHandler = Box<dyn FnMut(chrome::Hit, Option<String>, Clicks) + Send>;

/// Whether a click is one of a fast pair.
///
/// The application has **one** word for "fast, twice". A third click inside the
/// window is therefore still a double — which is also what a handler that only
/// knows two cases can survive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clicks {
    Single,
    Double,
}

/// Whether the click at `now_hit`/`now_at` completes a double click.
///
/// The window is the schema's `ui.double_click_ms`, or what the caller passed through
/// [`TerminalApp::with_double_click_ms`]. [`TerminalApp::with_double_click_ms`] says
/// which of the two wins.
///
/// A **pure function** of `(previous, now, window)`, so it is testable without a
/// window and its five cases can be asserted one at a time. It takes the previous
/// click rather than reading a field, because the alternative is a method that
/// cannot be called twice with the same state — and a double-click rule that can
/// only be tested by driving a window is a rule nobody tests.
///
/// **Two conditions.** Comparing the
/// previous hit with *itself* is trivially true, so every click after the
/// first would be a double and dragging between two rows would open a session.
/// That is why the current hit is a **parameter**: the rule needs both to compare,
/// and a function that cannot see both cannot state the rule.
///
/// The window boundary is **inclusive**: at exactly `window` it is still a double.
/// One millisecond either way is the whole difference between "works" and "feels
/// broken", and an exclusive boundary makes the fastest possible double click fail.
pub fn clicks_for(
    last: Option<(chrome::Hit, std::time::Instant)>,
    now_hit: chrome::Hit,
    now_at: std::time::Instant,
    window: std::time::Duration,
) -> Clicks {
    match last {
        Some((hit, at)) if hit == now_hit && now_at.saturating_duration_since(at) <= window => {
            Clicks::Double
        }
        _ => Clicks::Single,
    }
}

/// How many clicks in a row the press is part of: **1**, **2** or **3**.
///
/// The **same rule** as [`clicks_for`] — the same window, the same inclusive
/// boundary — and it answers the question a *triple* click asks, which
/// `clicks_for` cannot: its two values are about a **pair** (does this click
/// open a session in the tree?), and a double click **consumes** the pair, so
/// the third click of a triple would start a new one.
///
/// The count is capped at **three**: a fourth click is a new streak, and a
/// selection has three gestures (a drag, a word and a line) and not four.
///
/// A **pure function**, so the rule can be asked about without a window.
pub fn click_streak(
    last: Option<(std::time::Instant, u32)>,
    now_at: std::time::Instant,
    window: std::time::Duration,
) -> u32 {
    match last {
        Some((at, count)) if now_at.saturating_duration_since(at) <= window => (count + 1).min(3),
        _ => 1,
    }
}
