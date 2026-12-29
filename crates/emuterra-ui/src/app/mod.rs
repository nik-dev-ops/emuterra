//! The window that runs a real shell, and the decisions it makes.
//!
//! ## Why this file exists
//!
//! [`crate::session::Session`] can read a shell and [`crate::window::Window`] can
//! draw a grid, and the two had never been in the same process: the example drew
//! a static `Hello` grid, and the session test drew into an offscreen target. The
//! application is the two wired together, and this is that wiring.
//!
//! ## Why the decisions are functions and not code in the handler
//!
//! An [`winit::application::ApplicationHandler`] needs a running event loop, which
//! needs a display server. Everything that *decides* something — which key quits,
//! which bytes a key produces, how many cells a window holds — does not. So the
//! decisions are plain functions ([`parse_binding`], [`action_for`],
//! [`grid_size`]) that are tested headlessly in `tests/app_keys.rs`, and the
//! handler that calls them holds no logic of its own. The alternative — an event
//! loop in every test — is not available on a machine without a display, which is
//! most CI machines and, as `window.rs` records, this one.

use crate::session::Session;
use crate::session_sheet::SETTINGS_FILE;
use crate::window::Window;

use crate::chrome::{self, ChromeConfig, ChromeState, Layout, StatusStrip, TreeRow};
use crate::keybindings_page::LIST_KEY;
use crate::tile_view::{self, TileLayout, TileView, ViewMode};
use emuterra_session::filter::HostFacts;
use emuterra_session::tr;
use emuterra_termcore::syntax::{HighlightOptions, RowCache, Slot, Span};
use emuterra_termcore::{encode, Key, KeyCode};
use emuterra_termgpu::pipeline::Faces;
use emuterra_termgpu::RenderMetrics;
use std::collections::BTreeMap;
use std::time::Instant;

use std::fmt;

/// What a drag on a table dialog changes.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ModalResize {
    /// The panel's width, from its left or right edge.
    Width {
        left: bool,
        start_x: f32,
        start_w: f32,
    },
    /// One column's width, from its header separator.
    Column {
        index: usize,
        start_x: f32,
        start_w: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsFieldPointer {
    Search,
    Edit(&'static str),
}

#[cfg(test)]
mod popup_help_state_tests {
    use super::*;
    use settings::{write_popup_disclosure_overrides, write_popup_help_overrides};

    #[test]
    fn help_overrides_survive_reopening_the_same_popup_kind() {
        let root = std::env::temp_dir().join(format!("density-help-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temporary profile is created");
        let settings = root.join("settings.toml");
        let mut overrides = BTreeMap::new();
        overrides.insert("connect".to_string(), false);
        write_popup_help_overrides(&settings, &overrides);
        assert_eq!(read_popup_help_overrides(&settings), overrides);
        let _ = std::fs::remove_dir_all(root);
    }

    /// `ui-state.json` also holds `dialog_geometry`; a help write keeps
    /// it and a help read is not confused by it.
    #[test]
    fn help_overrides_and_dialog_geometry_share_ui_state_json() {
        let root = std::env::temp_dir().join(format!("dw-a7-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temporary profile is created");
        let settings = root.join("settings.toml");
        crate::dialog_window::write_dialog_geometry(
            &settings,
            "editor",
            crate::dialog_window::Rect {
                x: 5,
                y: 6,
                w: 700,
                h: 500,
            },
        );
        let mut overrides = BTreeMap::new();
        overrides.insert("connect".to_string(), false);
        write_popup_help_overrides(&settings, &overrides);
        assert_eq!(read_popup_help_overrides(&settings), overrides);
        assert!(crate::dialog_window::read_dialog_geometry(&settings, "editor").is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn disclosure_overrides_survive_reopening_the_same_popup_kind() {
        let root = std::env::temp_dir().join(format!("clarity-disclosure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temporary profile is created");
        let settings = root.join("settings.toml");
        let mut overrides = BTreeMap::new();
        overrides.insert("rotate".to_string(), true);
        write_popup_disclosure_overrides(&settings, &overrides);
        assert_eq!(read_popup_disclosure_overrides(&settings), overrides);
        let _ = std::fs::remove_dir_all(root);
    }
}

/// The application: a window, a shell, and nothing else.
enum PendingJournalAction {
    Resume(emuterra_transfer::journal::JournalTask),
    Cancel(emuterra_transfer::journal::JournalTask),
}

pub struct TerminalApp {
    title: String,
    /// The shell a **local** tab runs.
    ///
    /// The caller that has a `Settings` passes
    /// `crate::session::resolve_local_shell(&settings)`, which reads
    /// `terminal.default_shell` first — the schema's own contract, "empty = $SHELL
    /// / COMSPEC" — and says so when the value cannot be used. A caller without one
    /// gets the environment's shell, which is what `with_session` and `new` default
    /// to.
    ///
    /// ## Why there is **one** field and not two
    ///
    /// There used to be a `shell` for the window's **first** pane and a
    /// `local_shell` for every pane after it, and the two were set from different
    /// places — so the first tab of a window could run one shell and the second
    /// another, and neither was the one `terminal.default_shell` names. A tab is a
    /// tab: the shell is **one** fact about the window, and one field is the only
    /// way it can stay one fact.
    ///
    /// It used to be a hard-coded `/bin/sh` inside `Session::spawn_local`, and on
    /// Windows **every local tab failed** — 68 failing tests across six suites, and
    /// a feature that did not work on the platform.
    ///
    /// ## Why the field is a **plan** and not a program
    ///
    /// The program is not the whole of "how the local shell starts": the **shell
    /// integration** is the arguments and the environment the shell is started with
    /// (`--rcfile`, `ZDOTDIR`, `--init-command`). The window's **first** pane was
    /// started with the whole plan — the window's own `main` resolves it — and
    /// every pane **after** it was started with the program **alone**, so the
    /// prompt marks (OSC 133), the prompt jump list and `F3` were blind in every
    /// pane but the first.
    ///
    /// The plan is **one** fact, so it is **one** field: a program and a plan in
    /// two fields are two facts that can disagree, and the disagreement is
    /// exactly the defect this field now closes.
    pub local_shell_plan: crate::session::ShellPlan,
    /// The OS shell choices offered for the next local tab.
    pub local_shell_choices: Vec<crate::session::LocalShellChoice>,
    /// Selected option and list-open state for the tab-strip selector.
    pub local_shell_choice_selected: usize,
    pub local_shell_choice_open: bool,

    /// The configuration every session this window opens is built with.
    ///
    /// The scrollback limit and the bound on one escape sequence
    /// (`terminal.max_sequence_len`), which was a key in the schema that
    /// **nothing read** until the parser stopped using a constant. The value
    /// is read by the caller that owns the settings and handed over, for the
    /// reason every other value is handed over.
    pub terminal_config: emuterra_termcore::TerminalConfig,

    pub metrics: RenderMetrics,
    /// The four faces the renderer draws with. The terminal's are
    /// monospaced and the chrome's are not, and both are resolved from the
    /// schema by `main.rs` — the application owns no defaults.
    faces: Faces,
    /// The installed font families for the Settings font selects, read on a
    /// worker thread the first time a select opens (never at start-up).
    font_families: crate::fonts::LazyFamilies,
    /// The close-the-window binding, from `terminal.quit_key`.
    bindings: Bindings,
    /// The frame cap, from `terminal.max_fps`.
    max_fps: u16,
    window: Option<Window>,
    /// Every open **session tab**. Each is a **tree** of panes, and the tab strip
    /// shows **one entry per tab** — the focused pane's title, with a count of the
    /// panes behind it.
    ///
    /// The panes themselves live in [`Self::panes`], and a tab names them by their
    /// identity: the tree's leaves are [`crate::pane_tree::PaneId`]s and the window
    /// keeps the pane behind each one.
    tabs: Vec<Tab>,
    /// Recent closed session tabs, held only while this window remains alive.
    closed_tabs: tabs::ClosedTabHistory<tabs::ClosedTabSnapshot>,
    /// The allocator of pane identities — never reused in a process.
    pane_ids: crate::pane_tree::PaneIds,
    /// The **tabs' identities** — the numbers the IPC names a tab by.
    tab_ids: crate::tabs::TabIds,
    /// What the IPC asked for the tabs that are **not open yet**.
    ///
    /// A layout or a title named by an `OpenTab` belongs to the **new tab**,
    /// and the new tab does not exist yet when the request is carried out:
    /// the connection is **started** there and the tab is there when the
    /// connection is **made**. So the request waits here — with the name of
    /// the host it belongs to — and is applied to the tab that opens for it.
    ///
    /// Without this the layout and the title would be applied to the tab that
    /// is **active** at that moment, which is the tab of the pane the
    /// keyboard was in — the wrong tab, and a silent one.
    pending_ipc_tabs: Vec<PendingTab>,
    /// Pending MCP waits (`WaitOutput`, later `RunInSession`), answered from
    /// the tick so the frame loop never sleeps for output.
    mcp_waits: Vec<ipc::PendingMcpWait>,
    /// What a pane's output was before the last input a client sent, by pane
    /// id: its lines and its row count. The next `WaitOutput` takes it.
    mcp_input_marks: std::collections::HashMap<u64, (Vec<String>, usize)>,
    /// The MCP tool calls of this window: the tab badge, the status strip and
    /// the last 200 calls.
    mcp_activity: crate::mcp_activity::ActivityLog,
    /// Sessions being connected: the name and the moment the open was
    /// requested (the click handler and the IPC `OpenTab` both reach
    /// `start_connecting_target`). Consumed when the session arrives.
    prompt_pending: Vec<(String, std::time::Instant)>,
    /// The targets of the connects that are running, by the name their answer
    /// comes back under — the pane that opens (or fails) carries its target.
    pending_targets: Vec<(String, crate::connect::ConnectTarget)>,
    /// `(connect target name, title)` of the connects whose **title** is not the
    /// target's name: a renamed alias-only bookmark dials its alias and is titled
    /// by the bookmark.
    pending_titles: Vec<(String, String)>,
    /// A user-selected journal action waiting for its host session to connect.
    pending_journal_action: Option<PendingJournalAction>,
    /// The finished "prompt visible" measurements, in the order they
    /// completed (see [`crate::prompt_watch`]); written into the metrics report.
    prompt_events: Vec<(String, crate::prompt_watch::PromptTimes)>,
    /// The request about a **pane** this window wants the process to carry
    /// out.
    ///
    /// A **request and not the move itself**, because a window may only be
    /// created from a running loop and the **router** is what holds the
    /// windows: the window asks, and the router does (see
    /// [`crate::windows::Windows::serve_pane_requests`]).
    pending_pane_request: Option<crate::windows::PaneRequest<winit::window::WindowId>>,
    /// The process's **other** windows, by their title.
    ///
    /// A **shared list** and not a call into the router: the window that
    /// offers *Move to window…* is a window, and a window cannot reach out of
    /// the router that holds it.
    window_registry: Option<crate::windows::WindowRegistry>,
    /// This window's own id — the entry of the registry that is **this**
    /// window, and the one *Move to window…* leaves out.
    window_id: Option<winit::window::WindowId>,
    /// The windows the **Move to window…** panel offers, by their id.
    ///
    /// The panel draws the **titles**; the window needs the **ids**, and the
    /// two are kept apart so that a window that closed between the panel
    /// opening and the choice being made cannot be moved into.
    move_targets: Vec<Option<winit::window::WindowId>>,
    /// The names the **split → Bookmark…** picker lists, by list index.
    split_bookmarks: Vec<String>,
    /// The host the **next** split connects its new pane to — set by the picker
    /// and consumed by [`TerminalApp::split_pane`], so it never outlives one cut.
    split_bookmark: Option<String>,
    /// The close question was answered with *Close*.
    ///
    /// A **flag and not an action**, because the answer arrives inside the
    /// panel's own key handling and the window's fate is decided by the
    /// caller of that handling.
    close_confirmed: bool,
    /// What the close question that is open (or was last answered) is about:
    /// this window, the whole program, or one tab.
    close_scope: CloseScope,
    /// The quit was **confirmed** — the one `Action::Quit` that follows is
    /// the answer and must not ask again.
    quit_confirmed: bool,
    /// The layout file was written for the last time, at the close: the
    /// tabs are torn down after it, and a later write would be a write of
    /// an empty window.
    layout_frozen: bool,
    /// Whether a window with **sessions** asks before it closes
    /// (`general.confirm_close_with_sessions`).
    ///
    /// **Handed over** by the caller (`main.rs`), because the window owns no
    /// settings.
    confirm_close_with_sessions: bool,
    /// The layout file's facts.
    ///
    /// **Handed over** by the caller (`main.rs`), because the window owns no
    /// settings and no paths: the schema's values and the path of the file
    /// are resolved once, at the start, and handed over.
    layout_config: crate::layout::LayoutConfig,
    /// When the layout file is due.
    layout_debounce: crate::layout::Debounce,
    /// The sink the layout file is written through — `None` for a window that
    /// has no layout file to write.
    layout_sink: Option<crate::layout::LayoutSink>,
    /// The panes that are **waiting for a session**.
    ///
    /// A restored host pane comes back as a placeholder, and the session that
    /// answers it fills **that** pane and not a new tab — so the window has to
    /// remember which pane is waiting for which host.
    ///
    /// The pane is named by its **identity** ([`crate::pane_tree::PaneId`]) and
    /// never by its index: a pane that is closed while its connect is in flight
    /// shifts every pane above it down, and an index that outlives the pane it
    /// named points at another terminal — or past the end. A pane that is gone
    /// when the answer arrives means the answer is **dropped**.
    pending_placeholders: Vec<(String, crate::pane_tree::PaneId)>,
    /// Every open **pane**, in the order they were opened.
    ///
    /// **One list for the whole window**, and not one per tab: a pane is a session
    /// with a scrollback and a grid, and the panes of every tab live side by side
    /// here. Which tab a pane belongs to is the **tab's** answer (its tree holds
    /// the pane's identity), so this list never has to be renumbered when a tab
    /// closes.
    panes: Vec<Pane>,
    /// Which **tab** takes the keyboard, as an index into
    /// [`crate::tabs::tab_list`].
    ///
    /// ## Why this is not the pane index any more
    ///
    /// Until the Home tab the two were the same number and one field could be both. The
    /// Home tab owns **no session**, so from the first tab down they part company: with
    /// one pane open, tab 0 is Home and tab 1 is pane 0. Reading a pane with this field
    /// is the defect this change exists to end, so every pane is reached through
    /// [`TerminalApp::active_index`] — which asks the tab what it is.
    active_tab: usize,
    /// The tab the **cursor** is on while the tab strip has the keyboard.
    ///
    /// `Some(index into the strip)` and not a second `active_tab`: `Left`/`Right`
    /// **move** and `Enter` **activates**, so the two are different facts and a
    /// strip that showed a tab on every arrow press would have no key left that
    /// means *show*. `None` whenever the strip does not have the keyboard, which is
    /// what `chrome::ChromeState::focused_tab` is built from — one fact, not two.
    tab_cursor: Option<usize>,
    /// The side tab the **cursor** is on while the side tabs have the keyboard:
    /// an index into [`chrome::SIDE_TABS`]. Its own fact, as the tab strip's
    /// cursor is: `Enter` selects, the arrows only look.
    side_tab_cursor: usize,
    /// Where the **keyboard** is inside the **side panel**.
    ///
    /// The panel's own fact, as the tree's selection is the tree's: the region
    /// the keyboard is in, the row it is on and the button it is on. It means
    /// something only while [`Focus::Panel`] has the keyboard — the panel's
    /// **focus ring** is drawn from it, and a ring drawn while the keys go
    /// somewhere else is a lie.
    panel_cursor: chrome::PanelKeyboard,
    /// The panel was entered before it had rows: they take the keyboard when
    /// they arrive.
    panel_awaits_rows: bool,
    /// Opens a session by name, on a worker thread. `None` means the application has
    /// not been told how, and clicking a row does nothing but say so.
    connector: Option<Connector>,
    /// Whether the open host-key dialog shows its details (the raw forms).
    prompt_details: bool,
    /// The process's password cache, so a closed tab can **release** the
    /// credential its session authenticated with (it is pinned to the tab by
    /// the connector, zeroized here; used on reconnect). `None` in a window
    /// with no password cache.
    credential_cache: Option<std::sync::Arc<emuterra_core::password::SessionCache>>,
    /// Where a finished connection arrives, with the **reason** it failed.
    opened: Option<std::sync::mpsc::Receiver<(String, Result<Session, String>)>>,
    /// The other end, kept so a click can spawn a worker.
    opening: Option<std::sync::mpsc::Sender<(String, Result<Session, String>)>>,
    /// The two ends of the prompt bridge, **together**.
    ///
    /// One channel per window, created by [`TerminalApp::on_open_session`], and a
    /// tuple rather than two `Option` fields because the two halves are useless
    /// apart: a bridge whose inbox was dropped answers `Cancelled` to everything, and
    /// an inbox with no bridge has nobody to ask it. A window with no connector has
    /// neither, and `None` says so in one place instead of in two that can disagree.
    prompts: Option<(crate::prompt::PromptBridge, crate::prompt::PromptInbox)>,
    /// The question the open prompt panel is asking, and the id its answer belongs
    /// to.
    ///
    /// **Held here and not re-read from the inbox**, because
    /// [`crate::prompt::PromptInbox::poll`] hands the question over **once** — the
    /// window has to keep it to know what a finished panel's answer means, and the
    /// mapping in [`crate::prompt::prompt_reply`] needs the question's *kind*, not
    /// just the button that was pressed. At most one, because the window shows one
    /// panel at a time and the rest wait in the inbox.
    prompt_open: Option<(crate::prompt::PromptId, crate::prompt::PromptRequest)>,
    /// The panel under the open question, when its own work asked it.
    parked: Option<Box<prompt::ParkedPanel>>,
    /// A caller that wants to be told what the window is showing, after every
    /// frame.
    ///
    /// **It exists because the state a person sees is not otherwise reachable
    /// from outside the loop.** The event loop owns the application while it
    /// runs, so a front-end that embeds the window has no way to ask "is a
    /// panel open?".
    ///
    /// It is called with `&TerminalApp` after every tick, and it must not
    /// block: it is on the frame's path.
    observer: Option<Observer>,
    /// The **display-scale capture**: the window told
    /// that its monitor changed, so the layout can be proved at 96, 144 and
    /// 192 dpi without a second display.
    ///
    /// It is a **capture flag and not a product one** — `None` in a person's
    /// window, which then reads no file and pays nothing on a frame.
    dpi_capture: Option<crate::capture_dpi::DpiCapture>,
    /// What the status strip says while a connection is in flight or has failed.
    /// The status strip's message, and the only place a result is reported.
    ///
    /// `pub` and not read through a getter, because **the tests assert on it**: every
    /// "said so" in this project is an assertion about this string, and a private field would
    /// mean a getter whose only callers are tests — the same field with a longer name.
    pub note: String,
    /// The opening notice is retained for Details but omitted from the quiet status line.
    opening_note: Option<String>,
    /// The **renderer’s** own sentence, when the window's GPU surface could not
    /// present and the CPU drew the window instead.
    ///
    /// ## Why the strip does **not** carry it
    ///
    /// A fallback is a fact worth saying **once**: the sentence stayed on the
    /// status strip for the whole session, and a strip that repeats one fact
    /// forever is a strip nobody reads. So the window says it as a **notice**
    /// (a fact with a lifetime), keeps the full sentence — with the driver's
    /// own detail — on the **Diagnostics** page, and leaves the strip free.
    ///
    /// `None` when the GPU path drew the window, which is the ordinary case.
    pub renderer_fallback: Option<String>,
    /// The **fault** the settings file caused: a binding the schema refused.
    ///
    /// ## Why the window carries it
    ///
    /// A refused value leaves **no trace in the values** — the settings hold
    /// the schema's default for a refused key exactly as they hold it for a key
    /// the file never mentioned. So a person whose `Ctrl+Shift+V` was ignored
    /// would have no way to tell which of their settings was dropped, and the
    /// status strip is the one place in the window that says what happened.
    ///
    /// `None` for the ordinary case — a settings file with nothing refused in
    /// it.
    pub binding_fault: Option<String>,
    /// The notes the strip has **said**, kept after the strip has forgotten
    /// them.
    ///
    /// The strip is one line and it says a **summary**; a note that has
    /// expired — a refused connection, a keychain that is not running — would
    /// otherwise be gone for good. This is where the **whole** sentence waits
    /// for the **Details** cell to open it.
    ///
    /// It holds the last twenty, and it is the only place a note's full text
    /// survives: a note is said once and then may be gone.
    pub status_log: crate::status_details::StatusLog,

    /// A note that **goes away by itself**, and when it does.
    ///
    /// `None` for every note a person needs until the next thing happens — a connection
    /// that failed, a setting that could not be written — and `Some((text, deadline))` for the
    /// ones that only need saying once, such as the size a zoom reached.
    ///
    /// The **text travels with the deadline** on purpose: a note that has been replaced by
    /// another one must show, and a deadline left over from text that is no longer on the bar
    /// must not hide what replaced it. [`shown_note_at`] is the whole rule.
    note_expiry: Option<(String, std::time::Instant)>,
    /// The **catalogue's** own gap, said once.
    ///
    /// A key that **no** catalogue has is drawn as the key itself, and the
    /// guide promises that the program **says so**, naming the key — so a
    /// missing translation is a fact a person can act on and not a silent
    /// change of language. This field holds the sentence that was said, so
    /// the strip says it **once** and does not take a note away from the
    /// work that follows it.
    ///
    /// `None` until the catalogue has a gap: the common case, and the one the
    /// strip stays quiet in.
    language_note: Option<String>,
    /// When the current note text was first drawn: a note nobody gave an
    /// explicit lifetime still fades after [`NOTE_FADE`], so "search closed" does not
    /// stay on the strip for the rest of the session.
    note_seen: std::cell::RefCell<Option<(String, std::time::Instant)>>,
    /// The last long note the details kept (see [`TerminalApp::keep_long_note`]).
    note_kept: String,

    /// How long a transient note stays, from `ui.note_ms` — handed over by the caller,
    /// because the application owns no settings.
    note_ms: u64,
    /// The grid size the session is currently at, so a resize event that does
    /// not change the cell count does not ask the child for a `SIGWINCH`.
    ///
    /// **One entry per pane**, and that is the whole reason it stopped being a single
    /// pair: a split gives two panes **different** sizes, so a window with one number
    /// would resize whichever pane it looked at last and leave the other wrapping its
    /// output at the old width — which is the defect `tests/panes.rs` already found
    /// for background tabs, one level over.
    ///
    /// Empty means "nothing has been sized yet", which is what makes a new pane or a
    /// closed one resize on the next frame rather than waiting for the window to move.
    applied: Vec<(u16, u16)>,
    applied_pixels: Vec<(u32, u32)>,

    /// The modifiers currently held, from `ModifiersChanged`.
    ///
    /// winit does not put them on the key event, so this is the only place the
    /// window can learn them.
    mods: winit::keyboard::ModifiersState,
    /// Whether a keystroke that reaches the shell brings the view home.
    ///
    /// A field rather than a read of the schema because the window owns no settings: `main.rs`
    /// reads the key and hands it over, and the value here is the schema's own default rather
    /// than a second copy of it.
    scroll_on_keystroke: bool,
    /// The clock `terminal.scrollbar_fade_ms` counts from.
    ///
    /// **`None` until the first scroll gesture**, and the distinction is the whole point: a
    /// clock started at construction reads "0 ms ago" for the first second and a half, so the
    /// auto bar would flash over the margin of a window nobody has scrolled and would then
    /// fade — a stripe that appears and disappears by itself on start-up, which is the one
    /// behaviour `auto` exists to avoid. `scroll_elapsed_ms` answers "forever" for `None`.
    last_scroll: Option<Instant>,

    /// Whether the terminal's scrollbar was drawn at the last frame.
    ///
    /// The remembered answer that turns the fade into **one** frame rather than a stream:
    /// [`Self::scrollbar_fade_due`] compares against it and reports a change, and the
    /// caret's `cursor_lit` is the same arrangement for the same reason.
    scrollbar_shown: bool,

    /// What new output does to a viewport that is scrolled back.
    /// [`emuterra_termcore::OutputScroll::Hold`] is the shipped default, which is what that
    /// key's `false` says.
    ///
    /// Held on the **window** and pushed down to every pane's grid, because a grid is per
    /// session and the setting is the person's, not the session's: two panes must not disagree
    /// about whether output drags a reader.
    scroll_on_output: emuterra_termcore::OutputScroll,
    /// Frames still to draw before the surface is read back, when the
    /// application was asked to prove itself (`--verify`).
    verify_frames: Option<u32>,
    /// The sidebar filter's text, and whether it currently has the keyboard.
    ///
    /// A `Field` and not a `String`: a filter box a person types a host name
    /// into needs a caret, arrow keys and `Backspace`, and reimplementing those
    /// on a `String` is exactly what `field.rs` exists to stop.
    filter: crate::field::Field,
    /// Click streak for the **sidebar filter**'s double and triple clicks.
    filter_pointer_click: crate::field::ClickStreak,
    filter_open: bool,
    /// The hosts' **facts**, for the filter's field prefixes.
    ///
    /// `user:`, `group:`, `port:` and `host:` are matched against the
    /// **resolved** values — the ones `emt show` prints — and the window
    /// does not have them: it has the tree's rows, and a row says only its
    /// label. So the caller that read the hosts hands them over, the same way
    /// it hands over the shell and the palette.
    ///
    /// Empty for a window built without them, and a query that asks about the
    /// user then matches nothing — which is the honest answer for a window
    /// that does not know the users.
    host_facts: Vec<emuterra_session::filter::HostFacts>,
    /// How the filter matches: a **subsequence** or a **substring**.
    ///
    /// `ui.sidebar_filter_mode` read by the caller that has the settings, for
    /// the reason every other setting is handed over.
    filter_mode: emuterra_session::filter::FilterMode,
    /// The filtered tree, or `None` when no filter is on.
    ///
    /// An `Option` and not an empty `Vec`, because "no filter" and "a filter that
    /// matched nothing" are different states and both have to be drawable: one
    /// shows the sidebar, the other shows the sidebar saying so.
    filtered_rows: Option<Vec<TreeRow>>,
    /// What the search says about its rows (the matched part, the folder suffix) and
    /// whether it offers *Connect to …* as the list's first row.
    search_view: crate::sidebar_filter::SearchView,
    /// What is wrong with `bookmarks.toml`, when the file is there and cannot be read.
    bookmarks_damage: Option<emuterra_session::bookmarks::BookmarkDamage>,
    /// The Sessions tab's empty state for that damage (the file, the error, the backup).
    bookmarks_empty: Option<chrome::EmptyState>,
    /// The design's scrollback search: the field, whether it has the keyboard, and what
    /// the last search found.
    ///
    /// ## The field, the engine, the matches and the position
    ///
    /// The **field** survives a search (`Esc` clears it) so a person can re-run the same
    /// needle; the **matches** do not (they are places in the text, and a place whose
    /// line is gone is dropped rather than left marking the wrong row); the **which
    /// one** is a position in that list rather than a place, so `Enter` can advance and
    /// wrap without re-scanning.
    ///
    /// ## `search_matches` is newest-first
    ///
    /// Because that is the order the **engine** walks the text in, and re-sorting a list
    /// to walk it forwards would be a second answer to "what order are the matches in".
    ///
    /// ## The engine is **its own field**
    ///
    /// A search reads the history in **slices** — one block per frame — so it cannot be
    /// a local variable of the call that started it: the search has to survive the frame
    /// that started it, and the field is what survives.
    search: crate::field::Field,
    /// Click streak for the **scrollback search's** needle — its double and
    /// triple clicks.
    search_pointer_click: crate::field::ClickStreak,
    search_open: bool,
    /// The engine, while the search is still reading.
    ///
    /// `None` when there is no search, and `None` again when the search is over — the
    /// matches it found stay, and the engine itself is not needed any more.
    searcher: Option<emuterra_termcore::search::Searcher>,
    /// The matches found so far, **newest first**.
    ///
    /// A place in the text and not an index: the places name their lines by the
    /// **stable id**, so a match stays on its text while the history is trimmed,
    /// and a match whose line is gone is **dropped**.
    search_matches: Vec<emuterra_termcore::search::Match>,
    /// Which of [`Self::search_matches`] the view is on, and **what was searched**.
    ///
    /// The needle travels with the position because "advance to the next match" is only
    /// the same question twice if the question was the same: a person who edited the
    /// field and pressed `Enter` is asking again, not asking for the next one of the
    /// last search.
    search_at: Option<(String, usize)>,
    /// How many rows the search has read.
    ///
    /// The engine's own counter, kept beside it because the engine is gone when the
    /// search is over — and the number is what says "the search read this much of the
    /// history", which is the claim a person makes about a slow search.
    search_rows_read: usize,
    /// The oldest line the terminal had when the matches were last pruned.
    ///
    /// The pruning is **by the change of this number**: a line can only go away when the
    /// history is trimmed or cleared, and both move the oldest line's id. So the matches
    /// are checked when that number moves and not on every frame.
    search_pruned_at: u64,
    /// The panel over the window — Help or About — or `None`.
    ///
    /// A second, thinner representation beside it would be a second set of answers to the
    /// same question.
    modal: Option<crate::modal::Modal>,
    /// The keyboard region that opened the current sheet, restored when it closes.
    modal_return_focus: Option<Focus>,
    /// Per-popup-kind overrides for help visibility, stored in the UI state file.
    popup_help_overrides: BTreeMap<String, bool>,
    /// Per-popup disclosure expansion overrides, stored in the UI state file.
    popup_disclosure_overrides: BTreeMap<String, bool>,
    /// How the open panel is **shown**.
    ///
    /// ## Why the container is a field and not a second slot
    ///
    /// Because the panel's **content** is one model — the rows, the focus, the
    /// selection — and a migration is a change of **container**, never of
    /// **behaviour**. A second slot would be a second copy
    /// of that model, and the two would drift apart: the same form in a sheet
    /// and in a page would answer different things.
    ///
    /// The two containers are a **sheet** and a **page** (drawn in the band,
    /// over the terminal, which keeps running).
    panel_container: PanelContainer,
    /// How far the open panel is scrolled — a row index into its own `rows`.
    ///
    /// **Beside** the panel rather than inside it, and deliberately: The two panels this
    /// phase builds are read-only, so nothing but the window and the wheel ever move it.
    modal_scroll: usize,
    /// The icon the open panel's title carries — `help` or `packages`.
    ///
    /// **Beside** the panel and not inside it.
    modal_icon: crate::icons::IconId,
    /// Dialog windows are on for this window (the setting, resolved).
    dialog_windows: bool,
    /// A dialog window shows the open panel.
    dialog_open: bool,
    /// The requests for the router, until it takes them.
    dialog_requests: Vec<crate::dialog_link::DialogRequest>,
    /// The snapshot the dialog window was last given: a change is an
    /// `Update` only when the panel differs from it.
    dialog_last: Option<crate::dialog_link::DialogView>,
    /// The open dialog window's client band and its chrome configuration at its
    /// own scale (from `DialogInput::Resize`): the geometry a click, a scroll and
    /// a reveal are resolved in while a dialog window shows the panel.
    dialog_geom: Option<(chrome::Band, ChromeConfig)>,
    /// Where a drag put the open panel, or `None` for **centred**.
    ///
    /// ## `None` is the whole of "every open centres the panel"
    ///
    /// [`Self::open_modal`] sets it to `None`, so a newly opened panel is centred and
    /// nothing else has to remember that rule. A drag sets `Some`; a resize clamps it;
    /// the next open throws it away.
    ///
    /// **It is never persisted.** There is no settings key for a modal's position and
    /// nothing here writes `settings.toml`. The type is `Option<(f32, f32)>` and not a
    /// field of [`crate::modal::Modal`] because `Modal` is `Eq`, holds the panel's
    /// contents, and has no floats.
    modal_origin: Option<(f32, f32)>,
    /// The drag in progress, or `None` when the panel is not being moved.
    ///
    /// It holds the pointer's **grab offset** rather than "a drag started": the panel
    /// moves by the distance the pointer moved, and a drag that re-centred itself on
    /// the pointer would jump under the hand at the press.
    modal_drag: Option<crate::modal_position::DragState>,
    /// A table dialog's edge or column separator being dragged.
    modal_resize: Option<ModalResize>,
    /// The **updater's** state.
    ///
    /// **One field** and not three: what the panel shows, the worker that is
    /// checking and the version that waits for a confirmation are one thing —
    /// what the updater knows. A window that held them apart could show a
    /// panel about a check that finished three frames ago.
    ///
    /// `None` means the updater's panel is not open and nothing is being
    /// checked.
    update: Option<crate::update_panel::UpdateState>,

    /// The browser's **sudo** open that is running on its worker; `None` when
    /// nothing is being opened.
    sudo_opening: Option<files::SudoOpening>,

    /// The window's **scheduled** update check.
    ///
    /// The field above is the updater *as a dialog* — it is there while the
    /// person is looking at it. This one is the updater *as a habit*: the window
    /// asks on its own once `update.check_interval_h` has passed since the last
    /// ask, on the start and then every interval, and keeps the moment of its
    /// attempt in a file so that the next run knows the last one happened.
    ///
    /// `None` is a window that **never asks on its own**: the scheduler exists
    /// only once `main.rs` has handed over the file its attempts are remembered
    /// in ([`Self::with_update_check_file`]). A capture and a unit test's window
    /// have no such file, and a window that cannot remember a check does not
    /// make one — the safe direction for a request the person did not ask for.
    update_schedule: Option<crate::update_schedule::Scheduler>,

    /// The door a scheduled check goes out through.
    ///
    /// `None` is the product's own: [`crate::update_panel::spawn_check`], the
    /// real fetch on a worker thread. A proof sets it, for the same reason a
    /// proof sets the file picker: the flow is then proved without a server
    /// behind it, and the count of the requests is the answer of the test.
    update_starter: Option<crate::update_schedule::Starter>,
    /// The crash report the panel shows, while it is open.
    crash: Option<crate::crash_panel::CrashPanel>,
    /// The optional Home guide. Its pending steps are resolved by the
    /// caller; this value holds only the visible, transient strip state.
    onboarding: crate::onboarding::Onboarding,
    /// The settings **image** this window shows, and the values it writes.
    ///
    /// ## Where it came from, and why it is the window's
    ///
    /// It was the retired Settings panel's: the panel kept a `SettingsDialog` holding
    /// the image, and the page asked the panel for it. The panel is gone, so the
    /// image is the **window's** — one image, and the page's rows
    /// ([`crate::settings_page::SettingsPage::rows`]), its writer
    /// ([`Self::write_settings_page`]) and the status strip all read it. A second
    /// image beside it would let the page show a value the file does not hold.
    ///
    /// ## The caller resolves it, exactly like every other setting
    ///
    /// The file's **path** is [`Self::settings_path`].
    settings: emuterra_session::Settings,
    /// The Settings **page**'s model: its category, its pending values, its row
    /// messages and its scroll.
    ///
    /// ## Why the app holds it, and why there is one
    ///
    /// Because the page is a **singleton** in this window — one Settings tab, like
    /// Home — so its model belongs to the window and not to a tab.
    ///
    /// ## Where the image and the path live
    ///
    /// In [`Self::settings`] and [`Self::settings_path`]. The page keeps **no copy
    /// of the file**: its rows are [`crate::settings_page::SettingsPage::rows`]
    /// over that image, and its commits write that path through
    /// `Settings::update_many`.
    settings_page: crate::settings_page::SettingsPage,
    /// Whether the page's **tab** is in the strip.
    ///
    /// ## Why a flag beside the model and not in it
    ///
    /// Because the model outlives the tab: the page's pending values **survive** the
    /// trip when its tab is closed, so closing the tab must not throw
    /// the transaction away. The flag is the page's *presence*, the model is the
    /// page, and the day they were one field a closed tab would silently Cancel.
    ///
    /// One window holds **one** page: a second *Settings* click
    /// focuses the tab that is already there.
    settings_tab: bool,
    /// The pane the terminal behind the page is.
    ///
    /// ## Why the page remembers it
    ///
    /// Because the page is a tab that owns **no** session, and the terminal behind it
    /// must keep running **and** keep taking the keys the page does not want: a
    /// letter typed with the page open is the shell's, so "which shell" needs an
    /// answer while no session tab is showing. It is a **pane identity** and not an
    /// index, because a tab closed while the page is open renumbers the indices and
    /// the identity does not move.
    ///
    /// `None` in a window that had no session when the page opened, which is the
    /// honest answer: there is nothing behind the page, and a key goes nowhere.
    settings_behind: Option<crate::pane_tree::PaneId>,
    /// The **form page's** terminal — the pane behind the page that is
    /// showing.
    ///
    /// The same rule the other pages keep, and for the same reason: the page
    /// is a tab that owns **no** session, and the terminal behind it must
    /// keep running **and** keep taking the keys the page does not want. It is
    /// a **pane identity** and not an index, because a tab closed while the
    /// page is open renumbers the indices and the identity does not move.
    ///
    /// It is set **every** time the page opens — the form page is a panel
    /// that is opened again and again, and each opening is a new page over
    /// whatever pane the person was looking at then.
    form_behind: Option<crate::pane_tree::PaneId>,
    /// The tab that was showing when the form page opened, so closing the form
    /// (Add, Cancel) goes **back** to it and not to whichever page happens to
    /// be its neighbour in the strip.
    form_return_tab: Option<usize>,
    /// What every **answered** panel did, waiting for whoever opened it.
    ///
    /// ## Why a queue and not a return value
    ///
    /// Because a panel is closed by a **key or a click handled deep in the event loop**,
    /// and the thing that wants the answer is a connect worker several frames away. A
    /// return value would have to travel up through `press`/`click_at` and would be
    /// dropped by every caller that did not happen to be listening — which is how the
    /// submitted values of every panel before this one were dropped on the floor
    /// (`modal_press` called `close_modal()` and threw the values away).
    ///
    /// **Only [`crate::modal::ModalPurpose::Prompt`] results are queued.** An `Info`
    /// panel has nobody waiting. Which question a panel answers is a property of *what
    /// the panel is for*, which is why the purpose is a field of the panel rather than a
    /// flag beside it — the flag is what this replaced, and it was a flag left `true`
    /// after a form closed that made the next panel answer the wrong question.
    modal_results: Vec<(crate::modal::ModalPurpose, crate::modal::ModalResult)>,
    /// The **host panel**, when it is open.
    ///
    /// The state of the panel is **here** and not in the `Modal`, because the
    /// modal is a drawing: the reveal's length, the copy's lifetime and the
    /// form that changes a password are three rules, and they live in
    /// [`crate::host_details_dialog::HostPanel`] where a test can reach them.
    host_panel: Option<crate::host_details_dialog::HostPanel>,
    /// The **session sheet**, when it is open.
    ///
    /// The sheet is opened **with** the host panel — [`Self::open_host_details`]
    /// builds both — and goes with the panel in [`Self::close_modal`]: the form's
    /// uncommitted edits belong to the form, and a sheet a panel left behind would
    /// answer for a host the person is not looking at any more.
    session_sheet: Option<crate::session_sheet::SessionSheet>,
    /// The **draft** of the open **syntax editor** — all three sections at
    /// once.
    ///
    /// It is opened with the panel by [`Self::open_syntax_editor`] and goes
    /// with it in [`Self::close_modal`], the same rule the session sheet
    /// follows: the form's uncommitted edits belong to the form, and a draft
    /// a panel left behind would answer for a slot the person is not editing
    /// any more.
    syntax_editor: Option<crate::syntax_editor::Draft>,
    /// Where the host panel gets its facts from.
    ///
    /// `None` until a caller hands it over — the window owns no files and no
    /// store of its own, and a panel that could not be opened would say
    /// "nothing is known about this host" rather than nothing at all.
    host_source: Option<crate::host_details_dialog::HostSource>,
    /// The **Hosts page**, when its tab is open.
    ///
    /// The same arrangement as the host panel: the rules live in
    /// [`crate::hosts_page`] where a test can reach them, and the window
    /// holds the state.
    ///
    /// The host **manager** was a modal sheet; the page is a tab in the strip,
    /// drawn over the terminal.
    hosts_page: Option<crate::hosts_page::HostsPage>,
    /// The pane the **Hosts page** was opened over.
    ///
    /// The page's tab owns **no session**, so the terminal behind it does —
    /// and this is the pane it was.
    hosts_behind: Option<crate::pane_tree::PaneId>,
    /// The pane the **Keybindings page** was opened over.
    ///
    /// The page's tab owns **no session**, so the terminal behind it does —
    /// and this is the pane it was.
    keybindings_behind: Option<crate::pane_tree::PaneId>,
    /// The **import checklist**, when it is open.
    import_list: Option<crate::import_dialog::ImportDialog>,
    /// The **binding** whose reset is waiting for its answer.
    ///
    /// The *Reset* button of the **Keybindings page** asks first, and this is
    /// the action the question is about.
    pending_keybinding_reset: Option<String>,
    /// The first question of the batch the **conflict dialog** is about.
    conflict_dialog: Option<u64>,
    /// Whether a Files page pane has been engaged by the person (type-to-jump).
    files_engaged: bool,
    /// Batches whose dialog was dismissed: their rows keep the inline answers.
    conflict_dismissed: Vec<u64>,
    /// The transfer waiting for the confirmation form's answer.
    transfer_confirm: Option<files::PendingConfirm>,
    /// The moves whose originals are removed after the copies.
    move_batches: Vec<files::MoveBatch>,
    /// The move being queued: whether its originals are local, and its
    /// connection.
    pending_move: Option<(bool, Option<files::edit::Connection>)>,
    /// The connection each row that asks a conflict question was queued over.
    question_connections: std::collections::HashMap<u64, files::edit::Connection>,
    /// The sessions whose transfers the queue is running.
    when_done_panes: std::collections::HashSet<crate::pane_tree::PaneId>,
    /// Whether the queue had work that the *When done* action waits for.
    when_done_armed: bool,
    /// The splitter or the queue's height handle, while it is held.
    files_layout_drag: Option<files::LayoutDrag>,
    /// Whether the sidebar's transfer panel has the keyboard (Tab from the list).
    sidebar_queue_focus: bool,
    /// When each finished transfer was first seen by the panel: how long it
    /// lingers there.
    sidebar_done_seen: std::cell::RefCell<std::collections::HashMap<u64, std::time::Instant>>,
    /// A capture state's own remote listing: the window does not refill it.
    demo_fixed_remote: bool,
    /// Whether the custom speed form is the open panel.
    speed_dialog: bool,
    /// The **tree's own prompt** — the name and the confirmation the session
    /// tree's menu asks for.
    ///
    /// It is a **panel** and not a flag, because the panel asks a question
    /// with three possible shapes — a name, a name with a folder under it, a
    /// confirmation — and the shape is what the answer means. The rules live
    /// in [`crate::tree_menu`], where a test can reach them.
    tree_prompt: Option<crate::tree_menu::Prompt>,
    /// The host the **Connect dialog** is editing, when it is editing one.
    ///
    /// `None` when the dialog is opening a **new** session. The difference is
    /// not cosmetic: a new session refuses a name that is taken, and an edit
    /// writes over the host it was opened for.
    connect_editing: Option<String>,
    /// The form that saves a host's session settings as a **preset**, when
    /// it is open.
    preset_save: Option<crate::preset_dialog::SavePresetDialog>,
    /// The form that creates a **new** host, when it is open. It is the
    /// panel with the **Preset** row.
    preset_new: Option<crate::preset_dialog::NewHostDialog>,
    /// The step that asks **where** the hosts come from, when it is open.
    ///
    /// The window has no file picker, so the person **types** the path of the
    /// file — PuTTY's registry, RDM's `.rdm`, SecureCRT's session or a CSV.
    /// The state is the panel's, and the panel is a module of pure functions.
    import_source: Option<crate::import_dialog::SourceDialog>,
    /// The **Export sessions** panel, when it is open.
    ///
    /// The same arrangement as the import checklist: the rules live in
    /// [`crate::export_dialog`] where a test can reach them, and the window
    /// holds the state and does the writing.
    export_dialog: Option<crate::export_dialog::ExportDialog>,
    /// The **rotation**: what has happened so far.
    ///
    /// The **state** is what the worker has said, and it belongs to the
    /// **panel**: a dismissed panel takes its state with it, so that a later
    /// panel's buttons are not answered by a rotation that is gone.
    rotation: Option<crate::rotate_dialog::RotationState>,
    /// The **worker** of the rotation in flight.
    ///
    /// It is a separate field because the worker **outlives** the panel: the
    /// panel is closed and the rotation goes on, exactly as the parallel run's
    /// worker does. Dropping the worker would end the rotation, and a
    /// rotation that a person dismissed is not a rotation that may finish.
    rotation_worker: Option<crate::rotate_dialog::RotationWorker>,
    /// The **server keys** dialog (remote authorized keys): one host's keys or
    /// a folder's plan, with the worker that talks to the servers.
    remote_keys: Option<crate::remote_keys_dialog::Dialog>,
    /// The **worker** of the vault's unlock in flight.
    ///
    /// The unlock asks a question — the master password — and the question is
    /// asked from a **worker**, because the window's event loop draws the
    /// panels and cannot wait for an answer it has to give itself. The worker
    /// outlives the panel: the panel gives way to the question, and it comes
    /// back when the answer arrives.
    vault_unlock: Option<crate::vault_unlock::VaultUnlockWorker>,
    /// The **parallel dialog**: the form and the rows of the run.
    ///
    /// `None` when the dialog is not open, and the state is **one** field
    /// because the form and the results are one panel in two shapes.
    parallel: Option<crate::parallel_dialog::ParallelDialog>,
    /// The **worker** of the run in flight.
    ///
    /// It is a separate field because the worker outlives the panel: the
    /// panel is closed and the run goes on, exactly as the rotation's worker
    /// does.
    parallel_worker: Option<crate::parallel_dialog::ParallelWorker>,
    /// A run on many hosts whose panel was closed while it was going on.
    kept_parallel: Option<crate::parallel_dialog::ParallelDialog>,
    /// A key install or rotation whose panel was closed while it was going on.
    kept_rotation: Option<crate::rotate_dialog::RotationState>,
    /// The **runner** the window runs the hosts with.
    ///
    /// `None` until a caller hands one over — the window owns no credential
    /// store and opens no socket of its own — and a run that cannot start
    /// says so rather than doing half of it.
    parallel_runner: Option<std::sync::Arc<dyn crate::parallel_dialog::HostRunner>>,
    /// What the caller handed over so that the dialog can run: the form, the
    /// ceiling on a selection and the scheduler's options.
    parallel_setup: crate::parallel_dialog::ParallelSetup,
    /// The **key generation** that is running, if one is (QA5C).
    ///
    /// The generation runs on a **worker thread** — an RSA-4096 key takes
    /// seconds to make — and the window drains the worker every frame, so the
    /// window stays responsive and the *Cancel* can be pressed while the key
    /// is being made.
    keygen_worker: Option<crate::keygen_dialog::KeygenWorker>,
    /// The local file operations that can take long (CODE-A-9): a move runs
    /// on a worker thread and the window drains its answers every frame.
    local_files: crate::local_files::LocalFiles,
    /// The **values** the key-generation panel starts with.
    ///
    /// The schema's own by default; a caller that wants another file says so
    /// with [`TerminalApp::with_keygen_defaults`].
    keygen_defaults: crate::keygen_dialog::Defaults,
    /// The **host picker**: the checklist of every saved host, grouped by
    /// folder, that the *Run on many hosts* form's **Hosts** field opens.
    ///
    /// `None` when the picker is not open. It is a separate field because it
    /// is a **panel of its own** over the form that opened it, and the form's
    /// own state stays where it is while the picker is up.
    host_picker: Option<crate::host_picker::HostPicker>,
    /// The hook that re-reads the **tree**.
    ///
    /// The tree is the caller's — the window owns no file — and an import
    /// changes it. So the caller hands over a way to build it again, and the
    /// window asks for it after an import: a host that was imported and does
    /// not appear in the sidebar is an import that did not happen.
    ///
    /// The hook returns the **facts** with the rows, because the filter's field
    /// prefixes are matched against them and a tree that was re-read without
    /// them would answer a `user:` query with the users of the tree before the
    /// import.
    tree_reload: Option<TreeReload>,
    /// Where the **rotation** gets its facts from.
    ///
    /// `None` until a caller hands it over — the window owns no file and no
    /// store of its own — and a rotation that cannot be started says so
    /// rather than doing half of it.
    rotation_source: Option<crate::rotate_dialog::RotationSource>,
    /// What the **Connect dialog** starts with.
    ///
    /// The port, the auth mode and the "remember a password" switch are the
    /// **person's** settings, so the caller reads them and hands them over —
    /// the window owns no `Settings`. The schema's own defaults are the
    /// fallback, so a window nobody wired up still opens a panel that says
    /// something true.
    connect_defaults: crate::connect_dialog::Defaults,
    /// The **form before a run**: the host's facts while the *Key* row is
    /// being chosen. `None` when the form is not open.
    key_setup: Option<crate::rotate_dialog::HostKeyFacts>,
    /// The **folder checklist**, when it is open.
    key_batch: Option<crate::key_batch_dialog::KeyBatch>,
    /// The **folder key** panel: the folder's path while it is open.
    folder_key_panel: Option<String>,
    /// What [`TerminalApp::proving`] was asked for, kept because the counter is
    /// cleared before the message is printed.
    verify_frames_was: u32,
    /// How many times this window has asked for a frame, counted even when no
    /// window is attached.
    ///
    /// ## Why it is counted here and not read off `Window`
    ///
    /// A test builds an application **without** a window — an `ActiveEventLoop`
    /// needs a display server — so `Window::request_redraw` is unreachable from
    /// a test. Counting the **ask** in [`TerminalApp::request_redraw`] is what
    /// makes "a typed character asks for a frame" a property a test can see.
    ///
    /// The count is a **test instrument** and is not drawn: it is not a frame
    /// count (`frames_drawn` is) and not a contract with a capture.
    redraw_requests: u64,
    /// How many **connections are being opened** right now.
    ///
    /// The window's own answer to "is there work in flight?", because the
    /// connect channel is **always** there — it is the window's plumbing, not
    /// a worker — and a channel that is always there says nothing about
    /// whether a connection is on its way.
    connecting: usize,
    /// How many **frames the window has asked for** since it was made.
    ///
    /// The count is the answer to "does an idle window draw?", and it is the
    /// window's own count: the tick's damage gate is what sets it.
    frames_asked: u64,
    /// How many times the loop has **asked the window to wake up**.
    ///
    /// One tick is one wake-up. The count is what says whether an idle window
    /// wakes often or rarely.
    ticks: u64,
    /// Whether the verify pass prints the **grid** as well as the proof.
    ///
    /// Set by [`TerminalApp::dumping_grid`], and read in one place: the end of
    /// the verify pass. A dump on every frame would be a file written sixty
    /// times a second.
    dump_grid: bool,
    /// The window's shape and palette, from the settings schema.
    pub chrome: ChromeConfig,
    /// The **interface's** runtime zoom factor, on top of `ui.ui_scale`.
    ///
    /// `1.0` is the person's own `ui.ui_scale`; `Ctrl`+`+`/`-` over any band that is not the
    /// terminal multiplies it by `terminal.font_zoom_step`, and `Ctrl`+`0` puts it back to
    /// `1.0`. It is **not a setting** and is never written to `settings.toml`: like
    /// `terminal.font_size`'s runtime size, it is a view of the interface for as long as the
    /// window lives. [`Self::chrome`] is rebuilt from `ui.ui_scale ×` this factor by
    /// [`Self::chrome_with_zoom`], so the settings' value stays the one source.
    chrome_zoom: f32,
    /// The **window's** own scale factor, remembered.
    ///
    /// `ui.ui_scale` is multiplied by it (when `ui.dpi_aware` is on) in
    /// `emuterra_termgpu::scale::effective_scale`, and a chrome rebuilt after a settings
    /// change or a runtime zoom has to use the **same** surface factor. It is written by
    /// [`Self::apply_scale`] and read only there and by [`Self::chrome_with_zoom`].
    surface_scale: f32,
    /// Which number `Ctrl`+`+`/`-`/`0` and `Ctrl`+wheel move: the **part of the window that
    /// was clicked last**.
    ///
    /// ## Why the click and not the pointer
    ///
    /// A zoom that read the pointer would grow the menus while the keyboard was in the
    /// shell, which is the window disagreeing with itself: the chord follows the **focus**,
    /// and so does the zoom.
    ///
    /// It is updated by [`Self::note_click_target`] on every click and by nothing else; the
    /// terminal is the default before the first click (`Focus::Terminal` is).
    zoom_focus: crate::mouse::ZoomTarget,
    /// The usual toolbar, owned because [`ChromeState`] borrows it and the app lives
    /// for the whole window.
    ///
    /// The **menu bar's** titles are **not** stored: they are read from the
    /// catalogue in [`Self::frame`] (`menu_bar::titles`), so a language installed
    /// after this value was built cannot leave the bar behind. The titles are
    /// seven `tr!` reads per frame, which is cheaper than a cache that has to be
    /// invalidated.
    ///
    /// The toolbar's buttons carry **both** their key and their label — see
    /// [`crate::chrome::ToolbarButton`] — because the key is the button's
    /// identity and the label is the catalogue's.
    toolbar: Vec<chrome::ToolbarButton>,
    /// The session tree, **supplied by the caller**.
    ///
    /// Not read from `~/.ssh/config` here, on purpose: `emuterra-ui`'s library must
    /// not depend on the config parser (see `Cargo.toml`), and the same rule is why
    /// [`TerminalApp::with_session`] takes an already-open session. Whoever builds
    /// the application decides what goes in the tree.
    ///
    /// There is **no separate list of tabs**: the tab strip is the panes, so a title
    /// can never name a session that is not open.
    tree: Vec<TreeRow>,
    /// Where everything clickable is, rebuilt once per frame by [`chrome::hit_map`]
    /// and **read by the click handler**, so a click can never be answered against
    /// a second copy of the painter's arithmetic.
    ///
    /// `None` before the first frame: a click cannot arrive before the window
    /// exists, and a `HitMap` of zeros would answer `Hit::Nothing` for a point that
    /// is legitimately the terminal.
    pub hits: Option<chrome::HitMap>,
    /// Every row of the tree, including the children of a collapsed folder.
    ///
    /// **The window owns the whole tree** and derives what is visible from
    /// [`crate::chrome::visible_rows`]; the alternative — handing the painter only the
    /// visible rows and losing the rest — cannot be un-collapsed.
    all_rows: Vec<TreeRow>,
    /// The labels of the folders that are closed.
    collapsed: Vec<String>,
    /// Which row of [`Self::tree`] is selected — `None` when nothing is.
    ///
    /// ## What gives the selection up
    ///
    /// * a click on another row,
    /// * `Esc` ([`TreeKeyEffect::Deselect`]),
    /// * a click **into the terminal** or into the quick-connect row, because those two
    ///   take the keyboard and `Enter` must go to the shell again,
    /// * applying the sidebar filter, which rebuilds the list under it.
    ///
    /// ## What does **not**
    ///
    /// A click on a toolbar button, a tab or a side tab. Those do not take the
    /// keyboard, so a person who selects a row and then uses the toolbar expects the row
    /// still to be selected when they come back — which is what every application with a
    /// sidebar list does.
    selected_row: Option<usize>,
    /// The match the search box's `Enter` opens, an index into the tree.
    search_row: usize,
    /// How far the tree is scrolled, in pixels.
    pub tree_scroll: f32,
    /// The click handler, if one was installed.
    ///
    /// The alias is because `Option<Box<dyn FnMut(..) + Send>>` is a "very complex
    /// type" to clippy, and the complaint is about the *spelling*, not the design.
    /// The alternative — a trait object with named methods — would be more code for
    /// the same one call.
    on_click: Option<ClickHandler>,
    /// The previous click, so the next one can be compared with it. `None` until a
    /// click has happened, which is why `clicks_for(None, ..)` is a single click and
    /// not a double against nothing.
    last_click: Option<(chrome::Hit, Instant)>,
    /// The window, from `ui.double_click_ms`. `None` means the built-in constant.
    double_click_ms: Option<u64>,
    /// The **accessibility adapter** — the window's tree, as the platform's
    /// screen reader sees it.
    ///
    /// `None` when the program was told not to publish a tree
    /// (`ui.screen_reader = "off"`), and the window then costs nothing: no
    /// adapter, no thread, no tree.
    ///
    /// The adapter is made **once**, while the window is still invisible — the
    /// adapter panics if the window is already visible — and it lives as long as
    /// the window does.
    a11y: Option<accesskit_winit::Adapter>,
    /// Whether a screen reader has asked for the tree.
    ///
    /// Set by the adapter's activation handler, on **its** thread, and read by
    /// the frame. The tree is built only while somebody is listening, because
    /// building it every frame for a window nobody is reading is work for
    /// nothing — and the tree is not cheap: it names every row the sidebar
    /// shows.
    ///
    /// An `Arc<AtomicBool>` and not a plain flag: the handler runs on the
    /// adapter's thread and the frame runs on the window's.
    a11y_active: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Whether the window publishes a tree at all.
    ///
    /// The **setting** (`ui.screen_reader`), handed over by the caller that
    /// read it — the window owns no settings.
    screen_reader: crate::a11y::ScreenReader,
    /// The event loop's **proxy** — the way to wake the loop from another
    /// thread.
    ///
    /// The **accessibility adapter** needs it: a screen reader connects on the
    /// adapter's thread, and the tree is published by a **frame**, so an idle
    /// window has to be woken up. It is made before the loop starts, because
    /// that is the only moment a proxy can be made.
    a11y_proxy: Option<winit::event_loop::EventLoopProxy<()>>,
    /// The **IPC bridge**: the requests that arrived over the socket and are
    /// waiting for this window to carry them out.
    ///
    /// `None` when the window was not given one — a window without a socket
    /// is a window nobody can talk to, and it is the default for every test
    /// that is not about the socket.
    ipc: Option<crate::ipc_server::IpcBridge>,
    /// The way the IPC thread **wakes** this window.
    ///
    /// The window is asleep between frames, and a request that arrived while
    /// it slept has to be noticed now — not at the next frame deadline.
    ipc_wakeup: Option<crate::ipc_server::Wakeup>,
    /// The mouse, in physical pixels.
    ///
    /// Kept because nothing else needs it: the click handler wants the position at
    /// the moment of the **press**, and a `CursorMoved` arriving after the click has
    /// been handled would answer for the wrong place.
    pub cursor: Option<(f32, f32)>,
    /// Where the **drop preview's** label is drawn — the live pointer
    /// position the last refresh read.
    ///
    /// It is **not** [`Self::cursor`]: during an OLE drag `winit` sends no
    /// `CursorMoved`, so the remembered cursor is the place the pointer was
    /// before the drag began, and `CursorLeft` clears it. The platform is
    /// asked instead, and this is the answer it gave.
    drop_anchor: Option<(f32, f32)>,
    /// What the pointer is over, as a [`chrome::Hit`].
    ///
    /// `None` means nothing interactive is under the pointer — over the terminal, in
    /// a gap between two menu entries, or before the first frame. It is **not** the
    /// pointer's absence: the position is remembered in [`Self::cursor`] whatever this
    /// says, because the press handler has nothing else to go on.
    pub hovered: Option<chrome::Hit>,
    /// A target a capture's demo state holds in its hover look whatever the
    /// pointer does (the posted-message driver leaves no hover on a frame).
    demo_hover: Option<chrome::Hit>,
    /// What the **left button** is held down on.
    ///
    /// Cleared on the release whatever the release was over, so a button cannot be
    /// left looking pressed because the pointer left the window while it was down.
    pub pressed: Option<chrome::Hit>,
    /// Whether a middle-button press began over a terminal grid.
    ///
    /// Middle-click paste waits for release so chrome actions, including closing a tab,
    /// cannot also paste into a session. The release checks this flag again against its
    /// own hit-map position before using the primary selection.
    middle_press_on_terminal: bool,
    /// Where the keyboard is going.
    focus: Focus,
    /// Anchor while a pointer drag selects text in the sidebar's search box.
    filter_pointer_anchor: Option<usize>,
    /// The Settings page text field being selected by a pointer drag.
    settings_pointer_anchor: Option<(SettingsFieldPointer, usize)>,
    /// Click streak for double and triple clicks in Settings page fields.
    settings_pointer_click: crate::field::ClickStreak<SettingsFieldPointer>,
    /// Whether the last click closed the **last** tab.
    ///
    /// A flag rather than a direct `exit()` because `click_at` has no event loop to
    /// exit: the loop lives in the `ApplicationHandler` impl, and a test must be able
    /// to close a tab without one. The flag is read and cleared by the handler, which
    /// is the only place that can end the process.
    closing_requested: bool,
    /// The window size the **last** time a layout was computed.
    ///
    /// Kept because clamping the scroll needs the sidebar's height, and the window is
    /// not always there: an application built with `with_session` has no window until
    /// the loop starts, and a test never opens one at all. Asking `self.window` each
    /// time meant the scroll was clamped to **zero** — a tree of 82 rows that could not
    /// be scrolled — in every case but a running window.
    ///
    /// The **size** rather than the height, because the height is derived from the
    /// layout and `layout` is the one function that knows how: storing the derived
    /// value would be a second place for the two to disagree.
    last_size: (u32, u32),
    /// What the path segment of the status strip shows.
    ///
    /// The **session's own name**, not the shell's working directory: nothing here
    /// tracks the cwd, and a live `pwd` would mean parsing OSC 7 out of the
    /// stream the grid already consumes. Showing the session is true; showing a
    /// stale directory would not be.
    path_label: String,

    /// Whether the **last** connection attempt was refused.
    ///
    /// The bottom bar's dot is the only colour in it, so it has to be right about three
    /// states: a session that is up, a session that failed, and a local shell that never
    /// had to connect. Only the middle one is a flag, and it is set at the three places
    /// that report a connection failure and cleared when one succeeds — **not** derived
    /// from `self.note`, which also carries zoom messages, filter counts and
    /// "this build cannot open sessions", and a dot that reads its meaning out of a
    /// sentence is a dot that is wrong the day the sentence is reworded.
    session_failed: bool,

    /// Which of the four side tabs is open.
    ///
    /// In the application and not in the painter's argument list, because it is **state**:
    /// a click on `Hit::SideTab` changes it and the next frame shows a different sidebar.
    /// `Sessions` is the one with content, and it is the tab the window opens on.
    side_tab: chrome::SideTab,

    /// The **SFTP pane** of the side tab.
    ///
    /// `None` until the tab is opened, and it is the **pane's** own state: the
    /// model, the worker and the folder it is in. The window holds it and
    /// nothing else does — the pane's rules live in
    /// [`crate::sftp_pane`], so the shell and the window cannot disagree about
    /// what a listing says.
    sftp: Option<crate::sftp_pane::SftpPane>,
    /// The pane [`Self::sftp`] browses: the session it was opened on.
    ///
    /// The browser follows the **active** session. The channel is the
    /// session's own and is handed over **once**, so a browser that was
    /// replaced when the person switched tabs could never come back to the
    /// first one — "there is no remote side" on a tab that has one.
    sftp_owner: Option<crate::pane_tree::PaneId>,
    /// The browsers of the sessions that are not showing, kept with their
    /// channel until their tab is back.
    sftp_stash: std::collections::HashMap<crate::pane_tree::PaneId, crate::sftp_pane::SftpPane>,

    /// The settings the SFTP pane reads.
    ///
    /// The window owns **no** settings: the binary reads them out of the
    /// schema and hands them over, and the defaults here are the schema's own
    /// — never a second copy of a number.
    sftp_settings: crate::sftp_pane::SftpSettings,

    /// What the SFTP pane **remembers**.
    ///
    /// The last remote folder per alias, and the column widths and the sort
    /// per pane kind. It is written to the state file when it changes, and
    /// the file is the program's own record — never `bookmarks.toml`.
    sftp_state: emuterra_session::sftp_state::SftpState,

    /// The sequence that goes **up** in the SFTP pane — `sftp.parent_key`.
    ///
    /// Parsed once, when the settings are handed over: the sequence is the
    /// person's own and parsing it per keystroke would be work for nothing.
    sftp_parent_key: Option<Binding>,
    /// The sequence that lists the SFTP pane **again** — `sftp.refresh_key`.
    sftp_refresh_key: Option<Binding>,
    /// Whether the sidebar's failed-listing block shows its **Details**.
    sftp_details_open: bool,
    /// Hosts whose *Open in Files* is waiting for the session: when it arrives
    /// the Files page is put back in front of the new session's tab.
    files_after_connect: Vec<String>,
    /// The load phase the last tick saw, so a change (the bar after 300 ms, the
    /// slow row after 10 s) asks for a frame.
    sftp_last_phase: crate::file_state::LoadPhase,
    /// The sequence that selects every row — `sftp.select_all_key`.
    sftp_select_all_key: Option<Binding>,
    /// The prefix typed in a file list (type to jump).
    type_ahead: crate::type_ahead::TypeAhead,
    /// The sequence that asks for a path — `sftp.path_key`.
    sftp_path_key: Option<Binding>,
    /// Whether the **SFTP pane has the keyboard** — it gets it on a row's left
    /// click and loses it to any click outside the browser.
    ///
    /// A focus state and not "the pointer is over the sidebar": a pointer that
    /// happens to rest over the browser must not take `Backspace` away from a
    /// shell the person is typing in.
    sftp_focus: bool,
    /// Whether the **path row** of the browser has the keyboard.
    ///
    /// A stricter focus than `sftp_focus`: while this is on, every key is the
    /// field's — the caret, the selection and the four chords — and `Enter`
    /// opens the typed path, `Esc` puts the pane's own path back. No key
    /// reaches the shell, the same rule the browser's rows keep.
    sftp_path_focus: bool,
    /// The **path field** itself: what the person is typing.
    ///
    /// A `Field` and not a `String`, so the caret, the selection, the byte-safe
    /// edit and the four chords are the one implementation every other field in
    /// the window uses.
    sftp_path_field: crate::field::Field,
    /// Anchor while a pointer drag selects the SFTP path's text.
    sftp_path_anchor: Option<usize>,
    /// Click streak for the SFTP path's double and triple clicks.
    sftp_path_click: crate::field::ClickStreak,
    /// The Files page's path field while one of its two bars has the keyboard.
    files_path_field: crate::field::Field,
    /// Anchor while a pointer drag selects the Files page's path text.
    files_path_anchor: Option<usize>,
    /// Click streak for the Files page's path bars' double and triple clicks.
    files_path_click: crate::field::ClickStreak<crate::transfer_queue::PaneSide>,
    /// Which pane's path field is being edited.
    files_path_edit: Option<crate::transfer_queue::PaneSide>,
    /// The **file picker** that is up, waiting for an answer.
    ///
    /// The operating system's own dialog is modal to itself, so it runs on a
    /// **worker thread** and the answer comes back through a channel this
    /// window drains on its next tick. `None` when no picker is up.
    sftp_pick: Option<SftpPick>,
    /// **How the window asks for a file.**
    ///
    /// The OS's own dialog is the real one; a test's answers without asking
    /// anybody. The window owns no picker of its own — it asks this — so the
    /// flows can be proved without a display server and without a person.
    file_picker: std::sync::Arc<dyn crate::file_dialog::FilePicker>,
    /// The transfers the window **planned**, in the order it planned them.
    ///
    /// The queue's rows are a **projection** of the engine's tasks, and a row
    /// carries the file's **name** — not where it goes. The plan is where the
    /// destination is, and the destination is the **person's own answer**, so the window keeps it: a window that queued a
    /// file somewhere and cannot say where is a window that has lost the
    /// answer.
    sftp_planned: Vec<crate::transfer_queue::PlannedTransfer>,
    /// The local file an **Open** outcome is waiting for.
    ///
    /// Set when the download dialog confirms a file opened from the browser;
    /// the edit worker's `Fetched` answer opens it with the window's own
    /// [`crate::urls::FileOpener`]. A text file never comes here — it goes to
    /// the editor, as it always did.
    sftp_open_after_fetch: Option<std::path::PathBuf>,
    /// The pane's **view** for the painter, rebuilt each frame.
    ///
    /// A **value** and not a reference, because the painter may not walk the
    /// pane's model and decide for itself which rows are on the screen: the
    /// row that is drawn and the row that is clicked have to be the same row.
    sftp_view: Option<chrome::SftpPaneView>,

    /// The **tunnels panel**: the rows the panel draws.
    ///
    /// The **model** and not a view: the panel's own order and its selection
    /// are the person's, and the painter reads them through the hit map.
    tunnel_panel: crate::tunnel_panel::TunnelPanel,
    /// The macros side panel's first row (the sidebar's wheel).
    macro_scroll: usize,
    /// The Files page's cursors as of the last frame: the lists are scrolled
    /// to a cursor only when **it** moved, so the wheel is not undone.
    files_seen_cursors: (Option<usize>, Option<usize>),

    /// The **worker** that owns the tunnel runtime.
    ///
    /// `None` until a caller installs a driver — the window opens no host by
    /// itself, for the same reason it reads no settings: the binary hands
    /// over the SSH-backed driver and a test hands over one that opens
    /// nothing.
    tunnels: Option<TunnelWorker>,

    /// The **driver** the tunnels open their connections through, kept here
    /// beside the worker.
    ///
    /// ## Why the window keeps a copy of the door
    ///
    /// Because a tunnel's password is written down **on the tunnels' own
    /// worker**, where the hop connected, and a store that refused the write
    /// has to reach the person who ticked *Remember the password*. The
    /// worker owns the runtime and answers with the tunnels' rows; the
    /// **verdict** is asked of the driver, and this copy is what asks it.
    ///
    /// The window says it exactly as it says the terminal's session's report
    /// (`say_password_reports`) — one rule for both.
    tunnel_driver: Option<std::sync::Arc<dyn emuterra_core::TunnelDriver>>,

    /// The **form** behind *Add a tunnel…*.
    ///
    /// The form's own values — the kind, the name, the host, the bind and the
    /// ports — and not the panel's rows: the panel is rebuilt around them, and
    /// a form that lived in the panel would be thrown away by every rebuild.
    tunnel_form: Option<crate::tunnel_form::TunnelForm>,

    /// The **question** the panel is asking.
    ///
    /// The expose confirmation and the port conflict are two questions and two
    /// answers, and the window has to know which one is open before it acts on
    /// a button.
    tunnel_question: Option<crate::tunnel_form::TunnelQuestion>,
    /// The tunnel the open form **edits**, when it is the edit form.
    tunnel_edit: Option<TunnelEdit>,

    /// The **store** the tunnels this window makes are written to.
    ///
    /// `None` for a window nobody wired up: such a window lists the tunnels it
    /// was given and cannot make a new one — and it says so.
    tunnel_store: Option<emuterra_session::tunnels_file::TunnelStore>,

    /// The bind a new tunnel starts with — `tunnels.default_bind`.
    ///
    /// Read by the caller and handed over: the window owns no settings.
    tunnel_default_bind: String,

    /// The **drag** of a tunnels-panel row.
    ///
    /// The row the pointer pressed and the row it is over: a row that is
    /// dragged to another place is **moved** there when the button comes up.
    ///
    /// `None` while no drag is in progress, and the drag is over when the
    /// button comes up — a drag that outlived the button would follow the
    /// pointer across the window with nothing held.
    tunnel_drag: Option<TunnelDrag>,
    /// The **drag of a tree row** — a bookmark or a folder carried to another
    /// place in the sessions tree. `None` while no row is held.
    tree_drag: Option<tree_drag::TreeDrag>,
    /// How the tree is ordered (`ui.sidebar_sort`); a drag that only places
    /// a row among its siblings is refused when it is not the manual order.
    tree_sort: emuterra_session::tree_order::TreeSort,
    /// Where the closed folders are remembered (`tree_state.toml`); `None`
    /// writes nothing (the tests).
    tree_state_path: Option<std::path::PathBuf>,
    /// The closed folders' paths as last written, so a re-read of the tree
    /// that changed nothing writes nothing.
    tree_state_saved: Vec<String>,

    /// The **tunnels of a bookmark** that a session raised, by the
    /// **pane** the session belongs to.
    ///
    /// They are the **session's**, and they stop with it: a tunnel that
    /// outlived the session that asked for it would be a service nobody owns.
    ///
    /// The **pane** is the key and not the tunnel: the window stops them when
    /// the session ends, and it has to know *whose* they are.
    bookmark_tunnels: std::collections::HashMap<u64, Vec<emuterra_tunnels::TunnelId>>,

    /// Whether the exposure is **warned about** — `tunnels.expose_bind_warning`.
    ///
    /// The warning is a **sentence** and the confirmation is an **answer**:
    /// turning the sentence off is not an answer to the question, so the
    /// question is asked either way.
    tunnel_expose_warning: bool,

    /// The **devices** the sidebar's *Serial* section offers.
    ///
    /// The window owns **no** file and reads **no** device list of its own: the
    /// caller reads the profiles and the ports and hands them over, and the
    /// window opens the one a person picked.
    ///
    /// The row's **label** is the key: the tree says "switch-1" and the
    /// window looks the label up here, so a row and a device cannot drift
    /// apart.
    serial_targets: Vec<crate::serial_transport::SerialTarget>,

    /// The **rules** a serial session runs with — `serial.echo`,
    /// `serial.line_mode`, `serial.auto_reconnect` and
    /// `serial.reconnect_delay_ms`.
    ///
    /// Read by the caller and handed over, for the same reason the devices
    /// are: the window owns no settings.
    serial_setup: crate::serial_transport::SerialSetup,

    /// The **Files tab**: the local pane, the remote pane and the transfer
    /// queue.
    ///
    /// `None` until the tab is opened, and it is the **tab's** own state: the
    /// model's rules live in [`crate::transfer_queue`], so the panel and the
    /// shell cannot disagree about what a queued transfer is.
    files: Option<crate::transfer_queue::FilesTab>,
    /// Whether the **Files page's tab** is in the strip.
    ///
    /// ## Why a flag beside the model and not in it
    ///
    /// Because the **queue outlives the tab**: the rows a person queued stay
    /// when the page is closed, because a queue that emptied every time the
    /// page was opened would be a queue nobody can watch. So the model's
    /// presence and the tab's presence are two facts, and the flag is the
    /// tab's.
    ///
    /// The **page** is a **tab**, not a sheet: it is drawn
    /// in the band and the terminal behind it keeps running.
    files_tab: bool,

    /// The **drag** of a row from one pane to the other.
    ///
    /// `None` when no drag is in progress. A drag that ends anywhere but the
    /// other pane is **not** a transfer, and the drag is forgotten either
    /// way: a drag that outlived its release would plan a transfer nobody
    /// asked for.
    files_drag: Option<FilesDrag>,
    /// The pane the terminal **behind** the Files page is.
    ///
    /// The page's tab owns **no** session, and the terminal behind it does: a
    /// letter typed while the page is open is the shell's, so "which shell"
    /// needs an answer while no session tab is showing. It is a **pane
    /// identity** and not an index, because a tab closed while the page is
    /// open renumbers the indices and the identity does not move.
    files_behind: Option<crate::pane_tree::PaneId>,
    /// Whether the Files tab's **panel** is on screen.
    ///
    /// A fact of its own and not `self.files.is_some()`: the tab's state
    /// **outlives** its panel (the queue keeps its rows when the panel is
    /// closed), and a button that was meant for another panel must not answer
    /// for this one.

    /// When the queue was started — the aggregate's throughput is measured
    /// from here.
    files_since: Option<std::time::Instant>,

    /// The sequence that **copies** the selection to the other pane —
    /// `sftp.copy_key`.
    ///
    /// A **binding** and not a literal `F5`, for the reason the SFTP pane's
    /// own keys are bindings: the chord is the person's, and a chord written in
    /// the window is a chord somebody's terminal cannot have.
    files_copy_key: Option<Binding>,
    /// The sequence that **moves** the selection to the other pane —
    /// `sftp.move_key`.
    files_move_key: Option<Binding>,

    /// The sequence that **renames** the entry under the cursor —
    /// `sftp.rename_key`.
    files_rename_key: Option<Binding>,
    /// The sequence that **lists again** — `sftp.refresh_key`.
    ///
    /// The page's **own** reading of the key: the toolbar's *Refresh*
    /// button re-reads **both** panes, and the key that names the same
    /// thing reached only the SFTP **side tab** — so the documented
    /// `Ctrl+R` did nothing on the page.
    files_refresh_key: Option<Binding>,
    /// The sequence that **makes a new folder** — `sftp.new_folder_key`.
    files_new_folder_key: Option<Binding>,
    /// The sequence that **deletes** the selection — `sftp.delete_key`.
    files_delete_key: Option<Binding>,
    /// A Files redesign key (part 7), read from its setting.
    files_page_new_folder_key: Option<Binding>,
    /// A Files redesign key (part 7), read from its setting.
    files_page_delete_key: Option<Binding>,
    /// A Files redesign key (part 7), read from its setting.
    files_select_next_key: Option<Binding>,
    /// The list floating over the sidebar browser: the path box's drop-down or
    /// the toolbar's *More* menu.
    sftp_float: Option<crate::path_box::FloatList>,
    /// A column separator being dragged: the column, the pointer's `x` at the
    /// press and the column's width then (pixels at scale 1).
    sftp_column_drag: Option<(crate::sidebar_columns::Column, f32, f32)>,
    /// The text just submitted in the path box, kept until the server has
    /// answered: a refused path comes back into the box.
    sftp_path_pending_typed: Option<String>,
    /// The text typed in the page's remote path box until the server answers.
    files_path_pending_typed: Option<String>,
    /// `Tab` asked the worker to list this folder for the box it names.
    path_completion: Option<(crate::path_box::PathPlacement, String)>,
    /// A separator of the page's header held: pane, the column whose width
    /// changes, the pointer's x and the width at the press, and whether it is
    /// the Name column's separator.
    files_column_drag: Option<(crate::transfer_queue::PaneSide, usize, f32, f32, bool)>,
    /// A held separator of the queue table's header: the column, the pointer's
    /// x and the column's width when the press began.
    files_queue_column_drag: Option<(usize, f32, f32)>,
    /// A Files redesign key (part 7), read from its setting.
    sftp_copy_key: Option<Binding>,
    /// A Files redesign key (part 7), read from its setting.
    sftp_rename_key: Option<Binding>,
    /// A Files redesign key (part 7), read from its setting.
    sftp_delete_key: Option<Binding>,
    /// The sequence that **syncs** the two folders — `sftp.sync_key`.
    ///
    /// The **sync panel**: the plan is shown before anything is written,
    /// and the removals are asked for every time.
    files_sync_key: Option<Binding>,
    /// The sequence that **shows or hides** the hidden entries —
    /// `sftp.hidden_key`.
    files_hidden_key: Option<Binding>,
    /// The sequence that **filters** the listing by name — `sftp.filter_key`.
    ///
    /// Bound and dead for the same reason as the hidden key:
    /// the model's `set_filter` had no reader.
    files_filter_key: Option<Binding>,
    /// The sequence that **selects every row** of the pane the keyboard is
    /// in — `sftp.select_all_key`.
    ///
    /// The proof's keyboard-only walk is what found it: three files could
    /// not be selected from the keyboard at all.
    files_select_all_key: Option<Binding>,
    /// The sequence that selects everything that is **not** selected —
    /// `sftp.invert_key`.
    files_invert_key: Option<Binding>,
    /// The sequence that **copies the selection's paths** onto the
    /// clipboard — `sftp.copy_selection_key`.
    ///
    /// `Ctrl+C` in the **files** context: the terminal's own `Ctrl+C` stays
    /// the child's SIGINT, because the two contexts do not overlap.
    files_copy_selection_key: Option<Binding>,
    /// The sequence that **pastes the clipboard's paths** into the pane the
    /// keyboard is in — `sftp.paste_key`.
    files_paste_key: Option<Binding>,

    /// The **Help page**: the key bindings and a **search** over them.
    ///
    /// The page is a **tab** in the strip, and it owns no session: the
    /// terminal behind it keeps running and every key the page does not want
    /// reaches it.
    help_tab: bool,
    /// The **Help page**'s own model — the search, the focus and the
    /// selected row.
    help_page: crate::help_page::HelpPage,
    /// Click streak for the **Help page's search** field — its double and
    /// triple clicks.
    ///
    /// The **one** click streak of the window: the double and triple click of
    /// a field are the same gesture everywhere.
    help_pointer_click: crate::field::ClickStreak,
    /// The **sync panel** — the plan, the ticked box and the two folders.
    ///
    /// `None` when no sync panel is open.
    sync_panel: Option<crate::sync_dialog::SyncPanel>,

    /// The **sync worker** — the server's side of the panel's questions.
    ///
    /// The comparison, the run and the text diff of a pair whose one side is
    /// on the server happen **here**, on a thread of their own: a frame must
    /// never wait for the network. `None` when the session has no remote
    /// side, or when the panel is over two folders of this machine.
    sync_worker: Option<(files::edit::Connection, crate::sftp_worker::SyncWorker)>,

    /// The **edit worker** — the thread that edits a remote file.
    ///
    /// The fetch, the editor and every save happen **here**: a frame must
    /// never wait for the network, and a private copy of a server's file
    /// belongs to the thread that made it.
    edit_workers: Vec<files::edit::EditHandle>,
    /// The number the last edit worker got.
    edit_next_id: u64,
    /// The changes on a server still to be asked about: worker and file.
    edit_conflicts: std::collections::VecDeque<(u64, String)>,
    /// The worker the conflict panel on screen belongs to.
    edit_asking: Option<u64>,
    /// The connection the *Open the file* question is about.
    edit_ask_owner: Option<files::edit::Connection>,

    /// The **queue worker** — the thread that moves the Files tab's queued
    /// bytes.
    ///
    /// The transfer is the **network's**, so it happens here: a frame must
    /// never wait for the network. The worker drives the **engine's own
    /// queue**, so the window's rows are a projection of the engine's tasks
    /// and not a second answer.
    ///
    /// It is the window's **one engine per host**: a file dropped on a
    /// terminal pane is a one-file plan on the active session's worker, and a
    /// plan for another session starts that session's worker without
    /// cancelling the first. Every worker draws its files-in-flight and its
    /// buffered bytes from the window's **one** account (`queue_shared`), and
    /// its rows carry ids from the worker's own slice of the queue-id space.
    queue_workers: Vec<crate::queue_worker::HostQueueWorker>,

    /// Where a queue worker gets its streams **instead of** the session's own
    /// channels: `None` in the product, a fake SFTP transport in a test
    /// ([`Self::with_queue_stream_opener`]).
    queue_stream_opener: Option<crate::queue_worker::QueueStreamOpener>,

    /// The window's shared flight-and-memory account, raised from the
    /// schema the first time a host's worker starts
    /// (`transfer.global_max_files`, `transfer.max_memory_mb`).
    queue_shared: Option<crate::queue_worker::QueueShared>,

    /// The next worker's queue-id slot: `slot * WORKER_ID_SPAN` is the
    /// base of the ids that worker's rows carry.
    queue_worker_seq: u64,

    /// The engine rows whose **completion** the window has already applied —
    /// so the destination is listed again **once** per transfer and not on
    /// every frame the row is drawn on.
    queue_finished: std::collections::BTreeSet<u64>,

    /// The rows whose **failure** the details already keep.
    ///
    /// A failure reaches the window twice — as the worker's own answer and
    /// as the row's state in the next snapshot — and the details must hold
    /// it **once**. The set is bounded like the finished one: a queue that
    /// has moved on does not need the ids of every transfer that ever
    /// failed.
    queue_reported: std::collections::BTreeSet<u64>,

    /// The **files** a drop asked for — the pane did not say where it is, and
    /// the person is asked.
    ///
    /// The **whole drag** in one list, because one drag has one destination and
    /// the panel asks for it once: a slot that held a single question was how a
    /// two-file drop lost one of its files — the second file's question
    /// overwrote the first's, the one answer placed one file, and the other was
    /// gone with no word that it had been forgotten.
    ///
    /// `None` when no such question is open.
    drop_prompt: Option<Vec<crate::drop_upload::FolderQuestion>>,

    /// The files of the **drag the pointer is in**.
    ///
    /// winit names every file of a drag twice — once as `HoveredFile` when the
    /// drag enters and once as `DroppedFile` when it lands — and it sends no
    /// "end of drag", so the window keeps the entered list and flushes it on
    /// the first drop. Without this a two-file drop would write its set twice.
    drag_files: crate::drop_upload::DragFiles,

    /// The name of the file that is being **uploaded**.
    ///
    /// The status strip says what is moving, and the name is the one the
    /// person dropped.
    drop_name: Option<String>,

    /// Where the private copies of edited files are made.
    edit_cache: std::path::PathBuf,
    /// The person's directories, when the program handed them over.
    state_paths: Option<emuterra_session::Paths>,

    /// The **panel** the edit is asking — the question the double click
    /// asked, or the conflict the server's change raised.
    edit_panel: Option<EditPanel>,

    /// Where the **edit panel** returns to: the Files tab, or the browser.
    ///
    /// The question is the same panel in both views, and the answer decides
    /// where the person goes back to. Clearing a question asked from the SFTP
    /// side tab must not open the Files tab's own panel.
    edit_panel_from_sftp: bool,

    /// The **file operation** the window is waiting for.
    ///
    /// The panel is a drawing and this is the **question** behind it — what
    /// the person asked and of which entry. `None` when no file-operation
    /// panel is open.
    file_ops: Option<crate::file_ops_dialog::FileOp>,
    /// The host the open file-operation panel is about.
    file_ops_owner: Option<files::edit::Connection>,

    /// What the window is waiting for the server's **attributes** for: the
    /// properties panel or the permission editor.
    ///
    /// The attributes are **not** in the listing — the pane's model has no
    /// field for a mode — so the panel opens when the answer arrives.
    file_ops_stat: Option<crate::file_ops_dialog::StatPurpose>,

    /// Where a **file-operation panel** returns to: the Files tab's panel, or
    /// the SFTP side tab.
    ///
    /// The panels are the **same** drawing and the same `FileOp`, but the door
    /// that opened one decides where the person goes back to. Closing the
    /// browser's `Rename…` into the Files tab's panel would move them to a tab
    /// they never asked for.
    file_ops_from_sftp: bool,

    /// The design's **performance** measurements: frame time, input→pixel, RSS.
    ///
    /// Two different kinds of number under one name is how one of them ends up being read
    /// when the other was meant.
    pub perf: crate::instrument::Metrics,

    /// Whether the instrumentation overlay is showing. `ui.overlay_key` toggles it.
    pub overlay: bool,

    /// The overlay's lines, rebuilt only when the overlay is **on**.
    ///
    /// `Vec<String>`, borrowed into [`chrome::ChromeState`]. Empty while off, so an
    /// **off** overlay allocates nothing per frame — which matters more than it sounds,
    /// because the overlay reports frame time and an overlay that allocated every frame
    /// would be measuring itself.
    pub overlay_lines: Vec<String>,

    /// The animation the window is running, and the clock it counts on.
    ///
    /// ## Why the clock is handed over and not read here
    ///
    /// The window's own `Instant` cannot be moved by a test, so every rule about
    /// an animation would be a rule no test can reach. The **time is an argument**
    /// at every call ([`crate::motion::Animator`]), the same arrangement the
    /// badge's tooltip and the caret's blink use.
    ///
    /// ## What it is for
    ///
    /// The panel's fade: the panel comes up over the window instead of appearing
    /// all at once, and the window asks for the next frame **only while something
    /// is moving** — an animation that finished must not keep the window awake.
    ///
    /// The configuration is handed over by the caller that owns the settings
    /// ([`TerminalApp::with_motion`]), because the window owns no settings — the
    /// same rule every other value follows.
    animator: crate::motion::Animator,

    /// Where the the design report is written when the loop ends, and when the first frame
    /// reached the surface.
    ///
    /// A `PathBuf` and not a channel or a global: the report is written **once**, at exit,
    /// by the same code that already prints the verify verdict, so there is nothing to
    /// share and nothing to synchronise.
    metrics_report: Option<std::path::PathBuf>,

    /// Where the sidebar's hosts came from, for the Home tab's count line.
    ///
    /// `main.rs` hands over the very path it read the tree from, and the Home page
    /// then names **that** file rather than one it guessed: `--ssh-config` exists, and
    /// a page that always said `~/.ssh/config` would be wrong for anybody who used it.
    ssh_config_path: Option<String>,
    /// A typed local SSH command awaiting the save offer's answer.
    typed_ssh_pending: Option<emuterra_session::typed_ssh::ParsedSshCommand>,
    /// Unsaved targets being dialled from the search box, by the name their
    /// session comes back under.
    save_offers_waiting: Vec<(String, emuterra_session::typed_ssh::ParsedSshCommand)>,
    /// A connected target whose save offer waits for the screen to be free.
    save_offer_ready: Option<(
        emuterra_session::typed_ssh::ParsedSshCommand,
        Option<crate::pane_tree::PaneId>,
    )>,
    /// The session the open save offer is about, and the target it was for.
    offered_session: Option<(
        crate::pane_tree::PaneId,
        emuterra_session::typed_ssh::ParsedSshCommand,
    )>,
    /// Commands already offered in this process, keyed by canonical host text.
    typed_ssh_offered: std::collections::BTreeSet<String>,
    /// Password keystrokes received only during an SSH password prompt.
    typed_ssh_capture: crate::typed_ssh_offer::PasswordCapture,
    /// A successfully submitted password, held until the person accepts Save or
    /// declines — **bound to the `user@host:port` whose prompt took it**, so no
    /// offer and no save can speak of it for another host.
    typed_ssh_password: Option<crate::typed_ssh_offer::CapturedSshPassword>,
    /// The command detected for the active local pane, refreshed only after new
    /// terminal output and shared by password capture and the save offer.
    typed_ssh_command_line: Option<(crate::pane_tree::PaneId, String)>,
    /// Absolute row position through which the active pane's terminal was scanned.
    typed_ssh_last_scanned_position: Option<(crate::pane_tree::PaneId, usize)>,
    /// Whether typed-SSH detection is waiting for the active pane's output to go quiet.
    typed_ssh_scan_pending: bool,
    /// The instant the active pane last produced output or accepted Enter.
    typed_ssh_last_output_at: Option<std::time::Instant>,

    /// The **empty** grid the Home tab draws, since it owns no session.
    ///
    /// Held rather than built per frame because `Grid::new(cols, rows)` allocates one
    /// cell per position, and a start page is a page somebody looks at while nothing
    /// happens. Rebuilt only when the cell count changes.
    blank_grid: Option<emuterra_termcore::Grid>,

    /// highlighter, **or `None`**.
    ///
    /// ## `None` in production, and that is the point
    ///
    /// `Option` rather than an empty `Highlighter` because "no definition" and "a definition with
    /// no entries" are different facts, and a window with the second would still pay for the row
    /// cache and the per-row `text()`.
    ///
    /// The window's global definition is a [`crate::syntax::Definition`], and a `Definition` named
    /// `none` is the "no highlighting" case: the field is no longer an `Option` because the *name*
    /// of the choice has to be known — the submenu draws the current one with a dot, and a pane
    /// that inherits the global has to be able to say which name it is showing.
    syntax: crate::syntax::Definition,

    /// The three switches, resolved from the schema by `main.rs`.
    ///
    /// Held here rather than read from `Settings` per frame because `TerminalApp`
    /// owns no `Settings`, and the window already receives `metrics`, `quit_key`
    /// and the rest the same way.
    syntax_options: HighlightOptions,

    /// One [`RowCache`] per pane, in **pane index** order.
    ///
    /// A `Vec` and not a `HashMap<pane, cache>` because the pane list is small,
    /// ordered and already indexed everywhere else in this file
    /// (`active_pane_index`), and a hash map would put a lookup where an index
    /// already exists. A cache belongs to a pane's **rows**, so closing a pane has
    /// to drop its entry or a later pane inherits a cache full of another
    /// session's rows — which is a plausible-looking wrong answer, not a crash.
    syntax_caches: Vec<RowCache>,

    /// The **bookmarks'** own syntax definitions, by alias.
    ///
    /// A `BTreeMap<String, String>` of alias → **name**, and not of compiled
    /// definitions, because a bookmark's `syntax` is only a **name** until a
    /// session is opened for it — and a window that compiled five hundred
    /// bookmarks' word lists at start-up would pay for five hundred definitions
    /// to highlight the one pane a person opened.
    ///
    /// The map is handed over by the caller, which read the bookmarks once
    /// (`emuterra_session::hosts::host_browser` already does), and the window
    /// owns no `Settings` and reads no file of its own.
    bookmark_syntax: BTreeMap<String, String>,

    /// The **sealed startup macro** that is playing.
    ///
    /// ## What it is
    ///
    /// The playback of the macro a **bookmark** carries, opened under the
    /// **installation key** after the session it belongs to has
    /// authenticated. It is `None` when there is nothing to play: a bookmark
    /// without a startup macro, a macro that could not be opened, or a
    /// playback that is over.
    ///
    /// ## Why it is **one** and not one per pane
    ///
    /// Because a **startup** macro is the one that runs when a session opens,
    /// and the window opens one session at a time in the common case; a
    /// second startup macro would be a second thing the window drives, and
    /// the strip would have to say which of them is playing. The pane is
    /// named in the state, so a macro that plays into a pane that is closed
    /// stops instead of typing into another one.
    startup_macro: Option<StartupMacro>,

    /// The **macro directory** — where the macro files live.
    ///
    /// The path is the **caller's**: `Paths::macros_dir` reads the
    /// `macro.directory` setting and answers it, and the window does not
    /// resolve paths of its own. `None` when the caller named no directory,
    /// and the recorder then says so instead of writing a file somewhere
    /// nobody chose.
    macro_dir: Option<std::path::PathBuf>,

    /// The **recorder** — the recording that is running.
    ///
    /// `None` when nothing is being recorded, and the panel's *Stop* button
    /// says so when it is pressed with nothing running.
    macro_recorder: Option<crate::macro_recorder::Recorder>,

    /// The pane each macro was recorded in by this window, by macro name. The
    /// number in a macro file alone does not say which run it belongs to.
    macro_recorded_panes: std::collections::HashMap<String, crate::pane_tree::PaneId>,

    /// The **macros** this machine has — the names, in the store's order.
    macro_names: Vec<String>,

    /// The **selected** macro, as an index into [`Self::macro_names`].
    macro_selected: Option<usize>,

    /// The macro the **edit panel** is editing.
    ///
    /// The panel asks for the macro's **name**, and the name is the only part
    /// of a macro a person can change today — the steps are recorded and
    /// played. The old name is kept here so the panel can write the macro
    /// under its new name and remove the file it had.
    macro_edit: Option<String>,
    /// The **step editor**'s copy of a macro.
    macro_steps: Option<crate::macro_steps::StepEditor>,
    /// The macro the **export panel** is about.
    macro_export: Option<String>,

    /// The **macro that is playing** into a pane.
    macro_playback: Option<MacroPlayback>,

    /// `main()`'s first line → the first frame that drew.
    ///
    /// `None` until a frame draws, and it stays `None` for a window whose every frame
    /// failed — which is the point: the report then says `first_frame_ms: null` and the
    /// gate reports `NOT MEASURED` rather than a fabricated 0 ms.
    first_frame_at: Option<std::time::Duration>,

    /// The design's mouse configuration and the clipboard, built once.
    ///
    /// One `MouseConfig` and not five fields read per event, so that "which keys does the
    /// mouse read" is answerable by looking at one struct rather than by grepping the
    /// handler. `cfg()` reads it from the `Settings` the caller had, because
    /// `TerminalApp::new` takes no `Settings` and adding one would reach every test.
    pub mouse: crate::mouse::MouseConfig,

    /// The motion throttle.
    ///
    /// **State and not a call**, because the throttle remembers the last position
    /// and the last time: a limiter built per event would let every motion
    /// through, which is the saturation the setting exists to prevent.
    motion_limiter: crate::mouse::MotionLimiter,

    /// The paste settings, resolved by the caller.
    ///
    /// The checks themselves are in `emuterra-termcore` — the crate the CLI
    /// reads too, so the shell and the window cannot disagree about what a
    /// paste contains.
    pub paste_config: crate::paste_dialog::PasteConfig,

    /// The paste that is waiting for an answer.
    ///
    /// The text is held **here** and not in the panel, because the panel is a
    /// drawing and the text is the thing the decision is about: a panel that
    /// held the text would put it into a `ModalRow`, and every projection of
    /// a row (`ModalRow::text`, the status strip, a copy) would carry it.
    pending_paste: Option<crate::paste_dialog::PendingPaste>,

    /// The **AI suggestion** that is waiting for an answer.
    ///
    /// It is held here rather than only in the panel for the reason the paste
    /// is: the panel is a drawing, and the text that *Run here* types is the
    /// thing the decision is about. It is **taken** by
    /// [`Self::ai_panel_button`] before the panel closes, and
    /// [`Self::close_modal`] drops it — a suggestion that was dismissed must
    /// not be run later by a button press that had nothing to do with it.
    pending_suggestion: Option<crate::ai_panel::Suggestion>,

    /// The **AI palette's** action, when one was chosen.
    ///
    /// The palette is a **choice**, and the choice is the fact: the panel is a
    /// drawing of it, and the model call is the AI crate's — this crate does
    /// not depend on it (see [`crate::ai_panel`]'s module comment). So the
    /// window holds the action the person picked and **sends nothing**: the
    /// answer arrives through the CLI's `emt ai …` commands and through
    /// the suggestion panel, which is the AI crate's half of the feature.
    pending_ai_action: Option<crate::ai_palette::Action>,
    /// The open **command palette**, if any (`ui.command_palette_key`).
    command_palette: Option<crate::command_palette::State>,

    /// The **provider** that answers the palette's action.
    ///
    /// `None` until a caller installs one — the product's binary installs the
    /// AI crate's call, and a test installs a fake.
    ///
    /// The call runs on a worker ([`crate::ai_panel::ask_on_a_worker`]), and
    /// [`Self::ai_answer`] is the channel it answers on; the window's thread
    /// polls it in [`Self::tick`] and never waits.
    ai_provider: Option<crate::ai_request::Provider>,

    /// The **auditor** that hears about the **suggestion panel's**
    /// decisions.
    ///
    /// Beside the provider seam and for the same reason: the window
    /// **reports** the decision and the AI side **writes the line** — the
    /// crate does not depend on `emuterra-ai` and must not. `None` until a
    /// caller installs one, and then every decision the panel makes is
    /// reported exactly once: *Run here*, *Reject* and a panel that was
    /// closed without an answer.
    ai_auditor: Option<crate::ai_audit::Auditor>,

    /// The answer channel of the call in flight, if there is one.
    ///
    /// One at a time: the palette opens one panel, and a second request while
    /// the first is unanswered would be two workers racing to open the same
    /// panel. A second choice replaces the first only after the first has
    /// answered (which is when this becomes `None`).
    ///
    /// The **request id** travels with the channel: the answer is given back
    /// the origin that was recorded under it.
    ai_answer: Option<(u64, crate::ai_panel::AnswerChannel)>,

    /// The **requests** that are in flight, keyed by their id — each with the
    /// **origin** it was made for.
    ///
    /// The origin is recorded **when the request goes out** and not read when
    /// the answer comes: the person may have focused another pane in between,
    /// and a command that followed the focus would land on a session the
    /// model never saw.
    ai_requests: std::collections::HashMap<u64, crate::ai_panel::Origin>,

    /// The **next** request id — the window's own counter.
    next_ai_request_id: u64,

    /// The **host** the assistant's request was gathered from — the alias of
    /// the pane the request was made for.
    ///
    /// It is captured when the request goes out, not read when the answer
    /// comes: the person may have focused another pane in between, and the
    /// failure must name the session the request was **about**.
    ai_subject: Option<String>,

    /// The **context the AI palette was opened over**.
    ///
    /// The context menu's *Ask AI…* row hands the palette the **selection**:
    /// the text comes from the selection model itself
    /// ([`emuterra_termcore::selection::Selection::text`]) and not from a
    /// second builder, so the text the assistant would see is the text a
    /// *Copy* would put on the clipboard. `None` means the palette was opened
    /// by the chord, which takes no context; it is **cleared** by every
    /// opening, so a palette opened by the chord cannot inherit the previous
    /// selection's text.
    ///
    /// The window sends the text nowhere: the model call is the AI crate's,
    /// and opening the palette writes **zero** bytes into a session.
    pending_ai_context: Option<String>,

    /// The `OSC 52` policy, resolved by the caller.
    ///
    /// The three numbers are the cap, the confirmation switch and the read
    /// switch — and the **cap** is the same number the engine holds, because
    /// the engine is where the decoding is.
    pub osc52_policy: crate::osc52::Osc52Policy,

    /// The `OSC 52` request that is waiting for an answer.
    ///
    /// The payload is held **here** and not in the panel, for the reason the
    /// pending paste is: the panel is a drawing, and every projection of a row
    /// would carry the payload with it.
    pending_osc52: Option<emuterra_termcore::osc52::Osc52Request>,

    /// The copy's own settings: the limit and the copy-as-the-drag-ends
    /// switch.
    ///
    /// Resolved by the caller, the way [`Self::paste_config`] and
    /// [`Self::osc52_policy`] are.
    pub copy_config: CopyConfig,

    /// A copy that is waiting for an answer.
    ///
    /// `None` when no copy is waiting, and it is what makes the copy panel
    /// closed.
    pending_copy: Option<PendingCopy>,

    /// The clock the throttle counts on, and the moment the window opened.
    ///
    /// A [`std::time::Instant`] rather than a wall clock, because the throttle
    /// measures a **gap** and a gap does not care about the calendar.
    motion_clock: Instant,

    /// The button a program is holding, the **pane** it is holding it in, and
    /// the cell the press happened in.
    ///
    /// The release has to be reported even when the pointer has **left** the
    /// window, and winit's release event carries no position — so the press's
    /// own pane and cell are kept here. `None` means no button is held for the
    /// program, and it is also what stops a second release from being reported.
    ///
    /// The **pane** is kept as well as the cell because the release goes to the
    /// program that got the press: in a split, the active pane is not
    /// necessarily the one the pointer was over.
    held_button: Option<crate::mouse::Button>,
    held_pane: Option<usize>,
    held_cell: Option<(u32, u32)>,

    /// The clipboard, as a trait object so the tests can put a `MemoryClipboard` in it.
    clipboard: Box<dyn crate::clipboard::Clipboard>,

    /// The open context menu, or `None`.
    pub context: Option<chrome::ContextMenuState>,

    /// The **pane** the open context menu belongs to.
    ///
    /// The pane under the pointer when the menu was opened, and the active one
    /// when the pointer was not over a pane. It is the pane the right-click
    /// submenu changes — "that pane only" — and it is held here rather than
    /// asked for again because the menu has the keyboard: a person cannot switch
    /// panes while it is open, so the pane cannot change under it.
    context_pane: Option<usize>,

    /// The **session tab** the open context menu belongs to.
    ///
    /// `Some` only while the *tab* menu is open: the row *Broadcast to this tab*
    /// toggles **this** tab, and the menu is closed before the row runs, so the
    /// answer is kept here for the same reason [`Self::context_pane`] is.
    context_tab: Option<usize>,
    /// The tunnel row (an index into the panel's order) the open menu belongs to.
    context_tunnel: Option<usize>,
    /// The macro row (an index into the panel's list) the open menu belongs to.
    context_macro: Option<usize>,
    /// A split of an ssh pane opens a local shell instead of the same host.
    split_local: bool,

    /// The **pane** the open context menu's *Split Here* row cuts.
    ///
    /// The pane under the pointer when the menu was opened, kept apart from
    /// [`Self::context_pane`] because that one is **cleared before the row is
    /// carried out** — the menu is closed first, and then the row runs. A row
    /// that needs to know which pane the pointer was on cannot ask a field that
    /// has already been emptied, so the answer is kept here.
    context_split_pane: Option<usize>,

    /// The **point** the open context menu was opened at, in window pixels.
    ///
    /// The menu's *Select Word* and *Select Line* rows select **at the point
    /// the menu was opened** — the same place a double click and a triple
    /// click would select at — and the menu is **closed** before the row is
    /// carried out, so the point cannot be asked for afterwards.
    ///
    /// It is a **separate field** from [`Self::context`] for the same reason
    /// [`Self::context_pane`] is: the menu's own state is a drawing, and the
    /// drawing is gone by the time the row's effect is carried out.
    context_point: Option<(f32, f32)>,

    /// The menu bar's **open drop-down**, or `None`.
    ///
    /// A panel over the window that takes the keyboard while it is open, exactly as
    /// the context menu does — and it is a **separate** field from [`Self::context`]
    /// because the two are different panels: the bar's menu is opened by the bar and
    /// the context menu by the pointer, and a window that let both be open at once
    /// would have two panels fighting over the keyboard.
    pub menu_bar: Option<crate::menu_bar::OpenMenu>,

    /// Whether the open drop-down was opened by the **pointer's arrival** and not
    /// by a click.
    ///
    /// **Why the flag exists.** Two rules the wave put into the bar cannot both
    /// hold with a real mouse: "the pointer arriving on another label **switches**
    /// to it" and "a click on the **same** label **closes** it". The pointer
    /// always arrives **before** the button is pressed, so "click *Sessions*, then
    /// click *View*" was: the pointer's arrival opens the **View** menu, and the
    /// press that follows is then a click on the **same** label — which closed it.
    /// The specification's rule ("a click on ANOTHER menu-bar label opens that
    /// menu") was **not reachable with a mouse**; it was reachable from a test,
    /// because the test called `click_menu_bar_row` directly and never moved the
    /// pointer first. **The test was green and the program was not.**
    ///
    /// **The decision: the click decides.** A menu opened by a click closes when
    /// the same label is clicked again; a menu opened by the pointer's arrival
    /// **stays open** on the first click (and becomes "opened by a click" from
    /// then on, so the next click closes it). That is what Windows does.
    ///
    /// It is **state of the window** and not a field of the menu bar's table, and
    /// it is set in **one** place per path — [`Self::open_menu_bar`] clears it and
    /// the pointer's path sets it — so the two cannot disagree.
    menu_bar_opened_by_hover: bool,

    /// When the pointer arrived on the sidebar's **edge**, or `None` when it is not
    /// there.
    ///
    /// The clock the tooltip's delay is counted from. `None` is the state for every
    /// pointer that is not on the edge, and the distinction is the point: a clock
    /// started at construction would make the tooltip appear on its own.
    edge_hover_since: Option<Instant>,

    /// The pointer's hover over a **badge**, and the clock its tooltip counts
    /// from.
    ///
    /// ## Why its own field and not a second clock on the edge's
    ///
    /// Because they are two different questions: the edge's hint is about the
    /// edge (*drag to resize · double-click to hide*) and the badge's is about
    /// the badge (*this host is reached through a ProxyJump*). A badge sits
    /// **inside** the sidebar and the edge is its right border, so the pointer
    /// is never on both — but the two clocks are still two clocks, because one
    /// field cannot hold two answers.
    ///
    /// The **delay** is the same setting (`ui.tooltip_delay_ms`) — one hover
    /// delay in the program, not two.
    badge_tooltip: crate::badge_tooltip::BadgeTooltip,
    /// The hover over a **host row** and the clock its tooltip counts from:
    /// the same rule as a badge's, keyed by `(row, 0)`.
    host_tooltip: crate::badge_tooltip::BadgeTooltip,
    /// The hover over a row of the **Settings page**, by the same clock: the
    /// row's help while the page's help is collapsed.
    setting_tooltip: crate::badge_tooltip::BadgeTooltip,
    /// Where a host's facts for its tooltip come from — the caller's, since
    /// the window reads no file. `None`: no host tooltip.
    host_summary_source: Option<std::sync::Arc<HostSummarySource>>,
    /// The last host's facts, so a tooltip that stays up is not read again
    /// on every frame. Emptied when the tree is read again.
    host_summary_cache:
        std::sync::Mutex<Option<(String, Option<emuterra_session::host_summary::HostSummary>)>>,

    /// How long the pointer has to rest on the sidebar's edge before its tooltip
    /// appears — `ui.tooltip_delay_ms`, handed over by the caller.
    ///
    /// A **field and not a read of the schema**, because the window owns no
    /// settings.
    tooltip_delay_ms: u64,

    /// Text to put in the pane once the window is open.
    ///
    /// `None` until a caller says — and it is **not** a setting and it is
    /// never persisted: it is a screenshot's and a test's way of putting
    /// something on the screen without a program to print it.
    pending_text: Option<String>,

    /// The scrollback's last fault, as it was when the status strip was told.
    ///
    /// The history says what went wrong — a file that could not be read back,
    /// a directory that could not be written to — and the strip has to say it
    /// **once**, when it happens. The field is what makes "once" possible: a
    /// fault that is still there in the next frame must not fight with the
    /// sentence a person asked for.
    last_scrollback_fault: Option<String>,

    /// The font size a `Ctrl+wheel` asked for, waiting for the atlas to be rebuilt.
    ///
    /// `Option<f32>` and not a field that is written straight into `chrome.font_px`: the
    /// glyph atlas is rasterised at the physical size, and writing a new size into the
    /// metrics without re-rasterising draws the **old** glyphs at the **new** cell size —
    /// every character clipped. So the request is recorded and acted on where the atlas can
    /// be rebuilt, and the status strip says which of those happened.
    pub zoom_pending: Option<f32>,

    /// The images currently on the grid, ready to be put on the `Chrome`.
    ///
    /// Rebuilt by [`TerminalApp::drain_images`] on every frame that has new
    /// output, and **empty otherwise**: an image the user has scrolled away from
    /// must not keep a texture alive for ever, and a list that only grows is a
    /// leak with a picture next to it.
    image_quads: Vec<emuterra_termgpu::pipeline::ImageQuad>,

    /// The images **anchored** to the text: each is a pane, a column and an absolute line,
    /// so it scrolls with its rows and goes when the terminal erases the screen.
    /// [`TerminalApp::refresh_image_quads`] turns them into `image_quads` every frame, and
    /// draws none while a page covers the terminal.
    image_anchors: Vec<ImageAnchor>,

    /// Where a refused image was, and what to write there instead.
    ///
    /// `(column, row, text)`. The text is the **user's** `images.placeholder`
    /// value, taken at the moment of the refusal — not re-read every frame,
    /// because a placeholder that changed when the user changed a setting would
    /// be a placeholder for an image that was never refused.
    image_placeholders: Vec<(u16, u16, String)>,

    /// The design's four settings, read once. The default is the schema's.
    image_config: crate::images::ImageConfig,

    /// The image a click landed on, and the only input to `Enter` → "image
    /// actions".
    ///
    /// `Option<ImageId>` and not a row and a column: a click is hit-tested against
    /// the **frame that was drawn** ([`crate::image_actions::image_at`], given the
    /// same geometry the painter used), so the handle refers to what the user
    /// could see rather than to a position that has since scrolled.
    focused_image: Option<emuterra_termgpu::image::ImageId>,

    /// `--menu-verify`: how many frames to draw before proving the menu.
    menu_proof_frames: Option<u32>,
    /// `--menu-bar-verify`: how many frames to draw before proving the menu bar's
    /// drop-down is painted.
    menu_bar_proof_frames: Option<u32>,

    /// `--panel-verify`: how many frames to draw before proving the panel's
    /// **dim**.
    ///
    /// The proof is that a panel dims the
    /// bands around it and does not dim its own, and both halves are read off
    /// the surface rather than off the state that says a panel is open.
    panel_proof_frames: Option<u32>,

    /// `--selection-verify`: how long to wait for a **drag** to make a selection,
    /// then how many pixels of `terminal.selection_color` the terminal band
    /// holds.
    ///
    /// A counter and not a state: the drag comes from the display server, so the
    /// window cannot arrange it and must wait for it. When the counter runs out
    /// without a selection, the run says what was missing and exits non-zero.
    selection_proof_frames: Option<u32>,

    /// The **demo state** a capture asked for (`--demo-state`), applied once the
    /// pane exists.
    ///
    /// A **state** for a photograph, not a feature: the gallery's Windows
    /// captures of a selection, a search and copy mode need those states, and a
    /// drag or a chord cannot be driven into a `PrintWindow` capture. The state
    /// goes through the window's **own** functions (`set_selection`,
    /// `toggle_search`, `run_search`, `enter_copy_mode`), so a picture of a
    /// window the functions do not agree with would be caught by the window's
    /// own tests.
    pending_demo_state: Option<String>,

    /// How many frames a pending demo state has been tried for.
    ///
    /// Bounded so a state that cannot be built is a message and an ordinary window,
    /// never a run that waits for ever. The bound is generous because one state
    /// (`sftp-download`) waits for a **real** SSH fixture's channel and listing,
    /// which is a second or two on a load a CI machine may have.
    demo_attempts: u32,

    /// `--shot PATH`: write the frame the window is showing, as a **PNG source**.
    ///
    /// A **capture** flag and not a product one: it is how a build that a person
    /// cannot photograph on Linux (a wgpu surface is not in the root window's
    /// image) is still photographed — the window reads its **own** swapchain back
    /// and writes the pixels it drew. The bytes are a `P6` PPM, which is a header
    /// and three bytes a pixel: `ci/linux-capture.sh` converts it to a PNG with
    /// the standard library, so no image encoder is linked into the product for a
    /// picture.
    shot: Option<Shot>,

    /// Frames a pending shot has been deferred for, waiting on the demo state.
    shot_deferred: u32,

    /// `--capture-readback DIR`: answer the **presented-capture handshake** in DIR
    /// with the readback of the frame the window is showing.
    ///
    /// To answer "is what the person sees what we drew?" the two pictures have to
    /// be of the **same frame**, which is what [`crate::capture`]'s request/answer
    /// files arrange: the driver asks, the next drawn frame photographs itself, and
    /// the driver copies that frame's rectangle out of the desktop a few
    /// milliseconds later.
    ///
    /// The window stays up — unlike `--shot`, which writes one picture and exits —
    /// because the whole point is that a second camera looks at the same moment.
    readback_capture: Option<std::path::PathBuf>,

    /// `--scroll-verify`: the two phases of the scrollback proof.
    ///
    /// Not a counter, because this proof cannot be "draw N frames and look": its subject is
    /// what happens **between** two readbacks, and between them a person (or `ci/mouse-demo.sh`
    /// acting for one) has to scroll back and type a command. See [`ScrollProof`].
    scroll_proof: Option<ScrollProof>,

    /// The viewport offset the last frame saw, so `--scroll-verify` can tell that the **view has
    /// stopped moving** rather than merely that it has moved.
    last_viewport: usize,

    /// `--zoom-verify`, phase one: how many frames to draw before applying the zoom.
    zoom_proof_frames: Option<u32>,

    /// `--zoom-verify`, phase two: how many frames to draw after applying it, so that the
    /// shell has redrawn at the new size and the surface being read is the settled one.
    zoom_readback_frames: Option<u32>,

    /// The sizes `--zoom-verify` is comparing, kept across the two phases.
    zoom_before_pt: f32,
    zoom_after_pt: f32,

    /// `--zoom-verify`: the chrome as it was **before** the zoom, kept so the menu bar's
    /// pixels can be compared with the ones the zoom left.
    ///
    /// Kept as a value rather than as a set of pixels because `render_and_read` strips the
    /// readback's row padding, so a band is addressable arithmetic on it — and keeping the
    /// chrome itself means the comparison asks the real question (the same labels, the same
    /// sizes, drawn twice) instead of comparing two pictures a person would have to judge.
    zoom_chrome_before: Option<emuterra_termgpu::pipeline::Chrome>,

    /// The ink measured **before** the zoom, while the renderer was still at the old size.
    zoom_ink_before: u64,

    /// The grid's size before the zoom, to show that it shrank.
    zoom_cells_before: (u16, u16),

    /// The **selection** in the terminal, and the pane it belongs to.
    ///
    /// The selection is **dropped** rather than moved when it stops meaning
    /// what it meant: a reflow re-lays the rows (the epoch moves), the
    /// alternate screen takes the rows over, or the lines themselves are
    /// trimmed away. [`TerminalApp::selection`] is the accessor that applies
    /// that rule, and the frame path is what drops the stale one.
    pub selection: Option<emuterra_termcore::selection::Selection>,

    /// The pane the selection belongs to.
    ///
    /// A selection names lines by their **ids**, and the ids are the pane's
    /// own: two panes are two terminals, and the same id in two of them names
    /// two different texts. So the selection and the pane it was made in travel
    /// together, and a pane that is closed takes its selection with it.
    ///
    /// The pane is named by its **identity** ([`crate::pane_tree::PaneId`]) and
    /// never by its index: closing a pane shifts every pane above it down, and
    /// an index that outlived the pane it named would highlight — and copy —
    /// another terminal's text (CODE-A-2).
    selection_pane: Option<crate::pane_tree::PaneId>,

    /// The drag in progress in the terminal band.
    ///
    /// `None` when no drag is in progress. It holds the **anchor** (where the
    /// press was), the **mode** the drag selects and whether the pointer has
    /// actually moved — the last one is what tells a click (which clears the
    /// selection) from a drag (which makes one).
    selection_drag: Option<TerminalDrag>,
    /// The cell a recorded press began at, until its release (a drag's start).
    macro_press: Option<(u32, u32)>,

    /// The click streak in the terminal band: how many clicks in a row, and
    /// when the last one was.
    ///
    /// A **double click** selects a word and a **triple click** selects the
    /// line, so the count has to be remembered — and it is remembered **here**
    /// and not in [`Clicks`], whose two values answer a different question
    /// (whether a *pair* of clicks opens a session in the tree).
    selection_clicks: Option<(Instant, u32, emuterra_termcore::selection::Point)>,

    /// Whether the press that is down made its selection by a double or
    /// triple click, so the release copies it under `terminal.copy_on_select`.
    selection_by_click: bool,

    /// The characters that are **part of** a word, from
    /// `terminal.double_click_word_chars`.
    ///
    /// A `String` and not a `&'static str`, because the characters come from
    /// the person's own settings file. It is a field of the window and not of
    /// [`crate::mouse::MouseConfig`], which is a `Copy` type — and a `Copy`
    /// struct with a `String` in it is a trap.
    selection_word_chars: String,

    /// The **copy-mode machine**, while the mode is on.
    ///
    /// `None` when the mode is off, and it is the mode's own state: a cursor,
    /// a selection and a pending key prefix. The machine is
    /// [`crate::copy_mode::CopyMode`] and it is **pure** — it never touches
    /// the program, so every rule in it is a test with no display server.
    ///
    /// The window owns the **mode** and not the machine's rules: it hands the
    /// machine the key and the grid, and it does what the machine's answer
    /// says — move the view, paint the cursor, copy the text, run the search.
    copy_mode: Option<crate::copy_mode::CopyMode>,

    /// Whether copy mode is **available** at all (`terminal.copy_mode_keys`).
    ///
    /// The setting was in the schema from the beginning and **nothing read
    /// it**, so the program promised a mode it did not have. It is read here
    /// and **only** here: with it off, the chord belongs to the program again
    /// and the mode cannot be entered.
    copy_mode_enabled: bool,

    /// The caret's three settings: shape, whether it blinks, and the period.
    ///
    /// Resolved by `main.rs` from the schema and handed over, for the reason every
    /// other value in this struct is. What a caller that does not hand one over
    /// gets is the **schema's** own, read through
    /// `CursorConfig::from_settings(&Settings::default())`, so there is no second
    /// place the default lives.
    caret: crate::cursor::CursorConfig,

    /// When the last keystroke was **accepted**, and the clock the blink runs on.
    last_input: std::time::Instant,

    /// Whether the window has the keyboard, from `WindowEvent::Focused`.
    ///
    /// **`true` before the first event, deliberately.** winit does not promise a
    /// `Focused(true)` when a window opens, and starting at `false` would draw a
    /// hollow cursor over the first prompt — a window that says "I am not
    /// listening" to somebody who has just clicked into it.
    focused: bool,

    /// Whether the last frame drew a **lit** cursor, so the next one only redraws
    /// when that has changed.
    cursor_lit: bool,
    /// Whether the **next** frame is the caret's **alone**.
    ///
    /// ## What it is
    ///
    /// The caret's blink asks for a frame, and nothing else does — and a
    /// frame that redraws the whole surface for one cell is a frame that
    /// costs the whole surface. So the blink's frame carries the **caret's
    /// cell** as its damage and nothing else, and this flag says that the
    /// blink is the only reason the frame is asked for.
    ///
    /// ## Who clears it
    ///
    /// Every other reason: the tick's own answer, the scrollbar's fade, the
    /// tooltip, the badge's tooltip, the animator and the proofs. And the
    /// **loud** asks — a key, a click, a resize — which change the window's
    /// own state and are counted in [`Self::redraw_requests`].
    caret_only_frame: bool,
    /// The **parts** of the last frame — the chrome, the hit map and the
    /// accessibility tree.
    ///
    /// ## Why they are kept
    ///
    /// Because a **caret's** frame changes one cell and nothing else, and the
    /// chrome — the bands, the labels and the hit map — is the same chrome.
    /// Building it again is a cost a frame that changes one cell does not
    /// need to pay, and the **hit map** is the window's own answer to "what
    /// is where", which has not changed either.
    ///
    /// `None` until the first frame has been built.
    frame_cache: Option<FrameParts>,
    /// One pending frame that briefly tints the active pane after a visual BEL.
    bell_flash_pending: bool,
    /// How many times the **chrome** has been built.
    ///
    /// The counter is the **proof** that a frame which changed one cell did
    /// not rebuild the chrome: the number does not move, and a test reads it
    /// without a surface.
    chrome_builds: u64,
    /// The **clock** the frame being built shows, and the one the last drawn
    /// frame showed.
    ///
    /// The status strip's time changes every second and **nothing asks for a
    /// frame** when it does: the clock is drawn from the clock, and the
    /// window only draws when something asks. So the two are compared, and a
    /// frame whose clock is a new one redraws the **strip** — otherwise the
    /// clock on the screen would freeze while the caret blinked.
    frame_clock: String,
    last_drawn_clock: String,
    /// How many times a **loud** redraw had been asked for when the last
    /// frame was drawn.
    last_drawn_redraws: u64,

    /// The last render error, kept so it can be **read** rather than dropped.
    ///
    /// `let _ = render_one_frame_of(...)` was in the draw path and swallowed every
    /// failure: a window whose frames were all failing looked exactly like a window that
    /// was working, because nothing was drawn either way and nothing said so. The count
    /// above says how many; this says what.
    pub last_render_error: Option<String>,
    /// When the RSS was last written to the log. `None` before the first sample.
    last_rss_log: Option<std::time::Instant>,

    /// The interval from `ui.rss_log_seconds`. Zero means the sampler is off.
    rss_log_every: std::time::Duration,

    /// Whether a `--*-verify` proof's window has stopped moving, and how far off the last
    /// viewport it saw. See [`Settle`] and [`PROOF_SETTLE_MS`].
    settle: Settle,
    /// How long a readback waits for the window to stop moving, from `--settle-ms`.
    settle_ms: u64,
    /// The settle wait of the zoom proof, once its frame counter has run out. `None` outside
    /// `--zoom-verify`.
    zoom_settle: Option<ZoomSettle>,

    /// What the grid held at the **first** reading — its first and last non-empty row, how
    /// many rows have text, and its fingerprint — kept so the second can print what both ink
    /// counts were *of*. See [`Self::grid_edges`] and [`Self::grid_subject`].
    zoom_text_before: GridSubject,

    /// The glyph the zoom proof asks the atlas about, and what the atlas held for it **before**
    /// the zoom. Recorded here because the "before" size is gone after `set_font_size` — the
    /// atlas is rebuilt, which is the whole point.
    zoom_probe: Option<AtlasProbe>,
    zoom_atlas_before: Option<emuterra_termgpu::AtlasEntry>,

    /// Where the RSS line goes. `None` until something opens one, and a window with no
    /// log file still has an overlay.
    rss_sink: Option<std::fs::File>,

    /// The `settings.toml` this window may **write**.
    ///
    /// The write goes through [`emuterra_session::Settings::update`] — the CLI's own call —
    /// so the two cannot overwrite each other: it loads, sets and writes under the file
    /// lock.
    ///
    /// `None` for an application built without one, which is every test that is not about
    /// persistence; [`Self::persist`] says so in the note rather than inventing a path,
    /// because a window that quietly wrote a second settings file beside the real one would
    /// be a configuration nobody ever edits again.
    settings_path: Option<std::path::PathBuf>,
    /// The connect settings the connector reads per connect (CODE-A-5).
    live_connect: Option<LiveConnect>,
    /// The last ten successful connections, containing labels and times only.
    recent_connections: Vec<emuterra_session::recent_connections::RecentConnection>,

    /// The `window.toml` this window reads and writes.
    ///
    /// Handed over by `main.rs` from the paths it **composed** — for a capture
    /// that is the capture directory's file, so the run neither reads nor
    /// overwrites the person's own remembered geometry. `None` for an
    /// application built without one (every test that is not about the file):
    /// the creation then falls back to the platform's path in [`Self::open`].
    geometry_path: Option<std::path::PathBuf>,
    /// When the geometry is written while the window runs.
    geometry_watch: crate::geometry::GeometryWatch,
    /// Where the round-robin of the **background** panes' pump starts next frame.
    pump_rotor: usize,
    /// Another writer of `settings.toml` (`emt config set`): live keys apply at once.
    settings_watch: SettingsFileWatch,
    /// Watches `bookmarks.toml` for another writer, so the sidebar follows the command line.
    bookmarks_watch: FileChangeWatch,

    /// The width the sidebar had when it was collapsed.
    ///
    /// Not a setting: it is what `ui.sidebar_width` holds, read back out of
    /// [`Self::chrome`] before the collapse zeroed it. Kept here so a collapse and an
    /// expand within one session are symmetric — the toggle would otherwise have to
    /// remember it somewhere and this is the somewhere.
    sidebar_restore: f32,

    /// Whether the sidebar's current collapse was produced by the **auto** rule,
    /// so growing back past the working width restores it.
    ///
    /// A manual collapse leaves this `false`: the window does not reopen what the
    /// person closed by hand. The auto rule only undoes its own collapse.
    sidebar_auto_collapsed: bool,
    /// Whether the person opened the sidebar **by hand** during the current narrow
    /// episode.
    ///
    /// While `true` the auto rule does not re-collapse it — no fighting the user —
    /// and the window crossing the working width is what clears it.
    sidebar_manual_narrow: bool,
    /// The narrowness of the last size the auto rule saw, or `None` before the first
    /// frame.
    ///
    /// `None` makes the first frame a **baseline**, not a crossing: a window opened at
    /// a size keeps the sidebar the persisted preference asks for, and it is a resize
    /// across the working width that collapses and restores. `Some` afterwards, so a
    /// crossing — not every frame — is what acts.
    sidebar_was_narrow: Option<bool>,

    /// Where a splitter drag **began**, in window pixels.
    ///
    /// `None` when no drag is in progress, and the reason a `CursorMoved` can be told
    /// apart from a drag step: a person moving the pointer across the sidebar must not
    /// resize anything. The drag is relative to this value —
    /// [`crate::splitter::splitter_drag`] takes it — so grabbing the edge 3 px off its
    /// centre does not teleport it.
    ///
    /// The sidebar's own drag reads `.0` and the other is simply not used by it, which
    /// is why this is one field rather than an `x`, a `y` and a choice between them.
    drag_from: Option<(f32, f32)>,
    /// The sidebar's width when the drag began, in pixels.
    ///
    /// Half of the drag's origin with [`Self::drag_from`]: the pointer's travel is applied
    /// to the edge **as it was**, and reading the current layout instead makes every step
    /// re-add the last one — an edge that accelerates away from the pointer. The test that
    /// found it is named on [`chrome::splitter_at`].
    drag_start_width: f32,
    /// How far below the top of the session tree's thumb the button went down, so the
    /// thumb stays under the pointer where it was grabbed.
    tree_thumb_grab: f32,
    /// The part of a line a touchpad has moved and the view has not, yet
    /// ([`Self::whole_touchpad_lines`]).
    touchpad_rest: f32,

    /// Which pane's cut a drag is moving, or `None` for the sidebar's edge.
    ///
    /// **Separate from [`Self::pressed`]** because it is the drag's *origin*, not its
    /// current target: a divider is 6 px wide and the pointer is tens of pixels away
    /// from it three steps into the gesture, so "what the pointer is over" cannot say
    /// which cut is being dragged. `None` is the sidebar, which is what every window
    /// that has never been split has.
    drag_split: Option<usize>,

    /// The cut's **ratio when the button went down**, or `None` outside a divider
    /// drag.
    ///
    /// The divider's half of [`Self::drag_start_width`], and the reason is the same:
    /// [`crate::split::drag_ratio`] rebuilds the splitter at this ratio and adds the
    /// pointer's **total travel since the press**. Rebuilding it from the *current*
    /// ratio re-adds every earlier step, so the divider accelerates away from the
    /// pointer.
    ///
    /// `None` for the sidebar's drag and for a direct call to
    /// [`Self::drag_divider_to`] with no press, which keeps the older one-step
    /// meaning of a call that names its own `from`.
    drag_start_ratio: Option<f32>,

    /// Whether what is typed goes to **every** pane.
    ///
    /// ## Why a field and not a setting
    ///
    /// A `settings.toml` holding this would make a window start up broadcasting, which
    /// is the one thing a flag with this much reach must never do by accident — and it
    /// is why [`broadcast_targets`] is asked with this value rather than read from a
    /// `Settings` the window does not own.
    ///
    /// ## Why it starts `false` **twice**
    ///
    /// Because [`Self::new`] and [`Self::with_session`] spell their fields out
    /// separately, and a flag initialised in only one of them is `false` in one
    /// constructor and *whatever the struct default is* in the other. Both spell it out,
    /// and `broadcast_is_off_until_it_is_asked_for_and_never_persists` asks each.
    broadcast: bool,

    /// Which **session tabs** the broadcast writes to.
    ///
    /// ## Why a set of tabs and not "every pane"
    ///
    /// All tabs are selected when they open, so the default is the old behaviour — every
    /// pane — and deselecting one is what makes the mode useful.
    ///
    /// ## Why session-tab indices and not pane indices
    ///
    /// Because a tab holds a **tree** of panes: the selection is a property of the tab, and
    /// every pane of a selected tab receives (a split does not change the set's meaning).
    /// The indices are the **session** tabs', so Home and the Files tab — which own no
    /// session — can never be in it. They are kept consistent by `tab_closed` on every
    /// close and by `add_pane` on every open.
    ///
    /// It is **session state** and never written to `settings.toml`, for the reason
    /// [`Self::broadcast`] gives.
    broadcast_tabs: std::collections::BTreeSet<usize>,

    /// The window's **view mode**: the ordinary window, or the grid of tiles
    /// that *MultiExec* and *View → Tile tabs* open.
    ///
    /// ## Why one field and not a `tiling: bool`
    ///
    /// Because leaving the grid must restore the **exact** previous view, and
    /// the tile view carries the page, the preset and the view it came from.
    /// A flag would have to keep those beside it, and two fields that describe
    /// one mode are how a window ends up half in it.
    view: crate::tile_view::ViewMode,

    /// A **held** tile-page arrow.
    ///
    /// The same [`TabScrollHold`] the tab strip's arrows use, and for the same
    /// reason: click-and-hold is one gesture, and a page arrow
    /// that moved a page per frame would be a page nobody can stop on.
    tile_page_hold: Option<TabScrollHold>,

    /// Which **session tab** the strip's scroll window starts at.
    ///
    /// The person's request; the hit map clamps it (see
    /// [`crate::chrome::HitMap::tab_scroll`]). `0` is the first session tab, and
    /// the pinned Home tab is never scrolled.
    tab_scroll: usize,

    /// A **held** scroll arrow: which way and when the next step is due.
    ///
    /// `None` when no arrow is held. The first step happens on the press; this is
    /// what makes holding it repeat one tab at a time, on the window's own tick so
    /// a held arrow keeps moving while nothing else happens.
    tab_scroll_hold: Option<TabScrollHold>,

    /// Whether only `Enter` is broadcast and the rest of a keystroke goes to the focused
    /// pane alone.
    ///
    /// ## Why this one **is** a setting and the flag beside it is not
    ///
    /// Honoured rather than left dead, because a person who sets
    /// `keyboard.broadcast_enter_only = true` and then watches every letter they type go
    /// to four machines has been told the opposite of what their own file says.
    ///
    /// Handed over by `main.rs` from the schema, for the reason every other value in this
    /// struct is.
    broadcast_enter_only: bool,

    /// The broadcast's **synchronised scrolling**.
    ///
    /// The rule itself is [`crate::scroll_sync::ScrollSync`] — a pure model with no
    /// window in it — and this field holds it. The window's part is to **ask** the
    /// model ("the source moved `n` lines back") and to **carry out** the answer
    /// ("put that pane `n` lines back"), and both of those are places where a
    /// mistake is invisible: a pane that silently did not follow looks exactly like
    /// a pane with nothing to show.
    ///
    /// Empty until the broadcast is turned on, because a window that is not
    /// broadcasting has no followers: the panes scroll on their own, and the
    /// broadcast's *input* is the only thing it changes.
    scroll_sync: crate::scroll_sync::ScrollSync,

    /// The pane that is the **source** of the synchronised scrolling.
    ///
    /// ## Why the source is fixed while the broadcast is on
    ///
    /// Because the source is the pane whose scroll **the others follow**, and a
    /// source that changed with the focus would have no meaning: the focused pane
    /// is the only pane a wheel reaches, so a source that followed the focus would
    /// make the *source's* scroll and the *follower's* scroll the same event, and a
    /// follower could never be "scrolled by hand".
    ///
    /// So the source is **the pane that had the focus when the broadcast was turned
    /// on**, and it stays the source until the broadcast is toggled again. A pane
    /// that is not the source and that the person scrolls by hand **leaves the
    /// synchronisation** and the status strip says so.
    scroll_source: Option<usize>,

    /// The shape the window's cursor was last given.
    ///
    /// Kept so [`Self::sync_pointer_shape`] only calls `set_cursor` when the answer
    /// **changed**: winit reports a `CursorMoved` per motion, and asking the window to
    /// change its cursor dozens of times a second is work for nothing.
    cursor_icon: crate::splitter::PointerIcon,

    /// The URL under the pointer, and the one the status strip shows.
    ///
    /// **`None` when the pointer is not over a URL**, which is the state the
    /// pointer's shape and the status strip both ask about. It is recomputed
    /// on every pointer motion, and a change of it is a change a person can
    /// see — so [`Self::on_pointer_moved`] counts it as a change and asks for
    /// a frame.
    ///
    /// The string is the **whole** URL, including the part a wrap put on the
    /// next row, so the text the bar shows is the text that would open.
    hover_url: Option<String>,

    /// Which gesture opens a URL — `terminal.url_open_modifier`.
    ///
    /// Handed over by `main.rs` from the schema, for the reason every other
    /// value in this struct is.
    url_modifier: crate::urls::UrlOpenModifier,

    /// Whether the URLs are underlined — `terminal.url_underline`.
    ///
    /// It is the **Underline slot** of the highlighting, so this is what turns
    /// the underline off and nothing else: the words the definition colours
    /// are still coloured.
    url_underline: bool,

    /// The door the operating system is behind.
    ///
    /// **A trait and not a call**, because a test must never launch anything:
    /// the tests install their own opener and ask what it was asked to open.
    /// The shipped binary installs [`crate::urls::SystemOpener`] in `main.rs`.
    url_opener: crate::urls::SharedOpener,
    /// The door the operating system is behind for a **file**.
    ///
    /// The **sibling** of [`Self::url_opener`]: the diagnostics panel opens the
    /// config's own file, and a test must be able to ask what it was asked to
    /// open without an editor coming up. The shipped binary installs
    /// [`crate::urls::SystemFileOpener`] in `main.rs`.
    file_opener: crate::urls::SharedFileOpener,
    /// The bell's sound. Silent until the program installs the system's one.
    system_bell: fn(),
    /// The **SSH config diagnostics** — the **page's** model, when its tab is
    /// open.
    ///
    /// The findings are the model's own type and the page draws **them**: the
    /// panel's rows were a **second** copy of the findings, and a copy drifts.
    /// The model's presence is the tab's presence — the page is a tab, and a
    /// tab that is not in the strip is not a page.
    diagnostics: Option<crate::diagnostics_page::DiagnosticsPage>,
    /// The **Keybindings page**, when its tab is open.
    ///
    /// The table and the recording are held **here** and not in a drawing,
    /// for the reason the diagnostics' findings are: a row of the list is an
    /// action and a sequence — not the recording the window answers the
    /// page's questions with.
    ///
    /// The keybindings **panel** was a modal sheet; the page is a tab in the
    /// strip, drawn over the terminal.
    keybindings_page: Option<crate::keybindings_page::KeybindingsPage>,
    /// The **notices** — the facts that are on the screen for a moment.
    ///
    /// A **fact** and not a **question**: a transfer finished, a key was
    /// saved, a host key was pinned. It arrives, is seen and goes away — it
    /// never takes the keyboard and never waits for an answer.
    notices: crate::notice::NoticeStack,
    /// The one reversible deletion the Undo notice currently names.
    undo_delete: Option<UndoDelete>,
    /// The **clock** the notices' ages are measured on.
    ///
    /// The window's **own** clock — the same kind as the password's reveal
    /// and the clipboard's clearing are measured on — and the **one** clock
    /// the notices are compared against. A notice's age is only ever read
    /// against this clock, and a second timeline would be a second answer to
    /// "how long has this fact been on screen".
    notice_clock: std::sync::Arc<dyn crate::host_details_dialog::Clock>,
    /// The first press of a two-step chord that is waiting for its second, and when it
    /// stops waiting (`keyboard.chord_timeout_ms`). Swallowed: it never reached the shell.
    chord_pending: Option<(Key, std::time::Instant)>,
    /// The **Commands page**'s model.
    ///
    /// The rows are the pane's **own** commands, and the **prompt** each one
    /// ran at is in its row — so the page holds **one** copy of a command and
    /// the jump answers from it. The model's presence is the tab's presence: a
    /// page is a tab, and a tab that is not in the strip is not a page.
    commands_page: Option<crate::commands_page::CommandsPage>,
    /// The **pane behind** the Help page — the one the page was opened over.
    ///
    /// The Help page's tab owns **no session**, and the terminal behind it
    /// does: the pane the person was looking at when the page opened. It is
    /// an **identity**, so a tab closed while the page is open cannot hand
    /// this answer to another session.
    help_behind: Option<crate::pane_tree::PaneId>,
    /// The **pane behind** the Diagnostics page — the one the page was opened
    /// over.
    ///
    /// The same rule as the Help page's and the Files page's: a page owns no
    /// session, and the shell behind it keeps taking the keys the page does
    /// not want.
    diagnostics_behind: Option<crate::pane_tree::PaneId>,
    /// The **pane behind** the Commands page — the one the commands are of.
    ///
    /// The page's tab owns no session, and the terminal behind it does: the
    /// pane the person was looking at when the page opened. It is an
    /// **identity**, so a tab closed while the page was open cannot hand this
    /// answer to another session — and the **jump** goes to that pane's
    /// prompt, because the page's rows are that pane's commands.
    commands_behind: Option<crate::pane_tree::PaneId>,
    /// The **shell-integration panel**.
    ///
    /// The panel's model is held **beside** the modal and not inside it, for
    /// the reason the commands are: the modal is a **drawing**, and the
    /// panel's model is the world it was built from — the status of every
    /// shell, the diff of the pending change and the shell the panel is
    /// about.
    shell_integration: Option<crate::shell_integration_dialog::ShellIntegrationPanel>,
    /// Where the **shell-integration panel** works.
    ///
    /// The home and the settings file, handed over by the caller: the window
    /// owns no paths of its own, and a test that could not point the panel
    /// at a **temporary** home would be a test that reads the developer's
    /// own `~/.bashrc`.
    ///
    /// `None` means "ask the operating system", which is what the real
    /// window does.
    shell_env: Option<crate::shell_integration_dialog::ShellIntegrationEnv>,
}

/// A deleted record held only in this window until its Undo notice expires.
pub(crate) enum UndoDelete {
    Bookmark(emuterra_session::bookmarks::Bookmark),
    Folder(emuterra_session::bookmarks::Folder),
    Tunnel {
        stored: emuterra_session::bookmarks::TunnelSpec,
        runtime: emuterra_tunnels::TunnelSpec,
    },
    Macro(emuterra_session::macros::Macro),
}
mod ai;
mod broadcast;
mod clipboard;
mod demo;
mod demo_panels;
mod dialog_host;
pub use dialog_host::dialog_windows_active;
mod events;
mod fields;
mod files;
mod forwards;
mod images;
mod init;
mod ipc;
mod keyboard;
mod keys;
mod lifecycle;
mod macro_defs;
mod menus;
mod modals;
mod mouse;
mod notes;
mod osc52;
mod pages;
mod pane;
mod panes;
mod prompt;
mod proof;
mod render;
mod scroll;
mod search;
mod selection;
mod sessions;
mod settings;
mod sidebar;
mod status;
mod status_details;
mod syntax;
mod table_pages;
mod tabs;
mod tiles;
mod tree_drag;
mod tree_order;
pub use tree_order::{host_tooltip_anchor, host_tooltip_text, sort_key};

/// The caller's way to read a host's facts for its tooltip.
pub type HostSummarySource =
    dyn Fn(&str) -> Option<emuterra_session::host_summary::HostSummary> + Send + Sync;
mod tunnels;
mod types;
mod urls;
mod window;
mod zoom;

pub use broadcast::{
    broadcast_label, broadcast_targets, broadcasts, is_interrupt, ENTER, INTERRUPT,
};
use clipboard::{build_copy, CopyOutcome, PendingCopy};
pub use clipboard::{copy_limit_panel, copy_size_line, CopyConfig, COPY_CANCEL, COPY_CONFIRM};
use demo::PendingTab;
pub use fields::{apply_field_chord, field_chord, field_key, search_key, FieldChord, SheetChange};
use fields::{sheet_change, value_of};
pub(crate) use files::SftpPick;
pub use files::{
    sidebar_transfer_line, EditPanel, SftpDownloadItem, EDIT_DISCARD, EDIT_DOWNLOAD, EDIT_OPEN,
    EDIT_OVERWRITE, EDIT_SAVE_AS,
};
use images::ImageAnchor;
use init::TreeReload;
pub use init::{
    broadcast_off_note, install_language, language_fallback_note, output_scroll_from_settings,
    override_problem_notes, Observer,
};
pub use ipc::{
    LIST_FILES_MAX_BYTES, LIST_FILES_MAX_ENTRIES, READ_OUTPUT_MAX_BYTES, READ_OUTPUT_MAX_LINES,
    SEARCH_OUTPUT_MAX_BYTES, SEARCH_OUTPUT_MAX_LINES, SEARCH_OUTPUT_MAX_SCAN_BYTES,
    SEARCH_OUTPUT_MAX_SCAN_LINES,
};
pub(crate) use keyboard::{alt_held_by, mnemonic_letter, mnemonic_menu_for};
pub use keyboard::{key_from, mac_key};
pub(crate) use keys::capture_step;
pub use keys::{
    action_for, jump_to_bottom_key, key_returns_home, menu_chord_conflicts, menu_item_action,
    parse_binding, refused_binding_fault, scroll_history_key, Binding, Bindings, MenuChordConflict,
};
use keys::{key_label, SettingsRefusal};
pub use macro_defs::{
    chrome_zoom_would_change, chrome_zoomed, rss_due, ui_scale_range, ui_zoom_note, zoom_note,
};
use macro_defs::{is_default_local_title, panic_reason, session_panic_reason};
pub use menus::syntax_row;
use menus::toolbar_buttons;
pub use modals::{MacroPlayback, StartupMacro};
pub(crate) use mouse::TerminalDrag;
pub use mouse::{click_streak, clicks_for, ClickHandler, Clicks};
pub use notes::{
    onboarding_note, opening_note, preset_paths_missing_note, shown_note_at, NOTE_FADE,
};
use notes::{short_failure_reason, STATUS_NOTE_LIMIT};
pub use pane::Pane;
use pane::{wrap_pane_text, PaneButtonStyle, RetryButton, PUMP_BUDGET};
pub(crate) use panes::{origin_of, screen_text_of, RESTORED_PANE_COLS, RESTORED_PANE_ROWS};
pub use panes::{FileChangeWatch, RestoreReport, SettingsFileWatch};
pub use prompt::{last_command_text, prompt_jump_available, prompt_jump_target, rerun_available};
pub use proof::{
    atlas_says_rasterised, grid_fingerprint, quarter_pixels, wall_clock_ms, AtlasProbe,
    GridSubject, Settle, ZoomProof, PROOF_SETTLE_MS,
};
use proof::{PresetPaths, ScrollProof, Shot, ZoomSettle, SHOT_CLOCK_UNIX};
use render::FrameParts;
pub use render::{
    chrome_scale, clip_snapshot_to_band, grid_size, scaled_window, FramePartsSummary, PaneDrawing,
    VisiblePane,
};
pub use search::{search_note, search_note_while_searching};
use settings::{read_popup_disclosure_overrides, read_popup_help_overrides, settings_outcome};
pub use settings::{ConnectSnapshot, LiveConnect};
pub use sidebar::{
    clip_highlights, filter_rows, focus_region_next, hit_takes_the_page_keyboard, match_span,
    selection_highlights, sidebar_filter_view, tree_key, tree_key_of, viewport_row_of, TreeKey,
    TreeKeyEffect, SIDEBAR_AUTO_COLLAPSE_WIDTH,
};
use sidebar::{cursor_point, last_content_point};
pub use status::{
    counted_key, DROP_PATHS_WRITTEN_KEYS, DROP_UPLOADING_SET_KEYS, PATHS_COPIED_KEYS,
    PATHS_COPIED_WITH_REASON_KEYS, QUEUED_TRANSFERS_KEYS, QUEUED_TRANSFERS_ONLY_KEYS,
    QUEUED_UPLOADS_KEYS, SELECTED_ROWS_KEYS, SFTP_DOWNLOAD_QUEUED_KEYS,
    SFTP_PICKER_QUEUED_UPLOAD_KEYS, SSH_CONFIG_RELOADED_HOSTS_KEYS,
    SSH_CONFIG_RELOADED_PROBLEMS_KEYS, STATUS_DETAILS_COUNT_KEYS, TRANSFERS_WAITING_KEYS,
    TRANSFERS_WAITING_NO_REMOTE_KEYS,
};
use status::{
    host_count_row, BROADCAST_LABEL_KEYS, CHECKED_HOSTS_KEYS, FOLDER_HOSTS_KEYS,
    IMPORTED_HOSTS_KEYS,
};
pub use table_pages::hosts_page_lines_for;
pub use tabs::{tabs_key, tabs_key_of, Connector, TabsKey, TabsKeyEffect, TAB_SCROLL_REPEAT_MS};
use tabs::{PaneTab, Tab, TabScrollHold};
pub use tunnels::TunnelSetup;
use tunnels::{TunnelCommand, TunnelDrag, TunnelEdit, TunnelWorker};
pub use types::{
    home_content, home_grid, image_actions_key, Action, AppError, CommandsPageModel,
    DiagnosticsPageModel, Focus, PanelContainer, HOME_START_ACTION, TOOLBAR_KEY_PATHS,
};
use types::{FilesDrag, SidePanel};
use window::{CloseScope, MOVE_WINDOWS_LIST, SPLIT_BOOKMARK_LIST};
