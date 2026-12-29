//! The window around the terminal: where every band goes, and what is painted in
//! it.
//!
//! ## Two pure functions, and why
//!
//! [`layout`] turns a window size into the geometry of every band, and [`paint`]
//! turns that geometry plus the window's *contents* into a
//! [`emuterra_termgpu::pipeline::Chrome`] of rectangles and text. Both are pure:
//! no window, no GPU, no clock. That is the same discipline as `parse_binding`,
//! `action_for` and `grid_size` in [`crate::app`] — a window layout is exactly
//! the kind of thing that looks right until a 700x400 window makes it wrong, and
//! a test has to be able to ask about 700x400 without a display server.
//!
//! ## Nothing here is a literal
//!
//! The defaults live in `emuterra-session/src/defaults/` and nowhere else.
//!
//!
//! ## The font is a parameter, not a thread-local
//!
//! Laying text out left to right needs the advance of every character, and the
//! advance belongs to the font the renderer rasterises with. Threading `&Font`
//! through the helpers is more verbose than a thread-local, and the verbosity is
//! the point: a thread-local here would be global mutable state in a function
//! that is otherwise pure, and "pure except for this" is how a layout function
//! stops being testable. [`Measurer`] holds that reference for the frame, which
//! is why it is borrowed and not `Copy`.

use emuterra_session::design::{Density, FocusRing};
use emuterra_session::themes::{self, Role};
use emuterra_session::Settings;
use emuterra_termgpu::pipeline::{Chrome, FaceId, Label, Rect};
use unicode_segmentation::UnicodeSegmentation;

use crate::tunnel_panel::TunnelPanel;
use crate::type_scale::{face_for, on_grid, row_height, Level};
use crate::widgets;

/// One sRGB channel to linear, one linear channel to an sRGB byte, and `#rrggbb`
/// to the linear RGBA a vertex buffer holds.
///
/// **Re-exported, not defined here**. These three functions lived in this file,
/// and they were correct here — the chrome and the icon pipeline are the two
/// callers that need them. The rule therefore moved to `emuterra_session::colour`,
/// beside the schema and the theme tables whose values it converts, and the three
/// names are re-exported here so that every caller — this crate, `icons.rs`,
/// fourteen test call sites — is unchanged.
///
/// The documentation of each one, including the measurement that
/// [`emuterra_session::colour::srgb_to_linear`] answers, moved with it.
pub use emuterra_session::colour::{hex_to_rgba, linear_to_srgb, srgb_to_linear};

/// What the **sidebar's filter box** shows.
///
/// The filter is a **field**: a value, a caret and the keyboard. The window
/// owns the value and the painter draws it, so what a person types is on the
/// screen — a filter whose text is never painted is a filter nobody can
/// correct.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarFilter<'a> {
    /// What the person has typed.
    pub text: &'a str,
    /// The **caret**, in **displayed graphemes** — the unit the text is drawn
    /// in and the unit [`crate::field::Field::display_caret`] answers in.
    pub caret: usize,
    /// Whether the box has the keyboard.
    ///
    /// The caret is drawn only while this is on: a caret in a field nobody is
    /// editing is a bar that blinks over a label.
    pub focused: bool,
}

/// What the window shows. Borrowed, because it is rebuilt every frame from state
/// the application already owns, and copying every tab title per frame would be
/// work for nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeState<'a> {
    pub menu: &'a [String],
    /// Whether the **`Alt`** key is down.
    ///
    /// The painter underlines each menu's mnemonic letter while this is on, and
    /// nothing while it is off. The fact belongs here rather than in the painter
    /// because it is the **window's** — `app.rs`'s `mods` is the only place the
    /// modifiers arrive — and a painter that read a key itself would be a second
    /// source for a keyboard fact the window already owns.
    pub alt_held: bool,
    /// The **toolbar's buttons**, in the order the window draws them.
    ///
    /// Each one carries its **key** and its **label** — see
    /// [`ToolbarButton`] for why the two travel together.
    pub toolbar: &'a [ToolbarButton],
    pub tabs: &'a [Tab],
    /// Local shell choices shown beside the new-tab action.
    pub shell_choice_labels: &'a [String],
    /// The currently selected local shell choice.
    pub shell_choice_selected: usize,
    /// Whether the shell choice list is open.
    pub shell_choice_open: bool,
    /// The rows that are **currently on screen**, already filtered by
    /// [`visible_rows`] — the window does not know what a folder is.
    ///
    /// A **closed column has none**: when the person collapses the sidebar, when
    /// `ui.sidebar_auto_collapse` closes it below the design's working width, or
    /// when the window is too narrow for it, the frame hands `&[]`, because rows
    /// that are not drawn are not rows that are on screen — and the hit map and the
    /// accessibility tree are built from this list. The empty state's "nothing to
    /// show" is a different question and asks [`Self::uncollapsed`].
    pub tree: &'a [TreeRow],

    /// The **SFTP pane**, when the side tab is showing it.
    ///
    /// `None` when the tab is not open, and the painter then asks
    /// [`side_tab_empty_state`] — one place that knows what a tab contains.
    pub sftp: Option<&'a SftpPaneView>,

    /// The **tunnels panel**, when the side tab is showing it.
    ///
    /// The panel is the **model** — the rows, their order and their traffic —
    /// and it is borrowed for the reason [`Self::tree`] is: it is rebuilt every
    /// frame from the runtime's snapshot, and copying it per frame would be
    /// work for nothing.
    ///
    /// `None` when the tab is not open, and the painter then asks
    /// [`sidebar_empty_state`] — one place that knows what a tab contains.
    pub tunnels: Option<&'a TunnelPanel>,

    /// The **macros panel**, when the side tab is showing it.
    ///
    /// The panel is the **view** — the macros, the selected one and whether a
    /// recording is running — and it is borrowed for the reason [`Self::tree`]
    /// is: it is rebuilt every frame from the window's own state, and copying
    /// it per frame would be work for nothing.
    ///
    /// `None` when the tab is not open, and the painter then asks
    /// [`sidebar_empty_state`] — one place that knows what a tab contains.
    pub macros: Option<&'a MacroPaneView>,

    /// The same rows **before** any folder was collapsed — the window's tree with the
    /// filter applied and the closed folders still holding their children.
    ///
    /// ## Why the state carries the same tree twice
    ///
    /// Because a folder's count has to be counted over rows that are **not on screen**.
    /// A closed folder's children are gone from [`Self::tree`], so a count taken over it
    /// says `PROD (0)` at exactly the moment the number is most useful — and the
    /// unfiltered tree would say `PROD (22)` while three hosts are on screen, which is
    /// the other wrong answer. One window has three lists (unfiltered, filtered, visible)
    /// and this field is the one only a count asks for.
    ///
    /// Borrowed for the same reason [`Self::tree`] is: it is rebuilt every frame and
    /// copying 80 rows twice a frame would be work for nothing.
    pub uncollapsed: &'a [TreeRow],

    /// What the **Sessions** tab says instead of *No hosts yet* when the tree is empty because
    /// `bookmarks.toml` cannot be read: the file, the error and the newest
    /// good backup, with *Restore from backup* as its action. `None` = the ordinary empty state.
    pub sessions_empty: Option<&'a EmptyState>,

    /// Which row of [`Self::tree`] is **selected**, or `None` when nothing is.
    ///
    /// ## An index and not a label
    ///
    /// The hit map produces indices, the click handler compares indices and
    /// [`crate::app::tree_key`] moves one — a label would be a second key for the same
    /// row and the two could disagree the moment a filter removed a row above it.
    ///
    /// `None` is a real state and not "row 0": nothing selected is the state the window
    /// starts in, and it is what lets `Enter` stay a **shell** key until a person has
    /// chosen something.
    pub selected_row: Option<usize>,

    /// Whether the **session tree** has the keyboard.
    ///
    /// The painter draws the **focus ring**. Two facts, two marks, and a ring on
    /// every selection would say the second one at moments it is not true.
    pub tree_has_keyboard: bool,

    /// The tab the **tab strip's cursor** is on, while the strip has the keyboard —
    /// the index into [`Self::tabs`] the **focus ring** is drawn around.
    ///
    /// `None` when the strip does not have the keyboard. An index and not a
    /// `bool` for the reason [`Self::selected_row`] is one: the map and the
    /// application both name tabs by index, and a second kind of name would be a
    /// second thing to keep in step.
    pub focused_tab: Option<usize>,

    /// The side tab the **side tabs' cursor** is on while that strip has the keyboard:
    /// an index into [`SIDE_TABS`], the ring's place.
    pub focused_side_tab: Option<usize>,

    /// Which **session tab** the strip's scroll window starts at.
    ///
    /// `0` is the first session tab; Home is pinned and never scrolls. The value is
    /// the person's request — a wheel notch or an arrow press — and the hit map
    /// **clamps** it to the last window that shows the final tab, so a scroll past
    /// the end cannot leave a blank strip.
    ///
    /// It is chrome state and not a setting: it dies with the window, like
    /// [`crate::chrome::HitMap::tree_scroll`] (which is the same idea for the
    /// sidebar).
    pub tab_scroll: usize,

    /// The **grid of tiles**, when tiles are what is showing.
    ///
    /// `None` in the ordinary window — the painter then draws the tab strip and
    /// the hit map builds the tabs.
    ///
    /// Borrowed for the reason [`Self::tabs`] is: it is rebuilt every frame from
    /// the window's state, and the painter must not show a grid the window does
    /// not believe in.
    pub tiles: Option<&'a crate::tile_view::TilesView>,

    pub status: StatusStrip,
    /// What the sidebar's search says about the rows it lists (the matched part,
    /// the folder suffix, the *Connect to …* offer), or `None` when no search is
    /// typed.
    pub sidebar_search: Option<&'a crate::sidebar_filter::SearchView>,

    /// What the **Home** tab's content area says, or `None` when it is not what is
    /// being shown.
    ///
    /// An `Option` and not a bool, for the same reason `context` is one: the Home page
    /// is a whole content area, and "not being shown" and "being shown with nothing on
    /// it" have to be two different states — otherwise nothing can say which of the two
    /// the terminal band is covering.
    pub home: Option<HomeContent<'a>>,

    /// The **Settings page**, or `None` when its tab is not the one showing.
    ///
    /// An `Option` for the reason [`Self::home`] is one: the page is a whole
    /// content area, and "not being shown" and "being shown with an empty
    /// category" have to be two states — otherwise nothing can say whether the
    /// terminal band is the page or the grid behind it.
    ///
    /// When it is `Some`, the painter draws the page over the terminal band and
    /// the hit map makes its targets; when it is `None` both do neither, so a
    /// page that is not on screen cannot be clicked.
    pub settings_page: Option<SettingsPageView<'a>>,

    /// The **Files page**, or `None` when its tab is not the one showing.
    ///
    /// An `Option` for the reason [`Self::settings_page`] is one: the page is
    /// a whole content area, and "not being shown" and "being shown with an
    /// empty queue" have to be two different states.
    ///
    /// When it is `Some`, the painter draws the page **in the band** and the
    /// hit map makes its targets; when it is `None` both do neither, so a
    /// page that is not on screen cannot be clicked.
    pub files_page: Option<FilesPageView<'a>>,

    /// The **Help page**, or `None` when its tab is not the one showing.
    ///
    /// The same rule as the other two pages: the painter draws the page when
    /// it is `Some` and the hit map makes its targets, and neither happens
    /// when it is `None` — so a page that is not on screen cannot be
    /// clicked.
    pub help_page: Option<HelpPageView<'a>>,

    /// The **Diagnostics page**, or `None` when its tab is not the one
    /// showing.
    ///
    /// The same rule as the other three pages: the painter draws the page when
    /// it is `Some` and the hit map makes its targets, and neither happens
    /// when it is `None`.
    pub diagnostics_page: Option<DiagnosticsPageView<'a>>,
    /// The **Commands page**, or `None` when its tab is not the one
    /// showing.
    pub commands_page: Option<CommandsPageView<'a>>,
    /// The **Hosts page**, or `None` when its tab is not the one showing.
    pub hosts_page: Option<HostsPageView>,
    /// The **Keybindings page**, or `None` when its tab is not the one
    /// showing.
    pub keybindings_page: Option<KeybindingsPageView>,
    /// The **form page**, or `None` when no form page is showing.
    ///
    /// The page the **ten** purposes that are not questions became: a form
    /// drawn **in the band**, over the terminal, which keeps running. The
    /// rows are the panel's own rows — the content does not change, and only
    /// the container does.
    pub form_page: Option<FormPageView<'a>>,
    /// The **live notices** — the facts that are on the screen for a moment.
    ///
    /// Borrowed for the reason every other field here is: the window rebuilds
    /// them every frame, and copying them per frame would be work for
    /// nothing.
    pub notices: &'a [crate::notice::Notice],

    /// The instrumentation overlay's lines, **empty when it is off**.
    ///
    /// `&'a [String]` and not `Option` for the same reason `quick_connect` is not a
    /// `bool`: an empty slice is the "off" state and there is nothing to decide. The
    /// painter reads it and draws nothing.
    pub overlay: &'a [String],

    /// The terminal's context menu, open or not.
    ///
    /// A **reference and not a value**: the menu is 18 rows of borrowed `&'static str`, and
    /// copying them into every frame's state would be a per-frame allocation for something
    /// that is closed almost always. `None` is "closed", which is the same one-word answer
    /// `Option` was invented for.
    pub context: Option<&'a ContextMenuState>,

    /// The menu bar's **open drop-down**, or `None` when none is.
    ///
    /// A reference and not a value, for the reason [`Self::context`] is one: the
    /// drop-down is a panel that is closed almost always, and copying its rows into
    /// every frame's state would be a per-frame allocation for nothing.
    ///
    /// The **rows** live in the value and not in this crate's tables, because the
    /// chord a row prints is the person's own and the table holds the binding's
    /// **name** — see [`crate::menu_bar::OpenMenu`].
    pub menu_bar: Option<&'a crate::menu_bar::OpenMenu>,

    /// The **tooltip** — the hint beside the pointer — or `None`.
    ///
    /// `None` is the state for every frame in which nothing is being pointed at, and
    /// it is the state the painter reads as "draw nothing".
    pub tooltip: Option<Tooltip>,

    /// What the pointer is over, as a **hit** and not a position.
    ///
    /// A `Hit` because the hit map is already the single source of the window's
    /// geometry: re-deriving "which button is at (x, y)" here would be the second
    /// copy of the painter's arithmetic this module exists to avoid, and a button drawn
    /// at `x` and hovered at `x + 4` is a hover nobody sees.
    ///
    /// `None` means "nothing interactive", so a pointer over the terminal, over a gap
    /// between two menu items, or over a closed context menu is the same state and
    /// needs no separate "inside the terminal" flag.
    pub hovered: Option<Hit>,

    /// The **sidebar's filter box** — the text, the caret and the keyboard.
    ///
    /// `None` when the filter is **closed**, and the sidebar then draws no
    /// box at all: the filter's row is the band's first row **only** while
    /// the filter is open.
    ///
    /// ## Why the state carries it and the tree does not
    ///
    /// Because the filter's **text** is what the person needs to see, and the
    /// tree is a list of hosts: a filter that filters the tree and shows
    /// nothing about itself is a filter a person cannot correct. This field
    /// is the one place the box's own contents live, and the painter, the hit
    /// map and the click handler all read it.
    pub sidebar_filter: Option<SidebarFilter<'a>>,
    /// The sidebar's **transfer line**: the words and the share (`0.0..=1.0`)
    /// of what is queued, shown at the sidebar's foot while anything is.
    /// `None` when nothing is.
    pub transfer_line: Option<(&'a str, f32)>,

    /// What the **left button is held down** on.
    ///
    /// The press's hit and not the press's position, for the same reason as
    /// `hovered`: the pointer can move between the press and the release, and the
    /// look that started has to end where it started rather than under whatever the
    /// release happened to land on.
    ///
    /// Cleared on the release, including a release outside the window, which is why
    /// `TerminalApp::on_button_released` is a function rather than a line in the
    /// handler.
    pub pressed: Option<Hit>,

    /// Which side tab is open.
    ///
    /// **Not** a flag per tab and not derived from what is drawn: one value says which of
    /// the four the sidebar is currently showing, and the sidebar's contents are a
    /// function of it.
    pub side_tab: SideTab,

    /// The dividers between the panes of a **split**.
    ///
    /// Borrowed and built by the window every frame from [`crate::split`], for the
    /// reason [`Self::tree`] is borrowed: which cuts exist is a fact about the
    /// sessions, and the painter that drew a divider from anything else would be
    /// drawing a different cut from the one the drag moves.
    ///
    /// Empty in a window with no split, and that is a **state** rather than an absent
    /// field — the same reason `side_tabs` is a list.
    pub dividers: &'a [PaneDivider],

    /// Where each visible pane's grid is drawn, and which one has the keyboard.
    ///
    /// **A list and never empty** while the window has a session: a window with one
    /// pane still answers with one entry, because "no cuts" and "no panes" are
    /// different answers and the scrollbar's track is asked for from here.
    ///
    /// The scrollbar is the reason this is in the state at all: a split's active pane
    /// may be the **left** half, and a bar drawn against the whole terminal band
    /// would then sit over the other half's last column — a control that scrolls
    /// something it is not on top of.
    pub pane_bands: &'a [PaneBand],

    /// The terminal's scrollbar and its *↓ N new lines* pill.
    ///
    /// The one piece of state in here that is not about the **chrome**: it is about the
    /// grid underneath, and it is here because the bar is drawn and clicked like anything
    /// else — it has a [`Hit`], it has a hover and a pressed look, and the painter that
    /// draws it must not be told the position by anybody but the grid that owns it.
    pub scrollbar: Scrollbar,

    /// The scrollback search: its field, its marks on the track and the marker on the
    /// current match's row, or `None` while it is closed.
    ///
    /// ## One field and not four
    ///
    /// Because "closed" has to be **one** answer for all of it. Four `Option`s would let
    /// the window draw a bar with no needle in it, or mark a row while the field was
    /// closed — and the state that decides what is drawn would then be four states rather
    /// than two.
    pub search: Option<SearchBar<'a>>,

    /// The panel over the window — Help or About — or `None`.
    ///
    /// ## Why a panel and not "the overlay's lines, again"
    ///
    /// Reusing that field would make `F1` and `F12` write over each other: the second
    /// one to open would erase the first, and a person who pressed `F1` and then `F12`
    /// would watch their key list turn into frame times with nothing saying why. So
    /// the panel is **drawn by the same painter, in the same place in the order**,
    /// with a field of its own — which is what "no second draw path" is for.
    pub modal: Option<ModalPanel<'a>>,
}
mod actions;
mod config;
mod dialog;
mod dropdown;
mod empty;
mod files_page;
mod hits;
mod home;
mod icons;
mod layout;
mod measurer;
mod menus;
mod modal;
mod modal_draw;
mod pages;
mod paint;
mod pane_header;
mod primitives;
mod quick_connect;
mod search;
mod sidebar;
mod sidebar_queue;
mod state_block;
mod status;
mod tabs;
mod toolbar;
mod tree;

pub use actions::{ChromeAction, ChromeSource, MacroAction, ToolbarGroup, TunnelAction};
pub use config::ChromeConfig;
pub use dropdown::{
    dropdown_inner, dropdown_inset, dropdown_key, dropdown_layout, dropdown_rim, paint_dropdown,
    paint_float, paint_popup_panel, Dropdown, DropdownAction, DropdownLayout, DropdownOption,
    DROPDOWN_MAX_ROWS,
};
use empty::draw_empty_state;
pub use empty::{
    compact_empty_state_layout, draw_empty_state_for_test, empty_state_layout, macros_empty_state,
    sessions_empty_state, sftp_empty_state, side_tab_empty_state, sidebar_empty_state,
    sidebar_empty_state_for, tools_empty_state, wrap_to_width, EmptyState, EmptyStateLayout,
};
pub use files_page::{
    command_disabled_reason, command_text, command_word, conflict_answer_label, ellipsize_name,
    ellipsize_path_keep_name, ellipsize_start, files_float_layout, files_page_columns,
    files_page_layout, files_pane_more_menu, files_pane_toolbar, files_queue_button_label,
    files_queue_fit, page_close_band, page_close_label, paint_page_close, path_box_arrow,
    path_box_icon, path_box_text, plan_toolbar, queue_action_side, queue_actions_width,
    queue_cell_lead, queue_cells, queue_col_mins, queue_column_widths, queue_floor_mins,
    queue_progress_gap, queue_state_word_width, queue_visible_rows, queue_widths_from_map,
    queue_widths_to_map, row_action_icon, row_action_set, sftp_column_bands, sftp_column_floors,
    sftp_float_layout, sftp_pane_layout, sftp_pane_layout_for, sftp_path_field, sftp_path_inset,
    sftp_row_text, sftp_tool_icon_px, sftp_toolbar_height, FilesAnswers, FilesPageLayout,
    FilesPageTool, FilesPageView, QueueCells, SftpColumnView, SftpPaneLayout, SftpPaneView,
    SftpPathView, SftpRows, SftpTool, SftpToolState, ToolbarPlan, COMMAND_BAR,
    COMMAND_BAR_RIGHT_FROM, FILES_ANSWER_KEYS, FILES_PAGE_TOOLS, FILES_PAGE_TOOL_GROUP_ENDS,
    FILES_QUEUE_BUTTONS, FILES_QUEUE_BUTTON_ICONS, FILES_QUEUE_BUTTON_KEYS, QUEUE_COL_KEYS,
    QUEUE_COL_TITLES, SFTP_TOOLS, SFTP_TOOL_GROUPS,
};
/// [`paint_file_selection`] for the tests.
#[doc(hidden)]
pub fn paint_file_selection_for_test(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    band: &Band,
    selected: bool,
    hovered: bool,
    active: bool,
) {
    paint_file_selection(c, cfg, band, selected, hovered, active);
}
pub use dialog::{
    dialog_content_size, dialog_layout, dialog_sizes, hit_dialog, paint_dialog, DialogFacts,
    DialogInteraction, DialogSizes,
};
use files_page::{entry_icon_id, files_page_hits, paint_file_selection, paint_files_page};
use hits::hit_modal;
use hits::overlaps;
pub use hits::{hit_map, Hit, HitMap, RowAction};
pub use home::{
    home_layout, home_recent_label, home_start_label, home_texts, home_title_px, text_x,
    HomeContent, HomeLayout, HomeTexts, HOME_RECENT_LABEL_KEY, HOME_START_LABEL_KEY,
};
use home::{paint_home, push_button_label, push_page_label};
pub use icons::{Spot, TunnelRowSpot};
pub use layout::{
    active_pane_band, layout, scroll_thumb, scrollbar_track, scrollbar_track_in, scrollbar_visible,
    sidebar_handle, viewport_for_track_y, Band, Layout, PaneBand, PaneDivider, PaneHeader,
    Scrollbar, SIDEBAR_AUTO_COLLAPSE, SIDEBAR_SHRUNK_MIN,
};
use layout::{paint_list_thumb, paint_pane_dividers, paint_scrollbar};
pub use measurer::Measurer;
pub(crate) use menus::context_menu_rows;
use menus::{
    bar_rows, paint_context_menu, paint_menu_dropdown, paint_overlay, paint_tooltip, submenu_rows,
};
pub use menus::{
    paint_menu_surface, tooltip_origin, tooltip_table_rows, wrap_value, ContextMenuState,
};
use modal::{buttons_height, foot_index, modal_row_lines_with_foot_in, wrap_modal_help};
pub use modal::{
    input_label_columns, input_layout, input_layout_in, input_layout_in_popup,
    input_layout_in_width, input_layout_in_width_popup, is_trailing_row, modal_close_band,
    modal_foot_buttons_band, modal_geometry, modal_geometry_framed, modal_geometry_with_help,
    modal_help_band, modal_last_scroll, modal_line_h, modal_measurer, modal_pad,
    modal_page_capacity, modal_panel, modal_panel_with_help, modal_row_band, modal_row_band_with,
    modal_rows_that_fit, modal_rows_that_fit_with_help, modal_scroll_note, modal_scroll_to_reveal,
    modal_title_band, modal_title_fit, modal_title_fit_with_icon, modal_title_h, modal_wrap_width,
    pin_index, popup_field_kind, sheet_facts, sheet_layout, sheet_select_popup, tags_input_origin,
    with_dialog_frame, with_modal_min_rows, wrap_row_text, InputLayout, ModalPanel, PanelFrame,
    PanelGeometry, SheetFacts, SheetLayout,
};
pub use modal_draw::{
    button_lines, button_pack_lines, buttons_row_band_lines, choice_cell_layout,
    choice_cell_layout_explicit, choice_column_widths, modal_button_bands, modal_button_bands_in,
    modal_button_spots_in, modal_list_frame, modal_list_item_bands, modal_list_scrollbar,
    modal_list_scrollbar_width, paint_secondary_button, paint_secondary_button_centred,
    paint_secondary_button_enabled, paint_selected_row, scrim_bands, secondary_button_band,
    select_arrows, select_layout, select_layout_in, select_layout_in_form,
    select_layout_in_panel_form, sheet_tab_ring, table_columns, table_fixed_columns,
    table_natural_columns, table_separators, table_width, with_table_layout,
    with_table_layout_policy, SelectLayout, BUTTON_LINE_GAP, TABLE_CELL_GAP,
};
use modal_draw::{
    check_gap, check_side, paint_modal, paint_panel_row, paint_status, select_group_width,
    MODAL_FIELD_MIN_EM, MODAL_LIST_FRAME_INSET, MODAL_LIST_INSET, MODAL_LIST_MARKER_PX,
    MODAL_VALUE_GAP,
};
pub(crate) use modal_draw::{paint_check_box, paint_chevron, paint_field_plate};
pub(crate) use pages::{
    command_cells, commands_page_hits, diagnostics_page_hits, form_page_hits, help_page_hits,
    hosts_page_hits, keybindings_page_hits, paint_commands_page, paint_diagnostics_page,
    paint_help_page, paint_hosts_page, paint_keybindings_page, settings_page_hits,
};
pub use pages::{
    diagnostics_foot_labels, form_page_has_foot, form_page_layout, form_page_row_band,
    form_select_popup, group_look, help_page_about_header, help_page_about_label, help_page_layout,
    help_page_search_placeholder, help_page_shortcuts_label, list_foot_bands, list_page_layout,
    list_page_layout_titled, paint_form_page, paint_group_look, paint_list_foot,
    paint_list_foot_with, paint_list_rows, paint_settings_page, paint_table_page,
    table_column_widths, table_page_layout, CommandsPageView, DiagnosticsPageView, FormPageLayout,
    FormPageView, GroupLook, HelpColumns, HelpPageLayout, HelpPageView, HostsPageView,
    KeybindingsPageView, ListPageLayout, ListRow, ListSelection, SettingsPageView, TableField,
    TableFootButton, TableLine, TablePageLayout, TablePageSpec, TablePageView,
};
pub use paint::{paint, paint_with_motion};
use pane_header::paint_pane_headers;
pub use pane_header::ACTIVE_MARKER;
use primitives::{
    fade_layer, help_more_rows_note_w, icon_quad, notice_hits, paint_notices, text_y,
};
pub use primitives::{
    faded, field_caret_band, focus_ring_band, help_about_band, notice_bands, notice_lines,
    paint_edge, paint_edge_open_top, text_caret_w, text_caret_x, Tooltip, MORE_ROWS_KEYS,
};
pub(crate) use primitives::{
    fill, focus_ring, focus_ring_outside, outline, outline_hairline, plate, plate_with_radius,
    plate_with_radius_and_width,
};
pub use quick_connect::{field_inner, search_inner, QuickConnect, QUICK_FIELD_BORDER_PX};
use quick_connect::{
    paint_macro_panel, paint_quick_connect, paint_sftp_pane, paint_tunnel_panel, view_keyboard,
};
pub use search::{
    needle_window, paint_search, search_bar, search_bar_text, search_button_width,
    search_buttons_width, search_chip_width, search_control_tooltip, search_count_text,
    search_covered_rows, search_field_width, search_marks, search_scope_text, search_slots,
    search_switches_width, search_ticks, SearchBar, SearchMarks, SearchSlots, SearchTick,
    SEARCH_CASE_LABEL, SEARCH_FIELD_FLOOR_CHARS, SEARCH_FIELD_MIN_CHARS, SEARCH_REGEX_LABEL,
};
pub use sidebar::{
    macro_panel_layout, sidebar_filter_row, sidebar_filter_shown, sidebar_filter_text,
    sidebar_filter_window, sidebar_transfer_band, sidebar_tree_area, tunnel_panel_layout,
    twisty_side, MacroPaneView, MacroPanelLayout, PanelKeyboard, PanelRegion, SideTab,
    TunnelRowLayout, SIDE_TABS, SIDE_TAB_KEYS,
};
use sidebar::{paint_side_tabs, paint_sidebar, paint_triangle, TriangleDir};
pub use sidebar_queue::{
    button_bands, fit_parts, panel_grip_height, panel_hits, panel_layout, panel_row_height,
    progress_line, row_parts, PanelLayout, PanelWant, ProgressLine, QueueBulk, RowParts,
    SidebarQueueRow, SidebarQueueView, PANEL_DEFAULT_ROWS, PANEL_MAX_ROWS,
};
pub use state_block::{
    cancel_band, details_label, paint_load_bar, paint_skeleton_rows, paint_state_block,
    skeleton_row_count, state_block_hits, state_block_layout, wrap_hard, BlockLine,
    StateBlockLayout, SKELETON_MAX,
};
pub use status::{
    bottom_bar_texts, latency_label, new_lines_label, new_lines_pill, status_cell_name,
    status_facts, status_side_cells, status_text_color, StatusCellKind, StatusFact, StatusStrip,
};
use status::{paint_groove, place_cell, status_clock_left};
pub(crate) use tabs::tab_palette_color as tab_color_swatch;
pub(crate) use tabs::tab_title_room;
pub use tabs::{
    category_strip, shell_choice_chevron, shell_choice_label_room, shell_choice_label_width,
    tab_close_hit_edge, tab_max_width, tab_min_width, tab_strip, tab_strip_with_shell_choice,
    CategoryStrip, CategoryTab, ShellChoiceState, Tab, TabStripPlan,
};
use tabs::{
    paint_tab_shapes, paint_tab_strip_foot, paint_tabs, paint_tiles, TabShape, TAB_CLOSE_HIT_R,
};
pub use toolbar::{
    chrome_action, toolbar_buttons, toolbar_key, toolbar_keys, toolbar_row, toolbar_spot_width,
    toolbar_tooltip, ToolbarButton, MENU_ACTIONS, MENU_ITEMS, TOOLBAR_ACTIONS, TOOLBAR_ITEMS,
    TOOLBAR_RIGHT, VIEW_MENU,
};
use toolbar::{
    fallback_initial, paint_menu_bar, paint_toolbar, underline_mnemonic, MENU_PAD,
    MNEMONIC_UNDERLINE_PX, NEW_TAB_W, QUICK_PAD, SEARCH_BAR_PAD, TAB_ICON_GAP, TAB_PAD,
    TAB_UNDERLINE_STROKE_PX, TOOL_GAP, TREE_DOT,
};
pub use tree::{
    folder_label, group_of, hosts_under, max_tree_scroll, plus_n, row_look_colours, row_look_for,
    selection_bar_px, session_tree, splitter_at, splitter_of, tree_badge_bands, tree_badges,
    tree_badges_width, tree_display_name, tree_dot_band, tree_marks, tree_picture_side,
    tree_tag_bands, tree_tags, tree_tags_width, visible_rows, RowKind, RowLook, SessionKind,
    TreeBadges, TreeMarks, TreeRow,
};

impl ChromeState<'static> {
    /// A state with nothing in it but the pointer's interaction: what a dialog
    /// window's panel is painted from.
    pub fn for_dialog(interaction: &crate::chrome::DialogInteraction) -> ChromeState<'static> {
        ChromeState {
            // The **Hosts page** and the **Keybindings page**: no page is
            // showing in a state that is built by hand.
            hosts_page: None,
            keybindings_page: None,
            menu: &[],
            toolbar: &[],
            tabs: &[],

            shell_choice_labels: &[],
            shell_choice_selected: 0,
            shell_choice_open: false,
            tree: &[],
            uncollapsed: &[],
            dividers: &[],
            pane_bands: &[],
            notices: &[],
            overlay: &[],
            help_page: None,
            diagnostics_page: None,
            commands_page: None,
            form_page: None,
            sftp: None,
            tunnels: None,
            macros: None,
            menu_bar: None,
            tooltip: None,
            alt_held: false,
            tree_has_keyboard: false,
            focused_tab: None,
            focused_side_tab: None,
            tab_scroll: 0,
            tiles: None,
            status: crate::chrome::StatusStrip {
                has_details: false,
                latency_ms: None,
                legacy: None,
                tunnels: 0,
                recording: None,
                focused: false,
                serial: None,
                path: None,
                hover_url: None,
                connected: None,
                endpoint: String::new(),
                user: String::new(),
                history: None,
                note: String::new(),
                broadcast: None,
                mcp_call: None,
                time: String::new(),
            },
            sidebar_search: None,
            side_tab: crate::chrome::SideTab::Sessions,
            sessions_empty: None,
            selected_row: None,
            context: None,
            hovered: interaction.hovered,
            pressed: interaction.pressed,
            scrollbar: crate::chrome::Scrollbar {
                history: 0,
                rows: 0,
                viewport_top: 0,
                unseen: 0,
                visible: false,
            },
            home: None,
            search: None,
            modal: None,
            settings_page: None,
            files_page: None,
            sidebar_filter: None,
            transfer_line: None,
        }
    }
}
