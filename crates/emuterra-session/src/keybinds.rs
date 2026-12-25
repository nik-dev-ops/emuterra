//! The one table of every rebindable action.
//!
//! ## What this is
//!
//! Before this module, those thirteen were known to three places that had to be kept in step by
//! hand: the schema (`defaults.rs`), the window's own binding table (`emuterra-ui/src/app.rs`) and
//! the help window's list of what the plan promises (`emuterra-ui/src/help.rs`). A table that is
//! written out three times is a table that rots, and the window's own `Bindings` had already
//! drifted once.
//!
//! So the table is **one `const`**, here, and everybody reads it.
//!
//! ## Why it is in `emuterra-session` and not in the window
//!
//! Because the CLI needs it and **must not** depend on `emuterra-ui`: `emt keybinds list`
//! prints the table, and a CLI that pulled the window in to reach a table of strings would drag
//! `wgpu` and `winit` into the fast binary — the closure `crates/emuterra-cli/tests/budget.rs`
//! measures.
//!
//! ## The keys keep their names
//!
//! The thirteen `*_key` keys **keep** the names they have: they are documented, generated into the
//! settings reference, and written into people's `settings.toml`. A new action follows the same
//! `<section>.<action>_key` convention.
//!
//! ## The contexts are a **decision**, and each one is argued here
//!
//! `global`, `window`, `pane`, `dialog`.
//!
//! * **`pane`** — the three zoom keys, the two split keys and the broadcast
//!   key. They act on **the active terminal**: a zoom that changed the window's
//!   font would be a different feature, a split that cut the wrong pane would
//!   be a bug, and a broadcast is about the panes that are open *now*.
//! * **`window`** — the quit key, the close-tab key, the session browser's and
//!   the sidebar's. They act on the window: the tabs, the sidebar, the window
//!   itself. A pane does not have tabs, and a dialog does not have a sidebar.
//! * **`global`** — the help key and the metrics overlay. They are about the program rather than
//!   about a place in it, and they must work while a dialog is open.
//! * **`dialog`** — **no action is in it today**, and that is a fact and not an omission: the
//!   dialogs that exist are asked questions, and the keys that answer them are `Enter` and `Esc` —
//!   which are not rebindable.
//! * A file pane is a place of its own: the terminal under it is not reachable while the pane has
//!   the keyboard, so the pane's keys never fight the terminal's. It overlaps **only** `global`.
//!
//! ## `overlaps` is the conflict rule, and it is one function
//!
//! `global` overlaps everything. `dialog` and `pane` do **not** overlap each
//! other: a dialog is a panel over the window and the pane under it is not
//! reachable while the panel is up, so the same key may mean one thing in the
//! panel and another in the terminal. Every other pair overlaps.

use crate::defaults::{spec_for, Kind, SPECS};
use crate::settings::Settings;
use std::path::Path;
use std::time::{Duration, Instant};

/// Where an action may fire — the design's four contexts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Context {
    /// Everywhere, including inside a widget.
    Global,
    /// The window, not a widget.
    Window,
    /// The active terminal.
    Pane,
    /// Inside a dialog.
    Dialog,
    /// Inside a **file pane** — the SFTP side tab and the *Files* tab.
    ///
    /// The browser's keys are bindings in a context of their own, so a key
    /// in a pane never fights the terminal's.
    Files,
}

impl Context {
    /// All five, in the design's order and then the files one.
    pub const ALL: [Context; 5] = [
        Context::Global,
        Context::Window,
        Context::Pane,
        Context::Dialog,
        Context::Files,
    ];

    /// The name the settings reference and the CLI print.
    pub fn as_str(self) -> &'static str {
        match self {
            Context::Global => "global",
            Context::Window => "window",
            Context::Pane => "pane",
            Context::Dialog => "dialog",
            Context::Files => "files",
        }
    }

    /// Whether an action in this context and one in `other` can be in the same
    /// place at the same time.
    ///
    /// `global` overlaps everything; `dialog` and `pane` do not overlap each
    /// other, because a dialog covers the pane and the pane's keys are not
    /// reachable while the dialog is open; and **`files` overlaps only
    /// `global`**, because a file pane is a place of its own — the terminal
    /// under it is not reachable while the pane has the keyboard, and the
    /// window's own keys are the window's. Every other pair overlaps.
    pub fn overlaps(self, other: Context) -> bool {
        if self == Context::Global || other == Context::Global {
            return true;
        }
        if self == Context::Files || other == Context::Files {
            // `files` and `files` overlap: two rows of the files table that
            // share a sequence are a key nobody can rebind.
            return self == other;
        }
        !matches!(
            (self, other),
            (Context::Dialog, Context::Pane) | (Context::Pane, Context::Dialog)
        )
    }
}

/// One row of the table: an action, the key that holds its sequence, the
/// context it fires in, and the the design row it implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionSpec {
    /// The action's name — the stable identifier a script and the window both
    /// use.
    pub action: &'static str,
    /// The **settings key** that holds the sequence (`terminal.quit_key`).
    pub key: &'static str,
    /// Where the action fires.
    pub context: Context,
    /// The row of the design's table this action implements.
    ///
    /// The key is in the schema and in the window, and that is where it
    /// lives.
    pub plan_row: Option<&'static str>,
}

/// **The table.** Every rebindable action this build has, in the order of
/// the design's own table where it has a row. **The table.**
pub const KEYBINDINGS: &[ActionSpec] = &[
    ActionSpec {
        action: "quit",
        key: "terminal.quit_key",
        context: Context::Window,
        plan_row: None,
    },
    ActionSpec {
        action: "close_tab",
        key: "terminal.close_tab_key",
        context: Context::Window,
        plan_row: Some("Close tab"),
    },
    ActionSpec {
        action: "split_vertical",
        key: "terminal.split_vertical_key",
        context: Context::Pane,
        plan_row: Some("Split vertically"),
    },
    ActionSpec {
        action: "split_horizontal",
        key: "terminal.split_horizontal_key",
        context: Context::Pane,
        plan_row: Some("Split horizontally"),
    },
    ActionSpec {
        action: "session_browser",
        key: "ui.session_browser_key",
        context: Context::Window,
        plan_row: Some("Session browser"),
    },
    ActionSpec {
        action: "sidebar_toggle",
        key: "ui.sidebar_toggle_key",
        context: Context::Window,
        plan_row: Some("Show sidebar"),
    },
    ActionSpec {
        action: "search",
        key: "ui.search_key",
        context: Context::Pane,
        plan_row: Some("Terminal search"),
    },
    ActionSpec {
        action: "broadcast",
        key: "terminal.broadcast_key",
        context: Context::Pane,
        plan_row: Some("Broadcast (input to all)"),
    },
    // The window's own binding, and not a chord written into the window: the
    // chord the *Tools → Run on many hosts…* row prints beside it is **this
    // person's** chord, and the two read the same value.
    ActionSpec {
        action: "parallel",
        key: "ui.parallel_key",
        context: Context::Window,
        plan_row: Some("Parallel exec dialog"),
    },
    // The window's own binding, and not a chord written into the window: the
    // chord the *Tools → Port forwarding…* row prints beside it is **this
    // person's** chord, and the two read the same value.
    ActionSpec {
        action: "tunnels",
        key: "ui.tunnels_key",
        context: Context::Window,
        plan_row: Some("Tunnels panel"),
    },
    ActionSpec {
        action: "command_palette",
        key: "ui.command_palette_key",
        context: Context::Window,
        plan_row: None,
    },
    ActionSpec {
        action: "new_tab",
        key: "terminal.new_tab_key",
        context: Context::Window,
        plan_row: Some("New tab"),
    },
    ActionSpec {
        action: "next_tab",
        key: "terminal.next_tab_key",
        context: Context::Window,
        plan_row: Some("Focus cycle"),
    },
    ActionSpec {
        action: "prev_tab",
        key: "terminal.prev_tab_key",
        context: Context::Window,
        plan_row: Some("Focus cycle"),
    },
    // They are **`pane`** actions: they act on **the panes of the active tab**,
    // and a pane is the place that has them.
    ActionSpec {
        action: "next_pane",
        key: "terminal.next_pane_key",
        context: Context::Pane,
        plan_row: Some("Focus pane cycle"),
    },
    ActionSpec {
        action: "prev_pane",
        key: "terminal.prev_pane_key",
        context: Context::Pane,
        plan_row: Some("Focus pane cycle"),
    },
    ActionSpec {
        action: "swap_pane_next",
        key: "terminal.swap_pane_next_key",
        context: Context::Pane,
        plan_row: Some("Swap pane"),
    },
    ActionSpec {
        action: "swap_pane_prev",
        key: "terminal.swap_pane_prev_key",
        context: Context::Pane,
        plan_row: Some("Swap pane"),
    },
    // **New window**: a second window of this process with its own shell. A `window`
    // action — it acts on the process, not on a pane.
    ActionSpec {
        action: "new_window",
        key: "terminal.new_window_key",
        context: Context::Window,
        plan_row: None,
    },
    // A **`pane`** action, like the four above it: it acts on the focused pane
    // of the active tab, and a pane is the place that has one.
    ActionSpec {
        action: "detach_pane",
        key: "terminal.detach_pane_key",
        context: Context::Pane,
        plan_row: Some("Detach the session"),
    },
    ActionSpec {
        action: "paste",
        key: "terminal.paste_key",
        context: Context::Pane,
        plan_row: Some("Paste"),
    },
    // It is a `pane` action: it copies **the active terminal's** selection,
    // and a pane is the place that has one.
    ActionSpec {
        action: "copy",
        key: "terminal.copy_key",
        context: Context::Pane,
        plan_row: Some("Copy"),
    },
    // **Copy mode** — the chord that enters the window's own copy mode.
    //
    // It is a `pane` action: the mode acts on the **active terminal's**
    // text, and a pane is the place that has one.
    ActionSpec {
        action: "copy_mode",
        key: "terminal.copy_mode_key",
        context: Context::Pane,
        plan_row: None,
    },
    // They are `pane` actions: they act on **the active terminal's** text, and
    // a pane is the place that has one.
    ActionSpec {
        action: "select_all",
        key: "terminal.select_all_key",
        context: Context::Pane,
        plan_row: Some("Select All"),
    },
    ActionSpec {
        action: "select_to_line_start",
        key: "terminal.select_to_line_start_key",
        context: Context::Pane,
        plan_row: Some("Select to Line Start / End"),
    },
    ActionSpec {
        action: "select_to_line_end",
        key: "terminal.select_to_line_end_key",
        context: Context::Pane,
        plan_row: Some("Select to Line Start / End"),
    },
    ActionSpec {
        action: "clear_scrollback",
        key: "terminal.clear_scrollback_key",
        context: Context::Pane,
        plan_row: Some("Clear screen"),
    },
    // They are `pane` actions: they act on **the active terminal's** text, and
    // a pane is the place that has one.
    ActionSpec {
        action: "prev_prompt",
        key: "terminal.prev_prompt_key",
        context: Context::Pane,
        plan_row: None,
    },
    ActionSpec {
        action: "next_prompt",
        key: "terminal.next_prompt_key",
        context: Context::Pane,
        plan_row: None,
    },
    ActionSpec {
        action: "rerun",
        key: "terminal.rerun_key",
        context: Context::Pane,
        plan_row: Some("Repeat the last command"),
    },
    ActionSpec {
        action: "mark_prompt",
        key: "terminal.mark_prompt_key",
        context: Context::Pane,
        plan_row: Some("Mark Prompt (OSC 133)"),
    },
    // It is a `window` action and not a `global` one: it gives **the window's**
    // row the keyboard, and a `global` action is one that fires everywhere
    // including inside a panel.
    ActionSpec {
        action: "reload_ssh_config",
        key: "ui.reload_ssh_config_key",
        context: Context::Window,
        plan_row: Some("Reload ssh config"),
    },
    ActionSpec {
        action: "quick_connect",
        key: "ui.quick_connect_key",
        context: Context::Window,
        plan_row: Some("Quick connect"),
    },
    ActionSpec {
        action: "zoom_in",
        key: "terminal.zoom_in_key",
        context: Context::Pane,
        plan_row: Some("Zoom in/out"),
    },
    ActionSpec {
        action: "zoom_out",
        key: "terminal.zoom_out_key",
        context: Context::Pane,
        plan_row: Some("Zoom in/out"),
    },
    ActionSpec {
        action: "zoom_reset",
        key: "terminal.zoom_reset_key",
        context: Context::Pane,
        plan_row: Some("Font size reset"),
    },
    ActionSpec {
        action: "overlay",
        key: "ui.overlay_key",
        context: Context::Global,
        plan_row: Some("Profile (FPS)"),
    },
    ActionSpec {
        action: "help",
        key: "ui.help_key",
        context: Context::Global,
        plan_row: Some("Help"),
    },
    // ── The files pane ─────────
    //
    // The browser's keys are bindings in a context of their own, so a key in
    // a pane never fights the terminal's.
    ActionSpec {
        action: "files_copy",
        key: "sftp.copy_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_move",
        key: "sftp.move_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_rename",
        key: "sftp.rename_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_new_folder",
        key: "sftp.new_folder_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_delete",
        key: "sftp.delete_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_refresh",
        key: "sftp.refresh_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_hidden",
        key: "sftp.hidden_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_select_all",
        key: "sftp.select_all_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_invert",
        key: "sftp.invert_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_filter",
        key: "sftp.filter_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_path",
        key: "sftp.path_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_parent",
        key: "sftp.parent_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_sync",
        key: "sftp.sync_key",
        context: Context::Files,
        plan_row: None,
    },
    // The **sorting**: the click on a column heading sorts the pane, and the
    // key that does the same from the keyboard was missing — the headings
    // were reachable with the mouse only.
    ActionSpec {
        action: "files_sort",
        key: "sftp.sort_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_page_new_folder",
        key: "sftp.page_new_folder_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_page_delete",
        key: "sftp.page_delete_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_select_next",
        key: "sftp.select_next_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_download",
        key: "sftp.download_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_upload",
        key: "sftp.upload_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_new_file",
        key: "sftp.new_file_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_copy_path",
        key: "sftp.copy_path_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_path_to_terminal",
        key: "sftp.path_to_terminal_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_path_menu",
        key: "sftp.path_menu_key",
        context: Context::Files,
        plan_row: None,
    },
    // They are in the **`files`** context, which overlaps only `global`, so
    // the terminal's `Ctrl+C` stays the child's SIGINT — a pane's `Ctrl+C`
    // copies, and a terminal's `Ctrl+C` interrupts.
    ActionSpec {
        action: "files_copy_selection",
        key: "sftp.copy_selection_key",
        context: Context::Files,
        plan_row: None,
    },
    ActionSpec {
        action: "files_paste",
        key: "sftp.paste_key",
        context: Context::Files,
        plan_row: None,
    },
    // ── The AI palette ──────────────────────
    //
    // The palette is a **`global`** action: it is the **window's**, not a
    // pane's, and it has to work while a widget has the keyboard.
    ActionSpec {
        action: "ai_palette",
        key: "ai.palette_key",
        context: Context::Global,
        plan_row: None,
    },
    // ── The three navigation keys ─────
    //
    // The keyboard's ways into the chrome that had none: the menu bar, and the
    // three regions of the window. They are **`window`** actions: they act on the
    // window's own parts — the bar, the tree, the strip — and not on the terminal
    // a pane holds, nor on a dialog.
    //
    // The defaults carry a modifier because bare function keys belong to the
    // program in the terminal: `mc`, `htop`, `vim`, `tmux` and `less` were
    // measured, and none of them binds `Ctrl+F6` or `Ctrl+F10`.
    ActionSpec {
        action: "open_menu_bar",
        key: "ui.menu_bar_key",
        context: Context::Window,
        plan_row: Some("Open the menu bar"),
    },
    ActionSpec {
        action: "focus_region",
        key: "ui.focus_region_key",
        context: Context::Window,
        plan_row: Some("Focus region forward"),
    },
    ActionSpec {
        action: "focus_region_back",
        key: "ui.focus_region_back_key",
        context: Context::Window,
        plan_row: Some("Focus region back"),
    },
];

/// The **palette's** chord — `Ctrl+Shift+I`.
///
/// ## Why it is a constant here and not a string in two places
///
/// Because the schema's default for `ai.palette_key` and the rule that keeps
/// the `files` keys away from it are **the same fact**: the chord the palette
/// owns. Written out twice, the two could drift, and the drift would be a
/// chord two features may both be given.
pub const PALETTE_SEQUENCE: &str = "ctrl+shift+i";

/// The sequences a key in the **`files`** context may **not** hold, because a
/// `global` action already owns them.
///
/// The palette is `global`, `global` overlaps `files`
/// ([`Context::overlaps`]), and a chord two features may both be given is a
/// chord nobody can rebind. So the palette's chord is **not** the invert key's
/// to take — the schema's own rule for `sftp.invert_key` refuses it.
pub const RESERVED_IN_FILES: &[&str] = &[PALETTE_SEQUENCE];

/// Whether `text` is a sequence a **`global`** action owns.
///
/// The one rule the schema's `sftp.invert_key` asks, so the schema and the
/// table cannot disagree about which chord the palette has.
pub fn is_reserved_global(text: &str) -> bool {
    RESERVED_IN_FILES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(text))
}

// ─────────────────────────────────────────────────────────────────────────────
// The grammar
// ─────────────────────────────────────────────────────────────────────────────
//
// ## Why a grammar and not a list
//
// Every binding key in the schema used to be a **constrained enum** whose
// allowed list held **one to twelve** values (`terminal.quit_key` allowed
// **one**: `ctrl+q`). `Settings::set` → `coerce` refused anything else, so
// `emt config set terminal.quit_key ctrl+shift+q` was **refused**, and a
// *Keybindings dialog* that recorded a key would refuse **every** sequence a
// person actually presses.
//
// The alternative — widening each list until it holds everything — is not a
// table anybody can write: the grammar's value set is roughly six hundred
// sequences, and `config list` would print them all.
//
// So the rule became: **a binding's value is a key sequence, and the schema
// refuses anything that is not one**. A list is what the author thought of; a
// grammar is a **rule**, and it accepts the sequence the person pressed.
//
// ## Why the grammar lives here and not in the window
//
// This crate is the one both already depend on.
//
// ## The rule, in one place
//
// * **one or two steps**, separated by a space (`ctrl+k t`);
// * a step is **zero or more** of `ctrl`, `shift`, `alt` (each at most once)
//   **and exactly one key**;
// * a key is either **one character** or one of the **named** keys
//   ([`NAMED_KEYS`]);
// * **at least one modifier, or a named key** — and the rule is about the
//   **sequence**, not about every step, because a chord's second step is a
//   bare letter (`ctrl+k t`).
//
// The last rule is what keeps the security property **provable** rather than
// merely asserted: a value must hold a modifier's name or be a named key, so
// `hunter2` is neither and is refused. That is why the binding keys are the
// **one named exception** in `no_string_setting_can_hold_a_secret`.

/// The named keys a sequence may name.
///
/// The list is twenty-nine names, plus
/// `backtab` (see below). The window's own table also had `esc`, `return`,
/// `del`, `page_up` and `page_down`, and those are **not** here: a name that is
/// not in this list is not a key, and a binding that names one is refused
/// rather than guessed, because a guess is how a quit shortcut ends up on the
/// wrong key.
///
/// Because the **window prints it**: `key_spec` writes `KeyCode::BackTab` as
/// `backtab`, and a grammar that cannot hold what the window prints breaks the
/// round trip — a binding the status strip names would be a sequence the schema
/// refuses to read back.
pub const NAMED_KEYS: &[&str] = &[
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "home",
    "end",
    "delete",
    "backspace",
    "insert",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
    "tab",
    "backtab",
    "enter",
    "escape",
    "space",
    "plus",
    "minus",
];

/// How many steps a sequence may have.
pub const MAX_SEQUENCE_STEPS: usize = 2;

/// The rule, as a **sentence** — the schema's error message, the settings
/// reference's description and the guide's text all carry this one.
///
/// It is a sentence and not a list of examples because the examples are not the
/// rule: a rule that is given as examples is a rule that stops at the last
/// example.
pub const SEQUENCE_RULE: &str = "a binding is a sequence: one or two space-separated \
     steps (a step may be written with spaces around its +), a step is ctrl, shift and/or \
     alt and exactly one key (one character, or one of the named keys f1-f12, home, end, \
     delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, \
     enter, escape, space, plus, minus), and the sequence must hold at least one modifier \
     or a named key";

/// A key a sequence names — a **named** key (`f12`, `home`, `plus`) or one
/// character (`q`, `1`, `/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// One character, folded to lower case.
    ///
    /// The fold is the window's own rule (`parse_binding` folded it too), and
    /// it is not laxity: the plan writes its bindings in capitals
    /// (`Ctrl+Shift+T`) and a real `Ctrl+Q` arrives as the character `q`, so a
    /// binding whose letter kept its capital would compare unequal to every
    /// press and quit on nothing.
    Char(char),
    /// One of the [`NAMED_KEYS`].
    Named(NamedKey),
}

impl Key {
    /// The key's name, the way a sequence spells it.
    pub fn name(self) -> String {
        match self {
            Key::Char(c) => c.to_string(),
            Key::Named(n) => n.name().to_string(),
        }
    }

    /// Whether this key is one of the **named** keys.
    pub fn is_named(self) -> bool {
        matches!(self, Key::Named(_))
    }
}

/// The named keys, one variant each.
///
/// The list is [`NAMED_KEYS`] and this enum is the same list in a form the
/// program can match on: a `Key::Named(NamedKey::F12)` is a fact, and a string
/// that has to be compared again and again is a fact that drifts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedKey {
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Home,
    End,
    Delete,
    Backspace,
    Insert,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Tab,
    BackTab,
    Enter,
    Escape,
    Space,
    Plus,
    Minus,
}

impl NamedKey {
    /// Every named key, in [`NAMED_KEYS`]'s order.
    pub const ALL: [NamedKey; 30] = [
        NamedKey::F1,
        NamedKey::F2,
        NamedKey::F3,
        NamedKey::F4,
        NamedKey::F5,
        NamedKey::F6,
        NamedKey::F7,
        NamedKey::F8,
        NamedKey::F9,
        NamedKey::F10,
        NamedKey::F11,
        NamedKey::F12,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::Delete,
        NamedKey::Backspace,
        NamedKey::Insert,
        NamedKey::PageUp,
        NamedKey::PageDown,
        NamedKey::Up,
        NamedKey::Down,
        NamedKey::Left,
        NamedKey::Right,
        NamedKey::Tab,
        NamedKey::BackTab,
        NamedKey::Enter,
        NamedKey::Escape,
        NamedKey::Space,
        NamedKey::Plus,
        NamedKey::Minus,
    ];

    /// The key's name, lower case — the way a sequence spells it.
    pub fn name(self) -> &'static str {
        match self {
            NamedKey::F1 => "f1",
            NamedKey::F2 => "f2",
            NamedKey::F3 => "f3",
            NamedKey::F4 => "f4",
            NamedKey::F5 => "f5",
            NamedKey::F6 => "f6",
            NamedKey::F7 => "f7",
            NamedKey::F8 => "f8",
            NamedKey::F9 => "f9",
            NamedKey::F10 => "f10",
            NamedKey::F11 => "f11",
            NamedKey::F12 => "f12",
            NamedKey::Home => "home",
            NamedKey::End => "end",
            NamedKey::Delete => "delete",
            NamedKey::Backspace => "backspace",
            NamedKey::Insert => "insert",
            NamedKey::PageUp => "pageup",
            NamedKey::PageDown => "pagedown",
            NamedKey::Up => "up",
            NamedKey::Down => "down",
            NamedKey::Left => "left",
            NamedKey::Right => "right",
            NamedKey::Tab => "tab",
            NamedKey::BackTab => "backtab",
            NamedKey::Enter => "enter",
            NamedKey::Escape => "escape",
            NamedKey::Space => "space",
            NamedKey::Plus => "plus",
            NamedKey::Minus => "minus",
        }
    }

    /// The key a name spells — case-insensitively.
    ///
    /// The arms are the **list** (`NAMED_KEYS`) written out, because a lookup
    /// that searched the list for its own index would be a second place the two
    /// could disagree — and `the_named_keys_are_the_names_the_enum_knows` is the
    /// test that says they are the same list.
    pub fn from_name(name: &str) -> Option<NamedKey> {
        Some(match name.to_ascii_lowercase().as_str() {
            "f1" => NamedKey::F1,
            "f2" => NamedKey::F2,
            "f3" => NamedKey::F3,
            "f4" => NamedKey::F4,
            "f5" => NamedKey::F5,
            "f6" => NamedKey::F6,
            "f7" => NamedKey::F7,
            "f8" => NamedKey::F8,
            "f9" => NamedKey::F9,
            "f10" => NamedKey::F10,
            "f11" => NamedKey::F11,
            "f12" => NamedKey::F12,
            "home" => NamedKey::Home,
            "end" => NamedKey::End,
            "delete" => NamedKey::Delete,
            "backspace" => NamedKey::Backspace,
            "insert" => NamedKey::Insert,
            "pageup" => NamedKey::PageUp,
            "pagedown" => NamedKey::PageDown,
            "up" => NamedKey::Up,
            "down" => NamedKey::Down,
            "left" => NamedKey::Left,
            "right" => NamedKey::Right,
            "tab" => NamedKey::Tab,
            "backtab" => NamedKey::BackTab,
            "enter" => NamedKey::Enter,
            "escape" => NamedKey::Escape,
            "space" => NamedKey::Space,
            "plus" => NamedKey::Plus,
            "minus" => NamedKey::Minus,
            _ => return None,
        })
    }
}

/// One step of a sequence: the modifiers and the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Step {
    /// The `ctrl` modifier.
    pub ctrl: bool,
    /// The `shift` modifier.
    pub shift: bool,
    /// The `alt` (meta) modifier.
    pub alt: bool,
    /// The key the step names.
    pub key: Key,
}

impl Step {
    /// Whether the step carries **any** modifier.
    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.shift || self.alt
    }

    /// The step written the way a sequence spells it: `ctrl+shift+f`.
    pub fn name(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("ctrl+");
        }
        if self.shift {
            out.push_str("shift+");
        }
        if self.alt {
            out.push_str("alt+");
        }
        out.push_str(&self.key.name());
        out
    }
}

/// A **sequence** — one or two steps, the value a binding holds.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sequence {
    /// The steps, in the order they are pressed.
    pub steps: Vec<Step>,
}

impl Sequence {
    /// How many steps the sequence has.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Whether the sequence has no steps — which no parsed sequence ever has.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Parse a binding's value — `ctrl+shift+f`, `f12`, `ctrl+k t`.
///
/// ## Why this is the **one** grammar
///
/// The schema runs it, the window's `parse_binding` delegates to it, and the
/// CLI asks it. Two grammars are two answers to "is this a sequence?", and the
/// answer that matters is the one the schema uses: a value the schema accepts
/// and the window cannot read is a setting that validates and does nothing.
///
/// ## What it refuses
///
/// * an empty value;
/// * **three** steps and more;
/// * a step with **no** key (`ctrl+`), **two** keys (`q+a`) or an unknown
///   modifier (`hyper+q`);
/// * a key that is neither one character nor a named key (`f99`,
///   `ctrl+nonsense`);
/// * a modifier given **twice** (`ctrl+ctrl+q`);
/// * a sequence with **no modifier and no named key** — `q`, and every word
///   that is not a sequence (`hunter2`, `secret`).
pub fn parse_sequence(text: &str) -> Option<Sequence> {
    let parts = split_steps(text);
    if parts.is_empty() || parts.len() > MAX_SEQUENCE_STEPS {
        return None;
    }
    let mut steps = Vec::with_capacity(parts.len());
    for part in parts {
        steps.push(parse_step(&part)?);
    }
    // The security rule, and it is about the **sequence**: a chord's second
    // step is a bare letter (`ctrl+k t`), so the rule cannot be about every
    // step. A value must hold a modifier's name or be a named key — and
    // `hunter2` is neither.
    let has_modifier = steps.iter().any(Step::has_modifier);
    let has_named_key = steps.iter().any(|s| s.key.is_named());
    if !has_modifier && !has_named_key {
        return None;
    }
    Some(Sequence { steps })
}

/// The **steps** of a sequence, as the text writes them.
///
/// ## Why a space is not always a step separator
///
/// A chord is written `ctrl+k t` — a space between two steps — and a step may
/// also be written with spaces around its `+` (`ctrl + shift + t`), which is
/// what the window's own parser has always accepted and what a person who
/// types a binding with a full keyboard writes.
///
/// The two are told apart by the **`+`**: a space is a step separator only
/// when **neither** of its neighbours is a `+`. So `ctrl+k t` is two steps
/// and `ctrl + shift + t` is one.
///
/// ## Why the rule is here and not in the caller
///
/// Because a step's own spelling is a **grammar** question, and a second
/// implementation of it in the window is the defect this module exists to
/// remove.
fn split_steps(text: &str) -> Vec<String> {
    let mut steps: Vec<String> = Vec::new();
    let mut current = String::new();
    for token in text.split_whitespace() {
        if token == "+" {
            // A lone `+` is the `+` of a step, written with spaces around it.
            current.push('+');
            continue;
        }
        if current.ends_with('+') {
            // The step's `+` was written with a space after it: the token
            // continues that step.
            current.push_str(token);
            continue;
        }
        if !current.is_empty() {
            steps.push(std::mem::take(&mut current));
        }
        current.push_str(token);
    }
    if !current.is_empty() {
        steps.push(current);
    }
    steps
}

/// Whether `text` is a sequence the grammar holds.
pub fn is_sequence(text: &str) -> bool {
    parse_sequence(text).is_some()
}

/// A sequence written the way a sequence is written: `ctrl+shift+f`, `ctrl+k t`.
///
/// The **inverse** of [`parse_sequence`] for every sequence the grammar holds
/// (a character key is folded to lower case, and the folding is the grammar's
/// own rule) — so a value that came out of here parses back to the same
/// sequence.
pub fn format_sequence(sequence: &Sequence) -> String {
    sequence
        .steps
        .iter()
        .map(Step::name)
        .collect::<Vec<_>>()
        .join(" ")
}

/// One step: the modifiers and the key.
fn parse_step(text: &str) -> Option<Step> {
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut key: Option<Key> = None;

    for part in text.split('+') {
        let p = part.trim().to_ascii_lowercase();
        if p.is_empty() {
            // Either a leading/trailing `+`, or `ctrl+` with nothing after it,
            // or `ctrl++` — the `+` of a `plus` is written `plus`.
            return None;
        }
        // The **last** part is the key; anything before it is a modifier.
        // Deciding that here rather than after the loop means `q+ctrl` is
        // refused (the key came first) instead of being read as key `q` with a
        // stray `ctrl`.
        if key.is_none() {
            // A modifier given **twice** (`ctrl+ctrl+q`) is refused here: the
            // second `ctrl` is not a modifier any more, and it is not a key
            // either.
            match p.as_str() {
                "ctrl" if !ctrl => {
                    ctrl = true;
                    continue;
                }
                "shift" if !shift => {
                    shift = true;
                    continue;
                }
                "alt" if !alt => {
                    alt = true;
                    continue;
                }
                _ => {}
            }
        }
        if key.is_some() {
            return None; // two key parts: `q+a`
        }
        key = Some(parse_key(&p)?);
    }

    Some(Step {
        ctrl,
        shift,
        alt,
        key: key?,
    })
}

/// The key a name spells — a named key, or one character.
fn parse_key(name: &str) -> Option<Key> {
    if let Some(named) = NamedKey::from_name(name) {
        return Some(Key::Named(named));
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_whitespace() => Some(Key::Char(c.to_ascii_lowercase())),
        _ => None,
    }
}

/// The grammar's one way to build a **step from a press**: the modifiers as
/// the tracked flags and the key as the **name** the press carries.
///
/// It is the **inverse of [`Step::name`]** for every key the grammar holds:
/// a step built here spells itself back through [`Step::name`] and parses to
/// the same step, because both halves read [`parse_key`] — there is no second
/// copy of the `plus` / `space` / case rules to drift. A name the grammar
/// does not hold — a word that is not a named key, the `f0` sentinel the
/// window gives a key it cannot name — answers `None`, and a caller that
/// could not build a step has no step to record.
pub fn step_for(ctrl: bool, shift: bool, alt: bool, key_name: &str) -> Option<Step> {
    Some(Step {
        ctrl,
        shift,
        alt,
        key: parse_key(key_name)?,
    })
}

/// What a press handed to the [`Capture`] **did**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    /// The key belongs to the surface that armed the capture: `Enter`, `Tab`
    /// and `BackTab` are legal named keys of the grammar, and the recorder
    /// refuses them because they are the surface's own — the **manual route**
    /// is why they stay assignable.
    Ignored,
    /// `Esc` — the capture is **cancelled**, and `escape` is never recorded
    /// (the panel's rule, carried by the shared machine so the two doors
    /// cannot disagree).
    Cancelled,
    /// A first step is in and waits for its second; or a **repeat** of the
    /// step already in was dropped (the repeat rule is [`Capture::press`]'s).
    Pending,
    /// The sequence is **complete** — a second, *different* step inside the
    /// timeout, or a first step nobody completed when it expired. The value is
    /// the grammar's: [`format_sequence`] spells it and it parses back here.
    Done(Sequence),
}

/// The shared capture machine: **one** recorder for the Keybindings panel's
/// *Record* button and the Settings page's armed shortcut field.
///
/// It is pure over the grammar's own [`Step`] and speaks the grammar's
/// spelling ([`Step::name`], [`format_sequence`]), so every value it produces
/// parses back to the same sequence. The window hands it a step — its one
/// press → step conversion is `emuterra-ui`'s `app::keys::capture_step` —
/// and the deadline arithmetic runs on the **caller's clock**: `now` is an
/// argument, so the timeout is provable without a window and without
/// sleeping.
///
/// ## The rules it owns
///
/// * `Esc` **cancels** and is never recorded; `Enter`, `Tab` and `BackTab`
///   are the surface's and are ignored.
/// * A first step becomes **pending** with a deadline of `timeout`.
/// * A step **equal to the pending first** is the key's auto-repeat: it is
///   dropped, the capture keeps waiting and the deadline is **unchanged**
///   (the capture analysis' F2 — a repeat must not become the chord's second
///   step).
/// * A **different** second step inside the timeout completes the chord.
/// * At the deadline, a step nobody completed becomes the **whole** sequence
///   ([`Capture::expire`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    /// How long the pending first step waits for its second — the schema's
    /// own `keyboard.chord_timeout_ms`, read by the door that arms this.
    timeout: Duration,
    /// The step pressed, and the moment it expires.
    pending: Option<(Step, Instant)>,
}

impl Capture {
    /// A capture armed by the click (or by the row's activation), with
    /// nothing pressed yet.
    pub fn armed(timeout: Duration) -> Self {
        Self {
            timeout,
            pending: None,
        }
    }

    /// The pending first step, with its modifiers — what the field's plate
    /// and the status strip show while a chord waits.
    pub fn pending_step(&self) -> Option<Step> {
        self.pending.map(|(step, _)| step)
    }

    /// A press, as the grammar's step, at the moment `now`.
    pub fn press(&mut self, step: Step, now: Instant) -> Captured {
        if step.key == Key::Named(NamedKey::Escape) {
            self.pending = None;
            return Captured::Cancelled;
        }
        if matches!(
            step.key,
            Key::Named(NamedKey::Enter | NamedKey::Tab | NamedKey::BackTab)
        ) {
            return Captured::Ignored;
        }
        match self.pending {
            None => {
                self.pending = Some((step, now + self.timeout));
                Captured::Pending
            }
            Some((first, _deadline)) => {
                if step == first {
                    // The repeat: drop it and keep the pending step's own
                    // deadline — a press that is still being held down must
                    // not split a chord that was never played.
                    return Captured::Pending;
                }
                self.pending = None;
                Captured::Done(Sequence {
                    steps: vec![first, step],
                })
            }
        }
    }

    /// The moment the pending first step **expires**: a step nobody completed
    /// is the whole sequence, and this is what says so.
    pub fn expire(&mut self, now: Instant) -> Option<Sequence> {
        let (first, deadline) = self.pending?;
        if now < deadline {
            return None;
        }
        self.pending = None;
        Some(Sequence { steps: vec![first] })
    }
}

/// The binding keys the settings file **refused** — the file named a value the
/// schema does not accept, so the schema's own default is in force instead.
///
/// ## Why this is asked of the **warnings** and not of the values
///
/// A refused value is **not** in the settings: the schema kept its default and
/// said so in a warning. The values alone cannot tell a refused key from a key
/// the file never mentioned — both hold the schema's default — and the window
/// has to say *which* key was refused, or the person is left guessing which of
/// their settings was ignored.
///
/// ## Why every warning about a binding key is a refusal
///
/// Every key in this table is a **string with a grammar** (`Spec::grammar`),
/// so the only thing the schema can say about one is that the file's value was
/// not a sequence. The warning names the key, and the needle carries the
/// closing backtick — so a warning about a **longer** key name cannot be read
/// as a warning about a shorter one that ends where the longer begins.
pub fn refused_bindings(settings: &Settings) -> Vec<&'static str> {
    KEYBINDINGS
        .iter()
        .map(|row| row.key)
        .filter(|key| {
            let needle = format!("`{key}`");
            settings.warnings().iter().any(|w| w.contains(&needle))
        })
        .collect()
}

/// The row that holds the sequence of `key`, if there is one.
///
/// The lookup the window's own binding table and the CLI's listing both use,
/// so a key cannot be in the schema and missing from the table.
pub fn action_of_key(key: &str) -> Option<&'static ActionSpec> {
    KEYBINDINGS.iter().find(|a| a.key == key)
}

/// The row of the **action** `action`, if there is one.
///
/// The other direction of [`action_of_key`], and the one the **Keybindings
/// panel** needs: the panel knows an action by its name and has to say
/// which key holds it.
pub fn spec_of_action(action: &str) -> Option<&'static ActionSpec> {
    KEYBINDINGS.iter().find(|a| a.action == action)
}

/// Where a sequence came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The schema's default — nobody wrote it down.
    Default,
    /// The person's own `settings.toml`.
    Settings,
}

impl Source {
    /// The word the CLI prints.
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Default => "default",
            Source::Settings => "settings",
        }
    }
}

/// One row of the listing: an action with the sequence **this person** has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The action's name.
    pub action: &'static str,
    /// The settings key that holds the sequence.
    pub key: &'static str,
    /// The sequence in force — the person's, if they changed it.
    pub sequence: String,
    /// The schema's default for the same key.
    pub default: &'static str,
    /// Where the action fires.
    pub context: Context,
    /// The the design row it implements, if it has one.
    pub plan_row: Option<&'static str>,
    /// Where the sequence came from.
    pub source: Source,
}

/// The table with **this person's** sequences in it.
///
/// `settings_path` is the file the settings were read from: it is what says
/// whether a key was **written down** or is still the schema's default, and
/// `Settings` alone cannot answer that — it holds every key of the schema, so
/// `get` answers "what is the value" and never "did the file say so" (the same
/// reason `settings::file_string` exists).
///
/// `None` for the path means "nothing was written down", which is the truth
/// about a settings file that is not there.
pub fn bindings(settings: &Settings, settings_path: Option<&Path>) -> Vec<Binding> {
    KEYBINDINGS
        .iter()
        .map(|spec| {
            let sequence = settings.str_or_default(spec.key).to_string();
            let source = match settings_path.and_then(|p| crate::settings::file_string(p, spec.key))
            {
                Some(_) => Source::Settings,
                None => Source::Default,
            };
            Binding {
                action: spec.action,
                key: spec.key,
                sequence,
                default: spec_for(spec.key).map(|s| s.default).unwrap_or(""),
                context: spec.context,
                plan_row: spec.plan_row,
                source,
            }
        })
        .collect()
}

/// The action that already holds `sequence` where `action` would fire.
///
/// ## The rule is [`Context::overlaps`], and it is one function
///
/// Two actions may hold the same sequence when their contexts do **not**
/// overlap: a `dialog` and a `pane` are never reachable at the same time, so
/// the same key may mean one thing in the panel and another in the terminal.
/// `global` overlaps everything, so a `global` action's sequence is nobody
/// else's to take.
///
/// The **holder's name** is what comes back, because a refusal that does not
/// say who holds the key is a refusal a person cannot act on: they would have
/// to guess which of the forty-one rows to move.
///
/// `None` when nothing holds the sequence, and `None` when the action holds it
/// **itself** — recording the sequence an action already has is not a
/// conflict, it is a no-op.
pub fn conflicting_owner(
    bindings: &[Binding],
    action: &str,
    sequence: &str,
) -> Option<&'static str> {
    let mine = bindings.iter().find(|b| b.action == action)?;
    bindings
        .iter()
        .find(|other| {
            other.action != action
                && other.context.overlaps(mine.context)
                && other.sequence.eq_ignore_ascii_case(sequence)
        })
        .map(|other| other.action)
}

/// The **chord-prefix** rule, as a pure answer over this table — the rule the
/// window's load applies (`emuterra-ui`'s `Bindings::conflicting_chords`,
/// the capture analysis' F5), so a capture cannot produce a chord the window
/// will refuse, write it, and leave the key inert.
///
/// A **chord whose first step is also another action's whole binding** is
/// refused: the one-press binding would have to wait out the chord timeout
/// before its chord could fire, which makes every other binding unpredictable.
/// `sequence` is the captured sequence, spelled by [`format_sequence`]. The
/// comparison is the grammar's own [`Step`] equality — the same equality the
/// load's binding comparison answers — and it is deliberately **context-free**
/// and **single-step-only**, exactly as the load rule is. Returns the name of
/// the action that holds the prefix, or `None`.
pub fn conflicting_chord_prefix(
    bindings: &[Binding],
    action: &str,
    sequence: &str,
) -> Option<&'static str> {
    let mine = parse_sequence(sequence)?;
    if mine.steps.len() < 2 {
        return None;
    }
    bindings
        .iter()
        .find(|other| {
            other.action != action
                && parse_sequence(&other.sequence)
                    .is_some_and(|s| s.steps.len() == 1 && s.steps[0] == mine.steps[0])
        })
        .map(|other| other.action)
}

/// Every settings key that **is** a binding — the keys of the schema whose
/// name ends in `_key` and whose value is a string.
///
/// This is the rule the table has to agree with, and it is read out of the
/// schema rather than written out: a key added to `SPECS` tomorrow is a
/// binding tomorrow, and a table that missed it would be a table that claims
/// to be complete and is not.
pub fn binding_keys() -> Vec<&'static str> {
    SPECS
        .iter()
        .filter(|s| s.key.ends_with("_key") && s.kind == Kind::Str)
        .map(|s| s.key)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_every_binding_key_of_the_schema() {
        for key in binding_keys() {
            assert!(
                action_of_key(key).is_some(),
                "{key} is a binding key in the schema and is not in the table"
            );
        }
    }

    #[test]
    fn the_table_is_the_fifty_one_keys_of_the_spec() {
        // The command palette added **one** more: fifty-five. *Reload ssh config* is the
        // fifty-sixth. *New window* is the fifty-seventh. A fifty-eighth is a **new**
        // action and belongs to the task that adds it, with this number changed in the
        // same commit. The **sorting** of the file pane is the fifty-eighth. The
        // Commander keys of the Files page are the fifty-ninth to sixty-first. The
        // sidebar browser's six are the sixty-second to sixty-seventh.
        assert_eq!(
            KEYBINDINGS.len(),
            67,
            "the table has {} rows and the schema has {} binding keys",
            KEYBINDINGS.len(),
            binding_keys().len()
        );
    }

    #[test]
    fn global_overlaps_everything_and_a_dialog_does_not_overlap_a_pane() {
        for c in Context::ALL {
            assert!(Context::Global.overlaps(c), "global must overlap {c:?}");
            assert!(c.overlaps(Context::Global), "{c:?} must overlap global");
        }
        assert!(!Context::Dialog.overlaps(Context::Pane));
        assert!(!Context::Pane.overlaps(Context::Dialog));
        assert!(Context::Dialog.overlaps(Context::Dialog));
        assert!(Context::Window.overlaps(Context::Pane));
    }
}
