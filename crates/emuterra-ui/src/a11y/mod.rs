//! The **accessibility tree** — what a screen reader sees.
//!
//! `accesskit_winit` **0.34.1** builds against this window's **winit 0.30.13**
//! on both targets, so the tree is **built** here rather than refused.
//!
//! ## What this module is
//!
//! A **pure function** from the window's state to an [`accesskit::TreeUpdate`].
//! It reads the same [`crate::chrome::ChromeState`] the painter draws from, so
//! the tree and the picture cannot disagree about what the window shows — the
//! same rule the [`crate::chrome::HitMap`] follows, and for the same reason: a
//! control that is drawn and not in the tree is a control a screen-reader user
//! cannot find.
//!
//! ## The node's identity is a **pure function of the hit**
//!
//! [`node_id`] answers "which node is this?" from the [`crate::chrome::Hit`]
//! alone. That matters because a screen reader follows a node **across**
//! updates: if the id of the third row of the tree changed every time the
//! window redrew, the reader would lose its place on every frame. So the id is
//! `(kind, index)` and nothing else, and the tree builder uses the same
//! function the tests use.
//!
//! ## What a "keyboard path" is here
//!
//! The test is named `every_hit_has_a_keyboard_path`, and the property
//! it checks is **about this tree**: every target the window can produce has a
//! node, and that node is on the tree's **keyboard path** — it is either a node
//! a keyboard can land on ([`FOCUSABLE`]) or it sits **inside** one. A badge
//! drawn in a row is not a control of its own, and it does not need to be: the
//! row is the control, and the badge is part of what the row says.
//!
//! The window's **own** key bindings for every region. What is claimed is that
//! a screen reader's keyboard reaches every control the window draws.
//!
//! ## The names
//!
//! A node without a name is a node a screen reader reads as "button" and
//! nothing else, so every node here carries one. The names come from the same
//! strings the painter draws: a tree row's label is the row's label, a
//! dialog's button is the button's label, and a field's value is the field's
//! **displayed** value — the masked one, for a masked field, so a password
//! cannot reach the tree by being read aloud.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use accesskit::{Node, NodeId, Role, TreeId, TreeUpdate};

use crate::app::Focus;
use crate::chrome::{ChromeState, Hit, SideTab, TunnelAction};
use crate::modal::{Modal, ModalRow};

mod builder;
mod ids;
mod parts_a;
mod parts_b;
mod parts_c;
mod rows;
mod tree;
use self::builder::*;
pub use self::ids::*;
use self::rows::*;
pub use self::tree::*;

/// The adapter's **activation** handler: a screen reader has asked for the tree.
///
/// ## Why the tree is not returned here
///
/// Because the tree is a function of the **window's** state, and the window's
/// state is the window's: this handler runs on the adapter's thread and cannot
/// read it. So the handler says "somebody is listening" and the window's next
/// frame publishes the whole tree — which is what AccessKit's own rule asks
/// for when the initial tree is `None`.
pub struct Activation {
    /// Set when somebody is listening, cleared when they stop.
    pub active: Arc<AtomicBool>,
    /// Wakes the window's loop, so the **next frame** publishes the tree.
    ///
    /// A closure and not an event-loop type, so this module knows nothing
    /// about how the window is driven: the window hands over "please wake up"
    /// and the tree's business is only to say "somebody is listening".
    ///
    /// ## Why the wake-up is needed at all
    ///
    /// Because the tree is published by a **frame**, and a window that is idle
    /// draws no frame. A screen reader that connected to a window nobody was
    /// typing into would wait for ever, and "the reader said nothing" is a
    /// fault the person cannot see.
    pub wake: Box<dyn Fn() + Send + Sync>,
}

impl accesskit::ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.active.store(true, Ordering::Relaxed);
        (self.wake)();
        None
    }
}

/// The adapter's **deactivation** handler: the screen reader has gone.
///
/// The tree stops being built, and the window goes back to costing nothing.
pub struct Deactivation {
    /// Set when somebody is listening, cleared when they stop.
    pub active: Arc<AtomicBool>,
}

impl accesskit::DeactivationHandler for Deactivation {
    fn deactivate_accessibility(&mut self) {
        self.active.store(false, Ordering::Relaxed);
    }
}

/// The adapter's **action** handler.
///
/// ## What it does, and what it does not
///
/// It **records** the request and nothing else: the window's tree carries no
/// `Action::Click`, so a screen reader has nothing to press, and the requests
/// that do arrive are the platform's own focus bookkeeping.
///
/// **Left for a later task:** making the window *act* on a request — pressing
/// a tree row from the keyboard, activating a dialog's button. That needs the
/// window's own click path to be reachable without a pointer, and the tree
/// alone is not that.
pub struct Action;

impl accesskit::ActionHandler for Action {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        tracing::debug!(
            "a screen reader asked for {:?} on {:?}",
            request.action,
            request.target_node
        );
    }
}

/// Whether the window publishes an accessibility tree.
///
/// ## The three words the schema accepts
///
/// `auto` and `on` are the same answer for the window: the adapter is made and
/// the tree is published **when a screen reader asks for it**, so a window
/// nobody is reading costs nothing. `off` makes no adapter at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenReader {
    /// The tree is published when a screen reader asks for it.
    #[default]
    Auto,
    /// The same as [`ScreenReader::Auto`] — the platform decides when a reader
    /// is present.
    On,
    /// No tree at all.
    Off,
}

impl ScreenReader {
    /// The values the schema accepts.
    pub const CHOICES: &'static [&'static str] = &["auto", "on", "off"];

    /// The schema's default.
    pub const DEFAULT: &'static str = "auto";

    /// Read the setting out of the schema.
    ///
    /// An **unknown word** is the default and not an error: a window that
    /// refuses to open over a typo in a setting is worse than one drawn with
    /// the default.
    pub fn from_settings(settings: &emuterra_session::Settings) -> ScreenReader {
        match settings.get_str("ui.screen_reader") {
            Some("on") => ScreenReader::On,
            Some("off") => ScreenReader::Off,
            _ => ScreenReader::Auto,
        }
    }

    /// Whether the window makes the adapter at all.
    pub fn wants_adapter(self) -> bool {
        !matches!(self, ScreenReader::Off)
    }
}
