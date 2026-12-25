//! The window's half of the **layout file**.
//!
//! ## What is in this module
//!
//! The **pure** half of the layout: how the window's tree becomes the file's
//! tree and back, when the file is written, and what the two settings that
//! decide the restore say. Nothing here draws, opens a session or reads a file
//! — the window owns no file of its own, and the file's reader and writer live
//! in `emuterra-session` (`crates/emuterra-session/src/layout.rs`).
//!
//! ## The rules this module holds down
//!
//! * **The file holds the shape and where a pane came from, and never a
//!   secret.** The origin is [`PaneOrigin`] — a local program or a host — and
//!   there is no field of either that can carry a password.
//! * **A write is debounced.** A change marks the layout *dirty* and the write
//!   happens after the quiet time (`ui.layout_save_debounce_ms`), so ten cuts
//!   in a second are **one** write and not ten.
//! * **A restored host pane never connects by itself**: it comes back as a
//!   placeholder, unless the person says `connect`.
//! * **A restored local pane runs the configured shell**, not a program named
//!   in the file.

use std::path::PathBuf;
use std::time::{Duration, Instant};

pub use emuterra_session::layout::{
    LayoutAxis, LayoutError, LayoutFile, NodeLayout, PaneOrigin, TabLayout, WindowLayout,
};

use crate::pane_tree::{PaneId, PaneIds, PaneNode};
use crate::split::SplitAxis;

/// Whether a restored **host** pane connects by itself.
///
/// The default is [`RestoreConnect::Placeholder`]: a start that dialled twelve
/// hosts and popped twelve password panels is not what a person who closed the
/// window expects, and a host key may have changed in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreConnect {
    /// The pane comes back as a placeholder and waits for an `Enter`.
    Placeholder,
    /// The pane connects by itself when the window starts.
    Connect,
}

impl RestoreConnect {
    /// The setting's own value, as a person reads it.
    pub fn as_str(self) -> &'static str {
        match self {
            RestoreConnect::Placeholder => "placeholder",
            RestoreConnect::Connect => "connect",
        }
    }

    /// The setting's value, read.
    ///
    /// **Anything that is not `connect` is a placeholder**: the setting is a
    /// choice between two, and a value this build does not know is not a
    /// licence to dial a host.
    pub fn from_setting(value: &str) -> RestoreConnect {
        match value {
            "connect" => RestoreConnect::Connect,
            _ => RestoreConnect::Placeholder,
        }
    }
}

/// Which tab the window opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartTab {
    /// The Home tab — the browser.
    Browser,
    /// The tab that was active when the window was closed.
    Last,
    /// Nothing: the window opens on an empty page.
    Empty,
}

impl StartTab {
    /// The setting's own value, as a person reads it.
    pub fn as_str(self) -> &'static str {
        match self {
            StartTab::Browser => "browser",
            StartTab::Last => "last",
            StartTab::Empty => "empty",
        }
    }

    /// The setting's value, read.
    pub fn from_setting(value: &str) -> StartTab {
        match value {
            "last" => StartTab::Last,
            "empty" => StartTab::Empty,
            _ => StartTab::Browser,
        }
    }
}

/// What the window needs to know about the layout file.
///
/// **Handed over by the caller** (`main.rs`), because the window owns no
/// settings and no paths: the schema's values and the path of the file are
/// resolved once, at the start, and handed over.
#[derive(Debug, Clone)]
pub struct LayoutConfig {
    /// Where the file is — `None` when the window has no layout file to write
    /// (a window built by a test, or a program that does not keep a layout).
    pub path: Option<PathBuf>,
    /// The quiet time after a change before the file is written
    /// (`ui.layout_save_debounce_ms`).
    pub debounce_ms: u64,
    /// Whether the layout is restored at the start
    /// (`general.restore_layout_on_start`).
    pub restore_on_start: bool,
    /// Whether a restored host pane connects by itself
    /// (`general.restore_connect`).
    pub restore_connect: RestoreConnect,
    /// Which tab the window opens on (`general.start_tab`).
    pub start_tab: StartTab,
}

impl Default for LayoutConfig {
    fn default() -> LayoutConfig {
        // The **schema's** own defaults: a number that lives in two places is a
        // number that drifts, and these three are the schema's words —
        // `ui.layout_save_debounce_ms`, `general.restore_layout_on_start` and
        // `general.restore_connect`.
        LayoutConfig {
            path: None,
            debounce_ms: emuterra_session::defaults::default_i64("ui.layout_save_debounce_ms")
                as u64,
            restore_on_start: emuterra_session::defaults::default_bool(
                "general.restore_layout_on_start",
            ),
            restore_connect: RestoreConnect::from_setting(emuterra_session::defaults::default_str(
                "general.restore_connect",
            )),
            start_tab: StartTab::from_setting(emuterra_session::defaults::default_str(
                "general.start_tab",
            )),
        }
    }
}

/// The **debounce**: when the file is written.
///
/// ## Why the window holds a clock and not a thread
///
/// A thread that waits a second and writes would have to be joined, and the
/// window is killed with `SIGKILL` more often than it is closed — a thread
/// that is asleep when the process dies writes nothing, and the layout of the
/// last second is lost. A **deadline** is not a thread: the window asks
/// "is it due?" on its own frame, and the answer is the same after a kill as
/// before it.
#[derive(Debug, Clone)]
pub struct Debounce {
    /// The quiet time after the last change.
    quiet: Duration,
    /// When the write is due — `None` when nothing has changed.
    due: Option<Instant>,
}

impl Debounce {
    /// A debounce of `ms` milliseconds.
    pub fn new(ms: u64) -> Debounce {
        Debounce {
            quiet: Duration::from_millis(ms),
            due: None,
        }
    }

    /// Takes a new quiet time (`ui.layout_save_debounce_ms` written while the
    /// window runs); a write that is already due stays due.
    pub fn set_quiet_ms(&mut self, ms: u64) {
        self.quiet = Duration::from_millis(ms);
    }

    /// The quiet time, for a test.
    pub fn quiet(&self) -> Duration {
        self.quiet
    }

    /// A change: the write is due after the quiet time.
    ///
    /// The deadline is **moved**, not added to: ten changes in a second are
    /// one write, and the write happens a second after the **last** of them.
    pub fn changed(&mut self) {
        self.changed_at(Instant::now());
    }

    /// A change, with the **clock the caller** hands in.
    ///
    /// The quiet time is a rule about **time**, and a test that has to
    /// *sleep* to see it is a test that is slow on a loaded machine and
    /// flaky on a busy one. The deadline is therefore computed from an
    /// `Instant` the caller gives, and the test gives one it made up.
    pub fn changed_at(&mut self, now: Instant) {
        self.due = Some(now + self.quiet);
    }

    /// Whether a write is due.
    pub fn is_due(&self) -> bool {
        self.is_due_at(Instant::now())
    }

    /// Whether a write is due, at the **clock the caller** hands in.
    pub fn is_due_at(&self, now: Instant) -> bool {
        self.due.map(|due| now >= due).unwrap_or(false)
    }

    /// Whether something has changed since the last write.
    pub fn is_pending(&self) -> bool {
        self.due.is_some()
    }

    /// Take the write, if it is due.
    ///
    /// `true` means "write it now" — the deadline is cleared, so a second
    /// `take` before the next change is `false`.
    pub fn take(&mut self) -> bool {
        self.take_at(Instant::now())
    }

    /// Take the write, if it is due, at the **clock the caller** hands in.
    pub fn take_at(&mut self, now: Instant) -> bool {
        if self.is_due_at(now) {
            self.due = None;
            true
        } else {
            false
        }
    }
}

impl LayoutConfig {
    /// The layout's facts, resolved from the **settings**.
    ///
    /// ## Why the profile is part of this
    ///
    /// Because the settings the caller hands over are the **profile's** settings:
    /// `main.rs` activates the profile before it resolves anything, so a window
    /// started with `--profile NAME` restores and saves the layout **that
    /// profile** asks for — the same file, and the same two settings.
    ///
    /// The path is **not** resolved here: it is the caller's (`Paths`), and the
    /// window owns no path of its own.
    pub fn from_settings(
        settings: &emuterra_session::Settings,
        path: Option<PathBuf>,
    ) -> LayoutConfig {
        LayoutConfig {
            path,
            debounce_ms: settings.num_or_default("ui.layout_save_debounce_ms") as u64,
            restore_on_start: settings.bool_or_default("general.restore_layout_on_start"),
            restore_connect: RestoreConnect::from_setting(
                settings.str_or_default("general.restore_connect"),
            ),
            start_tab: StartTab::from_setting(settings.str_or_default("general.start_tab")),
        }
    }
}

/// The **sink** the layout file is written through.
///
/// The window owns no file of its own: the caller builds the sink (`main.rs`
/// writes the file through `emuterra-session`'s own writer), and a test hands
/// over a sink that counts. The window's own half is **when** the write
/// happens — the debounce — and the sink is **what** is written.
pub type LayoutSink = Box<dyn FnMut(&LayoutFile) -> Result<(), String> + Send>;

/// The window's axis as the file's axis.
pub fn axis_to_layout(axis: SplitAxis) -> LayoutAxis {
    match axis {
        SplitAxis::Vertical => LayoutAxis::Vertical,
        SplitAxis::Horizontal => LayoutAxis::Horizontal,
    }
}

/// The file's axis as the window's axis.
pub fn axis_from_layout(axis: LayoutAxis) -> SplitAxis {
    match axis {
        LayoutAxis::Vertical => SplitAxis::Vertical,
        LayoutAxis::Horizontal => SplitAxis::Horizontal,
    }
}

/// What a leaf of the tree says about itself: its title and where it came
/// from.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafFacts {
    /// The title the tab shows.
    pub title: String,
    /// Where the pane came from.
    pub origin: PaneOrigin,
}

/// The tree as the file's tree.
///
/// The closure is asked for **every leaf**, in tree order, and a leaf it
/// cannot answer for is **not** written: a pane the window cannot name is a
/// pane the file cannot hold, and a file with a hole in it is a file that
/// cannot be restored.
pub fn node_to_layout(
    tree: &PaneNode,
    mut facts: impl FnMut(PaneId) -> Option<LeafFacts>,
) -> Option<NodeLayout> {
    // The walk is a **separate** function behind a `dyn` closure: a generic
    // one would be instantiated once per level of the tree, and the compiler
    // reaches its recursion limit on a tree of any depth.
    fn walk(
        node: &PaneNode,
        facts: &mut dyn FnMut(PaneId) -> Option<LeafFacts>,
    ) -> Option<NodeLayout> {
        match node {
            PaneNode::Leaf(id) => {
                let facts = facts(*id)?;
                Some(NodeLayout::leaf(facts.title, facts.origin))
            }
            PaneNode::Split { axis, ratio, a, b } => {
                let a = walk(a, facts)?;
                let b = walk(b, facts)?;
                Some(NodeLayout::split(
                    axis_to_layout(*axis),
                    *ratio as f64,
                    a,
                    b,
                ))
            }
        }
    }
    walk(tree, &mut facts)
}

/// The file's tree as the window's tree — and the leaves, in tree order.
///
/// The leaves come back **with** the tree because the window has to make a
/// pane for each of them, and the tree alone does not say which pane is
/// which: the leaves are handed over in the same order they were walked, and
/// the window's own list is built in that order.
pub fn layout_to_node(
    node: &NodeLayout,
    ids: &mut PaneIds,
    leaves: &mut Vec<(PaneId, LeafFacts)>,
) -> PaneNode {
    match node {
        NodeLayout::Leaf { title, origin } => {
            let id = ids.allocate();
            leaves.push((
                id,
                LeafFacts {
                    title: title.clone(),
                    origin: origin.clone(),
                },
            ));
            PaneNode::leaf(id)
        }
        NodeLayout::Split { axis, ratio, a, b } => {
            let a = layout_to_node(a, ids, leaves);
            let b = layout_to_node(b, ids, leaves);
            PaneNode::Split {
                axis: axis_from_layout(*axis),
                ratio: *ratio as f32,
                a: Box::new(a),
                b: Box::new(b),
            }
        }
    }
}

/// The tab of the file as the tab of the window.
///
/// The `focused` of the file is the **index of the focused leaf**, and the
/// window's tree names its panes by identity — so the index is turned into an
/// identity here, where the leaves are known.
pub fn focused_leaf(tree: &PaneNode, focused: usize) -> Option<PaneId> {
    tree.leaves().get(focused).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debounce_writes_once_for_a_burst_of_changes() {
        // The clock is the caller's, so the test does not sleep.
        let start = Instant::now();
        let mut d = Debounce::new(10);
        assert!(!d.is_due_at(start));
        for _ in 0..10 {
            d.changed_at(start);
        }
        assert!(d.is_pending());
        // Before the quiet time is over: not due.
        assert!(!d.is_due_at(start + Duration::from_millis(9)));
        // After it: due, and the write happens exactly once.
        assert!(d.is_due_at(start + Duration::from_millis(10)));
        assert!(d.take_at(start + Duration::from_millis(10)));
        assert!(!d.take_at(start + Duration::from_millis(10)));
    }

    #[test]
    fn the_restore_connect_setting_has_two_answers() {
        assert_eq!(
            RestoreConnect::from_setting("connect"),
            RestoreConnect::Connect
        );
        assert_eq!(
            RestoreConnect::from_setting("placeholder"),
            RestoreConnect::Placeholder
        );
        // A value this build does not know is not a licence to dial.
        assert_eq!(
            RestoreConnect::from_setting("whatever"),
            RestoreConnect::Placeholder
        );
    }
}
