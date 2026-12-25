//! The link between a terminal window and the dialog window of its panel.
//!
//! The owner (`TerminalApp`) keeps `self.modal`, every per-dialog field and the
//! whole `modal_press -> panel_outcome -> modal_chosen -> finish_modal` chain.
//! The dialog window is a **view**: it receives a [`DialogView`] (a snapshot of
//! the panel) and sends back [`DialogInput`]. The router moves the two between
//! the windows; neither side holds the other.
//!
//! The types are plain data, so a model test can drive both ends without a
//! display server.

use crate::chrome::Hit;
use crate::icons::IconId;
use crate::modal::Modal;
use crate::modal::PanelKind;

/// The key type of the terminal core (`emuterra_termcore::Key`): the dialog
/// translates winit keys with the same function the terminal window uses.
pub type Key = emuterra_termcore::Key;

/// A snapshot of the open panel, as the dialog window shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogView {
    /// The panel model.
    pub modal: Modal,
    /// The panel's icon (the window icon), if it has one.
    pub icon: Option<IconId>,
    /// The panel's scroll offset, in rows.
    pub scroll: f32,
    /// Whether the help lines are shown.
    pub help_visible: bool,
    /// What kind of panel it is (minimum size, resizable).
    pub kind: PanelKind,
    /// The window title: the panel's title.
    pub title: String,
}

/// What a terminal window asks of the router about its dialog window.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogRequest {
    /// Open the dialog window with this snapshot.
    Open(DialogView),
    /// The panel changed: show this snapshot (one per tick at most).
    Update(DialogView),
    /// The panel is gone: close the dialog window.
    Close,
}

/// What a dialog window sends back to its owner.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogInput {
    /// A key press (every keystroke, printable or not).
    Key(Key),
    /// Committed text (IME): the characters, in order.
    Text(String),
    /// A pointer event over the control `hit`, at the client point `x`, `y`.
    Pointer {
        /// What the dialog's own hit map found under the pointer.
        hit: Hit,
        /// Client x, physical pixels.
        x: f32,
        /// Client y, physical pixels.
        y: f32,
        /// What the pointer did.
        kind: PointerKind,
    },
    /// The wheel, in rows (positive scrolls down).
    Scroll(f32),
    /// The dialog gained or lost the keyboard focus.
    Focus(bool),
    /// The dialog's client size in physical pixels and its scale factor. Sent
    /// when the window opens and whenever either changes: the owner lays the
    /// panel out in **this** band at **this** scale to resolve a click to a
    /// caret, to scroll and to reveal the focused row.
    Resize {
        /// Client width, physical pixels.
        width: u32,
        /// Client height, physical pixels.
        height: u32,
        /// The dialog window's scale factor.
        scale: f32,
    },
    /// The person closed the dialog window (the caption's close, Alt+F4).
    CloseRequested,
}

/// What the pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    /// The left button went down.
    Press,
    /// The left button came up.
    Release,
    /// The pointer moved.
    Move,
    /// The second press of a double click. The owner window's own click counter
    /// decides double clicks, so this is answered like a `Press`.
    DoubleClick,
}
